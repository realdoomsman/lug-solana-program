//! flag_liquidatable, liquidate, start_auction, bid_auction,
//! execute_protection, repay_with_collateral, settle_bad_debt (§4.5, §6.7–§6.10).
use crate::constants::*;
use crate::cpi::*;
use crate::error::VouchError;
use crate::events::*;
use crate::instructions::loans::{check_token_account, diamond_totals, load_backing, pay_treasury_share, pool_vault_seeds, store_backing};
use crate::io::*;
use crate::ledger::*;
use crate::loan_seeds;
use crate::math::*;
use crate::pump::*;
use crate::risk::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;
use anchor_spl::token_interface::TokenInterface;

/// Health at the current pool state (§4.5).
pub struct Health {
    pub debt: u64,
    pub value: u64,
    pub ltv_spot: u64,
    pub ltv_last: u64,
    pub ltv_conf: u64,
}

/// Flex part of a market's collateral, the exit every Flex valuation prices (DIA-4): Diamond
/// collateral is never sold with a Flex loan's (its default slices are braked and capped at a
/// window share), so counting it would let a large Diamond loan push healthy Flex loans
/// over LT with no price move.
pub fn flex_collateral(market: &Account<Market>, diamond: &AccountInfo) -> u64 {
    DiamondMarket::flex_part(market.total_collateral, diamond_totals(diamond, &market.key()).1)
}

/// `c_tot`: the Flex collateral the loan's value is priced against (`flex_collateral`).
pub fn health(loan: &Loan, px: &Px, prices: &Prices, now: i64, c_tot: u64) -> Result<Health> {
    let debt = loan.owed(now)?.debt();
    let value = loan_value(&px.snap, loan.collateral, c_tot)?;
    let ltv_spot = ltv_ceil(debt, value);
    let ltv_last = match prices.p_confirm {
        Some(p) => ltv_ceil(debt, value_at(value, p, px.p_mid)?),
        None => 0,
    };
    let ltv_conf = match prices.twap_conf {
        Some(p) => ltv_ceil(debt, value_at(value, p, px.p_mid)?),
        None => 0,
    };
    Ok(Health { debt, value, ltv_spot, ltv_last, ltv_conf })
}

/// R7-M1: a breach clears only when the loan is healthy on prior-slot prices too: the lower
/// of the two newest confirmation samples, and TWAP_2m when the ring has one.
fn cured_on_prior_prices(h: &Health, px: &Px, prices: &Prices, lt: u64) -> Result<bool> {
    let Some(p) = prices.p_cure else { return Ok(false) };
    if ltv_ceil(h.debt, value_at(h.value, p, px.p_mid)?) >= lt {
        return Ok(false);
    }
    Ok(prices.twap_conf.is_none() || h.ltv_conf < lt)
}

fn mark_grace(loan: &mut Loan, now: i64) {
    if loan.status == LoanStatus::Active && now >= loan.term_end {
        loan.status = LoanStatus::Grace;
    }
}

/// Dislocation budget (docs/oracle-attack.md): every pool sale books its estimated
/// attacker gain against the clamped TWAP30 anchor; TWAP-confirmed sales (`gated`:
/// SOFT-2, ADL, SL) are refused once the window's gain would exceed κ × the cost
/// of the dump that produced the dislocation.
pub(crate) fn charge_dislocation(oracle: &AccountLoader<Oracle>, px: &Px, prices: &Prices, expected: u64, now: i64, gated: bool) -> Result<()> {
    let anchor = prices.twap30.unwrap_or(px.p_mid);
    let gain = dislocation_gain(expected, px.p_mid, anchor)?;
    let qe_locked = mul_div_floor(px.snap.qe, (BPS - px.lp_outstanding_bps) as u128, BPS as u128)?;
    let limit = if gated { Some(dislocation_budget(qe_locked, px.attack_fee_bps, px.p_mid, anchor)?) } else { None };
    oracle.load_mut()?.charge_dislocation(now, gain, limit)
}

/// Forced sale classes charged to the market's sale window (H-2, F-1). Voluntary
/// sales (repay_with_collateral, take-profit) never touch it: an attacker cannot
/// trigger them into a dump, so they cannot hand anyone a manipulation gain, and
/// they must not be able to fill the window that liquidations need.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForcedSale {
    /// keeper liquidation or auction fill: sells up to the room left
    Liquidation,
    /// ADL/SL: fires whole, and only inside PROTECTION_SALE_SHARE_BPS of the window
    Protection,
    /// Diamond default slice or Diamond auction fill: sells up to the room left inside
    /// DIAMOND_SALE_SHARE_BPS of the window, so Flex liquidations always keep the rest
    Diamond,
}

/// Sale-time manipulation cap (H-2): every forced sale books the anchor value of what
/// it sells against the market's window.
/// The window never narrows below the default k (N-1: a lowered k only tightens
/// borrowing, it cannot freeze sales) and divides by the tier's LTV0, which no role
/// can lower while loans are open (N-2), not the attestor-tightenable market LTV0.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sale_cap(
    oracle: &AccountLoader<Oracle>,
    px: &Px,
    prices: &Prices,
    tier: u8,
    tokens: u64,
    now: i64,
    class: ForcedSale,
) -> Result<u64> {
    // the anchor max(p_mid, TWAP30) and the reserve priced at it, from `io::observe`
    let p_ref = prices.p_ref;
    let k_sale = prices.manip_k_bps.max(DEFAULT_MANIP_K_BPS);
    let ltv0 = tier_params(tier).ltv0_bps;
    let limit = sale_window_limit(px.r_locked_of(prices.r_ref)?, px.attack_fee_bps, k_sale, ltv0)?;
    let mut o = oracle.load_mut()?;
    let (tokens, limit) = match class {
        ForcedSale::Liquidation => {
            // a window down to its last 1% waits for the next one instead of selling dust
            let room = o.sale_room(now, limit);
            require!(room * 100 >= limit, VouchError::SaleCap);
            (tokens.min(tokens_for_anchor_value(room, px.p_mid, p_ref)?), limit)
        }
        // protection rules can use at most this share; the rest stays for liquidations
        ForcedSale::Protection => (tokens, bps_floor(limit, PROTECTION_SALE_SHARE_BPS)?),
        ForcedSale::Diamond => {
            let share = bps_floor(limit, DIAMOND_SALE_SHARE_BPS)?;
            let room = o.sale_room(now, share);
            require!(room > 0 && room * 100 >= share, VouchError::SaleCap);
            (tokens.min(tokens_for_anchor_value(room, px.p_mid, p_ref)?), share)
        }
    };
    require!(tokens > 0, VouchError::SaleCap);
    o.charge_sale(now, anchor_value(tokens, px.p_mid, p_ref)?, limit)?;
    Ok(tokens)
}

