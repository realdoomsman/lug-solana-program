//! Risk engine (SPEC §4.4–§4.6): origination value, jump bound, health and
//! liquidation sizing. Pure functions over a `PoolSnapshot` so the TS mirror in
//! `app/packages/core` can be checked bit for bit.
use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use crate::pump::PoolSnapshot;
use anchor_lang::prelude::*;

/// V_i = floor(c_i · EV(C_tot) / C_tot), clamped valuation (§4.1).
pub fn loan_value(snap: &PoolSnapshot, c_i: u64, c_tot: u64) -> Result<u64> {
    if c_i == 0 {
        return Ok(0);
    }
    let c_tot = c_tot.max(c_i);
    let ev = snap.value(c_tot)?;
    to_u64(mul_div_floor(c_i as u128, ev as u128, c_tot as u128)?)
}

/// Value of `v_spot` re-priced at `p` instead of p_mid: V·p/p_mid (κ cancels).
pub fn value_at(v_spot: u64, p: u128, p_mid: u128) -> Result<u64> {
    if p_mid == 0 {
        return Ok(0);
    }
    Ok(to_u64(mul_div_floor(v_spot as u128, p, p_mid)?).unwrap_or(u64::MAX))
}

/// LTV bps rounded up (against the borrower).
pub fn ltv_ceil(debt: u64, value: u64) -> u64 {
    if value == 0 {
        return if debt == 0 { 0 } else { u64::MAX };
    }
    let v = ((debt as u128) * BPS as u128).div_ceil(value as u128);
    u64::try_from(v).unwrap_or(u64::MAX)
}

/// Sale proceeds that repay `debt` after a `fee_bps` fee taken on proceeds:
/// ⌈debt·1e4/(1e4 − fee)⌉. Voluntary sales (self-repay, take-profit) sell at most
/// `size_sale` of this (F-1).
pub fn repay_need(debt: u64, fee_bps: u64) -> Result<u64> {
    to_u64(mul_div_ceil(debt as u128, BPS as u128, BPS.saturating_sub(fee_bps).max(1) as u128)?)
}

/// Origination price (§4.4) for `c_new_tot = C'` total collateral:
/// p_exit = floor(EV_worst(C')·2^64 / C'), P_orig = min(p_exit, p_exit·TWAP30/p_mid, p_exit·P_stable/p_mid).
pub fn p_orig(snap: &PoolSnapshot, c_new_tot: u64, p_mid: u128, twap30: u128, p_stable: u128) -> Result<u128> {
    let ev = snap.quote_sell_worst(c_new_tot)?;
    let p_exit = mul_div_floor(ev as u128, Q64, c_new_tot as u128)?;
    let a = mul_div_floor(p_exit, twap30, p_mid)?;
    let b = mul_div_floor(p_exit, p_stable, p_mid)?;
    Ok(p_exit.min(a).min(b))
}

/// Max principal = floor(ltv_eff · c · P_orig / (1e4 · 2^64)).
pub fn max_principal(ltv_eff_bps: u64, c: u64, p_orig_q64: u128) -> Result<u64> {
    let cl = (c as u128) * (ltv_eff_bps as u128);
    Ok(to_u64(mul_div_floor(cl, p_orig_q64, (BPS as u128) << 64)?).unwrap_or(u64::MAX))
}

/// Jump bound (§4.6) in bps, in token units:
/// floor(T²(1e4−f) / ((T+X)(T+X+C'))) − 500, X = floor(S·X_bps/1e4).
/// Returns None when the bound is below the 5% floor (ineligible).
pub fn jump_bound_bps(t: u64, supply: u64, x_bps: u16, c_new_tot: u64, fee_bps: u64) -> Result<Option<u64>> {
    let x = mul_div_floor(supply as u128, x_bps as u128, BPS as u128)?;
    let t = t as u128;
    let a = add128(t, x)?;
    let b = add128(a, c_new_tot as u128)?;
    let num = t.checked_mul(t).ok_or_else(err_math)?;
    let raw = mul_div_floor(num, BPS.saturating_sub(fee_bps) as u128, a.checked_mul(b).ok_or_else(err_math)?)?;
    let jb = (raw as u64).saturating_sub(JB_MARGIN_BPS);
    Ok(if jb < JB_MIN_BPS { None } else { Some(jb) })
}

