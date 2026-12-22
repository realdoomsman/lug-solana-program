//! Diamond (SPEC §3.6): fixed term ≤ 7 d, 25% LTV at the stable price, upfront fee,
//! never liquidated on price. On default the collateral is sold slowly in braked
//! slices (keeper), with a keeperless Dutch auction behind them and a hard
//! termination bound. Shortfalls run the §6.10 waterfall.
//!
//! No instruction here reads a price before `term_end + DIAMOND_GRACE_S` except
//! `open_diamond`; every sale path requires `Defaulted`/`Auction`, which only
//! `mark_diamond_default` sets, and it checks time only (SPEC §6.11 #10).
use crate::constants::*;
use crate::cpi::*;
use crate::dloan_seeds;
use crate::error::VouchError;
use crate::events::*;
use crate::instructions::liquidation::{absorb_bad_debt, auction_price, charge_dislocation, execute_sale, sale_cap, sale_min_out, ForcedSale};
use crate::instructions::loans::{backing_balance, check_token_account, origination_check_ltv, pay_treasury_share, pool_vault_seeds};
use crate::io::*;
use crate::math::*;
use crate::pump::token_amount;
use crate::risk::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token_interface::TokenInterface;

// =====================================================================================
// bookkeeping

/// Repay `paid` lamports of Diamond principal (already in the pool vault): the pool,
/// the market total, the Diamond market and the book fall together (§6.11 #9).
fn reduce_debt(pool: &mut Pool, market: &mut Market, dm: &mut DiamondMarket, book: &mut DiamondBook, loan: &mut DiamondLoan, paid: u64) -> Result<()> {
    if paid == 0 {
        return Ok(());
    }
    pool.remove_loan(paid, 0, 0)?;
    pool.idle_lamports = add(pool.idle_lamports, paid)?;
    market.total_debt = sub(market.total_debt, paid)?;
    dm.debt = sub(dm.debt, paid)?;
    book.principal = sub(book.principal, paid)?;
    loan.principal = sub(loan.principal, paid)?;
    if loan.principal == 0 {
        loan.status = DiamondStatus::Repaid;
    }
    Ok(())
}

/// Book a split whose `debt_repaid + lender_fee` stay in the pool vault.
fn book_split(pool: &mut Pool, market: &mut Market, dm: &mut DiamondMarket, book: &mut DiamondBook, loan: &mut DiamondLoan, s: &DiamondSplit) -> Result<()> {
    reduce_debt(pool, market, dm, book, loan, s.debt_repaid)?;
    if s.lender_fee > 0 {
        pool.book_lender_income(s.lender_fee)?;
        pool.idle_lamports = add(pool.idle_lamports, s.lender_fee)?;
    }
    loan.penalty_collected = loan.penalty_collected.saturating_add(s.insurance_fee + s.lender_fee);
    Ok(())
}

/// R7-I2: a sale or bid that settles a defaulted loan pays the grace fee due out of the
/// borrower's surplus, split like interest (as in `repay_diamond`), before the rest goes to
/// the borrower. Only the surplus: the fee never comes ahead of the debt and π, so it cannot
/// cause a shortfall; what the surplus does not cover is dropped with the loan. Books the
/// lender part (it stays in the pool vault); returns (fee, insurance part, treasury part).
fn take_grace_fee(pool: &mut Pool, loan: &mut DiamondLoan, s: &mut DiamondSplit) -> Result<(u64, u64, u64)> {
    let g = s.surplus.min(loan.grace_fee_due);
    s.surplus -= g;
    loan.grace_fee_due -= g;
    loan.grace_fee_paid = loan.grace_fee_paid.saturating_add(g);
    let (gl, gi, gt) = pool.split_interest(g)?;
    if gl > 0 {
        pool.book_lender_income(gl)?;
        pool.idle_lamports = add(pool.idle_lamports, gl)?;
    }
    Ok((g, gi, gt))
}

/// Write off what is left: the loss is the remaining principal (the fee was paid upfront,
/// nothing accrued), absorbed by the §6.10 waterfall. `to` is BadDebt (collateral gone)
/// or Surrendered (an unsold lot kept for recovery, D4-H1). Returns the loss and what
/// junior and senior absorbed.
#[allow(clippy::too_many_arguments)]
fn write_off_diamond<'info>(
    pool: &mut Pool,
    pool_key: &Pubkey,
    market: &mut Market,
    dm: &mut DiamondMarket,
    book: &mut DiamondBook,
    loan: &mut DiamondLoan,
    loan_key: &Pubkey,
    pool_vault: &AccountInfo<'info>,
    insurance: &AccountInfo<'info>,
    backing: &AccountInfo<'info>,
    sys: &AccountInfo<'info>,
    n: &Now,
    to: DiamondStatus,
) -> Result<(u64, u64, u64)> {
    let loss = loan.principal;
    pool.remove_loan(loss, 0, 0)?;
    market.total_debt = sub(market.total_debt, loss)?;
    dm.debt = sub(dm.debt, loss)?;
    book.principal = sub(book.principal, loss)?;
    book.losses_total = book.losses_total.saturating_add(loss);
    loan.principal = 0;
    loan.status = to;
    let (junior, senior) = absorb_bad_debt(pool, pool_key, market, loss, loan.penalty_collected, loan_key, pool_vault, insurance, backing, sys, n)?;
    Ok((loss, junior, senior))
}

fn needs_write_off(loan: &DiamondLoan) -> bool {
    loan.collateral == 0 && loan.principal > 0 && loan.in_default()
}

/// Debt covered: every unsold token back to the borrower (§3.6.2 step 5).
#[allow(clippy::too_many_arguments)]
fn return_rest<'info>(
    loan: &mut Account<'info, DiamondLoan>,
    market: &mut Market,
    dm: &mut DiamondMarket,
    token_program: &AccountInfo<'info>,
    vault: &AccountInfo<'info>,
    mint: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
) -> Result<u64> {
    let rest = loan.collateral;
    if rest == 0 {
        return Ok(0);
    }
    check_token_account(to, &loan.borrower, &market.mint, &market.mint_owner)?;
    let loan_ai = loan.to_account_info();
    {
        let l: &DiamondLoan = loan;
        let seeds: &[&[u8]] = dloan_seeds!(l);
        token_transfer(token_program, vault, mint, to, &loan_ai, rest, market.decimals, &[seeds])?;
    }
    loan.collateral = 0;
    market.total_collateral = sub(market.total_collateral, rest)?;
    dm.collateral = sub(dm.collateral, rest)?;
    Ok(rest)
}