/// min_out of a keeper sale (offchain-review-4 R4-1, internal reviews 6/6b): the highest of
/// - the snapshot quote less `slip_bps` (the in-transaction pool and the sale's own slip, as
///   before: the liquidation ladder, 3% for protection and Diamond slices);
/// - the oracle floor: `tokens` quoted on the pool moved back to the anchor price, less
///   min(`slip_bps`, `ORACLE_FLOOR_SLIP_MAX_BPS`) (`risk::oracle_min_out`). The anchor is
///   `Prices::p_sale_anchor` (`Oracle::sale_anchor`): the median of the three newest
///   earlier-slot confirmation samples, newest ≤ 15 s and all ≤ 30 s old. A same-slot
///   front-run cannot touch it, one dumped or pumped sample cannot move it (R6-M1/L1). No
///   anchor: `StaleOracle`. The capped slip keeps the 25% ladder off this term (R6-L2);
/// - ⌈tokens · `min_px_q64` / 2⁶⁴⌉: the keeper's lowest acceptable average fill, lamports per
///   base unit (q64.64) from its pre-send quote; 0 = none. A price, not a lamport total: a
///   front-run makes HARD/expiry sales sell *more* tokens for the same lamports.
///
/// `confirmed_debt` (R9-M1, K-22): HARD and Expiry sales whose loan is past LT_full on the
/// prior-slot confirmation pair (`Health::ltv_last`) pass `Some(debt)`: their oracle term is
/// capped at the debt, and when the newest earlier-slot sample (`Prices::p_sale_newest`)
/// already prices the sale below the debt, at that quote less SLIDE_FLOOR_SLACK_BPS (25%). A
/// sale lands at the real pool price in a fast slide, also once the pool no longer pays the
/// debt, instead of reverting until the slide stops (K-22: 1.2–2.1 SOL bad debt per loan at
/// 3 %/s). The branch is decided on a prior-slot sample: a same-slot dump keeps the floor at
/// min(anchor term, debt), and a keeper passing `min_px_q64` = 0 cannot sell below either
/// bound. Every other sale passes `None`: a breach that is HARD on the in-transaction spot only
/// (a same-slot dump past LT_full of a SOFT breach, or of a healthy expired loan), SOFT,
/// protection and Diamond sales keep the full floor.
///
/// Residual (R6b-L1): two attacker dump-crank bundles among the three newest samples (slot
/// order won, or a keeper crank dropped by the 2 s spacing) make the median dumped; with
/// `min_px_q64 = 0` the floor is then the live quote less 6%. Unprofitable at the default k;
/// k is bounded by MAX_MANIP_K_BPS (0.8). Keepers always pass `min_px_q64`. Cadence (3
/// samples ≥ 2 s apart, then sell) and the fast-cascade trade-off for SOFT, protection and
/// Diamond sales (a fall faster than 6% per 2–4 s anchor lag fails with `Slippage` until it
/// slows or the auction opens at 60 s): `docs/oracle-attack.md` §7.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sale_min_out(px: &Px, prices: &Prices, tokens: u64, expected: u64, slip_bps: u64, min_px_q64: u128, confirmed_debt: Option<u64>) -> Result<u64> {
    let p_ref = prices.p_sale_anchor.ok_or(VouchError::StaleOracle)?;
    let mut oracle_floor = oracle_min_out(&px.snap, px.p_mid, p_ref, tokens, slip_bps.min(ORACLE_FLOOR_SLIP_MAX_BPS))?;
    if let Some(debt) = confirmed_debt {
        oracle_floor = oracle_floor.min(debt);
        let at_newest = oracle_min_out(&px.snap, px.p_mid, prices.p_sale_newest.ok_or(VouchError::StaleOracle)?, tokens, 0)?;
        if at_newest < debt {
            oracle_floor = oracle_floor.min(bps_floor(at_newest, BPS - SLIDE_FLOOR_SLACK_BPS)?);
        }
    }
    let keeper_floor = to_u64(mul_div_ceil(tokens as u128, min_px_q64, Q64)?)?;
    Ok(bps_floor(expected, BPS - slip_bps)?.max(oracle_floor).max(keeper_floor))
}

/// The §6.7 sale sequence. Returns proceeds (lamports now in the pool vault,
/// not yet booked to `idle`). Pre-existing seller balances (donations) are
/// tolerated: proceeds are measured as deltas so dust cannot brick a sale.
#[allow(clippy::too_many_arguments)]
pub fn execute_sale<'info>(
    sale: &SaleAccounts<'info>,
    loan_ai: &AccountInfo<'info>,
    loan_seeds: &[&[u8]],
    loan_vault: &AccountInfo<'info>,
    pool_vault: &AccountInfo<'info>,
    vault_seeds: &[&[u8]],
    tokens: u64,
    min_out: u64,
) -> Result<u64> {
    let m = &sale.market;
    let mkey = m.key();
    let seller_seeds: &[&[u8]] = &[SEED_SELLER, mkey.as_ref(), &[m.seller_bump]];
    let pre_base = token_amount(&sale.seller_base_ata)?;
    let pre_quote = token_amount(&sale.seller_wsol_ata)?;
    token_transfer(
        &sale.base_token_program.to_account_info(),
        loan_vault,
        &sale.mint,
        &sale.seller_base_ata,
        loan_ai,
        tokens,
        m.decimals,
        &[loan_seeds],
    )?;
    amm_sell_v2(
        &SellV2Accounts {
            pool: &sale.amm_pool,
            user: &sale.seller,
            global_config: &sale.amm_global,
            base_mint: &sale.mint,
            quote_mint: &sale.wsol_mint,
            user_base: &sale.seller_base_ata,
            user_quote: &sale.seller_wsol_ata,
            pool_base: &sale.pool_base_vault,
            pool_quote: &sale.pool_quote_vault,
            base_token_program: &sale.base_token_program.to_account_info(),
            quote_token_program: &sale.quote_token_program.to_account_info(),
            system_program: &sale.system_program.to_account_info(),
            uva: &sale.seller_uva,
            fee_config: &sale.amm_fee_config,
            buyback_recipient: &sale.buyback_recipient_ata,
            event_authority: &sale.amm_event_authority,
            program: &sale.amm_program,
        },
        tokens,
        min_out,
        &[seller_seeds],
    )?;
    require!(token_amount(&sale.seller_base_ata)? == pre_base, VouchError::SellerDirty);
    let proceeds = token_amount(&sale.seller_wsol_ata)?.checked_sub(pre_quote).ok_or(VouchError::SellerDirty)?;
    require!(proceeds >= min_out, VouchError::Slippage);
    // unwrap into the pool vault, then re-create the WSOL ATA paid by the vault (net 0)
    token_close(&sale.quote_token_program.to_account_info(), &sale.seller_wsol_ata, pool_vault, &sale.seller, &[seller_seeds])?;
    create_ata(
        &sale.associated_token_program.to_account_info(),
        pool_vault,
        &sale.seller_wsol_ata,
        &sale.seller,
        &sale.wsol_mint,
        &sale.system_program.to_account_info(),
        &sale.quote_token_program.to_account_info(),
        &[vault_seeds],
    )?;
    Ok(proceeds)
}

