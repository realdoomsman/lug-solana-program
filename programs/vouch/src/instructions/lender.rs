//! Lender side (§5.1, §5.4): deposits, instant/queued senior withdrawals,
//! permissionless FIFO processing, junior cooldown withdrawals.
use crate::constants::*;
use crate::cpi::sol_transfer;
use crate::error::VouchError;
use crate::events::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;

macro_rules! vault_seeds {
    ($pool_key:expr, $bump:expr) => {
        &[SEED_POOL_VAULT, $pool_key.as_ref(), &[$bump]]
    };
}
#[allow(unused_imports)]
pub(crate) use vault_seeds;

#[derive(Accounts)]
#[instruction(tranche: u8)]
pub struct Deposit<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(
        init_if_needed,
        payer = owner,
        space = 8 + LenderPosition::INIT_SPACE,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[tranche], owner.key().as_ref()],
        bump
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    pub system_program: Program<'info, System>,
}

fn deposit_impl(ctx: Context<Deposit>, tranche: u8, lamports: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(tranche <= 1, VouchError::ParamOutOfBounds);
    require!(lamports > 0, VouchError::ZeroAmount);
    require!(!a.config.wind_down, VouchError::WindDown);
    a.config.require_not_paused(PAUSE_LP_DEPOSIT, n.ts)?;
    require!(a.config.may_deposit(&a.owner.key()), VouchError::OutsideLpDisabled);

    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let pos = &mut a.position;
    if pos.owner == Pubkey::default() {
        pos.owner = a.owner.key();
        pos.tranche = tranche;
        pos.bump = ctx.bumps.position;
        pos.epoch = pool.junior_epoch;
    }
    let t = tranche as usize;
    if t == JUNIOR && pos.epoch != pool.junior_epoch {
        pos.shares = 0; // wiped by bad debt (§6.10)
        pos.epoch = pool.junior_epoch;
    }
    let shares = pool.shares_for_deposit(t, lamports)?;
    require!(shares > 0, VouchError::ZeroAmount);
    sol_transfer(&a.system_program.to_account_info(), &a.owner.to_account_info(), &a.pool_vault.to_account_info(), lamports, &[])?;
    pool.mint_shares(t, lamports, shares)?;
    pos.shares = pos.shares.checked_add(shares).ok_or(VouchError::MathOverflow)?;
    pos.deposited = pos.deposited.saturating_add(lamports);
    check_vault(pool, &a.pool_vault)?;
    emit!(Deposited {
        slot: n.slot,
        ts: n.ts,
        tranche,
        owner: a.owner.key(),
        lamports,
        shares,
        share_price_q64: pool.share_price_q64(t)
    });
    Ok(())
}

pub fn handle_deposit_senior(ctx: Context<Deposit>, tranche: u8, lamports: u64) -> Result<()> {
    require!(tranche == SENIOR as u8, VouchError::ParamOutOfBounds);
    deposit_impl(ctx, tranche, lamports)
}

pub fn handle_deposit_junior(ctx: Context<Deposit>, tranche: u8, lamports: u64) -> Result<()> {
    require!(tranche == JUNIOR as u8, VouchError::ParamOutOfBounds);
    deposit_impl(ctx, tranche, lamports)
}

