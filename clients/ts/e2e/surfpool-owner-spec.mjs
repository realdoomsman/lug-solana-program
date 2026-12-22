// Owner-spec drills on a Surfpool mainnet fork (ops/lug/OWNER-SPEC.md): real pump AMM, real
// canonical pool, real sell_v2 liquidation. E2E_DRILL selects one drill per fresh fork:
//   young   – a coin that graduated 2 min ago is listed with no wait, borrows at 83% of the
//             exit value in the next slots from the FreshBudget, then rugs (one dump of 9× the pool's base reserve, −99%):
//             the shortfall is written off against FreshBudget first, insurance untouched;
//   selfdump – the borrower opens at the 83% limit on a seasoned coin, dumps the pool with the
//             rest of his bag to trigger his own sale: the sale still repays debt × (1 + π) or
//             at least the debt, lenders and insurance whole, attacker P&L printed;
//   rug     – the same loan on a coin ≥ 7 d old, then a −99% gap: proceeds < debt, the
//             shortfall goes through the §6.10 waterfall (insurance first), senior untouched;
//   slide   – review 9 R9-M1 / K-22: a maxed 83% loan, then a whale sells the price down
//             E2E_SLIDE_BPS_PER_S (default 1%/s; one sell every second) while the keeper cranks,
//             flags and tries `liquidate` every step: a HARD sale must land within seconds of
//             the trigger; up to 2%/s with no lender loss, faster with the shortfall of a sale
//             at the pool price (bag ≥ 85% of the debt at the sale); prints trigger → sale time,
//             proceeds / debt and the write-off;
//   holddump – K-22 below-debt floor on the mainnet listing (70/80/85/85, base_debt_cap 16 bps
//             of R, k 0.64): the attacker opens the largest loan the market allows, dumps his
//             second bag below the debt and HOLDS it through ≥ 3 keeper samples; the keeper sells
//             under the newest-sample − 25% floor (BadDebt booked); the attacker then buys the
//             pool back to its start: his SOL + tokens at the start price must end lower;
//   samedump – the same market: a HARD breach confirmed on prior slots with the bag above the
//             debt, then a same-slot dump below the debt in the keeper's sale transaction: the
//             sale is refused (no 25% branch on a same-slot price); alone it repays the debt;
//   dust    – a ≈ 0.025 SOL loan at 83% sold at the trigger by a real keeper sale with a
//             congested-slot priority fee: the keeper's share (≥ min(KEEPER_FEE_MIN, penalty))
//             pays for the liquidate transaction (net ≥ 0), the debt is repaid.
// Run via scripts/surfpool-e2e.sh --owner-spec.
import anchor from "@anchor-lang/core";
const { BN, EventParser } = anchor;
import { PublicKey, SystemProgram } from "@solana/web3.js";
const WSOL_MINT = new PublicKey("So11111111111111111111111111111111111111112");
const SPL_TOKEN_ID = new PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
import assert from "node:assert/strict";
import { ATA_PROGRAM, LIQUIDATE_CU_LIMIT, VOUCH_PROGRAM_ID, ata, pda, priceAccounts, saleAccounts } from "../dist/index.js";
import {
  MINT,
  SOL,
  TERMS,
  deployer,
  fundedBorrower,
  log,
  program,
  rpc,
  saleLookupTable,
  send,
  sendV0,
  setupMarket,
  newWhale,
  sellIx,
  sleep,
  tokenAmount,
  travel,
  whaleSell,
} from "./fork.mjs";

const DRILL = process.env.E2E_DRILL ?? "young";
const lamports = async (k) => BigInt((await program.provider.connection.getAccountInfo(k))?.lamports ?? 0);

