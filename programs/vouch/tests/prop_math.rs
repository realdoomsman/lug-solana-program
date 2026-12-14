//! Host-only property tests over the program's pure math: `vouch::math`,
//! `vouch::state::pool::Pool`, `vouch::ledger`, `vouch::risk` and
//! `vouch::state::loan::owed`. Each property checks the code against an
//! independent reference (a 32-bit-limb 256-bit integer, or a running ledger),
//! not against a copy of the same formula.
use anchor_lang::{AccountDeserialize, Space};
use proptest::prelude::*;
use vouch::constants::*;
use vouch::ledger::{apply_payment, distribute, SaleMode};
use vouch::math::*;
use vouch::pump::{Fees, PoolSnapshot};
use vouch::risk::*;
use vouch::state::loan::owed;
use vouch::state::pool::{Pool, RateParams, Tranche, WithdrawQueue, JUNIOR, SENIOR};
use vouch::{Loan, LoanStatus, Market};

// ------------------------------------------------------------------ 256-bit reference
/// Unsigned 256-bit integer as (hi, lo). Built from 32-bit limbs, so it shares no
/// code path with the program's 64-bit `mul_wide` / restoring division.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct U256 {
    hi: u128,
    lo: u128,
}

impl U256 {
    fn mul(a: u128, b: u128) -> Self {
        let limbs = |x: u128| [x as u32, (x >> 32) as u32, (x >> 64) as u32, (x >> 96) as u32];
        let (a, b) = (limbs(a), limbs(b));
        let mut acc = [0u64; 8];
        for i in 0..4 {
            let mut carry = 0u64;
            for j in 0..4 {
                let t = acc[i + j] + (a[i] as u64) * (b[j] as u64) + carry;
                acc[i + j] = t & 0xffff_ffff;
                carry = t >> 32;
            }
            acc[i + 4] += carry;
        }
        let word = |k: usize| (acc[k] as u128) | ((acc[k + 1] as u128) << 32) | ((acc[k + 2] as u128) << 64) | ((acc[k + 3] as u128) << 96);
        U256 { hi: word(4), lo: word(0) }
    }
    fn add(self, x: u128) -> Self {
        let (lo, c) = self.lo.overflowing_add(x);
        U256 { hi: self.hi + c as u128, lo }
    }
    /// d · 2^128
    fn shl128(d: u128) -> Self {
        U256 { hi: d, lo: 0 }
    }
}

/// u128 values spread over every magnitude, with the edges.
fn wide() -> impl Strategy<Value = u128> {
    prop_oneof![
        3 => any::<u128>(),
        2 => 0u128..=u64::MAX as u128,
        2 => 0u128..1_000_000,
        1 => (0u32..128).prop_map(|s| 1u128 << s),
        1 => (0u32..128).prop_map(|s| (1u128 << s) - 1),
        1 => Just(u128::MAX),
        1 => Just(0u128),
    ]
}

fn pool() -> Pool {
    Pool {
        tranches: [Tranche { assets: 0, shares: 0 }; 2],
        idle_lamports: 0,
        total_principal: 0,
        acc_a: 0,
        acc_b: 0,
        last_accrual_ts: 0,
        accrual_carry: 0,
        lender_share_bps: 8_500,
        insurance_share_bps: 1_000,
        treasury_share_bps: 500,
        rate: RateParams { u_opt_bps: 6_000, slope1_bps: 1_000, slope2_bps: 8_000, l1_base_bps: 2_400, l2_base_bps: 3_600 },
        util_cap_bps: 8_500,
        junior_min_bps: 2_000,
        junior_weight_bps: 20_000,
        queue: WithdrawQueue::default(),
        insurance_target_lamports: 0,
        largest_token_cap: 0,
        bad_debt_total: 0,
        interest_earned_total: 0,
        junior_epoch: 0,
        vault_bump: 0,
        insurance_bump: 0,
        treasury_bump: 0,
        bump: 0,
        young_debt: 0,
        fresh_bump: 0,
        fresh_sweep_bps: 0,
        fresh_last_sweep_ts: 0,
    }
}

