use crate::constants::*;
use crate::error::VouchError;
use crate::state::Market;
use anchor_lang::prelude::*;

/// Admin-set size limits of new borrows (Limits PDA `["limits"]`, created by the first
/// `set_limits`). They used to be program constants; the constants are now the defaults that
/// apply while the PDA does not exist (`Limits::DEFAULT`), so the upgrade itself changes no
/// limit. Each field is bounded on chain (`Limits::validate`).
#[account]
#[derive(InitSpace, Debug, PartialEq, Eq)]
pub struct Limits {
    pub version: u8,
    /// per-coin debt ≤ this share of pool capital (`Pool::total_assets`)
    pub token_cap_equity_bps: u16,
    /// one loan (one wallet per coin: LoanLock) ≤ this share of the coin's cap
    pub per_loan_cap_bps: u16,
    /// new debt per coin per hour ≤ this share of the coin's cap
    pub growth_window_bps: u16,
    /// R-scaled coin cap: starts at this share of R_real at listing, doubles every
    /// CAP_DOUBLING_S, up to `cap_max_r_bps`
    pub cap_start_r_bps: u16,
    pub cap_max_r_bps: u16,
    /// insurance ≥ this share of the book it backs (all loans but young-coin loans)
    pub insurance_book_min_bps: u16,
    /// young-coin gate: a borrow on a coin younger than this since graduation must fit in the
    /// spendable FreshBudget (open_loan, extend_loan). 0 = off. ≤ YOUNG_COIN_AGE_S: which
    /// loans count as young (`Pool.young_debt`, FreshBudget-first write-offs) stays fixed by
    /// that constant, so changing the gate never re-classifies a loan.
    pub young_gate_s: u32,
    pub bump: u8,
    /// zero; room for later fields without a realloc
    pub reserved: [u8; 64],
}

/// Byte length of the Limits account, discriminator included.
pub const LIMITS_LEN: usize = 8 + Limits::INIT_SPACE;

impl Limits {
    pub const VERSION: u8 = 1;

    /// The launch constants: what every borrow used before `set_limits` existed.
    pub const DEFAULT: Limits = Limits {
        version: 0,
        token_cap_equity_bps: DEFAULT_TOKEN_CAP_EQUITY_BPS,
        per_loan_cap_bps: DEFAULT_PER_LOAN_CAP_BPS,
        growth_window_bps: DEFAULT_GROWTH_WINDOW_BPS,
        cap_start_r_bps: DEFAULT_CAP_START_R_BPS,
        cap_max_r_bps: DEFAULT_CAP_MAX_R_BPS,
        insurance_book_min_bps: DEFAULT_INSURANCE_BOOK_MIN_BPS,
        young_gate_s: YOUNG_COIN_AGE_S as u32,
        bump: 0,
        reserved: [0; 64],
    };

    pub fn validate(&self) -> Result<()> {
        require!(
            (MIN_TOKEN_CAP_EQUITY_BPS..=MAX_TOKEN_CAP_EQUITY_BPS).contains(&self.token_cap_equity_bps),
            VouchError::ParamOutOfBounds
        );
        require!((MIN_PER_LOAN_CAP_BPS..=MAX_PER_LOAN_CAP_BPS).contains(&self.per_loan_cap_bps), VouchError::ParamOutOfBounds);
        require!(
            (MIN_GROWTH_WINDOW_BPS..=MAX_GROWTH_WINDOW_BPS).contains(&self.growth_window_bps),
            VouchError::ParamOutOfBounds
        );
        require!(
            (MIN_CAP_START_R_BPS..=MAX_CAP_START_R_BPS).contains(&self.cap_start_r_bps)
                && self.cap_start_r_bps <= self.cap_max_r_bps
                && self.cap_max_r_bps <= MAX_CAP_MAX_R_BPS,
            VouchError::ParamOutOfBounds
        );
        require!(
            (MIN_INSURANCE_BOOK_MIN_BPS..=MAX_INSURANCE_BOOK_MIN_BPS).contains(&self.insurance_book_min_bps),
            VouchError::ParamOutOfBounds
        );
        require!(self.young_gate_s as i64 <= YOUNG_COIN_AGE_S, VouchError::ParamOutOfBounds);
        Ok(())
    }

    /// Must a borrow at `ts` on this coin fit in the FreshBudget? Only young loans
    /// (`Market::young_at`) are ever gated.
    pub fn young_gated(&self, market: &Market, ts: i64) -> bool {
        market.young_at(ts) && ts - market.graduated_at < self.young_gate_s as i64
    }