/// Book the lender share of the upfront fee earned since the last booking (owner decision
/// 3, D4-L1): linear over the term, the rest at maturity, full repay or default. Until then
/// it sits in the pool vault as `DiamondBook.unearned`, outside idle and the tranches, so
/// a deposit just before a large open and a withdrawal just after capture nothing.
pub(crate) fn book_earned_fee(pool: &mut Pool, book: &mut DiamondBook, loan: &mut DiamondLoan, now: i64) -> Result<u64> {
    let delta = loan.fee_earned(now)?.saturating_sub(loan.fee_lender_booked);
    if delta > 0 {
        pool.book_lender_income(delta)?;
        pool.idle_lamports = add(pool.idle_lamports, delta)?;
        book.unearned = sub(book.unearned, delta)?;
        loan.fee_lender_booked += delta;
    }
    Ok(delta)
}

// =====================================================================================
#[derive(Accounts)]
pub struct SetDiamondBook<'info> {
    #[account(mut)]
    pub authority: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(init_if_needed, payer = authority, space = 8 + DiamondBook::INIT_SPACE, seeds = [SEED_DIAMOND_BOOK], bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    pub system_program: Program<'info, System>,
}

/// Admin (48 h timelock) sets the Diamond book cap up to 20% of pool capital and creates
/// the book on first use; the guardian may only lower it (a guardian-created book is 0).
pub fn handle_set_diamond_book(ctx: Context<SetDiamondBook>, book_cap_bps: u16) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let who = a.authority.key();
    require!(book_cap_bps <= DIAMOND_BOOK_MAX_BPS, VouchError::ParamOutOfBounds);
    let old = a.book.book_cap_bps;
    if who != a.config.admin {
        require!(who == a.config.guardian, VouchError::Unauthorized);
        require!(book_cap_bps <= old, VouchError::NotTightening);
    }
    a.book.book_cap_bps = book_cap_bps;
    a.book.bump = ctx.bumps.book;
    emit!(DiamondBookSet { slot: n.slot, ts: n.ts, old_cap_bps: old, book_cap_bps, by: who });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug)]
pub struct DiamondArgs {
    pub enabled: bool,
    pub ltv_bps: u16,
    pub max_term_days: u16,
    pub fee_bps_7d: u16,
    pub fee_min_lamports: u64,
}

#[derive(Accounts)]
pub struct RaiseDiamond<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(
        init_if_needed,
        payer = admin,
        space = 8 + DiamondMarket::INIT_SPACE,
        seeds = [SEED_DIAMOND, market.key().as_ref()],
        bump
    )]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    pub system_program: Program<'info, System>,
}

/// The admin raise path (Squads, 48 h timelock), like `raise_market`: enable Diamond on
/// an L1 market and set its terms inside the hard bounds (§3.6.1). Off by default.
pub fn handle_raise_diamond(ctx: Context<RaiseDiamond>, args: DiamondArgs) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(!a.config.wind_down, VouchError::WindDown);
    // R9-I2: Diamond's floor bounds assume π ≤ 8%; no raise while the default penalty is higher
    require!(a.config.penalty_bps <= DIAMOND_MAX_PENALTY_BPS, VouchError::ParamOutOfBounds);
    DiamondMarket::validate(args.ltv_bps, args.max_term_days, args.fee_bps_7d, args.fee_min_lamports)?;
    if args.enabled {
        require!(a.market.tier == 0, VouchError::DiamondTier);
    }
    let d = &mut a.diamond;
    d.market = a.market.key();
    d.enabled = args.enabled;
    d.ltv_bps = args.ltv_bps;
    d.max_term_days = args.max_term_days;
    d.fee_bps_7d = args.fee_bps_7d;
    d.fee_min_lamports = args.fee_min_lamports;
    d.bump = ctx.bumps.diamond;
    emit!(DiamondMarketSet {
        slot: n.slot,
        ts: n.ts,
        market: d.market,
        enabled: d.enabled,
        ltv_bps: d.ltv_bps,
        max_term_days: d.max_term_days,
        fee_bps_7d: d.fee_bps_7d,
        fee_min_lamports: d.fee_min_lamports,
        by_role: 0
    });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, Debug)]
pub struct DiamondTightenArgs {
    pub disable: bool,
    pub ltv_bps: Option<u16>,
    pub max_term_days: Option<u16>,
    pub fee_bps_7d: Option<u16>,
    pub fee_min_lamports: Option<u64>,
}

#[derive(Accounts)]
pub struct TightenDiamond<'info> {
    pub authority: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_DIAMOND, diamond.market.as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
}

/// Guardian or risk_attestor, instant, tighten-only: disable, lower LTV or term, raise
/// the fee (e.g. to 2 × the live break-even, §3.6.1). Existing loans are untouched.
pub fn handle_tighten_diamond(ctx: Context<TightenDiamond>, args: DiamondTightenArgs) -> Result<()> {
    let n = now()?;
    let who = ctx.accounts.authority.key();
    let c = &ctx.accounts.config;
    let is_guardian = who == c.guardian;
    require!(is_guardian || who == c.risk_attestor, VouchError::Unauthorized);
    let d = &mut ctx.accounts.diamond;
    if args.disable {
        d.enabled = false;
    }
    if let Some(v) = args.ltv_bps {
        require!(v > 0 && v <= d.ltv_bps, VouchError::NotTightening);
        d.ltv_bps = v;
    }
    if let Some(v) = args.max_term_days {
        require!(v >= 1 && v <= d.max_term_days, VouchError::NotTightening);
        d.max_term_days = v;
    }
    if let Some(v) = args.fee_bps_7d {
        require!(v >= d.fee_bps_7d && v <= DIAMOND_FEE_MAX_BPS, VouchError::NotTightening);
        d.fee_bps_7d = v;
    }
    if let Some(v) = args.fee_min_lamports {
        require!(v >= d.fee_min_lamports && v <= DIAMOND_FEE_MIN_MAX_LAMPORTS, VouchError::NotTightening);
        d.fee_min_lamports = v;
    }
    emit!(DiamondMarketSet {
        slot: n.slot,
        ts: n.ts,
        market: d.market,
        enabled: d.enabled,
        ltv_bps: d.ltv_bps,
        max_term_days: d.max_term_days,
        fee_bps_7d: d.fee_bps_7d,
        fee_min_lamports: d.fee_min_lamports,
        by_role: if is_guardian { 1 } else { 2 }
    });
    Ok(())
}

// =====================================================================================
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug)]
pub struct DiamondOpenArgs {
    pub loan_id: u64,
    pub amount_in: u64,
    pub principal: u64,
    pub term_days: u16,
    /// the open fails if the upfront fee would be higher (a fee raise landing first)
    pub max_fee: u64,
}

