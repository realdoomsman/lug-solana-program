//! Program constants. Values tagged PROVISIONAL in SPEC are launch values; the
//! hard bounds (`MAX_*`, `LENDER_SHARE_MIN_BPS`) cap what `admin` can ever set
//! without a program upgrade (SPEC §6.2).
use anchor_lang::prelude::*;

// ---------------------------------------------------------------- PDA seeds (§6.3)
pub const SEED_CONFIG: &[u8] = b"config";
pub const SEED_POOL: &[u8] = b"pool";
pub const SEED_POOL_VAULT: &[u8] = b"pool_vault";
pub const SEED_INSURANCE: &[u8] = b"insurance";
pub const SEED_TREASURY: &[u8] = b"treasury";
pub const SEED_LENDER: &[u8] = b"lender";
pub const SEED_WREQ: &[u8] = b"wreq";
pub const SEED_JUNSTAKE: &[u8] = b"junstake";
pub const SEED_MARKET: &[u8] = b"market";
pub const SEED_ORACLE: &[u8] = b"oracle";
pub const SEED_SELLER: &[u8] = b"seller";
pub const SEED_LOAN: &[u8] = b"loan";
pub const SEED_LOAN_LOCK: &[u8] = b"loan_lock";
pub const SEED_BORROWER: &[u8] = b"borrower";
pub const SEED_BLOCKED: &[u8] = b"blocked";
pub const SEED_BACKING: &[u8] = b"backing";
pub const SEED_FEE_SINK: &[u8] = b"fee_sink";
pub const SEED_BUNSTAKE: &[u8] = b"bunstake";
pub const SEED_DIAMOND_BOOK: &[u8] = b"diamond_book";
pub const SEED_DIAMOND: &[u8] = b"diamond";
pub const SEED_DLOAN: &[u8] = b"dloan";
pub const SEED_FRESH_BUDGET: &[u8] = b"fresh_budget";
pub const SEED_LIMITS: &[u8] = b"limits";

