// Fork rehearsal of the Limits upgrade against cloned MAINNET state (ops/mainnet/upgrades/limits/RUNBOOK.md §4).
// The Surfpool forks mainnet: the live program, Config, Pool, every Market/Oracle/Loan and the Squads multisigs are
// fetched read-only from mainnet and every write stays local. The orchestrator (ops/mainnet/upgrades/limits/fork-rehearsal.sh)
// runs the Squads steps (buffer, upgrade, set_limits, guardian pause) with lug-admin and calls these phases:
//
//   node e2e/surfpool-mainnet-limits.mjs rent-gap               once, first: tops up the fork's rent gap (forkRentGap)
//   node e2e/surfpool-mainnet-limits.mjs snapshot <out.json>    every program account (keys listed read-only from
//                                                               MAINNET_RPC) as the fork holds it
//   node e2e/surfpool-mainnet-limits.mjs verify <snap.json>     after the upgrade: every account byte-identical and
//                                                               decodable with this IDL (no migration needed)
//   node e2e/surfpool-mainnet-limits.mjs pick <snap.json>       prints MINT=<mint>: the active listed coin with the most SOL in
//                                                               its pool, preferring coins ≥ 7 d past graduation (no young gate)
//   node e2e/surfpool-mainnet-limits.mjs probe <label> <out.json>
//                                                               the largest open_loan principal on MINT (simulated, a
//                                                               fresh borrower at PROBE_LTV) and the error just above
//   node e2e/surfpool-mainnet-limits.mjs expect-open-fails <ErrorName>
//   node e2e/surfpool-mainnet-limits.mjs old-client             open_loan without `limits` (an un-updated client) is refused
//   node e2e/surfpool-mainnet-limits.mjs open-repay <lamports>  opens a loan of exactly <lamports>, then repays it in full
//   node e2e/surfpool-mainnet-limits.mjs liquidate <lamports>   opens a loan, a whale dumps 83% of the pool's tokens,
//                                                               keeper flow (cranks, flag) and a HARD liquidate via sell_v2
//
// Env: SURFPOOL_RPC, MAINNET_RPC (read-only, snapshot only), MINT (a listed coin), DEPLOYER_KEYPAIR (on the fork: a
// keeper key from Config.keepers; it pays fees and is the liquidating keeper), PROBE_LTV (default 0.6).
import anchor from "@anchor-lang/core";
const { BN } = anchor;
import { ComputeBudgetProgram, Connection, Keypair, PublicKey, SystemProgram, TransactionMessage, VersionedTransaction } from "@solana/web3.js";
import { readFileSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";
import {
  AMM_FEE_CONFIG,
  AMM_GLOBAL_CONFIG,
  ATA_PROGRAM,
  IDL,
  LIQUIDATE_CU_LIMIT,
  SPL_TOKEN,
  VOUCH_PROGRAM_ID,
  WSOL,
  ata,
  pda,
  priceAccounts,
  saleAccounts,
  sellerAccounts,
} from "../dist/index.js";
import { MINT, conn, createAtaIx, deployer, fund, log, program, rpc, saleLookupTable, send, sendV0, sleep, tokenAmount, travel, whaleSell } from "./fork.mjs";

const [phase, arg1, arg2] = process.argv.slice(2);
const PROBE_LTV = Number(process.env.PROBE_LTV ?? "0.6");
const MIN_PRINCIPAL = 20_000_000n;

// ------------------------------------------------------------------ accounts and helpers

async function marketCtx() {
  const market = pda.market(MINT);
  const mk = await program.account.market.fetch(market);
  const m = { mint: MINT, mintOwner: mk.mintOwner, ammPool: mk.ammPool, baseVault: mk.baseVault, quoteVault: mk.quoteVault };
  const poolInfo = await conn.getAccountInfo(mk.ammPool);
  const gc = await conn.getAccountInfo(AMM_GLOBAL_CONFIG);
  const buyback = ata(new PublicKey(gc.data.subarray(643, 675)), WSOL, SPL_TOKEN);
  const crankIx = () =>
    program.methods
      .crankPrices()
      .accountsStrict({ ammGlobal: AMM_GLOBAL_CONFIG, ammFeeConfig: AMM_FEE_CONFIG })
      .remainingAccounts([
        { pubkey: market, isSigner: false, isWritable: true },
        { pubkey: pda.oracle(market), isSigner: false, isWritable: true },
        { pubkey: mk.ammPool, isSigner: false, isWritable: false },
        { pubkey: mk.baseVault, isSigner: false, isWritable: false },
        { pubkey: mk.quoteVault, isSigner: false, isWritable: false },
        { pubkey: MINT, isSigner: false, isWritable: false },
      ])
      .instruction();
  return { mk, market, m, s: sellerAccounts(MINT, mk.mintOwner), poolInfo, buyback, mintOwner: mk.mintOwner, baseVault: mk.baseVault, quoteVault: mk.quoteVault, ammPool: mk.ammPool, crankIx };
}

/** A fresh observation pair: one crank, a minute of clock, another crank, then a new slot. */
async function fresh(ctx) {
  await send([await ctx.crankIx()], [deployer], 200_000);
  await travel(61);
  await send([await ctx.crankIx()], [deployer], 200_000);
  await sleep(1200);
}

/** Tokens worth ≈ `lamports` at spot (the pool's effective quote reserve). */
async function tokensFor(ctx, lamports) {
  const B = await tokenAmount(ctx.baseVault);
  const qe = BigInt(await tokenAmount(ctx.quoteVault)) + ctx.poolInfo.data.readBigInt64LE(245);
  return (lamports * B) / qe;
}
async function setTokens(ctx, owner, amount) {
  await rpc("surfnet_setTokenAccount", [owner.toBase58(), MINT.toBase58(), { amount: Number(amount) }, ctx.mintOwner.toBase58()]);
}
async function newBorrower(ctx) {
  const b = Keypair.generate();
  await fund(b.publicKey, 50);
  await send([createAtaIx(b.publicKey, b.publicKey, MINT, ctx.mintOwner)], [b]);
  return b;
}

function openIx(ctx, borrower, c, principal, { withLimits = true } = {}) {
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
      px: priceAccounts(ctx.m),
      borrowerToken: ata(borrower.publicKey, MINT, ctx.mintOwner),
      loan,
      loanVault: ata(loan, MINT, ctx.mintOwner),
      loanLock: pda.loanLock(ctx.market, borrower.publicKey),
      borrowerStats: pda.borrower(borrower.publicKey),
      blocked: pda.blocked(ctx.market, borrower.publicKey),
      backing: pda.backing(MINT),
      diamond: pda.diamondMarket(ctx.market),
      freshBudget: pda.freshBudget(),
      tokenProgram: ctx.mintOwner,
      associatedTokenProgram: ATA_PROGRAM,
      systemProgram: SystemProgram.programId,
      limits: pda.limits(),
    })
    .instruction()
    .then((ix) => {
      if (!withLimits) ix.keys.pop();
      return ix;
    });
}