#[derive(Accounts)]
#[instruction(args: DiamondOpenArgs)]
pub struct OpenDiamond<'info> {
    #[account(mut)]
    pub borrower: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    pub px: PriceAccounts<'info>,
    /// CHECK: borrower's token account for the mint (checked in code)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut, seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(
        init,
        payer = borrower,
        space = 8 + DiamondLoan::INIT_SPACE,
        seeds = [SEED_DLOAN, borrower.key().as_ref(), px.market.mint.as_ref(), &args.loan_id.to_le_bytes()],
        bump
    )]
    pub loan: Box<Account<'info, DiamondLoan>>,
    /// CHECK: ATA(loan, mint, mint_owner); created here
    #[account(mut)]
    pub loan_vault: UncheckedAccount<'info>,
    /// one open loan per wallet per market across Flex and Diamond (§3.6.2)
    #[account(
        init,
        payer = borrower,
        space = 8 + LoanLock::INIT_SPACE,
        seeds = [SEED_LOAN_LOCK, px.market.key().as_ref(), borrower.key().as_ref()],
        bump
    )]
    pub loan_lock: Box<Account<'info, LoanLock>>,
    #[account(
        init_if_needed,
        payer = borrower,
        space = 8 + Borrower::INIT_SPACE,
        seeds = [SEED_BORROWER, borrower.key().as_ref()],
        bump
    )]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    /// CHECK: BlockedWallet PDA; must not exist
    #[account(seeds = [SEED_BLOCKED, px.market.key().as_ref(), borrower.key().as_ref()], bump)]
    pub blocked: UncheckedAccount<'info>,
    /// CHECK: Backing PDA (may not exist): cap boost and the treasury fee share
    #[account(mut, seeds = [SEED_BACKING, px.market.mint.as_ref()], bump = px.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    #[account(address = px.market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
    /// CHECK: the Limits PDA (may not exist yet: launch defaults, `Limits::load`). Last, so clients
    /// built for the earlier layout only append it.
    #[account(seeds = [SEED_LIMITS], bump)]
    pub limits: UncheckedAccount<'info>,
}

pub fn handle_open_diamond(ctx: Context<OpenDiamond>, args: DiamondOpenArgs) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let cfg = &a.config;
    require!(!cfg.wind_down, VouchError::WindDown);
    cfg.require_not_paused(PAUSE_BORROW, n.ts)?;
    require!(!(a.blocked.owner == &crate::ID && !a.blocked.data_is_empty()), VouchError::WalletBlocked);
    require_keys_neq!(a.px.market.mint, cfg.vouch_mint, VouchError::VouchMintForbidden);
    require!(a.diamond.enabled, VouchError::DiamondDisabled);
    require!(a.px.market.tier == 0, VouchError::DiamondTier);
    // R9-I2: the penalty frozen on a Diamond loan must stay within its floor proofs (π ≤ 8%)
    require!(cfg.penalty_bps <= DIAMOND_MAX_PENALTY_BPS, VouchError::ParamOutOfBounds);
    let stats = &mut a.borrower_stats;
    if stats.wallet == Pubkey::default() {
        stats.wallet = a.borrower.key();
        stats.bump = ctx.bumps.borrower_stats;
    }
    require!(args.loan_id == stats.loans_opened, VouchError::BadAddress);
    require!(args.principal >= MIN_PRINCIPAL, VouchError::PrincipalTooSmall);
    require!(args.term_days >= 1 && args.term_days <= a.diamond.max_term_days, VouchError::BadTerm);

    // borrowing-power price: prior-slot TWAP30/stable price only (pump-proof, §3.6.3)
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let market = &a.px.market;
    let mint_key = market.mint;
    let mint_owner = market.mint_owner;
    check_token_account(&a.borrower_token, &a.borrower.key(), &mint_key, &mint_owner)?;

    // escrow: measured vault delta (H-01); idempotent vault create (M-3)
    let loan_key = a.loan.key();
    require_keys_eq!(a.loan_vault.key(), crate::pump::ata(&loan_key, &mint_key, &mint_owner), VouchError::BadAddress);
    create_ata_idempotent(
        &a.associated_token_program.to_account_info(),
        &a.borrower.to_account_info(),
        &a.loan_vault.to_account_info(),
        &a.loan.to_account_info(),
        &a.px.mint.to_account_info(),
        &a.system_program.to_account_info(),
        &a.token_program.to_account_info(),
    )?;
    check_token_account(&a.loan_vault, &loan_key, &mint_key, &mint_owner)?;
    token_transfer(
        &a.token_program.to_account_info(),
        &a.borrower_token,
        &a.px.mint,
        &a.loan_vault,
        &a.borrower.to_account_info(),
        args.amount_in,
        market.decimals,
        &[],
    )?;
    let c = token_amount(&a.loan_vault)?;
    require!(c > 0, VouchError::NoCollateral);

    // §3.6.1 limit: 25% (× insider factor, ∧ jump bound) of c at P_orig
    let c_new_tot = add(market.total_collateral, c)?;
    // a guardian/attestor `tighten_market` that lowers LTV0 tightens Diamond too
    let ltv_cap = a.diamond.ltv_bps.min(market.ltv0_bps).min(DIAMOND_MAX_LTV_BPS);
    // Diamond prices the exit of everything the market holds (Flex + Diamond): conservative,
    // and Flex collateral is tiny next to it (k·f_a·R/LTV0)
    let oc = origination_check_ltv(market, &px, &prices, c_new_tot, c_new_tot, n.ts, ltv_cap)?;
    let p = args.principal;
    require!(p <= max_principal(oc.ltv_eff_bps, c, oc.p_orig)?, VouchError::BorrowLimit);

    // caps: the shared §3.7 Market caps (not k·f_a·R, §3.6.3), the Diamond book, the pool
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    require!(px.lp_outstanding_bps <= MAX_LP_OUTSTANDING_BPS, VouchError::LpNotLocked);
    let backing = backing_balance(&a.backing);
    let limits = Limits::load(&a.limits)?;
    let (cap, _base) = market.effective_debt_cap(&limits, px.snap.r_real, n.ts, backing, pool.total_assets(), u64::MAX)?;
    require!(add(market.total_debt, p)? <= cap, VouchError::DebtCap);
    // one loan per wallet per coin (LoanLock), so this is also the per-wallet share
    require!(p <= bps_floor(cap, limits.per_loan_cap_bps as u64)? && p <= cfg.max_loan, VouchError::LoanCap);
    require!(a.book.fits(p, pool.total_assets())?, VouchError::DiamondBookCap);
    let book_after = pool.total_principal + p as u128;
    let ins_bal = spendable(&a.insurance)? as u128;
    // §3.6.5: a floor-hit default recovers nothing from sales, so insurance must carry it
    require!(
        (a.book.principal as u128 + p as u128) <= ins_bal * DIAMOND_BOOK_INSURANCE_MULT,
        VouchError::DiamondBookCap
    );
    let book_cap = (cfg.max_book as u128).min(pool.tranches[JUNIOR].assets * BOOK_JUNIOR_MULT);
    // this instruction does not read the FreshBudget, so no young debt is taken as backed by it:
    // the whole book counts (R10-L1; stricter than the release, Diamond is off)
    let insured_after = book_after;
    require!(
        book_after <= book_cap && insured_after * limits.insurance_book_min_bps as u128 <= ins_bal * BPS as u128,
        VouchError::BookCap
    );
    require!(p <= pool.free_liquidity()?, VouchError::QueuePriority);
    let u_after = pool.utilization_bps(book_after, pool.idle_lamports - p);
    require!(u_after <= pool.util_cap_bps as u64, VouchError::UtilizationTooHigh);
    require!(
        pool.tranches[JUNIOR].assets * BPS as u128 >= pool.junior_min_bps as u128 * book_after,
        VouchError::JuniorTooSmall
    );

    // upfront fee, split like interest (≥ 85% lenders, D9)
    let fee = diamond_fee(p, a.diamond.fee_bps_7d, a.diamond.fee_min_lamports, args.term_days)?;
    require!(fee <= args.max_fee, VouchError::DiamondFee);
    require!(fee < p, VouchError::PrincipalTooSmall);
    let (fee_l, fee_i, fee_t) = pool.split_interest(fee)?;

    let pool_key = pool.key();
    let vb = [pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    let sys = a.system_program.to_account_info();
    let vault = a.pool_vault.to_account_info();
    sol_transfer(&sys, &vault, &a.borrower.to_account_info(), p - fee, &[&vs])?;
    sol_transfer(&sys, &vault, &a.insurance.to_account_info(), fee_i, &[&vs])?;
    pay_treasury_share(&sys, &vault, &a.treasury.to_account_info(), &a.backing.to_account_info(), market, fee_t, &[&vs])?;
    // the lender share stays in the vault unearned; insurance and treasury are paid now
    pool.idle_lamports = sub(pool.idle_lamports, p)?;
    pool.add_loan(p, 0, n.ts)?;
    pool.largest_token_cap = pool.largest_token_cap.max(cap);
    pool.update_insurance_target();

    let market = &mut a.px.market;
    market.total_debt = add(market.total_debt, p)?;
    market.total_collateral = c_new_tot;
    market.open_loans += 1;
    market.note_exposure(n.ts);
    let d = &mut a.diamond;
    d.debt = add(d.debt, p)?;
    d.collateral = add(d.collateral, c)?;
    d.open_loans += 1;
    d.bump_growth_window(n.ts, p, cap, limits.growth_window_bps)?;
    let b = &mut a.book;
    b.principal = add(b.principal, p)?;
    b.loans_opened += 1;
    b.fees_total = b.fees_total.saturating_add(fee);
    b.unearned = add(b.unearned, fee_l)?;

    let loan = &mut a.loan;
    loan.borrower = a.borrower.key();
    loan.market = market.key();
    loan.mint = mint_key;
    loan.loan_id = args.loan_id;
    loan.collateral = c;
    loan.principal = p;
    loan.principal_at_open = p;
    loan.fee_paid = fee;
    loan.fee_lender = fee_l;
    loan.fee_bps_7d = a.diamond.fee_bps_7d;
    loan.opened_at = n.ts;
    loan.term_end = n.ts + args.term_days as i64 * DAY;
    loan.p_orig_q64 = oc.p_orig;
    loan.status = DiamondStatus::Active;
    loan.penalty_bps = cfg.penalty_bps;
    loan.vault = a.loan_vault.key();
    loan.rent_payer = a.borrower.key();
    loan.bump = ctx.bumps.loan;
    a.loan_lock.loan = loan_key;
    a.loan_lock.bump = ctx.bumps.loan_lock;
    a.borrower_stats.loans_opened += 1;

    check_vault(&a.pool, &a.pool_vault)?;
    let v_orig = to_u64(mul_div_floor(c as u128, oc.p_orig, Q64)?)?;
    emit!(DiamondOpened {
        slot: n.slot,
        ts: n.ts,
        loan: loan_key,
        borrower: loan.borrower,
        mint: mint_key,
        collateral_tokens: c,
        principal: p,
        fee,
        fee_lenders: fee_l,
        fee_insurance: fee_i,
        fee_treasury: fee_t,
        term_end: loan.term_end,
        p_orig_q64: oc.p_orig,
        ltv_bps: ltv_ceil(p, v_orig)
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct RepayDiamond<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist): the treasury share of the grace fee
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_DIAMOND, market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut, has_one = market)]
    pub loan: Box<Account<'info, DiamondLoan>>,
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    pub system_program: Program<'info, System>,
}

