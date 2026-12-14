//! Sustained-dump attack model (docs/oracle-attack.md, InternalReview H-2).
//!
//! An attacker with no arbitrage against them dumps the canonical pool by δ, our engine
//! sells collateral into the dumped pool (owner spec 2026-12-14: LT = LT_full, so every breach
//! is one HARD sale of debt × (1 + π), the penalty paid only from the surplus),
//! then the attacker buys back until the pool's base reserve is where it started.
//! PnL = dump receipts − rebuy cost + (tokens they end up with) × p0, i.e. the tokens
//! they bought from our sales are marked at the pre-dump price (pro-attacker).
//!
//! The attacker pays only the fee it cannot recapture, f_a = protocol + lp × burned LP
//! share, per tier (the creator fee is excluded: a creator-attacker collects it). Our
//! sales pay the full tier fee. The program sizes the cap with the minimum f_a over all
//! tiers (`pump::attack_fee_bps`), so every tier is covered.
//!
//! Host-only: no LiteSVM. The LiteSVM side (cap enforcement on chain) is in
//! test_liquidation.rs `h2_*`.
mod common;
use base64::Engine;
use common::fixtures_dir;

const LTV0: f64 = 0.83;
const LT: f64 = 0.90;
const LT_FULL: f64 = 0.90;
const PI: f64 = 0.10;

struct Pool {
    x: f64,
    y: f64,
}
impl Pool {
    fn sell(&mut self, q: f64, f: f64) -> f64 {
        let g = self.y * q / (self.x + q);
        self.x += q;
        self.y -= g;
        g * (1.0 - f)
    }
    fn quote(&self, q: f64, f: f64) -> f64 {
        self.y * q / (self.x + q) * (1.0 - f)
    }
    /// smallest q whose quote ≥ need (or `cap`)
    fn size(&self, need: f64, cap: f64, f: f64) -> f64 {
        if self.quote(cap, f) < need {
            return cap;
        }
        let (mut lo, mut hi) = (0.0, cap);
        for _ in 0..80 {
            let m = (lo + hi) / 2.0;
            if self.quote(m, f) >= need {
                hi = m;
            } else {
                lo = m;
            }
        }
        hi
    }
}

/// Attacker PnL (SOL) for one dump of depth `d` held through one sale window.
/// `book_v` = collateral value at p0, `ltv` = book LTV, `sale_limit` = anchor value our
/// engine may sell in the window (sale-time cap; f64::INFINITY = none).
fn attack(r: f64, book_v: f64, ltv: f64, d: f64, f_att: f64, f_sale: f64, sale_limit: f64) -> f64 {
    let x0 = 1e9;
    let p0 = r / x0;
    let mut pool = Pool { x: x0, y: r };
    let mut c = book_v / p0;
    let mut debt = ltv * book_v;
    let out = pool.sell(x0 / (1.0 - d).sqrt() - x0, f_att);
    let (mut sold, mut rounds) = (0.0, 0);
    for _ in 0..60 {
        if c <= 0.0 || debt <= 0.0 {
            break;
        }
        let v = pool.quote(c, f_sale);
        let l = debt / v;
        if l < LT {
            break;
        }
        let mut s = if l >= LT_FULL {
            pool.size(debt * (1.0 + PI), c, f_sale)
        } else {
            let need = (debt - LTV0 * v) / (1.0 / (1.0 + PI) - LTV0);
            let close = if rounds == 0 { 0.2 } else { 0.5 };
            pool.size(need, c, f_sale).min(c * close)
        };
        // sale-time cap: anchor value (p0) of what is sold in this window
        s = s.min((sale_limit - sold * p0).max(0.0) / p0);
        if s <= 0.0 {
            break;
        }
        let p = pool.sell(s, f_sale);
        c -= s;
        sold += s;
        rounds += 1;
        // ledger::surplus_penalty: debt first, the penalty only out of what is left
        let pen = (debt * PI).min((p - debt).max(0.0));
        debt = (debt - (p - pen)).max(0.0);
    }
    // buy back to x0
    let g = pool.y * pool.x / x0 - pool.y;
    let cost = g * (1.0 + f_att);
    out - cost + sold * p0
}

