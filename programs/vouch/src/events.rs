//! Events (SPEC §6.6). Every event carries slot and ts; lamports and token
//! amounts are separate fields, never mixed (I-03).
use anchor_lang::prelude::*;

#[event]
pub struct Initialized {
    pub slot: u64,
    pub ts: i64,
    pub admin: Pubkey,
    pub dead_shares_lamports: u64,
}

#[event]
pub struct RolesSet {
    pub slot: u64,
    pub ts: i64,
    pub admin: Pubkey,
    pub guardian: Pubkey,
    pub risk_attestor: Pubkey,
    pub relayer: Pubkey,
}

#[event]
pub struct KeeperRemoved {
    pub slot: u64,
    pub ts: i64,
    pub keeper: Pubkey,
    pub by: Pubkey,
}

#[event]
pub struct ParamsSet {
    pub slot: u64,
    pub ts: i64,
    pub lender_share_bps: u16,
    pub insurance_share_bps: u16,
    pub treasury_share_bps: u16,
    pub origination_bps: u16,
    pub penalty_bps: u16,
    pub max_loan: u64,
    pub max_book: u64,
    pub outside_lp_enabled: bool,
}

#[event]
pub struct LimitsSet {
    pub slot: u64,
    pub ts: i64,
    pub token_cap_equity_bps: u16,
    pub per_loan_cap_bps: u16,
    pub growth_window_bps: u16,
    pub cap_start_r_bps: u16,
    pub cap_max_r_bps: u16,
    pub insurance_book_min_bps: u16,
    pub young_gate_s: u32,
}

#[event]
pub struct Paused {
    pub slot: u64,
    pub ts: i64,
    pub scopes: u16,
    pub lp_until: i64,
    pub liq_until: i64,
    pub by: Pubkey,
}

#[event]
pub struct WindDown {
    pub slot: u64,
    pub ts: i64,
    pub scopes: u16,
    pub until: i64,
}

#[event]
pub struct Deposited {
    pub slot: u64,
    pub ts: i64,
    pub tranche: u8,
    pub owner: Pubkey,
    pub lamports: u64,
    pub shares: u128,
    pub share_price_q64: u128,
}

#[event]
pub struct Withdrawn {
    pub slot: u64,
    pub ts: i64,
    pub tranche: u8,
    pub owner: Pubkey,
    pub lamports: u64,
    pub shares: u128,
    pub share_price_q64: u128,
}

#[event]
pub struct WithdrawQueued {
    pub slot: u64,
    pub ts: i64,
    pub tranche: u8,
    pub owner: Pubkey,
    pub seq: u64,
    pub lamports: u64,
    pub shares: u128,
    pub share_price_q64: u128,
}

#[event]
pub struct WithdrawPaid {
    pub slot: u64,
    pub ts: i64,
    pub tranche: u8,
    pub owner: Pubkey,
    pub seq: u64,
    pub lamports: u64,
    pub shares: u128,
    pub share_price_q64: u128,
}

#[event]
pub struct JuniorWithdrawRequested {
    pub slot: u64,
    pub ts: i64,
    pub owner: Pubkey,
    pub shares: u128,
    pub value_at_request: u64,
    pub cancelled: bool,
}

#[event]
pub struct MarketListed {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub tier: u8,
    pub ltv0: u16,
    pub lt: u16,
    pub lt_full: u16,
    pub base_debt_cap: u64,
    pub insider_bps: u16,
    pub by_role: u8,
}

#[event]
pub struct MarketTightened {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub tier: u8,
    pub ltv0: u16,
    pub lt: u16,
    pub lt_full: u16,
    pub base_debt_cap: u64,
    pub insider_bps: u16,
    pub borrow_hold_until: i64,
    pub status: u8,
    pub by_role: u8,
}

#[event]
pub struct MarketRaised {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub tier: u8,
    pub ltv0: u16,
    pub lt: u16,
    pub lt_full: u16,
    pub base_debt_cap: u64,
    pub insider_bps: u16,
    pub status: u8,
    pub by_role: u8,
}

#[event]
pub struct WalletBlocked {
    pub slot: u64,
    pub ts: i64,
    pub market: Pubkey,
    pub wallet: Pubkey,
    pub reason_code: u16,
    pub blocked: bool,
}

#[event]
pub struct PriceObserved {
    pub slot: u64,
    pub ts: i64,
    pub market: Pubkey,
    pub p_mid_q64: u128,
    pub twap30_q64: u128,
    pub p_stable_q64: u128,
    pub r_real: u64,
    pub in_gate_since: i64,
    pub appended: bool,
}

#[event]
pub struct LoanOpened {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub borrower: Pubkey,
    pub mint: Pubkey,
    pub collateral_tokens: u64,
    pub principal: u64,
    pub rate_bps: u32,
    pub term_end: i64,
    pub p_orig_q64: u128,
    pub ltv_bps: u64,
    pub origination_fee: u64,
    pub relayer_reimb: u64,
}