fn zeroed<T: AccountDeserialize + Space>() -> T {
    T::try_deserialize_unchecked(&mut &vec![0u8; 8 + T::INIT_SPACE][..]).unwrap()
}

/// price(a1/s1) ≥ price(a0/s0), exact by cross-multiplication.
fn price_ge(a1: u128, s1: u128, a0: u128, s0: u128) -> bool {
    U256::mul(a1, s0) >= U256::mul(a0, s1)
}

const INTEREST_DENOM: u128 = BPS as u128 * SECONDS_PER_YEAR as u128;

/// mul_div_floor / mul_div_ceil against the 256-bit reference, overflow detection included.
fn check_mul_div(a: u128, b: u128, d: u128) -> Result<(), TestCaseError> {
    let ab = U256::mul(a, b);
    let f = mul_div_floor(a, b, d);
    let c = mul_div_ceil(a, b, d);
    if d == 0 {
        prop_assert!(f.is_err() && c.is_err());
        return Ok(());
    }
    // floor fits in u128 iff a·b < d·2^128
    let floor_fits = ab < U256::shl128(d);
    prop_assert_eq!(f.is_ok(), floor_fits, "floor overflow detection a={} b={} d={}", a, b, d);
    if let Ok(q) = f {
        // q·d ≤ a·b < q·d + d  ⇔  q = ⌊a·b/d⌋
        let qd = U256::mul(q, d);
        prop_assert!(qd <= ab && ab < qd.add(d), "floor wrong a={} b={} d={} q={}", a, b, d, q);
    }
    // ceil fits iff a·b ≤ (2^128−1)·d
    let ceil_fits = ab <= U256::mul(u128::MAX, d);
    prop_assert_eq!(c.is_ok(), ceil_fits, "ceil overflow detection a={} b={} d={}", a, b, d);
    if let Ok(q) = c {
        // q−1 < a·b/d ≤ q  ⇔  a·b ≤ q·d < a·b + d
        let qd = U256::mul(q, d);
        prop_assert!(qd >= ab && qd < ab.add(d), "ceil wrong a={} b={} d={} q={}", a, b, d, q);
    }
    // floor ≤ exact ≤ ceil, equal iff exact division
    if let (Ok(lo), Ok(hi)) = (f, c) {
        let exact = U256::mul(lo, d) == ab;
        prop_assert!(lo <= hi && hi - lo <= 1);
        prop_assert_eq!(lo == hi, exact);
    }
    Ok(())
}

fn config() -> ProptestConfig {
    // 2,000 cases by default; PROPTEST_CASES scales it up
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2_000);
    ProptestConfig { cases, ..ProptestConfig::default() }
}