// =====================================================================================
#[derive(Accounts)]
pub struct FlagLiquidatable<'info> {
    pub px: PriceAccounts<'info>,
    #[account(mut, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex health
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
}

/// Anyone. Writes Oracle.last in this slot and records/clears the breach (§6.8 step 2).
/// Recording a breach needs only the spot: every sale re-checks it on prior-slot prices.
/// Clearing one (R7-M1) also needs the loan healthy on the two newest earlier-slot
/// confirmation samples (`Prices::p_cure`, the lower of the pair) and on TWAP_2m when the
/// ring has one, so a same-transaction pump cannot reset the breach clock, `liq_rounds` or
/// the auction timer. Without both samples the breach stays. A top-up (then a flag), full
/// repayment and a keeper sale's post-trade check (real post-sale pool) still cure.
pub fn handle_flag_liquidatable(ctx: Context<FlagLiquidatable>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let h = health(&a.loan, &px, &prices, n.ts, flex_collateral(&a.px.market, &a.diamond))?;
    let m = &a.px.market;
    let loan = &mut a.loan;
    mark_grace(loan, n.ts);
    let lt = m.lt_bps as u64;
    let kind = if loan.expired(n.ts) {
        BreachKind::Expiry
    } else if h.ltv_spot >= m.lt_full_bps as u64 {
        BreachKind::Hard
    } else if h.ltv_spot >= lt {
        BreachKind::Soft
    } else {
        BreachKind::None
    };
    if kind == BreachKind::None {
        if cured_on_prior_prices(&h, &px, &prices, lt)? {
            loan.clear_breach();
        }
    } else {
        if loan.breach_since == 0 {
            loan.breach_since = n.ts;
            loan.breach_slot = n.slot;
        }
        loan.breach_kind = kind;
        if loan.status != LoanStatus::Auction {
            loan.status = LoanStatus::Liquidating;
        }
    }
    emit!(Flagged {
        slot: n.slot,
        ts: n.ts,
        loan: loan.key(),
        kind: loan.breach_kind as u8,
        ltv_spot_bps: h.ltv_spot,
        ltv_conf_bps: h.ltv_conf
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct Liquidate<'info> {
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
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, sale.market.mint.as_ref()], bump = sale.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub sale: SaleAccounts<'info>,
    #[account(mut, constraint = loan.market == sale.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex health
    #[account(seeds = [SEED_DIAMOND, sale.market.key().as_ref()], bump = sale.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: receives surplus SOL (H-02: proceeds only to program vaults and the borrower)
    #[account(mut, address = loan.borrower)]
    pub borrower: UncheckedAccount<'info>,
    /// CHECK: borrower's token account for returning collateral (checked in code)
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    /// FreshBudget: first loss of a young-coin loan's write-off
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiqKind {
    Soft1 = 1,
    Soft2 = 2,
    Hard = 3,
    Expiry = 4,
}

/// Pay a distribution out of the pool vault.
#[allow(clippy::too_many_arguments)]
fn pay_distribution<'info>(
    d: &Distribution,
    sys: &AccountInfo<'info>,
    vault: &AccountInfo<'info>,
    vs: &[&[u8]],
    keeper: Option<&AccountInfo<'info>>,
    insurance: &AccountInfo<'info>,
    treasury: &AccountInfo<'info>,
    backing: &AccountInfo<'info>,
    borrower: &AccountInfo<'info>,
    market: &Market,
) -> Result<()> {
    if let Some(k) = keeper {
        sol_transfer(sys, vault, k, d.keeper_fee, &[vs])?;
    }
    sol_transfer(sys, vault, insurance, d.insurance_out(), &[vs])?;
    sol_transfer(sys, vault, treasury, d.treasury_fee, &[vs])?;
    pay_treasury_share(sys, vault, treasury, backing, market, d.payment.to_treasury, &[vs])?;
    sol_transfer(sys, vault, borrower, d.surplus, &[vs])?;
    Ok(())
}

/// After debt reaches 0, return the remaining collateral to the borrower.
fn return_collateral<'info>(
    loan: &mut Loan,
    loan_ai: &AccountInfo<'info>,
    market: &mut Market,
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
    let seeds: &[&[u8]] = loan_seeds!(loan);
    token_transfer(token_program, vault, mint, to, loan_ai, rest, market.decimals, &[seeds])?;
    loan.collateral = 0;
    market.total_collateral = market.total_collateral.saturating_sub(rest);
    Ok(rest)
}