async function simulate(ixs, signers) {
  const { blockhash } = await conn.getLatestBlockhash("confirmed");
  const msg = new TransactionMessage({ payerKey: signers[0].publicKey, recentBlockhash: blockhash, instructions: [ComputeBudgetProgram.setComputeUnitLimit({ units: 400_000 }), ...ixs] }).compileToV0Message();
  const tx = new VersionedTransaction(msg);
  tx.sign(signers);
  return (await conn.simulateTransaction(tx, { sigVerify: false, replaceRecentBlockhash: true, commitment: "confirmed" })).value;
}
const errName = (r) => (r.logs ?? []).map((l) => l.match(/Error Code: (\w+)/)?.[1]).find(Boolean) ?? (r.err ? JSON.stringify(r.err) : null);

let lastLogs = [];
/** Simulate an open of `p` by `b` with collateral worth p / PROBE_LTV; null = it would land. */
async function tryOpen(ctx, b, p) {
  const c = await tokensFor(ctx, (p * 1000n) / BigInt(Math.round(PROBE_LTV * 1000)));
  await setTokens(ctx, b.publicKey, c);
  const r = await simulate([await openIx(ctx, b, c, p)], [b]);
  lastLogs = r.logs ?? [];
  return r.err ? errName(r) : null;
}

