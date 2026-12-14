use crate::constants::*;
use crate::math::*;
use anchor_lang::prelude::*;

/// One spaced, clamped ring observation. Prices are q64.64 lamports per base
/// unit stored as little-endian bytes so the zero-copy layout is identical on
/// host and SBF.
#[zero_copy]
#[derive(Default, Debug)]
pub struct Observation {
    pub slot: u64,
    pub ts: i64,
    /// clamped price used for the cumulative
    pub p_q64: [u8; 16],
    /// wrapping cumulative Σ p_obs·Δt
    pub cum_q64: [u8; 16],
}

#[zero_copy]
#[derive(Default, Debug)]
pub struct LastObs {
    pub slot: u64,
    pub ts: i64,
    /// raw, unclamped p_mid
    pub p_q64: [u8; 16],
}

impl Observation {
    pub fn p(&self) -> u128 {
        u128::from_le_bytes(self.p_q64)
    }
    pub fn cum(&self) -> u128 {
        u128::from_le_bytes(self.cum_q64)
    }
}
impl LastObs {
    pub fn p(&self) -> u128 {
        u128::from_le_bytes(self.p_q64)
    }
}

/// Per-market price oracle (SPEC §4.2–§4.3).
///
/// Two rings with different jobs (README "Oracle"):
/// - `obs`: 60 s spaced, clamped ±10% against TWAP30. Slow and conservative; it
///   prices anything that grows borrowing power (TWAP30, stable price) and anchors
///   the dislocation budget and the auction floor.
/// - `conf`: raw p_mid, at most one sample per slot, ≥ 2 s apart, each sample
///   weighing ≤ 15 s. Unclamped TWAP_2m for liquidation/protection confirmations,
///   so a sustained crash confirms in about 2 min, while a one-slot dump
///   moves it by ≤ 1/8 of the dump.
///
/// The fields after `max_dev_bps` were added in v2 (`migrate_oracle` grows v1 accounts).
#[account(zero_copy)]
#[derive(Debug)]
pub struct Oracle {
    pub market: Pubkey,
    pub obs: [Observation; OBS_LEN],
    /// written by every protocol read, no spacing
    pub last: LastObs,
    /// the `last` value from the most recent earlier slot
    pub prior: LastObs,
    pub p_stable_q64: [u8; 16],
    pub stable_ts: i64,
    pub head: u16,
    pub count: u16,
    pub min_spacing_s: u16,
    pub max_dev_bps: u16,
    // ---- v2
    pub conf: [LastObs; CONF_LEN],
    pub conf_head: u16,
    pub conf_count: u16,
    /// manipulation cap k (bps): token debt ≤ k·f_a·R_real (docs/oracle-attack.md)
    pub manip_k_bps: u16,
    pub _pad: u16,
    /// dislocation budget window (TWAP-confirmed sales)
    pub budget_start_ts: i64,
    /// estimated attacker gain booked in the current window, lamports
    pub budget_used: u64,
    /// sale-time manipulation cap window (every sale path, H-2)
    pub sale_start_ts: i64,
    /// anchor value of collateral sold in the current window, lamports
    pub sale_used: u64,
    /// first observation of the current R < 150 SOL run (M-4), 0 when R is fine
    pub r_low_since: i64,
}

/// Byte length of a v1 (pre-confirmation-ring) Oracle account, discriminator included.
pub const ORACLE_V1_LEN: usize = 8 + 32 + 48 * OBS_LEN + 32 + 32 + 16 + 8 + 8;
pub const ORACLE_LEN: usize = 8 + std::mem::size_of::<Oracle>();

pub struct ObserveResult {
    pub appended: bool,
    pub twap30_q64: u128,
    pub p_stable_q64: u128,
}

/// The confirmation-ring reads of one decision (`Oracle::conf_reads`).
pub struct ConfReads {
    /// unclamped TWAP over the window (`Oracle::twap_conf`)
    pub twap_conf: Option<u128>,
    /// the two newest earlier-slot samples, newest first, when the newer is ≤ 15 s old
    pub pair: Option<(u128, u128)>,
    /// `Oracle::sale_anchor`
    pub sale_anchor: Option<u128>,
    /// the newest earlier-slot sample when ≤ 15 s old (the confirmed-slide floor, K-22)
    pub newest: Option<u128>,
}

/// `p · m`, `None` on overflow, with u64 multiplies only when `m` < 2³² (an SBF u128
/// `checked_mul` is a software routine; this runs once per ring sample).
#[inline]
fn mul_small(p: u128, m: u64) -> Option<u128> {
    if m >> 32 != 0 {
        return p.checked_mul(m as u128);
    }
    let (lo, hi) = (p as u64, (p >> 64) as u64);
    let hi_m = if hi == 0 { 0 } else { hi.checked_mul(m)? };
    let low = ((lo & 0xffff_ffff) * m) as u128 + ((((lo >> 32) * m) as u128) << 32);
    ((hi_m as u128) << 64).checked_add(low)
}

impl Oracle {
    pub fn p_stable(&self) -> u128 {
        u128::from_le_bytes(self.p_stable_q64)
    }

    fn idx_back(&self, k: usize) -> usize {
        (self.head as usize + OBS_LEN - k) % OBS_LEN
    }