#[derive(Accounts)]
pub struct WithdrawSenior<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(
        mut,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[SENIOR as u8], owner.key().as_ref()],
        bump = position.bump,
        has_one = owner
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    /// CHECK: ["wreq", pool, tail_seq]; created only when the withdrawal is queued
    #[account(mut, seeds = [SEED_WREQ, pool.key().as_ref(), &pool.queue.tail_seq.to_le_bytes()], bump)]
    pub request: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn handle_withdraw_senior(ctx: Context<WithdrawSenior>, shares: u128) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_LP_WITHDRAW, n.ts)?;
    require!(shares > 0, VouchError::ZeroAmount);
    require!(a.position.shares >= shares, VouchError::InsufficientShares);
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let value = pool.shares_value(SENIOR, shares)?;
    let queue_empty = pool.queue.head_seq == pool.queue.tail_seq;
    a.position.shares -= shares;
    let pool_key = pool.key();
    if queue_empty && value <= pool.free_liquidity()? {
        pool.burn_shares(SENIOR, value, shares)?;
        sol_transfer(
            &a.system_program.to_account_info(),
            &a.pool_vault.to_account_info(),
            &a.owner.to_account_info(),
            value,
            &[vault_seeds!(pool_key, pool.vault_bump)],
        )?;
        a.position.withdrawn = a.position.withdrawn.saturating_add(value);
        check_vault(pool, &a.pool_vault)?;
        emit!(Withdrawn {
            slot: n.slot,
            ts: n.ts,
            tranche: 0,
            owner: a.owner.key(),
            lamports: value,
            shares,
            share_price_q64: pool.share_price_q64(SENIOR)
        });
        return Ok(());
    }
    let seq = pool.queue.tail_seq;
    let seq_bytes = seq.to_le_bytes();
    let bump = ctx.bumps.request;
    create_pda(
        &a.owner.to_account_info(),
        &a.request.to_account_info(),
        &a.system_program.to_account_info(),
        &[SEED_WREQ, pool_key.as_ref(), &seq_bytes, &[bump]],
        &WithdrawRequest { seq, owner: a.owner.key(), shares, requested_at: n.ts, bump },
    )?;
    pool.queue.tail_seq += 1;
    pool.queue.queued_shares = pool.queue.queued_shares.checked_add(shares).ok_or(VouchError::MathOverflow)?;
    emit!(WithdrawQueued {
        slot: n.slot,
        ts: n.ts,
        tranche: 0,
        owner: a.owner.key(),
        seq,
        lamports: value,
        shares,
        share_price_q64: pool.share_price_q64(SENIOR)
    });
    Ok(())
}

#[derive(Accounts)]
pub struct ProcessWithdrawals<'info> {
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
    // remaining: [request_i (mut), owner_i (mut)] in seq order from head
}

/// Permissionless, never paused for queued requests (§6.2). Pays in seq order
/// while free liquidity lasts; stops at the first request it cannot pay.
pub fn handle_process_withdrawals<'info>(ctx: Context<'info, ProcessWithdrawals<'info>>, max: u8) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let pool_key = pool.key();
    let rem = ctx.remaining_accounts;
    require!(rem.len() % 2 == 0, VouchError::QueueOrder);
    let mut paid = 0u8;
    for pair in rem.chunks(2) {
        if paid >= max || pool.queue.head_seq == pool.queue.tail_seq {
            break;
        }
        let req_ai = &pair[0];
        let owner_ai = &pair[1];
        let req: Account<WithdrawRequest> = Account::try_from(req_ai)?;
        let seq = pool.queue.head_seq;
        let (expect, _) = Pubkey::find_program_address(&[SEED_WREQ, pool_key.as_ref(), &seq.to_le_bytes()], &crate::ID);
        require_keys_eq!(req_ai.key(), expect, VouchError::QueueOrder);
        require!(req.seq == seq, VouchError::QueueOrder);
        require_keys_eq!(owner_ai.key(), req.owner, VouchError::BadAddress);
        let value = pool.shares_value(SENIOR, req.shares)?;
        if value > pool.idle_lamports {
            break;
        }
        pool.burn_shares(SENIOR, value, req.shares)?;
        pool.queue.queued_shares = pool.queue.queued_shares.saturating_sub(req.shares);
        pool.queue.head_seq += 1;
        sol_transfer(
            &a.system_program.to_account_info(),
            &a.pool_vault.to_account_info(),
            owner_ai,
            value,
            &[vault_seeds!(pool_key, pool.vault_bump)],
        )?;
        emit!(WithdrawPaid {
            slot: n.slot,
            ts: n.ts,
            tranche: 0,
            owner: req.owner,
            seq,
            lamports: value,
            shares: req.shares,
            share_price_q64: pool.share_price_q64(SENIOR)
        });
        paid += 1;
    }
    // Direct lamport edits must come after the last CPI: close paid requests now.
    for pair in rem.chunks(2).take(paid as usize) {
        close_program_account(&pair[0], &pair[1])?;
    }
    check_vault(pool, &a.pool_vault)?;
    Ok(())
}

#[derive(Accounts)]
pub struct RequestJuniorWithdraw<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(
        mut,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[JUNIOR as u8], owner.key().as_ref()],
        bump = position.bump,
        has_one = owner
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    #[account(
        init,
        payer = owner,
        space = 8 + JuniorUnstake::INIT_SPACE,
        seeds = [SEED_JUNSTAKE, pool.key().as_ref(), owner.key().as_ref()],
        bump
    )]
    pub unstake: Box<Account<'info, JuniorUnstake>>,
    pub system_program: Program<'info, System>,
}

