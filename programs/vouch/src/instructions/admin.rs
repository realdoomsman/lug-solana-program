//! initialize, set_roles, set_params, set_limits, set_pause, collect_treasury, enter_wind_down
//! (§6.2, §6.5), and the young-coin FreshBudget: fund, set_fresh_sweep, sweep_to_fresh,
//! withdraw_fresh.
use crate::constants::*;
use crate::cpi::sol_transfer;
use crate::error::VouchError;
use crate::events::*;
use crate::math::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct InitArgs {
    pub admin: Pubkey,
    pub guardian: Pubkey,
    pub risk_attestor: Pubkey,
    pub relayer: Pubkey,
    pub vouch_mint: Pubkey,
    pub max_loan: u64,
    pub max_book: u64,
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub deployer: Signer<'info>,
    #[account(init, payer = deployer, space = 8 + Config::INIT_SPACE, seeds = [SEED_CONFIG], bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(init, payer = deployer, space = 8 + Pool::INIT_SPACE, seeds = [SEED_POOL], bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump)]
    pub treasury: SystemAccount<'info>,
    /// Only the program's upgrade authority may initialize (anti front-run).
    #[account(constraint = program.programdata_address()? == Some(program_data.key()) @ VouchError::Unauthorized)]
    pub program: Program<'info, crate::program::Vouch>,
    #[account(constraint = program_data.upgrade_authority_address == Some(deployer.key()) @ VouchError::Unauthorized)]
    pub program_data: Account<'info, ProgramData>,
    pub system_program: Program<'info, System>,
}

pub fn handle_initialize(ctx: Context<Initialize>, args: InitArgs) -> Result<()> {
    let n = now()?;
    let rent = rent_floor()?;
    let sys = ctx.accounts.system_program.to_account_info();
    let dep = ctx.accounts.deployer.to_account_info();
    // fund vault rent + dead shares (L-07), insurance and treasury rent
    sol_transfer(&sys, &dep, &ctx.accounts.pool_vault.to_account_info(), rent + 2 * DEAD_SHARES_LAMPORTS, &[])?;
    sol_transfer(&sys, &dep, &ctx.accounts.insurance.to_account_info(), rent, &[])?;
    sol_transfer(&sys, &dep, &ctx.accounts.treasury.to_account_info(), rent, &[])?;

    let c = &mut ctx.accounts.config;
    c.version = 1;
    c.admin = args.admin;
    c.guardian = args.guardian;
    c.risk_attestor = args.risk_attestor;
    c.relayer = args.relayer;
    c.keepers = [Pubkey::default(); 8];
    c.lp_allowlist = [Pubkey::default(); 4];
    c.pause_flags = 0;
    c.lp_pause_until = 0;
    c.liq_pause_until = 0;
    c.outside_lp_enabled = false; // beta-0: treasury-only liquidity (D19)
    c.wind_down = false;
    c.wind_down_at = 0;
    c.vouch_mint = args.vouch_mint;
    c.team_registry_hash = [0; 32];
    c.max_loan = args.max_loan;
    c.max_book = args.max_book;
    c.origination_bps = DEFAULT_ORIGINATION_BPS;
    c.penalty_bps = DEFAULT_PENALTY_BPS;
    c.bump = ctx.bumps.config;

    let p = &mut ctx.accounts.pool;
    p.tranches = [Tranche::default(); 2];
    p.mint_shares(SENIOR, DEAD_SHARES_LAMPORTS, DEAD_SHARES_LAMPORTS as u128)?;
    p.mint_shares(JUNIOR, DEAD_SHARES_LAMPORTS, DEAD_SHARES_LAMPORTS as u128)?;
    p.last_accrual_ts = n.ts;
    p.lender_share_bps = LENDER_SHARE_MIN_BPS;
    p.insurance_share_bps = 1_000;
    p.treasury_share_bps = 500;
    p.rate = RateParams { u_opt_bps: 6_000, slope1_bps: 1_000, slope2_bps: 8_000, l1_base_bps: 2_400, l2_base_bps: 3_600 };
    p.util_cap_bps = DEFAULT_UTIL_CAP_BPS;
    p.junior_min_bps = DEFAULT_JUNIOR_MIN_BPS;
    p.junior_weight_bps = DEFAULT_JUNIOR_WEIGHT_BPS;
    p.queue = WithdrawQueue::default();
    p.vault_bump = ctx.bumps.pool_vault;
    p.insurance_bump = ctx.bumps.insurance;
    p.treasury_bump = ctx.bumps.treasury;
    p.bump = ctx.bumps.pool;
    p.young_debt = 0;
    p.fresh_bump = Pubkey::find_program_address(&[SEED_FRESH_BUDGET, p.key().as_ref()], &crate::ID).1;
    p.fresh_sweep_bps = 0;
    p.fresh_last_sweep_ts = 0;
    Pool::validate_shares(p.lender_share_bps, p.insurance_share_bps, p.treasury_share_bps)?;
    check_vault(p, &ctx.accounts.pool_vault)?;

    emit!(Initialized { slot: n.slot, ts: n.ts, admin: args.admin, dead_shares_lamports: 2 * DEAD_SHARES_LAMPORTS });
    Ok(())
}

