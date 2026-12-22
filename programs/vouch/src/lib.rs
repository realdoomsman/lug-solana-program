//! LUG (lug.fun): borrow SOL against pump.fun coins without selling them. The crate keeps
//! its codename `vouch` (READINESS O-15: only user-visible metadata carries the brand).
//! Design and parameters: SPEC.md §3–§6. See program/README.md.
#![allow(clippy::result_large_err)]

pub mod constants;
pub mod cpi;
pub mod error;
pub mod events;
pub mod instructions;
pub mod io;
pub mod ledger;
pub mod math;
pub mod mint_check;
pub mod pump;
pub mod risk;
pub mod state;
pub mod util;

use anchor_lang::prelude::*;

pub use constants::*;
pub use instructions::*;
pub use state::*;

declare_id!("LUGef4EP4QPEsB6YX2k6qFYAzsVigat6wRmjjDJ1P5L");

#[program]
pub mod vouch {
    use super::*;

    // ---------------------------------------------------------------- admin
    pub fn initialize(ctx: Context<Initialize>, args: InitArgs) -> Result<()> {
        instructions::admin::handle_initialize(ctx, args)
    }
    pub fn set_roles(ctx: Context<AdminConfig>, args: RolesArgs) -> Result<()> {
        instructions::admin::handle_set_roles(ctx, args)
    }
    pub fn set_params(ctx: Context<SetParams>, args: ParamsArgs) -> Result<()> {
        instructions::admin::handle_set_params(ctx, args)
    }
    pub fn set_limits(ctx: Context<SetLimits>, args: LimitsArgs) -> Result<()> {
        instructions::admin::handle_set_limits(ctx, args)
    }
    pub fn set_pause(ctx: Context<SetPause>, set: u16, clear: u16, rearm: bool) -> Result<()> {
        instructions::admin::handle_set_pause(ctx, set, clear, rearm)
    }
    pub fn remove_keeper(ctx: Context<SetPause>, keeper: Pubkey) -> Result<()> {
        instructions::admin::handle_remove_keeper(ctx, keeper)
    }
    pub fn collect_treasury(ctx: Context<CollectTreasury>, amount: u64) -> Result<()> {
        instructions::admin::handle_collect_treasury(ctx, amount)
    }
    pub fn fund_fresh_budget(ctx: Context<FundFreshBudget>, amount: u64) -> Result<()> {
        instructions::admin::handle_fund_fresh_budget(ctx, amount)
    }
    pub fn set_fresh_sweep(ctx: Context<SetFreshSweep>, bps: u16) -> Result<()> {
        instructions::admin::handle_set_fresh_sweep(ctx, bps)
    }
    pub fn sweep_to_fresh(ctx: Context<FreshTreasury>, amount: u64) -> Result<()> {
        instructions::admin::handle_sweep_to_fresh(ctx, amount)
    }
    pub fn withdraw_fresh(ctx: Context<FreshTreasury>, amount: u64) -> Result<()> {
        instructions::admin::handle_withdraw_fresh(ctx, amount)
    }
    pub fn enter_wind_down(ctx: Context<AdminConfig>) -> Result<()> {
        instructions::admin::handle_enter_wind_down(ctx)
    }