/// LTV0_eff = min(market LTV0, JB if X ≥ 10%). The LTV applies to the exit value of the
/// market's whole Flex collateral (`p_orig`: pump's sell quote incl. price impact and every
/// fee), so a thinner pool or a bigger bag already gets fewer SOL per token: depth enters
/// through the quote, not through a separate LTV curve (ops/lug/HIGH-LTV.md §1: lender loss
/// per SOL lent shows no R gradient once age is controlled).
pub fn ltv0_eff(ltv0_bps: u16, jb_applies: bool, snap: &PoolSnapshot, x_bps: u16, c_new_tot: u64) -> Result<u64> {
    let mut l = ltv0_bps as u64;
    if jb_applies {
        let jb = jump_bound_bps(snap.base, snap.supply, x_bps, c_new_tot, snap.all_in_fee_bps_worst())?
            .ok_or(VouchError::InsiderIneligible)?;
        l = l.min(jb);
    }
    Ok(l)
}

/// The pool moved to any price `p` along its constant product (Qe·B = K): `snapshot_at_anchor`
/// above p_mid, the mirror image below it. Fees stay those of `snap`.
pub fn snapshot_at_price(snap: &PoolSnapshot, p_mid: u128, p: u128) -> Result<PoolSnapshot> {
    if p >= p_mid || p_mid == 0 {
        return snapshot_at_anchor(snap, p_mid, p);
    }
    let root_q32 = isqrt(mul_div_floor(p, Q64, p_mid)?).max(1);
    let qe = mul_div_floor(snap.qe, root_q32, 1u128 << 32)?.max(1);
    let base = to_u64(mul_div_ceil(snap.base as u128, 1u128 << 32, root_q32)?).unwrap_or(u64::MAX);
    let r_real = reserve_at_price(snap.r_real, snap.qe, p_mid, p)?;
    Ok(PoolSnapshot { base: base.max(1), qe, r_real, ..*snap })
}

/// What the borrow screen shows for `tokens` of new collateral (owner spec 2026-12-14). The
/// program's own sizing as one pure function; `app/packages/core` mirrors it bit for bit
/// (golden vectors), so "put in X tokens → get Z SOL" is the number `open_loan` enforces
/// before the pool-level caps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BorrowQuote {
    /// what the pool pays now for the market's whole Flex collateral after this deposit, pro
    /// rata to `tokens` (exact sell quote incl. price impact and every fee, worst creator fee)
    pub exit_lamports: u64,
    /// shortfall of that exit against tokens × p_mid: price impact plus fees, bps (rounded up)
    pub impact_bps: u64,
    /// opening LTV for this coin: min(market LTV0, jump bound)
    pub ltv0_bps: u64,
    /// borrowing value: tokens × P_orig (the exit price at min(spot, TWAP30, P_stable))
    pub value_lamports: u64,
    /// ⌊LTV0 × value⌋: the most `open_loan` lends on these tokens before the pool-level caps
    pub max_borrow: u64,
    /// p_mid (q64.64) at which a loan of `max_borrow` reaches LT and is sold; 0 when none
    pub trigger_price_q64: u128,
}