function openIx(ctx, borrower, c, principal) {
  const { m, s, mintOwner } = ctx;
  const loan = pda.loan(borrower.publicKey, MINT, 0);
  return program.methods
    .openLoan({ loanId: new BN(0), amountIn: new BN(c.toString()), principal: new BN(principal.toString()), termDays: 7, protection: null })
    .accountsStrict({
      payer: borrower.publicKey,
      borrower: borrower.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      px: priceAccounts(m),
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
}

function liquidateIx(ctx, borrower) {
  const { m, s, buyback, mintOwner } = ctx;
  const loan = pda.loan(borrower.publicKey, MINT, 0);
  return program.methods
    .liquidate(new BN(0))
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
}

/** Largest principal the program accepts for `c` tokens (binary search by simulation). */
async function maxPrincipal(ctx, borrower, c, hi) {
  let lo = 20_000_000n; // MIN_PRINCIPAL
  while (hi - lo > 10_000n && hi - lo > hi / 1000n) {
    const mid = (lo + hi) / 2n;
    const ix = await openIx(ctx, borrower, c, mid);
    const { blockhash } = await program.provider.connection.getLatestBlockhash();
    const { Transaction, ComputeBudgetProgram } = await import("@solana/web3.js");
    const tx = new Transaction({ feePayer: borrower.publicKey, recentBlockhash: blockhash }).add(ComputeBudgetProgram.setComputeUnitLimit({ units: 400_000 }), ix);
    tx.sign(borrower);
    const r = await program.provider.connection.simulateTransaction(tx);
    if (r.value.err) hi = mid;
    else lo = mid;
  }
  return lo;
}

/** Keeper flow: two confirmation samples ≥ 2 s apart, flag in a later slot, liquidate (v0 + ALT). */
async function keeperLiquidate(ctx, borrower, microLamportsPerCu = 0) {
  const { m, s, crankIx } = ctx;
  const loan = pda.loan(borrower.publicKey, MINT, 0);
  const liq = await liquidateIx(ctx, borrower);
  const alt = await saleLookupTable(ctx, liq);
  for (let i = 0; i < 2; i++) {
    await send([await crankIx()], [deployer], 200_000);
    await travel(3);
  }
  const flag = await program.methods.flagLiquidatable().accountsStrict({ px: priceAccounts(m), loan, diamond: pda.diamondMarket(s.market) }).instruction();
  await send([flag], [deployer]);
  await sleep(900);
  const k0 = await lamports(deployer.publicKey);
  const { tx } = await sendV0([liq], alt, LIQUIDATE_CU_LIMIT, microLamportsPerCu);
  // the liquidate transaction alone: fee paid (base + priority) against the keeper share received
  const keeperNet = (await lamports(deployer.publicKey)) - k0;
  const events = [...new EventParser(VOUCH_PROGRAM_ID, program.coder).parseLogs(tx.meta.logMessages)];
  log("liquidate CU", tx.meta.computeUnitsConsumed, "tx fee", tx.meta.fee, "keeper net on the liquidate tx", keeperNet.toString(), "events", events.map((e) => e.name).join(","));
  assert.ok(tx.meta.computeUnitsConsumed * 10 <= LIQUIDATE_CU_LIMIT * 7, "≥ 30% CU headroom");
  return { tx, events, keeperNet, loan: await program.account.loan.fetch(loan) };
}

const trancheAssets = async () => {
  const p = await program.account.pool.fetch(pda.pool());
  return [BigInt(p.tranches[0].assets.toString()), BigInt(p.tranches[1].assets.toString())];
};

async function young() {
  // graduated 2 minutes ago; no seasoning, no TWAP ring beyond the listing observation
  const ctx = await setupMarket({ terms: TERMS.owner, graduatedAgeS: 120, season: false });
  const { borrower, c } = await fundedBorrower(ctx, 2.0);
  await send([await ctx.crankIx()], [deployer], 200_000);
  await sleep(900);
  // empty FreshBudget: young-coin loans are paused
  await assert.rejects(send([await openIx(ctx, borrower, c, 500_000_000n)], [borrower]), /FreshBudget|0x/, "young loan refused with an empty budget");
  // top up 2 SOL (any signer; the admin's top-up path)
  await program.methods
    .fundFreshBudget(new BN((2n * SOL).toString()))
    .accountsStrict({ funder: deployer.publicKey, pool: pda.pool(), freshBudget: pda.freshBudget(), systemProgram: SystemProgram.programId })
    .rpc();
  const max = await maxPrincipal(ctx, borrower, c, 2n * SOL);
  log("young coin: max principal on a 2 SOL (spot) bag =", Number(max) / 1e9, "SOL");
  assert.ok(max >= (2n * SOL * 75n) / 100n && max <= (2n * SOL * 83n) / 100n, "≈ 83% of the exit value");
  await send([await openIx(ctx, borrower, c, max)], [borrower]);
  const pool = await program.account.pool.fetch(pda.pool());
  assert.equal(BigInt(pool.youngDebt.toString()), max, "young debt counted");
  log("borrowed", Number(max) / 1e9, "SOL with zero seasoning; young_debt", pool.youngDebt.toString());
  // rug: one dump of 9× the pool's base reserve (price −99% in one transaction)
  const ins0 = await lamports(pda.insurance());
  const fresh0 = await lamports(pda.freshBudget());
  const [sen0] = await trancheAssets();
  await whaleSell(ctx, (BigInt(await tokenAmount(ctx.baseVault)) * 900n) / 100n);
  const { events, loan } = await keeperLiquidate(ctx, borrower);
  const bad = events.find((e) => e.name === "badDebt");
  assert.ok(bad, "shortfall written off");
  const fromFresh = BigInt((bad.data.fromFresh ?? bad.data.from_fresh).toString());
  log("rug: status", JSON.stringify(loan.status), "written off", bad.data.amount.toString(), "from FreshBudget", fromFresh.toString());
  assert.ok(fromFresh > 0n, "FreshBudget paid first");
  // insurance only ever gains here (its interest share of the sale); FreshBudget took the loss
  assert.ok((await lamports(pda.insurance())) >= ins0, "insurance not drawn for a young-coin loss");
  assert.ok((await lamports(pda.freshBudget())) < fresh0, "budget spent");
  const [sen1] = await trancheAssets();
  assert.ok(sen1 >= sen0, "senior untouched");
  log("OK young: zero-wait listing, 83% borrow, rug absorbed by FreshBudget");
}

async function selfdump() {
  const ctx = await setupMarket({ terms: TERMS.owner });
  // the attacker's bag: 2 SOL as collateral, plus 6% of the pool's base reserve to dump with
  // (price −11%: past the 90% trigger of a loan opened at 83%, short of the debt)
  const { borrower, c } = await fundedBorrower(ctx, 2.0);
  const extra = (BigInt(await tokenAmount(ctx.baseVault)) * 6n) / 100n;
  await rpc("surfnet_setTokenAccount", [borrower.publicKey.toBase58(), MINT.toBase58(), { amount: Number(c + extra) }, ctx.mintOwner.toBase58()]);
  await send([await ctx.crankIx()], [deployer], 200_000);
  await sleep(900);
  const max = await maxPrincipal(ctx, borrower, c, 2n * SOL);
  await send([await openIx(ctx, borrower, c, max)], [borrower]);
  const [sen0, jun0] = await trancheAssets();
  const ins0 = await lamports(pda.insurance());
  const sol0 = await lamports(borrower.publicKey);
  log("attacker borrowed", Number(max) / 1e9, "SOL at the 83% limit; dumping", extra.toString(), "tokens of his own");
  await whaleSell(ctx, extra);
  const { events, loan } = await keeperLiquidate(ctx, borrower);
  const liq = events.find((e) => e.name === "liquidated");
  assert.ok(liq, "sold");
  assert.ok(!events.find((e) => e.name === "badDebt"), "no shortfall: the sale covered the debt");
  const [sen1, jun1] = await trancheAssets();
  assert.ok(sen1 >= sen0 && jun1 >= jun0, "lenders whole (penalty share credited)");
  assert.ok((await lamports(pda.insurance())) >= ins0, "insurance not drawn");
  log("selfdump: status", JSON.stringify(loan.status), "penalty", liq.data.penalty.toString(), "surplus", liq.data.surplusLamports?.toString?.() ?? liq.data.surplus_lamports?.toString());
  log("attacker SOL change after loan + dump + sale (excl. the dump wallet):", Number((await lamports(borrower.publicKey)) - sol0) / 1e9);
  log("OK selfdump: a self-triggered sale at 83% repaid the debt; lenders and insurance whole");
}

async function rug() {
  const ctx = await setupMarket({ terms: TERMS.owner });
  const { borrower, c } = await fundedBorrower(ctx, 2.0);
  await send([await ctx.crankIx()], [deployer], 200_000);
  await sleep(900);
  const max = await maxPrincipal(ctx, borrower, c, 2n * SOL);
  await send([await openIx(ctx, borrower, c, max)], [borrower]);
  const [sen0] = await trancheAssets();
  const ins0 = await lamports(pda.insurance());
  await whaleSell(ctx, (BigInt(await tokenAmount(ctx.baseVault)) * 900n) / 100n);
  const { events } = await keeperLiquidate(ctx, borrower);
  const bad = events.find((e) => e.name === "badDebt");
  assert.ok(bad, "gap through the debt: shortfall written off");
  const fromIns = BigInt((bad.data.fromInsurance ?? bad.data.from_insurance).toString());
  log("rug: written off", bad.data.amount.toString(), "insurance paid", fromIns.toString());
  assert.ok(fromIns > 0n && (await lamports(pda.insurance())) < ins0, "insurance first");
  const [sen1] = await trancheAssets();
  assert.ok(sen1 >= sen0, "senior untouched while insurance covers it");
  log("OK rug: gap loss went to insurance, senior whole");
}

async function dust() {
  const ctx = await setupMarket({ terms: TERMS.owner });
  const { borrower, c } = await fundedBorrower(ctx, 0.03);
  await send([await ctx.crankIx()], [deployer], 200_000);
  await sleep(900);
  const max = await maxPrincipal(ctx, borrower, c, 30_000_000n);
  assert.ok(max >= 20_000_000n, "a 0.03 SOL bag borrows at least the 0.02 SOL minimum");
  await send([await openIx(ctx, borrower, c, max)], [borrower]);
  // −14%: past the 90% trigger of a loan opened at 83% of P_orig, still above the debt
  await whaleSell(ctx, (BigInt(await tokenAmount(ctx.baseVault)) * 8n) / 100n);
  // a congested-slot priority fee: 1,000,000 µlamports/CU × 300k CU = 0.0003 SOL (+ 5,000 base)
  const PRIORITY = Number(process.env.E2E_CU_PRICE ?? 1_000_000);
  const { events, loan, tx, keeperNet } = await keeperLiquidate(ctx, borrower, PRIORITY);
  const liq = events.find((e) => e.name === "liquidated");
  assert.ok(liq, "sold");
  const pen = BigInt(liq.data.penalty.toString());
  const fee = BigInt((liq.data.keeperFee ?? liq.data.keeper_fee).toString());
  assert.ok(fee >= (pen < 2_000_000n ? pen : 2_000_000n), "keeper share ≥ min(KEEPER_FEE_MIN 0.002 SOL, penalty)");
  assert.equal(JSON.stringify(loan.status), '{"repaid":{}}', "dust loan repaid by its sale");
  assert.ok(!events.find((e) => e.name === "badDebt"), "no shortfall");
  assert.ok(keeperNet >= 0n, `keeper pays more for the liquidate tx (${tx.meta.fee}) than it earns (${fee})`);
  log("dust: principal", Number(max) / 1e9, "SOL, penalty", Number(pen) / 1e9, "keeper fee", Number(fee) / 1e9, "SOL; liquidate tx fee", tx.meta.fee / 1e9, "SOL at", PRIORITY, "µlamports/CU; keeper net on the liquidate tx", Number(keeperNet) / 1e9, "SOL (cranks, flag and the per-market lookup table are separate keeper costs)");
  log("OK dust: a 0.02-SOL-class loan liquidates and pays its keeper");
}

async function slide() {
  const ctx = await setupMarket({ terms: TERMS.owner });
  const { m, s, crankIx } = ctx;
  const { borrower, c } = await fundedBorrower(ctx, 2.0);
  await send([await crankIx()], [deployer], 200_000);
  await sleep(900);
  const max = await maxPrincipal(ctx, borrower, c, 2n * SOL);
  await send([await openIx(ctx, borrower, c, max)], [borrower]);
  const loan = pda.loan(borrower.publicKey, MINT, 0);
  const liq = await liquidateIx(ctx, borrower);
  const alt = await saleLookupTable(ctx, liq);
  const flag = await program.methods.flagLiquidatable().accountsStrict({ px: priceAccounts(m), loan, diamond: pda.diamondMarket(s.market) }).instruction();
  const STEP_BPS = BigInt(process.env.E2E_SLIDE_BPS_PER_S ?? 100); // price drop per second
  const B0 = BigInt(await tokenAmount(ctx.baseVault));
  // a sell of q·B moves the price by 1/(1+q)²: q ≈ step/2 per step
  const whale = await newWhale(ctx, B0); // plenty
  const [sen0, jun0] = await trancheAssets();
  const ins0 = await lamports(pda.insurance());
  let tTrigger = null, sold = null, attempts = 0, reverts = 0;
  for (let i = 0; i < 40 && !sold; i++) {
    const t = Date.now();
    const B = BigInt(await tokenAmount(ctx.baseVault));
    await send([sellIx(ctx, whale, (B * STEP_BPS) / 20_000n)], [whale]);
    await send([await crankIx()], [deployer], 200_000);
    let l = await program.account.loan.fetch(loan);
    try {
      await send([flag], [deployer]);
      l = await program.account.loan.fetch(loan);
    } catch (_) { /* healthy */ }
    if (l.breachSince.toNumber() > 0) {
      tTrigger ??= Date.now();
      attempts++;
      try {
        const r = await sendV0([liq], alt, LIQUIDATE_CU_LIMIT);
        sold = r;
      } catch (e) {
        reverts++;
        const msg = String(e.message ?? e);
        log("step", i, "liquidate reverted:", (msg.match(/Error Code: (\w+)/) ?? [, msg.slice(0, 80)])[1]);
      }
    }
    const wait = 1000 - (Date.now() - t);
    if (wait > 0) await sleep(wait);
  }
  assert.ok(sold, `no HARD sale landed during the slide (${attempts} attempts, ${reverts} reverts)`);
  const events = [...new EventParser(VOUCH_PROGRAM_ID, program.coder).parseLogs(sold.tx.meta.logMessages)];
  const ev = events.find((e) => e.name === "liquidated").data;
  const proceeds = BigInt(ev.proceeds.toString());
  const repaid = BigInt((ev.debtRepaid ?? ev.debt_repaid).toString());
  const l2 = await program.account.loan.fetch(loan);
  const [sen1, jun1] = await trancheAssets();
  const lenderLoss = (sen0 + jun0) > (sen1 + jun1) ? (sen0 + jun0) - (sen1 + jun1) : 0n;
  log("slide", Number(STEP_BPS) / 100, "%/s: sale landed", ((Date.now() - tTrigger) / 1000).toFixed(1), "s after the first breach,", attempts, "attempts,", reverts, "reverts; proceeds / debt", (Number(proceeds) / Number(repaid)).toFixed(4), "; status", JSON.stringify(l2.status), "; lender loss", lenderLoss.toString(), "; insurance change", ((await lamports(pda.insurance())) - ins0).toString());
  const bad = events.find((e) => e.name === "badDebt");
  const lag = (Date.now() - tTrigger) / 1000;
  assert.ok(lag <= 8, `sale ${lag} s after the first breach`);
  if (STEP_BPS <= 200n) {
    assert.ok(!bad, "the sale covered the debt");
    assert.equal(JSON.stringify(l2.status), '{"repaid":{}}', "repaid");
    assert.equal(lenderLoss, 0n, "lenders whole");
  } else {
    // K-22: the sale lands at the pool price; any shortfall is that of a bag still worth ≥ 85% of the debt
    const written = bad ? BigInt(bad.data.amount.toString()) : 0n;
    log("slide write-off", written.toString(), "of debt", (repaid + written).toString());
    assert.ok(written * 100n <= (repaid + written) * 15n, "write-off within 15% of the debt");
  }
  log("OK slide: a HARD sale lands during a", Number(STEP_BPS) / 100, "%/s slide");
}

const R70 = { terms: TERMS.r70, baseDebtCapBps: 16, manipK: 6400 };

/** The attacker's loan: the largest the market lets one bag open (shrinks the bag until it opens). */
async function openLargest(ctx, valueSol) {
  for (let i = 0; i < 8; i++, valueSol *= 0.7) {
    const { borrower, c } = await fundedBorrower(ctx, valueSol);
    await send([await ctx.crankIx()], [deployer], 200_000);
    await sleep(900);
    const max = await maxPrincipal(ctx, borrower, c, BigInt(Math.ceil(valueSol * 1e9)));
    try {
      await send([await openIx(ctx, borrower, c, max)], [borrower]);
      return { borrower, c, max };
    } catch (e) {
      log("bag", valueSol.toFixed(4), "SOL does not open (", String(e.message ?? e).slice(0, 60), "); smaller");
    }
  }
  throw new Error("no loan opened");
}

const qeOf = async (ctx) => BigInt(await tokenAmount(ctx.quoteVault)) + (await program.provider.connection.getAccountInfo(ctx.ammPool)).data.readBigInt64LE(245);
const wsolOf = async (k) => { try { return BigInt(await tokenAmount(ata(k, WSOL_MINT, SPL_TOKEN_ID))); } catch (_) { return 0n; } };

async function holddump() {
  const ctx = await setupMarket(R70);
  const R = BigInt(await tokenAmount(ctx.quoteVault));
  const B0 = BigInt(await tokenAmount(ctx.baseVault));
  const Qe0 = await qeOf(ctx);
  // a bag ≈ 0.19% of R: at 70% about the market's Flex bound (≈ 0.13% of R, RiskDesk)
  const { borrower, c, max } = await openLargest(ctx, (Number(R) * 0.0019) / 1e9);
  log("R", Number(R) / 1e9, "SOL; attacker loan", Number(max) / 1e9, "SOL =", ((Number(max) / Number(R)) * 100).toFixed(4), "% of R");
  // the second bag: enough to take the pool ≈ 40% down (a sell of q·B moves the price by 1/(1+q)²)
  const extra = (B0 * 29n) / 100n;
  const dumper = await newWhale(ctx, extra);
  // attacker equity at the start price, after the open (its proceeds count) and before the dump
  const loanK = pda.loan(borrower.publicKey, MINT, 0);
  const pxNum = Qe0, pxDen = B0; // lamports per token at the start = Qe0 / B0
  const atStart = (t) => (t * pxNum) / pxDen;
  const debt0 = BigInt((await program.account.loan.fetch(loanK)).principal.toString());
  const e0 = (await lamports(borrower.publicKey)) + (await lamports(dumper.publicKey)) + (await wsolOf(dumper.publicKey)) + atStart(extra + c) - debt0;
  const [sen0, jun0] = await trancheAssets();
  const ins0 = await lamports(pda.insurance());
  // dump and hold: the price stays down through the keeper's samples
  const QeA = await qeOf(ctx), BA = BigInt(await tokenAmount(ctx.baseVault));
  await send([sellIx(ctx, dumper, extra)], [dumper]);
  const got = await wsolOf(dumper.publicKey);
  const gross = QeA - (QeA * BA) / (BA + extra);
  const feeBps = 10_000n - (got * 10_000n) / gross;
  log("dumped", extra.toString(), "tokens for", Number(got) / 1e9, "SOL; pool fee ≈", feeBps.toString(), "bps; holding through 3 samples");
  await ctx.keeperSamples();
  const { events, loan } = await keeperLiquidate(ctx, borrower);
  const liq = events.find((e) => e.name === "liquidated");
  assert.ok(liq, "sold");
  const bad = events.find((e) => e.name === "badDebt");
  assert.ok(bad, "the held dump took the bag below the debt: the sale wrote off a shortfall");
  const written = BigInt(bad.data.amount.toString());
  const debtAtSale = BigInt(liq.data.debtRepaid?.toString?.() ?? liq.data.debt_repaid.toString()) + written;
  assert.ok(written <= debtAtSale, "lender loss ≤ the debt");
  const [sen1, jun1] = await trancheAssets();
  const ins1 = await lamports(pda.insurance());
  log("sale: proceeds", liq.data.proceeds.toString(), "written off", written.toString(), "of", debtAtSale.toString(), "; insurance", (ins1 - ins0).toString(), "senior", (sen1 - sen0).toString(), "junior", (jun1 - jun0).toString(), "; loan", JSON.stringify(loan.status));
  // buy-back: restore the pool to its start (B0), at the constant product plus the pool fee
  const Qe1 = await qeOf(ctx), B1 = BigInt(await tokenAmount(ctx.baseVault));
  const bought = B1 > B0 ? B1 - B0 : 0n;
  const net = (Qe1 * B1) / B0 - Qe1;
  const buyCost = net + (net * feeBps) / 10_000n;
  const left = BigInt(await tokenAmount(ata(borrower.publicKey, MINT, ctx.mintOwner)));
  const e1 = (await lamports(borrower.publicKey)) + (await lamports(dumper.publicKey)) + (await wsolOf(dumper.publicKey)) - buyCost + atStart(left + bought);
  log("attacker equity at the start price: before", Number(e0) / 1e9, "after", Number(e1) / 1e9, "SOL; P&L", Number(e1 - e0) / 1e9, "(buy-back", Number(bought), "tokens for", Number(buyCost) / 1e9, "SOL)");
  assert.ok(e1 < e0, "the held dump paid the attacker");
  log("OK holddump: the below-debt sale landed, the loss was written off, the attacker lost");
}

async function samedump() {
  const ctx = await setupMarket(R70);
  const { m, s } = ctx;
  const R = BigInt(await tokenAmount(ctx.quoteVault));
  const { borrower } = await openLargest(ctx, (Number(R) * 0.0019) / 1e9);
  const loanK = pda.loan(borrower.publicKey, MINT, 0);
  const liq = await liquidateIx(ctx, borrower);
  const alt = await saleLookupTable(ctx, liq);
  const flag = await program.methods.flagLiquidatable().accountsStrict({ px: priceAccounts(m), loan: loanK, diamond: pda.diamondMarket(s.market) }).instruction();
  const whale = await newWhale(ctx, BigInt(await tokenAmount(ctx.baseVault)));
  // step down 2% at a time until the flag records a HARD breach (sold at 85%, debt at 100%)
  for (let i = 0; ; i++) {
    assert.ok(i < 40, "never breached");
    const B = BigInt(await tokenAmount(ctx.baseVault));
    await send([sellIx(ctx, whale, B / 100n)], [whale]);
    await ctx.keeperSamples();
    try { await send([flag], [deployer]); } catch (_) { /* healthy */ }
    const l = await program.account.loan.fetch(loanK);
    if (l.breachSince.toNumber() > 0 && JSON.stringify(l.breachKind).includes("hard")) break;
  }
  await sleep(900);
  const c0 = BigInt((await program.account.loan.fetch(loanK)).collateral.toString());
  // the dump in the keeper's own sale transaction: −36% (q = 0.25)
  const dump = BigInt(await tokenAmount(ctx.baseVault)) / 4n;
  await assert.rejects(sendV0([sellIx(ctx, whale, dump), liq], alt, LIQUIDATE_CU_LIMIT + 100_000, 0, [whale]), /Slippage|0x1774|custom program error/, "a same-slot dump below the debt sold");
  assert.equal(BigInt((await program.account.loan.fetch(loanK)).collateral.toString()), c0, "nothing sold");
  log("same-slot dump + sale: refused");
  const { events } = await keeperLiquidate(ctx, borrower);
  assert.ok(events.find((e) => e.name === "liquidated"), "sold");
  assert.ok(!events.find((e) => e.name === "badDebt"), "the sale without the dump repays the debt");
  log("OK samedump: a same-slot dump does not open the below-debt floor; the honest sale repays the debt");
}

const drills = { young, selfdump, rug, dust, slide, holddump, samedump };
(drills[DRILL] ?? (() => { throw new Error(`unknown drill ${DRILL}`); }))().catch((e) => {
  console.error(e);
  if (e.logs) console.error(e.logs.join("\n"));
  process.exit(1);
});
