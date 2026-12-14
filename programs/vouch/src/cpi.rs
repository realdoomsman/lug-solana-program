//! Thin CPI helpers: lamport moves out of system-owned PDAs, token transfers,
//! and the raw pump AMM calls (built by hand so no external IDL types are
//! trusted, SPEC §6.1).
use crate::constants::*;
use anchor_lang::prelude::*;
use anchor_lang::solana_program::instruction::{AccountMeta, Instruction};
use anchor_lang::solana_program::program::invoke_signed;

/// System transfer from a (possibly PDA) system-owned account.
pub fn sol_transfer<'info>(
    system_program: &AccountInfo<'info>,
    from: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
    lamports: u64,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    if lamports == 0 {
        return Ok(());
    }
    let ix = anchor_lang::solana_program::system_instruction::transfer(from.key, to.key, lamports);
    invoke_signed(&ix, &[from.clone(), to.clone(), system_program.clone()], signer_seeds)?;
    Ok(())
}

/// Move lamports out of a program-owned account (Backing) by direct debit.
pub fn debit_program_account<'info>(from: &AccountInfo<'info>, to: &AccountInfo<'info>, lamports: u64) -> Result<()> {
    if lamports == 0 {
        return Ok(());
    }
    from.sub_lamports(lamports)?;
    to.add_lamports(lamports)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn token_transfer<'info>(
    token_program: &AccountInfo<'info>,
    from: &AccountInfo<'info>,
    mint: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
    authority: &AccountInfo<'info>,
    amount: u64,
    decimals: u8,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let cpi = CpiContext::new_with_signer(
        token_program.key(),
        anchor_spl::token_interface::TransferChecked {
            from: from.clone(),
            mint: mint.clone(),
            to: to.clone(),
            authority: authority.clone(),
        },
        signer_seeds,
    );
    anchor_spl::token_interface::transfer_checked(cpi, amount, decimals)
}

pub fn token_close<'info>(
    token_program: &AccountInfo<'info>,
    account: &AccountInfo<'info>,
    destination: &AccountInfo<'info>,
    authority: &AccountInfo<'info>,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let cpi = CpiContext::new_with_signer(
        token_program.key(),
        anchor_spl::token_interface::CloseAccount {
            account: account.clone(),
            destination: destination.clone(),
            authority: authority.clone(),
        },
        signer_seeds,
    );
    anchor_spl::token_interface::close_account(cpi)
}

/// Burn `amount` of `from` (Token or Token-2022, checked), signed by its owner.
pub fn token_burn<'info>(
    token_program: &AccountInfo<'info>,
    from: &AccountInfo<'info>,
    mint: &AccountInfo<'info>,
    authority: &AccountInfo<'info>,
    amount: u64,
    decimals: u8,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let cpi = CpiContext::new_with_signer(
        token_program.key(),
        anchor_spl::token_interface::BurnChecked { mint: mint.clone(), from: from.clone(), authority: authority.clone() },
        signer_seeds,
    );
    anchor_spl::token_interface::burn_checked(cpi, amount, decimals)
}

/// Create an ATA with a (possibly PDA) payer.
#[allow(clippy::too_many_arguments)]
pub fn create_ata<'info>(
    ata_program: &AccountInfo<'info>,
    payer: &AccountInfo<'info>,
    ata: &AccountInfo<'info>,
    owner: &AccountInfo<'info>,
    mint: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    token_program: &AccountInfo<'info>,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let cpi = CpiContext::new_with_signer(
        ata_program.key(),
        anchor_spl::associated_token::Create {
            payer: payer.clone(),
            associated_token: ata.clone(),
            authority: owner.clone(),
            mint: mint.clone(),
            system_program: system_program.clone(),
            token_program: token_program.clone(),
        },
        signer_seeds,
    );
    anchor_spl::associated_token::create(cpi)
}

/// Idempotent ATA create (M-3): succeeds when someone pre-created the account. The
/// ATA program still checks the address is ATA(owner, mint, token_program).
pub fn create_ata_idempotent<'info>(
    ata_program: &AccountInfo<'info>,
    payer: &AccountInfo<'info>,
    ata: &AccountInfo<'info>,
    owner: &AccountInfo<'info>,
    mint: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    token_program: &AccountInfo<'info>,
) -> Result<()> {
    let cpi = CpiContext::new(
        ata_program.key(),
        anchor_spl::associated_token::Create {
            payer: payer.clone(),
            associated_token: ata.clone(),
            authority: owner.clone(),
            mint: mint.clone(),
            system_program: system_program.clone(),
            token_program: token_program.clone(),
        },
    );
    anchor_spl::associated_token::create_idempotent(cpi)
}