#[allow(clippy::too_many_arguments)]
pub fn quote_borrow(
    snap: &PoolSnapshot,
    c_flex_existing: u64,
    tokens: u64,
    twap30: u128,
    p_stable: u128,
    ltv_ceiling_bps: u16,
    jb_applies: bool,
    x_bps: u16,
    lt_bps: u16,
) -> Result<BorrowQuote> {
    if tokens == 0 {
        return Ok(BorrowQuote::default());
    }
    let p_mid = snap.p_mid_q64()?;
    let c_tot = add(c_flex_existing, tokens)?;
    let ev_tot = snap.quote_sell_worst(c_tot)?;
    let exit = to_u64(mul_div_floor(tokens as u128, ev_tot as u128, c_tot as u128)?)?;
    let at_mid = spot_value(tokens, p_mid)?.max(1);
    let impact_bps = to_u64(mul_div_ceil(at_mid.saturating_sub(exit as u128), BPS as u128, at_mid)?)?;
    let ltv0 = ltv0_eff(ltv_ceiling_bps, jb_applies, snap, x_bps, c_tot)?;
    let p_o = p_orig(snap, c_tot, p_mid, twap30, p_stable)?;
    let value = to_u64(mul_div_floor(tokens as u128, p_o, Q64)?)?;
    let max_borrow = max_principal(ltv0, tokens, p_o)?;
    let trigger_price_q64 = trigger_price(snap, p_mid, tokens, c_tot, max_borrow, lt_bps)?;
    Ok(BorrowQuote { exit_lamports: exit, impact_bps, ltv0_bps: ltv0, value_lamports: value, max_borrow, trigger_price_q64 })
}