async function readLimits() {
  const info = await conn.getAccountInfo(pda.limits(), "confirmed");
  return info && info.owner.equals(VOUCH_PROGRAM_ID) ? program.coder.accounts.decode("limits", info.data) : null;
}

// ------------------------------------------------------------------ phases

/**
 * A Surfpool prices rent above mainnet (lamports per byte), so cloned accounts hold less than the fork's rent-exempt
 * minimum. The program checks the pool vault against that minimum (`check_vault`: vault ≥ rent + idle) and counts
 * insurance / FreshBudget above it (`spendable`), so each system PDA gets the difference added: what it holds above
 * rent stays mainnet's. Program-owned and seller accounts get the same difference for their size, so writes keep
 * them rent-exempt. Only lamports change; data and owners stay as cloned.
 */
async function forkRentGap(main, programKeys) {
  const gap = async (size) => BigInt(await conn.getMinimumBalanceForRentExemption(size)) - BigInt(await main.getMinimumBalanceForRentExemption(size));
  const targets = [pda.poolVault(), pda.insurance(), pda.treasury(), pda.freshBudget(), ...programKeys];
  for (const k of programKeys) {
    const info = await conn.getAccountInfo(k, "confirmed");
    if (info && accountKind(info.data) === "Market") {
      const mk = program.coder.accounts.decode("market", info.data);
      const s = sellerAccounts(mk.mint, mk.mintOwner);
      targets.push(s.seller, s.sellerBaseAta, s.sellerWsolAta, s.sellerUva);
    }
  }
  let n = 0;
  for (const k of targets) {
    const info = await conn.getAccountInfo(k, "confirmed");
    if (!info) continue;
    const d = await gap(info.data.length);
    if (d <= 0n) continue;
    await rpc("surfnet_setAccount", [k.toBase58(), { lamports: Number(BigInt(info.lamports) + d) }]);
    const after = await conn.getAccountInfo(k, "confirmed");
    assert.ok(after.data.equals(info.data) && after.owner.equals(info.owner), `${k.toBase58()}: setAccount changed more than lamports`);
    n++;
  }
  log(`fork rent gap: ${n} accounts topped up by (fork rent − mainnet rent) for their size; fork rent(0) ${await conn.getMinimumBalanceForRentExemption(0)}, mainnet ${await main.getMinimumBalanceForRentExemption(0)}`);
}

async function programKeys(main) {
  assert.ok(process.env.MAINNET_RPC, "MAINNET_RPC (read-only) lists the program's accounts");
  return (await main.getProgramAccounts(VOUCH_PROGRAM_ID, { dataSlice: { offset: 0, length: 0 } })).map((x) => x.pubkey);
}

async function rentGap() {
  const main = new Connection(process.env.MAINNET_RPC, "confirmed");
  await forkRentGap(main, await programKeys(main));
}

async function snapshot(out) {
  const keys = await programKeys(new Connection(process.env.MAINNET_RPC, "confirmed"));
  const accounts = {};
  for (let i = 0; i < keys.length; i += 100) {
    const batch = keys.slice(i, i + 100);
    const infos = await conn.getMultipleAccountsInfo(batch, "confirmed");
    batch.forEach((k, j) => {
      const a = infos[j];
      if (a) accounts[k.toBase58()] = { owner: a.owner.toBase58(), lamports: a.lamports, data: a.data.toString("base64") };
    });
  }
  writeFileSync(out, JSON.stringify({ programId: VOUCH_PROGRAM_ID.toBase58(), takenAt: new Date().toISOString(), accounts }, null, 1));
  const kinds = {};
  for (const a of Object.values(accounts)) {
    const k = accountKind(Buffer.from(a.data, "base64"));
    kinds[k] = (kinds[k] ?? 0) + 1;
  }
  log(`snapshot: ${Object.keys(accounts).length} program accounts on the fork (${JSON.stringify(kinds)}) → ${out}`);
}

