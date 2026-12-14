//! Creator-backed first-loss pools and pump fee routing (§5.7).
use crate::constants::*;
use crate::cpi::*;
use crate::error::VouchError;
use crate::events::*;
use crate::math::*;
use crate::pump::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct InitBacking<'info> {
    #[account(mut)]
    pub creator: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    /// CHECK: the market's canonical PumpSwap pool (owner + discriminator checked on read)
    #[account(address = market.amm_pool)]
    pub amm_pool: UncheckedAccount<'info>,
    /// CHECK: pump-fees ["sharing-config", mint] (may not exist); owner/disc/mint checked in code
    #[account(address = crate::pump::sharing_config(&market.mint))]
    pub sharing_config: UncheckedAccount<'info>,
    #[account(
        init,
        payer = creator,
        space = 8 + Backing::INIT_SPACE,
        seeds = [SEED_BACKING, market.mint.as_ref()],
        bump
    )]
    pub backing: Box<Account<'info, Backing>>,
    /// data-less, system-owned; pre-funded with rent so small credits never fail
    #[account(mut, seeds = [SEED_FEE_SINK, market.mint.as_ref()], bump)]
    pub fee_sink: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// The coin's creator opens the Backing (L-1). The creator is the pool's `coin_creator` (who
/// receives pump's creator fees), or, once creator fees go through a pump-fees SharingConfig
/// (coin_creator is that PDA), the config's recorded admin (whether or not revoked). The
/// protocol admin may open it on the creator's behalf; the creator still owns it. Anyone
/// else could squat the Backing and turn the real creator's deposits into donations.
pub fn handle_init_backing(ctx: Context<InitBacking>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let pool = AmmPool::load(&a.amm_pool)?;
    let who = a.creator.key();
    let creator = {
        let sc = &a.sharing_config;
        let d = sc.try_borrow_data()?;
        if pool.coin_creator == sc.key() && sc.owner == &PUMP_FEES && d.len() >= 75 && d[..8] == DISC_SHARING_CONFIG && rd_pubkey(&d, 11) == a.market.mint {
            Some(rd_pubkey(&d, 43))
        } else if pool.coin_creator != Pubkey::default() && pool.coin_creator != sc.key() {
            Some(pool.coin_creator)
        } else {
            None
        }
    };
    require!(creator == Some(who) || who == a.config.admin, VouchError::Unauthorized);
    let need = rent_floor()?.saturating_sub(a.fee_sink.lamports());
    sol_transfer(&a.system_program.to_account_info(), &a.creator.to_account_info(), &a.fee_sink.to_account_info(), need, &[])?;
    let b = &mut a.backing;
    b.mint = a.market.mint;
    b.market = a.market.key();
    b.owner = creator.unwrap_or(who);
    b.fee_sink_bump = ctx.bumps.fee_sink;
    b.bump = ctx.bumps.backing;
    b.required = bps_floor(a.market.base_debt_cap, BACKING_REQUIRED_BPS)?;
    a.market.has_backing = true;
    emit!(BackingChanged { slot: n.slot, ts: n.ts, mint: b.mint, owner: b.owner, action: 0, lamports: 0, balance: 0 });
    Ok(())
}

#[derive(Accounts)]
pub struct DepositBacking<'info> {
    #[account(mut)]
    pub depositor: Signer<'info>,
    #[account(mut, seeds = [SEED_BACKING, backing.mint.as_ref()], bump = backing.bump)]
    pub backing: Box<Account<'info, Backing>>,
    pub system_program: Program<'info, System>,
}

/// Anyone may add first-loss SOL; only the owner's own deposits are withdrawable.
pub fn handle_deposit_backing(ctx: Context<DepositBacking>, lamports: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(lamports > 0, VouchError::ZeroAmount);
    sol_transfer(&a.system_program.to_account_info(), &a.depositor.to_account_info(), &a.backing.to_account_info(), lamports, &[])?;
    let b = &mut a.backing;
    b.balance = add(b.balance, lamports)?;
    if a.depositor.key() == b.owner {
        b.deposited_by_creator = add(b.deposited_by_creator, lamports)?;
    }
    emit!(BackingChanged { slot: n.slot, ts: n.ts, mint: b.mint, owner: a.depositor.key(), action: 1, lamports, balance: b.balance });
    Ok(())
}

fn required_backing(market: &Market) -> Result<u64> {
    if market.total_debt == 0 {
        return Ok(0);
    }
    bps_floor(market.base_debt_cap, BACKING_REQUIRED_BPS)
}

#[derive(Accounts)]
pub struct RequestBackingWithdraw<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(seeds = [SEED_BACKING, market.mint.as_ref()], bump = backing.bump, has_one = owner, has_one = market)]
    pub backing: Box<Account<'info, Backing>>,
    #[account(
        init,
        payer = owner,
        space = 8 + BackingUnstake::INIT_SPACE,
        seeds = [SEED_BUNSTAKE, market.mint.as_ref(), owner.key().as_ref()],
        bump
    )]
    pub unstake: Box<Account<'info, BackingUnstake>>,
    pub system_program: Program<'info, System>,
}

pub fn handle_request_backing_withdraw(ctx: Context<RequestBackingWithdraw>, lamports: u64) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let b = &a.backing;
    let free = b.balance.saturating_sub(required_backing(&a.market)?);
    require!(lamports > 0 && lamports <= b.creator_net().min(free), VouchError::BackingLocked);
    let u = &mut a.unstake;
    u.owner = a.owner.key();
    u.mint = b.mint;
    u.lamports = lamports;
    u.requested_at = n.ts;
    u.bump = ctx.bumps.unstake;
    emit!(BackingChanged { slot: n.slot, ts: n.ts, mint: b.mint, owner: u.owner, action: 2, lamports, balance: b.balance });
    Ok(())
}

