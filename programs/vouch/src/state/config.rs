use crate::constants::*;
use crate::error::VouchError;
use anchor_lang::prelude::*;

/// Global roles, pause scopes and phase caps (SPEC §6.2, §6.4).
#[account]
#[derive(InitSpace)]
pub struct Config {
    pub version: u16,
    pub admin: Pubkey,
    pub guardian: Pubkey,
    pub risk_attestor: Pubkey,
    pub relayer: Pubkey,
    pub keepers: [Pubkey; 8],
    /// LPs allowed to deposit while `outside_lp_enabled` is false (treasury, beta-0)
    pub lp_allowlist: [Pubkey; 4],
    pub pause_flags: u16,
    pub lp_pause_until: i64,
    pub liq_pause_until: i64,
    pub outside_lp_enabled: bool,
    pub wind_down: bool,
    pub wind_down_at: i64,
    pub vouch_mint: Pubkey,
    pub team_registry_hash: [u8; 32],
    pub max_loan: u64,
    pub max_book: u64,
    pub origination_bps: u16,
    pub penalty_bps: u16,
    pub bump: u8,
}

impl Config {
    pub fn is_keeper(&self, k: &Pubkey) -> bool {
        *k != Pubkey::default() && self.keepers.iter().any(|x| x == k)
    }

    /// Effective pause state. LP_WITHDRAW and LIQUIDATE auto-expire.
    pub fn paused(&self, scope: u16, now: i64) -> bool {
        if self.pause_flags & scope == 0 {
            return false;
        }
        match scope {
            PAUSE_LP_WITHDRAW => now < self.lp_pause_until,
            PAUSE_LIQUIDATE => now < self.liq_pause_until,
            _ => true,
        }
    }

    pub fn require_not_paused(&self, scope: u16, now: i64) -> Result<()> {
        require!(!self.paused(scope, now), VouchError::Paused);
        Ok(())
    }

    pub fn may_deposit(&self, who: &Pubkey) -> bool {
        self.outside_lp_enabled
            || *who == self.admin
            || self.lp_allowlist.iter().any(|x| *x != Pubkey::default() && x == who)
    }
}