function accountKind(data) {
  const d = [...data.subarray(0, 8)].join(",");
  return IDL.accounts.find((x) => x.discriminator.join(",") === d)?.name ?? "unknown";
}

async function verify(file) {
  const snap = JSON.parse(readFileSync(file, "utf8"));
  const keys = Object.keys(snap.accounts).map((k) => new PublicKey(k));
  let same = 0, decoded = 0;
  const kinds = {};
  for (let i = 0; i < keys.length; i += 100) {
    const batch = keys.slice(i, i + 100);
    const infos = await conn.getMultipleAccountsInfo(batch, "confirmed");
    batch.forEach((k, j) => {
      const before = snap.accounts[k.toBase58()];
      const a = infos[j];
      assert.ok(a, `${k.toBase58()} disappeared`);
      assert.equal(a.data.toString("base64"), before.data, `${k.toBase58()} data changed across the upgrade`);
      assert.equal(a.lamports, before.lamports, `${k.toBase58()} lamports changed across the upgrade`);
      same++;
      const kind = accountKind(a.data);
      assert.notEqual(kind, "unknown", `${k.toBase58()}: no account type of the new IDL has its discriminator`);
      const name = kind.charAt(0).toLowerCase() + kind.slice(1);
      try {
        program.coder.accounts.decode(name, a.data);
        decoded++;
      } catch (e) {
        // zero-copy accounts (the Oracle ring) are byte-compared only
        if (kind !== "Oracle") throw new Error(`${k.toBase58()} (${kind}) does not decode with the new IDL: ${e.message}`);
      }
      kinds[kind] = (kinds[kind] ?? 0) + 1;
    });
  }
  log(`verify: ${same} accounts byte-identical after the upgrade, ${decoded} decoded with the new IDL (${JSON.stringify(kinds)})`);
  const cfg = await program.account.config.fetch(pda.config());
  const pool = await program.account.pool.fetch(pda.pool());
  log(`Config.admin ${cfg.admin.toBase58()}, pause_flags ${cfg.pauseFlags}; Pool assets S ${pool.tranches[0].assets} J ${pool.tranches[1].assets}, principal ${pool.totalPrincipal}`);
  assert.equal(await readLimits(), null, "no Limits PDA yet: the launch defaults apply");
}

async function pick(file) {
  const snap = JSON.parse(readFileSync(file, "utf8"));
  const now = Math.floor(Date.now() / 1000);
  const rows = [];
  for (const [k, a] of Object.entries(snap.accounts)) {
    const data = Buffer.from(a.data, "base64");
    if (accountKind(data) !== "Market") continue;
    const mk = program.coder.accounts.decode("market", data);
    if (Object.keys(mk.status)[0] !== "active") continue;
    rows.push({ market: k, mint: mk.mint.toBase58(), quote: BigInt(await tokenAmount(mk.quoteVault)), old: now - mk.graduatedAt.toNumber() >= 7 * 86_400, debt: mk.totalDebt.toString() });
  }
  assert.ok(rows.length, "no active market in the snapshot");
  rows.sort((x, y) => (x.old !== y.old ? (x.old ? -1 : 1) : x.quote > y.quote ? -1 : 1));
  for (const r of rows) log(`market ${r.mint}: pool ${(Number(r.quote) / 1e9).toFixed(1)} SOL, ${r.old ? "≥ 7 d" : "young"}, debt ${r.debt}`);
  console.log(`MINT=${rows[0].mint}`);
  if (rows[1]) console.log(`MINT2=${rows[1].mint}`);
}