    /// The limits in force, from the Limits PDA (its address is checked by the account struct's
    /// `seeds = [SEED_LIMITS]` constraint, so only the PDA itself reaches here): the stored values
    /// once `set_limits` has created it, the launch defaults before.
    pub fn load(ai: &AccountInfo) -> Result<Limits> {
        if *ai.owner == crate::ID {
            // the discriminator check: only `set_limits` writes a program account at this address
            return Limits::try_deserialize(&mut &ai.try_borrow_data()?[..]);
        }
        // lamports alone (anyone can send them to the address) leave it a system account
        require!(ai.data_is_empty(), VouchError::BadAddress);
        Ok(Limits::DEFAULT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_launch_constants_and_in_bounds() {
        let d = Limits::DEFAULT;
        assert_eq!(
            (d.token_cap_equity_bps, d.per_loan_cap_bps, d.growth_window_bps, d.cap_start_r_bps, d.cap_max_r_bps, d.insurance_book_min_bps),
            (DEFAULT_TOKEN_CAP_EQUITY_BPS, 2_500, 2_500, 50, 200, 4_500)
        );
        assert_eq!(d.young_gate_s, 7 * 86_400);
        d.validate().unwrap();
    }

    #[test]
    fn bounds() {
        let ok = |f: &dyn Fn(&mut Limits)| {
            let mut l = Limits::DEFAULT;
            f(&mut l);
            l.validate().is_ok()
        };
        assert!(ok(&|l| l.token_cap_equity_bps = 100));
        assert!(ok(&|l| l.token_cap_equity_bps = 1_500));
        assert!(ok(&|l| l.token_cap_equity_bps = 10_000));
        assert!(!ok(&|l| l.token_cap_equity_bps = 99));
        assert!(!ok(&|l| l.token_cap_equity_bps = 10_001));
        assert!(ok(&|l| l.per_loan_cap_bps = 1_000));
        assert!(ok(&|l| l.per_loan_cap_bps = 10_000));
        assert!(!ok(&|l| l.per_loan_cap_bps = 999));
        assert!(!ok(&|l| l.per_loan_cap_bps = 10_001));
        assert!(ok(&|l| l.insurance_book_min_bps = 3_000));
        assert!(ok(&|l| l.insurance_book_min_bps = 10_000));
        assert!(!ok(&|l| l.insurance_book_min_bps = 2_999));
        assert!(!ok(&|l| l.insurance_book_min_bps = 10_001));
        assert!(ok(&|l| l.young_gate_s = 0));
        assert!(ok(&|l| l.young_gate_s = 7 * 86_400));
        assert!(!ok(&|l| l.young_gate_s = 7 * 86_400 + 1));
        assert!(ok(&|l| l.growth_window_bps = 1_000));
        assert!(ok(&|l| l.growth_window_bps = 5_000));
        assert!(!ok(&|l| l.growth_window_bps = 999));
        assert!(!ok(&|l| l.growth_window_bps = 5_001));
        assert!(ok(&|l| l.cap_start_r_bps = 25));
        assert!(ok(&|l| l.cap_start_r_bps = 200));
        assert!(!ok(&|l| l.cap_start_r_bps = 24));
        assert!(!ok(&|l| {
            l.cap_start_r_bps = 201;
            l.cap_max_r_bps = 400;
        }));
        assert!(ok(&|l| l.cap_max_r_bps = 400));
        assert!(!ok(&|l| l.cap_max_r_bps = 401));
        // start above max
        assert!(!ok(&|l| {
            l.cap_start_r_bps = 150;
            l.cap_max_r_bps = 100;
        }));
    }

    #[test]
    fn layout_len() {
        // disc 8 + version 1 + six u16 + u32 + bump 1 + reserved 64
        assert_eq!(LIMITS_LEN, 8 + 1 + 12 + 4 + 1 + 64);
        let mut d = Vec::new();
        Limits::DEFAULT.try_serialize(&mut d).unwrap();
        assert_eq!(d.len(), LIMITS_LEN);
    }

    #[test]
    fn young_gate_only_narrows_the_young_class() {
        let mut m = Market::try_deserialize_unchecked(&mut &vec![0u8; crate::state::MARKET_LEN][..]).unwrap();
        m.graduated_at = 1_000_000;
        let at = |age: i64| m.graduated_at + age;
        let mut l = Limits::DEFAULT;
        assert!(l.young_gated(&m, at(YOUNG_COIN_AGE_S - 1)));
        assert!(!l.young_gated(&m, at(YOUNG_COIN_AGE_S)));
        l.young_gate_s = DAY as u32;
        assert!(l.young_gated(&m, at(DAY - 1)));
        assert!(!l.young_gated(&m, at(DAY)), "young (FreshBudget-backed) but no longer gated");
        assert!(m.young_at(at(DAY)));
        l.young_gate_s = 0;
        assert!(!l.young_gated(&m, at(0)));
    }
}