/// Keeper liquidation through a direct `sell_v2` CPI (§6.8 step 3–4).
pub fn handle_liquidate(ctx: Context<Liquidate>, min_px_q64: u128) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(a.config.is_keeper(&a.keeper.key()), VouchError::Unauthorized);
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    a.loan.require_open()?;
    require!(a.loan.status != LoanStatus::Auction, VouchError::BadLoanStatus);
    require!(a.loan.breach_since > 0, VouchError::Healthy);
    require!(a.loan.breach_slot < n.slot, VouchError::SameSlot);
    a.sale.validate_venue()?;
    let px = a.sale.px()?;
    let prices = a.sale.observe(&px)?;
    a.pool.accrue(n.ts)?;
    let h = health(&a.loan, &px, &prices, n.ts, flex_collateral(&a.sale.market, &a.diamond))?;
    let m = &a.sale.market;
    let loan = &a.loan;
    let (lt, lt_full) = (m.lt_bps as u64, m.lt_full_bps as u64);
    let pi = loan.penalty_bps as u64;
    let c = loan.collateral;
    let full_need = to_u64(mul_div_ceil(h.debt as u128, (BPS + pi) as u128, BPS as u128)?)?;
    let (kind, tokens) = if loan.expired(n.ts) {
        (LiqKind::Expiry, size_sale(&px.snap, full_need, c)?)
    } else if h.ltv_spot >= lt_full {
        require!(h.ltv_last >= lt, VouchError::NotConfirmed);
        (LiqKind::Hard, size_sale(&px.snap, full_need, c)?)
    } else if h.ltv_spot >= lt {
        let need = p_needed(h.debt, h.value, m.ltv0_bps as u64, pi)?;
        if loan.liq_rounds == 0 {
            require!(h.ltv_last >= lt, VouchError::NotConfirmed);
            (LiqKind::Soft1, size_sale(&px.snap, need, c)?.min(bps_floor(c, SOFT1_CLOSE_BPS)?))
        } else {
            require!(h.ltv_conf >= lt, VouchError::NotConfirmed);
            require!(n.slot >= loan.last_liq_slot + SOFT_ROUND_SPACING_SLOTS, VouchError::SameSlot);
            (LiqKind::Soft2, size_sale(&px.snap, need, c)?.min(bps_floor(c, SOFT2_CLOSE_BPS)?))
        }
    } else {
        return err!(VouchError::Healthy);
    };
    require!(tokens > 0, VouchError::NotSellable);
    // H-2: what does not fit in this window waits for the next one (or the auction)
    let tokens = sale_cap(&a.sale.oracle, &px, &prices, m.tier, tokens, n.ts, ForcedSale::Liquidation)?;
    let expected = px.snap.quote_sell(tokens)?;
    let slip = slip_bps(n.ts - loan.breach_since);
    // R9-M1/K-22: HARD/Expiry sales sell the whole debt × (1 + π); their oracle term is capped
    // at the debt (and, once the newest prior-slot sample prices the sale below the debt, at
    // that quote − 25%) so the sale lands during a fast slide, but only when the
    // breach is past LT_full on the prior-slot confirmation pair too. Classified on spot
    // alone, a same-slot dump could turn a confirmed SOFT breach (LT < LT_full) into a HARD
    // sale of the whole position at the dumped price; a healthy expired loan is not urgent
    // either, so both keep the full floor.
    let confirmed = matches!(kind, LiqKind::Hard | LiqKind::Expiry) && h.ltv_last >= lt_full;
    let min_out = sale_min_out(&px, &prices, tokens, expected, slip, min_px_q64, confirmed.then_some(h.debt))?;
    charge_dislocation(&a.sale.oracle, &px, &prices, expected, n.ts, kind == LiqKind::Soft2)?;

    let pool_key = a.pool.key();
    let vb = [a.pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    let loan_ai = a.loan.to_account_info();
    let seeds: &[&[u8]] = loan_seeds!(loan);
    let vault_ai = a.pool_vault.to_account_info();
    let proceeds = execute_sale(&a.sale, &loan_ai, seeds, &a.loan_vault, &vault_ai, &vs, tokens, min_out)?;

    let loan = &mut a.loan;
    loan.collateral -= tokens;
    let market = &mut a.sale.market;
    market.total_collateral -= tokens;
    let d = distribute(&mut a.pool, market, loan, proceeds, n.ts, SaleMode::Liquidation { pi_bps: pi })?;
    let sys = a.sale.system_program.to_account_info();
    pay_distribution(
        &d,
        &sys,
        &vault_ai,
        &vs,
        Some(&a.keeper.to_account_info()),
        &a.insurance.to_account_info(),
        &a.treasury.to_account_info(),
        &a.backing.to_account_info(),
        &a.borrower.to_account_info(),
        market,
    )?;
    let mut returned = 0;
    if loan.status == LoanStatus::Repaid {
        returned = return_collateral(
            loan,
            &loan_ai,
            market,
            &a.sale.base_token_program.to_account_info(),
            &a.loan_vault,
            &a.sale.mint,
            &a.borrower_token,
        )?;
    } else {
        loan.liq_rounds += 1;
        loan.last_liq_slot = n.slot;
    }
    loan.last_fill_ts = n.ts;
    a.borrower_stats.liquidations += 1;

    // post-sale health from the exact post-sale pool (fresh vaults and pool account,
    // so this sale's parked fees are not counted as reserve, F-3); clear the breach
    // when cured. A repaid loan has no debt left (LTV 0): skip the re-read (CU).
    let ltv_after = if loan.status == LoanStatus::Repaid {
        0
    } else {
        let pool_after = AmmPool::load(&a.sale.amm_pool)?;
        let snap2 = px.snap.after_trade(&pool_after, token_amount(&a.sale.pool_base_vault)?, token_amount(&a.sale.pool_quote_vault)?);
        let debt_after = loan.owed(n.ts)?.debt();
        let c_flex = DiamondMarket::flex_part(market.total_collateral, diamond_totals(&a.diamond, &market.key()).1);
        let v_after = loan_value(&snap2, loan.collateral, c_flex)?;
        ltv_ceil(debt_after, v_after)
    };
    if loan.status != LoanStatus::Repaid && kind != LiqKind::Expiry && ltv_after < market.lt_bps as u64 {
        loan.clear_breach();
    }
    // M-1: collateral gone with debt left → write off now, before any LP can exit
    if needs_write_off(loan, n.ts)? {
        let (pool_key, loan_key) = (a.pool.key(), loan.key());
        let loss = write_off_bad_debt(
            &mut a.pool,
            &pool_key,
            market,
            loan,
            &loan_key,
            &vault_ai,
            &a.insurance.to_account_info(),
            &a.backing.to_account_info(),
            &a.fresh_budget.to_account_info(),
            &sys,
            &n,
        )?;
        a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    }
    market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(Liquidated {
        slot: n.slot,
        ts: n.ts,
        loan: loan.key(),
        kind: kind as u8,
        tokens_sold: tokens,
        proceeds,
        debt_repaid: d.payment.paid,
        penalty: d.penalty,
        keeper_fee: d.keeper_fee,
        insurance_fee: d.insurance_fee,
        lender_fee: d.lender_fee,
        surplus_lamports: d.surplus,
        tokens_returned: returned,
        ltv_before_bps: h.ltv_spot,
        ltv_after_bps: ltv_after
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct StartAuction<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    pub px: PriceAccounts<'info>,
    #[account(mut, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex health
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
}

/// Auction start/reset price per token (C-1): never below the spot exit value, the
/// value at the unclamped TWAP_2m, or a share of the value at the clamped TWAP30, so
/// a dump held for seconds or minutes cannot set a cheap price. The TWAP30 share is
/// 50% when a fresh TWAP_2m also anchors the price and 90% when it does not (N-4: a
/// sparse ring leaves the slow anchor as the only defence against a same-tx dump).
pub fn auction_price(value: u64, collateral: u64, p_mid: u128, prices: &Prices) -> Result<u128> {
    let mut v = value as u128;
    let floor_bps = match prices.twap_conf {
        Some(p) => {
            v = v.max(value_at(value, p, p_mid)? as u128);
            AUCTION_ANCHOR_FLOOR_BPS
        }
        None => AUCTION_SPARSE_FLOOR_BPS,
    };
    if let Some(p) = prices.twap30 {
        v = v.max(mul_div_floor(value_at(value, p, p_mid)? as u128, floor_bps as u128, BPS as u128)?);
    }
    mul_div_floor(v, Q64, collateral.max(1) as u128)
}

/// Flex bid price `elapsed` seconds into a round: linear from the round's start price to the
/// 50% cusp, never below ⌈2⁶⁴ / lot⌉, at which the whole remaining `lot` costs 1 or 2
/// lamports (R7-H1). The floor only matters for a lot worth less than a lamport (it values
/// to 0, so the anchored start price is 0); it never lowers a real price.
pub fn flex_auction_price(start_price_q64: u128, elapsed: i64, lot: u64) -> Result<u128> {
    let decay = AUCTION_CUSP_BPS as u128 * elapsed.clamp(0, AUCTION_TAIL_S) as u128 / AUCTION_TAIL_S as u128;
    let p = mul_div_floor(start_price_q64, BPS as u128 - decay, BPS as u128)?;
    Ok(p.max(Q64.div_ceil(lot.max(1) as u128)))
}

/// Anyone, once the breach is ≥ 60 s old with no fill since, or pump has disabled
/// sells (§6.8 step 5); covered by PAUSE_LIQUIDATE (L-6). A flag can be written on a
/// dumped same-tx spot, so unless the loan is expired it must still be unhealthy on
/// the spot and on TWAP_2m (prior slots, ≥ 80% coverage, fresh), and on the slow
/// clamped TWAP30 (C-1). The TWAP30 check is skipped only while pump's sell is
/// disabled (F-2): then nobody can sell into the pool, so the spot can only rise and
/// no same-tx or held dump can be started; deposit/withdraw/buy flags do not count.
pub fn handle_start_auction(ctx: Context<StartAuction>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    a.loan.require_open()?;
    require!(a.loan.status != LoanStatus::Auction, VouchError::BadLoanStatus);
    require!(a.loan.breach_slot < n.slot, VouchError::SameSlot);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let sell_down = px.global.sell_disabled();
    let loan = &a.loan;
    let stale_breach = loan.breach_since > 0
        && n.ts - loan.breach_since >= AUCTION_AFTER_S
        && loan.last_fill_ts < loan.breach_since;
    require!(stale_breach || (sell_down && loan.breach_since > 0), VouchError::AuctionNotReady);
    let h = health(loan, &px, &prices, n.ts, flex_collateral(&a.px.market, &a.diamond))?;
    if !loan.expired(n.ts) {
        let lt = a.px.market.lt_bps as u64;
        require!(h.ltv_spot >= lt, VouchError::Healthy);
        require!(h.ltv_conf >= lt, VouchError::NotConfirmed);
        if !sell_down {
            let anchor = prices.twap30.ok_or(VouchError::NotConfirmed)?;
            require!(ltv_ceil(h.debt, value_at(h.value, anchor, px.p_mid)?) >= lt, VouchError::NotConfirmed);
        }
    }
    let price = auction_price(h.value, loan.collateral, px.p_mid, &prices)?;
    let loan = &mut a.loan;
    loan.status = LoanStatus::Auction;
    loan.auction = AuctionState { start_ts: n.ts, start_price_q64: price, lot_remaining: loan.collateral };
    // no bid in the slot that started the auction
    loan.last_liq_slot = n.slot;
    emit!(AuctionStarted { slot: n.slot, ts: n.ts, loan: loan.key(), price_q64: price, tokens: loan.collateral });
    Ok(())
}

#[derive(Accounts)]
pub struct BidAuction<'info> {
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
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, px.market.mint.as_ref()], bump = px.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub px: PriceAccounts<'info>,
    #[account(mut, constraint = loan.market == px.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex health
    #[account(seeds = [SEED_DIAMOND, px.market.key().as_ref()], bump = px.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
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
    /// bad-debt counter for an inline write-off (R7-I5)
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    /// FreshBudget: first loss of a young-coin loan's write-off
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
}