/// Anyone may repay; never paused, never reads the oracle (§3.6.2 step 3). Partial
/// repayment releases no collateral. The grace fee due is paid first (split like
/// interest). Before a default the rest is all debt; after it, debt × (1 + π) settles
/// the loan (keeper fifth of π to insurance). Nothing above what settles it is taken.
pub fn handle_repay_diamond(ctx: Context<RepayDiamond>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(a.loan.is_open(), VouchError::BadLoanStatus);
    require!(amount > 0, VouchError::ZeroAmount);
    a.pool.accrue(n.ts)?;
    a.loan.accrue_grace(n.ts)?;
    let grace = amount.min(a.loan.grace_fee_due);
    let debt = a.loan.principal;
    let pi = if a.loan.in_default() { a.loan.penalty_bps as u64 } else { 0 };
    let pay = (amount - grace).min(diamond_payoff(debt, pi)?);
    let s = diamond_split(pay, debt, pi, false)?;
    let (gl, gi, gt) = a.pool.split_interest(grace)?;
    let sys = a.system_program.to_account_info();
    let payer = a.payer.to_account_info();
    sol_transfer(&sys, &payer, &a.pool_vault.to_account_info(), s.debt_repaid + s.lender_fee + gl, &[])?;
    sol_transfer(&sys, &payer, &a.insurance.to_account_info(), s.insurance_fee + gi, &[])?;
    pay_treasury_share(&sys, &payer, &a.treasury.to_account_info(), &a.backing.to_account_info(), &a.market, gt, &[])?;
    if gl > 0 {
        a.pool.book_lender_income(gl)?;
        a.pool.idle_lamports = add(a.pool.idle_lamports, gl)?;
    }
    a.loan.grace_fee_due -= grace;
    a.loan.grace_fee_paid = a.loan.grace_fee_paid.saturating_add(grace);
    book_split(&mut a.pool, &mut a.market, &mut a.diamond, &mut a.book, &mut a.loan, &s)?;
    book_earned_fee(&mut a.pool, &mut a.book, &mut a.loan, n.ts)?;
    let st = &mut a.borrower_stats;
    st.repaid_principal_lamports = st.repaid_principal_lamports.saturating_add(s.debt_repaid);
    let days = ((n.ts - a.loan.opened_at).max(0) as u128) / DAY as u128;
    st.repaid_lamport_days = st.repaid_lamport_days.saturating_add(s.debt_repaid as u128 * days.max(1));
    if a.loan.status == DiamondStatus::Repaid {
        st.loans_repaid += 1;
    }
    a.market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(DiamondRepaid {
        slot: n.slot,
        ts: n.ts,
        loan: a.loan.key(),
        payer: a.payer.key(),
        lamports: grace + pay - s.surplus,
        grace_fee: grace,
        debt_repaid: s.debt_repaid,
        penalty: s.penalty,
        new_debt: a.loan.principal
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct CloseDiamond<'info> {
    /// anyone (L-8); tokens go to the borrower's canonical ATA unless the borrower signs
    pub closer: Signer<'info>,
    /// CHECK: the loan's borrower (has_one below)
    pub borrower: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_DIAMOND, market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(mut, close = rent_payer, has_one = borrower, has_one = market, has_one = rent_payer)]
    pub loan: Box<Account<'info, DiamondLoan>>,
    #[account(
        mut,
        close = rent_payer,
        seeds = [SEED_LOAN_LOCK, market.key().as_ref(), borrower.key().as_ref()],
        bump = loan_lock.bump,
        constraint = loan_lock.loan == loan.key() @ VouchError::BadAddress
    )]
    pub loan_lock: Box<Account<'info, LoanLock>>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: borrower token account (checked in code)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    /// CHECK: mint
    #[account(address = market.mint)]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: receives rent (the borrower, who paid it at open)
    #[account(mut)]
    pub rent_payer: UncheckedAccount<'info>,
    #[account(address = market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
}