#[derive(Accounts)]
pub struct AdminConfig<'info> {
    pub admin: Signer<'info>,
    #[account(mut, seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct RolesArgs {
    pub admin: Pubkey,
    pub guardian: Pubkey,
    pub risk_attestor: Pubkey,
    pub relayer: Pubkey,
    pub keepers: [Pubkey; 8],
    pub lp_allowlist: [Pubkey; 4],
}

pub fn handle_set_roles(ctx: Context<AdminConfig>, args: RolesArgs) -> Result<()> {
    let n = now()?;
    let c = &mut ctx.accounts.config;
    require_keys_neq!(args.admin, Pubkey::default(), VouchError::ParamOutOfBounds);
    c.admin = args.admin;
    c.guardian = args.guardian;
    c.risk_attestor = args.risk_attestor;
    c.relayer = args.relayer;
    c.keepers = args.keepers;
    c.lp_allowlist = args.lp_allowlist;
    emit!(RolesSet {
        slot: n.slot,
        ts: n.ts,
        admin: c.admin,
        guardian: c.guardian,
        risk_attestor: c.risk_attestor,
        relayer: c.relayer
    });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct ParamsArgs {
    pub lender_share_bps: u16,
    pub insurance_share_bps: u16,
    pub treasury_share_bps: u16,
    pub rate: RateParams,
    pub util_cap_bps: u16,
    pub junior_min_bps: u16,
    pub junior_weight_bps: u32,
    pub origination_bps: u16,
    pub penalty_bps: u16,
    pub max_loan: u64,
    pub max_book: u64,
    pub outside_lp_enabled: bool,
    pub team_registry_hash: [u8; 32],
}

#[derive(Accounts)]
pub struct SetParams<'info> {
    pub admin: Signer<'info>,
    #[account(mut, seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
}