/// Accounts for `pump_amm::sell_v2`, in IDL order (09 §3.2).
pub struct SellV2Accounts<'a, 'info> {
    pub pool: &'a AccountInfo<'info>,
    pub user: &'a AccountInfo<'info>,
    pub global_config: &'a AccountInfo<'info>,
    pub base_mint: &'a AccountInfo<'info>,
    pub quote_mint: &'a AccountInfo<'info>,
    pub user_base: &'a AccountInfo<'info>,
    pub user_quote: &'a AccountInfo<'info>,
    pub pool_base: &'a AccountInfo<'info>,
    pub pool_quote: &'a AccountInfo<'info>,
    pub base_token_program: &'a AccountInfo<'info>,
    pub quote_token_program: &'a AccountInfo<'info>,
    pub system_program: &'a AccountInfo<'info>,
    pub uva: &'a AccountInfo<'info>,
    pub fee_config: &'a AccountInfo<'info>,
    pub buyback_recipient: &'a AccountInfo<'info>,
    pub event_authority: &'a AccountInfo<'info>,
    pub program: &'a AccountInfo<'info>,
}

pub fn amm_sell_v2(a: &SellV2Accounts, base_amount_in: u64, min_quote_out: u64, signer_seeds: &[&[&[u8]]]) -> Result<()> {
    let mut data = Vec::with_capacity(24);
    data.extend_from_slice(&IX_AMM_SELL_V2);
    data.extend_from_slice(&base_amount_in.to_le_bytes());
    data.extend_from_slice(&min_quote_out.to_le_bytes());
    let metas = vec![
        AccountMeta::new(*a.pool.key, false),
        AccountMeta::new(*a.user.key, true),
        AccountMeta::new_readonly(*a.global_config.key, false),
        AccountMeta::new_readonly(*a.base_mint.key, false),
        AccountMeta::new_readonly(*a.quote_mint.key, false),
        AccountMeta::new(*a.user_base.key, false),
        AccountMeta::new(*a.user_quote.key, false),
        AccountMeta::new(*a.pool_base.key, false),
        AccountMeta::new(*a.pool_quote.key, false),
        AccountMeta::new_readonly(*a.base_token_program.key, false),
        AccountMeta::new_readonly(*a.quote_token_program.key, false),
        AccountMeta::new_readonly(*a.system_program.key, false),
        AccountMeta::new(*a.uva.key, false),
        AccountMeta::new_readonly(*a.fee_config.key, false),
        AccountMeta::new(*a.buyback_recipient.key, false),
        AccountMeta::new_readonly(*a.event_authority.key, false),
        AccountMeta::new_readonly(*a.program.key, false),
    ];
    let ix = Instruction { program_id: PUMP_AMM, accounts: metas, data };
    invoke_signed(
        &ix,
        &[
            a.pool.clone(),
            a.user.clone(),
            a.global_config.clone(),
            a.base_mint.clone(),
            a.quote_mint.clone(),
            a.user_base.clone(),
            a.user_quote.clone(),
            a.pool_base.clone(),
            a.pool_quote.clone(),
            a.base_token_program.clone(),
            a.quote_token_program.clone(),
            a.system_program.clone(),
            a.uva.clone(),
            a.fee_config.clone(),
            a.buyback_recipient.clone(),
            a.event_authority.clone(),
            a.program.clone(),
        ],
        signer_seeds,
    )?;
    Ok(())
}

/// `pump_amm::close_user_volume_accumulator` signed by the seller (reclaim_market).
pub fn amm_close_uva<'info>(
    user: &AccountInfo<'info>,
    uva: &AccountInfo<'info>,
    event_authority: &AccountInfo<'info>,
    program: &AccountInfo<'info>,
    signer_seeds: &[&[&[u8]]],
) -> Result<()> {
    let ix = Instruction {
        program_id: PUMP_AMM,
        accounts: vec![
            AccountMeta::new(*user.key, true),
            AccountMeta::new(*uva.key, false),
            AccountMeta::new_readonly(*event_authority.key, false),
            AccountMeta::new_readonly(*program.key, false),
        ],
        data: IX_AMM_CLOSE_UVA.to_vec(),
    };
    invoke_signed(&ix, &[user.clone(), uva.clone(), event_authority.clone(), program.clone()], signer_seeds)?;
    Ok(())
}