/// Worst case over dump depth and book LTV (10% … 89%: up to LTV0 plus interest, just under LT).
fn worst(r: f64, book_v: f64, f_att: f64, f_sale: f64, sale_limit: f64) -> (f64, f64, f64) {
    let mut w = (f64::MIN, 0.0, 0.0);
    for ltv in [0.10, 0.30, 0.50, 0.70, 0.83, 0.86, 0.89] {
        for di in 1..99 {
            let d = di as f64 / 100.0;
            let pnl = attack(r, book_v, ltv, d, f_att, f_sale, sale_limit);
            if pnl > w.0 {
                w = (pnl, d, ltv);
            }
        }
    }
    w
}

struct Tier {
    f_att: f64,
    f_sale: f64,
}

/// Fee tiers and the program's f_a from the mainnet FeeConfig + LP mint fixtures.
fn mainnet_fees() -> (Vec<Tier>, f64) {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fixtures_dir().join("mainnet.json")).unwrap()).unwrap();
    let acc = |k: &str| -> Vec<u8> {
        let a = j["accounts"].as_array().unwrap().iter().find(|a| a["pubkey"] == k).unwrap();
        base64::engine::general_purpose::STANDARD.decode(a["data"].as_str().unwrap()).unwrap()
    };
    let fc = acc("5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx");
    let pool = acc(j["meta"]["pool"].as_str().unwrap());
    let lp = acc(j["meta"]["lp_mint"].as_str().unwrap());
    let u64_at = |d: &[u8], o: usize| u64::from_le_bytes(d[o..o + 8].try_into().unwrap());
    let lp_supply = u64_at(&pool, 203);
    let outstanding = u64_at(&lp, 36);
    let locked_bps = (lp_supply - outstanding.min(lp_supply)) as u128 * 10_000 / lp_supply as u128;
    let f_a_program = vouch::pump::attack_fee_bps(&fc, locked_bps as u64).unwrap() as f64 / 1e4;
    let n = u32::from_le_bytes(fc[65..69].try_into().unwrap()) as usize;
    let tiers = (0..n)
        .map(|i| {
            let o = 69 + 40 * i;
            let (lp, pro, cre) = (u64_at(&fc, o + 16), u64_at(&fc, o + 24), u64_at(&fc, o + 32));
            Tier {
                f_att: (pro as f64 + lp as f64 * locked_bps as f64 / 1e4) / 1e4,
                f_sale: (lp + pro + cre) as f64 / 1e4,
            }
        })
        .collect();
    (tiers, f_a_program)
}

const RESERVES: [f64; 5] = [150.0, 300.0, 1_000.0, 5_000.0, 20_000.0];

/// The book the program admits at open: debt ≤ k·f_a·R and collateral ≤ k·f_a·R/LTV0.
fn book_at_cap(k: f64, f_a: f64, r: f64) -> f64 {
    k * f_a * r / LTV0
}

#[test]
fn default_k_is_unprofitable_at_every_reserve_and_fee_tier() {
    let (tiers, f_a) = mainnet_fees();
    assert!(f_a > 0.002 && f_a < 0.003, "f_a on the fixture pool: {f_a}");
    let k = vouch::constants::DEFAULT_MANIP_K_BPS as f64 / 1e4;
    for r in RESERVES {
        let v = book_at_cap(k, f_a, r);
        for (i, t) in tiers.iter().enumerate() {
            let (pnl, d, ltv) = worst(r, v, t.f_att, t.f_sale, v);
            assert!(pnl < 0.0, "R={r} tier {i}: attacker +{pnl:.4} SOL at d={d} ltv={ltv}");
        }
    }
}

