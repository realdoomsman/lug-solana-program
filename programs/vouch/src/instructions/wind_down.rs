//! Wind-down distribution (SPEC §10.3). After `enter_wind_down` and once the
//! pool has no debt left (`total_principal == 0`):
//!
//! - `wind_down_distribute` (permissionless, repeatable: insurance keeps
//!   receiving creator rewards) moves insurance above rent into the pool vault
//!   and books it to the tranches pro rata by tranche assets.
//! - `wind_down_sweep_backing(mint)` (permissionless, repeatable) does the same
//!   with the routed-fee part of a coin's Backing: `balance − creator_net()`
//!   (routed creator fees, the treasury interest share paid to the backing and
//!   third-party donations). The creator's own net deposits stay in the Backing
//!   and remain withdrawable by the creator through request/complete
//!   `backing_withdraw` (required backing is 0 once debt is 0). Creator SOL was
//!   first-loss capital, not a gift to lenders; routed fees never belonged to
//!   the creator (§5.7: "routed fees are first-loss capital, not lender yield",
//!   and after debt 0 they move on).
//! - `wind_down_sweep_fresh` (permissionless, repeatable) does the same with the young-coin
//!   FreshBudget above rent: with no debt left there is no young debt for it to back, and its
//!   SOL came from the treasury's fee share and top-ups, so it goes to the lenders like
//!   insurance. `withdraw_fresh` and `sweep_to_fresh` are refused in wind-down.
//! - `wind_down_claim(tranche)` (permissionless, no deadline) pays a
//!   LenderPosition's full share value to `position.owner`, burning the shares.
//!   Junior claims need no cooldown and no utilization check: zero debt means
//!   no further losses. Claims pay only from free liquidity, so queued senior
//!   WithdrawRequests stay reserved for `process_withdrawals`; a pending
//!   JuniorUnstake is folded into the junior claim at the current value and
//!   closed, so its shares are paid exactly once.
//!
//! Dead shares (§5.1, minted at initialize) belong to no position: their value,
//! their pro-rata part of every distribution, and the floor rounding of every
//! claim stay in the pool vault forever. The vault is never closed (§10.3.5).
//! The treasury is returned last: `collect_treasury` in wind-down requires zero
//! debt and an empty insurance fund (see admin.rs).
use crate::constants::*;
use crate::cpi::{debit_program_account, sol_transfer};
use crate::error::VouchError;
use crate::events::*;
use crate::math::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;

fn require_distributing(config: &Config, pool: &Pool) -> Result<()> {
    require!(config.wind_down && pool.total_principal == 0, VouchError::NotDistributing);
    Ok(())
}

/// Book `amount` lamports (already in the vault) to the tranches pro rata by
/// assets. Junior gets the floor, senior the rest; a junior tranche without
/// assets or shares gets nothing.
fn book_distribution(pool: &mut Pool, amount: u64) -> Result<(u64, u64)> {
    let s = pool.tranches[SENIOR].assets;
    let j = pool.tranches[JUNIOR].assets;
    let to_j = if j == 0 || pool.tranches[JUNIOR].shares == 0 {
        0
    } else {
        to_u64(mul_div_floor(amount as u128, j, add128(s, j)?)?)?
    };
    let to_s = amount - to_j;
    pool.tranches[JUNIOR].assets = add128(j, to_j as u128)?;
    pool.tranches[SENIOR].assets = add128(s, to_s as u128)?;
    pool.idle_lamports = add(pool.idle_lamports, amount)?;
    Ok((to_s, to_j))
}

fn emit_distributed(pool: &Pool, source: u8, mint: Pubkey, lamports: u64, split: (u64, u64)) -> Result<()> {
    let n = now()?;
    emit!(WindDownDistributed {
        slot: n.slot,
        ts: n.ts,
        source,
        mint,
        lamports,
        to_senior: split.0,
        to_junior: split.1,
        senior_price_q64: pool.share_price_q64(SENIOR),
        junior_price_q64: pool.share_price_q64(JUNIOR)
    });
    Ok(())
}

#[derive(Accounts)]
pub struct WindDownDistribute<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless, repeatable: insurance above rent → pool vault, booked pro rata.
pub fn handle_wind_down_distribute(ctx: Context<WindDownDistribute>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require_distributing(&a.config, &a.pool)?;
    a.pool.accrue(n.ts)?;
    let amount = spendable(&a.insurance)?;
    require!(amount > 0, VouchError::ZeroAmount);
    let pool_key = a.pool.key();
    let seeds: &[&[u8]] = &[SEED_INSURANCE, pool_key.as_ref(), &[a.pool.insurance_bump]];
    sol_transfer(
        &a.system_program.to_account_info(),
        &a.insurance.to_account_info(),
        &a.pool_vault.to_account_info(),
        amount,
        &[seeds],
    )?;
    let split = book_distribution(&mut a.pool, amount)?;
    check_vault(&a.pool, &a.pool_vault)?;
    emit_distributed(&a.pool, 0, Pubkey::default(), amount, split)
}

#[derive(Accounts)]
pub struct WindDownSweepFresh<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_FRESH_BUDGET, pool.key().as_ref()], bump = pool.fresh_bump)]
    pub fresh_budget: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless, repeatable: FreshBudget above rent → pool vault, booked pro rata.
