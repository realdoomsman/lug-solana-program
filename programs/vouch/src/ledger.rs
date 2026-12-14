//! Loan/pool bookkeeping shared by repay, liquidation, protection, auction and
//! bad-debt paths. Callers run `pool.accrue(now)` first and move lamports
//! according to the returned amounts.
use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use crate::state::*;
use anchor_lang::prelude::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct PaymentOutcome {
    pub paid: u64,
    pub interest_paid: u64,
    pub principal_paid: u64,
    /// protocol cut of interest paid
    pub to_insurance: u64,
    pub to_treasury: u64,
    pub new_principal: u64,
    pub old_debt: u64,
}

/// Apply up to `amount` lamports to the loan: interest first (base, then grace
/// surcharge), then principal; re-anchor P ← debt − paid, t0 ← now (§3.2).
/// Pool idle grows by `paid − to_insurance − to_treasury`.
pub fn apply_payment(pool: &mut Pool, market: &mut Market, loan: &mut Loan, amount: u64, now: i64) -> Result<PaymentOutcome> {
    let o = loan.owed(now)?;
    let debt = o.debt();
    let pay = amount.min(debt);
    let base_paid = pay.min(o.base_interest);
    let extra_paid = (pay - base_paid).min(o.extra_interest);
    let principal_paid = pay - base_paid - extra_paid;

    let (_l_b, i_b, t_b) = pool.split_interest(base_paid)?;
    let (l_e, i_e, t_e) = pool.split_interest(extra_paid)?;
    // capitalised interest becomes principal: book what lenders have not yet accrued
    let cap_base = o.base_interest - base_paid;
    let cap_extra = o.extra_interest - extra_paid;
    let cap_base_unbooked = cap_base - bps_floor(cap_base, pool.lender_share_bps as u64)?;
    pool.book_lender_income(add(add(l_e, cap_base_unbooked)?, cap_extra)?)?;

    let new_p = debt - pay;
    pool.remove_loan(loan.principal, loan.rate_bps, loan.t0)?;
    market.total_debt = market.total_debt.saturating_sub(loan.principal);
    if new_p > 0 {
        pool.add_loan(new_p, loan.rate_bps, now)?;
        market.total_debt = add(market.total_debt, new_p)?;
    }
    // a loan opened on a young coin stays in `Pool.young_debt` for its whole life (FreshBudget)
    pool.track_young(market.young_at(loan.opened_at), loan.principal, new_p)?;
    loan.principal = new_p;
    loan.t0 = now;

    let to_ins = i_b + i_e;
    let to_tre = t_b + t_e;
    pool.idle_lamports = add(pool.idle_lamports, pay - to_ins - to_tre)?;
    if new_p == 0 {
        loan.clear_breach();
        // `market.open_loans` counts unclosed loans; it drops at close_loan (L-8)
        loan.status = LoanStatus::Repaid;
    }
    Ok(PaymentOutcome {
        paid: pay,
        interest_paid: base_paid + extra_paid,
        principal_paid,
        to_insurance: to_ins,
        to_treasury: to_tre,
        new_principal: new_p,
        old_debt: debt,
    })
}

