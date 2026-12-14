use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use anchor_lang::prelude::*;

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum LoanStatus {
    Active,
    Grace,
    Liquidating,
    Auction,
    Repaid,
    Closed,
    BadDebt,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, InitSpace, Debug)]
pub enum BreachKind {
    None,
    Soft,
    Hard,
    Expiry,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug)]
pub struct AuctionState {
    pub start_ts: i64,
    pub start_price_q64: u128,
    pub lot_remaining: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug, PartialEq, Eq)]
pub struct AdlRule {
    pub armed: bool,
    pub trigger_bps: u16,
    pub target_bps: u16,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug, PartialEq, Eq)]
pub struct PriceRule {
    pub armed: bool,
    /// p_mid threshold, q64.64 lamports per base unit
    pub trigger_q64: u128,
    pub sell_bps: u16,
    pub persist_s: u32,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Default, InitSpace, Debug, PartialEq, Eq)]
pub struct Protection {
    pub adl: AdlRule,
    pub tp: PriceRule,
    pub sl: PriceRule,
}

/// One loan (SPEC §6.4). `principal` is re-anchored on every payment:
/// P ← debt − payment, t0 ← now.
#[account]
#[derive(InitSpace)]
pub struct Loan {
    pub borrower: Pubkey,
    pub market: Pubkey,
    pub mint: Pubkey,
    pub loan_id: u64,
    pub tier: u8,
    pub collateral: u64,
    pub principal: u64,
    pub rate_bps: u32,
    pub t0: i64,
    pub opened_at: i64,
    pub term_end: i64,
    pub status: LoanStatus,
    pub breach_since: i64,
    pub breach_slot: u64,
    pub breach_kind: BreachKind,
    pub liq_rounds: u16,
    pub last_liq_slot: u64,
    pub last_fill_ts: i64,
    /// lender + insurance penalty portions collected over the loan's life (§6.10 step 1)
    pub penalty_collected: u64,
    /// default penalty π, fixed at open (Config.penalty_bps then): config changes never
    /// reach a live loan (D4-L2, the M-5 rule)
    pub penalty_bps: u16,
    pub auction: AuctionState,
    pub protection: Protection,
    /// ATA(loan, mint, mint_owner) holding the collateral
    pub vault: Pubkey,
    pub rent_payer: Pubkey,
    pub bump: u8,
}

/// Interest owed at `now`, split into the base-rate part (what the pool
/// accrues) and the grace surcharge (realised only when paid).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub principal: u64,
    pub base_interest: u64,
    pub extra_interest: u64,
}
impl Owed {
    pub fn interest(&self) -> u64 {
        self.base_interest + self.extra_interest
    }
    pub fn debt(&self) -> u64 {
        self.principal + self.interest()
    }
}

pub fn owed(principal: u64, rate_bps: u32, t0: i64, term_end: i64, now: i64) -> Result<Owed> {
    let now = now.max(t0);
    let dt_all = (now - t0) as u128;
    let dt_grace = (now - term_end.max(t0)).max(0) as u128;
    let dt_norm = dt_all - dt_grace;
    let pr = (principal as u128) * (rate_bps as u128);
    // total = ceil(P·r·(dt_norm·1e4 + dt_grace·15000) / (1e4·1e4·Y))
    let weighted = dt_norm * BPS as u128 + dt_grace * GRACE_RATE_MULT_BPS as u128;
    let total = to_u64(mul_div_ceil(pr, weighted, (BPS as u128) * (BPS as u128) * SECONDS_PER_YEAR as u128)?)?;
    let base = to_u64(mul_div_ceil(pr, dt_all, (BPS as u128) * SECONDS_PER_YEAR as u128)?)?.min(total);
    Ok(Owed { principal, base_interest: base, extra_interest: total - base })
}

impl Loan {
    pub fn owed(&self, now: i64) -> Result<Owed> {
        if matches!(self.status, LoanStatus::Repaid | LoanStatus::Closed | LoanStatus::BadDebt) {
            return Ok(Owed::default());
        }
        owed(self.principal, self.rate_bps, self.t0, self.term_end, now)
    }

    pub fn is_open(&self) -> bool {
        matches!(
            self.status,
            LoanStatus::Active | LoanStatus::Grace | LoanStatus::Liquidating | LoanStatus::Auction
        )
    }

    pub fn require_open(&self) -> Result<()> {
        require!(self.is_open(), VouchError::BadLoanStatus);
        Ok(())
    }

    pub fn expired(&self, now: i64) -> bool {
        now >= self.term_end + GRACE_S
    }

    pub fn clear_breach(&mut self) {
        self.breach_since = 0;
        self.breach_slot = 0;
        self.breach_kind = BreachKind::None;
        self.liq_rounds = 0;
        if matches!(self.status, LoanStatus::Liquidating) {
            self.status = LoanStatus::Active;
        }
    }
}

/// Marker enforcing one open loan per wallet per market (§3.2).
#[account]
#[derive(InitSpace)]
pub struct LoanLock {
    pub loan: Pubkey,
    pub bump: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_cost_example() {
        // §3.3: 10 SOL at 34% for 2 days = 0.0186 SOL
        let o = owed(10 * LAMPORTS_PER_SOL, 3_400, 0, 3 * DAY, 2 * DAY).unwrap();
        assert_eq!(o.extra_interest, 0);
        let expect = (10u128 * LAMPORTS_PER_SOL as u128 * 3_400 * 2 * 86_400).div_ceil(10_000 * 31_536_000) as u64;
        assert_eq!(o.base_interest, expect);
        assert!((18_600_000..18_700_000).contains(&o.base_interest));
    }

    #[test]
    fn grace_rate_is_one_and_a_half() {
        let o = owed(LAMPORTS_PER_SOL, 2_400, 0, DAY, 2 * DAY).unwrap();
        let day = (LAMPORTS_PER_SOL as u128 * 2_400 * 86_400).div_ceil(10_000 * 31_536_000) as u64;
        assert!(o.base_interest >= 2 * day - 1 && o.base_interest <= 2 * day + 1);
        assert!(o.extra_interest >= day / 2 - 1 && o.extra_interest <= day / 2 + 1);
    }

    #[test]
    fn interest_rounds_up_against_borrower() {
        let o = owed(1, 1, 0, DAY, 1).unwrap();
        assert_eq!(o.base_interest, 1);
    }
}
