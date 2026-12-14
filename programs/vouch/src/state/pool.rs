use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use anchor_lang::prelude::*;

pub const SENIOR: usize = 0;
pub const JUNIOR: usize = 1;
const INTEREST_DENOM: u128 = (BPS as u128) * (SECONDS_PER_YEAR as u128);

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug)]
pub struct Tranche {
    pub assets: u128,
    pub shares: u128,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug)]
pub struct RateParams {
    pub u_opt_bps: u32,
    pub slope1_bps: u32,
    pub slope2_bps: u32,
    pub l1_base_bps: u32,
    pub l2_base_bps: u32,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug)]
pub struct WithdrawQueue {
    /// next request to pay
    pub head_seq: u64,
    /// next seq to assign
    pub tail_seq: u64,
    /// senior shares locked in unpaid requests
    pub queued_shares: u128,
}

/// The Main Pool (SPEC §5.1, §6.4). Interest accrues as `accA·Δt` (base rate);
/// the lender share goes into tranche assets, the protocol share is realised
/// only when interest is actually paid.
#[account]
#[derive(InitSpace)]
pub struct Pool {
    pub tranches: [Tranche; 2],
    /// mirror of pool vault lamports minus rent
    pub idle_lamports: u64,
    pub total_principal: u128,
    /// Σ P_i·r_i (bps)
    pub acc_a: u128,
    /// Σ P_i·r_i·t0_i
    pub acc_b: u128,
    pub last_accrual_ts: i64,
    pub accrual_carry: u128,
    pub lender_share_bps: u16,
    pub insurance_share_bps: u16,
    pub treasury_share_bps: u16,
    pub rate: RateParams,
    pub util_cap_bps: u16,
    pub junior_min_bps: u16,
    pub junior_weight_bps: u32,
    pub queue: WithdrawQueue,
    pub insurance_target_lamports: u64,
    pub largest_token_cap: u64,
    pub bad_debt_total: u128,
    pub interest_earned_total: u128,
    pub junior_epoch: u32,
    pub vault_bump: u8,
    pub insurance_bump: u8,
    pub treasury_bump: u8,
    pub bump: u8,
    /// Σ principal of Flex loans opened while their coin was < YOUNG_COIN_AGE_S since
    /// graduation; they stay counted until repaid or written off, even after the coin ages
    pub young_debt: u64,
    /// FreshBudget PDA bump: the lamport account that backs young-coin loans (≥ young_debt at
    /// every young open) and takes their write-offs before the §6.10 waterfall
    pub fresh_bump: u8,
    /// share of spendable treasury a keeper or the admin may sweep into FreshBudget per day
    pub fresh_sweep_bps: u16,
    pub fresh_last_sweep_ts: i64,
}

/// Byte length of a Pool account, discriminator included.
pub const POOL_LEN: usize = 8 + Pool::INIT_SPACE;
/// Byte length of a Pool written before the FreshBudget fields (`young_debt` u64,
/// `fresh_bump` u8, `fresh_sweep_bps` u16, `fresh_last_sweep_ts` i64) were appended;
/// `migrate_pool` grows it to POOL_LEN.
pub const POOL_V1_LEN: usize = POOL_LEN - (8 + 1 + 2 + 8);
/// Offset of `fresh_bump` (right after `young_debt`, the first appended field).
pub const POOL_FRESH_BUMP_OFFSET: usize = POOL_V1_LEN + 8;

impl Pool {
    pub fn total_assets(&self) -> u128 {
        self.tranches[SENIOR].assets + self.tranches[JUNIOR].assets
    }

