//! open_loan, add_collateral, repay, close_loan, withdraw_collateral,
//! extend_loan, set_protection (§4.4, §6.5, §6.9).
use crate::constants::*;
use crate::cpi::*;
use crate::error::VouchError;
use crate::events::*;
use crate::io::*;
use crate::ledger::*;
use crate::math::*;
use crate::pump::{token_amount, token_owner_mint};
use crate::risk::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token_interface::TokenInterface;

#[macro_export]
macro_rules! loan_seeds {
    ($loan:expr) => {
        &[
            $crate::constants::SEED_LOAN,
            $loan.borrower.as_ref(),
            $loan.mint.as_ref(),
            &$loan.loan_id.to_le_bytes(),
            &[$loan.bump],
        ]
    };
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, Debug)]
pub struct ProtectionArgs {
    pub adl: AdlRule,
    pub tp: PriceRule,
    pub sl: PriceRule,
}

/// §6.5 set_protection bounds. An armed take-profit or stop-loss must be out of the money
/// by `PROTECTION_TRIGGER_MARGIN_BPS` when it is set or changed (offchain-review-1 H-1):
/// TP trigger ≥ ⌈hi·(1 + m)⌉ and SL trigger ≤ ⌊lo·(1 − m)⌋, where [lo, hi] spans the
/// current prices (`trigger_band`). Otherwise a rule set through a crafted transaction
/// (an SL above the price, a TP at 1) fires as soon as `persist_s` has passed and sells up
/// to the whole bag. A rule equal to the one stored on the loan (`prev`) is not re-checked,
/// so the borrower can edit the other rules after the price has moved toward it. `band` is
/// evaluated only when a TP or SL needs checking.
pub fn validate_protection(
    p: &ProtectionArgs,
    market: &Market,
    prev: Option<&Protection>,
    band: impl FnOnce() -> Result<(u128, u128)>,
) -> Result<()> {
    if p.adl.armed {
        let ltv0 = market.ltv0_bps;
        require!(
            p.adl.trigger_bps >= ltv0 + 200 && p.adl.trigger_bps + 200 <= market.lt_bps,
            VouchError::BadProtection
        );
        require!(
            p.adl.target_bps <= ltv0 && p.adl.target_bps + 1_000 >= ltv0 && p.adl.target_bps > 0,
            VouchError::BadProtection
        );
    }
    for r in [p.tp, p.sl] {
        if r.armed {
            require!(r.sell_bps >= 500 && r.sell_bps <= 10_000, VouchError::BadProtection);
            require!(r.persist_s >= MIN_PERSIST_S, VouchError::BadProtection);
            require!(r.trigger_q64 > 0, VouchError::BadProtection);
        }
    }
    let tp_new = p.tp.armed && prev.map_or(true, |q| q.tp != p.tp);
    let sl_new = p.sl.armed && prev.map_or(true, |q| q.sl != p.sl);
    if tp_new || sl_new {
        let (lo, hi) = band()?;
        let m = PROTECTION_TRIGGER_MARGIN_BPS as u128;
        if tp_new {
            require!(
                p.tp.trigger_q64 >= mul_div_ceil(hi, BPS as u128 + m, BPS as u128)?,
                VouchError::ProtectionTriggerTooClose
            );
        }
        if sl_new {
            require!(
                p.sl.trigger_q64 <= mul_div_floor(lo, BPS as u128 - m, BPS as u128)?,
                VouchError::ProtectionTriggerTooClose
            );
        }
    }
    Ok(())
}

/// The current-price band for the TP/SL bounds: the lowest and the highest of `prices`
/// (zeros, i.e. missing values, ignored). More prices can only narrow what is accepted.
pub fn trigger_band(prices: &[u128]) -> Result<(u128, u128)> {
    let mut it = prices.iter().copied().filter(|&p| p > 0);
    let first = it.next().ok_or(VouchError::StaleOracle)?;
    Ok(it.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p))))
}

pub fn pool_vault_seeds<'a>(pool_key: &'a Pubkey, bump: &'a [u8; 1]) -> [&'a [u8]; 3] {
    [SEED_POOL_VAULT, pool_key.as_ref(), bump]
}