    /// `p_stable0` ≤ `p`: the listing starts the stable price at min(p_mid, reference).
    pub fn init(&mut self, market: Pubkey, slot: u64, ts: i64, p: u128, p_stable0: u128) {
        self.market = market;
        self.min_spacing_s = MIN_OBS_SPACING_S as u16;
        self.max_dev_bps = OBS_CLAMP_BPS as u16;
        self.head = 0;
        self.count = 1;
        self.obs[0] = Observation { slot, ts, p_q64: p.to_le_bytes(), cum_q64: 0u128.to_le_bytes() };
        self.last = LastObs { slot, ts, p_q64: p.to_le_bytes() };
        self.prior = self.last;
        self.p_stable_q64 = p_stable0.min(p).to_le_bytes();
        self.stable_ts = ts;
        self.init_v2();
        self.record_conf(slot, ts, p);
    }

    /// Defaults for the v2 fields (new listings and `migrate_oracle`).
    pub fn init_v2(&mut self) {
        self.conf_head = 0;
        self.conf_count = 0;
        self.manip_k_bps = DEFAULT_MANIP_K_BPS;
        self.budget_start_ts = 0;
        self.budget_used = 0;
        self.sale_start_ts = 0;
        self.sale_used = 0;
        self.r_low_since = 0;
    }

    /// Record an observation of raw `p_mid` (§4.2, §4.3). Decisions must read
    /// prior-slot values *before* calling this.
    pub fn observe(&mut self, slot: u64, ts: i64, p_mid: u128) -> Result<ObserveResult> {
        let twap30 = self.twap(TWAP30_S, slot);
        let twap_conf = self.twap_conf(TWAP2M_S, slot, ts);
        self.observe_with(slot, ts, p_mid, twap30, twap_conf)
    }

    /// `observe` with the prior-slot TWAP30 and TWAP_2m the caller already read
    /// (`io::observe` reads them for its decisions; computing them twice costs CU).
    pub fn observe_with(&mut self, slot: u64, ts: i64, p_mid: u128, twap30: Option<u128>, twap_conf: Option<u128>) -> Result<ObserveResult> {
        // last / prior
        if self.last.slot < slot {
            self.prior = self.last;
        }
        self.last = LastObs { slot, ts, p_q64: p_mid.to_le_bytes() };

        // stable price: rises ≤ 6%/h toward p_mid; follows down through the
        // confirmation TWAP_2m (clamped TWAP30 when the ring is sparse), never through
        // one sample, so an atomic dump → crank → rebuy cannot crash it (M-4)
        let twap_prev = twap30.unwrap_or(p_mid);
        let p_down = twap_conf.unwrap_or(twap_prev);
        let prev = self.p_stable();
        let dt = (ts - self.stable_ts).clamp(0, HOUR) as u128;
        let growth = mul_div_floor(prev, STABLE_GROWTH_BPS_PER_HOUR as u128 * dt, BPS as u128 * HOUR as u128)?;
        let cap = prev.saturating_add(growth);
        let stable = p_mid.max(p_down).min(cap);
        self.p_stable_q64 = stable.to_le_bytes();
        if ts > self.stable_ts {
            self.stable_ts = ts;
        }

        self.record_conf(slot, ts, p_mid);

        // spaced ring append with ±10% clamp against the previous TWAP30
        let newest = self.obs[self.head as usize];
        let mut appended = false;
        if self.count == 0 || ts - newest.ts >= self.min_spacing_s as i64 {
            let dev = self.max_dev_bps as u128;
            let lo = mul_div_floor(twap_prev, BPS as u128 - dev, BPS as u128)?;
            let hi = mul_div_floor(twap_prev, BPS as u128 + dev, BPS as u128)?;
            let p_obs = p_mid.clamp(lo, hi);
            // previous price held over the elapsed interval (Uniswap-style): a new,
            // possibly manipulated sample only counts from the moment it is observed
            let dts = (ts - newest.ts).max(0) as u128;
            let cum = newest.cum().wrapping_add(newest.p().wrapping_mul(dts));
            let next = (self.head as usize + 1) % OBS_LEN;
            self.obs[next] = Observation { slot, ts, p_q64: p_obs.to_le_bytes(), cum_q64: cum.to_le_bytes() };
            self.head = next as u16;
            self.count = (self.count + 1).min(OBS_LEN as u16);
            appended = true;
        }
        Ok(ObserveResult { appended, twap30_q64: twap_prev, p_stable_q64: stable })
    }

    fn conf_back(&self, k: usize) -> LastObs {
        self.conf[(self.conf_head as usize + CONF_LEN - k) % CONF_LEN]
    }

    /// Append raw p_mid to the confirmation ring: the first observation of a slot,
    /// at least CONF_SPACING_S after the previous sample.
    fn record_conf(&mut self, slot: u64, ts: i64, p: u128) {
        let s = LastObs { slot, ts, p_q64: p.to_le_bytes() };
        if self.conf_count == 0 {
            self.conf_head = 0;
            self.conf[0] = s;
            self.conf_count = 1;
            return;
        }
        let newest = self.conf_back(0);
        if slot <= newest.slot || ts - newest.ts < CONF_SPACING_S {
            return;
        }
        let next = (self.conf_head as usize + 1) % CONF_LEN;
        self.conf[next] = s;
        self.conf_head = next as u16;
        self.conf_count = (self.conf_count + 1).min(CONF_LEN as u16);
    }