    /// Accrue base-rate interest since the last accrual. Returns the gross interest.
    pub fn accrue(&mut self, now: i64) -> Result<u64> {
        if now <= self.last_accrual_ts {
            return Ok(0);
        }
        let dt = (now - self.last_accrual_ts) as u128;
        self.last_accrual_ts = now;
        if self.acc_a == 0 {
            self.accrual_carry = 0;
            return Ok(0);
        }
        let num = add128(self.acc_a.checked_mul(dt).ok_or_else(err_math)?, self.accrual_carry)?;
        let interest = num / INTEREST_DENOM;
        self.accrual_carry = num % INTEREST_DENOM;
        let interest = to_u64(interest)?;
        let lender = bps_floor(interest, self.lender_share_bps as u64)?;
        self.book_lender_income(lender)?;
        self.interest_earned_total = add128(self.interest_earned_total, interest as u128)?;
        Ok(interest)
    }

    /// Split lender income by interest weight: junior gets ΔI·w·J/(S + w·J).
    pub fn book_lender_income(&mut self, amount: u64) -> Result<()> {
        if amount == 0 {
            return Ok(());
        }
        let s = self.tranches[SENIOR].assets;
        let j = self.tranches[JUNIOR].assets;
        let wj = j.checked_mul(self.junior_weight_bps as u128).ok_or_else(err_math)?;
        let denom = add128(s.checked_mul(BPS as u128).ok_or_else(err_math)?, wj)?;
        let junior = if denom == 0 { 0 } else { mul_div_floor(amount as u128, wj, denom)? };
        let senior = (amount as u128) - junior;
        self.tranches[JUNIOR].assets = add128(j, junior)?;
        self.tranches[SENIOR].assets = add128(s, senior)?;
        Ok(())
    }

    /// Losses hit junior first, then senior. Returns (from_junior, from_senior).
    pub fn absorb_loss(&mut self, amount: u64) -> Result<(u64, u64)> {
        let a = amount as u128;
        let from_j = a.min(self.tranches[JUNIOR].assets);
        self.tranches[JUNIOR].assets -= from_j;
        let rest = a - from_j;
        let from_s = rest.min(self.tranches[SENIOR].assets);
        self.tranches[SENIOR].assets -= from_s;
        if self.tranches[JUNIOR].assets == 0 && self.tranches[JUNIOR].shares > 0 {
            // explicit loss socialisation (§6.10): junior shares go to zero
            self.tranches[JUNIOR].shares = 0;
            self.junior_epoch = self.junior_epoch.checked_add(1).ok_or_else(err_math)?;
        }
        Ok((to_u64(from_j)?, to_u64(from_s)?))
    }

    /// Shares minted for a deposit, rounded down. An empty tranche mints 1:1;
    /// a tranche whose assets were wiped but whose shares remain (senior after a
    /// total loss) refuses deposits so old holders cannot dilute new money.
    pub fn shares_for_deposit(&self, t: usize, lamports: u64) -> Result<u128> {
        let tr = self.tranches[t];
        if tr.shares == 0 {
            return Ok(lamports as u128);
        }
        require!(tr.assets > 0, VouchError::Invariant);
        mul_div_floor(lamports as u128, tr.shares, tr.assets)
    }

    /// Value of shares, rounded down.
    pub fn shares_value(&self, t: usize, shares: u128) -> Result<u64> {
        let tr = self.tranches[t];
        if tr.shares == 0 {
            return Ok(0);
        }
        to_u64(mul_div_floor(shares, tr.assets, tr.shares)?)
    }

    /// Share price q64 for events.
    pub fn share_price_q64(&self, t: usize) -> u128 {
        let tr = self.tranches[t];
        if tr.shares == 0 {
            return Q64;
        }
        mul_div_floor(tr.assets, Q64, tr.shares).unwrap_or(0)
    }

    pub fn mint_shares(&mut self, t: usize, lamports: u64, shares: u128) -> Result<()> {
        self.tranches[t].assets = add128(self.tranches[t].assets, lamports as u128)?;
        self.tranches[t].shares = add128(self.tranches[t].shares, shares)?;
        self.idle_lamports = add(self.idle_lamports, lamports)?;
        Ok(())
    }

