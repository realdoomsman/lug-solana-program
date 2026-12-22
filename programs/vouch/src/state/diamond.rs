//! Diamond (SPEC §3.6): fixed term, never liquidated on price. Separate account types,
//! so no Flex instruction can deserialize a Diamond loan (distinct discriminators) and
//! the existing Market/Pool/Loan layouts stay upgrade-compatible.
use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use crate::state::AuctionState;
use anchor_lang::prelude::*;

/// Global Diamond book (one per pool): Σ outstanding Diamond principal and its cap.
#[account]
#[derive(InitSpace)]
pub struct DiamondBook {
    /// Σ outstanding Diamond principal (also inside Pool.total_principal, rate 0)
    pub principal: u64,
    /// ≤ DIAMOND_BOOK_MAX_BPS of pool capital (senior + junior assets)
    pub book_cap_bps: u16,
    pub loans_opened: u64,
    pub loans_defaulted: u64,
    pub fees_total: u64,
    pub losses_total: u64,
    /// lender share of upfront fees not yet earned (owner decision 3, D4-L1): cash in the
    /// pool vault outside `Pool.idle_lamports` and the tranche assets until booked
    pub unearned: u64,
    pub bump: u8,
}

impl DiamondBook {
    /// Book cap check at open: principal + p ≤ book_cap_bps × pool capital.
    pub fn fits(&self, p: u64, pool_capital: u128) -> Result<bool> {
        let after = (self.principal as u128) + p as u128;
        Ok(after * BPS as u128 <= pool_capital.checked_mul(self.book_cap_bps as u128).ok_or_else(err_math)?)
    }
}

/// Per-market Diamond settings and the Diamond part of the Market totals.
#[account]
#[derive(InitSpace)]
pub struct DiamondMarket {
    pub market: Pubkey,
    /// off until `raise_diamond` turns it on (admin, timelocked)
    pub enabled: bool,
    pub ltv_bps: u16,
    pub max_term_days: u16,
    /// upfront fee per 7 days, pro-rated by term days
    pub fee_bps_7d: u16,
    pub fee_min_lamports: u64,
    /// Diamond part of Market.total_debt / Market.total_collateral
    pub debt: u64,
    pub collateral: u64,
    pub open_loans: u32,
    /// one default slice per market per DIAMOND_SLICE_SPACING_S
    pub last_slice_ts: i64,
    /// Diamond's own hourly growth window (§3.7), checked against the shared Market cap.
    /// `Market.window_*` counts Flex opens only, so a Diamond borrow (up to 25% of the
    /// §3.7 cap) cannot lock Flex (≈ k·f_a·R) out of the market for the hour.
    pub window_start_ts: i64,
    pub window_new_debt: u64,
    pub bump: u8,
}

impl DiamondMarket {
    pub fn validate(ltv_bps: u16, max_term_days: u16, fee_bps_7d: u16, fee_min_lamports: u64) -> Result<()> {
        require!(ltv_bps > 0 && ltv_bps <= DIAMOND_MAX_LTV_BPS, VouchError::ParamOutOfBounds);
        require!(max_term_days >= 1 && max_term_days <= DIAMOND_MAX_TERM_DAYS, VouchError::ParamOutOfBounds);
        require!(
            fee_bps_7d >= DIAMOND_FEE_FLOOR_BPS && fee_bps_7d <= DIAMOND_FEE_MAX_BPS,
            VouchError::ParamOutOfBounds
        );
        require!(
            (DIAMOND_FEE_MIN_LAMPORTS..=DIAMOND_FEE_MIN_MAX_LAMPORTS).contains(&fee_min_lamports),
            VouchError::ParamOutOfBounds
        );
        Ok(())
    }

    /// Flex part of the market totals (what the Flex manipulation bounds apply to).
    pub fn flex_part(total: u64, diamond: u64) -> u64 {
        total.saturating_sub(diamond)
    }