#[event]
pub struct Repaid {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub payer: Pubkey,
    pub lamports: u64,
    pub interest_paid: u64,
    pub principal_paid: u64,
    pub new_debt: u64,
}

#[event]
pub struct CollateralAdded {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens: u64,
    pub new_collateral: u64,
}

#[event]
pub struct CollateralWithdrawn {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens: u64,
    pub new_collateral: u64,
    pub new_debt: u64,
}

#[event]
pub struct Extended {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub new_debt: u64,
    pub new_rate_bps: u32,
    pub new_term_end: i64,
}

#[event]
pub struct LoanClosed {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens_returned: u64,
}

#[event]
pub struct ProtectionSet {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub adl_armed: bool,
    pub adl_trigger_bps: u16,
    pub adl_target_bps: u16,
    pub tp_armed: bool,
    pub tp_trigger_q64: u128,
    pub sl_armed: bool,
    pub sl_trigger_q64: u128,
}

#[event]
pub struct ProtectionExecuted {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    /// 0 ADL, 1 TP, 2 SL, 3 repay_with_collateral
    pub kind: u8,
    pub tokens_sold: u64,
    pub proceeds: u64,
    pub debt_repaid: u64,
    pub fee: u64,
    pub surplus_lamports: u64,
    pub tokens_returned: u64,
}

#[event]
pub struct Flagged {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    /// the loan's breach after this flag: 0 none (cleared, or never breached), 1 soft,
    /// 2 hard, 3 expiry. A healthy spot that prior-slot prices do not confirm leaves the
    /// breach as it was (R7-M1), so this is the breach kept, not the spot reading
    pub kind: u8,
    pub ltv_spot_bps: u64,
    pub ltv_conf_bps: u64,
}

#[event]
pub struct Liquidated {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    /// 1 soft-1, 2 soft-2, 3 hard, 4 expiry
    pub kind: u8,
    pub tokens_sold: u64,
    pub proceeds: u64,
    pub debt_repaid: u64,
    pub penalty: u64,
    pub keeper_fee: u64,
    pub insurance_fee: u64,
    pub lender_fee: u64,
    pub surplus_lamports: u64,
    pub tokens_returned: u64,
    pub ltv_before_bps: u64,
    pub ltv_after_bps: u64,
}

#[event]
pub struct AuctionStarted {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub price_q64: u128,
    pub tokens: u64,
}

#[event]
pub struct AuctionBid {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub price_q64: u128,
    pub tokens: u64,
    pub lamports: u64,
    pub bidder: Pubkey,
    pub debt_repaid: u64,
    pub surplus_lamports: u64,
}

#[event]
pub struct BadDebt {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub amount: u64,
    pub from_penalty: u64,
    pub from_backing: u64,
    pub from_insurance: u64,
    pub from_junior: u64,
    pub from_senior: u64,
    /// FreshBudget's part (young-coin Flex loans only), taken after the coin's Backing
    pub from_fresh: u64,
}

#[event]
pub struct FeeRouteChanged {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub ok: bool,
    pub lamports: u64,
}

#[event]
pub struct BackingSwept {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub ok: bool,
    pub lamports: u64,
}

#[event]
pub struct BackingSpilled {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub ok: bool,
    pub lamports: u64,
}

#[event]
pub struct BackingChanged {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub owner: Pubkey,
    /// 0 init, 1 deposit, 2 withdraw requested, 3 withdraw completed
    pub action: u8,
    pub lamports: u64,
    pub balance: u64,
}

#[event]
pub struct TreasuryCollected {
    pub slot: u64,
    pub ts: i64,
    pub to: Pubkey,
    pub lamports: u64,
}

#[event]
pub struct MarketReclaimed {
    pub slot: u64,
    pub ts: i64,
    pub mint: Pubkey,
    pub lamports: u64,
}

/// Manipulation cap k changed (docs/oracle-attack.md). Raising it above the
/// no-arbitrage bound relies on arbitrage inside the confirmation window.
#[event]
pub struct ManipKSet {
    pub slot: u64,
    pub ts: i64,
    pub market: Pubkey,
    pub old_k_bps: u16,
    pub new_k_bps: u16,
    pub by: Pubkey,
}

#[event]
pub struct OracleMigrated {
    pub slot: u64,
    pub ts: i64,
    pub market: Pubkey,
    pub old_len: u32,
    pub new_len: u32,
}

/// Wind-down distribution (§10.3): `source` 0 = insurance, 1 = Backing of `mint`, 2 = FreshBudget.
#[event]
pub struct WindDownDistributed {
    pub slot: u64,
    pub ts: i64,
    pub source: u8,
    pub mint: Pubkey,
    pub lamports: u64,
    pub to_senior: u64,
    pub to_junior: u64,
    pub senior_price_q64: u128,
    pub junior_price_q64: u128,
}