/// Dutch auction: linear decay from p_exit to 50% over 600 s, reset at the
/// cusp; stops once debt × (1+π) is covered (§6.8 step 5). R7-H1: every round offers
/// the loan's whole remaining collateral (no separate lot that can fall out of step with
/// it), and the price never drops below the one at which that lot costs 1 lamport, so a
/// lot whose value floors to 0 (dust, a dead coin) still sells and a shortfall always
/// reaches the inline write-off (backing → insurance → junior → senior).
pub fn handle_bid_auction(ctx: Context<BidAuction>, max_tokens: u64, max_lamports: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    // L-6: the auction is a liquidation path; the bounded liquidation pause covers it
    a.config.require_not_paused(PAUSE_LIQUIDATE, n.ts)?;
    require!(a.loan.status == LoanStatus::Auction, VouchError::BadLoanStatus);
    require!(n.slot > a.loan.last_liq_slot, VouchError::SameSlot);
    let px = a.px.px()?;
    let prices = a.px.observe(&px)?;
    let mint_key = a.px.market.mint;
    check_token_account(&a.bidder_token, &a.bidder.key(), &mint_key, &a.px.market.mint_owner)?;
    a.pool.accrue(n.ts)?;
    let loan = &mut a.loan;
    let c = loan.collateral;
    let mut elapsed = n.ts - loan.auction.start_ts;
    if elapsed >= AUCTION_TAIL_S {
        // cusp reset, anchored like the start price (C-1)
        let v = loan_value(&px.snap, c, flex_collateral(&a.px.market, &a.diamond))?;
        loan.auction.start_price_q64 = auction_price(v, c, px.p_mid, &prices)?;
        loan.auction.start_ts = n.ts;
        elapsed = 0;
    }
    loan.auction.lot_remaining = c;
    let price = flex_auction_price(loan.auction.start_price_q64, elapsed, c)?;
    let pi = loan.penalty_bps as u64;
    let debt = loan.owed(n.ts)?.debt();
    let target = to_u64(mul_div_ceil(debt as u128, (BPS + pi) as u128, BPS as u128)?)?;
    let needed = to_u64(mul_div_ceil(target as u128, Q64, price)?).unwrap_or(u64::MAX);
    let tokens = max_tokens.min(c).min(needed);
    require!(tokens > 0, VouchError::ZeroAmount);
    // H-2: auction fills count against the market's sale window like pool sales
    let tier = a.px.market.tier;
    let tokens = sale_cap(&a.px.oracle, &px, &prices, tier, tokens, n.ts, ForcedSale::Liquidation)?;
    let cost = to_u64(mul_div_ceil(tokens as u128, price, Q64)?)?;
    require!(cost <= max_lamports && cost > 0, VouchError::AuctionPrice);

    let sys = a.system_program.to_account_info();
    let vault_ai = a.pool_vault.to_account_info();
    sol_transfer(&sys, &a.bidder.to_account_info(), &vault_ai, cost, &[])?;
    let loan_ai = loan.to_account_info();
    {
        let seeds: &[&[u8]] = loan_seeds!(loan);
        token_transfer(
            &a.token_program.to_account_info(),
            &a.loan_vault,
            &a.px.mint,
            &a.bidder_token,
            &loan_ai,
            tokens,
            a.px.market.decimals,
            &[seeds],
        )?;
    }
    loan.collateral -= tokens;
    loan.auction.lot_remaining = loan.collateral;
    let market = &mut a.px.market;
    market.total_collateral -= tokens;
    let d = distribute(&mut a.pool, market, loan, cost, n.ts, SaleMode::Auction { pi_bps: pi })?;
    let pool_key = a.pool.key();
    let vb = [a.pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    pay_distribution(
        &d,
        &sys,
        &vault_ai,
        &vs,
        None,
        &a.insurance.to_account_info(),
        &a.treasury.to_account_info(),
        &a.backing.to_account_info(),
        &a.borrower.to_account_info(),
        market,
    )?;
    if loan.status == LoanStatus::Repaid {
        return_collateral(
            loan,
            &loan_ai,
            market,
            &a.token_program.to_account_info(),
            &a.loan_vault,
            &a.px.mint,
            &a.borrower_token,
        )?;
    }
    loan.last_fill_ts = n.ts;
    // M-1: lot exhausted with debt left → write off now
    if needs_write_off(loan, n.ts)? {
        let (pool_key, loan_key) = (a.pool.key(), loan.key());
        let loss = write_off_bad_debt(
            &mut a.pool,
            &pool_key,
            market,
            loan,
            &loan_key,
            &vault_ai,
            &a.insurance.to_account_info(),
            &a.backing.to_account_info(),
            &a.fresh_budget.to_account_info(),
            &sys,
            &n,
        )?;
        a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    }
    market.note_exposure(n.ts);
    check_vault(&a.pool, &a.pool_vault)?;
    emit!(AuctionBid {
        slot: n.slot,
        ts: n.ts,
        loan: loan.key(),
        price_q64: price,
        tokens,
        lamports: cost,
        bidder: a.bidder.key(),
        debt_repaid: d.payment.paid,
        surplus_lamports: d.surplus
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct ExecuteProtection<'info> {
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
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, sale.market.mint.as_ref()], bump = sale.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub sale: SaleAccounts<'info>,
    #[account(mut, constraint = loan.market == sale.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: DiamondMarket PDA (may not exist): Diamond collateral is left out of Flex health
    #[account(seeds = [SEED_DIAMOND, sale.market.key().as_ref()], bump = sale.market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: surplus SOL
    #[account(mut, address = loan.borrower)]
    pub borrower: UncheckedAccount<'info>,
    /// CHECK: borrower token account
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    /// FreshBudget: first loss of a young-coin loan's write-off
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
}

pub const PROTECTION_ADL: u8 = 0;
pub const PROTECTION_TP: u8 = 1;
pub const PROTECTION_SL: u8 = 2;
pub const SELF_REPAY: u8 = 3;

/// Keeper-triggered, borrower-set rules (§6.9). Each rule fires once.
pub fn handle_execute_protection(ctx: Context<ExecuteProtection>, kind: u8, min_px_q64: u128) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(a.config.is_keeper(&a.keeper.key()), VouchError::Unauthorized);
    a.config.require_not_paused(PAUSE_PROTECTION, n.ts)?;
    require!(matches!(a.loan.status, LoanStatus::Active | LoanStatus::Grace | LoanStatus::Liquidating), VouchError::BadLoanStatus);
    a.sale.validate_venue()?;
    let px = a.sale.px()?;
    require!(a.sale.oracle.as_ref().data_len() >= ORACLE_LEN, VouchError::OracleNotMigrated);
    let oracle_held = |pred: &dyn Fn(u128) -> bool, persist: i64| -> Result<bool> {
        let o = a.sale.oracle.load()?;
        Ok(o.held(persist, n.ts, n.slot, pred))
    };
    let pr = a.loan.protection;
    let (held_tp, held_sl) = (
        pr.tp.armed && oracle_held(&|p| p >= pr.tp.trigger_q64, pr.tp.persist_s as i64)?,
        pr.sl.armed && oracle_held(&|p| p <= pr.sl.trigger_q64, pr.sl.persist_s as i64)?,
    );
    let prices = a.sale.observe(&px)?;
    a.pool.accrue(n.ts)?;
    let h = health(&a.loan, &px, &prices, n.ts, flex_collateral(&a.sale.market, &a.diamond))?;
    let c = a.loan.collateral;
    // no TWAP_2m (samples cover < 80% of the window) = not confirmed
    let twap2m = prices.twap_conf.ok_or(VouchError::ProtectionNotTriggered)?;
    let (tokens, mode) = match kind {
        PROTECTION_ADL => {
            let r = pr.adl;
            require!(r.armed, VouchError::ProtectionNotTriggered);
            require!(
                h.ltv_spot >= r.trigger_bps as u64 && h.ltv_conf >= r.trigger_bps as u64,
                VouchError::ProtectionNotTriggered
            );
            let need = p_needed(h.debt, h.value, r.target_bps as u64, ADL_PENALTY_BPS)?;
            (size_sale(&px.snap, need, c)?, SaleMode::Adl)
        }
        PROTECTION_TP => {
            let r = pr.tp;
            require!(
                r.armed && px.p_mid >= r.trigger_q64 && twap2m >= r.trigger_q64 && held_tp,
                VouchError::ProtectionNotTriggered
            );
            // voluntary sales sell at most what repays the loan (F-1); the rest of the
            // collateral goes back to the borrower
            let q_debt = size_sale(&px.snap, repay_need(h.debt, PROTECTION_FEE_BPS)?, c)?;
            (bps_floor(c, r.sell_bps as u64)?.min(q_debt), SaleMode::Protection)
        }
        PROTECTION_SL => {
            let r = pr.sl;
            require!(
                r.armed && px.p_mid <= r.trigger_q64 && twap2m <= r.trigger_q64 && held_sl,
                VouchError::ProtectionNotTriggered
            );
            (bps_floor(c, r.sell_bps as u64)?, SaleMode::Protection)
        }
        _ => return err!(VouchError::BadProtection),
    };
    require!(tokens > 0, VouchError::NotSellable);
    let expected = px.snap.quote_sell(tokens)?;
    let min_out = sale_min_out(&px, &prices, tokens, expected, PROTECTION_SLIP_BPS, min_px_q64, None)?;
    if kind != PROTECTION_TP {
        // H-2/F-1: ADL/SL fire whole or wait for room in their share of the sale
        // window, and book their dislocation gain. Take-profit is voluntary: it fires
        // only at or above the borrower's own trigger, so a pump that fires it sells
        // the borrower's tokens *to* the attacker at the borrower's price (no gain to
        // book) and it must not be able to fill the window liquidations need.
        let tier = a.sale.market.tier;
        sale_cap(&a.sale.oracle, &px, &prices, tier, tokens, n.ts, ForcedSale::Protection)?;
        charge_dislocation(&a.sale.oracle, &px, &prices, expected, n.ts, true)?;
    }
    sell_and_settle(
        a.loan.as_mut(),
        &mut a.sale,
        &mut a.pool,
        &a.pool_vault,
        &a.loan_vault,
        &a.insurance,
        &a.treasury,
        &a.backing,
        &a.fresh_budget,
        &a.borrower,
        &a.borrower_token,
        Some(&a.keeper.to_account_info()),
        tokens,
        min_out,
        mode,
        kind,
        &n,
    )?;
    let l = &mut a.loan;
    match kind {
        PROTECTION_ADL => l.protection.adl = AdlRule::default(),
        PROTECTION_TP => l.protection.tp = PriceRule::default(),
        _ => l.protection.sl = PriceRule::default(),
    }
    Ok(())
}

/// Sale + distribution + payouts shared by protection and self-repay.
#[allow(clippy::too_many_arguments)]
fn sell_and_settle<'info>(
    loan: &mut Account<'info, Loan>,
    sale: &mut SaleAccounts<'info>,
    pool: &mut Account<'info, Pool>,
    pool_vault: &SystemAccount<'info>,
    loan_vault: &AccountInfo<'info>,
    insurance: &SystemAccount<'info>,
    treasury: &SystemAccount<'info>,
    backing: &AccountInfo<'info>,
    fresh: &SystemAccount<'info>,
    borrower: &AccountInfo<'info>,
    borrower_token: &AccountInfo<'info>,
    keeper: Option<&AccountInfo<'info>>,
    tokens: u64,
    min_out: u64,
    mode: SaleMode,
    kind: u8,
    n: &Now,
) -> Result<()> {
    let pool_key = pool.key();
    let vb = [pool.vault_bump];
    let vs = pool_vault_seeds(&pool_key, &vb);
    let loan_ai = loan.to_account_info();
    let vault_ai = pool_vault.to_account_info();
    let proceeds = {
        let l: &Loan = loan;
        let seeds: &[&[u8]] = loan_seeds!(l);
        execute_sale(sale, &loan_ai, seeds, loan_vault, &vault_ai, &vs, tokens, min_out)?
    };
    loan.collateral -= tokens;
    let sys = sale.system_program.to_account_info();
    let base_tp = sale.base_token_program.to_account_info();
    let mint_ai = sale.mint.to_account_info();
    let market: &mut Market = &mut sale.market;
    market.total_collateral -= tokens;
    let d = distribute(pool, market, loan, proceeds, n.ts, mode)?;
    pay_distribution(
        &d,
        &sys,
        &vault_ai,
        &vs,
        keeper,
        &insurance.to_account_info(),
        &treasury.to_account_info(),
        backing,
        borrower,
        market,
    )?;
    let mut returned = 0;
    if loan.status == LoanStatus::Repaid {
        returned = return_collateral(loan, &loan_ai, market, &base_tp, loan_vault, &mint_ai, borrower_token)?;
    }
    // M-1: collateral gone with debt left → write off now
    if needs_write_off(loan, n.ts)? {
        let (pool_key, loan_key) = (pool.key(), loan.key());
        write_off_bad_debt(pool, &pool_key, market, loan, &loan_key, &vault_ai, &insurance.to_account_info(), backing, &fresh.to_account_info(), &sys, n)?;
    }
    market.note_exposure(n.ts);
    check_vault(pool, pool_vault)?;
    emit!(ProtectionExecuted {
        slot: n.slot,
        ts: n.ts,
        loan: loan.key(),
        kind,
        tokens_sold: tokens,
        proceeds,
        debt_repaid: d.payment.paid,
        fee: d.penalty,
        surplus_lamports: d.surplus,
        tokens_returned: returned
    });
    Ok(())
}