/// Check a token account belongs to `owner` and holds `mint`.
pub fn check_token_account(ai: &AccountInfo, owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Result<()> {
    require_keys_eq!(*ai.owner, *token_program, VouchError::BadOwner);
    let (o, m) = token_owner_mint(ai)?;
    require_keys_eq!(o, *owner, VouchError::BadAddress);
    require_keys_eq!(m, *mint, VouchError::BadAddress);
    Ok(())
}

/// Price-side gates shared by open/extend/withdraw (§4.4).
pub struct OrigCheck {
    pub ltv_eff_bps: u64,
    pub p_orig: u128,
}
/// Flex origination: the 10%·T collateral cap counts `c_cap` (the whole market, both
/// products); P_orig and the jump bound price the exit of `c_val` (the Flex collateral,
/// DIA-4), so Diamond collateral cannot move a Flex borrower's limit.
pub fn origination_check(market: &Market, px: &Px, prices: &Prices, c_cap: u64, c_val: u64, now: i64) -> Result<OrigCheck> {
    origination_check_ltv(market, px, prices, c_cap, c_val, now, market.ltv0_bps)
}

/// §4.4 gates and P_orig with the LTV cap `ltv_bps` in place of the market's Flex LTV0
/// (Diamond passes min(DiamondMarket.ltv_bps, market LTV0)); insider factor and jump bound
/// apply on top as for Flex.
pub fn origination_check_ltv(market: &Market, px: &Px, prices: &Prices, c_cap: u64, c_val: u64, now: i64, ltv_bps: u16) -> Result<OrigCheck> {
    require!(market.status == MarketStatus::Active, VouchError::MarketNotActive);
    require!(now >= market.borrow_hold_until, VouchError::BorrowHold);
    require!(px.snap.r_real >= MIN_R_LAMPORTS, VouchError::ReserveTooLow);
    // No coin-age gate and no wait after listing (owner spec 2026-12-14). The oracle's
    // structural minimum is what remains: an earlier-slot observation ≤ MAX_OBS_AGE_S old
    // (the listing itself writes one, so the first borrow can land in the next slot), a
    // TWAP30 from earlier-slot ring entries, and the R gate held on the last observation.
    require!(market.in_gate_since > 0, VouchError::NotSeasoned);
    let (last_ts, _) = prices.last_prior.ok_or(VouchError::StaleOracle)?;
    require!(now - last_ts <= MAX_OBS_AGE_S, VouchError::StaleOracle);
    let twap30 = prices.twap30.ok_or(VouchError::StaleOracle)?;
    let dev = px.p_mid.abs_diff(twap30);
    require!(
        mul_div_floor(dev, BPS as u128, twap30.max(1))? <= MAX_SPOT_TWAP_DEV_BPS as u128,
        VouchError::SpotTwapDeviation
    );
    require!(
        (c_cap as u128) * BPS as u128 <= (px.snap.base as u128) * COLLATERAL_CAP_T_BPS as u128,
        VouchError::CollateralCap
    );
    let ltv_eff_bps = ltv0_eff(ltv_bps, market.jb_applies(), &px.snap, market.insider_bps, c_val)?;
    let p_orig = p_orig(&px.snap, c_val, px.p_mid, twap30, prices.p_stable)?;
    Ok(OrigCheck { ltv_eff_bps, p_orig })
}

/// Diamond part of a market's totals, (debt, collateral); (0, 0) when the market has
/// no DiamondMarket account (owner + discriminator + market checked).
pub fn diamond_totals(ai: &AccountInfo, market: &Pubkey) -> (u64, u64) {
    if ai.owner != &crate::ID || ai.data_is_empty() {
        return (0, 0);
    }
    let Ok(d) = ai.try_borrow_data() else { return (0, 0) };
    match DiamondMarket::try_deserialize(&mut &d[..]) {
        Ok(dm) if dm.market == *market => (dm.debt, dm.collateral),
        _ => (0, 0),
    }
}

/// Load Backing from a PDA that may not exist (owner + discriminator checked).
pub fn load_backing(ai: &AccountInfo) -> Option<Backing> {
    if ai.owner != &crate::ID || ai.data_is_empty() {
        return None;
    }
    let d = ai.try_borrow_data().ok()?;
    Backing::try_deserialize(&mut &d[..]).ok()
}

pub fn store_backing(ai: &AccountInfo, b: &Backing) -> Result<()> {
    let mut d = ai.try_borrow_mut_data()?;
    let mut w: &mut [u8] = &mut d;
    b.try_serialize(&mut w)
}

/// Backing balance, 0 if the account does not exist.
pub fn backing_balance(ai: &AccountInfo) -> u64 {
    load_backing(ai).map(|b| b.balance).unwrap_or(0)
}

/// Pay the treasury share of interest: to the coin's Backing when it is
/// creator-backed (§5.3), else to the treasury. `from` signs with `seeds`.
#[allow(clippy::too_many_arguments)]
pub fn pay_treasury_share<'info>(
    system: &AccountInfo<'info>,
    from: &AccountInfo<'info>,
    treasury: &AccountInfo<'info>,
    backing: &AccountInfo<'info>,
    market: &Market,
    amount: u64,
    seeds: &[&[&[u8]]],
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    match load_backing(backing).filter(|b| market.has_backing && b.mint == market.mint) {
        Some(mut b) => {
            sol_transfer(system, from, backing, amount, seeds)?;
            b.balance = b.balance.saturating_add(amount);
            b.routed_in = b.routed_in.saturating_add(amount);
            store_backing(backing, &b)
        }
        None => sol_transfer(system, from, treasury, amount, seeds),
    }
}