/// Wind-down claim paid to the position owner; `unstake_shares` came from a
/// folded JuniorUnstake.
#[event]
pub struct WindDownClaimed {
    pub slot: u64,
    pub ts: i64,
    pub tranche: u8,
    pub owner: Pubkey,
    pub lamports: u64,
    pub shares: u128,
    pub unstake_shares: u128,
    pub share_price_q64: u128,
}

// ---------------------------------------------------------------- Diamond (§3.6, §6.6)
#[event]
pub struct DiamondBookSet {
    pub slot: u64,
    pub ts: i64,
    pub old_cap_bps: u16,
    pub book_cap_bps: u16,
    pub by: Pubkey,
}

/// `by_role`: 0 admin (raise_diamond), 1 guardian, 2 risk_attestor (tighten_diamond).
#[event]
pub struct DiamondMarketSet {
    pub slot: u64,
    pub ts: i64,
    pub market: Pubkey,
    pub enabled: bool,
    pub ltv_bps: u16,
    pub max_term_days: u16,
    pub fee_bps_7d: u16,
    pub fee_min_lamports: u64,
    pub by_role: u8,
}

#[event]
pub struct DiamondOpened {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub borrower: Pubkey,
    pub mint: Pubkey,
    pub collateral_tokens: u64,
    pub principal: u64,
    pub fee: u64,
    pub fee_lenders: u64,
    pub fee_insurance: u64,
    pub fee_treasury: u64,
    pub term_end: i64,
    pub p_orig_q64: u128,
    pub ltv_bps: u64,
}

#[event]
pub struct DiamondRepaid {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub payer: Pubkey,
    pub lamports: u64,
    /// grace fee paid first (owner decision 4), inside `lamports`
    pub grace_fee: u64,
    pub debt_repaid: u64,
    pub penalty: u64,
    pub new_debt: u64,
}

#[event]
pub struct DiamondDefaulted {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub debt: u64,
    pub collateral_tokens: u64,
}

#[event]
pub struct DiamondFeeEarned {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    /// lender share of the upfront fee booked by this call
    pub lenders: u64,
    pub booked_total: u64,
}

/// D4-H1/M1: the final round ended unsold; debt written off, the lot kept for recovery.
#[event]
pub struct DiamondSurrendered {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub debt_written_off: u64,
    pub tokens: u64,
    pub recovery_floor_q64: u128,
    pub owed_senior: u64,
    pub owed_junior: u64,
}

/// A recovery sale of a surrendered lot: proceeds restore the junior loss of the surrender
/// (same epoch) first, then go to insurance.
#[event]
pub struct DiamondRecovered {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens_sold: u64,
    pub proceeds: u64,
    pub to_junior: u64,
    pub to_insurance: u64,
    pub floor_q64: u128,
}

#[event]
pub struct DiamondSliceSold {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens_sold: u64,
    pub proceeds: u64,
    pub debt_repaid: u64,
    pub penalty: u64,
    pub keeper_fee: u64,
    pub insurance_fee: u64,
    pub lender_fee: u64,
    pub surplus_lamports: u64,
    pub tokens_returned: u64,
    pub p_mid_q64: u128,
    pub brake_ref_q64: u128,
    /// grace fee paid out of the borrower's surplus (R7-I2); `surplus_lamports` is after it
    pub grace_fee: u64,
}

#[event]
pub struct DiamondAuctionStarted {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub price_q64: u128,
    pub tokens: u64,
    pub sell_disabled: bool,
}

#[event]
pub struct DiamondAuctionBid {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub price_q64: u128,
    pub tokens: u64,
    pub lamports: u64,
    pub bidder: Pubkey,
    pub debt_repaid: u64,
    pub surplus_lamports: u64,
    pub final_round: bool,
    /// grace fee paid out of the borrower's surplus (R7-I2); `surplus_lamports` is after it
    pub grace_fee: u64,
}

#[event]
pub struct DiamondClosed {
    pub slot: u64,
    pub ts: i64,
    pub loan: Pubkey,
    pub tokens_returned: u64,
}

/// FreshBudget movements (young-coin loans, owner decision 2026-12-14). kind: 0 = top-up,
/// 1 = treasury sweep, 2 = withdrawal to the treasury.
#[event]
pub struct FreshBudgetMoved {
    pub slot: u64,
    pub ts: i64,
    pub kind: u8,
    pub lamports: u64,
    pub budget_after: u64,
    pub young_debt: u64,
    pub by: Pubkey,
}

/// `migrate_pool` / `migrate_market` grew an account written by an earlier layout.
/// kind: 0 = Pool, 1 = Market.
#[event]
pub struct LayoutMigrated {
    pub slot: u64,
    pub ts: i64,
    pub kind: u8,
    pub account: Pubkey,
    pub old_len: u32,
    pub new_len: u32,
}