    /// Unclamped TWAP over `window` s ending at the newest confirmation sample from
    /// a slot before `before_slot`. Each sample holds its price until the next one,
    /// for at most CONF_MAX_HOLD_S; `None` unless samples cover ≥ 80% of the window
    /// and the newest one is at most CONF_MAX_HOLD_S older than `now_ts` (L-5).
    pub fn twap_conf(&self, window: i64, before_slot: u64, now_ts: i64) -> Option<u128> {
        self.conf_reads(window, before_slot, now_ts).twap_conf
    }

    /// Every confirmation-ring read a decision needs (`io::observe`), from one pass over the
    /// ring: `twap_conf` over `window`, the newest earlier-slot pair (`confirm_pair` /
    /// `cure_pair`) and the keeper-sale anchor (`sale_anchor`). Results are those of the
    /// separate scans (unit test `conf_reads_match_the_separate_scans`).
    pub fn conf_reads(&self, window: i64, before_slot: u64, now_ts: i64) -> ConfReads {
        let n = self.conf_count as usize;
        let mut r = ConfReads { twap_conf: None, pair: None, sale_anchor: None, newest: None };
        let Some(ke) = (0..n).find(|&k| self.conf_back(k).slot < before_slot) else {
            return r;
        };
        let a = self.conf_back(ke);
        // the next two earlier-slot samples after `a`, newest first
        let (mut b, mut c) = (None, None);
        let mut k = ke + 1;
        while k < n && c.is_none() {
            let o = self.conf_back(k);
            if o.slot < before_slot {
                if b.is_none() {
                    b = Some(o);
                } else {
                    c = Some(o);
                }
            }
            k += 1;
        }
        let a_fresh = now_ts - a.ts <= CONF_MAX_HOLD_S;
        r.newest = a_fresh.then(|| a.p());
        if let Some(b) = b {
            if a_fresh {
                r.pair = Some((a.p(), b.p()));
            }
        }
        r.sale_anchor = match (b, c) {
            (Some(b), Some(c)) => (a_fresh && now_ts - c.ts <= SALE_ANCHOR_MAX_AGE_S).then(|| median3(a.p(), b.p(), c.p())),
            _ => r.pair.map(|(x, y)| x.max(y)),
        };
        if !a_fresh {
            return r;
        }
        let end_ts = a.ts;
        let t_start = end_ts - window;
        let (mut next_ts, mut acc, mut covered) = (end_ts, 0u128, 0i64);
        for k in ke + 1..n {
            let o = self.conf_back(k);
            let seg_end = next_ts.min(o.ts + CONF_MAX_HOLD_S);
            let seg_start = o.ts.max(t_start);
            if seg_end > seg_start {
                let dt = seg_end - seg_start;
                let Some(acc2) = mul_small(o.p(), dt as u64).and_then(|x| acc.checked_add(x)) else {
                    return r;
                };
                acc = acc2;
                covered += dt;
            }
            if o.ts <= t_start {
                break;
            }
            next_ts = o.ts;
        }
        if covered <= 0 || (covered as u64) * BPS < (window as u64) * CONF_MIN_COVER_BPS {
            return r;
        }
        // the sum fits u64 for any realistic price (q64 × ≤ 120 s): native division (CU)
        r.twap_conf = Some(if acc <= u64::MAX as u128 { (acc as u64 / covered as u64) as u128 } else { acc / covered as u128 });
        r
    }

    /// Every price observed in [now − persist, now) holds `pred` (TP/SL, §6.9).
    /// Uses the confirmation ring, which must be fresh and gap-free (no gap > 15 s).
    /// When it does not reach back far enough, falls back to the spaced ring as well.
    pub fn held(&self, persist_s: i64, now_ts: i64, now_slot: u64, pred: impl Fn(u128) -> bool) -> bool {
        let from = now_ts - persist_s;
        let mut prev_ts = now_ts;
        for k in 0..self.conf_count as usize {
            let o = self.conf_back(k);
            if o.slot >= now_slot {
                continue;
            }
            if prev_ts - o.ts > CONF_MAX_HOLD_S || !pred(o.p()) {
                return false;
            }
            if o.ts <= from {
                return true;
            }
            prev_ts = o.ts;
        }
        self.held_spaced(persist_s, now_ts, now_slot, pred)
    }

    /// Dislocation budget (docs/oracle-attack.md): book `gain` in the rolling window;
    /// with `limit`, refuse when the window total would exceed it. A sale that books no gain
    /// (sold at or above the anchor) passes even when HARD/SOFT-1 already used the window:
    /// it adds nothing to an attacker's take, and refusing it would hold SOFT-2/ADL/SL back
    /// for up to DISLOCATION_WINDOW_S after any liquidation.
    pub fn charge_dislocation(&mut self, now_ts: i64, gain: u64, limit: Option<u64>) -> Result<()> {
        if now_ts - self.budget_start_ts >= DISLOCATION_WINDOW_S {
            self.budget_start_ts = now_ts;
            self.budget_used = 0;
        }
        let used = self.budget_used.saturating_add(gain);
        if let Some(l) = limit {
            require!(gain == 0 || used <= l, crate::error::VouchError::DislocationBudget);
        }
        self.budget_used = used;
        Ok(())
    }

