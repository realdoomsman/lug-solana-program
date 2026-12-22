// Diamond (SPEC §3.6) end-to-end on a Surfpool mainnet fork (setup in fork.mjs):
//   A. open_diamond → maturity + 24 h grace (time travel) → mark_diamond_default → one keeper
//      slice through the real pump sell_v2 CPI (v0 tx + ALT): debt × 1.08 sold, the rest
//      returned to the borrower in the same tx, proceeds == pump's own SellEvent.
//   B. open_diamond → a whale really dumps the pool ~70% → no price path exists (Flex flag
//      cannot load the loan, no default before maturity, no slice) → the borrower repays and
//      close_diamond returns 100% of the collateral.
// Run via program/scripts/surfpool-e2e.sh.
import anchor from "@anchor-lang/core";
const { BN, EventParser } = anchor;
import { SystemProgram } from "@solana/web3.js";
import assert from "node:assert/strict";
import {
  ATA_PROGRAM,
  DIAMOND,
  LIQUIDATE_CU_LIMIT,
  VOUCH_PROGRAM_ID,
  ata,
  diamondFee,
  pda,
  priceAccounts,
  saleAccounts,
} from "../dist/index.js";
import {
  MINT,
  clockTs,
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
  tokenAmount,
  travel,
  whaleSell,
} from "./fork.mjs";

/** Run `attempt` (a send) and require it to fail with `needle` in its message or logs. */
async function expectFail(attempt, needle) {
  try {
    await attempt();
  } catch (e) {
    const text = `${e.message}\n${(e.transactionLogs ?? e.logs ?? []).join("\n")}`;
    assert.ok(text.includes(needle), `expected ${needle}, got:\n${text}`);
    return;
  }
  assert.fail(`expected failure ${needle}`);
}