proptest! {
    #![proptest_config(config())]

    // ------------------------------------------------------------- math
    #[test]
    fn mul_div_matches_wide_reference(a in wide(), b in wide(), d in wide()) {
        check_mul_div(a, b, d)?;
    }

    /// The 256-bit slow path with tiny remainders: (d+r1)(d+r2) ≡ r1·r2 (mod d), so
    /// remainders 0, 1, 2, … are hit exactly where random inputs almost never land.
    #[test]
    fn mul_div_wide_path_small_remainders(d in (1u128 << 64)..=(1u128 << 126), r1 in 0u128..4, r2 in 0u128..4) {
        check_mul_div(d + r1, d + r2, d)?;
        check_mul_div(d + r1, d + r2, d + 1)?;
    }

    #[test]
    fn isqrt_is_exact(x in wide()) {
        let r = isqrt(x);
        prop_assert!(r.checked_mul(r).is_some_and(|r2| r2 <= x), "r²>x for x={x} r={r}");
        match (r + 1).checked_mul(r + 1) {
            Some(r2) => prop_assert!(x < r2, "(r+1)² ≤ x for x={x} r={r}"),
            None => {} // (r+1)² ≥ 2^128 > x
        }
    }

    #[test]
    fn bps_rounding_brackets_exact(x in any::<u64>(), bps in 0u64..=20_000) {
        let exact = x as u128 * bps as u128;
        if let (Ok(f), Ok(c)) = (bps_floor(x, bps), bps_ceil(x, bps)) {
            prop_assert!(f as u128 * 10_000 <= exact && exact < (f as u128 + 1) * 10_000);
            prop_assert!(c as u128 * 10_000 >= exact && (c as u128) * 10_000 < exact + 10_000);
        }
    }

    // ------------------------------------------------------------- pool
    #[test]
    fn deposit_round_trip_never_creates_value(
        assets in 1u128..=1u128 << 70,
        shares in 1u128..=1u128 << 70,
        t in 0usize..2,
        x in 1u64..=1u64 << 60,
    ) {
        let mut p = pool();
        p.tranches[t] = Tranche { assets, shares };
        p.idle_lamports = u64::MAX / 2;
        let s = p.shares_for_deposit(t, x).unwrap();
        // value of the new shares in the pre-deposit pool and in the post-deposit pool
        prop_assert!(p.shares_value(t, s).unwrap() <= x);
        let price0 = (p.tranches[t].assets, p.tranches[t].shares);
        p.mint_shares(t, x, s).unwrap();
        let back = p.shares_value(t, s).unwrap();
        prop_assert!(back <= x, "deposit {x} → {s} shares → withdraw {back}");
        p.burn_shares(t, back, s).unwrap();
        // existing holders never lose to the round trip
        prop_assert!(price_ge(p.tranches[t].assets, p.tranches[t].shares, price0.0, price0.1));
    }

    #[test]
    fn pool_ops_conserve_assets(ops in prop::collection::vec(pool_op(), 1..80)) {
        run_pool_ops(&ops)?;
    }

    // ------------------------------------------------------------- loan / ledger
    #[test]
    fn owed_rounds_up_and_grows(
        principal in 0u64..=1u64 << 50,
        rate in 0u32..=20_000,
        t0 in 0i64..=1_000_000,
        term in 0i64..=90 * DAY,
        dt in 0i64..=200 * DAY,
        dt2 in 0i64..=DAY,
    ) {
        let term_end = t0 + term;
        let now = t0 + dt;
        let o = owed(principal, rate, t0, term_end, now).unwrap();
        let pr = principal as u128 * rate as u128;
        // base interest is the ceiling of P·r·dt/(1e4·Y)
        let exact = U256::mul(pr, dt as u128);
        prop_assert!(U256::mul(o.base_interest as u128, INTEREST_DENOM) >= exact);
        prop_assert!(U256::mul(o.base_interest as u128, INTEREST_DENOM) < exact.add(INTEREST_DENOM));
        if now <= term_end {
            prop_assert_eq!(o.extra_interest, 0);
        }
        prop_assert_eq!(o.principal, principal);
        let later = owed(principal, rate, t0, term_end, now + dt2).unwrap();
        prop_assert!(later.debt() >= o.debt() && later.base_interest >= o.base_interest);
    }

    #[test]
    fn payment_interest_first_never_overpays(
        principal in MIN_PRINCIPAL..=1u64 << 45,
        rate in 1_000u32..=10_000,
        term_days in 1i64..=60,
        now_s in 0i64..=90 * DAY,
        pay_frac in 0u64..=25_000,
        dust in 0u64..=3,
    ) {
        let (mut p, mut m, mut l) = (pool(), zeroed::<Market>(), zeroed::<Loan>());
        p.mint_shares(SENIOR, 1u64 << 50, 1u128 << 50).unwrap();
        p.mint_shares(JUNIOR, 1u64 << 48, 1u128 << 48).unwrap();
        p.idle_lamports -= principal;
        p.add_loan(principal, rate, 0).unwrap();
        m.total_debt = principal;
        m.open_loans = 1;
        l.principal = principal;
        l.rate_bps = rate;
        l.term_end = term_days * DAY;
        l.status = LoanStatus::Active;
        p.accrue(now_s).unwrap();

        let o = l.owed(now_s).unwrap();
        let debt = o.debt();
        let amount = (debt as u128 * pay_frac as u128 / 10_000) as u64 + dust;
        let (assets0, idle0) = (p.total_assets(), p.idle_lamports);
        let out = apply_payment(&mut p, &mut m, &mut l, amount, now_s).unwrap();

        prop_assert_eq!(out.paid, amount.min(debt), "pays min(amount, debt)");
        prop_assert!(out.paid <= debt);
        prop_assert_eq!(out.old_debt, debt);
        // interest first: base, then grace surcharge, then principal
        prop_assert_eq!(out.interest_paid, out.paid.min(o.interest()));
        prop_assert_eq!(out.principal_paid, out.paid - out.interest_paid);
        if out.principal_paid > 0 {
            prop_assert_eq!(out.interest_paid, o.interest());
        }
        prop_assert_eq!(out.new_principal, debt - out.paid);
        prop_assert_eq!(l.principal, out.new_principal);
        prop_assert_eq!(l.status == LoanStatus::Repaid, out.new_principal == 0);
        prop_assert_eq!(l.owed(now_s).unwrap().debt(), out.new_principal, "re-anchored: no interest at t0");
        prop_assert_eq!(p.total_principal, out.new_principal as u128);
        prop_assert_eq!(p.acc_a, out.new_principal as u128 * rate as u128);
        prop_assert_eq!(m.total_debt, out.new_principal);
        // protocol takes at most 15% of interest paid (lenders ≥ 85%), rounding in lenders' favour
        let protocol = out.to_insurance + out.to_treasury;
        prop_assert!(protocol as u128 * 10_000 <= out.interest_paid as u128 * 1_500 + 2 * 10_000);
        prop_assert_eq!(p.idle_lamports, idle0 + out.paid - protocol);
        // lenders are credited the unaccrued part of capitalised base interest, all of the
        // capitalised surcharge and the lender share of the surcharge paid
        let base_paid = out.paid.min(o.base_interest);
        let extra_paid = (out.paid - base_paid).min(o.extra_interest);
        let cap_base = (o.base_interest - base_paid) as u128;
        let cap_extra = (o.extra_interest - extra_paid) as u128;
        let l_e = extra_paid as u128 * 8_500 / 10_000;
        let booked = l_e + cap_base - cap_base * 8_500 / 10_000 + cap_extra;
        prop_assert_eq!(p.total_assets(), assets0 + booked);
    }

    #[test]
    fn liquidation_distribution_sums(
        principal in MIN_PRINCIPAL..=1u64 << 42,
        now_s in 0i64..=30 * DAY,
        proceeds_frac in 0u64..=30_000,
        pi in 0u64..=800,
    ) {
        let (mut p, mut m, mut l) = (pool(), zeroed::<Market>(), zeroed::<Loan>());
        p.mint_shares(SENIOR, 1u64 << 50, 1u128 << 50).unwrap();
        p.mint_shares(JUNIOR, 1u64 << 48, 1u128 << 48).unwrap();
        p.idle_lamports -= principal;
        p.add_loan(principal, 3_000, 0).unwrap();
        m.total_debt = principal;
        l.principal = principal;
        l.rate_bps = 3_000;
        l.term_end = 30 * DAY;
        l.status = LoanStatus::Liquidating;
        p.accrue(now_s).unwrap();
        let debt = l.owed(now_s).unwrap().debt();
        let proceeds = (debt as u128 * proceeds_frac as u128 / 10_000) as u64;
        let d = distribute(&mut p, &mut m, &mut l, proceeds, now_s, SaleMode::Liquidation { pi_bps: pi }).unwrap();
        prop_assert_eq!(d.penalty + d.payment.paid + d.surplus, proceeds);
        prop_assert_eq!(d.keeper_fee + d.insurance_fee + d.lender_fee, d.penalty);
        prop_assert!(d.payment.paid <= debt);
        prop_assert!(d.surplus == 0 || d.payment.new_principal == 0, "surplus only once debt is cleared");
        prop_assert!(d.penalty as u128 * 10_000 <= debt as u128 * pi as u128);
    }

    // ------------------------------------------------------------- risk
    #[test]
    fn max_principal_is_floor_of_ltv_c_p(
        ltv in 0u64..=10_000,
        // realistic books (≤ 1e15 units, ≤ ~2^16 lamports per unit) so most cases stay
        // below the u64 saturation, plus the full range
        c in prop_oneof![0u64..=1_000_000_000_000_000, any::<u64>()],
        p in prop_oneof![0u128..=1u128 << 64, 0u128..=1u128 << 80, 0u128..=1u128 << 110],
    ) {
        let mp = max_principal(ltv, c, p).unwrap();
        let num = U256::mul(c as u128 * ltv as u128, p);
        let den = (BPS as u128) << 64;
        // mp·den ≤ ltv·c·p (never above the exact limit)
        prop_assert!(U256::mul(mp as u128, den) <= num);
        if mp < u64::MAX {
            prop_assert!(U256::mul(mp as u128 + 1, den) > num, "not the floor");
        }
    }

    #[test]
    fn ltv_eff_never_above_cap(
        ltv0 in 0u16..=MAX_LTV0_BPS,
        insider in 0u16..=BPS as u16,
        base in 1_000_000u64..=1u64 << 52,
        supply_mult in 1u64..=20,
        c_frac in 1u64..=1_000,
        fee in 0u64..=600,
    ) {
        let mut m = zeroed::<Market>();
        m.insider_bps = insider;
        let jb = m.jb_applies();
        let snap = PoolSnapshot {
            base,
            supply: base.saturating_mul(supply_mult),
            fees: Fees { lp_bps: fee / 3, protocol_bps: fee / 3, creator_bps: 0 },
            cre_bps_worst: fee - 2 * (fee / 3),
            ..Default::default()
        };
        let c = (base as u128 * c_frac as u128 / 10_000).max(1) as u64;
        if let Ok(l) = ltv0_eff(ltv0, jb, &snap, insider, c) {
            prop_assert!(l <= MAX_LTV0_BPS as u64 && l <= ltv0 as u64);
            prop_assert_eq!(jb, insider >= INSIDER_JB_BPS);
            if jb {
                let j = jump_bound_bps(snap.base, snap.supply, insider, c, snap.all_in_fee_bps_worst()).unwrap().unwrap();
                prop_assert!(l <= j);
            }
        }
    }

    #[test]
    fn p_orig_below_exit_twap_and_stable(
        base in 1_000_000_000u64..=1u64 << 52,
        quote in 1_000_000_000u64..=1u64 << 46,
        vqr in 0u64..=1u64 << 40,
        lp in 0u64..=100, pro in 0u64..=100, cre in 0u64..=300,
        creator in any::<bool>(),
        c_frac in 1u64..=1_000,
        twap_bps in 5_000u64..=15_000,
        stable_bps in 5_000u64..=15_000,
    ) {
        let snap = PoolSnapshot {
            base,
            quote_vault: quote,
            qe: quote as u128 + vqr as u128,
            r_real: quote,
            fees: Fees { lp_bps: lp, protocol_bps: pro, creator_bps: cre },
            cre_bps_live: cre,
            cre_bps_worst: cre.max(300),
            has_coin_creator: creator,
            ..Default::default()
        };
        let p_mid = snap.p_mid_q64().unwrap();
        let twap = p_mid * twap_bps as u128 / 10_000;
        let stable = p_mid * stable_bps as u128 / 10_000;
        let c = (base as u128 * c_frac as u128 / 10_000).max(1) as u64;
        let Ok(ev) = snap.quote_sell_worst(c) else { return Ok(()) };
        let po = p_orig(&snap, c, p_mid, twap, stable).unwrap();
        let p_exit = mul_div_floor(ev as u128, Q64, c as u128).unwrap();
        // κ = p_exit / p_mid ≤ 1
        prop_assert!(p_exit <= p_mid, "exit price above mid");
        prop_assert!(po <= p_exit);
        prop_assert!(po <= mul_div_floor(p_exit, twap, p_mid).unwrap(), "P_orig > κ·TWAP30");
        prop_assert!(po <= mul_div_floor(p_exit, stable, p_mid).unwrap(), "P_orig > κ·P_stable");
        prop_assert!(po <= twap && po <= stable);
    }

    #[test]
    fn ltv_ceil_at_least_exact(debt in any::<u64>(), value in any::<u64>()) {
        let v = ltv_ceil(debt, value);
        if value == 0 {
            prop_assert_eq!(v, if debt == 0 { 0 } else { u64::MAX });
            return Ok(());
        }
        let need = debt as u128 * BPS as u128;
        prop_assert!(v == u64::MAX || v as u128 * value as u128 >= need, "ltv_ceil below exact");
        if v > 0 && v < u64::MAX {
            prop_assert!((v as u128 - 1) * (value as u128) < need, "not the ceiling");
        }
        prop_assert!(v >= ltv_bps(debt, value));
    }

    #[test]
    fn manipulation_cap_monotonic(
        r in 0u64..=(1u64 << 62) / (2 * MANIP_CAP_MULT as u64), dr in 0u64..=1u64 << 40,
        f in 0u64..=10_000, df in 0u64..=1_000,
        k in 0u16..=MAX_MANIP_K_BPS, dk in 0u16..=1_000,
    ) {
        let lo = manipulation_cap(r, f, k).unwrap();
        let hi = manipulation_cap(r + dr, f + df, k.saturating_add(dk)).unwrap();
        prop_assert!(lo <= hi);
        prop_assert!(lo <= manipulation_cap(r + dr, f, k).unwrap());
        prop_assert!(lo <= manipulation_cap(r, f + df, k).unwrap());
        prop_assert!(lo <= manipulation_cap(r, f, k.saturating_add(dk)).unwrap());
        prop_assert!(lo as u128 * (BPS * BPS) as u128 <= r as u128 * f as u128 * k as u128 * MANIP_CAP_MULT);
    }

    #[test]
    fn dislocation_gain_monotonic(
        proceeds in any::<u64>(), dp in 0u64..=1u64 << 40,
        p_mid in 1u128..=1u128 << 96, dm in 0u128..=1u128 << 80,
        anchor_mult in 0u128..=1u128 << 20, da in 0u128..=1u128 << 80,
    ) {
        let p_anchor = p_mid.saturating_mul(anchor_mult) / 1024;
        let g = |pr: u64, m: u128, a: u128| dislocation_gain(pr, m, a);
        let base = g(proceeds, p_mid, p_anchor).unwrap();
        prop_assert!(base <= g(proceeds.saturating_add(dp), p_mid, p_anchor).unwrap(), "proceeds");
        prop_assert!(base <= g(proceeds, p_mid, p_anchor.saturating_add(da)).unwrap(), "anchor");
        prop_assert!(g(proceeds, p_mid.saturating_add(dm), p_anchor).unwrap() <= base, "p_mid");
        if p_anchor <= p_mid {
            prop_assert_eq!(base, 0);
        }
    }

    #[test]
    fn dislocation_budget_monotonic(
        qe in 0u128..=1u128 << 50, dq in 0u128..=1u128 << 40,
        fee in 0u64..=1_000, dfee in 0u64..=500,
        p_mid in 1u128..=1u128 << 96, dm in 0u128..=1u128 << 80,
        anchor_mult in 0u128..=1u128 << 24, da in 0u128..=1u128 << 80,
    ) {
        let p_anchor = p_mid.saturating_mul(anchor_mult) / 1024;
        let b = |q: u128, f: u64, m: u128, a: u128| dislocation_budget(q, f, m, a);
        let Ok(base) = b(qe, fee, p_mid, p_anchor) else { return Ok(()) };
        let check = |name: &str, other: Result<u64, anchor_lang::error::Error>, up: bool| -> Result<(), TestCaseError> {
            match other {
                Ok(v) if up => prop_assert!(base <= v, "{name}: {base} > {v}"),
                Ok(v) => prop_assert!(v <= base, "{name}: {v} > {base}"),
                // only overflow in the larger direction is acceptable
                Err(_) => prop_assert!(up, "{name}: smaller input overflowed"),
            }
            Ok(())
        };
        check("qe", b(qe + dq, fee, p_mid, p_anchor), true)?;
        check("fee", b(qe, fee + dfee, p_mid, p_anchor), true)?;
        // a higher anchor is a larger dislocation, unless the q64 ratio itself overflows
        if p_anchor.checked_add(da).is_some_and(|a| a / p_mid < 1u128 << 60) {
            check("anchor", b(qe, fee, p_mid, p_anchor + da), true)?;
        }
        check("p_mid", b(qe, fee, p_mid.saturating_add(dm), p_anchor), false)?;
        if p_anchor <= p_mid {
            prop_assert_eq!(base, 0);
        }
    }
}