/// Never paused, permissionless. `Repaid`: 100% of the remaining collateral back to the
/// borrower. `BadDebt`, or `Surrendered` once recovery sales sold the whole lot: whatever
/// the vault still holds (donations). Rent refunded.
pub fn handle_close_diamond(ctx: Context<CloseDiamond>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let closable = match a.loan.status {
        DiamondStatus::Repaid | DiamondStatus::BadDebt => true,
        DiamondStatus::Surrendered => a.loan.collateral == 0,
        _ => false,
    };
    require!(closable, VouchError::DebtOutstanding);
    check_token_account(&a.borrower_token, &a.borrower.key(), &a.market.mint, &a.market.mint_owner)?;
    if a.closer.key() != a.borrower.key() {
        let want = crate::pump::ata(&a.borrower.key(), &a.market.mint, &a.market.mint_owner);
        require_keys_eq!(a.borrower_token.key(), want, VouchError::BadAddress);
    }
    let tokens = token_amount(&a.loan_vault)?;
    let loan_ai = a.loan.to_account_info();
    {
        let l: &DiamondLoan = &a.loan;
        let seeds: &[&[u8]] = dloan_seeds!(l);
        let tp = a.token_program.to_account_info();
        token_transfer(&tp, &a.loan_vault, &a.mint, &a.borrower_token, &loan_ai, tokens, a.market.decimals, &[seeds])?;
        token_close(&tp, &a.loan_vault, &a.rent_payer, &loan_ai, &[seeds])?;
    }
    let c = a.loan.collateral;
    let m = &mut a.market;
    m.total_collateral = m.total_collateral.saturating_sub(c);
    m.open_loans = m.open_loans.saturating_sub(1);
    m.note_exposure(n.ts);
    let d = &mut a.diamond;
    d.collateral = d.collateral.saturating_sub(c);
    d.open_loans = d.open_loans.saturating_sub(1);
    a.loan.collateral = 0;
    emit!(DiamondClosed { slot: n.slot, ts: n.ts, loan: a.loan.key(), tokens_returned: tokens });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct MarkDiamondDefault<'info> {
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut)]
    pub loan: Box<Account<'info, DiamondLoan>>,
}

/// Anyone, never paused, no oracle: only time can default a Diamond loan (§3.6.2 step 4).
/// The rest of the fee's lender share is earned (the term is over), and the grace fee is
/// accrued to the end of the grace on the principal at default (R7-I2: a settling sale
/// collects it from the borrower's surplus).
pub fn handle_mark_diamond_default(ctx: Context<MarkDiamondDefault>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(a.loan.defaultable(n.ts), VouchError::NotMatured);
    a.pool.accrue(n.ts)?;
    a.loan.accrue_grace(n.ts)?;
    a.loan.status = DiamondStatus::Defaulted;
    a.loan.defaulted_at = n.ts;
    book_earned_fee(&mut a.pool, &mut a.book, &mut a.loan, n.ts)?;
    a.book.loans_defaulted += 1;
    let l = &a.loan;
    emit!(DiamondDefaulted { slot: n.slot, ts: n.ts, loan: l.key(), debt: l.principal, collateral_tokens: l.collateral });
    Ok(())
}

#[derive(Accounts)]
pub struct AccrueDiamondFee<'info> {
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut)]
    pub loan: Box<Account<'info, DiamondLoan>>,
}

/// Anyone (keepers crank it): book the fee's lender share earned so far, so share prices
/// rise with the term instead of in one step at repay.
pub fn handle_accrue_diamond_fee(ctx: Context<AccrueDiamondFee>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.pool.accrue(n.ts)?;
    let booked = book_earned_fee(&mut a.pool, &mut a.book, &mut a.loan, n.ts)?;
    emit!(DiamondFeeEarned { slot: n.slot, ts: n.ts, loan: a.loan.key(), lenders: booked, booked_total: a.loan.fee_lender_booked });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct SellDiamondSlice<'info> {
    #[account(mut)]
    pub keeper: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist): first loss on a shortfall
    #[account(mut, seeds = [SEED_BACKING, sale.market.mint.as_ref()], bump = sale.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub sale: SaleAccounts<'info>,
    #[account(mut, seeds = [SEED_DIAMOND, sale.market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut, constraint = loan.market == sale.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, DiamondLoan>>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: receives surplus SOL (proceeds only to program vaults and the borrower)
    #[account(mut, address = loan.borrower)]
    pub borrower: UncheckedAccount<'info>,
    /// CHECK: borrower token account for the unsold rest (checked in code)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    /// treasury share of the grace fee a settling slice collects (R7-I2)
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// bad-debt counter for an inline write-off (R7-I5)
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
}

