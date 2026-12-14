use anchor_lang::prelude::*;

/// Per-wallet credit history (§6.4).
#[account]
#[derive(InitSpace)]
pub struct Borrower {
    pub wallet: Pubkey,
    pub loans_opened: u64,
    pub loans_repaid: u64,
    pub repaid_principal_lamports: u64,
    pub repaid_lamport_days: u128,
    pub liquidations: u32,
    pub bad_debt_lamports: u64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct LenderPosition {
    pub owner: Pubkey,
    pub tranche: u8,
    pub shares: u128,
    pub deposited: u64,
    pub withdrawn: u64,
    /// junior epoch the shares belong to (shares from a wiped epoch are void)
    pub epoch: u32,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct WithdrawRequest {
    pub seq: u64,
    pub owner: Pubkey,
    pub shares: u128,
    pub requested_at: i64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct JuniorUnstake {
    pub owner: Pubkey,
    pub shares: u128,
    pub value_at_request: u64,
    pub requested_at: i64,
    pub epoch: u32,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct BlockedWallet {
    pub market: Pubkey,
    pub wallet: Pubkey,
    pub reason_code: u16,
    pub created_at: i64,
    pub bump: u8,
}

/// Creator-backed first-loss pool for one coin (§5.7). Lamports above rent
/// are the backing balance.
#[account]
#[derive(InitSpace)]
pub struct Backing {
    pub mint: Pubkey,
    pub market: Pubkey,
    /// initializer; the only wallet that can withdraw its own deposits
    pub owner: Pubkey,
    pub deposited_by_creator: u64,
    pub withdrawn_by_creator: u64,
    pub routed_in: u64,
    pub balance: u64,
    pub required: u64,
    pub spilled_out: u64,
    pub losses_paid: u64,
    pub fee_sink_bump: u8,
    pub bump: u8,
}

impl Backing {
    /// Creator SOL not yet withdrawn and not consumed by losses.
    pub fn creator_net(&self) -> u64 {
        self.deposited_by_creator
            .saturating_sub(self.withdrawn_by_creator)
            .min(self.balance)
    }
}

#[account]
#[derive(InitSpace)]
pub struct BackingUnstake {
    pub owner: Pubkey,
    pub mint: Pubkey,
    pub lamports: u64,
    pub requested_at: i64,
    pub bump: u8,
}