pub fn handle_set_params(ctx: Context<SetParams>, a: ParamsArgs) -> Result<()> {
    let n = now()?;
    Pool::validate_shares(a.lender_share_bps, a.insurance_share_bps, a.treasury_share_bps)?;
    require!(a.origination_bps <= MAX_ORIGINATION_BPS, VouchError::ParamOutOfBounds);
    require!(a.penalty_bps <= MAX_PENALTY_BPS && a.penalty_bps > 0, VouchError::ParamOutOfBounds);
    require!(a.util_cap_bps >= 1_000 && a.util_cap_bps <= 9_500, VouchError::ParamOutOfBounds);
    require!(a.junior_min_bps <= BPS as u16, VouchError::ParamOutOfBounds);
    require!(a.junior_weight_bps >= BPS as u32 && a.junior_weight_bps <= 40_000, VouchError::ParamOutOfBounds);
    let r = a.rate;
    require!(
        (MIN_U_OPT_BPS..=MAX_U_OPT_BPS).contains(&r.u_opt_bps) && r.slope1_bps <= MAX_SLOPE1_BPS && r.slope2_bps <= MAX_SLOPE2_BPS
            && r.l1_base_bps <= MAX_BASE_APR_BPS && r.l2_base_bps <= MAX_BASE_APR_BPS,
        VouchError::ParamOutOfBounds
    );
    // accrue at the old shares before changing the split
    let p = &mut ctx.accounts.pool;
    p.accrue(n.ts)?;
    // L-3: interest already accrued was booked to lenders at the old share, and payments
    // split at the share in force when they land; lowering it while loans accrue would leave
    // lenders credited with more than reaches idle. Raising it only under-credits lenders.
    require!(a.lender_share_bps >= p.lender_share_bps || p.acc_a == 0, VouchError::ParamOutOfBounds);
    p.lender_share_bps = a.lender_share_bps;
    p.insurance_share_bps = a.insurance_share_bps;
    p.treasury_share_bps = a.treasury_share_bps;
    p.rate = a.rate;
    p.util_cap_bps = a.util_cap_bps;
    p.junior_min_bps = a.junior_min_bps;
    p.junior_weight_bps = a.junior_weight_bps;
    let c = &mut ctx.accounts.config;
    c.origination_bps = a.origination_bps;
    c.penalty_bps = a.penalty_bps;
    c.max_loan = a.max_loan;
    c.max_book = a.max_book;
    c.outside_lp_enabled = a.outside_lp_enabled;
    c.team_registry_hash = a.team_registry_hash;
    emit!(ParamsSet {
        slot: n.slot,
        ts: n.ts,
        lender_share_bps: a.lender_share_bps,
        insurance_share_bps: a.insurance_share_bps,
        treasury_share_bps: a.treasury_share_bps,
        origination_bps: a.origination_bps,
        penalty_bps: a.penalty_bps,
        max_loan: a.max_loan,
        max_book: a.max_book,
        outside_lp_enabled: a.outside_lp_enabled
    });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct LimitsArgs {
    pub token_cap_equity_bps: u16,
    pub per_loan_cap_bps: u16,
    pub growth_window_bps: u16,
    pub cap_start_r_bps: u16,
    pub cap_max_r_bps: u16,
    pub insurance_book_min_bps: u16,
    pub young_gate_s: u32,
}

#[derive(Accounts)]
pub struct SetLimits<'info> {
    /// rent for the Limits PDA on the first call (the admin vault itself is fine)
    #[account(mut)]
    pub payer: Signer<'info>,
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(init_if_needed, payer = payer, space = LIMITS_LEN, seeds = [SEED_LIMITS], bump)]
    pub limits: Box<Account<'info, Limits>>,
    pub system_program: Program<'info, System>,
}

/// Admin (Squads): the size limits of new borrows, within the hard bounds (`Limits::validate`).
/// The first call creates the Limits PDA; until then open_loan/open_diamond use the launch
/// defaults. Open loans are unaffected: the limits gate new debt only.
pub fn handle_set_limits(ctx: Context<SetLimits>, a: LimitsArgs) -> Result<()> {
    let n = now()?;
    let l = &mut ctx.accounts.limits;
    l.version = Limits::VERSION;
    l.token_cap_equity_bps = a.token_cap_equity_bps;
    l.per_loan_cap_bps = a.per_loan_cap_bps;
    l.growth_window_bps = a.growth_window_bps;
    l.cap_start_r_bps = a.cap_start_r_bps;
    l.cap_max_r_bps = a.cap_max_r_bps;
    l.insurance_book_min_bps = a.insurance_book_min_bps;
    l.young_gate_s = a.young_gate_s;
    l.bump = ctx.bumps.limits;
    l.validate()?;
    emit!(LimitsSet {
        slot: n.slot,
        ts: n.ts,
        token_cap_equity_bps: a.token_cap_equity_bps,
        per_loan_cap_bps: a.per_loan_cap_bps,
        growth_window_bps: a.growth_window_bps,
        cap_start_r_bps: a.cap_start_r_bps,
        cap_max_r_bps: a.cap_max_r_bps,
        insurance_book_min_bps: a.insurance_book_min_bps,
        young_gate_s: a.young_gate_s
    });
    Ok(())
}

#[derive(Accounts)]
pub struct SetPause<'info> {
    pub authority: Signer<'info>,
    #[account(mut, seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
}

/// Guardian or admin removes a keeper (§6.2, I-2). Removing only: adding keepers stays
/// admin-only through set_roles (48 h timelock). The last keeper cannot be removed: keeper
/// liquidations are keeper-gated, and the guardian's bounded way to stop them is the 6 h
/// PAUSE_LIQUIDATE, not an empty keeper set (same class as N-1).
pub fn handle_remove_keeper(ctx: Context<SetPause>, keeper: Pubkey) -> Result<()> {
    let n = now()?;
    let c = &mut ctx.accounts.config;
    let who = ctx.accounts.authority.key();
    require!(who == c.admin || who == c.guardian, VouchError::Unauthorized);
    require!(c.is_keeper(&keeper), VouchError::BadAddress);
    let others = c.keepers.iter().filter(|k| **k != Pubkey::default() && **k != keeper).count();
    require!(others > 0, VouchError::ParamOutOfBounds);
    for k in c.keepers.iter_mut().filter(|k| **k == keeper) {
        *k = Pubkey::default();
    }
    emit!(KeeperRemoved { slot: n.slot, ts: n.ts, keeper, by: who });
    Ok(())
}