    /// R7-L2: a junior burn that leaves no shares (possible only after a wipe dropped the dead
    /// shares) moves the assets left behind (income accrued during the last holder's cooldown,
    /// rounding) to senior, so the next junior depositor, minted 1:1, cannot claim them.
    pub fn burn_shares(&mut self, t: usize, lamports: u64, shares: u128) -> Result<()> {
        self.tranches[t].assets = sub128(self.tranches[t].assets, lamports as u128)?;
        self.tranches[t].shares = sub128(self.tranches[t].shares, shares)?;
        self.idle_lamports = sub(self.idle_lamports, lamports)?;
        if t == JUNIOR && self.tranches[JUNIOR].shares == 0 {
            let rest = std::mem::take(&mut self.tranches[JUNIOR].assets);
            self.tranches[SENIOR].assets = add128(self.tranches[SENIOR].assets, rest)?;
        }
        Ok(())
    }

    pub fn queued_value(&self) -> Result<u64> {
        self.shares_value(SENIOR, self.queue.queued_shares)
    }

    /// Liquidity not reserved for queued senior withdrawals.
    pub fn free_liquidity(&self) -> Result<u64> {
        Ok(self.idle_lamports.saturating_sub(self.queued_value()?))
    }

    /// u in bps = borrowed / (idle + borrowed), floor.
    pub fn utilization_bps(&self, borrowed: u128, idle: u64) -> u64 {
        let denom = borrowed + idle as u128;
        if denom == 0 {
            return 0;
        }
        (borrowed * BPS as u128 / denom) as u64
    }

    /// U(u) in bps (§5.2), floor per segment.
    pub fn rate_curve_bps(&self, u_bps: u64) -> u64 {
        let r = self.rate;
        let u_opt = r.u_opt_bps as u64;
        if u_bps <= u_opt {
            if u_opt == 0 {
                return 0;
            }
            (r.slope1_bps as u64) * u_bps / u_opt
        } else {
            let span = BPS.saturating_sub(u_opt).max(1);
            r.slope1_bps as u64 + (r.slope2_bps as u64) * (u_bps - u_opt) / span
        }
    }

    pub fn add_loan(&mut self, principal: u64, rate_bps: u32, t0: i64) -> Result<()> {
        let pr = (principal as u128) * (rate_bps as u128);
        self.acc_a = add128(self.acc_a, pr)?;
        self.acc_b = add128(self.acc_b, pr.checked_mul(t0 as u128).ok_or_else(err_math)?)?;
        self.total_principal = add128(self.total_principal, principal as u128)?;
        Ok(())
    }

    pub fn remove_loan(&mut self, principal: u64, rate_bps: u32, t0: i64) -> Result<()> {
        let pr = (principal as u128) * (rate_bps as u128);
        self.acc_a = sub128(self.acc_a, pr)?;
        self.acc_b = self.acc_b.saturating_sub(pr.checked_mul(t0 as u128).ok_or_else(err_math)?);
        self.total_principal = sub128(self.total_principal, principal as u128)?;
        Ok(())
    }

    /// Split realised interest: lenders floor, insurance floor, treasury rest (§5.3).
    pub fn split_interest(&self, interest: u64) -> Result<(u64, u64, u64)> {
        let lender = bps_floor(interest, self.lender_share_bps as u64)?;
        let ins = bps_floor(interest, self.insurance_share_bps as u64)?;
        let tre = interest.checked_sub(lender + ins).ok_or_else(err_math)?;
        Ok((lender, ins, tre))
    }

    /// FreshBudget gate for a young-coin open (owner decision 2026-12-14): young debt after
    /// the loan must fit in the spendable budget, at 1×, so a total loss of every young loan
    /// never reaches insurance, junior or senior.
    pub fn young_fits(&self, principal: u64, spendable_budget: u64) -> Result<bool> {
        Ok(add(self.young_debt, principal)? <= spendable_budget)
    }

