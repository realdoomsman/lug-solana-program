use crate::constants::*;
use crate::error::VouchError;
use crate::state::Pool;
use anchor_lang::prelude::*;
use anchor_lang::solana_program::system_instruction;
use anchor_lang::solana_program::program::invoke_signed;

pub struct Now {
    pub ts: i64,
    pub slot: u64,
}
pub fn now() -> Result<Now> {
    let c = Clock::get()?;
    Ok(Now { ts: c.unix_timestamp, slot: c.slot })
}

/// Rent-exempt minimum of a data-less system account.
pub fn rent_floor() -> Result<u64> {
    Ok(Rent::get()?.minimum_balance(0))
}

/// Invariant 2 (§6.11): pool vault lamports ≥ rent + idle.
pub fn check_vault(pool: &Pool, vault: &AccountInfo) -> Result<()> {
    require!(
        vault.lamports() >= rent_floor()?.saturating_add(pool.idle_lamports),
        VouchError::Invariant
    );
    Ok(())
}

/// Lamports above rent in a system-owned vault.
pub fn spendable(ai: &AccountInfo) -> Result<u64> {
    Ok(ai.lamports().saturating_sub(rent_floor()?))
}

/// Create a program-owned PDA account and write `value` with its discriminator.
/// A pre-funded address (someone sent it lamports, H-3) is taken over the way
/// Anchor `init` does: top up to rent, allocate, assign.
pub fn create_pda<'info, T: AccountSerialize + Discriminator + Space>(
    payer: &AccountInfo<'info>,
    target: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    seeds: &[&[u8]],
    value: &T,
) -> Result<()> {
    let space = 8 + T::INIT_SPACE;
    let lamports = Rent::get()?.minimum_balance(space);
    require!(target.data_is_empty(), VouchError::BadAddress);
    require_keys_eq!(*target.owner, system_program.key(), VouchError::BadOwner);
    let have = target.lamports();
    if have == 0 {
        let ix = system_instruction::create_account(payer.key, target.key, lamports, space as u64, &crate::ID);
        invoke_signed(&ix, &[payer.clone(), target.clone(), system_program.clone()], &[seeds])?;
    } else {
        if have < lamports {
            let ix = system_instruction::transfer(payer.key, target.key, lamports - have);
            invoke_signed(&ix, &[payer.clone(), target.clone(), system_program.clone()], &[])?;
        }
        let ix = system_instruction::allocate(target.key, space as u64);
        invoke_signed(&ix, &[target.clone(), system_program.clone()], &[seeds])?;
        let ix = system_instruction::assign(target.key, &crate::ID);
        invoke_signed(&ix, &[target.clone(), system_program.clone()], &[seeds])?;
    }
    let mut data = target.try_borrow_mut_data()?;
    let mut w: &mut [u8] = &mut data;
    value.try_serialize(&mut w)?;
    Ok(())
}

/// Close a program-owned account to `dest`.
pub fn close_program_account<'info>(acc: &AccountInfo<'info>, dest: &AccountInfo<'info>) -> Result<()> {
    let l = acc.lamports();
    acc.sub_lamports(l)?;
    dest.add_lamports(l)?;
    acc.assign(&anchor_lang::solana_program::system_program::ID);
    acc.resize(0)?;
    Ok(())
}

pub fn ensure_tier_terms(days: u16) -> Result<()> {
    require!(days >= 1 && days <= MAX_TERM_DAYS, VouchError::BadTerm);
    Ok(())
}