// =====================================================================================
#[derive(Accounts)]
pub struct RepayWithCollateral<'info> {
    #[account(mut)]
    pub borrower: Signer<'info>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, sale.market.mint.as_ref()], bump = sale.market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    pub sale: SaleAccounts<'info>,
    #[account(mut, has_one = borrower, constraint = loan.market == sale.market.key() @ VouchError::BadAddress)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: loan vault
    #[account(mut, address = loan.vault)]
    pub loan_vault: UncheckedAccount<'info>,
    /// CHECK: borrower token account
    #[account(mut)]
    pub borrower_token: UncheckedAccount<'info>,
    /// FreshBudget: first loss of a young-coin loan's write-off
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
}

/// Never paused; prices only from the pool state in this instruction (§6.2).
/// Voluntary: not charged to the market's sale window (F-1), and it sells at most what
/// repays the loan (`tokens` is clamped; `min_proceeds` scales with it, so the
/// borrower's per-token floor holds). The borrower bounds the price with
/// `min_proceeds` (absolute lamports, quoted off-chain), so a sandwich cannot push
/// the sale below the borrower's own quote; `max_slippage_bps` alone is relative to
/// this instruction's (possibly sandwiched) pool state.
pub fn handle_repay_with_collateral(ctx: Context<RepayWithCollateral>, tokens: u64, max_slippage_bps: u16, min_proceeds: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    require!(a.loan.status != LoanStatus::Auction, VouchError::BadLoanStatus);
    require!(max_slippage_bps <= MAX_RWC_SLIPPAGE_BPS, VouchError::ParamOutOfBounds);
    require!(tokens > 0 && tokens <= a.loan.collateral, VouchError::ZeroAmount);
    a.sale.validate_venue()?;
    let px = a.sale.px()?;
    a.pool.accrue(n.ts)?;
    let debt = a.loan.owed(n.ts)?.debt();
    let q_debt = size_sale(&px.snap, repay_need(debt, PROTECTION_FEE_BPS)?, a.loan.collateral)?;
    let asked = tokens;
    let tokens = tokens.min(q_debt);
    require!(tokens > 0, VouchError::ZeroAmount);
    let floor = to_u64(mul_div_ceil(min_proceeds as u128, tokens as u128, asked as u128)?)?;
    let expected = px.snap.quote_sell(tokens)?;
    let min_out = bps_floor(expected, BPS - max_slippage_bps as u64)?.max(floor);
    // M-2: oracle-free, but a self-repay may never raise the loan's LTV: the guaranteed
    // proceeds per token must cover the debt per token (min_out/tokens ≥ D/C), so a
    // borrower-dumped pool cannot turn the loan into bad debt paid by lenders
    require!(
        (min_out as u128) * (a.loan.collateral as u128) >= (tokens as u128) * (debt as u128),
        VouchError::SelfRepayRaisesLtv
    );
    let borrower_ai = a.borrower.to_account_info();
    sell_and_settle(
        a.loan.as_mut(),
        &mut a.sale,
        &mut a.pool,
        &a.pool_vault,
        &a.loan_vault,
        &a.insurance,
        &a.treasury,
        &a.backing,
        &a.fresh_budget,
        &borrower_ai,
        &a.borrower_token,
        None,
        tokens,
        min_out,
        SaleMode::SelfRepay,
        SELF_REPAY,
        &n,
    )
}

