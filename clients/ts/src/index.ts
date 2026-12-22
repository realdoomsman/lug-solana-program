/**
 * @vouch/program-client: IDL, Anchor types and PDA helpers for the VOUCH
 * program (program/README.md, SPEC §6.3). Transactions built with it are
 * unsigned; signing happens in the user's wallet.
 */
import { AnchorProvider, Program, type Idl } from "@anchor-lang/core";
import { PublicKey } from "@solana/web3.js";
import idlJson from "./idl/vouch.json" with { type: "json" };
import type { Vouch } from "./idl/vouch.js";

export type { Vouch } from "./idl/vouch.js";
export const IDL = idlJson as unknown as Vouch;
export const VOUCH_PROGRAM_ID = new PublicKey(idlJson.address);

// --------------------------------------------------------------- external IDs (SPEC §6.1)
export const PUMP = new PublicKey("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
export const PUMP_AMM = new PublicKey("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
export const PUMP_FEES = new PublicKey("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
export const AMM_GLOBAL_CONFIG = new PublicKey("ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw");
export const AMM_FEE_CONFIG = new PublicKey("5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx");
export const WSOL = new PublicKey("So11111111111111111111111111111111111111112");
export const SPL_TOKEN = new PublicKey("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
export const TOKEN_2022 = new PublicKey("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
export const ATA_PROGRAM = new PublicKey("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");

/** Pause scope bits (Config.pause_flags). */
export const PAUSE = { BORROW: 1, LP_DEPOSIT: 2, LP_WITHDRAW: 4, LIQUIDATE: 8, PROTECTION: 16 } as const;
/** execute_protection kinds. */
export const PROTECTION_KIND = { ADL: 0, TP: 1, SL: 2 } as const;

export function getProgram(provider: AnchorProvider): Program<Vouch> {
  return new Program<Vouch>(IDL as Vouch & Idl, provider);
}

const enc = new TextEncoder();
const u64le = (n: bigint | number) => {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setBigUint64(0, BigInt(n), true);
  return b;
};
const u16le = (n: number) => {
  const b = new Uint8Array(2);
  new DataView(b.buffer).setUint16(0, n, true);
  return b;
};
const find = (seeds: Uint8Array[], program = VOUCH_PROGRAM_ID) => PublicKey.findProgramAddressSync(seeds, program)[0];

// --------------------------------------------------------------- VOUCH PDAs (§6.3)
const POOL = find([enc.encode("pool")]);

export const pda = {
  config: () => find([enc.encode("config")]),
  // admin-set borrow-size limits (set_limits); open_loan / open_diamond / extend_loan take it as
  // their last account even before it exists (the program then applies the launch defaults)
  limits: () => find([enc.encode("limits")]),
  pool: () => POOL,
  poolVault: (pool: PublicKey = POOL) => find([enc.encode("pool_vault"), pool.toBytes()]),
  insurance: (pool: PublicKey = POOL) => find([enc.encode("insurance"), pool.toBytes()]),
  treasury: (pool: PublicKey = POOL) => find([enc.encode("treasury"), pool.toBytes()]),
  // young-coin loans (< 7 d since graduation at open) are backed by this lamport account
  freshBudget: (pool: PublicKey = POOL) => find([enc.encode("fresh_budget"), pool.toBytes()]),
  lender: (tranche: 0 | 1, owner: PublicKey, pool: PublicKey = POOL) =>
    find([enc.encode("lender"), pool.toBytes(), Uint8Array.of(tranche), owner.toBytes()]),
  withdrawRequest: (seq: bigint | number, pool: PublicKey = POOL) => find([enc.encode("wreq"), pool.toBytes(), u64le(seq)]),
  juniorUnstake: (owner: PublicKey, pool: PublicKey = POOL) => find([enc.encode("junstake"), pool.toBytes(), owner.toBytes()]),
  market: (mint: PublicKey) => find([enc.encode("market"), mint.toBytes()]),
  oracle: (market: PublicKey) => find([enc.encode("oracle"), market.toBytes()]),
  seller: (market: PublicKey) => find([enc.encode("seller"), market.toBytes()]),
  loan: (borrower: PublicKey, mint: PublicKey, loanId: bigint | number) =>
    find([enc.encode("loan"), borrower.toBytes(), mint.toBytes(), u64le(loanId)]),
  loanLock: (market: PublicKey, borrower: PublicKey) => find([enc.encode("loan_lock"), market.toBytes(), borrower.toBytes()]),
  borrower: (wallet: PublicKey) => find([enc.encode("borrower"), wallet.toBytes()]),
  blocked: (market: PublicKey, wallet: PublicKey) => find([enc.encode("blocked"), market.toBytes(), wallet.toBytes()]),
  backing: (mint: PublicKey) => find([enc.encode("backing"), mint.toBytes()]),
  feeSink: (mint: PublicKey) => find([enc.encode("fee_sink"), mint.toBytes()]),
  backingUnstake: (mint: PublicKey, owner: PublicKey) => find([enc.encode("bunstake"), mint.toBytes(), owner.toBytes()]),
  // Diamond (SPEC §3.6): the loan id comes from the shared Borrower.loans_opened counter,
  // and a Diamond loan uses the shared LoanLock (one open loan per wallet per market)
  diamondBook: () => find([enc.encode("diamond_book")]),
  diamondMarket: (market: PublicKey) => find([enc.encode("diamond"), market.toBytes()]),
  diamondLoan: (borrower: PublicKey, mint: PublicKey, loanId: bigint | number) =>
    find([enc.encode("dloan"), borrower.toBytes(), mint.toBytes(), u64le(loanId)]),
};

// --------------------------------------------------------------- external PDAs (09 §1)
export const ata = (owner: PublicKey, mint: PublicKey, tokenProgram: PublicKey) =>
  find([owner.toBytes(), tokenProgram.toBytes(), mint.toBytes()], ATA_PROGRAM);

export const pumpPda = {
  poolAuthority: (mint: PublicKey): PublicKey => find([enc.encode("pool-authority"), mint.toBytes()], PUMP),
  /** canonical PumpSwap pool: ["pool", u16_le(0), pool_authority, mint, WSOL] @ AMM */
  canonicalPool: (mint: PublicKey): PublicKey =>
    find([enc.encode("pool"), u16le(0), pumpPda.poolAuthority(mint).toBytes(), mint.toBytes(), WSOL.toBytes()], PUMP_AMM),
  bondingCurve: (mint: PublicKey) => find([enc.encode("bonding-curve"), mint.toBytes()], PUMP),
  ammUserVolumeAccumulator: (user: PublicKey) => find([enc.encode("user_volume_accumulator"), user.toBytes()], PUMP_AMM),
  ammEventAuthority: () => find([enc.encode("__event_authority")], PUMP_AMM),
  sharingConfig: (mint: PublicKey) => find([enc.encode("sharing-config"), mint.toBytes()], PUMP_FEES),
  /** The pool's LP mint (pump_amm ["pool_lp_mint", pool]); VOUCH reads its supply for f_a. */
  ammLpMint: (pool: PublicKey) => find([enc.encode("pool_lp_mint"), pool.toBytes()], PUMP_AMM),
};

/** All seller-side accounts ops must pre-create before list_market (D16). */
export function sellerAccounts(mint: PublicKey, mintOwner: PublicKey) {
  const market = pda.market(mint);
  const seller = pda.seller(market);
  return {
    market,
    seller,
    sellerBaseAta: ata(seller, mint, mintOwner),
    sellerWsolAta: ata(seller, WSOL, SPL_TOKEN),
    sellerUva: pumpPda.ammUserVolumeAccumulator(seller),
  };
}

/** The `px` account group (PriceAccounts) for a listed market. */
export function priceAccounts(m: { mint: PublicKey; ammPool: PublicKey; baseVault: PublicKey; quoteVault: PublicKey }) {
  const market = pda.market(m.mint);
  return {
    market,
    oracle: pda.oracle(market),
    ammPool: m.ammPool,
    poolBaseVault: m.baseVault,
    poolQuoteVault: m.quoteVault,
    mint: m.mint,
    ammGlobal: AMM_GLOBAL_CONFIG,
    ammFeeConfig: AMM_FEE_CONFIG,
    lpMint: pumpPda.ammLpMint(m.ammPool),
  };
}

/** The `sale` account group (SaleAccounts) used by liquidate / execute_protection / repay_with_collateral. */
export function saleAccounts(
  m: { mint: PublicKey; mintOwner: PublicKey; ammPool: PublicKey; baseVault: PublicKey; quoteVault: PublicKey },
  buybackRecipientWsolAccount: PublicKey,
) {
  const s = sellerAccounts(m.mint, m.mintOwner);
  return {
    ...priceAccounts(m),
    seller: s.seller,
    sellerBaseAta: s.sellerBaseAta,
    sellerWsolAta: s.sellerWsolAta,
    sellerUva: s.sellerUva,
    buybackRecipientAta: buybackRecipientWsolAccount,
    ammEventAuthority: pumpPda.ammEventAuthority(),
    ammProgram: PUMP_AMM,
    baseTokenProgram: m.mintOwner,
    quoteTokenProgram: SPL_TOKEN,
    wsolMint: WSOL,
    associatedTokenProgram: ATA_PROGRAM,
    systemProgram: new PublicKey("11111111111111111111111111111111"),
  };
}

/**
 * Static addresses for a per-market address lookup table. `liquidate`,
 * `execute_protection`, `repay_with_collateral` and `sell_diamond_slice` take 33–35
 * accounts: as legacy transactions they exceed 1,232 bytes, so keepers send them as v0
 * transactions with this ALT (plus the per-loan accounts inline).
 */
export function saleLookupAddresses(
  m: { mint: PublicKey; mintOwner: PublicKey; ammPool: PublicKey; baseVault: PublicKey; quoteVault: PublicKey },
  buybackRecipientWsolAccount: PublicKey,
): PublicKey[] {
  const sale = saleAccounts(m, buybackRecipientWsolAccount);
  const market = pda.market(m.mint);
  return [
    pda.config(),
    pda.pool(),
    pda.poolVault(),
    pda.insurance(),
    pda.treasury(),
    pda.freshBudget(),
    pda.backing(m.mint),
    pda.diamondMarket(market),
    pda.diamondBook(),
    ...Object.values(sale),
  ];
}

/**
 * Compute-unit limit to request (SetComputeUnitLimit) for `liquidate`,
 * `execute_protection` and `repay_with_collateral`. Measured use is ≤ 70% of it
 * (≈ 194k for a SOFT-1 sale, of which ~52k is pump `sell_v2` and ~20k the WSOL
 * ATA re-create); the program tests assert the 30% headroom on every liquidation.
 */
export const LIQUIDATE_CU_LIMIT = 300_000;

/**
 * Diamond (SPEC §3.6) launch values and hard bounds, mirrored from programs/vouch/src/constants.rs.
 * Upfront fee = max(feeMin, ⌈P · feeBps7d · days / 70,000⌉); debt = principal.
 */
export const DIAMOND = {
  MAX_LTV_BPS: 2_500,
  MAX_TERM_DAYS: 7,
  FEE_FLOOR_BPS: 50,
  FEE_MAX_BPS: 500,
  FEE_MIN_LAMPORTS: 500_000n,
  BOOK_MAX_BPS: 2_000,
  GRACE_S: 86_400,
  SLICE_SPACING_S: 600,
  BRAKE_BPS: 1_000,
  AUCTION_AFTER_S: 43_200,
  FINAL_AFTER_S: 604_800,
} as const;

/** Upfront Diamond fee in lamports (the program's `diamond_fee`, rounded up). */
export function diamondFee(principal: bigint, feeBps7d: number, feeMin: bigint, days: number): bigint {
  const num = principal * BigInt(feeBps7d) * BigInt(days);
  const den = 70_000n;
  const pro = (num + den - 1n) / den;
  return pro > feeMin ? pro : feeMin;
}

/** Debt × (1 + π) that settles a defaulted Diamond loan (the program's `diamond_payoff`). */
export function diamondPayoff(debt: bigint, penaltyBps: number): bigint {
  const num = debt * BigInt(10_000 + penaltyBps);
  return (num + 9_999n) / 10_000n;
}

/**
 * Grace fee for `dtSeconds` inside the grace period: the daily fee rate × 1.5, pro-rata,
 * rounded up (the program's `diamond_grace_fee`).
 */
export function diamondGraceFee(principal: bigint, feeBps7d: number, dtSeconds: number): bigint {
  if (dtSeconds <= 0 || principal === 0n) return 0n;
  const num = principal * BigInt(feeBps7d) * 15_000n * BigInt(dtSeconds);
  const den = 7n * 86_400n * 10_000n * 10_000n;
  return (num + den - 1n) / den;
}

/**
 * What a full `repay_diamond` costs at `now` (unix seconds): the grace fee due (accrued
 * on chain plus what accrues until `now`, capped at maturity + 24 h) and then the debt,
 * × (1 + π) once the loan is in default. Show both parts in quotes and repay screens.
 */
export function diamondRepayQuote(
  loan: { principal: bigint; feeBps7d: number; penaltyBps: number; termEnd: number; graceTs: number; graceFeeDue: bigint; inDefault: boolean },
  now: number,
): { graceFee: bigint; debt: bigint; total: bigint } {
  const from = Math.max(loan.graceTs, loan.termEnd);
  const to = Math.min(now, loan.termEnd + DIAMOND.GRACE_S);
  const graceFee = loan.graceFeeDue + diamondGraceFee(loan.principal, loan.feeBps7d, to - from);
  const debt = diamondPayoff(loan.principal, loan.inDefault ? loan.penaltyBps : 0);
  return { graceFee, debt, total: graceFee + debt };
}

/**
 * D4-H1 floor (q64): no forced sale of a defaulted Diamond loan (slice, auction fill,
 * recovery sale) goes below ⌈payoff · 2^64 / collateral⌉, where payoff = debt × (1 + π).
 */
export function diamondFloorQ64(payoff: bigint, collateral: bigint): bigint {
  if (collateral === 0n) return 0n;
  return (payoff * (1n << 64n) + collateral - 1n) / collateral;
}

/** Diamond auction price (q64) after `elapsedSeconds` of a round: linear to the 50% cusp, never below `floorQ64`. */
export function diamondAuctionPrice(startQ64: bigint, elapsedSeconds: number, floorQ64: bigint): bigint {
  const e = BigInt(Math.min(Math.max(elapsedSeconds, 0), 600));
  const p = (startQ64 * (10_000n - (5_000n * e) / 600n)) / 10_000n;
  return p > floorQ64 ? p : floorQ64;
}

/** q64.64 helpers (prices are lamports per base unit × 2^64). */
export const Q64 = 1n << 64n;
export const q64ToNumber = (q: bigint) => Number(q) / 2 ** 64;
export const numberToQ64 = (x: number) => BigInt(Math.floor(x * 2 ** 64));