/// Guardian: set/clear scopes; LP_WITHDRAW (24 h) and LIQUIDATE (6 h) can be
/// activated once and auto-expire. Admin: renew those or re-arm the guardian.
/// Repay paths have no flag, so they can never be paused (§6.2).
pub fn handle_set_pause(ctx: Context<SetPause>, set: u16, clear: u16, rearm: bool) -> Result<()> {
    let n = now()?;
    let c = &mut ctx.accounts.config;
    let who = ctx.accounts.authority.key();
    let is_admin = who == c.admin;
    let is_guardian = who == c.guardian;
    require!(is_admin || is_guardian, VouchError::Unauthorized);
    require!(set & !PAUSE_ALL == 0 && clear & !PAUSE_ALL == 0, VouchError::BadPause);

    c.pause_flags &= !clear;
    if rearm {
        require!(is_admin, VouchError::Unauthorized);
        if clear & PAUSE_LP_WITHDRAW != 0 {
            c.lp_pause_until = 0;
        }
        if clear & PAUSE_LIQUIDATE != 0 {
            c.liq_pause_until = 0;
        }
    }
    if set & PAUSE_LP_WITHDRAW != 0 {
        require!(is_admin || c.lp_pause_until == 0, VouchError::BadPause);
        c.lp_pause_until = n.ts + LP_PAUSE_MAX_S;
    }
    if set & PAUSE_LIQUIDATE != 0 {
        require!(is_admin || c.liq_pause_until == 0, VouchError::BadPause);
        c.liq_pause_until = n.ts + LIQ_PAUSE_MAX_S;
    }
    c.pause_flags |= set;
    emit!(Paused {
        slot: n.slot,
        ts: n.ts,
        scopes: c.pause_flags,
        lp_until: c.lp_pause_until,
        liq_until: c.liq_pause_until,
        by: who
    });
    Ok(())
}

#[derive(Accounts)]
pub struct CollectTreasury<'info> {
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// read only: in wind-down the treasury is collected last (§10.3)
    #[account(seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    /// CHECK: any destination chosen by admin
    #[account(mut)]
    pub destination: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn handle_collect_treasury(ctx: Context<CollectTreasury>, amount: u64) -> Result<()> {
    let n = now()?;
    if ctx.accounts.config.wind_down {
        require!(
            ctx.accounts.pool.total_principal == 0 && spendable(&ctx.accounts.insurance)? == 0,
            VouchError::TreasuryLast
        );
    }
    require!(amount > 0 && amount <= spendable(&ctx.accounts.treasury)?, VouchError::InsufficientLiquidity);
    let pool_key = ctx.accounts.pool.key();
    let seeds: &[&[u8]] = &[SEED_TREASURY, pool_key.as_ref(), &[ctx.accounts.pool.treasury_bump]];
    sol_transfer(
        &ctx.accounts.system_program.to_account_info(),
        &ctx.accounts.treasury.to_account_info(),
        &ctx.accounts.destination.to_account_info(),
        amount,
        &[seeds],
    )?;
    emit!(TreasuryCollected { slot: n.slot, ts: n.ts, to: ctx.accounts.destination.key(), lamports: amount });
    Ok(())
}

/// Irreversible (§10.3): stops new borrows and deposits; repay, liquidation
/// and withdrawals keep working.
pub fn handle_enter_wind_down(ctx: Context<AdminConfig>) -> Result<()> {
    let n = now()?;
    let c = &mut ctx.accounts.config;
    require!(!c.wind_down, VouchError::WindDown);
    c.wind_down = true;
    c.wind_down_at = n.ts;
    c.pause_flags |= PAUSE_BORROW | PAUSE_LP_DEPOSIT;
    emit!(WindDown { slot: n.slot, ts: n.ts, scopes: c.pause_flags, until: i64::MAX });
    Ok(())
}

// ===================================================================================== FreshBudget
// Young-coin loans (opened < 7 d after the coin graduated) are backed by their own lamport
// account (owner decision 2026-12-14, ops/lug/HIGH-LTV.md §5.4 option a): open_loan needs
// young_debt ≤ spendable budget, and their write-offs hit the budget before the §6.10
// waterfall. It is fed from the treasury's fee share (sweep) or by top-ups; nothing here can
// move insurance or LP equity into it, and only the excess over young_debt can leave it (to
// the treasury; in wind-down all of it goes to the lenders through `wind_down_sweep_fresh`).

