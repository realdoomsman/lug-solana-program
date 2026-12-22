// End-to-end on a Surfpool mainnet fork (setup in fork.mjs): open_loan → a whale really
// sells on PumpSwap (price crash) → flag → liquidate through the real sell_v2 CPI.
// Run via program/scripts/surfpool-e2e.sh.
import anchor from "@anchor-lang/core";
const { BN, EventParser } = anchor;
import { SystemProgram } from "@solana/web3.js";
import { writeFileSync } from "node:fs";
import assert from "node:assert/strict";
import { ATA_PROGRAM, LIQUIDATE_CU_LIMIT, VOUCH_PROGRAM_ID, ata, pda, priceAccounts, saleAccounts } from "../dist/index.js";
import {
  MINT,
  RPC,
  deployer,
  evField,
  fundedBorrower,
  log,
  program,
  pumpSellEvent,
  saleLookupTable,
  send,
  sendV0,
  setupMarket,
  sleep,
  tokenAmount,
  travel,
  whaleSell,
} from "./fork.mjs";

async function main() {
  const ctx = await setupMarket();
  const { m, s, buyback, mintOwner, baseVault, crankIx } = ctx;

  // ---- optional per-market k raise (admin path, docs/oracle-attack.md §6) for larger sales
  if (process.env.E2E_K_BPS) {
    await program.methods
      .setManipK(Number(process.env.E2E_K_BPS))
      .accountsStrict({ authority: deployer.publicKey, config: pda.config(), market: s.market, oracle: pda.oracle(s.market) })
      .rpc();
    log("admin raised the market's manipulation k to", process.env.E2E_K_BPS, "bps");
  }
  // loan size: by default within the default-k cap (≈ 1 SOL per loan on this pool)
  const principal = BigInt(Math.round(Number(process.env.E2E_PRINCIPAL_SOL ?? "0.5") * 1e9));
  const collateralSol = Number(process.env.E2E_COLLATERAL_SOL ?? "2.5");

  // ---- borrower holding the collateral (≈ 5× the principal: LTV ≈ 20%)
  const { borrower, c } = await fundedBorrower(ctx, collateralSol);

  if (process.env.E2E_MODE === "setup") {
    // localnet mode: leave a ready market + funded borrower for API/tx-builder tests
    const keyDir = process.env.KEYS_DIR;
    writeFileSync(`${keyDir}/borrower.json`, JSON.stringify(Array.from(borrower.secretKey)));
    const state = {
      rpc: RPC, programId: VOUCH_PROGRAM_ID.toBase58(), mint: MINT.toBase58(), mintOwner: mintOwner.toBase58(),
      ammPool: m.ammPool.toBase58(), baseVault: m.baseVault.toBase58(), quoteVault: m.quoteVault.toBase58(),
      buybackWsolAccount: buyback.toBase58(), market: s.market.toBase58(), oracle: pda.oracle(s.market).toBase58(),
      adminKeeperGuardianAttestor: deployer.publicKey.toBase58(), deployerKeypair: process.env.DEPLOYER_KEYPAIR,
      borrower: borrower.publicKey.toBase58(), borrowerKeypair: `${keyDir}/borrower.json`, borrowerTokens: c.toString(),
      note: "crank_prices (permissionless) within 90 s before open_loan; Surfpool clock moves with real time",
    };
    writeFileSync(`${keyDir}/localnet-state.json`, JSON.stringify(state, null, 2));
    log("localnet ready:", JSON.stringify(state));
    return;
  }
  // ---- borrower opens the loan
  const loan = pda.loan(borrower.publicKey, MINT, 0);
  const px = priceAccounts(m);
  const openIx = await program.methods
    .openLoan({ loanId: new BN(0), amountIn: new BN(c.toString()), principal: new BN(principal.toString()), termDays: 7, protection: null })
    .accountsStrict({
      payer: borrower.publicKey,
      borrower: borrower.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      px,
      borrowerToken: ata(borrower.publicKey, MINT, mintOwner),
      loan,
      loanVault: ata(loan, MINT, mintOwner),
      loanLock: pda.loanLock(s.market, borrower.publicKey),
      borrowerStats: pda.borrower(borrower.publicKey),
      blocked: pda.blocked(s.market, borrower.publicKey),
      backing: pda.backing(MINT),
      diamond: pda.diamondMarket(s.market),
      freshBudget: pda.freshBudget(),
      tokenProgram: mintOwner,
      associatedTokenProgram: ATA_PROGRAM,
      systemProgram: SystemProgram.programId,
      limits: pda.limits(),
    })
    .instruction();
  await send([openIx], [borrower]);
  let l = await program.account.loan.fetch(loan);
  log("loan opened: collateral", l.collateral.toString(), "principal", l.principal.toString(), "rate bps", l.rateBps);

  // ---- a whale really sells on PumpSwap: ~70% price crash
  const B = await tokenAmount(baseVault);
  const dump = (B * 83n) / 100n;
  await whaleSell(ctx, dump);
  log("whale sold", dump.toString(), "tokens; B now", (await tokenAmount(baseVault)).toString());

  const sellerBase0 = await tokenAmount(s.sellerBaseAta);
  const baseBefore = await tokenAmount(baseVault);
  const liqIx = await program.methods
    .liquidate(new BN(0)) // min_px_q64: none; the program's oracle anchor still applies (R4-1)
    .accountsStrict({
      keeper: deployer.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      backing: pda.backing(MINT),
      sale: saleAccounts(m, buyback),
      loan,
      diamond: pda.diamondMarket(s.market),
      loanVault: ata(loan, MINT, mintOwner),
      borrower: borrower.publicKey,
      borrowerToken: ata(borrower.publicKey, MINT, mintOwner),
      borrowerStats: pda.borrower(borrower.publicKey),
      freshBudget: pda.freshBudget(),
    })
    .instruction();
  // 35 accounts: a legacy tx exceeds 1,232 B, so keepers must use an address lookup
  // table (v0 transaction) for liquidate. Built before the keeper flow below: the newer
  // confirmation sample must be ≤ 15 s old when liquidate lands.
  const alt = await saleLookupTable(ctx, liqIx);
  // ---- keeper flow (H-1, R6-M1): observe twice (cranks), ≥ 2 s apart, observe again (flag)
  // in a later slot, then liquidate in a later slot with the real sell_v2 CPI. HARD/SOFT-1
  // confirm on the two newest confirmation-ring samples; the sale anchor is the median of
  // all three, each ≤ 30 s old.
  for (let i = 0; i < 2; i++) {
    await send([await crankIx()], [deployer], 200_000);
    await travel(3);
  }
  const flagIx = await program.methods.flagLiquidatable().accountsStrict({ px, loan, diamond: pda.diamondMarket(s.market) }).instruction();
  await send([flagIx], [deployer]);
  l = await program.account.loan.fetch(loan);
  log("observed twice ≥ 2 s apart, flagged:", JSON.stringify(l.breachKind));
  assert.ok(l.breachSince.toNumber() > 0, "breach recorded");
  await sleep(900);
  const { tx, size } = await sendV0([liqIx], alt, LIQUIDATE_CU_LIMIT);
  log("liquidate v0 tx size", size, "bytes");
  const l2 = await program.account.loan.fetch(loan);
  const baseAfter = await tokenAmount(baseVault);
  const sold = baseAfter - baseBefore; // tokens our sale put into the pump pool
  const returned = await tokenAmount(ata(borrower.publicKey, MINT, mintOwner));
  log("liquidated in", tx.meta.computeUnitsConsumed, "CU; status", JSON.stringify(l2.status), "principal", l2.principal.toString());
  assert.ok(tx.meta.logMessages.some((x) => x.includes("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [2]")), "sell_v2 CPI into the real pump AMM");
  assert.ok(sold > 0n && sold <= BigInt(l.collateral.toString()), "collateral sold into the pump pool");
  assert.equal(sold + returned, BigInt(l.collateral.toString()), "sold + returned == collateral");
  assert.equal(JSON.stringify(l2.status), '{"repaid":{}}', "hard liquidation repaid the debt");
  log("sold", sold.toString(), "tokens; returned", returned.toString(), "to the borrower");
  assert.equal(await tokenAmount(s.sellerBaseAta), sellerBase0, "seller base ATA back to its pre-sale balance");
  assert.equal(await tokenAmount(s.sellerWsolAta), 0n, "seller WSOL ATA re-created empty");
  assert.ok(tx.meta.computeUnitsConsumed * 10 <= LIQUIDATE_CU_LIMIT * 7, "≥ 30% CU headroom under LIQUIDATE_CU_LIMIT");

  // §6.11: compare with pump's own SellEvent (event CPI inner instruction)
  const ours = [...new EventParser(VOUCH_PROGRAM_ID, program.coder).parseLogs(tx.meta.logMessages)].find((e) => e.name === "liquidated").data;
  const sellEvent = pumpSellEvent(tx);
  assert.ok(sellEvent, "pump SellEvent emitted");
  const userOut = evField(sellEvent, "user_quote_amount_out", "userQuoteAmountOut");
  const minOut = evField(sellEvent, "min_quote_amount_out", "minQuoteAmountOut");
  const baseIn = evField(sellEvent, "base_amount_in", "baseAmountIn");
  const proceeds = evField(ours, "proceeds", "proceeds");
  assert.equal(userOut, proceeds, "VOUCH booked exactly pump's user_quote_amount_out");
  assert.equal(baseIn, evField(ours, "tokens_sold", "tokensSold"), "pump sold exactly our tokens");
  assert.ok(proceeds >= minOut, "proceeds ≥ on-chain min_out");
  // min_out = floor(EV(s)·(1e4 − 300)/1e4) inside the first 20 s of the breach: if our
  // on-chain quote EV(s) equals pump's actual output, min_out is exactly 97% of it
  assert.equal(minOut, (userOut * 9700n) / 10000n, "on-chain EV(s) == pump user_quote_amount_out (to the lamport)");
  log("SellEvent: base_in", baseIn.toString(), "user_quote_out", userOut.toString(), "min_out", minOut.toString(), "(slip budget", ((userOut - minOut) * 10000n / userOut).toString(), "bps)");
  log("OK: real PumpSwap sell_v2 liquidation passed on a mainnet fork");
}

main().catch((e) => {
  console.error(e);
  if (e.logs) console.error(e.logs.join("\n"));
  process.exit(1);
});
