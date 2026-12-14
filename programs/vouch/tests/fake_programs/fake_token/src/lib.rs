//! Test-only fake token program (never deployed outside LiteSVM): every
//! instruction "succeeds" without touching any account, so a caller that
//! trusted it would book transfers that never happened.
#![allow(unexpected_cfgs)]

use solana_account_info::AccountInfo;
use solana_msg::msg;
use solana_program_error::ProgramResult;
use solana_pubkey::Pubkey;

solana_program_entrypoint::entrypoint!(process_instruction);

pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    msg!(
        "fake_token {}: pretending instruction {:?} on {} accounts succeeded",
        program_id,
        data.first(),
        accounts.len()
    );
    Ok(())
}