async function probe(label, out) {
  const ctx = await marketCtx();
  await fresh(ctx);
  const b = await newBorrower(ctx);
  const limits = await readLimits();
  let lo = 0n, hi = 50n * 1_000_000_000n;
  let errAtHi = await tryOpen(ctx, b, hi);
  if (!errAtHi) throw new Error("even 50 SOL opens: widen the probe");
  const atMin = await tryOpen(ctx, b, MIN_PRINCIPAL);
  if (atMin) throw new Error(`the minimum principal does not open: ${atMin}\n${lastLogs.slice(-8).join("\n")}`);
  lo = MIN_PRINCIPAL;
  while (hi - lo > 1_000_000n) {
    const mid = (lo + hi) / 2n;
    const e = await tryOpen(ctx, b, mid);
    if (e) { hi = mid; errAtHi = e; } else lo = mid;
  }
  const pool = await program.account.pool.fetch(pda.pool());
  const equity = BigInt(pool.tranches[0].assets.toString()) + BigInt(pool.tranches[1].assets.toString());
  const res = {
    label, mint: MINT.toBase58(), maxPrincipal: lo.toString(), bindsAbove: errAtHi,
    limits: limits ? Object.fromEntries(Object.entries(limits).filter(([k]) => k !== "reserved").map(([k, v]) => [k, Number(v)])) : "launch defaults (no Limits PDA)",
    poolEquity: equity.toString(), marketDebt: ctx.mk.totalDebt.toString(), marketDebtCapLastOpen: ctx.mk.debtCap.toString(),
    quoteReserve: (await tokenAmount(ctx.quoteVault)).toString(),
  };
  writeFileSync(out, JSON.stringify(res, null, 1));
  log(`probe ${label}: max principal ${(Number(lo) / 1e9).toFixed(4)} SOL, above it: ${errAtHi}; pool equity ${(Number(equity) / 1e9).toFixed(3)} SOL`);
}

async function expectOpenFails(needle) {
  const ctx = await marketCtx();
  await fresh(ctx);
  const b = await newBorrower(ctx);
  const e = await tryOpen(ctx, b, MIN_PRINCIPAL * 2n);
  assert.equal(e, needle, `open refused with ${e}, expected ${needle}`);
  log(`open_loan refused with ${e} as expected`);
}

async function oldClient() {
  const ctx = await marketCtx();
  await fresh(ctx);
  const b = await newBorrower(ctx);
  const p = MIN_PRINCIPAL * 2n;
  const c = await tokensFor(ctx, (p * 10n) / 6n);
  await setTokens(ctx, b.publicKey, c);
  const r = await simulate([await openIx(ctx, b, c, p, { withLimits: false })], [b]);
  assert.equal(errName(r), "AccountNotEnoughKeys", `an open without the limits account: ${errName(r)}`);
  const ok = await simulate([await openIx(ctx, b, c, p)], [b]);
  assert.equal(ok.err, null, `the same open with the limits account: ${errName(ok)}`);
  log("old-layout client refused (AccountNotEnoughKeys); the same open with `limits` appended simulates OK");
}

async function openLoan(ctx, p) {
  const b = await newBorrower(ctx);
  const c = await tokensFor(ctx, (p * 1000n) / BigInt(Math.round(PROBE_LTV * 1000)));
  await setTokens(ctx, b.publicKey, c);
  await send([await openIx(ctx, b, c, p)], [b]);
  const loan = pda.loan(b.publicKey, MINT, 0);
  const l = await program.account.loan.fetch(loan);
  assert.equal(BigInt(l.principal.toString()), p, "principal as asked");
  return { b, loan, c, l };
}