    /// Sale-time manipulation cap (H-2): lamports of anchor value still sellable in
    /// the current SALE_WINDOW_S window under `limit`.
    pub fn sale_room(&self, now_ts: i64, limit: u64) -> u64 {
        if now_ts - self.sale_start_ts >= SALE_WINDOW_S {
            limit
        } else {
            limit.saturating_sub(self.sale_used)
        }
    }

    /// Book `value` against the window; refuses past `limit`.
    pub fn charge_sale(&mut self, now_ts: i64, value: u64, limit: u64) -> Result<()> {
        if now_ts - self.sale_start_ts >= SALE_WINDOW_S {
            self.sale_start_ts = now_ts;
            self.sale_used = 0;
        }
        let used = self.sale_used.saturating_add(value);
        require!(used <= limit, crate::error::VouchError::SaleCap);
        self.sale_used = used;
        Ok(())
    }

    /// TWAP over `window` seconds ending at the newest ring observation from a
    /// slot before `before_slot` (no same-slot use). Interpolates the start
    /// boundary; if the ring is shorter than the window, averages what exists.
    pub fn twap(&self, window: i64, before_slot: u64) -> Option<u128> {
        let n = self.count as usize;
        // newest usable
        let mut e = None;
        for k in 0..n {
            let i = self.idx_back(k);
            if self.obs[i].slot < before_slot {
                e = Some(k);
                break;
            }
        }
        let ke = e?;
        let end = self.obs[self.idx_back(ke)];
        let t_start = end.ts - window;
        for k in ke..n {
            let i = self.idx_back(k);
            let o = self.obs[i];
            if o.ts <= t_start {
                if k == ke {
                    return Some(end.p());
                }
                // segment (o, next] carries o's price
                let part = o.p().wrapping_mul((t_start - o.ts) as u128);
                let cum_start = o.cum().wrapping_add(part);
                return Some(end.cum().wrapping_sub(cum_start) / window as u128);
            }
        }
        // ring shorter than the window
        let oldest = self.obs[self.idx_back(n - 1)];
        let span = end.ts - oldest.ts;
        if span <= 0 {
            return Some(end.p());
        }
        Some(end.cum().wrapping_sub(oldest.cum()) / span as u128)
    }

    /// `p_last_prior_slot_obs` (§4.2): Oracle.last if from an earlier slot,
    /// else the prior-slot copy, else the newest earlier-slot ring entry.
    pub fn last_prior(&self, now_slot: u64) -> Option<(i64, u128)> {
        if self.last.slot < now_slot && self.last.ts > 0 {
            return Some((self.last.ts, self.last.p()));
        }
        if self.prior.slot < now_slot && self.prior.ts > 0 {
            return Some((self.prior.ts, self.prior.p()));
        }
        for k in 0..self.count as usize {
            let o = self.obs[self.idx_back(k)];
            if o.slot < now_slot {
                return Some((o.ts, o.p()));
            }
        }
        None
    }

    /// HARD/SOFT-1 confirmation price (H-1): the higher of the two newest confirmation
    /// samples from earlier slots (distinct slots ≥ 2 s apart, so not writable by one
    /// bundle), when the newer one is ≤ 15 s old, so both must show the breach
    /// (`ConfReads::pair`).
    pub fn confirm_pair(&self, before_slot: u64, now_ts: i64) -> Option<u128> {
        self.conf_reads(TWAP2M_S, before_slot, now_ts).pair.map(|(a, b)| a.max(b))
    }

    /// Breach-cure price (R7-M1), the mirror of `confirm_pair`: the lower of the two newest
    /// confirmation samples, so both must show the loan healthy before a flag clears its
    /// breach. A same-transaction pump writes no earlier-slot sample, and one pumped sample
    /// left by an earlier bundle is not enough.
    pub fn cure_pair(&self, before_slot: u64, now_ts: i64) -> Option<u128> {
        self.conf_reads(TWAP2M_S, before_slot, now_ts).pair.map(|(a, b)| a.min(b))
    }

    /// Keeper-sale anchor (R6-M1/L1): the median of the three newest confirmation samples
    /// from earlier slots (distinct slots ≥ CONF_SPACING_S apart, by `record_conf`), the
    /// newest ≤ CONF_MAX_HOLD_S old and **all three** ≤ SALE_ANCHOR_MAX_AGE_S old. One sample,
    /// dumped or pumped, cannot move a median of three; moving it takes two samples, i.e. two
    /// bundles in distinct slots ≥ 2 s apart, and the age bound puts both in the 30 s before
    /// the sale (two dumps between 60 s keeper cranks no longer count). The keeper cannot
    /// make two of the three its own (slot order, 2 s spacing drops a crank; R6b-L1), so it
    /// always passes `min_px_q64`. A ≥ 4 s span rule adds nothing (spacing already gives it).
    ///
    /// While the ring holds fewer than three earlier-slot samples (a new market) the anchor is
    /// `confirm_pair` (the higher of the two newest, so a dumped sample cannot lower it). With
    /// three or more samples but not all fresh: `None` (`StaleOracle`: crank, then sell).
    pub fn sale_anchor(&self, before_slot: u64, now_ts: i64) -> Option<u128> {
        self.conf_reads(TWAP2M_S, before_slot, now_ts).sale_anchor
    }