    /// Move a young loan's principal in the young-debt counter (open, payment, write-off).
    pub fn track_young(&mut self, young: bool, old_principal: u64, new_principal: u64) -> Result<()> {
        if young {
            self.young_debt = add(self.young_debt.saturating_sub(old_principal), new_principal)?;
        }
        Ok(())
    }

    pub fn validate_shares(lender: u16, ins: u16, tre: u16) -> Result<()> {
        require!(lender >= LENDER_SHARE_MIN_BPS, VouchError::ParamOutOfBounds);
        require!(
            lender as u32 + ins as u32 + tre as u32 == BPS as u32,
            VouchError::ParamOutOfBounds
        );
        Ok(())
    }

    pub fn update_insurance_target(&mut self) {
        let by_debt = (self.total_principal * INSURANCE_TARGET_DEBT_BPS as u128 / BPS as u128) as u64;
        let by_cap = (self.largest_token_cap as u128 * INSURANCE_TARGET_CAP_BPS as u128 / BPS as u128) as u64;
        self.insurance_target_lamports = by_debt.max(by_cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `migrate_pool` writes the appended fields by offset: they must sit right after the
    /// v1 bytes, in declaration order.
    #[test]
    fn appended_fields_follow_the_v1_layout() {
        let mut p = pool();
        p.bump = 0x11;
        p.young_debt = 0x0102_0304_0506_0708;
        p.fresh_bump = 0xAB;
        p.fresh_sweep_bps = 0x2233;
        p.fresh_last_sweep_ts = 0x4455;
        let mut d = Vec::new();
        p.try_serialize(&mut d).unwrap();
        assert_eq!(d.len(), POOL_LEN);
        assert_eq!(d[POOL_V1_LEN - 1], 0x11, "bump is the last v1 byte");
        assert_eq!(d[POOL_V1_LEN..POOL_V1_LEN + 8], p.young_debt.to_le_bytes());
        assert_eq!(d[POOL_FRESH_BUMP_OFFSET], 0xAB);
        assert_eq!(d[POOL_FRESH_BUMP_OFFSET + 1..POOL_FRESH_BUMP_OFFSET + 3], 0x2233u16.to_le_bytes());
        assert_eq!(d[POOL_LEN - 8..], 0x4455i64.to_le_bytes());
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

    #[test]
    fn rate_curve_matches_spec_table() {
        let p = pool();
        assert_eq!(p.rate_curve_bps(0), 0);
        assert_eq!(p.rate_curve_bps(6_000), 1_000);
        assert_eq!(p.rate_curve_bps(8_500), 6_000);
    }

    #[test]
    fn interest_accrues_and_splits_by_weight() {
        let mut p = pool();
        p.mint_shares(SENIOR, 1_000 * LAMPORTS_PER_SOL, 1_000 * LAMPORTS_PER_SOL as u128).unwrap();
        p.mint_shares(JUNIOR, 250 * LAMPORTS_PER_SOL, 250 * LAMPORTS_PER_SOL as u128).unwrap();
        p.add_loan(100 * LAMPORTS_PER_SOL, 3_400, 0).unwrap();
        let i = p.accrue(SECONDS_PER_YEAR as i64).unwrap();
        assert_eq!(i, 34 * LAMPORTS_PER_SOL);
        let lender = 34 * LAMPORTS_PER_SOL * 85 / 100;
        let gain = p.total_assets() - 1_250 * LAMPORTS_PER_SOL as u128;
        assert_eq!(gain, lender as u128);
        // junior weight 2: J/(S+2J) = 250*2/(1000+500) = 1/3 of lender income
        let jg = p.tranches[JUNIOR].assets - 250 * LAMPORTS_PER_SOL as u128;
        assert_eq!(jg, (lender as u128) / 3);
    }

    #[test]
    fn carry_prevents_rounding_drain() {
        let mut p = pool();
        p.mint_shares(SENIOR, LAMPORTS_PER_SOL, LAMPORTS_PER_SOL as u128).unwrap();
        p.add_loan(MIN_PRINCIPAL, 2_400, 0).unwrap();
        let mut total = 0u64;
        for t in 1..=1_000 {
            total += p.accrue(t).unwrap();
        }
        // exact: 0.1 SOL * 24% * 1000 s / year
        let exact = (MIN_PRINCIPAL as u128 * 2_400 * 1_000 / INTEREST_DENOM) as u64;
        assert_eq!(total, exact);
    }

    #[test]
    fn loss_waterfall_junior_then_senior_and_epoch() {
        let mut p = pool();
        p.mint_shares(SENIOR, 100, 100).unwrap();
        p.mint_shares(JUNIOR, 30, 30).unwrap();
        assert_eq!(p.absorb_loss(20).unwrap(), (20, 0));
        assert_eq!(p.absorb_loss(50).unwrap(), (10, 40));
        assert_eq!(p.tranches[JUNIOR].shares, 0);
        assert_eq!(p.junior_epoch, 1);
        assert_eq!(p.tranches[SENIOR].assets, 60);
    }

    #[test]
    fn donation_cannot_inflate_dead_share_price_to_zero_mint() {
        // L-07: with dead shares a 1-lamport deposit still mints shares
        let mut p = pool();
        p.mint_shares(SENIOR, DEAD_SHARES_LAMPORTS, DEAD_SHARES_LAMPORTS as u128).unwrap();
        let s = p.shares_for_deposit(SENIOR, 1).unwrap();
        assert_eq!(s, 1);
        assert_eq!(p.shares_value(SENIOR, s).unwrap(), 1);
    }

    #[test]
    fn interest_split_floor_lenders_at_least_85() {
        let p = pool();
        let (l, i, t) = p.split_interest(99).unwrap();
        assert_eq!(l + i + t, 99);
        assert!(l * 10_000 >= 99 * 8_500 - 10_000);
        assert!(Pool::validate_shares(8_400, 1_100, 500).is_err());
        assert!(Pool::validate_shares(8_500, 1_000, 500).is_ok());
    }

    #[test]
    fn wiped_senior_refuses_dilutive_deposits() {
        let mut p = pool();
        p.mint_shares(SENIOR, 100, 100).unwrap();
        p.absorb_loss(100).unwrap();
        assert_eq!(p.tranches[SENIOR].assets, 0);
        assert!(p.shares_for_deposit(SENIOR, 50).is_err());
    }

    /// R7-L2: after a wipe the sole junior exits at min(value at request, now); what the
    /// tranche earned during the cooldown must not wait for the next 1-lamport depositor.
    #[test]
    fn junior_residual_after_last_exit_goes_to_senior() {
        let mut p = pool();
        p.mint_shares(SENIOR, 1_000, 1_000).unwrap();
        p.mint_shares(JUNIOR, 100, 100).unwrap();
        p.absorb_loss(100).unwrap();
        assert_eq!(p.tranches[JUNIOR].shares, 0);
        p.mint_shares(JUNIOR, 500, p.shares_for_deposit(JUNIOR, 500).unwrap()).unwrap();
        p.book_lender_income(1_200).unwrap();
        let earned = p.tranches[JUNIOR].assets - 500;
        assert!(earned > 0);
        let (s0, idle0) = (p.tranches[SENIOR].assets, p.idle_lamports);
        p.burn_shares(JUNIOR, 500, 500).unwrap();
        assert_eq!((p.tranches[JUNIOR].assets, p.tranches[JUNIOR].shares), (0, 0));
        assert_eq!(p.tranches[SENIOR].assets, s0 + earned);
        assert_eq!(p.idle_lamports, idle0 - 500);
        // the next depositor owns only what it deposits
        let s = p.shares_for_deposit(JUNIOR, 1).unwrap();
        p.mint_shares(JUNIOR, 1, s).unwrap();
        assert_eq!(p.shares_value(JUNIOR, s).unwrap(), 1);
    }
}