// ---------------------------------------------------------------- external IDs (§6.1, VALIDATED)
pub const PUMP: Pubkey = pubkey!("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
pub const PUMP_AMM: Pubkey = pubkey!("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
pub const PUMP_FEES: Pubkey = pubkey!("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
pub const AMM_GLOBAL_CONFIG: Pubkey = pubkey!("ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw");
pub const AMM_FEE_CONFIG: Pubkey = pubkey!("5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx");
/// PumpSwap `["__event_authority"]` PDA, a constant so `sell_v2` callers skip a bump search
pub const AMM_EVENT_AUTHORITY: Pubkey = pubkey!("GS4CU59F31iL7aR2Q8zVS8DRrcRnXX1yjQ66TqNVQnaR");
pub const PUMP_GLOBAL: Pubkey = pubkey!("4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf");
pub const PUMP_FEE_CONFIG: Pubkey = pubkey!("8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt");
pub const WSOL: Pubkey = pubkey!("So11111111111111111111111111111111111111112");
pub const TOKEN_2022: Pubkey = pubkey!("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
pub const SPL_TOKEN: Pubkey = pubkey!("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
pub const ATA_PROGRAM: Pubkey = pubkey!("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");

// ---------------------------------------------------------------- pump account discriminators (09 §2)
pub const DISC_AMM_POOL: [u8; 8] = [241, 154, 109, 4, 17, 177, 109, 188];
pub const DISC_AMM_GLOBAL_CONFIG: [u8; 8] = [149, 8, 156, 202, 160, 252, 176, 217];
pub const DISC_FEE_CONFIG: [u8; 8] = [143, 52, 146, 187, 219, 123, 76, 155];
pub const DISC_BONDING_CURVE: [u8; 8] = [23, 183, 248, 55, 96, 216, 172, 96];
pub const DISC_SHARING_CONFIG: [u8; 8] = [216, 74, 9, 0, 56, 140, 93, 75];
pub const DISC_UVA: [u8; 8] = [86, 255, 112, 14, 102, 53, 154, 250];
// instruction discriminators
pub const IX_AMM_SELL_V2: [u8; 8] = [93, 246, 130, 60, 231, 233, 64, 178];
pub const IX_AMM_CLOSE_UVA: [u8; 8] = [249, 69, 164, 218, 150, 103, 84, 138];

// ---------------------------------------------------------------- units
pub const BPS: u64 = 10_000;
pub const SECONDS_PER_YEAR: u64 = 31_536_000;
pub const DAY: i64 = 86_400;
pub const HOUR: i64 = 3_600;
pub const LAMPORTS_PER_SOL: u64 = 1_000_000_000;
/// pump AMM mcap basis for mayhem pools (09 §5.2).
pub const MAYHEM_SUPPLY: u64 = 1_000_000_000_000_000;

// ---------------------------------------------------------------- hard bounds (§6.2)
/// Owner spec 2026-12-14: borrowers open up to ~83% LTV on the exit value of the whole bag.
pub const MAX_LTV0_BPS: u16 = 8_300;
/// Liquidation trigger: value ≤ debt / LT. LT ≤ 95% keeps the trigger ≥ debt × 1.05.
pub const MAX_LT_BPS: u16 = 9_500;
pub const MAX_LT_FULL_BPS: u16 = 9_500;
pub const MAX_TERM_DAYS: u16 = 30;
pub const MAX_ORIGINATION_BPS: u16 = 200;
pub const LENDER_SHARE_MIN_BPS: u16 = 8_500;
pub const MAX_PENALTY_BPS: u16 = 1_000;
/// Rate-curve bounds for set_params (I-6): 2× the §5.2 provisional values (base 24%/36%,
/// slope1 10%, slope2 80%, U_opt 60%), so a bad parameter change cannot price new loans
/// at several hundred percent APR.
pub const MAX_BASE_APR_BPS: u32 = 7_200;
pub const MAX_SLOPE1_BPS: u32 = 2_000;
pub const MAX_SLOPE2_BPS: u32 = 16_000;
pub const MIN_U_OPT_BPS: u32 = 4_000;
pub const MAX_U_OPT_BPS: u32 = 9_000;

// ---------------------------------------------------------------- terms (owner spec 2026-12-14)
/// One terms set for every coin: no age tiers. `Market.tier` stays a byte for layout and
/// must be `TIER_ID` (0). The per-market LTV0/LT stored at listing are ceilings under these.
/// LTV applies to the exit value of the whole bag (`risk::p_orig`), so depth and bag size
/// lower the SOL a token borrows automatically (ops/lug/OWNER-SPEC.md, HIGH-LTV.md §1).
pub struct TierParams {
    pub ltv0_bps: u16,
    pub warn_bps: u16,
    pub lt_bps: u16,
    pub lt_full_bps: u16,
    pub base_apr_bps: u32,
    pub terms: &'static [u16],
}
pub const TIER_ID: u8 = 0;
pub const TIER: TierParams = TierParams {
    ltv0_bps: 8_300,
    warn_bps: 8_700,
    lt_bps: 9_000,
    lt_full_bps: 9_000,
    base_apr_bps: 3_600,
    terms: &[1, 3, 7, 14, 30],
};
pub fn tier_params(_tier: u8) -> &'static TierParams {
    &TIER
}

// ---------------------------------------------------------------- eligibility (§3.4, §4.4)
#[cfg(not(feature = "devnet-gates"))] pub const MIN_R_LAMPORTS: u64 = 150 * LAMPORTS_PER_SOL;
pub const MAX_OBS_AGE_S: i64 = 90;
pub const MAX_SPOT_TWAP_DEV_BPS: u64 = 1_000;
/// The screener reference price passed to list_market may be at most this old at execution
/// (Squads proposals wait for the owner's approvals); older or missing → the listing fails.
pub const MAX_REF_AGE_S: i64 = 72 * HOUR;
/// Young coins (owner decision 2026-12-14, ops/lug/HIGH-LTV.md §5.4 option a): loans opened on
/// a coin younger than this since graduation count in `Pool.young_debt`, which must fit in the
/// spendable FreshBudget at every young open; their write-offs hit FreshBudget first. Coins
/// < 7 d lose 160–220 SOL per 100 SOL lent per month at any LTV, so they stay eligible but are
/// funded by their own budget, never by insurance or LP equity.
pub const YOUNG_COIN_AGE_S: i64 = 7 * DAY;
/// Most of the spendable treasury that one daily sweep may move into FreshBudget.
pub const FRESH_SWEEP_MAX_BPS: u16 = 10_000;
pub const FRESH_SWEEP_SPACING_S: i64 = DAY;
/// Token-2022 mint extensions allowed as collateral: MetadataPointer(18),
/// TokenMetadata(19), GroupPointer(20), TokenGroup(21), GroupMemberPointer(22),
/// TokenGroupMember(23). Anything else (fees, hooks, delegates, close authority,
/// pausable, ...) is rejected (03 §4.1, Magpie H-01).
pub const T22_ALLOWED_EXTS: [u16; 6] = [18, 19, 20, 21, 22, 23];
/// Jump bound applies when the attested insider share X is at least this (§3.4, §4.6).
pub const INSIDER_JB_BPS: u16 = 1_000;
/// Jump-bound margin m and floor (§4.6).
pub const JB_MARGIN_BPS: u64 = 500;
pub const JB_MIN_BPS: u64 = 500;

// ---------------------------------------------------------------- oracle (§4.2, §4.3)
pub const OBS_LEN: usize = 64;
pub const MIN_OBS_SPACING_S: i64 = 60;
pub const OBS_CLAMP_BPS: u64 = 1_000;
pub const TWAP30_S: i64 = 1_800;
/// TWAP_2m (§4.5): the confirmation window, read from the unclamped `conf` ring.
pub const TWAP2M_S: i64 = 120;
pub const STABLE_GROWTH_BPS_PER_HOUR: u64 = 600;
pub const MAX_CRANK_MARKETS: usize = 8;
/// Confirmation ring (README gap 1): raw p_mid, at most one sample per slot and
/// ≥ CONF_SPACING_S apart, so 64 entries span ≥ 128 s even when spammed.
pub const CONF_LEN: usize = 64;
pub const CONF_SPACING_S: i64 = 2;
/// A sample counts for at most this long; a one-slot dump weighs ≤ 15/120 of TWAP_2m.
pub const CONF_MAX_HOLD_S: i64 = 15;
/// TWAP_2m exists only when samples cover ≥ 80% of the window.
pub const CONF_MIN_COVER_BPS: u64 = 8_000;
/// Keeper-sale anchor (R6-M1): all three samples of the median must be at most this old
/// (the newest also ≤ CONF_MAX_HOLD_S). Two dumped samples must then land in the 30 s before
/// the sale, among the keeper's own; keepers cranking every ≤ 10 s meet it without extra
/// cranks, slower keepers crank twice before selling.
pub const SALE_ANCHOR_MAX_AGE_S: i64 = 30;

// ---------------------------------------------------------------- manipulation bounds (docs/oracle-attack.md)
/// Per-market k: Flex token debt ≤ k·f_a·R_locked, R_locked at min(p_mid, TWAP30, stable)
/// (`Px::r_locked_guarded`, pump::attack_fee_bps). The listing
/// default is 0.76 (owner spec 2026-12-14, ops/lug/HIGH-LTV.md §1): at 83% LTV with
/// whole-position sales the third-party dump-and-rebuy attack breaks even at 0.21%·R; 0.76
/// keeps research/11's 0.911 margin (≈ 0.19% of R at f_a = 25 bps). Above ~0.8 needs a
/// program re-review (R6b-L1).
pub const DEFAULT_MANIP_K_BPS: u16 = 7_600;
/// Hard ceiling for k (0.8, review 9 R9-I1): the third-party dump-and-rebuy break-even at 83%
/// LTV with whole-position sales is k* ≈ 0.85 (HIGH-LTV.md §5.1; harness 0.863), so the
/// "re-review above 0.8" rule is a program bound. Above that only a program upgrade. A k
/// stored above it before it was lowered (devnet markets) is read as the ceiling
/// (`io::observe`, `add_collateral`).
pub const MAX_MANIP_K_BPS: u16 = 8_000;
// Invariant for the confirmed-slide floor (SLIDE_FLOOR_SLACK_BPS): open/add_collateral cap a
// market's Flex collateral at spot value ≤ k·f_a·R_locked / TIER.ltv0 (`collateral_within_manip_cap`
// with the tier LTV0), so with k < TIER.ltv0 (both in bps) that collateral is worth less than
// f_a·R_locked, the round-trip fee an attacker pays to dump and rebuy the pool: holding a dump
// through the samples to reach the 25% branch costs more than the loan can return.
const _: () = assert!(MAX_MANIP_K_BPS < TIER.ltv0_bps);
/// Diamond's floor proofs (D4-H1, ≤ 27% of the price at open) assume π ≤ 8%: `raise_diamond`
/// refuses while Config.penalty_bps is above this (review 9 R9-I2). Diamond is off at launch.
pub const DIAMOND_MAX_PENALTY_BPS: u16 = 800;
/// Pools with more than 1% of their LP outstanding take no new borrows (third-party
/// LPs recapture lp fees; 99.6% of canonical pools have 0%, docs/oracle-attack.md).
pub const MAX_LP_OUTSTANDING_BPS: u64 = 100;
/// κ: TWAP-confirmed sales may hand an attacker at most this share of the dump's cost.
pub const DISLOCATION_BUDGET_BPS: u64 = 5_000;
pub const DISLOCATION_WINDOW_S: i64 = 600;
/// Sale-time manipulation cap window (H-2): anchor value of *forced* sales (keeper
/// liquidations, auction fills, ADL/SL) per market per window ≤ k·f_a·R_ref/LTV0.
/// Voluntary sales (repay_with_collateral, take-profit) are not charged (F-1,
/// docs/oracle-attack.md §4.2).
pub const SALE_WINDOW_S: i64 = 120;
/// ADL/SL may fill at most this share of a sale window, so keeper liquidations of
/// unhealthy loans always keep the rest (F-1).
pub const PROTECTION_SALE_SHARE_BPS: u64 = 5_000;
/// Auction start/reset floor: ≥ (1 − 50%) × the loan's value at the clamped TWAP30 (C-1)
/// when a fresh TWAP_2m also anchors the price.
pub const AUCTION_ANCHOR_FLOOR_BPS: u64 = 5_000;
/// Without a TWAP_2m (sparse confirmation ring) the slow anchor is the only defence
/// against a same-tx dump: ≥ 90% × value at TWAP30; the decay supplies the discount (N-4).
pub const AUCTION_SPARSE_FLOOR_BPS: u64 = 9_000;

// ---------------------------------------------------------------- loans (§3.2, §3.7)
/// 0.02 SOL (ops/lug/HIGH-LTV.md §5.5, 10 SOL seed): rent the borrower fronts is ≈ 0.0065 SOL
/// (refunded at close); a keeper sale costs 0.0005–0.005 SOL in priority fees.
pub const MIN_PRINCIPAL: u64 = LAMPORTS_PER_SOL / 50;
/// A relayed (gasless) open reimburses the relayer's rent up to this share of the principal
/// (and RELAYER_REIMB_MAX); the rest comes back to the relayer from the rent refund at close.
pub const RELAYER_REIMB_PRINCIPAL_BPS: u64 = 1_000;
/// Smallest keeper share of a liquidation penalty (lamports): on a dust loan the keeper takes
/// the whole penalty (≤ D·π ≈ 0.002 SOL at MIN_PRINCIPAL, less when the fill leaves a thinner
/// surplus: ≈ 0.0016 SOL measured on the fork), which pays the liquidate tx up to ≈ 5M
/// µlamports/CU of priority on the 300k limit; above that our keeper absorbs the cost
/// (ops/lug/OWNER-SPEC.md §2). Taken from the penalty, i.e. only from the surplus.
pub const KEEPER_FEE_MIN: u64 = 2_000_000;
pub const DEFAULT_ORIGINATION_BPS: u16 = 100;
pub const ORIGINATION_INSURANCE_BPS: u64 = 2_500;
pub const GRACE_S: i64 = 24 * HOUR;
pub const GRACE_RATE_MULT_BPS: u64 = 15_000;
pub const EXTEND_GRACE_LIMIT_S: i64 = 12 * HOUR;
pub const RELAYER_REIMB_MAX: u64 = 10_000_000;
pub const COLLATERAL_CAP_T_BPS: u64 = 1_000;
/// Recorded in `Market.per_wallet_cap_bps` at listing. Not enforced: a wallet holds one loan
/// per coin (LoanLock), so the per-wallet share is `Limits.per_loan_cap_bps`.
pub const PER_WALLET_CAP_BPS: u16 = 2_500;
// Size limits of new borrows (`state::Limits`, set by the admin through `set_limits`). The
// DEFAULT_* values are the launch constants and apply until the Limits PDA exists; MIN/MAX
// are the hard bounds `set_limits` enforces (RiskDesk 2026-12-21; owner decision 2026-12-21:
// one coin and one loan may take up to the whole pool, the depth term r_cap·R_real and the
// manipulation cap k·f_a·R_locked always bound them, ops/mainnet/upgrades/limits/RUNBOOK.md).
/// One loan ≤ this share of the coin's cap.
pub const DEFAULT_PER_LOAN_CAP_BPS: u16 = 2_500;
pub const MIN_PER_LOAN_CAP_BPS: u16 = 1_000;
pub const MAX_PER_LOAN_CAP_BPS: u16 = 10_000;
/// New debt per coin per hourly window ≤ this share of the coin's cap (anti-pump latency). The
/// window tumbles (it restarts with the first borrow ≥ 1 h after it opened), so a burst across a
/// window edge can reach 2× this share within seconds: at the 50% maximum the whole cap. A single
/// loan is new debt in one window, so it never exceeds this share (R10-I1).
pub const DEFAULT_GROWTH_WINDOW_BPS: u16 = 2_500;
pub const MIN_GROWTH_WINDOW_BPS: u16 = 1_000;
pub const MAX_GROWTH_WINDOW_BPS: u16 = 5_000;
/// Per-coin debt ≤ 7.5% of pool equity (ops/lug/HIGH-LTV.md §5.5: with insurance ≥ 45% of an
/// 85%-utilised book, a total loss on one coin is ≈ 16% of insurance; 0.997 of months stay
/// within insurance at tier B's loss rate). Up to 100% by owner decision: one coin gapping
/// −80% at max LTV loses ≈ 0.71 × its debt (RiskDesk), an accepted concentration risk.
#[cfg(not(feature = "devnet-gates"))] pub const DEFAULT_TOKEN_CAP_EQUITY_BPS: u16 = 750;
pub const MIN_TOKEN_CAP_EQUITY_BPS: u16 = 100;
pub const MAX_TOKEN_CAP_EQUITY_BPS: u16 = 10_000;
/// The shared §3.7 R-scaled coin cap (Flex + Diamond): starts at this share of R_real,
/// doubles every CAP_DOUBLING_S up to the max. Flex debt is also bound by the manipulation
/// cap k·f_a·R_locked (default k 0.76 ≈ 0.19%·R, HIGH-LTV.md §1).
pub const DEFAULT_CAP_START_R_BPS: u16 = 50;
pub const DEFAULT_CAP_MAX_R_BPS: u16 = 200;
pub const MIN_CAP_START_R_BPS: u16 = 25;
pub const MAX_CAP_START_R_BPS: u16 = 200;
pub const MAX_CAP_MAX_R_BPS: u16 = 400;
/// Insurance ≥ this share of the book it backs (every loan except young-coin loans, which
/// FreshBudget backs): ops/lug/HIGH-LTV.md §4, the gross worst month of the ≥ 7 d book at 83%
/// LTV with whole-position sales is 43%. Was book ≤ 10 × insurance.
pub const DEFAULT_INSURANCE_BOOK_MIN_BPS: u16 = 4_500;
/// 30%: below it insurance alone covers less than a simultaneous −51% gap across a max-LTV
/// book (RiskDesk 2026-12-21); lower needs a program change.
pub const MIN_INSURANCE_BOOK_MIN_BPS: u16 = 3_000;
pub const MAX_INSURANCE_BOOK_MIN_BPS: u16 = 10_000;
const _: () = assert!(
    MIN_TOKEN_CAP_EQUITY_BPS <= DEFAULT_TOKEN_CAP_EQUITY_BPS && DEFAULT_TOKEN_CAP_EQUITY_BPS <= MAX_TOKEN_CAP_EQUITY_BPS
);
const _: () = assert!(MIN_PER_LOAN_CAP_BPS <= DEFAULT_PER_LOAN_CAP_BPS && DEFAULT_PER_LOAN_CAP_BPS <= MAX_PER_LOAN_CAP_BPS);
const _: () = assert!(MIN_GROWTH_WINDOW_BPS <= DEFAULT_GROWTH_WINDOW_BPS && DEFAULT_GROWTH_WINDOW_BPS <= MAX_GROWTH_WINDOW_BPS);
const _: () = assert!(
    MIN_INSURANCE_BOOK_MIN_BPS <= DEFAULT_INSURANCE_BOOK_MIN_BPS && DEFAULT_INSURANCE_BOOK_MIN_BPS <= MAX_INSURANCE_BOOK_MIN_BPS
);
const _: () = assert!(
    MIN_CAP_START_R_BPS <= DEFAULT_CAP_START_R_BPS
        && DEFAULT_CAP_START_R_BPS <= MAX_CAP_START_R_BPS
        && DEFAULT_CAP_START_R_BPS <= DEFAULT_CAP_MAX_R_BPS
        && DEFAULT_CAP_MAX_R_BPS <= MAX_CAP_MAX_R_BPS
);
pub const CAP_DOUBLING_S: i64 = 7 * DAY;
pub const MAX_RAISE_PER_DAY_MULT: u128 = 2;

// ---------------------------------------------------------------- liquidation (§4.5, §6.8)
pub const DEFAULT_PENALTY_BPS: u16 = 1_000;
pub const SOFT1_CLOSE_BPS: u64 = 2_000;
pub const SOFT2_CLOSE_BPS: u64 = 5_000;
pub const SOFT_ROUND_SPACING_SLOTS: u64 = 10;
pub const AUCTION_AFTER_S: i64 = 60;
pub const AUCTION_TAIL_S: i64 = 600;
pub const AUCTION_CUSP_BPS: u64 = 5_000;
/// slippage ladder by seconds since breach: (upper bound, bps)
pub const SLIP_LADDER: [(i64, u64); 3] = [(20, 300), (40, 600), (60, 1_200)];
pub const SLIP_MAX_BPS: u64 = 2_500;
/// Most slip the oracle floor of a keeper sale allows below the anchored quote (R6-L2): the
/// ladder above widens only the live-quote term, because the anchor already follows a real
/// fall (`Prices::p_sale_anchor`). 6% = the ladder's second step.
pub const ORACLE_FLOOR_SLIP_MAX_BPS: u64 = 600;
/// K-22 fast slides: once the newest earlier-slot sample shows the sale no longer paying the
/// debt, a HARD/Expiry sale whose breach is past LT_full on the prior-slot confirmation pair
/// may fill down to that sample's quote less this, so it lands at the real pool price while
/// the median anchor lags (the newest sample trails a 5 %/s slide by ~1–2 s at the keeper's
/// cadence) instead of reverting until the slide stops. It bounds what a compromised keeper
/// (`min_px_q64` = 0) can sell for; a dump held through a sample to reach it does not pay
/// while k < the tier's LTV0 (`MAX_MANIP_K_BPS`, below; HIGH-LTV.md §5.1).
pub const SLIDE_FLOOR_SLACK_BPS: u64 = 2_500;

// ---------------------------------------------------------------- protection (§6.9, §5.3)
pub const ADL_PENALTY_BPS: u64 = 100;
pub const ADL_KEEPER_BPS: u64 = 25;
pub const PROTECTION_FEE_BPS: u64 = 25;
pub const PROTECTION_KEEPER_BPS: u64 = 5;
pub const PROTECTION_SLIP_BPS: u64 = 300;
pub const MIN_PERSIST_S: u32 = 60;
/// offchain-review-1 H-1: a TP/SL set or changed must be this far beyond every current price
/// (TP above the highest, SL below the lowest), so no new rule is in the money when set and
/// one fires only after a sustained ≥ 2% move held for its `persist_s`. A same-slot read
/// gap (spot vs the prior-slot sample) stays well inside 2% outside a dump; a tighter
/// stop is noise on these coins, and an immediate sale is `repay_with_collateral`.
pub const PROTECTION_TRIGGER_MARGIN_BPS: u64 = 200;
pub const MAX_RWC_SLIPPAGE_BPS: u16 = 1_000;

// ---------------------------------------------------------------- lender side (§5)
pub const DEAD_SHARES_LAMPORTS: u64 = 10_000_000;
pub const JUNIOR_COOLDOWN_S: i64 = 13 * DAY;
pub const JUNIOR_WITHDRAW_MAX_UTIL_BPS: u64 = 9_000;
pub const DEFAULT_UTIL_CAP_BPS: u16 = 8_500;
pub const DEFAULT_JUNIOR_MIN_BPS: u16 = 2_000;
pub const DEFAULT_JUNIOR_WEIGHT_BPS: u32 = 20_000;
pub const INSURANCE_TARGET_DEBT_BPS: u64 = 1_000;
pub const INSURANCE_TARGET_CAP_BPS: u64 = 9_500;
pub const BOOK_JUNIOR_MULT: u128 = 5;
pub const LP_PAUSE_MAX_S: i64 = 24 * HOUR;
pub const LIQ_PAUSE_MAX_S: i64 = 6 * HOUR;

// ---------------------------------------------------------------- backing (§5.7)
pub const BACKING_REQUIRED_BPS: u64 = 2_500;
pub const BACKING_COOLDOWN_S: i64 = 13 * DAY;
pub const BACKING_SPILL_MULT: u64 = 2;
pub const RECLAIM_IDLE_S: i64 = 30 * DAY;

// ---------------------------------------------------------------- Diamond (§3.6, PROVISIONAL)
/// Hard bounds: LTV ≤ 25%, term ≤ 7 d, fee ≥ 0.5% per 7 d, book ≤ 20% of pool capital.
pub const DIAMOND_MAX_LTV_BPS: u16 = 2_500;
pub const DIAMOND_MAX_TERM_DAYS: u16 = 7;
pub const DIAMOND_FEE_FLOOR_BPS: u16 = 50;
pub const DIAMOND_FEE_MAX_BPS: u16 = 500;
/// Minimum upfront fee (per loan) and its admin ceiling.
pub const DIAMOND_FEE_MIN_LAMPORTS: u64 = 500_000;
pub const DIAMOND_FEE_MIN_MAX_LAMPORTS: u64 = 10_000_000;
pub const DIAMOND_BOOK_MAX_BPS: u16 = 2_000;
/// The Diamond book is also ≤ this × spendable insurance (SPEC §3.6.5): insurance must
/// carry a correlated L1 crash in which half the book hits the floor and recovers nothing.
pub const DIAMOND_BOOK_INSURANCE_MULT: u128 = 2;
/// Free grace after maturity before anyone may mark the default.
pub const DIAMOND_GRACE_S: i64 = 24 * HOUR;
/// Minimum time between two default slices in one market.
pub const DIAMOND_SLICE_SPACING_S: i64 = 600;
/// Share of the market's forced-sale window default slices and Diamond auction fills
/// may fill; Flex liquidations always keep the rest.
pub const DIAMOND_SALE_SHARE_BPS: u64 = 2_500;
/// Dislocation brake: no slice while p_mid < (1 − X)·max(TWAP30, TWAP_2m).
pub const DIAMOND_BRAKE_BPS: u64 = 1_000;
pub const DIAMOND_SLIP_BPS: u64 = 300;
/// Stuck bound: the keeperless auction may open this long after the default (at once when
/// pump's sell is disabled), and only once no slice of the loan has landed for
/// DIAMOND_STALL_S (D4-L3): a sale that is progressing is never switched to the auction.
pub const DIAMOND_AUCTION_AFTER_S: i64 = 12 * HOUR;
pub const DIAMOND_STALL_S: i64 = 2 * HOUR;
/// Termination bound: from this long after the default the auction stops resetting. Its
/// last round decays to the cusp, never below the floor (D4-M1); a lot still unsold when
/// that round ends is surrendered to insurance (`settle_diamond`).
pub const DIAMOND_FINAL_AFTER_S: i64 = 7 * DAY;

// ---------------------------------------------------------------- pause flags (§6.2)
pub const PAUSE_BORROW: u16 = 1 << 0;
pub const PAUSE_LP_DEPOSIT: u16 = 1 << 1;
pub const PAUSE_LP_WITHDRAW: u16 = 1 << 2;
pub const PAUSE_LIQUIDATE: u16 = 1 << 3;
pub const PAUSE_PROTECTION: u16 = 1 << 4;
pub const PAUSE_ALL: u16 = PAUSE_BORROW | PAUSE_LP_DEPOSIT | PAUSE_LP_WITHDRAW | PAUSE_LIQUIDATE | PAUSE_PROTECTION;

#[cfg(test)]
mod tests {
    use super::*;

    /// Hand-typed IDs must equal the library constants (a typo that still
    /// decodes would silently weaken owner / program checks).
    #[test]
    fn ids_match_libraries_and_pump_idls() {
        assert_eq!(SPL_TOKEN, anchor_spl::token::ID);
        assert_eq!(TOKEN_2022, anchor_spl::token_2022::ID);
        assert_eq!(ATA_PROGRAM, anchor_spl::associated_token::ID);
        assert_eq!(WSOL, anchor_spl::token::spl_token::native_mint::ID);
        // research/ lives next to program/ (or under /mnt/c when tests run in the WSL copy)
        let idl_dir = [
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../research/pump-idl"),
            std::path::PathBuf::from("/mnt/c/tech/lend-lab/research/pump-idl"),
        ]
        .into_iter()
        .find(|p| p.join("pump_amm.json").exists())
        .expect("research/pump-idl not found");
        for (file, id) in [("pump.json", PUMP), ("pump_amm.json", PUMP_AMM), ("pump_fees.json", PUMP_FEES)] {
            let s = std::fs::read_to_string(idl_dir.join(file)).unwrap();
            let needle = format!("\"address\": \"{id}\"");
            assert!(s.contains(&needle), "{file} address != {id}");
        }
        let pda = |seeds: &[&[u8]], p: &Pubkey| Pubkey::find_program_address(seeds, p).0;
        assert_eq!(pda(&[b"global_config"], &PUMP_AMM), AMM_GLOBAL_CONFIG);
        assert_eq!(pda(&[b"__event_authority"], &PUMP_AMM), AMM_EVENT_AUTHORITY);
        assert_eq!(pda(&[b"global"], &PUMP), PUMP_GLOBAL);
        assert_eq!(pda(&[b"fee_config", PUMP_AMM.as_ref()], &PUMP_FEES), AMM_FEE_CONFIG);
        assert_eq!(pda(&[b"fee_config", PUMP.as_ref()], &PUMP_FEES), PUMP_FEE_CONFIG);
    }
}

// ---------------------------------------------------------------- devnet staging only
// Cargo feature `devnet-gates`, off by default and never in a mainnet build (owner approval
// 2026-12-12, devnet staging): testers run a real borrow loop on ~100 SOL devnet pools. The
// default build keeps every mainnet value above and the same bytes (each override is a
// one-line `cfg` on the original line, or sits here at the end, so no error location moves).
// The build only compiles with the devnet/dev program ID (guard in lib.rs).
#[cfg(feature = "devnet-gates")]
pub const MIN_R_LAMPORTS: u64 = 20 * LAMPORTS_PER_SOL;
/// Default per-coin cap as a share of pool equity: 30% on devnet (mainnet 7.5%), so the ~1.5 SOL
/// staging pool (1 SOL senior + 0.5 SOL junior) gives a ≈ 0.45 SOL coin cap and a 0.1 SOL loan
/// fits the 25% per-loan share. The book still needs insurance (book ≤ 10 × insurance).
#[cfg(feature = "devnet-gates")]
pub const DEFAULT_TOKEN_CAP_EQUITY_BPS: u16 = 3_000;
/// Multiplier on the manipulation cap k·f_a·R (open-time cap and sale-time window alike;
/// `risk::manipulation_cap`, `risk::sale_window_limit`); the k and LTV formulas are
/// unchanged. 1 on mainnet. Devnet 10: at R = 100 SOL, k = 0.35 and f_a ≈ 25 bps the Flex
/// cap is ≈ 0.875 SOL, so the 25% per-loan share (≈ 0.22 SOL) clears the 0.1 SOL minimum.
#[cfg(not(feature = "devnet-gates"))]
pub const MANIP_CAP_MULT: u128 = 1;
#[cfg(feature = "devnet-gates")]
pub const MANIP_CAP_MULT: u128 = 10;
/// The only program ID a `devnet-gates` build compiles with.
#[cfg(feature = "devnet-gates")]
pub const DEVNET_PROGRAM_ID: Pubkey = pubkey!("5ngdqLkba9i6Vy8Yaj7bq2d7CUZCZ7RyQ4MHcBrXgiBC");
