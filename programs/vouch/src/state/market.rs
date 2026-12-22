use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use crate::state::Limits;
use anchor_lang::prelude::*;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum MarketStatus {
    Active,
    ReduceOnly,
    Frozen,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum Venue {
    PumpSwap,
    /// bonding-curve markets are compiled out at launch (§3.5)
    Curve,
}

/// Per-mint market (SPEC §6.4). Caps are global per token (§5.5).
#[account]
#[derive(InitSpace)]
pub struct Market {
    pub mint: Pubkey,
    pub mint_owner: Pubkey,
    pub decimals: u8,
    /// bitmask of Token-2022 extension types present at listing
    pub ext_fingerprint: u64,
    pub amm_pool: Pubkey,
    pub base_vault: Pubkey,
    pub quote_vault: Pubkey,
    pub venue: Venue,
    pub seller: Pubkey,
    pub seller_base_ata: Pubkey,
    pub seller_wsol_ata: Pubkey,
    pub seller_uva: Pubkey,
    /// always TIER_ID (0): one terms set for every coin (owner spec 2026-12-14)
    pub tier: u8,
    /// graduation time from the migrate tx, recorded at listing (informational: no age gate)
    pub graduated_at: i64,
    pub listed_at: i64,
    /// first observation of the current R ≥ 150 SOL run, 0 while the gate is not held
    pub in_gate_since: i64,
    pub ltv0_bps: u16,
    pub warn_bps: u16,
    pub lt_bps: u16,
    pub lt_full_bps: u16,
    pub max_term_days: u16,
    /// measured insider share X
    pub insider_bps: u16,
    pub borrow_hold_until: i64,
    pub base_debt_cap: u64,
    /// last computed effective (boosted) cap
    pub debt_cap: u64,
    pub total_debt: u64,
    pub total_collateral: u64,
    pub window_start_ts: i64,
    pub window_new_debt: u64,
    pub per_wallet_cap_bps: u16,
    pub fee_routed: bool,
    pub fee_route_broken: bool,
    pub has_backing: bool,
    pub holder_reward: bool,
    pub status: MarketStatus,
    pub raise_window_start: i64,
    pub raise_window_base: u64,
    pub empty_since: i64,
    pub open_loans: u32,
    pub oracle_bump: u8,
    pub seller_bump: u8,
    pub bump: u8,
    /// canonical bumps of the coin's Backing and DiamondMarket PDAs, stored at listing so hot
    /// instructions (liquidate, sales, borrows) re-derive them with one hash instead of a bump
    /// search whose cost varies per coin
    pub backing_bump: u8,
    pub diamond_bump: u8,
}

/// Byte length of a Market account, discriminator included.
pub const MARKET_LEN: usize = 8 + Market::INIT_SPACE;
/// Byte length of a Market written before `backing_bump` and `diamond_bump` (one byte each,
/// the last two fields) were appended; `migrate_market` grows it to MARKET_LEN.
pub const MARKET_V1_LEN: usize = MARKET_LEN - 2;

impl Market {
    /// Effective per-token debt cap (§3.7): min(admin base cap, R-scaled cap that doubles
    /// weekly), boosted ≤2× by swept backing when fees are routed, never above the Limits
    /// share of pool equity nor the manipulation cap k·f_a·R_real (docs/oracle-attack.md).
    pub fn effective_debt_cap(
        &self,
        limits: &Limits,
        r_real: u64,
        now: i64,
        backing: u64,
        pool_equity: u128,
        manip_cap: u64,
    ) -> Result<(u64, u64)> {
        let weeks = ((now - self.listed_at).max(0) / CAP_DOUBLING_S) as u32;
        let r_bps = (limits.cap_start_r_bps as u64)
            .checked_shl(weeks.min(16))
            .unwrap_or(u64::MAX)
            .min(limits.cap_max_r_bps as u64);
        let r_cap = bps_floor(r_real, r_bps)?;
        let base = self.base_debt_cap.min(r_cap);
        let boosted = if self.fee_routed {
            base.saturating_add(base.min(backing.saturating_mul(4)))
        } else {
            base
        };
        let eq_cap = to_u64(pool_equity * limits.token_cap_equity_bps as u128 / BPS as u128).unwrap_or(u64::MAX);
        Ok((boosted.min(eq_cap).min(manip_cap), base))
    }

    /// The jump bound applies when the attested insider share X is ≥ 10% (§4.6). There is no
    /// insider LTV factor and no insider ineligibility any more (owner spec 2026-12-14): the
    /// off-chain cluster screen replaces them.
    pub fn jb_applies(&self) -> bool {
        self.insider_bps >= INSIDER_JB_BPS
    }

    pub fn term_allowed(&self, days: u16) -> bool {
        days <= self.max_term_days && tier_params(self.tier).terms.contains(&days)
    }

    /// Roll the hourly growth window and add `debt`; the window holds ≤ `window_bps` of `cap`.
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

    pub fn update_gate(&mut self, r_real: u64, ts: i64) {
        if r_real < MIN_R_LAMPORTS {
            self.in_gate_since = 0;
        } else if self.in_gate_since == 0 {
            self.in_gate_since = ts;
        }
    }

    /// Was the coin younger than YOUNG_COIN_AGE_S since graduation at `ts`? A loan opened then
    /// is a young-coin loan for its whole life (FreshBudget, `Pool.young_debt`).
    pub fn young_at(&self, ts: i64) -> bool {
        ts - self.graduated_at < YOUNG_COIN_AGE_S
    }

    pub fn note_exposure(&mut self, now: i64) {
        if self.total_debt == 0 && self.total_collateral == 0 {
            if self.empty_since == 0 {
                self.empty_since = now;
            }
        } else {
            self.empty_since = 0;
        }
    }

    /// lt_full may equal lt: then every breach is a full sale of debt × (1 + π) (owner spec).
    pub fn validate_risk_params(tier: u8, ltv0: u16, warn: u16, lt: u16, lt_full: u16, max_term: u16) -> Result<()> {
        let t = tier_params(tier);
        require!(tier == TIER_ID, VouchError::ParamOutOfBounds);
        require!(ltv0 > 0 && ltv0 <= t.ltv0_bps && ltv0 <= MAX_LTV0_BPS, VouchError::ParamOutOfBounds);
        require!(lt <= t.lt_bps && lt <= MAX_LT_BPS && lt > ltv0, VouchError::ParamOutOfBounds);
        require!(lt_full <= t.lt_full_bps && lt_full <= MAX_LT_FULL_BPS && lt_full >= lt, VouchError::ParamOutOfBounds);
        require!(warn >= ltv0 && warn <= lt, VouchError::ParamOutOfBounds);
        require!(max_term >= 1 && max_term <= MAX_TERM_DAYS, VouchError::ParamOutOfBounds);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `migrate_market` writes the two appended bumps by offset, right after the v1 bytes.
    #[test]
    fn appended_bumps_follow_the_v1_layout() {
        let mut m = Market::try_deserialize_unchecked(&mut &vec![0u8; MARKET_LEN][..]).unwrap();
        m.bump = 0x11;
        m.backing_bump = 0xAB;
        m.diamond_bump = 0xCD;
        let mut d = Vec::new();
        m.try_serialize(&mut d).unwrap();
        assert_eq!(d.len(), MARKET_LEN);
        assert_eq!((d[MARKET_V1_LEN - 1], d[MARKET_V1_LEN], d[MARKET_V1_LEN + 1]), (0x11, 0xAB, 0xCD));
        assert_eq!(d[8..40], m.mint.to_bytes(), "mint is the first field");
    }

    #[test]
    fn effective_cap_reads_the_limits() {
        let mut m = Market::try_deserialize_unchecked(&mut &vec![0u8; MARKET_LEN][..]).unwrap();
        m.base_debt_cap = u64::MAX;
        m.listed_at = 0;
        let r = 10_000 * LAMPORTS_PER_SOL;
        let equity = 1_000 * LAMPORTS_PER_SOL as u128;
        let d = Limits::DEFAULT;
        // launch: min(0.5% of R = 50, 7.5% of equity = 75)
        assert_eq!(m.effective_debt_cap(&d, r, 0, 0, equity, u64::MAX).unwrap().0, 50 * LAMPORTS_PER_SOL);
        // R start 1% (100), equity share 100%: the depth term binds
        let l = Limits { cap_start_r_bps: 100, token_cap_equity_bps: 10_000, ..d };
        assert_eq!(m.effective_debt_cap(&l, r, 0, 0, equity, u64::MAX).unwrap().0, 100 * LAMPORTS_PER_SOL);
        // doubling stops at the max (2% after a week, still 2% after three)
        assert_eq!(m.effective_debt_cap(&l, r, 3 * CAP_DOUBLING_S, 0, equity, u64::MAX).unwrap().0, 200 * LAMPORTS_PER_SOL);
        // the equity share and the manipulation cap still bind under it
        let l = Limits { cap_start_r_bps: 100, token_cap_equity_bps: 500, ..d };
        assert_eq!(m.effective_debt_cap(&l, r, 0, 0, equity, u64::MAX).unwrap().0, 50 * LAMPORTS_PER_SOL);
        assert_eq!(m.effective_debt_cap(&l, r, 0, 0, equity, 7).unwrap().0, 7);
    }
}