    // ---------------------------------------------------------------- lenders
    pub fn deposit_senior(ctx: Context<Deposit>, tranche: u8, lamports: u64) -> Result<()> {
        instructions::lender::handle_deposit_senior(ctx, tranche, lamports)
    }
    pub fn deposit_junior(ctx: Context<Deposit>, tranche: u8, lamports: u64) -> Result<()> {
        instructions::lender::handle_deposit_junior(ctx, tranche, lamports)
    }
    pub fn withdraw_senior(ctx: Context<WithdrawSenior>, shares: u128) -> Result<()> {
        instructions::lender::handle_withdraw_senior(ctx, shares)
    }
    pub fn process_withdrawals<'info>(
        ctx: Context<'info, ProcessWithdrawals<'info>>,
        max: u8,
    ) -> Result<()> {
        instructions::lender::handle_process_withdrawals(ctx, max)
    }
    pub fn request_junior_withdraw(ctx: Context<RequestJuniorWithdraw>, shares: u128) -> Result<()> {
        instructions::lender::handle_request_junior_withdraw(ctx, shares)
    }
    pub fn complete_junior_withdraw(ctx: Context<CompleteJuniorWithdraw>) -> Result<()> {
        instructions::lender::handle_complete_junior_withdraw(ctx)
    }
    pub fn cancel_junior_withdraw(ctx: Context<CancelJuniorWithdraw>) -> Result<()> {
        instructions::lender::handle_cancel_junior_withdraw(ctx)
    }

    // ---------------------------------------------------------------- markets
    pub fn list_market(ctx: Context<ListMarket>, args: ListArgs) -> Result<()> {
        instructions::markets::handle_list_market(ctx, args)
    }
    pub fn tighten_market(ctx: Context<TightenMarket>, args: TightenArgs) -> Result<()> {
        instructions::markets::handle_tighten_market(ctx, args)
    }
    pub fn raise_market(ctx: Context<RaiseMarket>, args: RaiseArgs) -> Result<()> {
        instructions::markets::handle_raise_market(ctx, args)
    }
    pub fn block_wallet(ctx: Context<BlockWallet>, wallet: Pubkey, reason_code: u16) -> Result<()> {
        instructions::markets::handle_block_wallet(ctx, wallet, reason_code)
    }
    pub fn unblock_wallet(ctx: Context<UnblockWallet>) -> Result<()> {
        instructions::markets::handle_unblock_wallet(ctx)
    }
    pub fn crank_prices<'info>(ctx: Context<'info, CrankPrices<'info>>) -> Result<()> {
        instructions::markets::handle_crank_prices(ctx)
    }
    pub fn reclaim_market(ctx: Context<ReclaimMarket>) -> Result<()> {
        instructions::markets::handle_reclaim_market(ctx)
    }
    pub fn set_manip_k(ctx: Context<SetManipK>, k_bps: u16) -> Result<()> {
        instructions::markets::handle_set_manip_k(ctx, k_bps)
    }
    pub fn migrate_oracle(ctx: Context<MigrateOracle>) -> Result<()> {
        instructions::markets::handle_migrate_oracle(ctx)
    }
    pub fn migrate_pool(ctx: Context<MigratePool>) -> Result<()> {
        instructions::markets::handle_migrate_pool(ctx)
    }
    pub fn migrate_market(ctx: Context<MigrateMarket>) -> Result<()> {
        instructions::markets::handle_migrate_market(ctx)
    }

    // ---------------------------------------------------------------- loans
    pub fn open_loan(ctx: Context<OpenLoan>, args: OpenArgs) -> Result<()> {
        instructions::loans::handle_open_loan(ctx, args)
    }
    pub fn add_collateral(ctx: Context<AddCollateral>, amount: u64) -> Result<()> {
        instructions::loans::handle_add_collateral(ctx, amount)
    }
    pub fn repay(ctx: Context<Repay>, amount: u64) -> Result<()> {
        instructions::loans::handle_repay(ctx, amount)
    }
    pub fn close_loan(ctx: Context<CloseLoan>) -> Result<()> {
        instructions::loans::handle_close_loan(ctx)
    }
    pub fn withdraw_collateral(ctx: Context<WithdrawCollateral>, amount: u64) -> Result<()> {
        instructions::loans::handle_withdraw_collateral(ctx, amount)
    }
    pub fn extend_loan(ctx: Context<ExtendLoan>, term_days: u16) -> Result<()> {
        instructions::loans::handle_extend_loan(ctx, term_days)
    }
    pub fn set_protection(ctx: Context<SetProtection>, rules: ProtectionArgs) -> Result<()> {
        instructions::loans::handle_set_protection(ctx, rules)
    }

    // ---------------------------------------------------------------- health & liquidation
    pub fn flag_liquidatable(ctx: Context<FlagLiquidatable>) -> Result<()> {
        instructions::liquidation::handle_flag_liquidatable(ctx)
    }
    /// `min_px_q64`: the keeper's lowest acceptable average fill (lamports per base unit,
    /// q64.64) from its pre-send quote (R4-1); 0 = none.
    pub fn liquidate(ctx: Context<Liquidate>, min_px_q64: u128) -> Result<()> {
        instructions::liquidation::handle_liquidate(ctx, min_px_q64)
    }
    pub fn start_auction(ctx: Context<StartAuction>) -> Result<()> {
        instructions::liquidation::handle_start_auction(ctx)
    }
    pub fn bid_auction(ctx: Context<BidAuction>, max_tokens: u64, max_lamports: u64) -> Result<()> {
        instructions::liquidation::handle_bid_auction(ctx, max_tokens, max_lamports)
    }
    pub fn execute_protection(ctx: Context<ExecuteProtection>, kind: u8, min_px_q64: u128) -> Result<()> {
        instructions::liquidation::handle_execute_protection(ctx, kind, min_px_q64)
    }
    pub fn repay_with_collateral(ctx: Context<RepayWithCollateral>, tokens: u64, max_slippage_bps: u16, min_proceeds: u64) -> Result<()> {
        instructions::liquidation::handle_repay_with_collateral(ctx, tokens, max_slippage_bps, min_proceeds)
    }
    pub fn settle_bad_debt(ctx: Context<SettleBadDebt>) -> Result<()> {
        instructions::liquidation::handle_settle_bad_debt(ctx)
    }

    // ---------------------------------------------------------------- creator backing
    pub fn init_backing(ctx: Context<InitBacking>) -> Result<()> {
        instructions::backing::handle_init_backing(ctx)
    }
    pub fn deposit_backing(ctx: Context<DepositBacking>, lamports: u64) -> Result<()> {
        instructions::backing::handle_deposit_backing(ctx, lamports)
    }
    pub fn request_backing_withdraw(ctx: Context<RequestBackingWithdraw>, lamports: u64) -> Result<()> {
        instructions::backing::handle_request_backing_withdraw(ctx, lamports)
    }
    pub fn complete_backing_withdraw(ctx: Context<CompleteBackingWithdraw>) -> Result<()> {
        instructions::backing::handle_complete_backing_withdraw(ctx)
    }
    pub fn refresh_fee_route(ctx: Context<RefreshFeeRoute>) -> Result<()> {
        instructions::backing::handle_refresh_fee_route(ctx)
    }
    pub fn sweep_fee_sink(ctx: Context<SweepFeeSink>) -> Result<()> {
        instructions::backing::handle_sweep_fee_sink(ctx)
    }

    // ---------------------------------------------------------------- wind-down (§10.3)
    pub fn wind_down_distribute(ctx: Context<WindDownDistribute>) -> Result<()> {
        instructions::wind_down::handle_wind_down_distribute(ctx)
    }
    pub fn wind_down_sweep_backing(ctx: Context<WindDownSweepBacking>, mint: Pubkey) -> Result<()> {
        instructions::wind_down::handle_wind_down_sweep_backing(ctx, mint)
    }
    pub fn wind_down_sweep_fresh(ctx: Context<WindDownSweepFresh>) -> Result<()> {
        instructions::wind_down::handle_wind_down_sweep_fresh(ctx)
    }
    pub fn wind_down_claim(ctx: Context<WindDownClaim>, tranche: u8) -> Result<()> {
        instructions::wind_down::handle_wind_down_claim(ctx, tranche)
    }

    // ---------------------------------------------------------------- Diamond (§3.6)
    pub fn set_diamond_book(ctx: Context<SetDiamondBook>, book_cap_bps: u16) -> Result<()> {
        instructions::diamonds::handle_set_diamond_book(ctx, book_cap_bps)
    }
    pub fn raise_diamond(ctx: Context<RaiseDiamond>, args: DiamondArgs) -> Result<()> {
        instructions::diamonds::handle_raise_diamond(ctx, args)
    }
    pub fn tighten_diamond(ctx: Context<TightenDiamond>, args: DiamondTightenArgs) -> Result<()> {
        instructions::diamonds::handle_tighten_diamond(ctx, args)
    }
    pub fn open_diamond(ctx: Context<OpenDiamond>, args: DiamondOpenArgs) -> Result<()> {
        instructions::diamonds::handle_open_diamond(ctx, args)
    }
    pub fn repay_diamond(ctx: Context<RepayDiamond>, amount: u64) -> Result<()> {
        instructions::diamonds::handle_repay_diamond(ctx, amount)
    }
    pub fn close_diamond(ctx: Context<CloseDiamond>) -> Result<()> {
        instructions::diamonds::handle_close_diamond(ctx)
    }
    pub fn mark_diamond_default(ctx: Context<MarkDiamondDefault>) -> Result<()> {
        instructions::diamonds::handle_mark_diamond_default(ctx)
    }
    pub fn accrue_diamond_fee(ctx: Context<AccrueDiamondFee>) -> Result<()> {
        instructions::diamonds::handle_accrue_diamond_fee(ctx)
    }
    pub fn sell_diamond_slice(ctx: Context<SellDiamondSlice>, min_px_q64: u128) -> Result<()> {
        instructions::diamonds::handle_sell_diamond_slice(ctx, min_px_q64)
    }
    pub fn start_diamond_auction(ctx: Context<StartDiamondAuction>) -> Result<()> {
        instructions::diamonds::handle_start_diamond_auction(ctx)
    }
    pub fn bid_diamond_auction(ctx: Context<BidDiamondAuction>, max_tokens: u64, max_lamports: u64) -> Result<()> {
        instructions::diamonds::handle_bid_diamond_auction(ctx, max_tokens, max_lamports)
    }
    pub fn settle_diamond(ctx: Context<SettleDiamond>) -> Result<()> {
        instructions::diamonds::handle_settle_diamond(ctx)
    }
}

/// Devnet staging guard (`devnet-gates`): the build compiles only while `declare_id!` is the
/// devnet/dev key 5ngdq…, so a staging binary with the lowered gates can never carry the
/// mainnet program ID (P-7 grinds a new one; Anchor refuses every instruction whose program
/// ID differs from the declared one). Solana exposes no genesis hash on chain, so there is
/// no runtime cluster check; the dev key must never be deployed on mainnet.
#[cfg(feature = "devnet-gates")]
const _: () = {
    let (id, dev) = (ID.to_bytes(), constants::DEVNET_PROGRAM_ID.to_bytes());
    let mut i = 0;
    while i < 32 {
        assert!(id[i] == dev[i], "devnet-gates builds only with the devnet program ID");
        i += 1;
    }
};