/// How proceeds of a sale are charged before repaying debt.
#[derive(Clone, Copy, Debug)]
pub enum SaleMode {
    /// §6.8 step 4: proceeds repay the debt first; the penalty π comes only out of the
    /// surplus (`surplus_penalty`): keeper 1/5 (at least KEEPER_FEE_MIN, never above the
    /// penalty), insurance and lenders the rest 1:1
    Liquidation { pi_bps: u64 },
    /// §6.8 step 5: as liquidation, keeper share goes to insurance
    Auction { pi_bps: u64 },
    /// §6.9 ADL: 1% penalty, 0.25% keeper / 0.75% insurance
    Adl,
    /// §6.9 TP/SL: 0.25% of proceeds, 0.05% keeper / 0.20% treasury
    Protection,
    /// repay_with_collateral: 0.25% of proceeds to treasury
    SelfRepay,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Distribution {
    pub penalty: u64,
    pub keeper_fee: u64,
    pub insurance_fee: u64,
    pub lender_fee: u64,
    pub treasury_fee: u64,
    pub payment: PaymentOutcome,
    pub surplus: u64,
}

impl Distribution {
    /// Total lamports the pool vault must send to insurance (fees + interest cut).
    pub fn insurance_out(&self) -> u64 {
        self.insurance_fee + self.payment.to_insurance
    }
    pub fn treasury_out(&self) -> u64 {
        self.treasury_fee + self.payment.to_treasury
    }
}

/// Distribute `proceeds` already sitting in the pool vault (not yet in idle).
pub fn distribute(pool: &mut Pool, market: &mut Market, loan: &mut Loan, proceeds: u64, now: i64, mode: SaleMode) -> Result<Distribution> {
    let debt = loan.owed(now)?.debt();
    let mut d = Distribution::default();
    match mode {
        SaleMode::Liquidation { pi_bps } | SaleMode::Auction { pi_bps } => {
            let (pen, k, i, l) = surplus_penalty(proceeds, debt, pi_bps)?;
            d.penalty = pen;
            if matches!(mode, SaleMode::Auction { .. }) {
                d.insurance_fee = i + k;
            } else {
                d.keeper_fee = k;
                d.insurance_fee = i;
            }
            d.lender_fee = l;
        }
        SaleMode::Adl => {
            let by_p = to_u64(mul_div_floor(proceeds as u128, ADL_PENALTY_BPS as u128, (BPS + ADL_PENALTY_BPS) as u128)?)?;
            let pen = by_p.min(bps_floor(debt, ADL_PENALTY_BPS)?);
            d.penalty = pen;
            d.keeper_fee = to_u64(mul_div_floor(pen as u128, ADL_KEEPER_BPS as u128, ADL_PENALTY_BPS as u128)?)?;
            d.insurance_fee = pen - d.keeper_fee;
        }
        SaleMode::Protection => {
            let fee = bps_floor(proceeds, PROTECTION_FEE_BPS)?;
            d.penalty = fee;
            d.keeper_fee = bps_floor(proceeds, PROTECTION_KEEPER_BPS)?.min(fee);
            d.treasury_fee = fee - d.keeper_fee;
        }
        SaleMode::SelfRepay => {
            let fee = bps_floor(proceeds, PROTECTION_FEE_BPS)?;
            d.penalty = fee;
            d.treasury_fee = fee;
        }
    }
    loan.penalty_collected = loan.penalty_collected.saturating_add(d.insurance_fee + d.lender_fee);
    let avail = proceeds.checked_sub(d.penalty).ok_or(VouchError::MathOverflow)?;
    d.payment = apply_payment(pool, market, loan, avail, now)?;
    d.surplus = avail - d.payment.paid;
    if d.lender_fee > 0 {
        pool.book_lender_income(d.lender_fee)?;
        pool.idle_lamports = add(pool.idle_lamports, d.lender_fee)?;
    }
    Ok(d)
}

/// Flex liquidation/auction penalty (owner decision 2026-12-14): paid only out of the surplus.
/// Proceeds repay the debt (interest, then principal) first; the penalty is
/// min(⌊D·π/1e4⌋, proceeds − D), 0 when the proceeds do not cover the debt, so a gapped sale
/// never takes lender money to pay its own penalty. Split keeper 1/5, insurance 2/5, lenders
/// the rest. Returns (penalty, keeper, insurance, lenders). Diamond keeps its own split
/// (`risk::penalty_split` via `diamond_split`).
pub fn surplus_penalty(proceeds: u64, debt: u64, pi_bps: u64) -> Result<(u64, u64, u64, u64)> {
    let pen = bps_floor(debt, pi_bps)?.min(proceeds.saturating_sub(debt));
    // the keeper's fifth, raised to KEEPER_FEE_MIN (never above the penalty) so dust loans
    // still pay for their sale; insurance and lenders split the rest 2:2 as before
    let keeper = (pen / 5).max(KEEPER_FEE_MIN.min(pen));
    let ins = if keeper == pen / 5 { pen * 2 / 5 } else { (pen - keeper) / 2 };
    Ok((pen, keeper, ins, pen - keeper - ins))
}

/// Write off the remaining debt (§6.10). Returns the lender loss:
/// principal + lender share of accrued base interest (the protocol share and
/// the grace surcharge were never booked, so they are simply dropped).
pub fn write_off(pool: &mut Pool, market: &mut Market, loan: &mut Loan, now: i64) -> Result<u64> {
    let o = loan.owed(now)?;
    let loss = add(o.principal, bps_floor(o.base_interest, pool.lender_share_bps as u64)?)?;
    pool.remove_loan(loan.principal, loan.rate_bps, loan.t0)?;
    market.total_debt = market.total_debt.saturating_sub(loan.principal);
    // `market.open_loans` counts unclosed loans; it drops at close_loan (L-8)
    pool.track_young(market.young_at(loan.opened_at), loan.principal, 0)?;
    loan.principal = 0;
    loan.t0 = now;
    loan.status = LoanStatus::BadDebt;
    Ok(loss)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> (Pool, Market, Loan) {
        let pool: Pool = Pool::try_deserialize_unchecked(&mut &vec![0u8; 8 + Pool::INIT_SPACE][..]).unwrap();
        let market: Market = Market::try_deserialize_unchecked(&mut &vec![0u8; 8 + Market::INIT_SPACE][..]).unwrap();
        let loan: Loan = Loan::try_deserialize_unchecked(&mut &vec![0u8; 8 + Loan::INIT_SPACE][..]).unwrap();
        (pool, market, loan)
    }

    fn setup() -> (Pool, Market, Loan) {
        let (mut p, mut m, mut l) = fixtures();
        p.lender_share_bps = 8_500;
        p.insurance_share_bps = 1_000;
        p.treasury_share_bps = 500;
        p.junior_weight_bps = 20_000;
        p.mint_shares(SENIOR, 100 * LAMPORTS_PER_SOL, 100 * LAMPORTS_PER_SOL as u128).unwrap();
        p.idle_lamports -= 10 * LAMPORTS_PER_SOL;
        p.add_loan(10 * LAMPORTS_PER_SOL, 3_650, 0).unwrap();
        m.total_debt = 10 * LAMPORTS_PER_SOL;
        m.open_loans = 1;
        l.principal = 10 * LAMPORTS_PER_SOL;
        l.rate_bps = 3_650;
        l.t0 = 0;
        l.term_end = 30 * DAY;
        l.status = LoanStatus::Active;
        (p, m, l)
    }

    #[test]
    fn repay_conserves_value() {
        let (mut p, mut m, mut l) = setup();
        let now = 10 * DAY;
        p.accrue(now).unwrap();
        let assets_before = p.total_assets();
        let debt = l.owed(now).unwrap().debt();
        let out = apply_payment(&mut p, &mut m, &mut l, u64::MAX, now).unwrap();
        assert_eq!(out.paid, debt);
        assert_eq!(l.status, LoanStatus::Repaid);
        assert_eq!(p.total_principal, 0);
        assert_eq!(p.acc_a, 0);
        assert_eq!(m.total_debt, 0);
        // cash back in pool covers what lenders were credited
        assert!(p.idle_lamports as u128 >= p.total_assets() - 1);
        assert_eq!(assets_before, p.total_assets());
        assert!(out.to_insurance > 0 && out.to_treasury > 0);
    }

    #[test]
    fn partial_payment_below_interest_capitalises_for_lenders() {
        let (mut p, mut m, mut l) = setup();
        let now = 10 * DAY;
        p.accrue(now).unwrap();
        let o = l.owed(now).unwrap();
        let out = apply_payment(&mut p, &mut m, &mut l, o.base_interest / 2, now).unwrap();
        assert_eq!(out.principal_paid, 0);
        assert_eq!(l.principal, o.debt() - o.base_interest / 2);
        // lender claims == cash + receivable principal (no orphan)
        let claims = p.total_assets();
        let backing = p.idle_lamports as u128 + p.total_principal;
        assert!(backing + 2 >= claims && backing <= claims + 2, "{backing} vs {claims}");
    }

    #[test]
    fn liquidation_distribution_sums() {
        let (mut p, mut m, mut l) = setup();
        let now = DAY;
        p.accrue(now).unwrap();
        let debt = l.owed(now).unwrap().debt();
        let proceeds = debt * 105 / 100 + 1_000;
        let d = distribute(&mut p, &mut m, &mut l, proceeds, now, SaleMode::Liquidation { pi_bps: 500 }).unwrap();
        assert_eq!(d.penalty + d.payment.paid + d.surplus, proceeds);
        assert_eq!(d.keeper_fee + d.insurance_fee + d.lender_fee, d.penalty);
        assert_eq!(l.status, LoanStatus::Repaid);
    }

    /// Owner decision 2026-12-14: π comes only out of the surplus. A sale short of the debt
    /// pays no penalty (every lamport repays debt); one just over the debt pays only the
    /// excess; a large one pays ⌊D·π⌋ and the rest goes back to the borrower.
    #[test]
    fn penalty_only_from_surplus() {
        const SOL_L: u64 = LAMPORTS_PER_SOL;
        assert_eq!(surplus_penalty(900, 1_000, 1_000).unwrap(), (0, 0, 0, 0));
        assert_eq!(surplus_penalty(1_000, 1_000, 1_000).unwrap().0, 0);
        // below KEEPER_FEE_MIN the whole (tiny) penalty is the keeper's
        assert_eq!(surplus_penalty(1_050, 1_000, 1_000).unwrap(), (50, 50, 0, 0));
        assert_eq!(surplus_penalty(5_000, 1_000, 1_000).unwrap().0, 100);
        // a 0.02 SOL loan sold at the trigger: the whole 0.002 SOL penalty pays the keeper's sale
        let d = 20_000_000;
        assert_eq!(surplus_penalty(d * 111 / 100, d, 1_000).unwrap(), (2_000_000, 2_000_000, 0, 0));
        // a 0.05 SOL loan: penalty 0.005, keeper 0.002 (> π/5 = 0.001), the rest 1:1
        let d = 50_000_000;
        assert_eq!(surplus_penalty(d * 111 / 100, d, 1_000).unwrap(), (5_000_000, 2_000_000, 1_500_000, 1_500_000));
        // a thin surplus below the minimum all goes to the keeper
        assert_eq!(surplus_penalty(d + 400_000, d, 1_000).unwrap(), (400_000, 400_000, 0, 0));
        // large loans keep the 1/5 : 2/5 : 2/5 split
        assert_eq!(surplus_penalty(11 * SOL_L, 10 * SOL_L, 1_000).unwrap(), (SOL_L, SOL_L / 5, SOL_L * 2 / 5, SOL_L * 2 / 5));

        let (mut p, mut m, mut l) = setup();
        let now = DAY;
        p.accrue(now).unwrap();
        let debt = l.owed(now).unwrap().debt();
        let d = distribute(&mut p, &mut m, &mut l, debt / 2, now, SaleMode::Liquidation { pi_bps: 1_000 }).unwrap();
        assert_eq!((d.penalty, d.payment.paid, d.surplus), (0, debt / 2, 0));
        let debt = l.owed(now).unwrap().debt();
        let proceeds = debt + debt / 20;
        let d = distribute(&mut p, &mut m, &mut l, proceeds, now, SaleMode::Liquidation { pi_bps: 1_000 }).unwrap();
        assert_eq!((d.penalty, d.payment.paid, d.surplus), (debt / 20, debt, 0));
        assert_eq!(l.status, LoanStatus::Repaid);
    }

    #[test]
    fn write_off_drops_unbooked_interest() {
        let (mut p, mut m, mut l) = setup();
        let now = 5 * DAY;
        p.accrue(now).unwrap();
        let o = l.owed(now).unwrap();
        let loss = write_off(&mut p, &mut m, &mut l, now).unwrap();
        assert_eq!(loss, o.principal + o.base_interest * 85 / 100);
        assert_eq!(p.total_principal, 0);
        assert_eq!(l.status, LoanStatus::BadDebt);
        assert_eq!(l.owed(now + DAY).unwrap().debt(), 0);
    }
}