// =====================================================================================
#[derive(Accounts)]
pub struct SettleBadDebt<'info> {
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, has_one = market)]
    pub loan: Box<Account<'info, Loan>>,
    /// CHECK: Backing PDA (may not exist)
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = market.backing_bump)]
    pub backing: UncheckedAccount<'info>,
    /// FreshBudget: first loss of a young-coin loan's write-off
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_BORROWER, loan.borrower.as_ref()], bump = borrower_stats.bump)]
    pub borrower_stats: Box<Account<'info, Borrower>>,
    pub system_program: Program<'info, System>,
}

/// §6.10 waterfall, run as soon as a loan's collateral is gone with debt left (M-1):
/// FreshBudget first for a loan opened on a young coin (`Market::young_at(opened_at)`),
/// then backing → insurance → junior → senior. Returns the loss written off.
#[allow(clippy::too_many_arguments)]
pub fn write_off_bad_debt<'info>(
    pool: &mut Pool,
    pool_key: &Pubkey,
    market: &mut Market,
    loan: &mut Loan,
    loan_key: &Pubkey,
    pool_vault: &AccountInfo<'info>,
    insurance: &AccountInfo<'info>,
    backing_ai: &AccountInfo<'info>,
    fresh: &AccountInfo<'info>,
    sys: &AccountInfo<'info>,
    n: &Now,
) -> Result<u64> {
    let young = market.young_at(loan.opened_at);
    let loss = write_off(pool, market, loan, n.ts)?;
    let fresh = if young { Some(fresh) } else { None };
    absorb_waterfall(pool, pool_key, market, loss, loan.penalty_collected, loan_key, pool_vault, insurance, backing_ai, fresh, sys, n)?;
    Ok(loss)
}