/// Largest slice whose dislocation gain (proceeds · (TWAP30/p_mid − 1), docs/oracle-attack.md)
/// fits in DIAMOND_SALE_SHARE_BPS of the market's gated dislocation budget for this
/// window, minus what is already booked. Flex SOFT-2/ADL/SL keep the rest of the
/// budget (they share `Oracle.budget_used`, E-1), so a Diamond default being sold
/// cannot starve them. Not dislocated (TWAP30 ≤ p_mid): no gain, no limit.
fn fit_dislocation_share(oracle: &AccountLoader<Oracle>, px: &Px, twap30: u128, tokens: u64, now: i64) -> Result<u64> {
    let p = px.p_mid;
    if twap30 <= p || p == 0 {
        return Ok(tokens);
    }
    let qe_locked = mul_div_floor(px.snap.qe, (BPS - px.lp_outstanding_bps) as u128, BPS as u128)?;
    let share = bps_floor(dislocation_budget(qe_locked, px.attack_fee_bps, p, twap30)?, DIAMOND_SALE_SHARE_BPS)?;
    let used = {
        let o = oracle.load()?;
        if now - o.budget_start_ts >= DISLOCATION_WINDOW_S {
            0
        } else {
            o.budget_used
        }
    };
    let room = share.saturating_sub(used);
    // gain(P) = ⌈P·(a − p)/p⌉ ≤ room  ⇔  P ≤ ⌊room·p/(a − p)⌋
    let max_proceeds = to_u64(mul_div_floor(room as u128, p, twap30 - p)?).unwrap_or(u64::MAX);
    if px.snap.quote_sell(tokens)? <= max_proceeds {
        return Ok(tokens);
    }
    let mut t = size_sale(&px.snap, max_proceeds, tokens)?;
    while t > 0 && px.snap.quote_sell(t)? > max_proceeds {
        t -= 1;
    }
    require!(t > 0, VouchError::DislocationBudget);
    Ok(t)
}

/// Credit a recovery sale of a surrendered lot (proceeds already in the pool vault): first
/// the junior loss its write-off booked, then insurance. Junior is restored only while the
/// same junior epoch holds the shares, and junior exits take the 13-day cooldown, so a
/// deposit just before a predictable recovery slice cannot step in and straight out. Senior
/// losses are not restored in a step: senior deposits and withdrawals are instant, so the
/// step would go to whoever deposited just before the slice. That part refills insurance,
/// which stands in front of senior. Returns (junior, insurance).
fn credit_recovery<'info>(
    pool: &mut Pool,
    loan: &mut DiamondLoan,
    proceeds: u64,
    sys: &AccountInfo<'info>,
    vault: &AccountInfo<'info>,
    insurance: &AccountInfo<'info>,
    vs: &[&[u8]],
) -> Result<(u64, u64)> {
    let junior_live = pool.tranches[JUNIOR].shares > 0 && pool.junior_epoch == loan.surrender_epoch;
    let junior = if junior_live { proceeds.min(loan.recover_junior) } else { 0 };
    let ins = proceeds - junior;
    sol_transfer(sys, vault, insurance, ins, &[vs])?;
    pool.tranches[JUNIOR].assets = add128(pool.tranches[JUNIOR].assets, junior as u128)?;
    pool.idle_lamports = add(pool.idle_lamports, junior)?;
    loan.recover_junior -= junior;
    loan.recovered = loan.recovered.saturating_add(proceeds);
    Ok((junior, ins))
}