// ------------------------------------------------------------------ pool op sequences
#[derive(Clone, Debug)]
enum PoolOp {
    Deposit { t: usize, lamports: u64 },
    Withdraw { t: usize, frac_bps: u64 },
    AddLoan { principal: u64, rate: u32 },
    RemoveLoan { idx: usize },
    Accrue { dt: u32 },
    BookIncome { amount: u64 },
    AbsorbLoss { amount: u64 },
}

fn pool_op() -> impl Strategy<Value = PoolOp> {
    prop_oneof![
        4 => (0usize..2, 1u64..=1u64 << 44).prop_map(|(t, lamports)| PoolOp::Deposit { t, lamports }),
        3 => (0usize..2, 1u64..=10_000).prop_map(|(t, frac_bps)| PoolOp::Withdraw { t, frac_bps }),
        3 => (1u64..=1u64 << 42, 1_000u32..=10_000).prop_map(|(principal, rate)| PoolOp::AddLoan { principal, rate }),
        1 => any::<usize>().prop_map(|idx| PoolOp::RemoveLoan { idx }),
        4 => prop_oneof![1u32..=60, 1u32..=30 * 86_400].prop_map(|dt| PoolOp::Accrue { dt }),
        2 => (0u64..=1u64 << 36).prop_map(|amount| PoolOp::BookIncome { amount }),
        1 => (0u64..=1u64 << 44).prop_map(|amount| PoolOp::AbsorbLoss { amount }),
    ]
}