/// Proves the model can fail: above the no-arbitrage break-even the same attack is profitable.
#[test]
fn k_above_break_even_is_profitable() {
    let (tiers, f_a) = mainnet_fees();
    let cheapest = tiers.iter().min_by(|a, b| a.f_att.partial_cmp(&b.f_att).unwrap()).unwrap();
    for r in RESERVES {
        let v = book_at_cap(1.2, f_a, r);
        let (pnl, ..) = worst(r, v, cheapest.f_att, cheapest.f_sale, v);
        assert!(pnl > 0.0, "R={r}: expected a profitable attack at k=1.2, got {pnl}");
    }
}

/// Break-even k at 83% LTV with whole-position sales, and the default's margin. RiskDesk's
/// pool model (ops/lug/HIGH-LTV.md §5.1, b = 0) puts it at 0.21%·R ≈ k 0.84; the listing
/// default 0.76 applies research/11's 0.911 margin. This harness must agree within that
/// margin: a refresh of `mainnet_fees()` that lowers f_att can flip it, and then k must come
/// down (and k above ~0.8 needs a program re-review in any case, R6b-L1).
#[test]
fn break_even_k_and_margin() {
    let (tiers, f_a) = mainnet_fees();
    let t = tiers.iter().min_by(|a, b| a.f_att.partial_cmp(&b.f_att).unwrap()).unwrap();
    let r = 1_000.0;
    let (mut lo, mut hi) = (0.1, 1.0);
    for _ in 0..30 {
        let m = (lo + hi) / 2.0;
        let v = book_at_cap(m, f_a, r);
        if worst(r, v, t.f_att, t.f_sale, v).0 > 0.0 {
            hi = m;
        } else {
            lo = m;
        }
    }
    println!("break-even k* = {lo:.4} (f_a = {f_a})");
    let k = vouch::constants::DEFAULT_MANIP_K_BPS as f64 / 1e4;
    assert!(lo > 0.76 && lo < 1.2, "k* = {lo}");
    assert!(k <= lo * 0.911, "default k {k} vs k* {lo}");
}

/// Drift after open (review gaps): a price rise ×g makes the book worth more relative
/// to the pool (V/R ×√g). Without the sale-time cap the attack turns profitable; with
/// it (limit computed from the live pool), one window stays unprofitable.
#[test]
fn sale_time_cap_covers_price_drift_after_open() {
    let (tiers, f_a) = mainnet_fees();
    let t = tiers.iter().min_by(|a, b| a.f_att.partial_cmp(&b.f_att).unwrap()).unwrap();
    let k = vouch::constants::DEFAULT_MANIP_K_BPS as f64 / 1e4;
    let r0 = 1_000.0;
    let v0 = book_at_cap(k, f_a, r0);
    let mut profitable_without_cap = false;
    for g in [1.25, 1.3, 2.0, 5.0, 10.0] {
        let r1 = r0 * f64::sqrt(g);
        let v1 = v0 * g;
        let limit = book_at_cap(k, f_a, r1);
        let (pnl, d, ltv) = worst(r1, v1, t.f_att, t.f_sale, limit);
        assert!(pnl < 0.0, "pump ×{g}: +{pnl} at d={d} ltv={ltv}");
        if worst(r1, v1, t.f_att, t.f_sale, f64::INFINITY).0 > 0.0 {
            profitable_without_cap = true;
        }
    }
    assert!(profitable_without_cap, "the drift case must be a real risk without the sale-time cap");
}

/// LP withdrawals shrink R without moving the price; the live-R limit follows.
#[test]
fn sale_time_cap_covers_lp_withdrawal() {
    let (tiers, f_a) = mainnet_fees();
    let t = tiers.iter().min_by(|a, b| a.f_att.partial_cmp(&b.f_att).unwrap()).unwrap();
    let k = vouch::constants::DEFAULT_MANIP_K_BPS as f64 / 1e4;
    let r0 = 1_000.0;
    let v0 = book_at_cap(k, f_a, r0);
    for keep in [0.7, 0.5, 0.3] {
        let r1 = r0 * keep;
        let limit = book_at_cap(k, f_a, r1);
        let (pnl, ..) = worst(r1, v0, t.f_att, t.f_sale, limit);
        assert!(pnl < 0.0, "LP down to {keep}: +{pnl}");
    }
}