/// Highest p_mid (q64.64) at which a loan with `debt` on `c_i` of `c_tot` Flex collateral is at
/// or over LT on the exit value (`loan_value` on the pool moved to that price); 0 when `debt`
/// is 0. Bisection over (0, p_mid]: the value rises with the price.
pub fn trigger_price(snap: &PoolSnapshot, p_mid: u128, c_i: u64, c_tot: u64, debt: u64, lt_bps: u16) -> Result<u128> {
    if debt == 0 || lt_bps == 0 {
        return Ok(0);
    }
    let breached = |p: u128| -> Result<bool> {
        let s = snapshot_at_price(snap, p_mid, p)?;
        Ok(ltv_ceil(debt, loan_value(&s, c_i, c_tot)?) >= lt_bps as u64)
    };
    if breached(p_mid)? {
        return Ok(p_mid);
    }
    let (mut lo, mut hi) = (0u128, p_mid);
    while hi - lo > 1 && hi - lo > hi / 1_000_000 {
        let mid = lo + (hi - lo) / 2;
        if breached(mid)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

/// Proceeds needed to bring the loan back to LTV τ after penalty π (§4.5):
/// ceil((D·1e4 − τV)(1e4+π) / (1e8 − τ(1e4+π))).
pub fn p_needed(debt: u64, value: u64, tau_bps: u64, pi_bps: u64) -> Result<u64> {
    let d = (debt as u128) * BPS as u128;
    let tv = (tau_bps as u128) * (value as u128);
    if d <= tv {
        return Ok(0);
    }
    let denom = (BPS as u128 * BPS as u128).checked_sub(tau_bps as u128 * (BPS + pi_bps) as u128);
    match denom {
        Some(den) if den > 0 => to_u64(mul_div_ceil(d - tv, (BPS + pi_bps) as u128, den)?),
        _ => Ok(u64::MAX),
    }
}

/// Smallest token amount whose quote covers `need` (`cap` if unreachable).
/// The net quote depends on q only through gross(q) = ⌊Qe·q/(B+q)⌋, so: find the
/// smallest gross g with net(g) ≥ need (a couple of cheap u64 steps from
/// need/(1 − f)), then q = ⌈g·B/(Qe − g)⌉ is the smallest q with gross(q) ≥ g. Two
/// quote checks confirm it; a bracketed search covers the R_real-capped edge. This
/// replaces a 24-step bisection over [0, cap] (CU, README gap 9).
pub fn size_sale(snap: &PoolSnapshot, need: u64, cap: u64) -> Result<u64> {
    if cap == 0 || need == 0 {
        return Ok(0);
    }
    if snap.value(cap)? < need {
        return Ok(cap);
    }
    let cre = snap.cre_bps_live;
    let net = |g: u64| -> Result<u64> { Ok(snap.net_of_gross(g, cre)?.0) };
    let fee_bps = snap.fees.lp_bps + snap.fees.protocol_bps + if snap.has_coin_creator { cre } else { 0 };
    let mut g = to_u64(mul_div_ceil(need as u128, BPS as u128, BPS.saturating_sub(fee_bps).max(1) as u128)?)?;
    for _ in 0..8 {
        if net(g)? >= need {
            break;
        }
        g += 1;
    }
    for _ in 0..8 {
        if g == 0 || net(g - 1)? < need {
            break;
        }
        g -= 1;
    }
    let q = if (g as u128) < snap.qe {
        to_u64(mul_div_ceil(g as u128, snap.base as u128, snap.qe - g as u128)?).unwrap_or(cap).clamp(1, cap)
    } else {
        cap
    };
    let ok_q = snap.value(q)? >= need;
    if ok_q && (q == 1 || snap.value(q - 1)? < need) {
        return Ok(q);
    }
    // fallback: bracket around q with doubling steps, then bisect
    let (mut lo, mut hi);
    let mut step = 1u64;
    if ok_q {
        hi = q;
        loop {
            let t = q.saturating_sub(step);
            if t == 0 || snap.value(t)? < need {
                lo = t;
                break;
            }
            hi = t;
            step = step.saturating_mul(2);
        }
    } else {
        lo = q;
        loop {
            let t = q.saturating_add(step).min(cap);
            if snap.value(t)? >= need {
                hi = t;
                break;
            }
            lo = t;
            step = step.saturating_mul(2);
        }
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if snap.value(mid)? >= need {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(hi)
}

/// Slippage allowed `t` seconds after the breach (§6.8).
pub fn slip_bps(t: i64) -> u64 {
    for (upper, bps) in SLIP_LADDER {
        if t < upper {
            return bps;
        }
    }
    SLIP_MAX_BPS
}

/// Liquidation penalty split (§5.3): penalty = min(floor(P·π/(1e4+π)), floor(D·π/1e4));
/// keeper 1/5, insurance 2/5, lenders rest.
pub fn penalty_split(proceeds: u64, debt: u64, pi_bps: u64) -> Result<(u64, u64, u64, u64)> {
    let by_p = to_u64(mul_div_floor(proceeds as u128, pi_bps as u128, (BPS + pi_bps) as u128)?)?;
    let by_d = bps_floor(debt, pi_bps)?;
    let pen = by_p.min(by_d);
    let keeper = pen / 5;
    let ins = pen * 2 / 5;
    Ok((pen, keeper, ins, pen - keeper - ins))
}

/// Manipulation cap (docs/oracle-attack.md): k·f_a·R_real, the largest token book an
/// attacker cannot profitably fire-sell by dumping the pool and buying back.
pub fn manipulation_cap(r_real: u64, attack_fee_bps: u64, k_bps: u16) -> Result<u64> {
    to_u64(mul_div_floor(r_real as u128, attack_fee_bps as u128 * k_bps as u128 * MANIP_CAP_MULT, (BPS * BPS) as u128)?)
}

/// Spot value c·p_mid (lamports, floor).
pub fn spot_value(c: u64, p_mid: u128) -> Result<u128> {
    mul_div_floor(c as u128, p_mid, Q64)
}

/// The same bound on collateral: spot value c·p_mid ≤ cap / LTV0. A debt cap alone
/// would let low-LTV loans carry more collateral per lamport of debt.
pub fn collateral_within_manip_cap(c_tot: u64, p_mid: u128, ltv0_bps: u16, cap: u64) -> Result<bool> {
    Ok(spot_value(c_tot, p_mid)? * ltv0_bps as u128 <= cap as u128 * BPS as u128)
}

/// Estimated attacker gain from selling for `proceeds` at `p_mid` while the slow
/// anchor says `p_anchor`: P·(p_anchor/p_mid − 1), 0 when not dislocated.
pub fn dislocation_gain(proceeds: u64, p_mid: u128, p_anchor: u128) -> Result<u64> {
    if p_anchor <= p_mid || p_mid == 0 {
        return Ok(0);
    }
    Ok(to_u64(mul_div_ceil(proceeds as u128, p_anchor - p_mid, p_mid)?).unwrap_or(u64::MAX))
}

/// κ × the cheapest cost of dumping from `p_anchor` to `p_mid` and buying back:
/// κ·2·f_a·Qe·(√(p_anchor/p_mid) − 1), with Qe the current (dumped) quote reserve.
pub fn dislocation_budget(qe: u128, attack_fee_bps: u64, p_mid: u128, p_anchor: u128) -> Result<u64> {
    if p_anchor <= p_mid || p_mid == 0 {
        return Ok(0);
    }
    // √(ratio) in q32 = isqrt(ratio_q64)
    let ratio_q64 = mul_div_floor(p_anchor, Q64, p_mid)?;
    let excess_q32 = isqrt(ratio_q64).saturating_sub(1u128 << 32);
    let cost = mul_div_floor(qe, 2 * attack_fee_bps as u128 * excess_q32, (BPS as u128) << 32)?;
    to_u64(mul_div_floor(cost, DISLOCATION_BUDGET_BPS as u128, BPS as u128)?)
}

/// Sale-time manipulation cap (H-2): the anchor value of collateral the forced sale paths may
/// sell per market per SALE_WINDOW_S, k·f_a·R_ref/LTV0, where `r_ref` is the locked real
/// reserve at the anchor price (`reserve_at_anchor`, scaled by the locked LP share), so a
/// dump cannot shrink what a sale counts as. With no drift since open the limit equals the
/// whole capped book, so a genuine crash still clears in one window.
pub fn sale_window_limit(r_ref: u64, attack_fee_bps: u64, k_bps: u16, ltv0_bps: u16) -> Result<u64> {
    let cap = mul_div_floor(r_ref as u128, attack_fee_bps as u128 * k_bps as u128 * MANIP_CAP_MULT, (BPS * BPS) as u128)?;
    Ok(to_u64(mul_div_floor(cap, BPS as u128, ltv0_bps.max(1) as u128)?).unwrap_or(u64::MAX))
}

/// R_ref: the real quote reserve at the anchor price p_ref ≥ p_mid. The pool's constant
/// product is on the effective reserve Qe (Qe·B = K), so Qe_ref = Qe·√(p_ref/p_mid), while the
/// non-real part Qe − R_real (virtual reserves, parked fees) does not move:
/// R_ref = R_real + Qe·(√(p_ref/p_mid) − 1). Undoes a dump (which lowers Qe and p_mid
/// together) but not an LP withdrawal (which lowers R at an unchanged price).
pub fn reserve_at_anchor(r_real: u64, qe: u128, p_mid: u128, p_ref: u128) -> Result<u64> {
    if p_ref <= p_mid || p_mid == 0 {
        return Ok(r_real);
    }
    let root_q32 = isqrt(mul_div_floor(p_ref, Q64, p_mid)?);
    let up = mul_div_floor(qe, root_q32.saturating_sub(1u128 << 32), 1u128 << 32)?;
    Ok(to_u64((r_real as u128).saturating_add(up)).unwrap_or(u64::MAX))
}

/// The real quote reserve at any price `p` on the pool's constant product: `reserve_at_anchor`
/// above p_mid; below it R_real − Qe·(1 − √(p/p_mid)), floored at 0 (`snapshot_at_price`).
pub fn reserve_at_price(r_real: u64, qe: u128, p_mid: u128, p: u128) -> Result<u64> {
    if p >= p_mid || p_mid == 0 {
        return reserve_at_anchor(r_real, qe, p_mid, p);
    }
    let root_q32 = isqrt(mul_div_floor(p, Q64, p_mid)?);
    let down = mul_div_ceil(qe, (1u128 << 32).saturating_sub(root_q32), 1u128 << 32)?;
    Ok(to_u64((r_real as u128).saturating_sub(down)).unwrap_or(0))
}

/// Anchor value of `tokens`: tokens · max(p_mid, p_ref).
pub fn anchor_value(tokens: u64, p_mid: u128, p_ref: u128) -> Result<u64> {
    Ok(to_u64(spot_value(tokens, p_mid.max(p_ref))?).unwrap_or(u64::MAX))
}

/// Most tokens whose anchor value fits in `room` lamports.
pub fn tokens_for_anchor_value(room: u64, p_mid: u128, p_ref: u128) -> Result<u64> {
    Ok(to_u64(mul_div_floor(room as u128, Q64, p_mid.max(p_ref).max(1))?).unwrap_or(u64::MAX))
}

/// The pool moved back up to the anchor price p_ref along its own constant product
/// (Qe·B = K), with R_real as in `reserve_at_anchor` (R4-1). A front-run that sells into the
/// pool moves Qe down and B up on that curve; this undoes it. Qe rounds down and B up, so the
/// anchored quote never exceeds the exact one. p_ref ≤ p_mid returns the snapshot unchanged:
/// a lower anchor would only loosen the bound.
pub fn snapshot_at_anchor(snap: &PoolSnapshot, p_mid: u128, p_ref: u128) -> Result<PoolSnapshot> {
    if p_ref <= p_mid || p_mid == 0 {
        return Ok(*snap);
    }
    let root_q32 = isqrt(mul_div_floor(p_ref, Q64, p_mid)?).max(1);
    let qe = mul_div_floor(snap.qe, root_q32, 1u128 << 32)?;
    let base = to_u64(mul_div_ceil(snap.base as u128, 1u128 << 32, root_q32)?)?;
    let r_real = reserve_at_anchor(snap.r_real, snap.qe, p_mid, p_ref)?;
    Ok(PoolSnapshot { base: base.max(1), qe, r_real, ..*snap })
}

/// Oracle floor on a forced sale's proceeds (R4-1): what `tokens` fetch, net of pump's fees
/// and their own price impact, on the pool at the anchor price p_ref, less `slip_bps`. With
/// p_ref from earlier slots, a same-slot front-run that drags the pool down cannot drag the
/// floor with it.
pub fn oracle_min_out(snap: &PoolSnapshot, p_mid: u128, p_ref: u128, tokens: u64, slip_bps: u64) -> Result<u64> {
    let at = snapshot_at_anchor(snap, p_mid, p_ref)?;
    bps_floor(at.value(tokens)?, BPS - slip_bps.min(BPS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump::{AmmGlobal, AmmPool};

    /// R_ref undoes a constant-product dump on a pool with virtual quote reserves: the
    /// curve is on Qe = R + vqr, so after a dump to (1 − δ)·p, Qe' = Qe·√(1 − δ) and
    /// R' = Qe' − vqr. Scaling R' alone by 1/√(1 − δ) would under-correct by vqr·(1/√(1−δ) − 1).
    #[test]
    fn reserve_at_anchor_undoes_a_dump_with_virtual_reserves() {
        let (r, vqr) = (1_000_000_000_000u128, 400_000_000_000u128); // 1,000 SOL real, 400 virtual
        let qe = r + vqr;
        let p0 = Q64 / 1_000;
        for dump_bps in [1_000u128, 3_000, 5_000, 7_000] {
            let keep = BPS as u128 - dump_bps;
            let p1 = p0 * keep / BPS as u128;
            let qe1 = isqrt(qe * qe * keep / BPS as u128);
            let r1 = (qe1 - vqr) as u64;
            let back = reserve_at_anchor(r1, qe1, p1, p0).unwrap() as u128;
            assert!(back.abs_diff(r) * 100_000 <= r, "dump {dump_bps}: R_ref {back} vs R {r}");
            let r_only = r1 as u128 * isqrt(p0 * Q64 / p1) >> 32;
            assert!(r_only < r * 99 / 100, "the R-only correction under-corrects");
        }
        // no dump, nothing to undo
        assert_eq!(reserve_at_anchor(5, 7, p0, p0).unwrap(), 5);
    }

    pub fn snap(base: u64, quote: u64) -> PoolSnapshot {
        let mut fc = vec![0u8; 69 + 40];
        fc[65..69].copy_from_slice(&1u32.to_le_bytes());
        fc[69 + 16..69 + 24].copy_from_slice(&20u64.to_le_bytes());
        fc[69 + 24..69 + 32].copy_from_slice(&5u64.to_le_bytes());
        fc[69 + 32..69 + 40].copy_from_slice(&95u64.to_le_bytes());
        let pool = AmmPool { coin_creator: Pubkey::new_unique(), ..Default::default() };
        let g = AmmGlobal { disable_flags: 0, creator_fee_configurable: true, max_configurable_creator_fee_bps: 300 };
        PoolSnapshot::build(&pool, base, quote, 1_000_000_000_000_000, &g, &fc).unwrap()
    }

    /// R4-1: after a front-run sells into the pool, the snapshot moved back to the pre-trade
    /// price quotes the same sale as the untouched pool (within rounding, never above it),
    /// so the oracle floor holds the sale to the pre-front-run fill. With no move the floor
    /// is the snapshot quote less the slip.
    #[test]
    fn oracle_floor_undoes_a_front_run() {
        let (base, quote) = (800_000_000_000_000u64, 1_000_000_000_000u64); // 800M tokens, 1,000 SOL
        let s0 = snap(base, quote);
        let p0 = s0.p_mid_q64().unwrap();
        let tokens = base / 200; // a 0.5% lot
        let fair = s0.value(tokens).unwrap();
        assert_eq!(oracle_min_out(&s0, p0, p0, tokens, 300).unwrap(), bps_floor(fair, BPS - 300).unwrap());
        for (front, refused) in [(base / 200, false), (base / 20, true), (base / 5, true)] {
            // the front-run sells `front` tokens: K = Qe·B held, the quote side pays out
            let b1 = base + front;
            let q1 = (quote as u128 * base as u128 / b1 as u128) as u64;
            let s1 = snap(b1, q1);
            let p1 = s1.p_mid_q64().unwrap();
            let anchored = snapshot_at_anchor(&s1, p1, p0).unwrap().value(tokens).unwrap();
            assert!(anchored <= fair && fair - anchored <= fair / 10_000, "front {front}: {anchored} vs {fair}");
            // a ~1% front-run stays inside the 3% allowance; ~10% and ~36% are refused
            let floor = oracle_min_out(&s1, p1, p0, tokens, 300).unwrap();
            assert_eq!(floor > s1.value(tokens).unwrap(), refused, "front {front}");
        }
        // an anchor at or below the pool never loosens anything
        assert_eq!(snapshot_at_anchor(&s0, p0, p0 / 2).unwrap().qe, s0.qe);
    }

    #[test]
    fn spec_jump_bound_example() {
        // §4.6: s = 5.9%, X = 12%, q = 0.5%, f = 1% -> ≈ 5.5%
        let s = 1_000_000_000_000_000u64;
        let t = s / 1000 * 59;
        let c = s / 1000 * 5;
        let jb = jump_bound_bps(t, s, 1_200, c, 100).unwrap().unwrap();
        assert!((540..=560).contains(&jb), "jb={jb}");
        // X = 30% -> ineligible
        assert!(jump_bound_bps(t, s, 3_000, c, 100).unwrap().is_none());
    }

    #[test]
    fn origination_uses_min_of_exit_twap_stable() {
        let sn = snap(100_000_000_000_000, 300 * LAMPORTS_PER_SOL);
        let p_mid = sn.p_mid_q64().unwrap();
        let c = 1_000_000_000_000;
        let p1 = p_orig(&sn, c, p_mid, p_mid, p_mid).unwrap();
        assert!(p1 < p_mid); // impact + fees
        let p2 = p_orig(&sn, c, p_mid, p_mid / 2, p_mid).unwrap();
        assert!(p2 <= p1 / 2 + 1);
        let max = max_principal(3_000, c, p1).unwrap();
        let spot_val = (c as u128 * p_mid >> 64) as u64;
        assert!(max < spot_val * 3 / 10);
    }

    #[test]
    fn size_sale_is_the_exact_smallest() {
        let sn = snap(100_000_000_000_000, 300 * LAMPORTS_PER_SOL);
        let cap = 20_000_000_000_000u64;
        for need in [1u64, 1_000, 123_456_789, 2 * LAMPORTS_PER_SOL, 17 * LAMPORTS_PER_SOL] {
            let s = size_sale(&sn, need, cap).unwrap();
            assert!(sn.value(s).unwrap() >= need, "need {need}");
            assert!(s == 1 || sn.value(s - 1).unwrap() < need, "not the smallest for {need}");
        }
        // unreachable → cap
        assert_eq!(size_sale(&sn, 10_000 * LAMPORTS_PER_SOL, cap).unwrap(), cap);
        assert_eq!(size_sale(&sn, 0, cap).unwrap(), 0);
    }

    #[test]
    fn isqrt_is_exact() {
        let mut x = 0x9e37_79b9_7f4a_7c15u128;
        for _ in 0..2_000 {
            x = x.wrapping_mul(0x2545_f491_4f6c_dd1d).wrapping_add(0x9e37_79b9) ^ (x >> 7);
            for v in [x, x >> 40, x >> 70, x >> 100, u128::MAX - (x >> 64)] {
                let r = crate::math::isqrt(v);
                assert!(r.checked_mul(r).is_some_and(|s| s <= v), "{v}");
                assert!((r + 1).checked_mul(r + 1).is_none_or(|s| s > v), "{v}");
            }
        }
    }

    #[test]
    fn partial_sale_restores_target() {
        let sn = snap(100_000_000_000_000, 300 * LAMPORTS_PER_SOL);
        let c = 5_000_000_000_000u64;
        let v = loan_value(&sn, c, c).unwrap();
        let debt = v / 2 + 1; // 50% LTV
        let need = p_needed(debt, v, 3_000, 500).unwrap();
        let s = size_sale(&sn, need, c).unwrap();
        let proceeds = sn.quote_sell(s).unwrap();
        assert!(proceeds >= need);
        let (pen, _, _, _) = penalty_split(proceeds, debt, 500).unwrap();
        let new_debt = debt - (proceeds - pen);
        // remaining value after the sale (pool moved: re-snapshot approx by remaining share)
        let v_after = loan_value(&sn, c - s, c - s).unwrap();
        assert!(ltv_ceil(new_debt, v_after) <= 3_050, "ltv after {}", ltv_ceil(new_debt, v_after));
    }

    #[test]
    fn slip_ladder() {
        assert_eq!(slip_bps(0), 300);
        assert_eq!(slip_bps(25), 600);
        assert_eq!(slip_bps(45), 1_200);
        assert_eq!(slip_bps(600), 2_500);
    }

    #[test]
    fn penalty_split_sums() {
        let (p, k, i, l) = penalty_split(1_050_000, 1_000_000, 500).unwrap();
        assert_eq!(p, 50_000);
        assert_eq!(k + i + l, p);
        assert_eq!(k, 10_000);
        // surplus case: penalty capped at D·π
        let (p2, ..) = penalty_split(10_000_000, 1_000_000, 500).unwrap();
        assert_eq!(p2, 50_000);
    }

    #[test]
    fn manipulation_bounds() {
        // R = 1,000 SOL, f_a = 25 bps, k = 0.35 → 0.875 SOL
        assert_eq!(manipulation_cap(1_000 * LAMPORTS_PER_SOL, 25, 3_500).unwrap(), 875_000_000 * MANIP_CAP_MULT as u64);
        // collateral at LTV0 30%: value ≤ cap / 0.3
        let p = Q64 / 1_000; // 1 lamport per 1,000 units
        let cap = 300_000;
        assert!(collateral_within_manip_cap(1_000_000_000, p, 3_000, cap).unwrap());
        assert!(!collateral_within_manip_cap(1_000_010_000, p, 3_000, cap).unwrap());
        // dump to 1/4 of the anchor: gain = 3·P, budget = κ·2f·Qe·(2 − 1)
        assert_eq!(dislocation_gain(100, Q64, 4 * Q64).unwrap(), 300);
        assert_eq!(dislocation_gain(100, 4 * Q64, Q64).unwrap(), 0);
        assert_eq!(dislocation_budget(1_000_000_000, 25, Q64, 4 * Q64).unwrap(), 2_500_000);
        assert_eq!(dislocation_budget(1_000_000_000, 25, 4 * Q64, Q64).unwrap(), 0);
    }
}