    /// True when every spaced-ring observation in [now − persist, now) from earlier
    /// slots satisfies `pred` and the ring reaches back to now − persist.
    fn held_spaced(&self, persist_s: i64, now_ts: i64, now_slot: u64, pred: impl Fn(u128) -> bool) -> bool {
        let from = now_ts - persist_s;
        let mut covered = false;
        let mut any = false;
        for k in 0..self.count as usize {
            let o = self.obs[self.idx_back(k)];
            if o.slot >= now_slot {
                continue;
            }
            if !pred(o.p()) {
                return false;
            }
            any = true;
            if o.ts <= from {
                covered = true;
                break;
            }
        }
        any && covered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oracle() -> Box<Oracle> {
        // SAFETY: Oracle is Pod
        let mut o: Box<Oracle> = Box::new(bytemuck_zeroed());
        o.init(Pubkey::default(), 1, 1_000, Q64, Q64);
        o
    }

    // ---- the separate confirmation-ring scans `conf_reads` replaced (reference for the
    // equivalence test below), verbatim apart from being free functions
    fn ref_twap_conf(o: &Oracle, window: i64, before_slot: u64, now_ts: i64) -> Option<u128> {
        let n = o.conf_count as usize;
        let ke = (0..n).find(|&k| o.conf_back(k).slot < before_slot)?;
        let end_ts = o.conf_back(ke).ts;
        if now_ts - end_ts > CONF_MAX_HOLD_S {
            return None;
        }
        let t_start = end_ts - window;
        let (mut next_ts, mut acc, mut covered) = (end_ts, 0u128, 0i64);
        for k in ke + 1..n {
            let s = o.conf_back(k);
            let seg_end = next_ts.min(s.ts + CONF_MAX_HOLD_S);
            let seg_start = s.ts.max(t_start);
            if seg_end > seg_start {
                let dt = seg_end - seg_start;
                acc = acc.checked_add(s.p().checked_mul(dt as u128)?)?;
                covered += dt;
            }
            if s.ts <= t_start {
                break;
            }
            next_ts = s.ts;
        }
        if covered <= 0 || (covered as u64) * BPS < (window as u64) * CONF_MIN_COVER_BPS {
            return None;
        }
        Some(acc / covered as u128)
    }
    fn ref_newest_pair(o: &Oracle, before_slot: u64, now_ts: i64) -> Option<(u128, u128)> {
        let mut it = (0..o.conf_count as usize).map(|k| o.conf_back(k)).filter(|s| s.slot < before_slot);
        let a = it.next()?;
        let b = it.next()?;
        if now_ts - a.ts > CONF_MAX_HOLD_S {
            return None;
        }
        Some((a.p(), b.p()))
    }
    fn ref_sale_anchor(o: &Oracle, before_slot: u64, now_ts: i64) -> Option<u128> {
        let mut it = (0..o.conf_count as usize).map(|k| o.conf_back(k)).filter(|s| s.slot < before_slot);
        match (it.next(), it.next(), it.next()) {
            (Some(a), Some(b), Some(c)) => {
                let fresh = now_ts - a.ts <= CONF_MAX_HOLD_S && now_ts - c.ts <= SALE_ANCHOR_MAX_AGE_S;
                fresh.then(|| median3(a.p(), b.p(), c.p()))
            }
            _ => ref_newest_pair(o, before_slot, now_ts).map(|(a, b)| a.max(b)),
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            // xorshift64*
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    #[test]
    fn mul_small_is_checked_mul() {
        let mut r = Rng(0x9E37_79B9_7F4A_7C15);
        let edge = [0u128, 1, u64::MAX as u128, 1u128 << 64, (1u128 << 64) + 1, u128::MAX / 15, u128::MAX / 16 + 1, u128::MAX];
        for i in 0..20_000 {
            let p = if i < 64 { edge[i % edge.len()] } else { ((r.next() as u128) << 64 | r.next() as u128) >> r.below(128) };
            let m = match i % 4 {
                0 => r.below(16),
                1 => r.below(1 << 32),
                2 => u32::MAX as u64,
                _ => r.next() >> r.below(64),
            };
            assert_eq!(mul_small(p, m), p.checked_mul(m as u128), "{p} × {m}");
        }
    }

    /// `conf_reads` (one pass, `io::observe`) returns exactly what the separate scans did, on
    /// random rings: wrapped and short, dense and sparse, stale and fresh, any decision slot
    /// near the newest sample, prices up to the u128 overflow of the TWAP sum.
    #[test]
    fn conf_reads_match_the_separate_scans() {
        let mut r = Rng(0xD1B5_4A32_D192_ED03);
        let mut checked = [0usize; 3];
        for _ in 0..4_000 {
            let mut o: Box<Oracle> = Box::new(bytemuck_zeroed());
            let p0 = Q64 >> r.below(40);
            let (mut slot, mut ts) = (1 + r.below(1_000), 1_000_000 + r.below(1_000) as i64);
            o.init(Pubkey::default(), slot, ts, p0, p0);
            let huge = r.below(8) == 0;
            for _ in 0..r.below(160) {
                let gap = if r.below(10) == 0 { 60 } else { 8 };
                ts += r.below(gap) as i64;
                slot += r.below(4);
                let p = if huge { u128::MAX >> r.below(8) } else { (p0 >> 2) + (p0 >> 4) * r.below(64) as u128 };
                // a huge price can overflow the stable/clamp math: the ring keeps the sample
                let _ = o.observe(slot, ts, p.max(1));
            }
            for _ in 0..8 {
                let before = slot + 2 - r.below(4).min(slot + 1);
                let now = ts + r.below(40) as i64;
                let window = [TWAP2M_S, 30, 300][r.below(3) as usize];
                let got = o.conf_reads(window, before, now);
                let want_twap = ref_twap_conf(&o, window, before, now);
                assert_eq!(got.twap_conf, want_twap, "twap_conf window {window} before {before} now {now}");
                assert_eq!(got.pair, ref_newest_pair(&o, before, now));
                assert_eq!(got.sale_anchor, ref_sale_anchor(&o, before, now));
                checked[0] += want_twap.is_some() as usize;
                checked[1] += got.pair.is_some() as usize;
                checked[2] += got.sale_anchor.is_some() as usize;
            }
        }
        // every read took both branches often enough to mean something (32,000 reads)
        assert!(checked.iter().all(|&c| c > 1_000 && c < 31_000), "{checked:?}");
    }
    fn bytemuck_zeroed() -> Oracle {
        anchor_lang::__private::bytemuck::Zeroable::zeroed()
    }

    #[test]
    fn layout_is_padding_free() {
        assert_eq!(std::mem::size_of::<Observation>(), 48);
        assert_eq!(std::mem::size_of::<LastObs>(), 32);
        assert_eq!(8 + 32 + 48 * OBS_LEN + 32 + 32 + 16 + 8 + 8, ORACLE_V1_LEN);
        assert_eq!(ORACLE_LEN, ORACLE_V1_LEN + 32 * CONF_LEN + 8 + 8 + 8 + 8 + 8 + 8);
    }

    /// R6-M1/L1: one dumped or pumped sample in an earlier slot does not move the sale
    /// anchor; two genuine samples do (a real move shows within two cranks); all three
    /// samples must be ≤ 15 s old (two old dumps do not count); the current slot never
    /// counts; a young ring falls back to the confirmation pair.
    #[test]
    fn sale_anchor_is_a_median_one_sample_cannot_move() {
        let mut o = oracle();
        let (mut slot, mut ts) = (1u64, 1_000i64);
        let mut at = |o: &mut Oracle, dt: i64, p: u128| {
            ts += dt;
            slot += 5;
            o.observe(slot, ts, p).unwrap();
            (slot, ts)
        };
        // young ring (the init sample + one): the higher of the two
        let (s, t) = at(&mut o, 3, Q64 / 2);
        assert_eq!(o.sale_anchor(s + 1, t + 1), Some(Q64));
        for _ in 0..3 {
            at(&mut o, 3, Q64);
        }
        for bad in [Q64 / 5, Q64 * 3] {
            let (s, t) = at(&mut o, 3, bad);
            assert_eq!(o.sale_anchor(s + 1, t + 1), Some(Q64), "one sample at {bad} moved the anchor");
            assert_eq!(o.sale_anchor(s, t), Some(Q64), "the current slot's sample must not count");
            at(&mut o, 3, Q64);
        }
        // a genuine fall: the second fresh sample moves the median
        at(&mut o, 3, Q64 / 2);
        let (s, t) = at(&mut o, 3, Q64 / 2);
        assert_eq!(o.sale_anchor(s + 1, t + 1), Some(Q64 / 2));
        // the newest older than 15 s: no anchor (the oldest is then 22 s, inside 30 s)
        assert_eq!(o.sale_anchor(s + 1, t + 16), None);
        assert_eq!(o.sale_anchor(s + 1, t + 15), Some(Q64 / 2));
        // two dumps > 30 s before, one honest fresh sample: no anchor, not the dumped median
        at(&mut o, 30, Q64 / 5);
        at(&mut o, 3, Q64 / 5);
        let (s, t) = at(&mut o, 30, Q64);
        assert_eq!(o.sale_anchor(s + 1, t + 1), None);
        // two more honest cranks: the median is honest again
        at(&mut o, 3, Q64);
        let (s, t) = at(&mut o, 3, Q64);
        assert_eq!(o.sale_anchor(s + 1, t + 1), Some(Q64));
    }

    /// Price p0 for 40 min of 60 s cranks, then a sustained step to `p1` with keepers
    /// cranking every `every` s. Returns seconds until each TWAP_2m (unclamped
    /// confirmation ring, old clamped ring) first reads ≤ `confirm`.
    fn time_to_confirm(p1: u128, confirm: u128, every: i64) -> (Option<i64>, Option<i64>) {
        let mut o = oracle();
        let (mut slot, mut ts) = (1u64, 1_000i64);
        for _ in 0..40 {
            ts += 60;
            slot += 150;
            o.observe(slot, ts, Q64).unwrap();
        }
        let t0 = ts;
        let (mut conf, mut clamped) = (None, None);
        while ts - t0 <= 4 * HOUR && (conf.is_none() || clamped.is_none()) {
            ts += every;
            slot += every as u64 * 5 / 2;
            // a decision in the next slot reads prior-slot values only
            if conf.is_none() && o.twap_conf(TWAP2M_S, slot, ts).is_some_and(|p| p <= confirm) {
                conf = Some(ts - t0);
            }
            if clamped.is_none() && o.twap(TWAP2M_S, slot).is_some_and(|p| p <= confirm) {
                clamped = Some(ts - t0);
            }
            o.observe(slot, ts, p1).unwrap();
        }
        (conf, clamped)
    }

    /// README gap 1: the old ±10%-clamped TWAP_2m needed ~96 min to confirm a
    /// sustained −55% move; the unclamped confirmation ring confirms in ~2 min.
    #[test]
    fn sustained_minus_55_confirms_in_two_minutes_not_96() {
        let p1 = Q64 * 45 / 100;
        // "confirmed" = TWAP_2m within 2% of the new price
        let confirm = p1 * 102 / 100;
        let (conf, clamped) = time_to_confirm(p1, confirm, 10);
        println!("-55%: confirmation ring {conf:?} s, clamped ring {clamped:?} s");
        let conf = conf.unwrap();
        assert!(conf <= 140, "unclamped TWAP_2m confirms within ~2 min (got {conf} s)");
        assert!(clamped.unwrap() >= 85 * 60, "the old clamped ring took ~96 min");
        // a soft-band confirmation (TWAP ≤ 0.6·p0) needs even less
        let (soft, _) = time_to_confirm(p1, Q64 * 6 / 10, 10);
        assert!(soft.unwrap() <= 110, "{soft:?}");
    }

    /// Manipulation: a dump held for one slot must not confirm.
    #[test]
    fn one_slot_dump_does_not_confirm() {
        let mut o = oracle();
        let (mut slot, mut ts) = (1u64, 1_000i64);
        for _ in 0..40 {
            ts += 10;
            slot += 25;
            o.observe(slot, ts, Q64).unwrap();
        }
        // attacker: dump → crank → rebuy inside one slot
        slot += 25;
        ts += 10;
        o.observe(slot, ts, Q64 * 45 / 100).unwrap();
        // honest cranks continue at p0
        let mut worst = u128::MAX;
        for _ in 0..15 {
            ts += 10;
            slot += 25;
            worst = worst.min(o.twap_conf(TWAP2M_S, slot, ts).unwrap());
            o.observe(slot, ts, Q64).unwrap();
        }
        // the dumped sample weighs ≤ 10 s of 120: TWAP ≥ p0·(1 − 0.55/12)
        assert!(worst >= Q64 - Q64 * 55 / 1_200 - 1, "worst {}", worst as f64 / Q64 as f64);
        // a soft-band confirmation would need TWAP ≤ 0.6·p0
        assert!(worst > Q64 * 6 / 10);
    }

    /// With nobody else cranking, one dumped sample cannot stand in for the window.
    #[test]
    fn lone_dump_sample_without_coverage_is_no_confirmation() {
        let mut o = oracle();
        for i in 1..=10u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64).unwrap();
        }
        o.observe(500, 1_700, Q64 / 2).unwrap();
        o.observe(600, 1_830, Q64 / 2).unwrap();
        // [1710, 1830] is covered by one 15 s sample: no TWAP_2m
        assert_eq!(o.twap_conf(TWAP2M_S, 601, 1_830), None);
    }

    /// Spam: one sample per slot and ≥ 2 s apart keeps the ring ≥ 128 s long.
    #[test]
    fn per_slot_spam_cannot_shorten_the_ring() {
        let mut o = oracle();
        let (mut slot, mut ts) = (10u64, 2_000i64);
        for i in 0..2_000 {
            slot += 1;
            if i % 3 == 0 {
                ts += 1;
            }
            o.observe(slot, ts, Q64).unwrap();
            o.observe(slot, ts, Q64 / 3).unwrap(); // second call in a slot is ignored
        }
        let newest = o.conf_back(0).ts;
        let oldest = o.conf_back(CONF_LEN - 1).ts;
        assert!(newest - oldest >= (CONF_LEN as i64 - 1) * CONF_SPACING_S);
        assert_eq!(o.twap_conf(TWAP2M_S, slot + 1, ts), Some(Q64));
    }

    /// L-5: a dense ring that then goes quiet is no confirmation once its newest sample
    /// is more than CONF_MAX_HOLD_S old.
    #[test]
    fn twap_conf_needs_a_fresh_newest_sample() {
        let mut o = oracle();
        let (mut slot, mut ts) = (1u64, 1_000i64);
        for _ in 0..20 {
            ts += 10;
            slot += 25;
            o.observe(slot, ts, Q64 / 2).unwrap();
        }
        assert_eq!(o.twap_conf(TWAP2M_S, slot + 1, ts + CONF_MAX_HOLD_S), Some(Q64 / 2));
        assert_eq!(o.twap_conf(TWAP2M_S, slot + 1, ts + CONF_MAX_HOLD_S + 1), None);
        assert_eq!(o.twap_conf(TWAP2M_S, slot + 1, ts + HOUR), None);
    }

    #[test]
    fn held_needs_dense_fresh_samples() {
        let mut o = oracle();
        let (mut slot, mut ts) = (1u64, 1_000i64);
        for _ in 0..20 {
            ts += 10;
            slot += 25;
            o.observe(slot, ts, Q64 * 2).unwrap();
        }
        assert!(o.held(120, ts, slot + 1, |p| p >= Q64));
        assert!(!o.held(120, ts, slot + 1, |p| p >= Q64 * 3));
        // stale: the newest sample is older than 15 s
        assert!(!o.held(120, ts + 30, slot + 1, |p| p >= Q64));
        // a 60 s hole in the samples breaks the hold
        ts += 60;
        slot += 150;
        o.observe(slot, ts, Q64 * 2).unwrap();
        assert!(!o.held(120, ts, slot + 1, |p| p >= Q64));
    }

    #[test]
    fn dislocation_budget_rolls_and_limits() {
        let mut o = oracle();
        o.charge_dislocation(10_000, 60, Some(100)).unwrap();
        assert!(o.charge_dislocation(10_010, 50, Some(100)).is_err());
        // unlimited paths (HARD, SOFT-1) still book their gain
        o.charge_dislocation(10_020, 50, None).unwrap();
        assert_eq!(o.budget_used, 110);
        // a gated sale with no gain passes an over-used window; one with any gain does not
        o.charge_dislocation(10_030, 0, Some(100)).unwrap();
        assert!(o.charge_dislocation(10_030, 1, Some(100)).is_err());
        assert_eq!(o.budget_used, 110);
        o.charge_dislocation(10_000 + DISLOCATION_WINDOW_S, 90, Some(100)).unwrap();
        assert_eq!(o.budget_used, 90);
    }

    #[test]
    fn flat_price_twap_equals_price() {
        let mut o = oracle();
        for i in 1..=40u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64).unwrap();
        }
        assert_eq!(o.twap(TWAP30_S, u64::MAX).unwrap(), Q64);
        assert_eq!(o.twap(TWAP2M_S, u64::MAX).unwrap(), Q64);
    }

    #[test]
    fn same_slot_pump_is_ignored_and_clamped() {
        let mut o = oracle();
        for i in 1..=40u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64).unwrap();
        }
        let slot = 100;
        let ts = 1_000 + 60 * 41;
        // attacker pumps 10x and observes in the current slot
        o.observe(slot, ts, Q64 * 10).unwrap();
        // decisions in this slot do not see the pump
        assert_eq!(o.twap(TWAP30_S, slot).unwrap(), Q64);
        assert_eq!(o.last_prior(slot).unwrap().1, Q64);
        // even next slot the ring entry is clamped at +10%
        let tw = o.twap(TWAP2M_S, slot + 1).unwrap();
        assert!(tw <= Q64 + Q64 / 10 + 1);
        // stable price grew at most 6%/h over 60s
        assert!(o.p_stable() <= Q64 + Q64 * 600 * 60 / (10_000 * 3_600) + 1);
    }

    #[test]
    fn stable_follows_a_sustained_drop_not_one_sample() {
        let mut o = oracle();
        // one sample at half the price: stable holds (M-4)
        o.observe(2, 1_060, Q64 / 2).unwrap();
        assert_eq!(o.p_stable(), Q64);
        // a drop sustained across dense samples: stable follows the TWAP_2m down
        let (mut slot, mut ts) = (2u64, 1_060i64);
        for _ in 0..20 {
            slot += 25;
            ts += 10;
            o.observe(slot, ts, Q64 / 2).unwrap();
        }
        assert!(o.p_stable() <= Q64 / 2 + Q64 / 100, "{}", o.p_stable() as f64 / Q64 as f64);
    }

    #[test]
    fn twap_interpolates_boundary() {
        let mut o = oracle();
        // price 1 for 30 obs, then 2 (clamp limits each step to +10%)
        for i in 1..=60u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64).unwrap();
        }
        let t = o.twap(90, u64::MAX).unwrap();
        assert_eq!(t, Q64);
    }

    #[test]
    fn sparse_cranks_fall_back_to_the_spaced_ring() {
        let mut o: Box<Oracle> = Box::new(bytemuck_zeroed());
        // a migrated v1 oracle: empty confirmation ring
        o.market = Pubkey::default();
        o.count = 1;
        o.min_spacing_s = MIN_OBS_SPACING_S as u16;
        o.max_dev_bps = OBS_CLAMP_BPS as u16;
        o.obs[0] = Observation { slot: 1, ts: 1_000, p_q64: Q64.to_le_bytes(), cum_q64: [0; 16] };
        for i in 1..=5u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64 * 2).unwrap();
        }
        // the confirmation ring has a 60 s hole → not held
        assert!(!o.held(120, 1_000 + 300, 100, |p| p >= Q64));
        o.conf_count = 0;
        assert!(o.held(120, 1_000 + 300, 100, |p| p >= Q64));
        assert!(!o.held(10_000, 1_000 + 300, 100, |p| p >= Q64));
    }

    #[test]
    fn one_dumped_sample_after_quiet_period_does_not_move_twap() {
        let mut o = oracle();
        for i in 1..=10u64 {
            o.observe(1 + i, 1_000 + 60 * i as i64, Q64).unwrap();
        }
        // quiet for 10 minutes, then a single dumped crank
        let ts = 1_000 + 60 * 10 + 600;
        o.observe(500, ts, Q64 / 2).unwrap();
        // the dumped price is held only from its own timestamp on
        assert_eq!(o.twap(TWAP2M_S, 501).unwrap(), Q64);
        assert_eq!(o.twap(TWAP30_S, 501).unwrap(), Q64);
    }
}
