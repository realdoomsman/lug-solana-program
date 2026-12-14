// Shared Surfpool mainnet-fork setup for the e2e scripts: the real pump AMM program and
// the real ANSEM canonical pool are fetched lazily from mainnet. setupMarket():
// initialize → LP deposits → seller accounts with the real pump AMM → list_market →
// 72 h seasoning (time travel) + TWAP cranks. Never touches mainnet state: Surfpool only
// reads mainnet accounts and keeps every write local.
import anchor from "@anchor-lang/core";
const { AnchorProvider, BN } = anchor;
import {
  AddressLookupTableProgram,
  ComputeBudgetProgram,
  Connection,
  Keypair,
  LAMPORTS_PER_SOL,
  PublicKey,
  SystemProgram,
  Transaction,
  TransactionInstruction,
  TransactionMessage,
  VersionedTransaction,
  sendAndConfirmTransaction,
} from "@solana/web3.js";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import {
  AMM_FEE_CONFIG,
  AMM_GLOBAL_CONFIG,
  ATA_PROGRAM,
  PUMP_AMM,
  SPL_TOKEN,
  VOUCH_PROGRAM_ID,
  WSOL,
  ata,
  getProgram,
  pda,
  pumpPda,
  saleLookupAddresses,
  sellerAccounts,
} from "../dist/index.js";

export const RPC = process.env.SURFPOOL_RPC ?? "http://127.0.0.1:18899";
export const MINT = new PublicKey(process.env.MINT ?? "9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump");
export const conn = new Connection(RPC, "confirmed");
export const deployer = Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(process.env.DEPLOYER_KEYPAIR, "utf8"))));
const wallet = {
  publicKey: deployer.publicKey,
  signTransaction: async (t) => (t.partialSign(deployer), t),
  signAllTransactions: async (ts) => ts.map((t) => (t.partialSign(deployer), t)),
};
export const provider = new AnchorProvider(conn, wallet, { commitment: "confirmed" });
export const program = getProgram(provider);
export const SOL = BigInt(LAMPORTS_PER_SOL);
export const log = (...a) => console.log("[e2e]", ...a);

export async function rpc(method, params) {
  const r = await fetch(RPC, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const j = await r.json();
  if (j.error) throw new Error(`${method}: ${JSON.stringify(j.error)}`);
  return j.result;
}
export const fund = (k, sol) => rpc("surfnet_setAccount", [k.toBase58(), { lamports: Number(BigInt(sol) * SOL) }]);
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function clockTs() {
  const c = await conn.getAccountInfo(new PublicKey("SysvarC1ock11111111111111111111111111111111"));
  return Number(c.data.readBigInt64LE(32));
}
export async function travel(seconds) {
  const ts = await clockTs();
  await rpc("surfnet_timeTravel", [{ absoluteTimestamp: (ts + seconds) * 1000 }]);
  await sleep(900); // let a fresh slot land so the next decision sees a prior-slot observation
}
export async function send(ixs, signers, cu = 400_000) {
  const tx = new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units: cu }), ...ixs);
  return sendAndConfirmTransaction(conn, tx, signers, { commitment: "confirmed", skipPreflight: false });
}
export const createAtaIx = (payer, owner, mint, tokenProgram) =>
  new TransactionInstruction({
    programId: ATA_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: ata(owner, mint, tokenProgram), isSigner: false, isWritable: true },
      { pubkey: owner, isSigner: false, isWritable: false },
      { pubkey: mint, isSigner: false, isWritable: false },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
      { pubkey: tokenProgram, isSigner: false, isWritable: false },
    ],
    data: Buffer.from([1]),
  });
export const tokenAmount = async (k) => (await conn.getAccountInfo(k)).data.readBigUInt64LE(64);

/** Pool-price q64.64 (lamports per base unit) of the canonical pool: (V + vqr)·2⁶⁴ / B. */
export async function poolPriceQ64(baseVault, quoteVault, ammPool) {
  const info = await conn.getAccountInfo(ammPool);
  const qe = BigInt(await tokenAmount(quoteVault)) + info.data.readBigInt64LE(245);
  return (qe << 64n) / BigInt(await tokenAmount(baseVault));
}

/** Terms passed to list_market: the suites' legacy 30/40/50/60 set, or the owner spec's 83/87/90/90. */
export const TERMS = {
  legacy: { ltv0Bps: 3000, warnBps: 4000, ltBps: 5000, ltFullBps: 6000 },
  owner: { ltv0Bps: 8300, warnBps: 8700, ltBps: 9000, ltFullBps: 9000 },
  // the mainnet listing default (CoinMax m4 at LTV 70%): sold at 85% (SOFT = HARD)
  r70: { ltv0Bps: 7000, warnBps: 8000, ltBps: 8500, ltFullBps: 8500 },
};