// =====================================================================================
#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct OpenArgs {
    pub loan_id: u64,
    pub amount_in: u64,
    pub principal: u64,
    pub term_days: u16,
    pub protection: Option<ProtectionArgs>,
}

#[derive(Accounts)]
#[instruction(args: OpenArgs)]
pub struct OpenLoan<'info> {
    /// borrower or the relayer (gasless first borrow)
    #[account(mut)]
    pub payer: Signer<'info>,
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
    #[account(
        init,
        payer = payer,
        space = 8 + Loan::INIT_SPACE,
        seeds = [SEED_LOAN, borrower.key().as_ref(), px.market.mint.as_ref(), &args.loan_id.to_le_bytes()],
        bump
    )]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: ATA(loan, mint, mint_owner); created here
    #[account(mut)]
    pub loan_vault: UncheckedAccount<'info>,
    #[account(
        init,
        payer = payer,
        space = 8 + LoanLock::INIT_SPACE,
        seeds = [SEED_LOAN_LOCK, px.market.key().as_ref(), borrower.key().as_ref()],
        bump
    )]
    pub loan_lock: Box<Account<'info, LoanLock>>,
    #[account(
        init_if_needed,
        payer = payer,
        space = 8 + Borrower::INIT_SPACE,
        seeds = [SEED_BORROWER, borrower.key().as_ref()],
        bump
    )]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    /// CHECK: BlockedWallet PDA; must not exist
    #[account(seeds = [SEED_BLOCKED, px.market.key().as_ref(), borrower.key().as_ref()], bump)]
    pub blocked: UncheckedAccount<'info>,
    /// CHECK: Backing PDA (may not exist); read for the cap boost
    #[account(seeds = [SEED_BACKING, px.market.mint.as_ref()], bump = px.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    /// CHECK: DiamondMarket PDA (may not exist); its debt and collateral are the Diamond
    /// part of the market totals, excluded from the Flex manipulation bounds (§3.7)
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// FreshBudget (young coins): read for the young-debt gate
    #[account(seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    #[account(address = px.market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
    /// CHECK: the Limits PDA (may not exist yet: launch defaults, `Limits::load`). Last, so clients
    /// built for the earlier layout only append it.
    #[account(seeds = [SEED_LIMITS], bump)]
    pub limits: UncheckedAccount<'info>,
}