async function openRepay(lamports) {
  const ctx = await marketCtx();
  await fresh(ctx);
  const p = BigInt(lamports);
  const { b, loan } = await openLoan(ctx, p);
  const mk = await program.account.market.fetch(ctx.market);
  log(`opened ${(Number(p) / 1e9).toFixed(4)} SOL on ${MINT.toBase58()}; market debt ${mk.totalDebt}, coin cap at this open ${mk.debtCap}`);
  const repay = await program.methods
    .repay(new BN((p * 2n).toString()))
    .accountsStrict({
      payer: b.publicKey, pool: pda.pool(), poolVault: pda.poolVault(), insurance: pda.insurance(), treasury: pda.treasury(),
      market: ctx.market, loan, backing: pda.backing(MINT), borrowerStats: pda.borrower(b.publicKey), systemProgram: SystemProgram.programId,
    })
    .instruction();
  await send([repay], [b]);
  const l = await program.account.loan.fetch(loan);
  assert.equal(JSON.stringify(l.status), '{"repaid":{}}', "repaid in full");
  log("repaid in full: status Repaid, principal", l.principal.toString());
}

async function liquidate(lamports) {
  const ctx = await marketCtx();
  await fresh(ctx);
  const p = BigInt(lamports);
  const { b, loan, l } = await openLoan(ctx, p);
  log(`opened ${(Number(p) / 1e9).toFixed(4)} SOL for the liquidation leg`);
  const B = await tokenAmount(ctx.baseVault);
  await whaleSell(ctx, (B * 83n) / 100n);
  log("whale sold 83% of the pool's tokens through sell_v2");
  const liqIx = await program.methods
    .liquidate(new BN(0))
    .accountsStrict({
      keeper: deployer.publicKey, config: pda.config(), pool: pda.pool(), poolVault: pda.poolVault(), insurance: pda.insurance(), treasury: pda.treasury(),
      backing: pda.backing(MINT), sale: saleAccounts(ctx.m, ctx.buyback), loan, diamond: pda.diamondMarket(ctx.market),
      loanVault: ata(loan, MINT, ctx.mintOwner), borrower: b.publicKey, borrowerToken: ata(b.publicKey, MINT, ctx.mintOwner),
      borrowerStats: pda.borrower(b.publicKey), freshBudget: pda.freshBudget(),
    })
    .instruction();
  const alt = await saleLookupTable(ctx, liqIx);
  for (let i = 0; i < 2; i++) {
    await send([await ctx.crankIx()], [deployer], 200_000);
    await travel(3);
  }
  const px = priceAccounts(ctx.m);
  await send([await program.methods.flagLiquidatable().accountsStrict({ px, loan, diamond: pda.diamondMarket(ctx.market) }).instruction()], [deployer]);
  const flagged = await program.account.loan.fetch(loan);
  log("flagged:", JSON.stringify(flagged.breachKind));
  assert.ok(flagged.breachSince.toNumber() > 0, "breach recorded");
  await sleep(900);
  const { tx } = await sendV0([liqIx], alt, LIQUIDATE_CU_LIMIT);
  const after = await program.account.loan.fetch(loan);
  const status = Object.keys(after.status)[0];
  log(`liquidated in ${tx.meta.computeUnitsConsumed} CU: status ${status}, principal ${after.principal}, collateral ${after.collateral} (was ${l.collateral})`);
  assert.ok(tx.meta.logMessages.some((x) => x.includes("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [2]")), "sell_v2 CPI into the real pump AMM");
  assert.ok(["repaid", "badDebt"].includes(status) || after.breachSince.toNumber() === 0, `liquidation neither closed nor cured the loan: ${status}`);
}

const phases = {
  "rent-gap": () => rentGap(),
  snapshot: () => snapshot(arg1),
  verify: () => verify(arg1),
  pick: () => pick(arg1),
  probe: () => probe(arg1, arg2),
  "expect-open-fails": () => expectOpenFails(arg1),
  "old-client": () => oldClient(),
  "open-repay": () => openRepay(arg1),
  liquidate: () => liquidate(arg1),
};
if (!phases[phase]) throw new Error(`unknown phase ${phase}`);
phases[phase]()
  .then(() => process.exit(0))
  .catch((e) => {
    console.error(e);
    if (e.logs) console.error(e.logs.join("\n"));
    process.exit(1);
  });