/**
 * Pool, market and keeper/admin setup on a fresh fork; returns everything the cases need.
 * opts.terms (TERMS.legacy), opts.graduatedAgeS (200 d), opts.refPriceQ64 (the pool price, so
 * the stable price starts at spot), opts.season (true: 72 h travel + 32 TWAP cranks; false:
 * nothing after the listing, the owner spec's zero wait), opts.baseDebtCapBps (base_debt_cap
 * as bps of the pool's real SOL reserve, e.g. CoinMax's 16; default 10,000 SOL), opts.manipK
 * (set_manip_k after the listing; default the program's 7600).
 */
export async function setupMarket(opts = {}) {
  const terms = opts.terms ?? TERMS.legacy;
  await fund(deployer.publicKey, 10_000);
  const poolInfo = await conn.getAccountInfo(pumpPda.canonicalPool(MINT));
  assert.ok(poolInfo, "canonical pool fetched from mainnet");
  const ammPool = pumpPda.canonicalPool(MINT);
  const baseVault = new PublicKey(poolInfo.data.subarray(139, 171));
  const quoteVault = new PublicKey(poolInfo.data.subarray(171, 203));
  const mintOwner = (await conn.getAccountInfo(MINT)).owner;
  const gc = await conn.getAccountInfo(AMM_GLOBAL_CONFIG);
  const buyback = ata(new PublicKey(gc.data.subarray(643, 675)), WSOL, SPL_TOKEN);
  const m = { mint: MINT, mintOwner, ammPool, baseVault, quoteVault };
  log("pool", ammPool.toBase58(), "B", await tokenAmount(baseVault), "V", await tokenAmount(quoteVault));

  // ---- initialize + roles + params
  const programData = PublicKey.findProgramAddressSync([VOUCH_PROGRAM_ID.toBytes()], new PublicKey("BPFLoaderUpgradeab1e11111111111111111111111"))[0];
  await program.methods
    .initialize({
      admin: deployer.publicKey,
      guardian: deployer.publicKey,
      riskAttestor: deployer.publicKey,
      relayer: PublicKey.default,
      vouchMint: PublicKey.default,
      maxLoan: new BN((25n * SOL).toString()),
      maxBook: new BN((10_000n * SOL).toString()),
    })
    .accountsStrict({
      deployer: deployer.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      program: VOUCH_PROGRAM_ID,
      programData,
      systemProgram: SystemProgram.programId,
    })
    .rpc();
  const keepers = Array(8).fill(PublicKey.default);
  keepers[0] = deployer.publicKey;
  await program.methods
    .setRoles({ admin: deployer.publicKey, guardian: deployer.publicKey, riskAttestor: deployer.publicKey, relayer: PublicKey.default, keepers, lpAllowlist: Array(4).fill(PublicKey.default) })
    .accountsStrict({ admin: deployer.publicKey, config: pda.config() })
    .rpc();
  for (const [tranche, sol] of [[0, 3_000n], [1, 1_000n]]) {
    const method = tranche === 0 ? program.methods.depositSenior : program.methods.depositJunior;
    await method(tranche, new BN((sol * SOL).toString()))
      .accountsStrict({ owner: deployer.publicKey, config: pda.config(), pool: pda.pool(), poolVault: pda.poolVault(), position: pda.lender(tranche, deployer.publicKey), systemProgram: SystemProgram.programId })
      .rpc();
  }
  await send([SystemProgram.transfer({ fromPubkey: deployer.publicKey, toPubkey: pda.insurance(), lamports: 100 * LAMPORTS_PER_SOL })], [deployer]);
  log("pool initialised, 4,000 SOL deposited, insurance funded");

  // ---- seller accounts with the real pump AMM (D16)
  const s = sellerAccounts(MINT, mintOwner);
  const initUva = new TransactionInstruction({
    programId: PUMP_AMM,
    keys: [
      { pubkey: deployer.publicKey, isSigner: true, isWritable: true },
      { pubkey: s.seller, isSigner: false, isWritable: false },
      { pubkey: s.sellerUva, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
      { pubkey: pumpPda.ammEventAuthority(), isSigner: false, isWritable: false },
      { pubkey: PUMP_AMM, isSigner: false, isWritable: false },
    ],
    data: Buffer.from([94, 6, 202, 115, 255, 96, 232, 183]),
  });
  await send([createAtaIx(deployer.publicKey, s.seller, MINT, mintOwner), createAtaIx(deployer.publicKey, s.seller, WSOL, SPL_TOKEN), initUva], [deployer]);
  log("seller ATAs + AMM UVA pre-created; UVA rent", (await conn.getAccountInfo(s.sellerUva)).lamports);

  // ---- list
  const now = await clockTs();
  const refPriceQ64 = opts.refPriceQ64 ?? (await poolPriceQ64(baseVault, quoteVault, ammPool));
  await program.methods
    .listMarket({
      tier: 0,
      ...terms,
      maxTermDays: 30,
      baseDebtCap: new BN((opts.baseDebtCapBps ? (BigInt(await tokenAmount(quoteVault)) * BigInt(opts.baseDebtCapBps)) / 10_000n : 10_000n * SOL).toString()),
      insiderBps: 0,
      graduatedAt: new BN(now - (opts.graduatedAgeS ?? 200 * 86_400)),
      refPriceQ64: new BN(refPriceQ64.toString()),
      refTs: new BN(now),
    })
    .accountsStrict({
      admin: deployer.publicKey,
      config: pda.config(),
      mint: MINT,
      market: s.market,
      oracle: pda.oracle(s.market),
      ammPool,
      poolBaseVault: baseVault,
      poolQuoteVault: quoteVault,
      bondingCurve: pumpPda.bondingCurve(MINT),
      ammGlobal: AMM_GLOBAL_CONFIG,
      ammFeeConfig: AMM_FEE_CONFIG,
      seller: s.seller,
      sellerBaseAta: s.sellerBaseAta,
      sellerWsolAta: s.sellerWsolAta,
      sellerUva: s.sellerUva,
      systemProgram: SystemProgram.programId,
    })
    .rpc();
  log("market listed");
  if (opts.manipK) {
    await program.methods
      .setManipK(opts.manipK)
      .accountsStrict({ authority: deployer.publicKey, config: pda.config(), market: s.market, oracle: pda.oracle(s.market) })
      .rpc();
    log("manip k", opts.manipK);
  }

  const crankIx = () =>
    program.methods
      .crankPrices()
      .accountsStrict({ ammGlobal: AMM_GLOBAL_CONFIG, ammFeeConfig: AMM_FEE_CONFIG })
      .remainingAccounts([
        { pubkey: s.market, isSigner: false, isWritable: true },
        { pubkey: pda.oracle(s.market), isSigner: false, isWritable: true },
        { pubkey: ammPool, isSigner: false, isWritable: false },
        { pubkey: baseVault, isSigner: false, isWritable: false },
        { pubkey: quoteVault, isSigner: false, isWritable: false },
        { pubkey: MINT, isSigner: false, isWritable: false },
      ])
      .instruction();
  /** Keepers crank every 61 s for `n` observations, then once more. */
  const crankRing = async (n) => {
    for (let i = 0; i < n; i++) {
      await send([await crankIx()], [deployer], 200_000);
      await travel(61);
    }
    await send([await crankIx()], [deployer], 200_000);
    await sleep(900);
  };
  /**
   * The keeper's cadence before a sale (R6-M1): three confirmation samples in distinct slots
   * 3 s apart, so the sale anchor's three samples are all ≤ 30 s old; the sale lands after.
   */
  const keeperSamples = async () => {
    for (let i = 0; i < 3; i++) {
      await send([await crankIx()], [deployer], 200_000);
      await travel(3);
    }
  };
  if (opts.season ?? true) {
    await travel(72 * 3600 + 60);
    await crankRing(32);
    log("72 h of clock and 32 TWAP observations");
  }
  return { poolInfo, m, s, buyback, mintOwner, ammPool, baseVault, quoteVault, crankIx, crankRing, keeperSamples };
}

/** A borrower holding tokens worth ≈ `valueSol` at spot. */
export async function fundedBorrower(ctx, valueSol) {
  const { poolInfo, baseVault, quoteVault, mintOwner } = ctx;
  const borrower = Keypair.generate();
  await fund(borrower.publicKey, 10);
  await send([createAtaIx(borrower.publicKey, borrower.publicKey, MINT, mintOwner)], [borrower]);
  const B = await tokenAmount(baseVault);
  const qe = BigInt(await tokenAmount(quoteVault)) + poolInfo.data.readBigInt64LE(245);
  const c = (BigInt(Math.round(valueSol * 1e9)) * B) / qe;
  await rpc("surfnet_setTokenAccount", [borrower.publicKey.toBase58(), MINT.toBase58(), { amount: Number(c) }, mintOwner.toBase58()]);
  return { borrower, c };
}

/** A funded seller wallet with `amount` tokens and the ATAs pump's sell_v2 needs. */
export async function newWhale(ctx, amount) {
  const { mintOwner } = ctx;
  const whale = Keypair.generate();
  await fund(whale.publicKey, 10);
  await send([createAtaIx(whale.publicKey, whale.publicKey, MINT, mintOwner), createAtaIx(whale.publicKey, whale.publicKey, WSOL, SPL_TOKEN)], [whale]);
  await rpc("surfnet_setTokenAccount", [whale.publicKey.toBase58(), MINT.toBase58(), { amount: Number(amount) }, mintOwner.toBase58()]);
  return whale;
}

/** pump's own sell_v2 of `amount` tokens from `whale` (no slippage limit). */
export function sellIx(ctx, whale, amount) {
  const { ammPool, baseVault, quoteVault, mintOwner, buyback } = ctx;
  const sellData = Buffer.alloc(24);
  Buffer.from([93, 246, 130, 60, 231, 233, 64, 178]).copy(sellData, 0);
  sellData.writeBigUInt64LE(amount, 8);
  sellData.writeBigUInt64LE(0n, 16);
  return new TransactionInstruction({
    programId: PUMP_AMM,
    keys: [
      [ammPool, true], [whale.publicKey, true, true], [AMM_GLOBAL_CONFIG], [MINT], [WSOL],
      [ata(whale.publicKey, MINT, mintOwner), true], [ata(whale.publicKey, WSOL, SPL_TOKEN), true],
      [baseVault, true], [quoteVault, true], [mintOwner], [SPL_TOKEN], [SystemProgram.programId],
      [pumpPda.ammUserVolumeAccumulator(whale.publicKey), true], [AMM_FEE_CONFIG], [buyback, true],
      [pumpPda.ammEventAuthority()], [PUMP_AMM],
    ].map(([pubkey, isWritable = false, isSigner = false]) => ({ pubkey, isWritable, isSigner })),
    data: sellData,
  });
}

/** A whale really sells `dump` tokens on PumpSwap through pump's own sell_v2. */
export async function whaleSell(ctx, dump) {
  const whale = await newWhale(ctx, dump);
  await send([sellIx(ctx, whale, dump)], [whale]);
}

/** Per-market address lookup table holding the sale set and `ix`'s non-signer accounts. */
export async function saleLookupTable(ctx, ix) {
  const recentSlot = await conn.getSlot("finalized");
  const [createAlt, alt] = AddressLookupTableProgram.createLookupTable({ authority: deployer.publicKey, payer: deployer.publicKey, recentSlot });
  const altKeys = [...new Set([...saleLookupAddresses(ctx.m, ctx.buyback), ...ix.keys.filter((k) => !k.isSigner).map((k) => k.pubkey)].map((k) => k.toBase58()))].map((k) => new PublicKey(k));
  await send([createAlt], [deployer], 200_000);
  for (let i = 0; i < altKeys.length; i += 20) {
    const ext = AddressLookupTableProgram.extendLookupTable({ lookupTable: alt, authority: deployer.publicKey, payer: deployer.publicKey, addresses: altKeys.slice(i, i + 20) });
    await send([ext], [deployer], 200_000);
  }
  await sleep(1200);
  return (await conn.getAddressLookupTable(alt)).value;
}

/** Send `ixs` as a v0 transaction through `alt`; returns the confirmed transaction. */
export async function sendV0(ixs, alt, cu, microLamportsPerCu = 0, extraSigners = []) {
  const budget = [ComputeBudgetProgram.setComputeUnitLimit({ units: cu })];
  if (microLamportsPerCu > 0) budget.push(ComputeBudgetProgram.setComputeUnitPrice({ microLamports: microLamportsPerCu }));
  const msg = new TransactionMessage({
    payerKey: deployer.publicKey,
    recentBlockhash: (await conn.getLatestBlockhash()).blockhash,
    instructions: [...budget, ...ixs],
  }).compileToV0Message([alt]);
  const vtx = new VersionedTransaction(msg);
  vtx.sign([deployer, ...extraSigners]);
  const size = vtx.serialize().length;
  const sig = await conn.sendTransaction(vtx);
  await conn.confirmTransaction(sig, "confirmed");
  const tx = await conn.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 1 });
  return { tx, size };
}

/** pump's own SellEvent (event CPI inner instruction) in `tx`. */
export function pumpSellEvent(tx) {
  const { BorshCoder } = anchor;
  const pumpIdl = JSON.parse(readFileSync(new URL("../../../../research/pump-idl/pump_amm.json", import.meta.url), "utf8"));
  const pumpCoder = new BorshCoder(pumpIdl);
  const keys = tx.transaction.message.getAccountKeys({ accountKeysFromLookups: tx.meta.loadedAddresses });
  const EVENT_TAG = Buffer.from([0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d]);
  for (const group of tx.meta.innerInstructions ?? []) {
    for (const ix of group.instructions) {
      if (!keys.get(ix.programIdIndex).equals(PUMP_AMM)) continue;
      const raw = Buffer.from(anchor.utils.bytes.bs58.decode(ix.data));
      if (!raw.subarray(0, 8).equals(EVENT_TAG)) continue;
      const ev = pumpCoder.events.decode(raw.subarray(8).toString("base64"));
      if (ev && /sell/i.test(ev.name)) return ev.data;
    }
  }
  return undefined;
}
export const evField = (o, snake, camel) => BigInt((o[snake] ?? o[camel]).toString());