pub fn handle_open_loan(ctx: Context<OpenLoan>, args: OpenArgs) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let cfg = &a.config;
    require!(!cfg.wind_down, VouchError::WindDown);
    cfg.require_not_paused(PAUSE_BORROW, n.ts)?;
    // a block exists only as a program-owned BlockedWallet account; lamports alone
    // (anyone can send them to the PDA) do not block (M-3)
    require!(!(a.blocked.owner == &crate::ID && !a.blocked.data_is_empty()), VouchError::WalletBlocked);
    require_keys_neq!(a.px.market.mint, cfg.vouch_mint, VouchError::VouchMintForbidden);
    let relayed = a.payer.key() != a.borrower.key();
    if relayed {
        require_keys_eq!(a.payer.key(), cfg.relayer, VouchError::Unauthorized);
    }
    let stats = &mut a.borrower_stats;
    let new_stats = stats.wallet == Pubkey::default();
    if new_stats {
        stats.wallet = a.borrower.key();
        stats.bump = ctx.bumps.borrower_stats;
    }
    require!(args.loan_id == stats.loans_opened, VouchError::BadAddress);
    require!(args.principal >= MIN_PRINCIPAL, VouchError::PrincipalTooSmall);
    require!(a.px.market.term_allowed(args.term_days), VouchError::BadTerm);

    // live price read; record the observation (prior-slot values captured first)
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let market = &a.px.market;
    let mint_key = market.mint;
    let mint_owner = market.mint_owner;
    check_token_account(&a.borrower_token, &a.borrower.key(), &mint_key, &mint_owner)?;

    // escrow: create the loan vault and measure what it holds (H-01, Q-03). Idempotent
    // create (M-3): a vault someone pre-created, even dusted, cannot block the borrower;
    // anything already in it counts as this loan's collateral.
    let loan_key = a.loan.key();
    require_keys_eq!(a.loan_vault.key(), crate::pump::ata(&loan_key, &mint_key, &mint_owner), VouchError::BadAddress);
    let vault_prefunded = a.loan_vault.lamports() > 0;
    create_ata_idempotent(
        &a.associated_token_program.to_account_info(),
        &a.payer.to_account_info(),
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

    // §4.4 limit
    let c_new_tot = add(market.total_collateral, c)?;
    let (d_debt, d_coll) = diamond_totals(&a.diamond, &market.key());
    let oc = origination_check(market, &px, &prices, c_new_tot, DiamondMarket::flex_part(c_new_tot, d_coll), n.ts)?;
    let max = max_principal(oc.ltv_eff_bps, c, oc.p_orig)?;
    require!(args.principal <= max, VouchError::BorrowLimit);

    // §3.7 caps
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let backing = backing_balance(&a.backing);
    // manipulation cap (H-2, docs/oracle-attack.md): Flex debt ≤ k·f_a·R_locked and the
    // market's Flex collateral spot value ≤ that / LTV0, so low-LTV loans cannot carry more
    // collateral. R_locked is taken at p_guard = min(p_mid, TWAP30, stable) on the pool's
    // constant product, so a pump cannot raise the cap (`Px::r_locked_guarded`). Diamond
    // debt and collateral are not liquidatable on price, so they count in the shared §3.7
    // caps only (SPEC §3.7). Pools with > 1% of their LP outstanding (fee recapture) take no
    // new borrows.
    require!(px.lp_outstanding_bps <= MAX_LP_OUTSTANDING_BPS, VouchError::LpNotLocked);
    let manip = manipulation_cap(px.r_locked_guarded(&prices)?, px.attack_fee_bps, prices.manip_k_bps)?;
    require!(
        collateral_within_manip_cap(DiamondMarket::flex_part(c_new_tot, d_coll), px.p_mid, tier_params(market.tier).ltv0_bps, manip)?,
        VouchError::ManipulationCap
    );
    let limits = Limits::load(&a.limits)?;
    let (shared_cap, _base) = market.effective_debt_cap(&limits, px.snap.r_real, n.ts, backing, pool.total_assets(), u64::MAX)?;
    let cap = shared_cap.min(manip);
    let p = args.principal;
    require!(add(market.total_debt, p)? <= shared_cap, VouchError::DebtCap);
    require!(add(DiamondMarket::flex_part(market.total_debt, d_debt), p)? <= cap, VouchError::DebtCap);
    // one loan per wallet per coin (LoanLock), so this is also the per-wallet share
    require!(p <= bps_floor(cap, limits.per_loan_cap_bps as u64)? && p <= cfg.max_loan, VouchError::LoanCap);
    // young coin (< 7 d since graduation at open): its write-offs hit the FreshBudget first.
    // While the coin is inside the admin's young gate, young debt after this loan must fit in
    // the spendable FreshBudget, so young-coin losses never reach insurance or LP equity; an
    // exhausted budget blocks new gated loans only
    let young = market.young_at(n.ts);
    let fresh = spendable(&a.fresh_budget)?;
    if limits.young_gated(market, n.ts) {
        require!(pool.young_fits(p, fresh)?, VouchError::FreshBudget);
    }
    let book_after = pool.total_principal + p as u128;
    let ins_bal = spendable(&a.insurance)? as u128;
    // insurance ≥ Limits.insurance_book_min_bps of the book it backs: all but the young debt the
    // FreshBudget covers. Under the full gate a young open has passed `young_fits`, so that is all
    // young debt; once young debt exceeds the budget (a narrowed gate, write-offs) the rest is
    // insured, whatever the gate is now (R10-L1)
    let young_after = pool.young_debt as u128 + if young { p as u128 } else { 0 };
    let insured_after = book_after.saturating_sub(young_after.min(fresh as u128));
    let book_cap = (cfg.max_book as u128).min(pool.tranches[JUNIOR].assets * BOOK_JUNIOR_MULT);
    require!(
        book_after <= book_cap && insured_after * limits.insurance_book_min_bps as u128 <= ins_bal * BPS as u128,
        VouchError::BookCap
    );
    // liquidity: queued withdrawals first (§5.4), utilization ≤ 85% after (§5.2)
    require!(p <= pool.free_liquidity()?, VouchError::QueuePriority);
    let u_after = pool.utilization_bps(book_after, pool.idle_lamports - p);
    require!(u_after <= pool.util_cap_bps as u64, VouchError::UtilizationTooHigh);
    require!(
        pool.tranches[JUNIOR].assets * BPS as u128 >= pool.junior_min_bps as u128 * book_after,
        VouchError::JuniorTooSmall
    );
    let base_apr = if market.tier == 0 { pool.rate.l1_base_bps } else { pool.rate.l2_base_bps };
    let rate_bps = base_apr + pool.rate_curve_bps(u_after) as u32;

    // fees
    let fee = bps_ceil(p, cfg.origination_bps as u64)?;
    let fee_ins = if (ins_bal as u64) < pool.insurance_target_lamports { bps_floor(fee, ORIGINATION_INSURANCE_BPS)? } else { 0 };
    let fee_tre = fee - fee_ins;
    // (reimbursement, relayer made whole): the relayer's rent outlay is repaid from the
    // principal up to RELAYER_REIMB_MAX
    let (reimb, relayer_whole) = if relayed {
        let rent = Rent::get()?;
        let mut spent = rent.minimum_balance(8 + Loan::INIT_SPACE) + rent.minimum_balance(8 + LoanLock::INIT_SPACE);
        if !vault_prefunded {
            spent += rent.minimum_balance(a.loan_vault.data_len());
        }
        if new_stats {
            spent += rent.minimum_balance(8 + Borrower::INIT_SPACE);
        }
        // ≤ 10% of the principal: a gasless 0.02 SOL loan must not hand half of itself to rent.
        // Made whole → the borrower gets the rent refund at close. Not made whole (R9-L1) → the
        // relayer keeps the refund at close, so it is reimbursed now only for the rent that
        // never comes back (a new Borrower stats account), within the same cap.
        let max = RELAYER_REIMB_MAX.min(bps_floor(p, RELAYER_REIMB_PRINCIPAL_BPS)?);
        if spent <= max {
            (spent, true)
        } else {
            let unrefunded = if new_stats { rent.minimum_balance(8 + Borrower::INIT_SPACE) } else { 0 };
            (unrefunded.min(max), false)
        }
    } else {
        (0, false)
    };
    let to_borrower = p.checked_sub(fee + reimb).ok_or(VouchError::PrincipalTooSmall)?;

    // disburse from the pool vault
    let pool_key = pool.key();
    let vb = [pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    let sys = a.system_program.to_account_info();
    let vault = a.pool_vault.to_account_info();
    sol_transfer(&sys, &vault, &a.borrower.to_account_info(), to_borrower, &[&vs])?;
    sol_transfer(&sys, &vault, &a.insurance.to_account_info(), fee_ins, &[&vs])?;
    sol_transfer(&sys, &vault, &a.treasury.to_account_info(), fee_tre, &[&vs])?;
    sol_transfer(&sys, &vault, &a.payer.to_account_info(), reimb, &[&vs])?;
    pool.idle_lamports = sub(pool.idle_lamports, p)?;
    pool.add_loan(p, rate_bps, n.ts)?;
    pool.track_young(young, 0, p)?;
    pool.largest_token_cap = pool.largest_token_cap.max(cap);
    pool.update_insurance_target();

    let market = &mut a.px.market;
    market.total_debt = add(market.total_debt, p)?;
    market.total_collateral = c_new_tot;
    market.debt_cap = cap;
    market.bump_growth_window(n.ts, p, cap, limits.growth_window_bps)?;
    market.open_loans += 1;
    market.note_exposure(n.ts);

    let loan = &mut a.loan;
    loan.borrower = a.borrower.key();
    loan.market = market.key();
    loan.mint = mint_key;
    loan.loan_id = args.loan_id;
    loan.tier = market.tier;
    loan.collateral = c;
    loan.principal = p;
    loan.rate_bps = rate_bps;
    loan.t0 = n.ts;
    loan.opened_at = n.ts;
    loan.term_end = n.ts + args.term_days as i64 * DAY;
    loan.status = LoanStatus::Active;
    loan.breach_kind = BreachKind::None;
    loan.penalty_bps = a.config.penalty_bps;
    loan.vault = a.loan_vault.key();
    // L-2: a relayer made whole for the rent out of the borrower's principal has been paid;
    // the rent refunded at close then belongs to the borrower. A clamped reimbursement leaves
    // the refund with the relayer, who paid the rest.
    loan.rent_payer = if relayer_whole { a.borrower.key() } else { a.payer.key() };
    loan.bump = ctx.bumps.loan;
    if let Some(pr) = args.protection {
        // band: live spot, the prior-slot raw price (fresh, checked above) and the stable price
        let last = prices.last_prior.map_or(0, |(_, p)| p);
        validate_protection(&pr, market, None, || trigger_band(&[px.p_mid, last, prices.p_stable]))?;
        loan.protection = Protection { adl: pr.adl, tp: pr.tp, sl: pr.sl };
    }
    a.loan_lock.loan = loan_key;
    a.loan_lock.bump = ctx.bumps.loan_lock;
    a.borrower_stats.loans_opened += 1;

    check_vault(pool, &a.pool_vault)?;
    let v_orig = to_u64(mul_div_floor(c as u128, oc.p_orig, Q64)?)?;
    emit!(LoanOpened {
        slot: n.slot,
        ts: n.ts,
        loan: loan_key,
        borrower: loan.borrower,
        mint: mint_key,
        collateral_tokens: c,
        principal: p,
        rate_bps,
        term_end: loan.term_end,
        p_orig_q64: oc.p_orig,
        ltv_bps: ltv_ceil(p, v_orig),
        origination_fee: fee,
        relayer_reimb: reimb
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct AddCollateral<'info> {
    pub borrower: Signer<'info>,
    /// market, oracle (stored TWAP30 and k only) and the pool read set (F-1 bound)
    pub px: PriceAccounts<'info>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is excluded from the
    /// F-1 bound, which protects the Flex liquidation window
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    #[account(mut, has_one = borrower, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: borrower token account (checked in code)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    #[account(address = px.market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
}

/// Never paused, no fresh observation needed (§6.2). Collateral cap still applies
/// (κ griefing), and so does the manipulation collateral bound (F-1): while the
/// market's collateral exceeds k·f_a·R_ref/LTV0 at the anchor price, collateral may
/// only be added to a loan that still needs it, i.e. whose post-add LTV on the spot
/// exit value (what liquidations see) is at least the tier LTV0. A rescue is always
/// allowed; topping up a tiny loan with a window's worth of tokens is not.
/// Refused once the loan is in `Auction` (R7-H1): nothing takes a loan out of the
/// auction except repaying it or selling the lot, so a top-up cannot rescue it; it would
/// only add tokens the auction's lot accounting has to chase. Repay is the cure there.
pub fn handle_add_collateral(ctx: Context<AddCollateral>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    require!(a.loan.status != LoanStatus::Auction, VouchError::BadLoanStatus);
    require!(amount > 0, VouchError::ZeroAmount);
    let px = a.px.px()?;
    // stored anchor only (no observation; before migrate_oracle: spot and default k)
    let (twap30, k) = if a.px.oracle.as_ref().data_len() >= ORACLE_LEN {
        let o = a.px.oracle.load()?;
        (o.twap(TWAP30_S, n.slot), o.manip_k_bps.min(MAX_MANIP_K_BPS))
    } else {
        (None, DEFAULT_MANIP_K_BPS)
    };
    let m = &mut a.px.market;
    check_token_account(&a.borrower_token, &a.borrower.key(), &m.mint, &m.mint_owner)?;
    let before = token_amount(&a.loan_vault)?;
    token_transfer(&a.token_program.to_account_info(), &a.borrower_token, &a.px.mint, &a.loan_vault, &a.borrower.to_account_info(), amount, m.decimals, &[])?;
    let c = token_amount(&a.loan_vault)? - before;
    require!(c > 0, VouchError::NoCollateral);
    let new_tot = add(m.total_collateral, c)?;
    require!((new_tot as u128) * BPS as u128 <= (px.snap.base as u128) * COLLATERAL_CAP_T_BPS as u128, VouchError::CollateralCap);
    let p_ref = twap30.unwrap_or(px.p_mid).max(px.p_mid);
    let ltv0 = tier_params(m.tier).ltv0_bps;
    let limit = sale_window_limit(px.r_locked_at(p_ref)?, px.attack_fee_bps, k.max(DEFAULT_MANIP_K_BPS), ltv0)?;
    let loan_c = add(a.loan.collateral, c)?;
    let flex_tot = DiamondMarket::flex_part(new_tot, diamond_totals(&a.diamond, &m.key()).1);
    let needed = ltv_ceil(a.loan.owed(n.ts)?.debt(), loan_value(&px.snap, loan_c, flex_tot)?) >= ltv0 as u64;
    require!(needed || anchor_value(flex_tot, px.p_mid, p_ref)? <= limit, VouchError::ManipulationCap);
    m.total_collateral = new_tot;
    a.loan.collateral = loan_c;
    emit!(CollateralAdded { slot: n.slot, ts: n.ts, loan: a.loan.key(), tokens: c, new_collateral: a.loan.collateral });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct Repay<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, has_one = market)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    pub system_program: Program<'info, System>,
}

/// Anyone may repay. Never paused, never reads the oracle (§6.2, invariant 5).
pub fn handle_repay(ctx: Context<Repay>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    require!(amount > 0, VouchError::ZeroAmount);
    a.pool.accrue(n.ts)?;
    let out = apply_payment(&mut a.pool, &mut a.market, &mut a.loan, amount, n.ts)?;
    let sys = a.system_program.to_account_info();
    let payer = a.payer.to_account_info();
    sol_transfer(&sys, &payer, &a.pool_vault.to_account_info(), out.paid - out.to_insurance - out.to_treasury, &[])?;
    sol_transfer(&sys, &payer, &a.insurance.to_account_info(), out.to_insurance, &[])?;
    pay_treasury_share(&sys, &payer, &a.treasury.to_account_info(), &a.backing.to_account_info(), &a.market, out.to_treasury, &[])?;
    let s = &mut a.borrower_stats;
    s.repaid_principal_lamports = s.repaid_principal_lamports.saturating_add(out.principal_paid);
    let days = ((n.ts - a.loan.opened_at).max(0) as u128) / DAY as u128;
    s.repaid_lamport_days = s.repaid_lamport_days.saturating_add(out.principal_paid as u128 * days.max(1));
    if a.loan.status == LoanStatus::Repaid {
        s.loans_repaid += 1;
    }
    a.market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(Repaid {
        slot: n.slot,
        ts: n.ts,
        loan: a.loan.key(),
        payer: a.payer.key(),
        lamports: out.paid,
        interest_paid: out.interest_paid,
        principal_paid: out.principal_paid,
        new_debt: out.new_principal
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct CloseLoan<'info> {
    /// anyone (L-8: a settled loan must not keep its market from being reclaimed); tokens go
    /// to the borrower's own token account and rent to whoever paid it at open
    pub closer: Signer<'info>,
    /// CHECK: the loan's borrower (has_one below)
    pub borrower: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, close = rent_payer, has_one = borrower, has_one = market, has_one = rent_payer)]
    pub loan: Box<Account<'info, Loan>>,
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
    /// CHECK: borrower token account
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    /// CHECK: mint
    #[account(address = market.mint)]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: receives rent (whoever paid it at open)
    #[account(mut)]
    pub rent_payer: UncheckedAccount<'info>,
    #[account(address = market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
}

/// Never paused, permissionless (L-8). Returns all collateral to the borrower and refunds
/// rent to the rent payer (§6.5). `market.open_loans` counts unclosed loans, so a market
/// cannot be reclaimed while any loan account still holds rent (L-8).
pub fn handle_close_loan(ctx: Context<CloseLoan>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(
        matches!(a.loan.status, LoanStatus::Repaid | LoanStatus::BadDebt),
        VouchError::DebtOutstanding
    );
    check_token_account(&a.borrower_token, &a.borrower.key(), &a.market.mint, &a.market.mint_owner)?;
    // R3-2: a third party closing the loan must pay the borrower's canonical ATA, not any
    // borrower-owned account it picks
    if a.closer.key() != a.borrower.key() {
        let want = crate::pump::ata(&a.borrower.key(), &a.market.mint, &a.market.mint_owner);
        require_keys_eq!(a.borrower_token.key(), want, VouchError::BadAddress);
    }
    let tokens = token_amount(&a.loan_vault)?;
    let loan = &a.loan;
    let seeds: &[&[u8]] = loan_seeds!(loan);
    let loan_ai = a.loan.to_account_info();
    token_transfer(&a.token_program.to_account_info(), &a.loan_vault, &a.mint, &a.borrower_token, &loan_ai, tokens, a.market.decimals, &[seeds])?;
    token_close(&a.token_program.to_account_info(), &a.loan_vault, &a.rent_payer, &loan_ai, &[seeds])?;
    let m = &mut a.market;
    m.total_collateral = m.total_collateral.saturating_sub(a.loan.collateral);
    m.open_loans = m.open_loans.saturating_sub(1);
    m.note_exposure(n.ts);
    a.loan.collateral = 0;
    a.loan.status = LoanStatus::Closed;
    emit!(LoanClosed { slot: n.slot, ts: n.ts, loan: a.loan.key(), tokens_returned: tokens });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct WithdrawCollateral<'info> {
    pub borrower: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    pub px: PriceAccounts<'info>,
    #[account(mut, has_one = borrower, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex P_orig
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: borrower token account
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    #[account(address = px.market.mint_owner)]
    pub token_program: Interface<'info, TokenInterface>,
}

pub fn handle_withdraw_collateral(ctx: Context<WithdrawCollateral>, amount: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_BORROW, n.ts)?;
    require!(matches!(a.loan.status, LoanStatus::Active | LoanStatus::Grace), VouchError::BadLoanStatus);
    require!(a.loan.breach_since == 0, VouchError::BadLoanStatus);
    require!(amount > 0 && amount <= a.loan.collateral, VouchError::ZeroAmount);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let m = &a.px.market;
    check_token_account(&a.borrower_token, &a.borrower.key(), &m.mint, &m.mint_owner)?;
    a.pool.accrue(n.ts)?;
    let debt = a.loan.owed(n.ts)?.debt();
    let c_after = a.loan.collateral - amount;
    let c_tot = m.total_collateral;
    let c_flex = DiamondMarket::flex_part(c_tot, diamond_totals(&a.diamond, &m.key()).1);
    let oc = origination_check(m, &px, &prices, c_tot, c_flex, n.ts)?;
    if debt > 0 {
        let max = max_principal(oc.ltv_eff_bps, c_after, oc.p_orig)?;
        require!(debt <= max, VouchError::BorrowLimit);
    }
    let loan = &a.loan;
    let seeds: &[&[u8]] = loan_seeds!(loan);
    token_transfer(&a.token_program.to_account_info(), &a.loan_vault, &a.px.mint, &a.borrower_token, &a.loan.to_account_info(), amount, m.decimals, &[seeds])?;
    a.loan.collateral = c_after;
    let m = &mut a.px.market;
    m.total_collateral -= amount;
    emit!(CollateralWithdrawn { slot: n.slot, ts: n.ts, loan: a.loan.key(), tokens: amount, new_collateral: c_after, new_debt: debt });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct ExtendLoan<'info> {
    pub borrower: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    pub px: PriceAccounts<'info>,
    #[account(mut, has_one = borrower, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex P_orig
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// FreshBudget (young-coin loans): read for the young-debt gate (R9-L2)
    #[account(seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    /// CHECK: the Limits PDA (may not exist yet: launch defaults, `Limits::load`). Last, so clients
    /// built for the earlier layout only append it.
    #[account(seeds = [SEED_LIMITS], bump)]
    pub limits: UncheckedAccount<'info>,
}

/// Re-underwritten extension (fixes M-01): LTV ≤ LTV0 at P_orig, new rate at
/// the current utilization, no fee, not later than 12 h into grace. A gated young-coin loan's
/// capitalised interest may not push the young book past the FreshBudget (R9-L2); once other
/// young debt already exceeds it (a narrowed gate, write-offs), extending is not refused for that
/// (R10-L1: the excess is insured at the next open). Repaying is always open.
pub fn handle_extend_loan(ctx: Context<ExtendLoan>, term_days: u16) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_BORROW, n.ts)?;
    require!(!a.config.wind_down, VouchError::WindDown);
    require!(matches!(a.loan.status, LoanStatus::Active | LoanStatus::Grace), VouchError::BadLoanStatus);
    require!(a.loan.breach_since == 0, VouchError::BadLoanStatus);
    require!(n.ts <= a.loan.term_end + EXTEND_GRACE_LIMIT_S, VouchError::BadLoanStatus);
    require!(a.px.market.term_allowed(term_days), VouchError::BadTerm);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    a.pool.accrue(n.ts)?;
    let c_tot = a.px.market.total_collateral;
    let c_flex = DiamondMarket::flex_part(c_tot, diamond_totals(&a.diamond, &a.px.market.key()).1);
    let oc = origination_check(&a.px.market, &px, &prices, c_tot, c_flex, n.ts)?;
    // capitalise interest (re-anchor), then reprice
    let young_before = a.pool.young_debt;
    apply_payment(&mut a.pool, &mut a.px.market, &mut a.loan, 0, n.ts)?;
    let debt = a.loan.principal;
    let max = max_principal(oc.ltv_eff_bps, a.loan.collateral, oc.p_orig)?;
    require!(debt <= max, VouchError::BorrowLimit);
    if Limits::load(&a.limits)?.young_gated(&a.px.market, a.loan.opened_at) {
        let fresh = spendable(&a.fresh_budget)?;
        require!(a.pool.young_debt <= fresh || young_before > fresh, VouchError::FreshBudget);
    }
    let pool = &mut a.pool;
    let u = pool.utilization_bps(pool.total_principal, pool.idle_lamports);
    let base = if a.px.market.tier == 0 { pool.rate.l1_base_bps } else { pool.rate.l2_base_bps };
    let new_rate = base + pool.rate_curve_bps(u) as u32;
    pool.remove_loan(debt, a.loan.rate_bps, n.ts)?;
    pool.add_loan(debt, new_rate, n.ts)?;
    let loan = &mut a.loan;
    loan.rate_bps = new_rate;
    loan.term_end = n.ts + term_days as i64 * DAY;
    loan.status = LoanStatus::Active;
    emit!(Extended { slot: n.slot, ts: n.ts, loan: loan.key(), new_debt: debt, new_rate_bps: new_rate, new_term_end: loan.term_end });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct SetProtection<'info> {
    pub borrower: Signer<'info>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, has_one = borrower, has_one = market)]
    pub loan: Box<Account<'info, Loan>>,
    /// read only: the current-price band for the TP/SL bounds (H-1)
    #[account(seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: AccountLoader<'info, Oracle>,
}

