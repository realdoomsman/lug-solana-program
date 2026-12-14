// F-5 (InternalReview-2) on a Surfpool mainnet fork: how does PumpSwap `withdraw` divide
// the reserves? VOUCH's f_a counts LP burned at migration as "locked" (pump::lp_locked_bps),
// which is only right if a withdraw pays lp_in / pool.lp_supply of each reserve, where
// pool.lp_supply still counts the burned LP. If it paid lp_in / (LP mint supply), the few
// LP tokens still outstanding would own the whole pool.
//
// Flow: the live canonical pool and the real pump AMM program are fetched lazily from
// mainnet. The largest real holder of the pool's outstanding LP is found on mainnet
// (read-only); on the fork its token account is handed to a throwaway key (owner field
// rewritten with surfnet_setAccount), which then withdraws all of it with the real
// program. Run via program/scripts/surfpool-lp-withdraw.sh.
import {
  ComputeBudgetProgram,
  Connection,
  Keypair,
  PublicKey,
  Transaction,
  TransactionInstruction,
  sendAndConfirmTransaction,
} from "@solana/web3.js";
import assert from "node:assert/strict";
import { AMM_GLOBAL_CONFIG, PUMP_AMM, SPL_TOKEN, TOKEN_2022, WSOL, ata, pumpPda } from "../dist/index.js";

const RPC = process.env.SURFPOOL_RPC ?? "http://127.0.0.1:18899";
const UPSTREAM = process.env.UPSTREAM_RPC ?? "https://api.mainnet-beta.solana.com";
const MINT = new PublicKey(process.env.MINT ?? "9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump");
const conn = new Connection(RPC, "confirmed");
const log = (...a) => console.log("[lp-withdraw]", ...a);