/// Keeper. One braked slice of a defaulted loan through `sell_v2` (§3.6.2 step 5), or of
/// a surrendered lot (recovery). Never below the floor (D4-H1): min_out ≥ ⌈tokens·floor⌉;
/// never below the oracle-anchored floor or the keeper's `min_px_q64` (R4-1).
pub fn handle_sell_diamond_slice(ctx: Context<SellDiamondSlice>, min_px_q64: u128) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(a.config.is_keeper(&a.keeper.key()), VouchError::Unauthorized);
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    let recovery = a.loan.status == DiamondStatus::Surrendered;
    require!(a.loan.status == DiamondStatus::Defaulted || (recovery && a.loan.collateral > 0), VouchError::BadLoanStatus);
    // past the termination bound only `settle_diamond` (surrender) moves a default on
    require!(recovery || n.ts < a.loan.default_ends_at(), VouchError::AuctionOver);
    require!(n.ts - a.diamond.last_slice_ts >= DIAMOND_SLICE_SPACING_S, VouchError::SliceSpacing);
    a.sale.validate_venue()?;
    let px = a.sale.px()?;
    let prices = a.sale.observe(&px)?;
    // dislocation brake (11 §7): a fresh dump stops the sale instead of feeding it
    let twap30 = prices.twap30.ok_or(VouchError::NotConfirmed)?;
    let brake = brake_ref(twap30, prices.twap_conf);
    require!(brake_clear(px.p_mid, brake), VouchError::DislocationBrake);
    a.pool.accrue(n.ts)?;
    if !recovery {
        a.loan.accrue_grace(n.ts)?;
    }
    let pi = a.loan.penalty_bps as u64;
    let debt = a.loan.principal;
    let floor = a.loan.floor_q64()?;
    // sized for the payoff plus the grace fee due, which the settling slice's surplus pays (R7-I2)
    let tokens = if recovery {
        a.loan.collateral
    } else {
        size_sale(&px.snap, add(diamond_payoff(debt, pi)?, a.loan.grace_fee_due)?, a.loan.collateral)?
    };
    require!(tokens > 0, VouchError::NotSellable);
    let tier = a.sale.market.tier;
    // fit the dislocation share first: sale_cap books what it returns against the window
    let tokens = fit_dislocation_share(&a.sale.oracle, &px, twap30, tokens, n.ts)?;
    let tokens = sale_cap(&a.sale.oracle, &px, &prices, tier, tokens, n.ts, ForcedSale::Diamond)?;
    let expected = px.snap.quote_sell(tokens)?;
    let at_floor = floor_proceeds(tokens, floor)?;
    require!(expected >= at_floor, VouchError::DiamondFloor);
    let min_out = sale_min_out(&px, &prices, tokens, expected, DIAMOND_SLIP_BPS, min_px_q64, None)?.max(at_floor);
    charge_dislocation(&a.sale.oracle, &px, &prices, expected, n.ts, true)?;

    let pool_key = a.pool.key();
    let vb = [a.pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    let loan_ai = a.loan.to_account_info();
    let vault_ai = a.pool_vault.to_account_info();
    let proceeds = {
        let l: &DiamondLoan = &a.loan;
        let seeds: &[&[u8]] = dloan_seeds!(l);
        execute_sale(&a.sale, &loan_ai, seeds, &a.loan_vault, &vault_ai, &vs, tokens, min_out)?
    };
    let loan = &mut a.loan;
    loan.collateral -= tokens;
    loan.tokens_sold = loan.tokens_sold.saturating_add(tokens);
    loan.proceeds_total = loan.proceeds_total.saturating_add(proceeds);
    loan.last_slice_ts = n.ts;
    let market = &mut a.sale.market;
    market.total_collateral = sub(market.total_collateral, tokens)?;
    a.diamond.collateral = sub(a.diamond.collateral, tokens)?;
    a.diamond.last_slice_ts = n.ts;
    let sys = a.sale.system_program.to_account_info();
    if recovery {
        let (to_junior, to_insurance) = credit_recovery(&mut a.pool, loan, proceeds, &sys, &vault_ai, &a.insurance.to_account_info(), &vs)?;
        market.note_exposure(n.ts);
        check_vault(&a.pool, &a.pool_vault)?;
        emit!(DiamondRecovered {
            slot: n.slot,
            ts: n.ts,
            loan: a.loan.key(),
            tokens_sold: tokens,
            proceeds,
            to_junior,
            to_insurance,
            floor_q64: floor
        });
        return Ok(());
    }
    let mut s = diamond_split(proceeds, debt, pi, true)?;
    let (grace_fee, grace_ins, grace_tre) = take_grace_fee(&mut a.pool, loan, &mut s)?;
    sol_transfer(&sys, &vault_ai, &a.keeper.to_account_info(), s.keeper_fee, &[&vs])?;
    sol_transfer(&sys, &vault_ai, &a.insurance.to_account_info(), s.insurance_fee + grace_ins, &[&vs])?;
    pay_treasury_share(&sys, &vault_ai, &a.treasury.to_account_info(), &a.backing.to_account_info(), market, grace_tre, &[&vs])?;
    sol_transfer(&sys, &vault_ai, &a.borrower.to_account_info(), s.surplus, &[&vs])?;
    book_split(&mut a.pool, market, &mut a.diamond, &mut a.book, loan, &s)?;
    let mut returned = 0;
    if loan.status == DiamondStatus::Repaid {
        let tp = a.sale.base_token_program.to_account_info();
        let mint = a.sale.mint.to_account_info();
        returned = return_rest(loan, market, &mut a.diamond, &tp, &a.loan_vault, &mint, &a.borrower_token)?;
    } else if needs_write_off(loan) {
        let loan_key = loan.key();
        let (loss, _, _) = write_off_diamond(
            &mut a.pool,
            &pool_key,
            market,
            &mut a.diamond,
            &mut a.book,
            loan,
            &loan_key,
            &vault_ai,
            &a.insurance.to_account_info(),
            &a.backing.to_account_info(),
            &sys,
            &n,
            DiamondStatus::BadDebt,
        )?;
        a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    }
    market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(DiamondSliceSold {
        slot: n.slot,
        ts: n.ts,
        loan: a.loan.key(),
        tokens_sold: tokens,
        proceeds,
        debt_repaid: s.debt_repaid,
        penalty: s.penalty,
        keeper_fee: s.keeper_fee,
        insurance_fee: s.insurance_fee,
        lender_fee: s.lender_fee,
        surplus_lamports: s.surplus,
        tokens_returned: returned,
        p_mid_q64: px.p_mid,
        brake_ref_q64: brake,
        grace_fee
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct StartDiamondAuction<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    pub px: PriceAccounts<'info>,
    #[account(mut, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, DiamondLoan>>,
}

/// Anyone (§3.6.2 step 6): 12 h after the default once the slice sale has stalled (no slice
/// of this loan for DIAMOND_STALL_S, D4-L3), or at once while pump's sell is disabled
/// (F-2). Start price anchored like the Flex auction (C-1, N-4) on this lot's own exit
/// (D4-I1); every fill is at ≥ the floor. Not past the termination bound: from there only
/// `settle_diamond` (surrender) moves the default on, so a final round cannot be opened late.
pub fn handle_start_diamond_auction(ctx: Context<StartDiamondAuction>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    require!(a.loan.status == DiamondStatus::Defaulted, VouchError::BadLoanStatus);
    require!(n.ts < a.loan.default_ends_at(), VouchError::AuctionOver);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let sell_down = px.global.sell_disabled();
    let since = n.ts - a.loan.defaulted_at;
    require!(sell_down || (since >= DIAMOND_AUCTION_AFTER_S && a.loan.stalled(n.ts)), VouchError::AuctionNotReady);
    let c = a.loan.collateral;
    let value = loan_value(&px.snap, c, c)?;
    let price = auction_price(value, c, px.p_mid, &prices)?;
    let loan = &mut a.loan;
    loan.status = DiamondStatus::Auction;
    loan.auction = AuctionState { start_ts: n.ts, start_price_q64: price, lot_remaining: c };
    loan.auction_final = loan.round_is_final(n.ts);
    loan.last_fill_slot = n.slot;
    emit!(DiamondAuctionStarted { slot: n.slot, ts: n.ts, loan: loan.key(), price_q64: price, tokens: c, sell_disabled: sell_down });
    Ok(())
}

#[derive(Accounts)]
pub struct BidDiamondAuction<'info> {
    #[account(mut)]
    pub bidder: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, px.market.mint.as_ref()], bump = px.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub px: PriceAccounts<'info>,
    #[account(mut, seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, DiamondLoan>>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: bidder token account for the mint
    #[account(mut)]
    pub bidder_token: UncheckedAccount<'info>,
    /// CHECK: surplus SOL goes to the borrower
    #[account(mut, address = loan.borrower)]
    pub borrower: UncheckedAccount<'info>,
    /// CHECK: borrower token account (rest of the lot returns here)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    #[account(address = px.market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
    pub system_program: Program<'info, System>,
    /// treasury share of the grace fee a settling bid collects (R7-I2)
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// bad-debt counter for an inline write-off (R7-I5)
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
}