pub fn handle_set_protection(ctx: Context<SetProtection>, rules: ProtectionArgs) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    let oracle = &a.oracle;
    // band: the prior-slot raw price (≤ MAX_OBS_AGE_S old) and the stable price. No pool
    // read here: a same-slot spot is the one price a bundle could set.
    validate_protection(&rules, &a.market, Some(&a.loan.protection), || {
        require!(oracle.as_ref().data_len() >= ORACLE_LEN, VouchError::OracleNotMigrated);
        let o = oracle.load()?;
        let (ts, p) = o.last_prior(n.slot).ok_or(VouchError::StaleOracle)?;
        require!(n.ts - ts <= MAX_OBS_AGE_S, VouchError::StaleOracle);
        trigger_band(&[p, o.p_stable()])
    })?;
    let l = &mut a.loan;
    l.protection = Protection { adl: rules.adl, tp: rules.tp, sl: rules.sl };
    emit!(ProtectionSet {
        slot: n.slot,
        ts: n.ts,
        loan: l.key(),
        adl_armed: rules.adl.armed,
        adl_trigger_bps: rules.adl.trigger_bps,
        adl_target_bps: rules.adl.target_bps,
        tp_armed: rules.tp.armed,
        tp_trigger_q64: rules.tp.trigger_q64,
        sl_armed: rules.sl.armed,
        sl_trigger_q64: rules.sl.trigger_q64
    });
    Ok(())
}