    /// Roll the hourly growth window and add `debt` (same rule as `Market::bump_growth_window`).
    pub fn bump_growth_window(&mut self, now: i64, debt: u64, cap: u64, window_bps: u16) -> Result<()> {
        if now - self.window_start_ts >= HOUR {
            self.window_start_ts = now;
            self.window_new_debt = 0;
        }
        self.window_new_debt = add(self.window_new_debt, debt)?;
        require!(
            self.window_new_debt <= bps_floor(cap, window_bps as u64)?,
            VouchError::GrowthWindow
        );
        Ok(())
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum DiamondStatus {
    Active,
    Defaulted,
    Auction,
    Repaid,
    BadDebt,
    /// unsold at the end of the final auction round: debt written off, the lot belongs to
    /// the parties that absorbed the loss and is sold only at ≥ `recovery_floor_q64` (D4-H1)
    Surrendered,
}

/// One Diamond loan. Debt = `principal`, fixed (the fee was paid upfront); it only falls.
#[account]
#[derive(InitSpace)]
pub struct DiamondLoan {
    pub borrower: Pubkey,
    pub market: Pubkey,
    pub mint: Pubkey,
    pub loan_id: u64,
    pub collateral: u64,
    /// remaining debt
    pub principal: u64,
    pub principal_at_open: u64,
    pub fee_paid: u64,
    /// lender share of the fee, earned linearly over the term (`fee_lender_booked` so far)
    pub fee_lender: u64,
    pub fee_lender_booked: u64,
    /// fee rate at open (per 7 days): prices the grace fee
    pub fee_bps_7d: u16,
    /// grace fee accrued and not yet paid (owner decision 4), accrued up to `grace_ts`
    pub grace_fee_due: u64,
    pub grace_ts: i64,
    pub grace_fee_paid: u64,
    pub opened_at: i64,
    pub term_end: i64,
    pub p_orig_q64: u128,
    pub status: DiamondStatus,
    pub defaulted_at: i64,
    /// insurance + lender penalty portions collected (§6.10 step 1)
    pub penalty_collected: u64,
    /// default penalty π, fixed at open (D4-L2)
    pub penalty_bps: u16,
    pub tokens_sold: u64,
    pub proceeds_total: u64,
    pub auction: AuctionState,
    /// the termination round: decays to the cusp (never below the floor), never resets
    pub auction_final: bool,
    /// no auction fill in the slot that started or reset the auction
    pub last_fill_slot: u64,
    /// last slice of this loan (the D4-L3 stall test)
    pub last_slice_ts: i64,
    /// after a surrender: the payoff price frozen at surrender; the senior and junior losses
    /// its write-off booked. Recovery restores the junior one while the same junior epoch
    /// holds the shares. `recover_senior` is reporting-only (no instruction reads it): senior's
    /// share of recovery refills insurance (D4-N3, R4c-2)
    pub recovery_floor_q64: u128,
    pub recover_senior: u64,
    pub recover_junior: u64,
    pub surrender_epoch: u32,
    pub recovered: u64,
    /// ATA(diamond_loan, mint, mint_owner)
    pub vault: Pubkey,
    pub rent_payer: Pubkey,
    pub bump: u8,
}

impl DiamondLoan {
    pub fn in_default(&self) -> bool {
        matches!(self.status, DiamondStatus::Defaulted | DiamondStatus::Auction)
    }
    pub fn is_open(&self) -> bool {
        matches!(self.status, DiamondStatus::Active | DiamondStatus::Defaulted | DiamondStatus::Auction)
    }
    /// Maturity plus grace has passed: the only gate to a default (no price input).
    pub fn defaultable(&self, now: i64) -> bool {
        self.status == DiamondStatus::Active && self.principal > 0 && now >= self.term_end + DIAMOND_GRACE_S
    }
    /// D4-H1 floor (q64 lamports per base unit) for any forced sale of this loan: the price
    /// at which the remaining lot pays the remaining payoff; after a surrender, that price
    /// frozen at surrender.
    pub fn floor_q64(&self) -> Result<u128> {
        if self.status == DiamondStatus::Surrendered {
            return Ok(self.recovery_floor_q64);
        }
        diamond_floor_q64(diamond_payoff(self.principal, self.penalty_bps as u64)?, self.collateral)
    }
    /// Termination bound (D4-M1): the last round runs until `defaulted_at + 7 d + one round`.
    /// A final round still runs its full AUCTION_TAIL_S (R7-I1), so while one runs its own end
    /// is the bound if later. It never resets, and no auction starts past the bound.
    pub fn default_ends_at(&self) -> i64 {
        let bound = self.defaulted_at + DIAMOND_FINAL_AFTER_S + AUCTION_TAIL_S;
        if self.status == DiamondStatus::Auction && self.auction_final {
            bound.max(self.auction.start_ts + AUCTION_TAIL_S)
        } else {
            bound
        }
    }
    /// A round starting at `start` is the final one when it would still be running at
    /// `defaulted_at + 7 d` (R8-I1): the round that straddles 7 d is final, so a reset just
    /// before 7 d cannot leave a seconds-long window to open the final round. A round started
    /// earlier ends ≥ 600 s before the bound, which leaves a full window for the next one.
    pub fn round_is_final(&self, start: i64) -> bool {
        start + AUCTION_TAIL_S > self.defaulted_at + DIAMOND_FINAL_AFTER_S
    }
    /// The default has run its course with a lot unsold: `settle_diamond` surrenders it.
    pub fn surrenderable(&self, now: i64) -> bool {
        self.in_default() && now >= self.default_ends_at() && self.principal > 0 && self.collateral > 0
    }
    /// D4-L3: the slice sale is stalled (no slice of this loan for DIAMOND_STALL_S).
    pub fn stalled(&self, now: i64) -> bool {
        now - self.defaulted_at.max(self.last_slice_ts) >= DIAMOND_STALL_S
    }
    /// Accrue the grace fee on the remaining principal from the last accrual (or maturity)
    /// to min(now, maturity + grace). Nothing accrues before maturity or after the grace.
    pub fn accrue_grace(&mut self, now: i64) -> Result<()> {
        let from = self.grace_ts.max(self.term_end);
        let to = now.min(self.term_end + DIAMOND_GRACE_S);
        if to > from {
            self.grace_fee_due = add(self.grace_fee_due, diamond_grace_fee(self.principal, self.fee_bps_7d, to - from)?)?;
            self.grace_ts = to;
        }
        Ok(())
    }
    /// Lender share of the fee earned by `now`: linear from open to maturity, and all of it
    /// once the loan is no longer Active (repaid in full, or defaulted after maturity).
    pub fn fee_earned(&self, now: i64) -> Result<u64> {
        if self.status != DiamondStatus::Active || now >= self.term_end {
            return Ok(self.fee_lender);
        }
        let span = (self.term_end - self.opened_at).max(1) as u128;
        to_u64(mul_div_floor(self.fee_lender as u128, (now - self.opened_at).max(0) as u128, span)?)
    }
}

#[macro_export]
macro_rules! dloan_seeds {
    ($loan:expr) => {
        &[
            $crate::constants::SEED_DLOAN,
            $loan.borrower.as_ref(),
            $loan.mint.as_ref(),
            &$loan.loan_id.to_le_bytes(),
            &[$loan.bump],
        ]
    };
}

/// Upfront fee: max(fee_min, ⌈P · fee_bps_7d · days / (7 · 1e4)⌉) (§3.6.1).
pub fn diamond_fee(principal: u64, fee_bps_7d: u16, fee_min: u64, days: u16) -> Result<u64> {
    let pro = mul_div_ceil(principal as u128, fee_bps_7d as u128 * days as u128, 7 * BPS as u128)?;
    Ok(to_u64(pro)?.max(fee_min))
}

/// Grace fee for `dt` seconds inside the grace period: the daily fee rate × 1.5
/// (GRACE_RATE_MULT_BPS, as Flex grace interest), pro-rata:
/// ⌈P · fee_bps_7d · 1.5 · dt / (7 · 86 400 · 1e4)⌉.
pub fn diamond_grace_fee(principal: u64, fee_bps_7d: u16, dt: i64) -> Result<u64> {
    if dt <= 0 || principal == 0 {
        return Ok(0);
    }
    let num = fee_bps_7d as u128 * GRACE_RATE_MULT_BPS as u128 * dt as u128;
    to_u64(mul_div_ceil(principal as u128, num, 7 * DAY as u128 * BPS as u128 * BPS as u128)?)
}

/// How `amount` lamports paid toward a Diamond debt are split. With `pi_bps` = 0 (before
/// a default) everything repays debt. In default: penalty = min(P·π/(1+π), D·π) as in
/// §6.8 step 4, keeper 1/5 (to insurance when `keeper` is false), insurance 2/5,
/// lenders the rest; then debt; then surplus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiamondSplit {
    pub penalty: u64,
    pub keeper_fee: u64,
    pub insurance_fee: u64,
    pub lender_fee: u64,
    pub debt_repaid: u64,
    pub surplus: u64,
}

pub fn diamond_split(amount: u64, debt: u64, pi_bps: u64, keeper: bool) -> Result<DiamondSplit> {
    let (pen, k, i, l) = if pi_bps == 0 { (0, 0, 0, 0) } else { crate::risk::penalty_split(amount, debt, pi_bps)? };
    let avail = amount - pen;
    let debt_repaid = avail.min(debt);
    let (keeper_fee, insurance_fee) = if keeper { (k, i) } else { (0, i + k) };
    Ok(DiamondSplit { penalty: pen, keeper_fee, insurance_fee, lender_fee: l, debt_repaid, surplus: avail - debt_repaid })
}

/// What settles a Diamond debt in default: ⌈D·(1e4 + π)/1e4⌉.
pub fn diamond_payoff(debt: u64, pi_bps: u64) -> Result<u64> {
    to_u64(mul_div_ceil(debt as u128, (BPS + pi_bps) as u128, BPS as u128)?)
}

/// Dislocation brake (§3.6.1, 11 §7): a slice may sell only while
/// p_mid ≥ (1 − X)·max(TWAP30, TWAP_2m). Returns the reference used.
pub fn brake_ref(twap30: u128, twap_conf: Option<u128>) -> u128 {
    twap30.max(twap_conf.unwrap_or(0))
}
pub fn brake_clear(p_mid: u128, reference: u128) -> bool {
    p_mid.saturating_mul(BPS as u128) >= reference.saturating_mul((BPS - DIAMOND_BRAKE_BPS) as u128)
}

/// D4-H1 floor: ⌈payoff · 2^64 / collateral⌉, the price at which the whole remaining lot
/// pays the remaining payoff. A sale at or above it leaves the next floor no higher, so no
/// forced sale ever books a shortfall. With LTV ≤ 25% at P_orig and π ≤ 8% it is at most
/// 27% of the price at open (26.25% at π = 5%), lower as the debt is repaid.
pub fn diamond_floor_q64(payoff: u64, collateral: u64) -> Result<u128> {
    if collateral == 0 {
        return Ok(0);
    }
    mul_div_ceil(payoff as u128, Q64, collateral as u128)
}

/// Least lamports `tokens` may fetch at `floor_q64`: ⌈tokens · floor / 2^64⌉.
pub fn floor_proceeds(tokens: u64, floor_q64: u128) -> Result<u64> {
    to_u64(mul_div_ceil(tokens as u128, floor_q64, Q64)?)
}

/// Auction price after `elapsed` seconds of a round: linear to the 50% cusp, never below
/// `floor_q64` (D4-M1: the final round too, so a lot never goes for 0).
pub fn diamond_auction_price(start_q64: u128, elapsed: i64, floor_q64: u128) -> Result<u128> {
    let e = elapsed.clamp(0, AUCTION_TAIL_S) as u128;
    let decay = AUCTION_CUSP_BPS as u128 * e / AUCTION_TAIL_S as u128;
    Ok(mul_div_floor(start_q64, BPS as u128 - decay, BPS as u128)?.max(floor_q64))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R7-I1: a reset at 7 d − 1 s used to leave the final round 1 s; it now runs a full round.
    #[test]
    fn late_final_round_runs_a_full_round() {
        let mut l: DiamondLoan = AnchorDeserialize::deserialize(&mut &vec![0u8; DiamondLoan::INIT_SPACE][..]).unwrap();
        (l.defaulted_at, l.principal, l.collateral) = (1_000, 1, 1);
        let bound = 1_000 + DIAMOND_FINAL_AFTER_S + AUCTION_TAIL_S;
        l.status = DiamondStatus::Defaulted;
        assert_eq!(l.default_ends_at(), bound);
        // the first bid after the non-final round expired opens the final round at bound − 1
        l.status = DiamondStatus::Auction;
        (l.auction.start_ts, l.auction_final) = (bound - 1, true);
        assert_eq!(l.default_ends_at(), bound - 1 + AUCTION_TAIL_S);
        assert!(!l.surrenderable(bound));
        assert!(l.surrenderable(bound - 1 + AUCTION_TAIL_S));
        // a final round opened right at 7 d keeps the bound
        l.auction.start_ts = 1_000 + DIAMOND_FINAL_AFTER_S;
        assert_eq!(l.default_ends_at(), bound);
    }

    /// R8-I1: the round that would still run at 7 d is the final one, so a round reset just
    /// before 7 d is final (and runs its full 600 s); a round that ends by 7 d is not.
    #[test]
    fn the_round_straddling_seven_days_is_final() {
        let mut l: DiamondLoan = AnchorDeserialize::deserialize(&mut &vec![0u8; DiamondLoan::INIT_SPACE][..]).unwrap();
        l.defaulted_at = 1_000;
        let seven = 1_000 + DIAMOND_FINAL_AFTER_S;
        assert!(!l.round_is_final(seven - AUCTION_TAIL_S), "ends exactly at 7 d: the next round can still open for 600 s");
        assert!(l.round_is_final(seven - AUCTION_TAIL_S + 1));
        assert!(l.round_is_final(seven - 1));
        assert!(l.round_is_final(seven));
    }

    #[test]
    fn fee_is_pro_rated_with_a_minimum() {
        // 10 SOL, 0.5%/7 d: 7 d = 0.05 SOL, 1 d = ⌈0.05/7⌉ SOL
        assert_eq!(diamond_fee(10 * LAMPORTS_PER_SOL, 50, DIAMOND_FEE_MIN_LAMPORTS, 7).unwrap(), 50_000_000);
        assert_eq!(diamond_fee(10 * LAMPORTS_PER_SOL, 50, DIAMOND_FEE_MIN_LAMPORTS, 1).unwrap(), 7_142_858);
        // minimum binds on small loans
        assert_eq!(diamond_fee(MIN_PRINCIPAL, 50, DIAMOND_FEE_MIN_LAMPORTS, 1).unwrap(), DIAMOND_FEE_MIN_LAMPORTS);
    }

    #[test]
    fn grace_fee_is_one_and_a_half_daily_rates_pro_rata() {
        // 10 SOL at 0.5%/7 d: a day is 1/7 of 0.05 SOL; grace costs 1.5× that per day
        let day = diamond_grace_fee(10 * LAMPORTS_PER_SOL, 50, DAY).unwrap();
        assert_eq!(day, 10_714_286);
        assert_eq!(diamond_grace_fee(10 * LAMPORTS_PER_SOL, 50, DAY / 2).unwrap(), 5_357_143);
        assert_eq!(diamond_grace_fee(10 * LAMPORTS_PER_SOL, 50, 0).unwrap(), 0);
        // accrual stops at maturity + grace and starts at maturity
        let mut l: DiamondLoan = DiamondLoan::try_deserialize_unchecked(&mut &vec![0u8; 8 + DiamondLoan::INIT_SPACE][..]).unwrap();
        (l.principal, l.fee_bps_7d, l.term_end) = (10 * LAMPORTS_PER_SOL, 50, 1_000_000);
        l.accrue_grace(999_000).unwrap();
        assert_eq!(l.grace_fee_due, 0);
        l.accrue_grace(1_000_000 + DAY / 2).unwrap();
        l.accrue_grace(1_000_000 + 5 * DAY).unwrap();
        assert_eq!(l.grace_fee_due, 2 * 5_357_143);
        l.accrue_grace(1_000_000 + 6 * DAY).unwrap();
        assert_eq!(l.grace_fee_due, 2 * 5_357_143);
    }

    #[test]
    fn split_before_default_has_no_penalty() {
        let s = diamond_split(70, 100, 0, true).unwrap();
        assert_eq!(s, DiamondSplit { debt_repaid: 70, ..Default::default() });
    }

    #[test]
    fn split_in_default_matches_flex_penalty_and_sums() {
        let d = 1_000_000_000u64;
        let pay = diamond_payoff(d, 500).unwrap();
        for keeper in [true, false] {
            let s = diamond_split(pay, d, 500, keeper).unwrap();
            assert_eq!(s.penalty + s.debt_repaid + s.surplus, pay);
            assert_eq!(s.keeper_fee + s.insurance_fee + s.lender_fee, s.penalty);
            assert_eq!(s.debt_repaid, d);
            assert_eq!(s.penalty, d / 20);
            assert!(s.surplus <= 1);
            if !keeper {
                assert_eq!(s.keeper_fee, 0);
            }
        }
    }

    #[test]
    fn brake_blocks_ten_percent_dislocations() {
        let r = 1_000_000_000u128;
        assert!(brake_clear(r * 91 / 100, r));
        assert!(brake_clear(r * 90 / 100, r));
        assert!(!brake_clear(r * 90 / 100 - 1, r));
        // a fresh dump in the fast TWAP also raises the reference
        assert_eq!(brake_ref(r / 2, Some(r)), r);
    }

    #[test]
    fn auction_never_goes_below_the_floor() {
        let s = 1u128 << 64;
        assert_eq!(diamond_auction_price(s, 0, 0).unwrap(), s);
        assert_eq!(diamond_auction_price(s, AUCTION_TAIL_S, 0).unwrap(), s / 2);
        assert_eq!(diamond_auction_price(s, 10 * AUCTION_TAIL_S, 0).unwrap(), s / 2);
        assert_eq!(diamond_auction_price(s, AUCTION_TAIL_S, s * 3 / 4).unwrap(), s * 3 / 4);
    }

    /// The payoff floor: selling `t` of `c` tokens at ≥ the floor never raises the next
    /// floor, so a sequence of sales at the floor ends with the payoff paid.
    #[test]
    fn floor_never_rises_after_a_sale_at_the_floor() {
        let (mut c, mut payoff) = (1_000_000_007u64, 262_500_013u64);
        let mut f = diamond_floor_q64(payoff, c).unwrap();
        for t in [1u64, 999, 123_456_789, 500_000_000] {
            let got = floor_proceeds(t, f).unwrap();
            assert!(got as u128 * Q64 >= t as u128 * f);
            c -= t;
            payoff = payoff.saturating_sub(got);
            let f2 = diamond_floor_q64(payoff, c).unwrap();
            assert!(f2 <= f, "floor rose {f} → {f2}");
            f = f2;
        }
        // the whole rest at the floor pays the rest of the payoff
        assert!(floor_proceeds(c, f).unwrap() >= payoff);
        // at 25% LTV and π = 5% the floor is 26.25% of P_orig
        let p_orig = 3u128 << 60;
        let coll = 4_000_000u64;
        let debt = to_u64(mul_div_floor(coll as u128, p_orig, Q64).unwrap() / 4).unwrap();
        let fl = diamond_floor_q64(diamond_payoff(debt, 500).unwrap(), coll).unwrap();
        assert!((fl * 10_000 / p_orig).abs_diff(2_625) <= 1);
    }

    #[test]
    fn book_cap_is_a_share_of_pool_capital() {
        let b = DiamondBook { principal: 150, book_cap_bps: 2_000, loans_opened: 0, loans_defaulted: 0, fees_total: 0, losses_total: 0, unearned: 0, bump: 0 };
        assert!(b.fits(50, 1_000).unwrap());
        assert!(!b.fits(51, 1_000).unwrap());
    }

    /// A genuine crash held at fraction q of the old price: the clamped TWAP30 follows at
    /// most −10% per 60 s sample, so the brake holds for a while. Down to −90% it releases
    /// within 6 h; at −99% it releases about when the 12 h stuck bound opens the auction.
    #[test]
    fn brake_hold_is_bounded_by_the_stuck_bound() {
        use crate::state::Oracle;
        let p0 = 1u128 << 64;
        let mut last = 0;
        for q_bps in [8_000u128, 5_000, 1_000, 100] {
            let mut o: Box<Oracle> = Box::new(anchor_lang::__private::bytemuck::Zeroable::zeroed());
            let (mut slot, mut ts) = (1u64, 1_000_000i64);
            o.init(Pubkey::new_unique(), slot, ts, p0, p0);
            for _ in 0..40 {
                slot += 150;
                ts += 60;
                o.observe(slot, ts, p0).unwrap();
            }
            let p = p0 * q_bps / BPS as u128;
            let t0 = ts;
            let released = loop {
                slot += 150;
                ts += 60;
                o.observe(slot, ts, p).unwrap();
                let twap = o.twap(TWAP30_S, slot + 1).unwrap();
                if brake_clear(p, brake_ref(twap, None)) {
                    break ts - t0;
                }
                assert!(ts - t0 < 2 * DIAMOND_AUCTION_AFTER_S, "q = {q_bps} bps: brake still on after 24 h");
            };
            println!("brake release after a crash to {q_bps} bps: {} min", released / 60);
            assert!(released > last, "deeper crashes hold the brake longer");
            // measured: −20% 26 min, −50% 100 min, −90% 355 min, −99% 721 min. Up to −90%
            // the slices resume well before the stuck bound; at −99% the brake and the
            // 12 h auction bound meet, so the default never waits on the brake alone.
            let bound = if q_bps >= 1_000 { 6 * HOUR } else { DIAMOND_AUCTION_AFTER_S + 600 };
            assert!(released <= bound, "q = {q_bps} bps: brake held {released} s");
            last = released;
        }
    }
}