/// Running ledger: assets = dead + deposits + income − withdrawals − losses, exactly.
fn run_pool_ops(ops: &[PoolOp]) -> Result<(), TestCaseError> {
    let mut p = pool();
    // initialize() seeds both tranches with dead shares that are never withdrawn
    p.mint_shares(SENIOR, DEAD_SHARES_LAMPORTS, DEAD_SHARES_LAMPORTS as u128).unwrap();
    p.mint_shares(JUNIOR, DEAD_SHARES_LAMPORTS, DEAD_SHARES_LAMPORTS as u128).unwrap();
    let (mut deposits, mut income, mut withdrawals, mut losses) = (2 * DEAD_SHARES_LAMPORTS as i128, 0i128, 0i128, 0i128);
    let mut user_shares = [0u128; 2];
    let mut loans: Vec<(u64, u32, i64)> = vec![];
    let mut now = 0i64;
    // exact accrual reference: Σ acc_a·dt, carried across calls
    let mut ref_num: u128 = 0;
    let mut gross_total: u128 = 0;

    for (i, op) in ops.iter().enumerate() {
        let before = p.tranches;
        match *op {
            PoolOp::Deposit { t, lamports } => {
                let Ok(s) = p.shares_for_deposit(t, lamports) else {
                    // only a wiped tranche with live shares refuses deposits
                    prop_assert!(p.tranches[t].shares > 0 && p.tranches[t].assets == 0);
                    continue;
                };
                if s == 0 {
                    continue; // the program rejects zero-share deposits
                }
                p.mint_shares(t, lamports, s).unwrap();
                let back = p.shares_value(t, s).unwrap();
                prop_assert!(back <= lamports, "op {i}: deposit {lamports} worth {back} right after");
                user_shares[t] += s;
                deposits += lamports as i128;
            }
            PoolOp::Withdraw { t, frac_bps } => {
                let s = user_shares[t] * frac_bps as u128 / 10_000;
                if s == 0 {
                    continue;
                }
                let v = p.shares_value(t, s).unwrap();
                if v > p.idle_lamports {
                    continue; // would queue on chain
                }
                p.burn_shares(t, v, s).unwrap();
                user_shares[t] -= s;
                withdrawals += v as i128;
            }
            PoolOp::AddLoan { principal, rate } => {
                if principal > p.idle_lamports {
                    continue;
                }
                p.accrue(now).unwrap();
                p.idle_lamports -= principal;
                p.add_loan(principal, rate, now).unwrap();
                loans.push((principal, rate, now));
            }
            PoolOp::RemoveLoan { idx } => {
                if loans.is_empty() {
                    continue;
                }
                let (pr, r, t0) = loans.swap_remove(idx % loans.len());
                p.remove_loan(pr, r, t0).unwrap();
                p.idle_lamports += pr;
            }
            PoolOp::Accrue { dt } => {
                let acc_a = p.acc_a;
                now += dt as i64;
                let gross = p.accrue(now).unwrap() as u128;
                if acc_a == 0 {
                    prop_assert_eq!(gross, 0);
                    ref_num = 0;
                } else {
                    ref_num += acc_a * dt as u128;
                    prop_assert_eq!(gross, ref_num / INTEREST_DENOM, "op {}: accrual drifted", i);
                    ref_num %= INTEREST_DENOM;
                }
                prop_assert_eq!(p.accrual_carry, ref_num);
                gross_total += gross;
                income += (gross * p.lender_share_bps as u128 / 10_000) as i128;
            }
            PoolOp::BookIncome { amount } => {
                p.book_lender_income(amount).unwrap();
                p.idle_lamports += amount;
                income += amount as i128;
            }
            PoolOp::AbsorbLoss { amount } => {
                let total = p.total_assets();
                let (fj, fs) = p.absorb_loss(amount).unwrap();
                prop_assert_eq!(fj as u128 + fs as u128, (amount as u128).min(total));
                prop_assert_eq!(fj as u128, (amount as u128).min(before[JUNIOR].assets), "junior first");
                if p.tranches[JUNIOR].shares == 0 {
                    user_shares[JUNIOR] = 0;
                }
                losses += (fj + fs) as i128;
            }
        }
        // conservation, exact
        let assets = p.total_assets() as i128;
        prop_assert_eq!(assets, deposits + income - withdrawals - losses, "op {}: {:?}", i, op);
        prop_assert_eq!(p.interest_earned_total, gross_total);
        // share price per tranche never falls outside absorb_loss
        if !matches!(op, PoolOp::AbsorbLoss { .. }) {
            for t in [SENIOR, JUNIOR] {
                let (a0, s0) = (before[t].assets, before[t].shares);
                let (a1, s1) = (p.tranches[t].assets, p.tranches[t].shares);
                if s0 > 0 && s1 > 0 {
                    prop_assert!(price_ge(a1, s1, a0, s0), "op {}: {:?} lowered tranche {} price {}/{} → {}/{}", i, op, t, a0, s0, a1, s1);
                }
            }
        }
        // shares stay backed by the holders we track (+ dead shares unless wiped)
        for t in [SENIOR, JUNIOR] {
            prop_assert!(p.tranches[t].shares >= user_shares[t]);
        }
    }
    Ok(())
}