/// Dutch auction for a defaulted Diamond loan: the Flex decay and cusp reset, never below
/// the floor (D4-H1/M1). The round that would still run at DIAMOND_FINAL_AFTER_S after the
/// default is the last (R8-I1, `round_is_final`): it does not reset, it runs its full
/// AUCTION_TAIL_S (R7-I1, `default_ends_at`), and then the lot is surrendered
/// (`settle_diamond`), so the default always ends (§3.6.2 step 7). Fills share the 25%
/// window. The target is the payoff plus the grace fee due (R7-I2).
pub fn handle_bid_diamond_auction(ctx: Context<BidDiamondAuction>, max_tokens: u64, max_lamports: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    require!(a.loan.status == DiamondStatus::Auction, VouchError::BadLoanStatus);
    require!(n.slot > a.loan.last_fill_slot, VouchError::SameSlot);
    require!(n.ts < a.loan.default_ends_at(), VouchError::AuctionOver);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let mint_key = a.px.market.mint;
    check_token_account(&a.bidder_token, &a.bidder.key(), &mint_key, &a.px.market.mint_owner)?;
    a.pool.accrue(n.ts)?;
    let loan = &mut a.loan;
    loan.accrue_grace(n.ts)?;
    let mut elapsed = n.ts - loan.auction.start_ts;
    if elapsed >= AUCTION_TAIL_S {
        require!(!loan.auction_final, VouchError::AuctionOver);
        // cusp reset, anchored like the start (C-1) on this lot's own exit (D4-I1); a round
        // that straddles 7 d after the default is the final one (R8-I1)
        let v = loan_value(&px.snap, loan.collateral, loan.collateral)?;
        loan.auction.start_price_q64 = auction_price(v, loan.collateral, px.p_mid, &prices)?;
        loan.auction.start_ts = n.ts;
        loan.auction_final = loan.round_is_final(n.ts);
        elapsed = 0;
    }
    let fin = loan.auction_final;
    let floor = loan.floor_q64()?;
    let price = diamond_auction_price(loan.auction.start_price_q64, elapsed, floor)?;
    require!(price > 0, VouchError::AuctionPrice);
    let pi = loan.penalty_bps as u64;
    let debt = loan.principal;
    let target = add(diamond_payoff(debt, pi)?, loan.grace_fee_due)?;
    let needed = to_u64(mul_div_ceil(target as u128, Q64, price)?).unwrap_or(u64::MAX);
    let tokens = max_tokens.min(loan.collateral).min(needed).min(loan.auction.lot_remaining);
    require!(tokens > 0, VouchError::ZeroAmount);
    let tier = a.px.market.tier;
    let tokens = sale_cap(&a.px.oracle, &px, &prices, tier, tokens, n.ts, ForcedSale::Diamond)?;
    let cost = to_u64(mul_div_ceil(tokens as u128, price, Q64)?)?;
    require!(cost >= floor_proceeds(tokens, floor)?, VouchError::DiamondFloor);
    require!(cost > 0 && cost <= max_lamports, VouchError::AuctionPrice);

    let sys = a.system_program.to_account_info();
    let vault_ai = a.pool_vault.to_account_info();
    sol_transfer(&sys, &a.bidder.to_account_info(), &vault_ai, cost, &[])?;
    let loan_ai = loan.to_account_info();
    {
        let l: &DiamondLoan = loan;
        let seeds: &[&[u8]] = dloan_seeds!(l);
        token_transfer(&a.token_program.to_account_info(), &a.loan_vault, &a.px.mint, &a.bidder_token, &loan_ai, tokens, a.px.market.decimals, &[seeds])?;
    }
    loan.collateral -= tokens;
    loan.auction.lot_remaining -= tokens;
    loan.tokens_sold = loan.tokens_sold.saturating_add(tokens);
    loan.proceeds_total = loan.proceeds_total.saturating_add(cost);
    let market = &mut a.px.market;
    market.total_collateral = sub(market.total_collateral, tokens)?;
    a.diamond.collateral = sub(a.diamond.collateral, tokens)?;
    let mut s = diamond_split(cost, debt, pi, false)?;
    let (grace_fee, grace_ins, grace_tre) = take_grace_fee(&mut a.pool, loan, &mut s)?;
    let pool_key = a.pool.key();
    let vb = [a.pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    sol_transfer(&sys, &vault_ai, &a.insurance.to_account_info(), s.insurance_fee + grace_ins, &[&vs])?;
    pay_treasury_share(&sys, &vault_ai, &a.treasury.to_account_info(), &a.backing.to_account_info(), market, grace_tre, &[&vs])?;
    sol_transfer(&sys, &vault_ai, &a.borrower.to_account_info(), s.surplus, &[&vs])?;
    book_split(&mut a.pool, market, &mut a.diamond, &mut a.book, loan, &s)?;
    if loan.status == DiamondStatus::Repaid {
        let tp = a.token_program.to_account_info();
        let mint = a.px.mint.to_account_info();
        return_rest(loan, market, &mut a.diamond, &tp, &a.loan_vault, &mint, &a.borrower_token)?;
    } else if needs_write_off(loan) {
        let loan_key = loan.key();
        let (loss, _, _) = write_off_diamond(
            &mut a.pool,
            &pool_key,
            market,
            &mut a.diamond,
            &mut a.book,
            loan,
            &loan_key,
            &vault_ai,
            &a.insurance.to_account_info(),
            &a.backing.to_account_info(),
            &sys,
            &n,
            DiamondStatus::BadDebt,
        )?;
        a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    }
    market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(DiamondAuctionBid {
        slot: n.slot,
        ts: n.ts,
        loan: a.loan.key(),
        price_q64: price,
        tokens,
        lamports: cost,
        bidder: a.bidder.key(),
        debt_repaid: s.debt_repaid,
        surplus_lamports: s.surplus,
        final_round: fin,
        grace_fee
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct SettleDiamond<'info> {
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_DIAMOND, market.key().as_ref()], bump = diamond.bump)]
    pub diamond: Box<Account<'info, DiamondMarket>>,
    #[account(mut, seeds = [SEED_DIAMOND_BOOK], bump = book.bump)]
    pub book: Box<Account<'info, DiamondBook>>,
    #[account(mut, has_one = market)]
    pub loan: Box<Account<'info, DiamondLoan>>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    pub system_program: Program<'info, System>,
}

/// Permissionless. A defaulted loan with no collateral and debt left goes through the
/// §6.10 waterfall (sales and bids normally do this inline). A loan whose final auction
/// round ended unsold is surrendered (D4-H1/M1): the debt is written off the same way, the
/// lot stays in its vault for recovery sales at ≥ the payoff price frozen here, and the
/// borrower never gets it back.
pub fn handle_settle_diamond(ctx: Context<SettleDiamond>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let surrender = a.loan.surrenderable(n.ts);
    require!(surrender || needs_write_off(&a.loan), VouchError::DebtOutstanding);
    a.pool.accrue(n.ts)?;
    let (pool_key, loan_key) = (a.pool.key(), a.loan.key());
    // frozen before the write-off: the price at which the lot pays back what is written off
    let floor = a.loan.floor_q64()?;
    let epoch = a.pool.junior_epoch;
    let to = if surrender { DiamondStatus::Surrendered } else { DiamondStatus::BadDebt };
    let (loss, junior, senior) = write_off_diamond(
        &mut a.pool,
        &pool_key,
        &mut a.market,
        &mut a.diamond,
        &mut a.book,
        &mut a.loan,
        &loan_key,
        &a.pool_vault.to_account_info(),
        &a.insurance.to_account_info(),
        &a.backing.to_account_info(),
        &a.system_program.to_account_info(),
        &n,
        to,
    )?;
    if surrender {
        let l = &mut a.loan;
        l.recovery_floor_q64 = floor;
        (l.recover_senior, l.recover_junior, l.surrender_epoch) = (senior, junior, epoch);
        emit!(DiamondSurrendered {
            slot: n.slot,
            ts: n.ts,
            loan: loan_key,
            debt_written_off: loss,
            tokens: l.collateral,
            recovery_floor_q64: floor,
            owed_senior: senior,
            owed_junior: junior
        });
    }
    a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    check_vault(&a.pool, &a.pool_vault)
}