async function main() {
  const ctx = await setupMarket();
  const { m, s, buyback, mintOwner, baseVault, crankIx, crankRing, keeperSamples } = ctx;
  const px = priceAccounts(m);
  const dm = pda.diamondMarket(s.market);
  const book = pda.diamondBook();

  // ---- Diamond's floor proofs need π ≤ 8% (review 9 R9-I2): the admin lowers the default
  // penalty first, keeping every other parameter as it is
  const cfg = await program.account.config.fetch(pda.config());
  const pool = await program.account.pool.fetch(pda.pool());
  await program.methods
    .setParams({
      lenderShareBps: pool.lenderShareBps,
      insuranceShareBps: pool.insuranceShareBps,
      treasuryShareBps: pool.treasuryShareBps,
      rate: pool.rate,
      utilCapBps: pool.utilCapBps,
      juniorMinBps: pool.juniorMinBps,
      juniorWeightBps: pool.juniorWeightBps,
      originationBps: cfg.originationBps,
      penaltyBps: 800,
      maxLoan: cfg.maxLoan,
      maxBook: cfg.maxBook,
      outsideLpEnabled: cfg.outsideLpEnabled,
      teamRegistryHash: cfg.teamRegistryHash,
    })
    .accountsStrict({ admin: deployer.publicKey, config: pda.config(), pool: pda.pool() })
    .rpc();
  log("default penalty lowered to 8% for Diamond");

  // ---- the admin raise path turns Diamond on (off by default)
  await program.methods.setDiamondBook(DIAMOND.BOOK_MAX_BPS).accountsStrict({ authority: deployer.publicKey, config: pda.config(), book, systemProgram: SystemProgram.programId }).rpc();
  await program.methods
    .raiseDiamond({ enabled: true, ltvBps: DIAMOND.MAX_LTV_BPS, maxTermDays: DIAMOND.MAX_TERM_DAYS, feeBps7d: DIAMOND.FEE_FLOOR_BPS, feeMinLamports: new BN(DIAMOND.FEE_MIN_LAMPORTS.toString()) })
    .accountsStrict({ admin: deployer.publicKey, config: pda.config(), market: s.market, diamond: dm, systemProgram: SystemProgram.programId })
    .rpc();
  log("Diamond enabled on the market (book cap 20%)");

  const openIx = (b, loanId, c, principal, termDays) => {
    const loan = pda.diamondLoan(b.publicKey, MINT, loanId);
    return program.methods
      .openDiamond({ loanId: new BN(loanId), amountIn: new BN(c.toString()), principal: new BN(principal.toString()), termDays, maxFee: new BN(10_000_000) })
      .accountsStrict({
        borrower: b.publicKey,
        config: pda.config(),
        pool: pda.pool(),
        poolVault: pda.poolVault(),
        insurance: pda.insurance(),
        treasury: pda.treasury(),
        px,
        borrowerToken: ata(b.publicKey, MINT, mintOwner),
        book,
        diamond: dm,
        loan,
        loanVault: ata(loan, MINT, mintOwner),
        loanLock: pda.loanLock(s.market, b.publicKey),
        borrowerStats: pda.borrower(b.publicKey),
        blocked: pda.blocked(s.market, b.publicKey),
        backing: pda.backing(MINT),
        tokenProgram: mintOwner,
        associatedTokenProgram: ATA_PROGRAM,
        systemProgram: SystemProgram.programId,
        limits: pda.limits(),
      })
      .instruction();
  };
  const closeIx = (b, loan) =>
    program.methods
      .closeDiamond()
      .accountsStrict({
        closer: b.publicKey,
        borrower: b.publicKey,
        market: s.market,
        diamond: dm,
        loan,
        loanLock: pda.loanLock(s.market, b.publicKey),
        loanVault: ata(loan, MINT, mintOwner),
        borrowerToken: ata(b.publicKey, MINT, mintOwner),
        mint: MINT,
        rentPayer: b.publicKey,
        tokenProgram: mintOwner,
      })
      .instruction();
  const markIx = (loan) => program.methods.markDiamondDefault().accountsStrict({ pool: pda.pool(), book, loan }).instruction();
  const sliceIx = (b, loan) =>
    program.methods
      .sellDiamondSlice(new BN(0))
      .accountsStrict({
        keeper: deployer.publicKey,
        config: pda.config(),
        pool: pda.pool(),
        poolVault: pda.poolVault(),
        insurance: pda.insurance(),
        backing: pda.backing(MINT),
        sale: saleAccounts(m, buyback),
        diamond: dm,
        book,
        loan,
        loanVault: ata(loan, MINT, mintOwner),
        borrower: b.publicKey,
        borrowerToken: ata(b.publicKey, MINT, mintOwner),
        treasury: pda.treasury(),
        borrowerStats: pda.borrower(b.publicKey),
      })
      .instruction();
  const PRINCIPAL = 2n * 1_000_000_000n;

  // ===================================================================== case A: default + slice
  const A = await fundedBorrower(ctx, 10);
  await send([await crankIx()], [deployer], 200_000);
  await travel(1);
  await send([await openIx(A.borrower, 0, A.c, PRINCIPAL, 1)], [A.borrower]);
  const loanA = pda.diamondLoan(A.borrower.publicKey, MINT, 0);
  let la = await program.account.diamondLoan.fetch(loanA);
  assert.equal(la.feePaid.toString(), diamondFee(PRINCIPAL, DIAMOND.FEE_FLOOR_BPS, DIAMOND.FEE_MIN_LAMPORTS, 1).toString(), "upfront fee");
  log("A: Diamond loan opened, collateral", la.collateral.toString(), "fee", la.feePaid.toString());
  // a Flex instruction cannot even load a Diamond loan
  const flagA = await program.methods.flagLiquidatable().accountsStrict({ px, loan: loanA, diamond: dm }).instruction();
  await expectFail(() => send([flagA], [deployer]), "AccountDiscriminatorMismatch");
  // maturity (1 d) + grace (24 h), then fresh TWAP30 from keeper cranks
  await travel(la.termEnd.toNumber() + DIAMOND.GRACE_S - (await clockTs()) + 30);
  await crankRing(36);
  await send([await markIx(loanA)], [deployer]);
  la = await program.account.diamondLoan.fetch(loanA);
  assert.equal(JSON.stringify(la.status), '{"defaulted":{}}');
  log("A: defaulted after maturity + grace");
  const sIx = await sliceIx(A.borrower, loanA);
  const alt = await saleLookupTable(ctx, sIx);
  // the keeper's cadence: three fresh confirmation samples, then the slice
  await keeperSamples();
  const baseBefore = await tokenAmount(baseVault);
  const { tx, size } = await sendV0([sIx], alt, LIQUIDATE_CU_LIMIT);
  const sold = (await tokenAmount(baseVault)) - baseBefore;
  const returned = await tokenAmount(ata(A.borrower.publicKey, MINT, mintOwner));
  la = await program.account.diamondLoan.fetch(loanA);
  log("A: slice v0 tx", size, "bytes,", tx.meta.computeUnitsConsumed, "CU; status", JSON.stringify(la.status));
  assert.ok(tx.meta.logMessages.some((x) => x.includes("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [2]")), "sell_v2 CPI into the real pump AMM");
  assert.equal(JSON.stringify(la.status), '{"repaid":{}}', "one slice covered debt × 1.08");
  assert.equal(sold + returned, A.c, "sold + returned == collateral");
  assert.ok(returned > (A.c * 7n) / 10n, "≈ 79% of the tokens returned");
  assert.ok(tx.meta.computeUnitsConsumed * 10 <= LIQUIDATE_CU_LIMIT * 7, "≥ 30% CU headroom");
  const ours = [...new EventParser(VOUCH_PROGRAM_ID, program.coder).parseLogs(tx.meta.logMessages)].find((e) => e.name === "diamondSliceSold").data;
  const sellEvent = pumpSellEvent(tx);
  assert.ok(sellEvent, "pump SellEvent emitted");
  assert.equal(evField(sellEvent, "user_quote_amount_out", "userQuoteAmountOut"), evField(ours, "proceeds", "proceeds"), "VOUCH booked pump's user_quote_amount_out");
  assert.equal(evField(sellEvent, "base_amount_in", "baseAmountIn"), sold, "pump sold exactly our tokens");
  assert.equal(evField(ours, "debt_repaid", "debtRepaid"), PRINCIPAL);
  assert.equal(evField(ours, "penalty", "penalty"), (PRINCIPAL * 8n) / 100n, "8% penalty frozen at open");
  await send([await closeIx(A.borrower, loanA)], [A.borrower]);
  log("A: OK, real PumpSwap sell_v2 Diamond default slice on a mainnet fork");

  // ===================================================================== case B: crash, no liquidation
  const B = await fundedBorrower(ctx, 10);
  await send([await crankIx()], [deployer], 200_000);
  await travel(1);
  await send([await openIx(B.borrower, 0, B.c, PRINCIPAL, 7)], [B.borrower]);
  const loanB = pda.diamondLoan(B.borrower.publicKey, MINT, 0);
  const dump = ((await tokenAmount(baseVault)) * 83n) / 100n;
  await whaleSell(ctx, dump);
  await send([await crankIx()], [deployer], 200_000);
  await travel(3);
  log("B: whale dumped", dump.toString(), "tokens (≈ −70%)");
  const flagB = await program.methods.flagLiquidatable().accountsStrict({ px, loan: loanB, diamond: dm }).instruction();
  await expectFail(() => send([flagB], [deployer]), "AccountDiscriminatorMismatch");
  const markB = await markIx(loanB);
  await expectFail(() => send([markB], [deployer]), "NotMatured");
  // a slice needs the lookup table (33 accounts); the loan is not defaulted, so it is refused
  const sliceB = await sliceIx(B.borrower, loanB);
  await expectFail(() => sendV0([sliceB], alt, LIQUIDATE_CU_LIMIT), "BadLoanStatus");
  const repayIx = await program.methods
    .repayDiamond(new BN(PRINCIPAL.toString()))
    .accountsStrict({
      payer: B.borrower.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      backing: pda.backing(MINT),
      market: s.market,
      diamond: dm,
      book,
      loan: loanB,
      borrowerStats: pda.borrower(B.borrower.publicKey),
      systemProgram: SystemProgram.programId,
    })
    .instruction();
  await send([repayIx, await closeIx(B.borrower, loanB)], [B.borrower]);
  assert.equal(await tokenAmount(ata(B.borrower.publicKey, MINT, mintOwner)), B.c, "100% of the collateral back after the crash");
  const book1 = await program.account.diamondBook.fetch(book);
  assert.equal(book1.principal.toString(), "0");
  log("B: OK, no price path at −70%; repaid and got every token back");
}

main().catch((e) => {
  console.error(e);
  if (e.logs) console.error(e.logs.join("\n"));
  process.exit(1);
});