pub fn handle_request_junior_withdraw(ctx: Context<RequestJuniorWithdraw>, shares: u128) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    a.config.require_not_paused(PAUSE_LP_WITHDRAW, n.ts)?;
    require!(a.position.epoch == a.pool.junior_epoch, VouchError::JuniorEpoch);
    require!(shares > 0 && a.position.shares >= shares, VouchError::InsufficientShares);
    a.pool.accrue(n.ts)?;
    let value = a.pool.shares_value(JUNIOR, shares)?;
    a.position.shares -= shares;
    let u = &mut a.unstake;
    u.owner = a.owner.key();
    u.shares = shares;
    u.value_at_request = value;
    u.requested_at = n.ts;
    u.epoch = a.pool.junior_epoch;
    u.bump = ctx.bumps.unstake;
    emit!(JuniorWithdrawRequested { slot: n.slot, ts: n.ts, owner: u.owner, shares, value_at_request: value, cancelled: false });
    Ok(())
}

#[derive(Accounts)]
pub struct CompleteJuniorWithdraw<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(
        mut,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[JUNIOR as u8], owner.key().as_ref()],
        bump = position.bump,
        has_one = owner
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    #[account(
        mut,
        close = owner,
        seeds = [SEED_JUNSTAKE, pool.key().as_ref(), owner.key().as_ref()],
        bump = unstake.bump,
        has_one = owner
    )]
    pub unstake: Box<Account<'info, JuniorUnstake>>,
    pub system_program: Program<'info, System>,
}

/// Never paused (§6.2). Pays min(value at request, value now) after 13 days,
/// only while utilization ≤ 90% and from free liquidity.
pub fn handle_complete_junior_withdraw(ctx: Context<CompleteJuniorWithdraw>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let u = &a.unstake;
    require!(n.ts >= u.requested_at + JUNIOR_COOLDOWN_S, VouchError::Cooldown);
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let mut payout = 0u64;
    if u.epoch == pool.junior_epoch {
        let util = pool.utilization_bps(pool.total_principal, pool.idle_lamports);
        require!(util <= JUNIOR_WITHDRAW_MAX_UTIL_BPS, VouchError::UtilizationTooHigh);
        let now_value = pool.shares_value(JUNIOR, u.shares)?;
        payout = now_value.min(u.value_at_request);
        require!(payout <= pool.free_liquidity()?, VouchError::InsufficientLiquidity);
        // burn all shares; value above `payout` stays with remaining junior holders
        pool.burn_shares(JUNIOR, payout, u.shares)?;
        let pool_key = pool.key();
        sol_transfer(
            &a.system_program.to_account_info(),
            &a.pool_vault.to_account_info(),
            &a.owner.to_account_info(),
            payout,
            &[vault_seeds!(pool_key, pool.vault_bump)],
        )?;
        a.position.withdrawn = a.position.withdrawn.saturating_add(payout);
    }
    check_vault(pool, &a.pool_vault)?;
    emit!(Withdrawn {
        slot: n.slot,
        ts: n.ts,
        tranche: 1,
        owner: a.owner.key(),
        lamports: payout,
        shares: u.shares,
        share_price_q64: pool.share_price_q64(JUNIOR)
    });
    Ok(())
}

#[derive(Accounts)]
pub struct CancelJuniorWithdraw<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(
        mut,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[JUNIOR as u8], owner.key().as_ref()],
        bump = position.bump,
        has_one = owner
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    #[account(
        mut,
        close = owner,
        seeds = [SEED_JUNSTAKE, pool.key().as_ref(), owner.key().as_ref()],
        bump = unstake.bump,
        has_one = owner
    )]
    pub unstake: Box<Account<'info, JuniorUnstake>>,
}

pub fn handle_cancel_junior_withdraw(ctx: Context<CancelJuniorWithdraw>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    if a.unstake.epoch == a.pool.junior_epoch && a.position.epoch == a.pool.junior_epoch {
        a.position.shares = a.position.shares.checked_add(a.unstake.shares).ok_or(VouchError::MathOverflow)?;
    }
    emit!(JuniorWithdrawRequested {
        slot: n.slot,
        ts: n.ts,
        owner: a.owner.key(),
        shares: a.unstake.shares,
        value_at_request: a.unstake.value_at_request,
        cancelled: true
    });
    Ok(())
}
