//! Golden parity vectors for the TS mirror in app/packages/core: runs the
//! program's own math (deterministic seed) and writes
//! tests/fixtures/golden-vectors.json. u64/u128 are decimal strings.
use serde_json::{json, Value};
use vouch::math::Q64;
use vouch::pump::{Fees, PoolSnapshot};
use vouch::risk::*;
use vouch::state::loan::owed;
use vouch::state::{Oracle, Pool};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
}

fn s<T: ToString>(v: T) -> Value {
    Value::String(v.to_string())
}

fn snap(r: &mut Rng) -> PoolSnapshot {
    let base = r.range(1_000_000_000_000, 900_000_000_000_000);
    let qe = r.range(10_000_000_000, 20_000_000_000_000) as u128;
    let quote_vault = (qe as u64).saturating_sub(r.range(0, qe as u64 / 5));
    let r_real = quote_vault.saturating_sub(r.range(0, quote_vault / 50));
    let fees = match r.range(0, 2) {
        0 => Fees { lp_bps: 2, protocol_bps: 93, creator_bps: 30 },
        1 => Fees { lp_bps: 20, protocol_bps: 5, creator_bps: 95 },
        _ => Fees { lp_bps: 20, protocol_bps: 5, creator_bps: r.range(5, 90) },
    };
    let cre_bps_live = if r.range(0, 3) == 0 { r.range(30, 300) } else { fees.creator_bps };
    let supply = r.range(900_000_000_000_000, 1_000_000_000_000_000);
    PoolSnapshot {
        base,
        quote_vault,
        qe,
        r_real,
        fees,
        cre_bps_live,
        cre_bps_worst: cre_bps_live.max(300),
        has_coin_creator: r.range(0, 9) != 0,
        mcap: qe * supply as u128 / base as u128,
        supply,
    }
}

fn snap_json(p: &PoolSnapshot) -> Value {
    json!({
        "base": s(p.base), "quote_vault": s(p.quote_vault), "qe": s(p.qe), "r_real": s(p.r_real),
        "lp_bps": s(p.fees.lp_bps), "protocol_bps": s(p.fees.protocol_bps), "creator_bps": s(p.fees.creator_bps),
        "cre_bps_live": s(p.cre_bps_live), "cre_bps_worst": s(p.cre_bps_worst),
        "has_coin_creator": p.has_coin_creator, "supply": s(p.supply),
    })
}

fn opt_u64(r: anchor_lang::Result<u64>) -> Value {
    r.map(s).unwrap_or(Value::String("err".into()))
}
fn opt_u128(r: anchor_lang::Result<u128>) -> Value {
    r.map(s).unwrap_or(Value::String("err".into()))
}