#[derive(Accounts)]
pub struct CompleteBackingWithdraw<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = backing.bump, has_one = owner, has_one = market)]
    pub backing: Box<Account<'info, Backing>>,
    #[account(
        mut,
        close = owner,
        seeds = [SEED_BUNSTAKE, market.mint.as_ref(), owner.key().as_ref()],
        bump = unstake.bump,
        has_one = owner
    )]
    pub unstake: Box<Account<'info, BackingUnstake>>,
}

/// After 13 days pays min(requested, creator net, balance above required now).
pub fn handle_complete_backing_withdraw(ctx: Context<CompleteBackingWithdraw>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    require!(n.ts >= a.unstake.requested_at + BACKING_COOLDOWN_S, VouchError::Cooldown);
    let b = &mut a.backing;
    let free = b.balance.saturating_sub(required_backing(&a.market)?);
    let pay = a.unstake.lamports.min(b.creator_net()).min(free);
    b.balance -= pay;
    b.withdrawn_by_creator = add(b.withdrawn_by_creator, pay)?;
    // no CPI in this instruction: direct debit of the program-owned account
    debit_program_account(&b.to_account_info(), &a.owner.to_account_info(), pay)?;
    emit!(BackingChanged { slot: n.slot, ts: n.ts, mint: b.mint, owner: b.owner, action: 3, lamports: pay, balance: b.balance });
    Ok(())
}

#[derive(Accounts)]
pub struct RefreshFeeRoute<'info> {
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    /// CHECK: pump-fees ["sharing-config", mint]; owner/disc/layout checked in code
    pub sharing_config: UncheckedAccount<'info>,
    /// CHECK: canonical pool (address from Market)
    #[account(address = market.amm_pool)]
    pub amm_pool: UncheckedAccount<'info>,
    /// CHECK: pump ["bonding-curve", mint] (re-derived)
    pub bonding_curve: UncheckedAccount<'info>,
    /// CHECK: our FeeSink PDA
    #[account(seeds = [SEED_FEE_SINK, market.mint.as_ref()], bump)]
    pub fee_sink: UncheckedAccount<'info>,
}

/// Permissionless (keeper every ~2 min). Boost only while fees are routed
/// irrevocably to our FeeSink; a broken route drops the boost (§5.7).
pub fn handle_refresh_fee_route(ctx: Context<RefreshFeeRoute>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let mint = a.market.mint;
    require_keys_eq!(a.sharing_config.key(), sharing_config(&mint), VouchError::BadAddress);
    let pool = AmmPool::load(&a.amm_pool)?;
    let curve = load_curve(&a.bonding_curve, &mint)?;
    let sc = a.sharing_config.key();
    let ok = !a.market.holder_reward
        && !pool.is_holder_reward
        && a.sharing_config.owner == &PUMP_FEES
        && sharing_config_routes_to(&a.sharing_config.try_borrow_data()?, &mint, &a.fee_sink.key())
        && pool.coin_creator == sc
        && curve.creator == sc;
    let m = &mut a.market;
    if !ok && m.fee_routed {
        m.fee_route_broken = true;
        if m.total_debt > m.base_debt_cap && m.status == MarketStatus::Active {
            m.status = MarketStatus::ReduceOnly;
        }
    }
    m.fee_routed = ok;
    emit!(FeeRouteChanged { slot: n.slot, ts: n.ts, mint, ok, lamports: 0 });
    Ok(())
}

#[derive(Accounts)]
pub struct SweepFeeSink<'info> {
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_FEE_SINK, market.mint.as_ref()], bump = backing.fee_sink_bump)]
    pub fee_sink: SystemAccount<'info>,
    #[account(mut, seeds = [SEED_BACKING, market.mint.as_ref()], bump = backing.bump, has_one = market)]
    pub backing: Box<Account<'info, Backing>>,
    #[account(seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_INSURANCE, pool.key().as_ref()], bump = pool.insurance_bump)]
    pub insurance: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Move FeeSink lamports above rent into Backing; spill backing above 2×
/// required into insurance; after a broken route with no debt left, routed
/// fees move to insurance (§5.7).
pub fn handle_sweep_fee_sink(ctx: Context<SweepFeeSink>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let mint = a.market.mint;
    let amount = spendable(&a.fee_sink)?;
    let seeds: &[&[u8]] = &[SEED_FEE_SINK, mint.as_ref(), &[a.backing.fee_sink_bump]];
    sol_transfer(&a.system_program.to_account_info(), &a.fee_sink.to_account_info(), &a.backing.to_account_info(), amount, &[seeds])?;
    let b = &mut a.backing;
    b.balance = add(b.balance, amount)?;
    b.routed_in = add(b.routed_in, amount)?;
    b.required = bps_floor(a.market.base_debt_cap, BACKING_REQUIRED_BPS)?;
    let mut spill = 0u64;
    if a.market.fee_route_broken && a.market.total_debt == 0 {
        spill = b.balance.saturating_sub(b.creator_net());
    } else {
        let cap = b.required.saturating_mul(BACKING_SPILL_MULT);
        if b.required > 0 && b.balance > cap {
            spill = (b.balance - cap).min(b.balance.saturating_sub(b.creator_net()));
        }
    }
    if spill > 0 {
        b.balance -= spill;
        b.spilled_out = add(b.spilled_out, spill)?;
        debit_program_account(&b.to_account_info(), &a.insurance.to_account_info(), spill)?;
        emit!(BackingSpilled { slot: n.slot, ts: n.ts, mint, ok: true, lamports: spill });
    }
    emit!(BackingSwept { slot: n.slot, ts: n.ts, mint, ok: true, lamports: amount });
    Ok(())
}