/// The §6.10 waterfall for a `loss` already removed from the books (Flex `write_off`,
/// Diamond `diamond_write_off`): the coin's Backing, then insurance, then junior, then
/// senior. `penalty_collected` (step 1) is what the loan already paid in. Returns what
/// junior and senior absorbed (a Diamond surrender restores them first from recoveries).
#[allow(clippy::too_many_arguments)]
pub fn absorb_bad_debt<'info>(
    pool: &mut Pool,
    pool_key: &Pubkey,
    market: &mut Market,
    loss: u64,
    penalty_collected: u64,
    loan_key: &Pubkey,
    pool_vault: &AccountInfo<'info>,
    insurance: &AccountInfo<'info>,
    backing_ai: &AccountInfo<'info>,
    sys: &AccountInfo<'info>,
    n: &Now,
) -> Result<(u64, u64)> {
    absorb_waterfall(pool, pool_key, market, loss, penalty_collected, loan_key, pool_vault, insurance, backing_ai, None, sys, n)
}

/// `absorb_bad_debt` with FreshBudget (`fresh`, young-coin Flex loans only). Order (owner
/// decision 2026-12-14, review 9 R9-I3/L2): the coin's own Backing (its creator's first loss),
/// then FreshBudget up to its spendable balance, then insurance, junior, senior. FreshBudget
/// backs young principal at 1× (`Pool::young_fits` at open and extend); anything beyond its
/// balance (accrued interest, or a budget already spent) goes on to the normal waterfall,
/// reported in `BadDebt.from_insurance` / `from_junior` / `from_senior`.
#[allow(clippy::too_many_arguments)]
fn absorb_waterfall<'info>(
    pool: &mut Pool,
    pool_key: &Pubkey,
    market: &mut Market,
    loss: u64,
    penalty_collected: u64,
    loan_key: &Pubkey,
    pool_vault: &AccountInfo<'info>,
    insurance: &AccountInfo<'info>,
    backing_ai: &AccountInfo<'info>,
    fresh: Option<&AccountInfo<'info>>,
    sys: &AccountInfo<'info>,
    n: &Now,
) -> Result<(u64, u64)> {
    let from_penalty = loss.min(penalty_collected);
    let mut rem = loss;
    let backing = load_backing(backing_ai).filter(|b| b.mint == market.mint);
    let backing_rent = Rent::get()?.minimum_balance(backing_ai.data_len());
    let backing_bal = backing.as_ref().map(|b| b.balance).unwrap_or(0).min(backing_ai.lamports().saturating_sub(backing_rent));
    let from_backing = rem.min(backing_bal);
    rem -= from_backing;
    // FreshBudget and insurance via CPI first (all CPIs before direct lamport edits)
    let from_fresh = match fresh {
        Some(f) => {
            let take = rem.min(spendable(f)?);
            let fresh_seeds: &[&[u8]] = &[SEED_FRESH_BUDGET, pool_key.as_ref(), &[pool.fresh_bump]];
            sol_transfer(sys, f, pool_vault, take, &[fresh_seeds])?;
            take
        }
        None => 0,
    };
    rem -= from_fresh;
    let from_insurance = rem.min(spendable(insurance)?);
    rem -= from_insurance;
    let ins_seeds: &[&[u8]] = &[SEED_INSURANCE, pool_key.as_ref(), &[pool.insurance_bump]];
    sol_transfer(sys, insurance, pool_vault, from_insurance, &[ins_seeds])?;
    if let (Some(mut b), true) = (backing, from_backing > 0) {
        b.balance -= from_backing;
        b.losses_paid = b.losses_paid.saturating_add(from_backing);
        store_backing(backing_ai, &b)?;
        debit_program_account(backing_ai, pool_vault, from_backing)?;
    }
    let (from_junior, from_senior) = pool.absorb_loss(rem)?;
    pool.idle_lamports = add(pool.idle_lamports, from_fresh + from_backing + from_insurance)?;
    pool.bad_debt_total = pool.bad_debt_total.saturating_add(loss as u128);
    market.note_exposure(n.ts);
    emit!(BadDebt {
        slot: n.slot,
        ts: n.ts,
        loan: *loan_key,
        amount: loss,
        from_penalty,
        from_backing,
        from_insurance,
        from_junior,
        from_senior,
        from_fresh
    });
    Ok((from_junior, from_senior))
}

/// True when a sale left the loan with no collateral and debt outstanding.
fn needs_write_off(loan: &Loan, now: i64) -> Result<bool> {
    Ok(loan.collateral == 0 && loan.status != LoanStatus::Repaid && loan.status != LoanStatus::BadDebt && loan.owed(now)?.debt() > 0)
}

/// Permissionless fallback for loans left with no collateral before the inline
/// write-off existed (and any path that could not run it).
pub fn handle_settle_bad_debt(ctx: Context<SettleBadDebt>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.loan.require_open()?;
    require!(a.loan.collateral == 0, VouchError::DebtOutstanding);
    a.pool.accrue(n.ts)?;
    require!(a.loan.owed(n.ts)?.debt() > 0, VouchError::Healthy);
    let (pool_key, loan_key) = (a.pool.key(), a.loan.key());
    let loss = write_off_bad_debt(
        &mut a.pool,
        &pool_key,
        &mut a.market,
        &mut a.loan,
        &loan_key,
        &a.pool_vault.to_account_info(),
        &a.insurance.to_account_info(),
        &a.backing.to_account_info(),
        &a.fresh_budget.to_account_info(),
        &a.system_program.to_account_info(),
        &n,
    )?;
    a.borrower_stats.bad_debt_lamports = a.borrower_stats.bad_debt_lamports.saturating_add(loss);
    check_vault(&a.pool, &a.pool_vault)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// R7-H1: a lot worth less than a lamport (anchored start price 0) still has a price at
    /// which the whole of it costs 1–2 lamports; a real price is left as it is.
    #[test]
    fn every_lot_has_a_bid_price() {
        for lot in [1u64, 100, 1_000, 999_999_937, u64::MAX] {
            let p = flex_auction_price(0, AUCTION_TAIL_S, lot).unwrap();
            let cost = mul_div_ceil(lot as u128, p, Q64).unwrap();
            assert!((1..=2).contains(&cost), "lot {lot}: cost {cost}");
        }
        let start = 3 * Q64 / 1_000;
        for e in [0, AUCTION_TAIL_S / 2, AUCTION_TAIL_S] {
            let decay = AUCTION_CUSP_BPS as u128 * e as u128 / AUCTION_TAIL_S as u128;
            assert_eq!(flex_auction_price(start, e, 1_000_000).unwrap(), start * (BPS as u128 - decay) / BPS as u128);
        }
    }
}