#[test]
fn golden_vectors() {
    let mut r = Rng(0x5eed_0f_70c4);
    let n = 50;

    let mut quote = vec![];
    for _ in 0..n {
        let p = snap(&mut r);
        let q = r.range(1, p.base / 10);
        let (net, ok) = p.quote_with(q, p.cre_bps_live).unwrap();
        quote.push(json!({
            "snap": snap_json(&p), "q": s(q),
            "quote_live": {"net": s(net), "sellable": ok},
            "value": opt_u64(p.value(q)),
            "quote_sell_worst": opt_u64(p.quote_sell_worst(q)),
            "p_mid_q64": opt_u128(p.p_mid_q64()),
        }));
    }

    let mut risk = vec![];
    for _ in 0..n {
        let p = snap(&mut r);
        let p_mid = p.p_mid_q64().unwrap();
        let c_tot = r.range(1_000_000, p.base / 10);
        let c_i = r.range(1, c_tot);
        let v = loan_value(&p, c_i, c_tot).unwrap();
        let twap30 = p_mid / 100 * r.range(85, 115) as u128;
        let p_stable = p_mid / 100 * r.range(80, 105) as u128;
        let p_last = p_mid / 100 * r.range(70, 130) as u128;
        let po = p_orig(&p, c_tot, p_mid, twap30, p_stable).ok();
        let ltv0 = r.range(500, 3_000);
        let x_bps = r.range(0, 4_000) as u16;
        let jb_applies = x_bps >= 1_000;
        let debt = r.range(1_000_000, v.max(2_000_000) * 2);
        let tau = r.range(500, 3_000);
        let pi = [100u64, 500, 800][r.range(0, 2) as usize];
        let need = p_needed(debt, v, tau, pi).unwrap();
        let proceeds = r.range(1, debt * 2);
        let (pen, k, i, l) = penalty_split(proceeds, debt, pi).unwrap();
        let t = r.range(0, 700) as i64;
        risk.push(json!({
            "snap": snap_json(&p), "p_mid_q64": s(p_mid), "c_i": s(c_i), "c_tot": s(c_tot),
            "loan_value": s(v),
            "value_at": {"v": s(v), "p": s(p_last), "out": opt_u64(value_at(v, p_last, p_mid))},
            "ltv_ceil": {"debt": s(debt), "value": s(v), "out": s(ltv_ceil(debt, v))},
            "p_orig": {"c_new_tot": s(c_tot), "twap30": s(twap30), "p_stable": s(p_stable), "out": po.map(s).unwrap_or(Value::String("err".into()))},
            "max_principal": {"ltv_eff_bps": s(ltv0), "c": s(c_i), "p_orig": po.map(s).unwrap_or(Value::String("err".into())),
                "out": po.map(|po| s(max_principal(ltv0, c_i, po).unwrap())).unwrap_or(Value::String("err".into()))},
            "jump_bound_bps": {"t": s(p.base), "supply": s(p.supply), "x_bps": x_bps, "c_new_tot": s(c_tot), "fee_bps": s(p.all_in_fee_bps_worst()),
                "out": jump_bound_bps(p.base, p.supply, x_bps, c_tot, p.all_in_fee_bps_worst()).unwrap().map(s).unwrap_or(Value::Null)},
            "ltv0_eff": {"ltv0_bps": ltv0, "jb_applies": jb_applies, "x_bps": x_bps, "c_new_tot": s(c_tot),
                "out": ltv0_eff(ltv0 as u16, jb_applies, &p, x_bps, c_tot).map(s).unwrap_or(Value::String("err".into()))},
            "p_needed": {"debt": s(debt), "value": s(v), "tau_bps": tau, "pi_bps": pi, "out": s(need)},
            "size_sale": {"need": s(need), "cap": s(c_i), "out": opt_u64(size_sale(&p, need, c_i))},
            "penalty_split": {"proceeds": s(proceeds), "debt": s(debt), "pi_bps": pi, "penalty": s(pen), "keeper": s(k), "insurance": s(i), "lenders": s(l)},
            "slip_bps": {"t": t, "out": slip_bps(t)},
        }));
    }

    let mut interest = vec![];
    for _ in 0..n {
        let p = r.range(100_000_000, 50_000_000_000);
        let rate = r.range(2_400, 9_600) as u32;
        let t0 = r.range(1_700_000_000, 1_800_000_000) as i64;
        let term_end = t0 + 86_400 * r.range(1, 30) as i64;
        let now = t0 + r.range(0, 40 * 86_400) as i64;
        let o = owed(p, rate, t0, term_end, now).unwrap();
        interest.push(json!({"principal": s(p), "rate_bps": rate, "t0": t0, "term_end": term_end, "now": now,
            "base": s(o.base_interest), "extra": s(o.extra_interest)}));
    }

    let mut pool_v = vec![];
    let mut pool: Pool = anchor_lang::AccountDeserialize::try_deserialize_unchecked(&mut &vec![0u8; 8 + <Pool as anchor_lang::Space>::INIT_SPACE][..]).unwrap();
    pool.lender_share_bps = 8_500;
    pool.insurance_share_bps = 1_000;
    pool.treasury_share_bps = 500;
    pool.rate = vouch::RateParams { u_opt_bps: 6_000, slope1_bps: 1_000, slope2_bps: 8_000, l1_base_bps: 2_400, l2_base_bps: 3_600 };
    for _ in 0..n {
        let borrowed = r.range(0, 10_000_000_000_000) as u128;
        let idle = r.range(0, 10_000_000_000_000);
        let u = pool.utilization_bps(borrowed, idle);
        let interest = r.range(0, 1_000_000_000);
        let (l, i, t) = pool.split_interest(interest).unwrap();
        pool_v.push(json!({"borrowed": s(borrowed), "idle": s(idle), "utilization_bps": u, "rate_curve_bps": pool.rate_curve_bps(u),
            "interest": s(interest), "split": {"lenders": s(l), "insurance": s(i), "treasury": s(t)}}));
    }

    // oracle sequence
    let mut o: Box<Oracle> = Box::new(anchor_lang::__private::bytemuck::Zeroable::zeroed());
    let p0 = Q64 / 1_000;
    let (mut slot, mut ts) = (1u64, 1_000i64);
    o.init(Default::default(), slot, ts, p0, p0);
    let mut steps = vec![];
    let mut p = p0;
    for _ in 0..80 {
        slot += r.range(1, 300);
        ts += r.range(1, 120) as i64;
        p = p / 100 * r.range(70, 130) as u128;
        let res = o.observe(slot, ts, p).unwrap();
        steps.push(json!({"slot": s(slot), "ts": ts, "p_mid_q64": s(p),
            "appended": res.appended, "twap30_q64": s(res.twap30_q64), "p_stable_q64": s(res.p_stable_q64)}));
    }
    let lp = |x: Option<(i64, u128)>| x.map(|(t, p)| json!({"ts": t, "p_q64": s(p)})).unwrap_or(Value::Null);
    let oracle = json!({
        "init": {"slot": "1", "ts": 1000, "p_q64": s(p0), "min_spacing_s": 60, "max_dev_bps": 1000},
        "steps": steps,
        "end": {
            "twap120_before_last_slot": o.twap(120, slot).map(s).unwrap_or(Value::Null),
            "twap120_before_next_slot": o.twap(120, slot + 1).map(s).unwrap_or(Value::Null),
            "twap1800_before_next_slot": o.twap(1_800, slot + 1).map(s).unwrap_or(Value::Null),
            "last_prior_same_slot": lp(o.last_prior(slot)),
            "last_prior_next_slot": lp(o.last_prior(slot + 1)),
            // confirmation ring (unclamped TWAP_2m, two-sample HARD/SOFT-1 confirmation)
            "twap_conf120_before_next_slot": o.twap_conf(120, slot + 1, ts).map(s).unwrap_or(Value::Null),
            "confirm_pair_next_slot_now_ts": o.confirm_pair(slot + 1, ts).map(s).unwrap_or(Value::Null),
            "conf_count": o.conf_count,
        }
    });
    // dense keeper cadence (every 5–15 s) so the confirmation ring has a TWAP_2m
    let mut od: Box<Oracle> = Box::new(anchor_lang::__private::bytemuck::Zeroable::zeroed());
    let (mut dslot, mut dts) = (1u64, 1_000i64);
    od.init(Default::default(), dslot, dts, p0, p0);
    let mut dsteps = vec![];
    let mut dp = p0;
    for _ in 0..40 {
        dslot += r.range(1, 40);
        dts += r.range(1, 15) as i64;
        dp = dp / 100 * r.range(85, 115) as u128;
        od.observe(dslot, dts, dp).unwrap();
        dsteps.push(json!({"slot": s(dslot), "ts": dts, "p_mid_q64": s(dp)}));
    }
    let oracle_dense = json!({
        "init": {"slot": "1", "ts": 1000, "p_q64": s(p0)},
        "steps": dsteps,
        "end": {
            "twap_conf120_before_next_slot": od.twap_conf(120, dslot + 1, dts).map(s).unwrap_or(Value::Null),
            "confirm_pair_next_slot_now_ts": od.confirm_pair(dslot + 1, dts).map(s).unwrap_or(Value::Null),
            "conf_count": od.conf_count,
        }
    });
    // manipulation bounds (docs/oracle-attack.md)
    let mut manip = vec![];
    for _ in 0..40 {
        let r_real = r.range(150_000_000_000, 20_000_000_000_000);
        let f = r.range(5, 125);
        let k = r.range(500, 20_000) as u16;
        let ltv0 = r.range(1_000, 3_000) as u16;
        let p_mid = (Q64 / 1_000) * r.range(1, 1_000) as u128 / 100;
        let p_ref = p_mid * r.range(100, 400) as u128 / 100;
        let qe = r.range(10_000_000_000, 20_000_000_000_000) as u128;
        let c = r.range(1_000_000, 1_000_000_000_000);
        let proceeds = r.range(1_000_000, 100_000_000_000);
        let cap = manipulation_cap(r_real, f, k).unwrap();
        let lp_supply = r.range(1_000_000, 10_000_000_000_000);
        let outstanding = r.range(0, lp_supply / 10);
        manip.push(json!({
            "r_real": s(r_real), "attack_fee_bps": s(f), "k_bps": k, "ltv0_bps": ltv0,
            "p_mid_q64": s(p_mid), "p_ref_q64": s(p_ref), "qe": s(qe), "c": s(c), "proceeds": s(proceeds),
            "lp_supply": s(lp_supply), "lp_outstanding": s(outstanding),
            "lp_locked_bps": s((lp_supply - outstanding) as u128 * 10_000 / lp_supply as u128),
            "manipulation_cap": s(cap),
            "collateral_within_cap": collateral_within_manip_cap(c, p_mid, ltv0, cap).unwrap(),
            "dislocation_gain": s(dislocation_gain(proceeds, p_mid, p_ref).unwrap()),
            "dislocation_budget": s(dislocation_budget(qe, f, p_mid, p_ref).unwrap()),
            "reserve_at_anchor": s(reserve_at_anchor(r_real, qe, p_mid, p_ref).unwrap()),
            "sale_window_limit": s(sale_window_limit(reserve_at_anchor(r_real, qe, p_mid, p_ref).unwrap(), f, k, ltv0).unwrap()),
            "anchor_value": s(anchor_value(c, p_mid, p_ref).unwrap()),
            "tokens_for_anchor_value": s(tokens_for_anchor_value(proceeds, p_mid, p_ref).unwrap()),
            "isqrt_ratio_q64": s(vouch::math::isqrt(vouch::math::mul_div_floor(p_ref, Q64, p_mid).unwrap())),
        }));
    }
    // f_a from a FeeConfig: min over tiers of protocol + lp × locked
    let mut fc = vec![0u8; 69 + 40 * 3];
    fc[65..69].copy_from_slice(&3u32.to_le_bytes());
    for (i, (lp_bps, pro, cre)) in [(2u64, 93u64, 30u64), (20, 5, 95), (20, 5, 5)].into_iter().enumerate() {
        let o = 69 + 40 * i;
        fc[o + 16..o + 24].copy_from_slice(&lp_bps.to_le_bytes());
        fc[o + 24..o + 32].copy_from_slice(&pro.to_le_bytes());
        fc[o + 32..o + 40].copy_from_slice(&cre.to_le_bytes());
    }
    let attack_fee: Vec<Value> = [0u64, 5_000, 9_939, 10_000]
        .into_iter()
        .map(|l| json!({"tiers_lp_pro_cre": [[2, 93, 30], [20, 5, 95], [20, 5, 5]], "lp_locked_bps": l,
            "attack_fee_bps": vouch::pump::attack_fee_bps(&fc, l).unwrap()}))
        .collect();

    // Diamond (SPEC §3.6): upfront fee, default split and payoff, brake, auction decay.
    // Drawn after every earlier section, so the existing vectors are unchanged.
    let mut diamond = vec![];
    for _ in 0..40 {
        let principal = r.range(100_000_000, 50_000_000_000);
        let fee_bps = r.range(50, 500) as u16;
        let fee_min = r.range(500_000, 10_000_000);
        let days = r.range(1, 7) as u16;
        let debt = r.range(1, 50_000_000_000);
        let pi = r.range(0, 800);
        let amount = r.range(0, debt * 2);
        let keeper = r.range(0, 1) == 1;
        let twap30 = (Q64 / 1_000) * r.range(1, 1_000) as u128 / 100;
        let twap_conf = if r.range(0, 2) == 0 { None } else { Some(twap30 * r.range(50, 150) as u128 / 100) };
        let p_mid = twap30 * r.range(70, 130) as u128 / 100;
        let start = (Q64 / 1_000) * r.range(1, 1_000) as u128;
        let elapsed = r.range(0, 900) as i64;
        let fin = r.range(0, 1) == 1;
        let sp = vouch::diamond_split(amount, debt, pi, keeper).unwrap();
        let reference = vouch::brake_ref(twap30, twap_conf);
        // grace fee: no new draws, so every vector above keeps its values
        let grace_dt = elapsed * 97;
        diamond.push(json!({
            "principal": s(principal), "fee_bps_7d": fee_bps, "fee_min": s(fee_min), "days": days,
            "fee": s(vouch::diamond_fee(principal, fee_bps, fee_min, days).unwrap()),
            "debt": s(debt), "pi_bps": s(pi), "amount": s(amount), "keeper": keeper,
            "payoff": s(vouch::diamond_payoff(debt, pi).unwrap()),
            "split": {"penalty": s(sp.penalty), "keeper_fee": s(sp.keeper_fee), "insurance_fee": s(sp.insurance_fee),
                "lender_fee": s(sp.lender_fee), "debt_repaid": s(sp.debt_repaid), "surplus": s(sp.surplus)},
            "twap30_q64": s(twap30), "twap_conf_q64": twap_conf.map(s).unwrap_or(Value::Null), "p_mid_q64": s(p_mid),
            "brake_ref_q64": s(reference), "brake_clear": vouch::brake_clear(p_mid, reference),
            "auction_start_q64": s(start), "auction_elapsed": elapsed, "auction_final": fin,
            // a floor that binds on half the vectors (no new draws)
            "auction_floor_q64": s(if fin { start * 3 / 5 } else { 0 }),
            "auction_price_q64": s(vouch::diamond_auction_price(start, elapsed, if fin { start * 3 / 5 } else { 0 }).unwrap()),
            "grace_dt": grace_dt, "grace_fee": s(vouch::diamond_grace_fee(principal, fee_bps, grace_dt).unwrap()),
            "floor_collateral": s(principal),
            "floor_q64": s(vouch::diamond_floor_q64(vouch::diamond_payoff(debt, pi).unwrap(), principal).unwrap()),
        }));
    }

    // Borrow quote (owner spec 2026-12-14): quote_borrow, trigger_price, snapshot_at_price,
    // reserve_at_price and the Flex surplus-only penalty. Drawn after every earlier section, so
    // the existing vectors are unchanged. Bags from a few tokens to half the pool (NotSellable),
    // with and without existing Flex collateral, insider share across the 10% jump-bound line.
    let mut borrow = vec![];
    for i in 0..60 {
        let p = snap(&mut r);
        let p_mid = p.p_mid_q64().unwrap();
        let tokens = match r.range(0, 3) {
            0 => r.range(1, 1_000),
            1 => r.range(1, p.base / 1_000),
            2 => r.range(p.base / 1_000, p.base / 50),
            _ => r.range(p.base / 20, p.base / 2),
        };
        let c_flex = if r.range(0, 2) == 0 { 0 } else { r.range(1, p.base / 30) };
        let twap30 = p_mid / 100 * r.range(85, 115) as u128;
        let p_stable = p_mid / 100 * r.range(80, 105) as u128;
        let ltv_ceiling = if i % 3 == 0 { r.range(3_000, 8_300) as u16 } else { 8_300 };
        let x_bps = r.range(0, 3_000) as u16;
        let jb = x_bps >= 1_000;
        let lt = if i % 4 == 0 { r.range(8_500, 9_500) as u16 } else { 9_000 };
        let quote = match quote_borrow(&p, c_flex, tokens, twap30, p_stable, ltv_ceiling, jb, x_bps, lt) {
            Ok(q) => json!({"exit_lamports": s(q.exit_lamports), "impact_bps": s(q.impact_bps), "ltv0_bps": s(q.ltv0_bps),
                "value_lamports": s(q.value_lamports), "max_borrow": s(q.max_borrow), "trigger_price_q64": s(q.trigger_price_q64)}),
            Err(_) => Value::String("err".into()),
        };
        let p_at = p_mid / 100 * r.range(5, 300) as u128;
        let moved = snapshot_at_price(&p, p_mid, p_at)
            .map(|m| json!({"base": s(m.base), "qe": s(m.qe), "r_real": s(m.r_real)}))
            .unwrap_or(Value::String("err".into()));
        let c_tot = c_flex.saturating_add(tokens).max(1);
        let c_i = r.range(1, c_tot);
        let debt = r.range(1, loan_value(&p, c_i, c_tot).unwrap_or(0).max(2));
        let proceeds = r.range(0, debt * 2);
        let pi = r.range(0, 1_000);
        let (pen, k, ins, l) = vouch::ledger::surplus_penalty(proceeds, debt, pi).unwrap();
        borrow.push(json!({
            "snap": snap_json(&p), "p_mid_q64": s(p_mid), "c_flex": s(c_flex), "tokens": s(tokens),
            "twap30": s(twap30), "p_stable": s(p_stable), "ltv_ceiling_bps": ltv_ceiling, "jb_applies": jb, "x_bps": x_bps, "lt_bps": lt,
            "quote_borrow": quote,
            "p_at": s(p_at), "snapshot_at_price": moved,
            "reserve_at_price": opt_u64(reserve_at_price(p.r_real, p.qe, p_mid, p_at)),
            "trigger_price": {"c_i": s(c_i), "c_tot": s(c_tot), "debt": s(debt), "lt_bps": lt,
                "out": opt_u128(trigger_price(&p, p_mid, c_i, c_tot, debt, lt))},
            "surplus_penalty": {"proceeds": s(proceeds), "debt": s(debt), "pi_bps": pi, "penalty": s(pen), "keeper": s(k), "insurance": s(ins), "lenders": s(l)},
        }));
    }

    // Market::effective_debt_cap under the single TIER (19 bps of R, no growth), after `borrow`
    let mut debt_cap = vec![];
    let mut mk: vouch::state::Market = anchor_lang::AccountDeserialize::try_deserialize_unchecked(
        &mut &vec![0u8; 8 + <vouch::state::Market as anchor_lang::Space>::INIT_SPACE][..],
    )
    .unwrap();
    for _ in 0..20 {
        mk.base_debt_cap = if r.range(0, 2) == 0 { u64::MAX } else { r.range(1_000_000_000, 50_000_000_000) };
        mk.listed_at = 1_700_000_000;
        mk.fee_routed = r.range(0, 1) == 1;
        let age = r.range(0, 120 * 86_400) as i64;
        let backing = r.range(0, 5_000_000_000);
        let rr = r.range(150_000_000_000, 20_000_000_000_000);
        let equity = r.range(1_000_000_000, 100_000_000_000_000) as u128;
        let manip = if r.range(0, 2) == 0 { u64::MAX } else { r.range(100_000_000, 20_000_000_000) };
        let (cap, base) = mk.effective_debt_cap(&vouch::state::Limits::DEFAULT, rr, mk.listed_at + age, backing, equity, manip).unwrap();
        debt_cap.push(json!({"base_debt_cap": s(mk.base_debt_cap), "age_s": age, "fee_routed": mk.fee_routed, "backing": s(backing),
            "r": s(rr), "equity": s(equity), "manip": s(manip), "cap": s(cap), "base": s(base)}));
    }

    // PDAs from fixed inputs (multi-byte ids catch endianness / seed-order slips)
    use vouch::constants::*;
    let id = vouch::ID;
    let p = |seeds: &[&[u8]]| s(anchor_lang::prelude::Pubkey::find_program_address(seeds, &id).0);
    let mint = anchor_lang::prelude::Pubkey::new_from_array([1; 32]);
    let who = anchor_lang::prelude::Pubkey::new_from_array([2; 32]);
    let pool_k = anchor_lang::prelude::Pubkey::find_program_address(&[SEED_POOL], &id).0;
    let market = anchor_lang::prelude::Pubkey::find_program_address(&[SEED_MARKET, mint.as_ref()], &id).0;
    let loan_id: u64 = 0x0102_0304_0506;
    let seq: u64 = 300;
    let pdas = json!({
        "program_id": s(id), "mint": s(mint), "wallet": s(who), "loan_id": s(loan_id), "seq": s(seq),
        "config": p(&[SEED_CONFIG]), "pool": s(pool_k),
        "pool_vault": p(&[SEED_POOL_VAULT, pool_k.as_ref()]),
        "insurance": p(&[SEED_INSURANCE, pool_k.as_ref()]),
        "treasury": p(&[SEED_TREASURY, pool_k.as_ref()]),
        "lender_senior": p(&[SEED_LENDER, pool_k.as_ref(), &[0], who.as_ref()]),
        "lender_junior": p(&[SEED_LENDER, pool_k.as_ref(), &[1], who.as_ref()]),
        "withdraw_request": p(&[SEED_WREQ, pool_k.as_ref(), &seq.to_le_bytes()]),
        "junior_unstake": p(&[SEED_JUNSTAKE, pool_k.as_ref(), who.as_ref()]),
        "market": s(market),
        "oracle": p(&[SEED_ORACLE, market.as_ref()]),
        "seller": p(&[SEED_SELLER, market.as_ref()]),
        "loan": p(&[SEED_LOAN, who.as_ref(), mint.as_ref(), &loan_id.to_le_bytes()]),
        "loan_lock": p(&[SEED_LOAN_LOCK, market.as_ref(), who.as_ref()]),
        "borrower": p(&[SEED_BORROWER, who.as_ref()]),
        "blocked": p(&[SEED_BLOCKED, market.as_ref(), who.as_ref()]),
        "backing": p(&[SEED_BACKING, mint.as_ref()]),
        "fee_sink": p(&[SEED_FEE_SINK, mint.as_ref()]),
        "backing_unstake": p(&[SEED_BUNSTAKE, mint.as_ref(), who.as_ref()]),
        "diamond_book": p(&[SEED_DIAMOND_BOOK]),
        "diamond_market": p(&[SEED_DIAMOND, market.as_ref()]),
        "diamond_loan": p(&[SEED_DLOAN, who.as_ref(), mint.as_ref(), &loan_id.to_le_bytes()]),
    });

    let out = json!({
        "generator": "program/programs/vouch/tests/golden_vectors.rs",
        "seed": "0x5eed0f70c4",
        "quote": quote, "risk": risk, "interest": interest, "pool": pool_v, "oracle": oracle, "pdas": pdas,
        "manip": manip, "attack_fee": attack_fee, "oracle_dense": oracle_dense, "diamond": diamond, "borrow": borrow, "debt_cap": debt_cap,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/golden-vectors.json");
    std::fs::write(&path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
    // self-consistency: every quote's live net ≤ r_real
    for q in out["quote"].as_array().unwrap() {
        let net: u128 = q["quote_live"]["net"].as_str().unwrap().parse().unwrap();
        let rr: u128 = q["snap"]["r_real"].as_str().unwrap().parse().unwrap();
        assert!(net <= rr);
    }
}