pub fn handle_wind_down_sweep_fresh(ctx: Context<WindDownSweepFresh>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require_distributing(&a.config, &a.pool)?;
    require!(a.pool.young_debt == 0, VouchError::NotDistributing);
    a.pool.accrue(n.ts)?;
    let amount = spendable(&a.fresh_budget)?;
    require!(amount > 0, VouchError::ZeroAmount);
    let pool_key = a.pool.key();
    let seeds: &[&[u8]] = &[SEED_FRESH_BUDGET, pool_key.as_ref(), &[a.pool.fresh_bump]];
    sol_transfer(
        &a.system_program.to_account_info(),
        &a.fresh_budget.to_account_info(),
        &a.pool_vault.to_account_info(),
        amount,
        &[seeds],
    )?;
    let split = book_distribution(&mut a.pool, amount)?;
    check_vault(&a.pool, &a.pool_vault)?;
    emit_distributed(&a.pool, 2, Pubkey::default(), amount, split)
}

#[derive(Accounts)]
#[instruction(mint: Pubkey)]
pub struct WindDownSweepBacking<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_BACKING, mint.as_ref()], bump = backing.bump)]
    pub backing: Box<Account<'info, Backing>>,
}

/// Permissionless, repeatable: the routed-fee part of a Backing
/// (`balance − creator_net()`) → pool vault, booked pro rata. Counted in
/// `Backing.spilled_out`.
pub fn handle_wind_down_sweep_backing(ctx: Context<WindDownSweepBacking>, _mint: Pubkey) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require_distributing(&a.config, &a.pool)?;
    a.pool.accrue(n.ts)?;
    let b = &mut a.backing;
    let ai = b.to_account_info();
    let above_rent = ai.lamports().saturating_sub(Rent::get()?.minimum_balance(ai.data_len()));
    let amount = b.balance.saturating_sub(b.creator_net()).min(above_rent);
    require!(amount > 0, VouchError::ZeroAmount);
    b.balance -= amount;
    b.spilled_out = add(b.spilled_out, amount)?;
    let mint = b.mint;
    // no CPI in this instruction: direct debit of the program-owned Backing
    debit_program_account(&ai, &a.pool_vault.to_account_info(), amount)?;
    let split = book_distribution(&mut a.pool, amount)?;
    check_vault(&a.pool, &a.pool_vault)?;
    emit_distributed(&a.pool, 1, mint, amount, split)
}

#[derive(Accounts)]
#[instruction(tranche: u8)]
pub struct WindDownClaim<'info> {
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_POOL_VAULT, pool.key().as_ref()], bump = pool.vault_bump)]
    pub pool_vault: SystemAccount<'info>,
    #[account(
        mut,
        seeds = [SEED_LENDER, pool.key().as_ref(), &[tranche], owner.key().as_ref()],
        bump = position.bump,
        has_one = owner
    )]
    pub position: Box<Account<'info, LenderPosition>>,
    /// CHECK: equals `position.owner` (has_one); receives the payout
    #[account(mut)]
    pub owner: UncheckedAccount<'info>,
    /// CHECK: ["junstake", pool, owner]; folded into a junior claim and closed
    /// when it exists, ignored for senior claims
    #[account(mut, seeds = [SEED_JUNSTAKE, pool.key().as_ref(), owner.key().as_ref()], bump)]
    pub junior_unstake: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless (anyone may trigger it; funds only ever go to
/// `position.owner`). Pays the full value of the position's shares, floor.
pub fn handle_wind_down_claim(ctx: Context<WindDownClaim>, tranche: u8) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(tranche <= 1, VouchError::ParamOutOfBounds);
    require_distributing(&a.config, &a.pool)?;
    a.config.require_not_paused(PAUSE_LP_WITHDRAW, n.ts)?;
    let pool = &mut a.pool;
    pool.accrue(n.ts)?;
    let t = tranche as usize;
    let epoch = pool.junior_epoch;
    let unstake_ai = a.junior_unstake.to_account_info();
    let (shares, unstake_shares, close_unstake) = if t == JUNIOR {
        // shares from a wiped junior epoch are void (§6.10)
        let pos_live = a.position.epoch == epoch;
        let mut u_shares = 0u128;
        let mut u_live = true;
        let exists = unstake_ai.owner == &crate::ID && !unstake_ai.data_is_empty();
        if exists {
            // owner checked above, address by seeds; discriminator checked here
            let u = JuniorUnstake::try_deserialize(&mut &unstake_ai.try_borrow_data()?[..])?;
            u_live = u.epoch == epoch;
            if u_live {
                u_shares = u.shares;
            }
        }
        let p_shares = if pos_live { a.position.shares } else { 0 };
        if p_shares + u_shares == 0 && (!pos_live || !u_live) {
            return err!(VouchError::JuniorEpoch);
        }
        (p_shares, u_shares, exists)
    } else {
        (a.position.shares, 0, false)
    };
    let total = shares.checked_add(unstake_shares).ok_or(VouchError::MathOverflow)?;
    require!(total > 0, VouchError::InsufficientShares);
    let value = pool.shares_value(t, total)?;
    require!(value <= pool.free_liquidity()?, VouchError::InsufficientLiquidity);
    pool.burn_shares(t, value, total)?;
    a.position.shares = 0;
    a.position.withdrawn = a.position.withdrawn.saturating_add(value);
    let pool_key = pool.key();
    sol_transfer(
        &a.system_program.to_account_info(),
        &a.pool_vault.to_account_info(),
        &a.owner.to_account_info(),
        value,
        &[&[SEED_POOL_VAULT, pool_key.as_ref(), &[pool.vault_bump]]],
    )?;
    // Direct lamport edits must come after the last CPI.
    if close_unstake {
        close_program_account(&unstake_ai, &a.owner.to_account_info())?;
    }
    check_vault(pool, &a.pool_vault)?;
    emit!(WindDownClaimed {
        slot: n.slot,
        ts: n.ts,
        tranche,
        owner: a.owner.key(),
        lamports: value,
        shares: total,
        unstake_shares,
        share_price_q64: pool.share_price_q64(t)
    });
    Ok(())
}