#[derive(Accounts)]
pub struct FundFreshBudget<'info> {
    #[account(mut)]
    pub funder: Signer<'info>,
    #[account(seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Anyone (the admin's top-up path). The first top-up must leave the account rent-exempt.
pub fn handle_fund_fresh_budget(ctx: Context<FundFreshBudget>, amount: u64) -> Result<()> {
    let n = now()?;
    require!(amount > 0, VouchError::ZeroAmount);
    let a = ctx.accounts;
    sol_transfer(&a.system_program.to_account_info(), &a.funder.to_account_info(), &a.fresh_budget.to_account_info(), amount, &[])?;
    emit!(FreshBudgetMoved {
        slot: n.slot,
        ts: n.ts,
        kind: 0,
        lamports: amount,
        budget_after: spendable(&a.fresh_budget)?,
        young_debt: a.pool.young_debt,
        by: a.funder.key()
    });
    Ok(())
}

#[derive(Accounts)]
pub struct SetFreshSweep<'info> {
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
}

/// Admin (Squads): the share of spendable treasury one daily sweep may move into FreshBudget.
pub fn handle_set_fresh_sweep(ctx: Context<SetFreshSweep>, bps: u16) -> Result<()> {
    require!(bps <= FRESH_SWEEP_MAX_BPS, VouchError::ParamOutOfBounds);
    ctx.accounts.pool.fresh_sweep_bps = bps;
    Ok(())
}

#[derive(Accounts)]
pub struct FreshTreasury<'info> {
    pub authority: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Admin or a keeper, at most once per FRESH_SWEEP_SPACING_S: move up to `fresh_sweep_bps` of
/// the spendable treasury into FreshBudget.
pub fn handle_sweep_to_fresh(ctx: Context<FreshTreasury>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let who = a.authority.key();
    require!(who == a.config.admin || a.config.is_keeper(&who), VouchError::Unauthorized);
    require!(!a.config.wind_down, VouchError::WindDown);
    require!(n.ts - a.pool.fresh_last_sweep_ts >= FRESH_SWEEP_SPACING_S, VouchError::ParamOutOfBounds);
    let room = bps_floor(spendable(&a.treasury)?, a.pool.fresh_sweep_bps as u64)?;
    require!(amount > 0 && amount <= room, VouchError::InsufficientLiquidity);
    let pool_key = a.pool.key();
    let seeds: &[&[u8]] = &[SEED_TREASURY, pool_key.as_ref(), &[a.pool.treasury_bump]];
    sol_transfer(&a.system_program.to_account_info(), &a.treasury.to_account_info(), &a.fresh_budget.to_account_info(), amount, &[seeds])?;
    a.pool.fresh_last_sweep_ts = n.ts;
    emit!(FreshBudgetMoved {
        slot: n.slot,
        ts: n.ts,
        kind: 1,
        lamports: amount,
        budget_after: spendable(&a.fresh_budget)?,
        young_debt: a.pool.young_debt,
        by: who
    });
    Ok(())
}

/// Admin: return budget above the young debt it backs to the treasury.
pub fn handle_withdraw_fresh(ctx: Context<FreshTreasury>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require_keys_eq!(a.authority.key(), a.config.admin, VouchError::Unauthorized);
    // in wind-down the budget goes to the lenders (`wind_down_sweep_fresh`), not the treasury
    require!(!a.config.wind_down, VouchError::WindDown);
    let budget = spendable(&a.fresh_budget)?;
    require!(amount > 0 && amount <= budget.saturating_sub(a.pool.young_debt), VouchError::InsufficientLiquidity);
    let pool_key = a.pool.key();
    let seeds: &[&[u8]] = &[SEED_FRESH_BUDGET, pool_key.as_ref(), &[a.pool.fresh_bump]];
    sol_transfer(&a.system_program.to_account_info(), &a.fresh_budget.to_account_info(), &a.treasury.to_account_info(), amount, &[seeds])?;
    emit!(FreshBudgetMoved {
        slot: n.slot,
        ts: n.ts,
        kind: 2,
        lamports: amount,
        budget_after: budget - amount,
        young_debt: a.pool.young_debt,
        by: a.authority.key()
    });
    Ok(())
}