async function rpc(method, params) {
  const r = await fetch(RPC, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const j = await r.json();
  if (j.error) throw new Error(`${method}: ${JSON.stringify(j.error)}`);
  return j.result;
}
const u64 = (d, o) => d.readBigUInt64LE(o);
const amount = async (k) => u64((await conn.getAccountInfo(k)).data, 64);

const pool = pumpPda.canonicalPool(MINT);
const pd = (await conn.getAccountInfo(pool)).data;
const lpMint = new PublicKey(pd.subarray(107, 139));
const baseVault = new PublicKey(pd.subarray(139, 171));
const quoteVault = new PublicKey(pd.subarray(171, 203));
const lpSupply = u64(pd, 203);
const [protocolFees, creatorFees] = pd.length >= 287 ? [u64(pd, 271), u64(pd, 279)] : [0n, 0n];
const lpInfo = await conn.getAccountInfo(lpMint);
const lpProgram = lpInfo.owner;
const outstanding = u64(lpInfo.data, 36);
const mintOwner = (await conn.getAccountInfo(MINT)).owner;
log("slot", await conn.getSlot(), "pool", pool.toBase58(), "lp_mint", lpMint.toBase58(), `(${lpProgram.equals(TOKEN_2022) ? "Token-2022" : "SPL"})`);
log("pool.lp_supply", lpSupply, "LP mint supply (outstanding)", outstanding, `= ${(Number(outstanding) * 100 / Number(lpSupply)).toFixed(4)}%`);
// 1) a real mainnet withdraw on this pool (read-only): decode pump's WithdrawEvent. Its
//    `lp_mint_supply` field is the pool's lp_supply counter (burned LP included).
const HIST = process.env.F5_TX ?? "2Lq1zLT5xsogNNY8GtoztKePUfQGCtZyMFFYdt4DaxMk6Eou1D8MXKrKUQU8jg7dbyfmE87sHArpBC9BwU4hjjnz";
async function mainnetCall(method, params) {
  for (let i = 0; i < 6; i++) {
    const r = await fetch(UPSTREAM, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
    const j = await r.json().catch(() => ({}));
    if (j.result) return j.result;
    await new Promise((res) => setTimeout(res, 2000 * (i + 1)));
  }
  return null;
}
const hist = await mainnetCall("getTransaction", [HIST, { encoding: "json", maxSupportedTransactionVersion: 0 }]);
if (hist) {
  const B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  const b58d = (s) => {
    let n = 0n;
    for (const ch of s) n = n * 58n + BigInt(B58.indexOf(ch));
    const hex = n.toString(16);
    const body = Buffer.from(hex.length % 2 ? "0" + hex : hex, "hex");
    return Buffer.concat([Buffer.alloc(s.length - s.replace(/^1+/, "").length), body]);
  };
  const DISC = Buffer.from([22, 9, 133, 26, 160, 44, 71, 192]); // WithdrawEvent
  let ev;
  for (const g of hist.meta.innerInstructions ?? [])
    for (const ix of g.instructions) {
      const d = b58d(ix.data);
      if (d.subarray(8, 16).equals(DISC)) ev = d.subarray(16);
    }
  assert.ok(ev, "WithdrawEvent in the historical tx");
  const f = (i) => ev.readBigUInt64LE(8 + 8 * i); // after the i64 timestamp
  const [lpIn, poolBase, poolQuote, baseOut, quoteOut, lpCounter] = [f(0), f(5), f(6), f(7), f(8), f(9)];
  assert.ok(new PublicKey(ev.subarray(88, 120)).equals(pool), "event pool");
  log(`mainnet withdraw ${HIST.slice(0, 12)}…: lp_in ${lpIn}, pool lp counter ${lpCounter}, base_out ${baseOut} of ${poolBase}, quote_out ${quoteOut} of ${poolQuote}`);
  assert.equal(baseOut, (poolBase * lpIn) / lpCounter, "historical base_out = floor(pool_base · lp_in / pool lp_supply)");
  assert.ok(quoteOut <= (poolQuote * lpIn) / lpCounter, "historical quote_out ≤ pro rata");
  assert.ok(lpCounter > outstanding * 10n, "the counter is pool.lp_supply (burned LP included), not the live mint supply");
} else {
  log("historical tx not reachable on", UPSTREAM, "(rate limit); fork check only");
}

// 2) on the fork: a holder of LP withdraws with the real program. LP_HOLDER (a token account
//    of the LP mint) hands that real holder's account to a throwaway key; without it the
//    throwaway key is given an LP balance equal to the live outstanding supply.
const user = Keypair.generate();
await rpc("surfnet_setAccount", [user.publicKey.toBase58(), { lamports: 10_000_000_000 }]);
let holderAcc, held;
if (process.env.LP_HOLDER) {
  holderAcc = new PublicKey(process.env.LP_HOLDER);
  const hinfo = await conn.getAccountInfo(holderAcc); // fetched into the fork
  held = u64(hinfo.data, 64);
  log("real LP holder", new PublicKey(hinfo.data.subarray(32, 64)).toBase58(), "account", holderAcc.toBase58(), "holds", held);
  const hacked = Buffer.from(hinfo.data);
  user.publicKey.toBuffer().copy(hacked, 32);
  await rpc("surfnet_setAccount", [
    holderAcc.toBase58(),
    { lamports: hinfo.lamports, data: hacked.toString("hex"), owner: hinfo.owner.toBase58(), executable: false },
  ]);
  assert.ok(new PublicKey((await conn.getAccountInfo(holderAcc)).data.subarray(32, 64)).equals(user.publicKey));
} else {
  held = outstanding;
  await rpc("surfnet_setTokenAccount", [user.publicKey.toBase58(), lpMint.toBase58(), { amount: Number(held) }, lpProgram.toBase58()]);
  holderAcc = ata(user.publicKey, lpMint, lpProgram);
  log("throwaway key given", held, "LP (= the live outstanding supply)");
}
assert.equal(u64((await conn.getAccountInfo(holderAcc)).data, 64), held);

// receiving ATAs (idempotent create)
const createAta = (mint, prog) =>
  new TransactionInstruction({
    programId: new PublicKey("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"),
    keys: [
      { pubkey: user.publicKey, isSigner: true, isWritable: true },
      { pubkey: ata(user.publicKey, mint, prog), isSigner: false, isWritable: true },
      { pubkey: user.publicKey, isSigner: false, isWritable: false },
      { pubkey: mint, isSigner: false, isWritable: false },
      { pubkey: new PublicKey("11111111111111111111111111111111"), isSigner: false, isWritable: false },
      { pubkey: prog, isSigner: false, isWritable: false },
    ],
    data: Buffer.from([1]),
  });
await sendAndConfirmTransaction(conn, new Transaction().add(createAta(MINT, mintOwner), createAta(WSOL, SPL_TOKEN)), [user]);

const [b0, q0] = [await amount(baseVault), await amount(quoteVault)];
const data = Buffer.alloc(32);
Buffer.from([183, 18, 70, 156, 148, 109, 161, 34]).copy(data, 0);
data.writeBigUInt64LE(held, 8);
const withdraw = new TransactionInstruction({
  programId: PUMP_AMM,
  keys: [
    [pool, true],
    [AMM_GLOBAL_CONFIG, false],
    [user.publicKey, false, true],
    [MINT, false],
    [WSOL, false],
    [lpMint, true],
    [ata(user.publicKey, MINT, mintOwner), true],
    [ata(user.publicKey, WSOL, SPL_TOKEN), true],
    [holderAcc, true],
    [baseVault, true],
    [quoteVault, true],
    [SPL_TOKEN, false],
    [TOKEN_2022, false],
    [pumpPda.ammEventAuthority(), false],
    [PUMP_AMM, false],
  ].map(([pubkey, isWritable, isSigner]) => ({ pubkey, isWritable, isSigner: !!isSigner })),
  data,
});
const sig = await sendAndConfirmTransaction(
  conn,
  new Transaction().add(ComputeBudgetProgram.setComputeUnitLimit({ units: 300_000 }), withdraw),
  [user],
);
const db = b0 - (await amount(baseVault));
const dq = q0 - (await amount(quoteVault));
const pd1 = (await conn.getAccountInfo(pool)).data;
log("withdraw", sig);
log(`lp_in ${held} = ${(Number(held) * 100 / Number(lpSupply)).toFixed(6)}% of pool.lp_supply, ${(Number(held) * 100 / Number(outstanding)).toFixed(2)}% of the mint supply`);
log(`paid base ${db} of ${b0} (${(Number(db) * 100 / Number(b0)).toFixed(6)}%), quote ${dq} of ${q0} (${(Number(dq) * 100 / Number(q0)).toFixed(6)}%)`);
log("pool.lp_supply after", u64(pd1, 203), "LP mint supply after", u64((await conn.getAccountInfo(lpMint)).data, 36));

const proRata = (r) => (r * held) / lpSupply;
assert.ok(db <= proRata(b0) && db + 1n >= proRata(b0), `base ${db} is not lp_in/pool.lp_supply = ${proRata(b0)}`);
assert.ok(dq <= proRata(q0) && dq + 1n >= proRata(q0 - protocolFees - creatorFees), `quote ${dq} vs ${proRata(q0)}`);
assert.equal(u64(pd1, 203), lpSupply - held, "pool.lp_supply drops by the LP burned");
const againstMint = (b0 * held) / outstanding;
log(`a mint-supply payout would have been base ${againstMint} (${(Number(againstMint) * 100 / Number(b0)).toFixed(2)}%): not what pump does`);
log("F-5 CONFIRMED: withdraw pays lp_in / pool.lp_supply (burned LP stays counted)");
