//! §5.7 creator-backed first-loss pools, fee routing checks, and §6.7
//! reclaim_market (closes the seller UVA through the real pump AMM).
mod common;
use anchor_lang::prelude::{AccountMeta, Pubkey};
use anchor_lang::solana_program::instruction::Instruction;
use anchor_lang::{solana_program::system_program, InstructionData, ToAccountMetas};
use common::*;
use solana_account::Account;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

fn ix_init_backing(fx: &Fx, creator: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::InitBacking {}.data(),
        vouch::accounts::InitBacking {
            creator: *creator,
            config: config_pda(),
            market: market_pda(&fx.mint),
            amm_pool: fx.pool,
            sharing_config: sharing_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}
/// The pool's coin_creator becomes `who` (stands in for the coin's real creator, L-1).
fn set_coin_creator(env: &mut Env, fx: &Fx, who: &Pubkey) {
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[211..243].copy_from_slice(who.as_ref());
    env.set(fx.pool, p);
}
fn ix_deposit_backing(fx: &Fx, who: &Pubkey, lamports: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::DepositBacking { lamports }.data(),
        vouch::accounts::DepositBacking { depositor: *who, backing: backing_pda(&fx.mint), system_program: system_program::ID }
            .to_account_metas(None),
    )
}
fn bunstake(fx: &Fx, owner: &Pubkey) -> Pubkey {
    pda(&[SEED_BUNSTAKE, fx.mint.as_ref(), owner.as_ref()])
}
fn ix_req_backing(fx: &Fx, owner: &Pubkey, lamports: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::RequestBackingWithdraw { lamports }.data(),
        vouch::accounts::RequestBackingWithdraw {
            owner: *owner,
            market: market_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            unstake: bunstake(fx, owner),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}
fn ix_complete_backing(fx: &Fx, owner: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::CompleteBackingWithdraw {}.data(),
        vouch::accounts::CompleteBackingWithdraw {
            owner: *owner,
            market: market_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            unstake: bunstake(fx, owner),
        }
        .to_account_metas(None),
    )
}
fn ix_sweep(fx: &Fx) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::SweepFeeSink {}.data(),
        vouch::accounts::SweepFeeSink {
            market: market_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            pool: pool_pda(),
            insurance: insurance_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}
fn sharing_pda(mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"sharing-config", mint.as_ref()], &PUMP_FEES).0
}
fn ix_refresh(fx: &Fx) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::RefreshFeeRoute {}.data(),
        vouch::accounts::RefreshFeeRoute {
            market: market_pda(&fx.mint),
            sharing_config: sharing_pda(&fx.mint),
            amm_pool: fx.pool,
            bonding_curve: fx.curve,
            fee_sink: fee_sink_pda(&fx.mint),
        }
        .to_account_metas(None),
    )
}

/// A pump-fees SharingConfig routing `share_bps` to our FeeSink (09 §2.6 layout).
fn write_sharing_config(env: &mut Env, fx: &Fx, revoked: bool, share_bps: u16) {
    let sc = sharing_pda(&fx.mint);
    let mut d = vec![0u8; 1024];
    d[..8].copy_from_slice(&[216, 74, 9, 0, 56, 140, 93, 75]);
    d[8] = 255;
    d[9] = 2;
    d[10] = 1;
    d[11..43].copy_from_slice(fx.mint.as_ref());
    d[75] = revoked as u8;
    d[76..80].copy_from_slice(&2u32.to_le_bytes());
    d[80..112].copy_from_slice(fee_sink_pda(&fx.mint).as_ref());
    d[112..114].copy_from_slice(&share_bps.to_le_bytes());
    d[114..146].copy_from_slice(&[4u8; 32]);
    d[146..148].copy_from_slice(&(10_000 - share_bps).to_le_bytes());
    env.set(sc, Account { lamports: 10_000_000, data: d, owner: PUMP_FEES, executable: false, rent_epoch: 0 });
    // pool.coin_creator and curve.creator both point at the sharing config
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[211..243].copy_from_slice(sc.as_ref());
    env.set(fx.pool, p);
    let mut c = env.svm.get_account(&fx.curve).unwrap();
    c.data[49..81].copy_from_slice(sc.as_ref());
    env.set(fx.curve, c);
}

#[test]
fn backing_lifecycle_routing_and_boost() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let creator = env.user(1_000);
    // L-1: a random wallet cannot squat the market's Backing; the coin's creator can
    let squatter = env.user(10);
    let ix = ix_init_backing(&fx, &squatter.pubkey());
    env.fails(&[ix], &squatter, &[], "Unauthorized");
    set_coin_creator(&mut env, &fx, &creator.pubkey());
    let ix = ix_init_backing(&fx, &creator.pubkey());
    env.ok(&[ix], &creator, &[]);
    assert!(env.market(&fx).has_backing);
    let ix = ix_deposit_backing(&fx, &creator.pubkey(), 50 * SOL);
    env.ok(&[ix], &creator, &[]);
    let fan = env.user(10);
    let ix = ix_deposit_backing(&fx, &fan.pubkey(), SOL);
    env.ok(&[ix], &fan, &[]);
    let b: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(b.balance, 51 * SOL);
    assert_eq!(b.deposited_by_creator, 50 * SOL);

    // fee route: not revoked -> no boost; revoked + FeeSink listed -> routed
    write_sharing_config(&mut env, &fx, false, 3_000);
    let k = env.keeper.insecure_clone();
    let ix = ix_refresh(&fx);
    env.ok(&[ix], &k, &[]);
    assert!(!env.market(&fx).fee_routed);
    write_sharing_config(&mut env, &fx, true, 3_000);
    let ix = ix_refresh(&fx);
    env.ok(&[ix], &k, &[]);
    assert!(env.market(&fx).fee_routed);
    // fees arrive at the FeeSink and get swept into Backing; excess spills to insurance
    let sink = fee_sink_pda(&fx.mint);
    let mut a = env.svm.get_account(&sink).unwrap();
    a.lamports += 3 * SOL;
    env.set(sink, a);
    let ins0 = env.lamports(&insurance_pda());
    let ix = ix_sweep(&fx);
    env.ok(&[ix], &k, &[]);
    let b: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(b.routed_in, 3 * SOL);
    // required = 25% of base cap (10k SOL) = 2.5k SOL -> no spill at this size
    assert_eq!(env.lamports(&insurance_pda()), ins0);

    // a borrow on a routed coin pays the treasury interest share into Backing
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let bw = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &bw, c);
    let ix = env.ix_open(&fx, &bw.pubkey(), &bw.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &bw, &[]);
    env.warp(3 * DAY);
    let bal0 = env.account::<vouch::Backing>(&backing_pda(&fx.mint)).balance;
    let loan = loan_pda(&bw.pubkey(), &fx.mint, 0);
    let ix = env.ix_repay(&fx, &bw.pubkey(), &loan, &bw.pubkey(), 3 * SOL);
    env.ok(&[ix], &bw, &[]);
    assert!(env.account::<vouch::Backing>(&backing_pda(&fx.mint)).balance > bal0, "5% treasury share to Backing");

    // creator withdraw: 13-day cooldown; a stranger cannot withdraw
    let ix = ix_req_backing(&fx, &creator.pubkey(), 10 * SOL);
    env.ok(&[ix], &creator, &[]);
    let ix = ix_complete_backing(&fx, &creator.pubkey());
    env.fails(&[ix], &creator, &[], "Cooldown");
    let ix = ix_req_backing(&fx, &fan.pubkey(), SOL);
    assert!(env.send(&[ix], &fan, &[]).is_err());
    env.warp(BACKING_COOLDOWN_S + 1);
    let c0 = env.lamports(&creator.pubkey());
    let ix = ix_complete_backing(&fx, &creator.pubkey());
    env.ok(&[ix], &creator, &[]);
    assert!(env.lamports(&creator.pubkey()) > c0 + 9 * SOL);

    // config changed (CTO): route breaks, boost removed
    write_sharing_config(&mut env, &fx, true, 3_000);
    let sc = sharing_pda(&fx.mint);
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[211..243].copy_from_slice(&[8u8; 32]);
    env.set(fx.pool, p);
    let ix = ix_refresh(&fx);
    env.ok(&[ix], &k, &[]);
    let m = env.market(&fx);
    assert!(!m.fee_routed && m.fee_route_broken);
    let _ = sc;
    env.assert_vault_invariant();
}

#[test]
fn backing_is_first_loss_in_bad_debt() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let creator = env.user(100);
    set_coin_creator(&mut env, &fx, &creator.pubkey());
    let ix = ix_init_backing(&fx, &creator.pubkey());
    env.ok(&[ix], &creator, &[]);
    let ix = ix_deposit_backing(&fx, &creator.pubkey(), 50 * SOL);
    env.ok(&[ix], &creator, &[]);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let b = env.user(10);
    // 3 SOL of collateral: its anchor value fits one sale window after the −88% move (window
    // k·f_a·R_ref / TIER LTV0 0.83 at the k ceiling 0.8, R_ref the reserve at the anchor), so
    // the whole lot sells and the rest is bad debt
    let c = env.tokens_for_value(&fx, 3 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 6 * SOL / 10, 7);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    env.move_price(&fx, 12, 100);
    env.warp(3);
    env.crank(&fx);
    env.warp(3);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    let ins0 = env.lamports(&insurance_pda());
    let p0 = env.pool();
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    // the shortfall is written off inside the liquidation (M-1): backing pays first
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::BadDebt);
    let bk: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert!(bk.losses_paid > 0);
    assert!(env.lamports(&insurance_pda()) >= ins0, "insurance untouched when backing covers");
    let p1 = env.pool();
    assert!(p1.tranches[1].assets >= p0.tranches[1].assets, "junior untouched when backing covers");
    env.assert_vault_invariant();
}

#[test]
fn reclaim_market_after_idle_period() {
    let mut env = Env::new();
    let fx = env.setup_market(1);
    let market = market_pda(&fx.mint);
    let seller = seller_pda(&market);
    let admin = env.admin.insecure_clone();
    let ix = env.ix_reclaim(&fx);
    env.fails(&[ix], &admin, &[], "MarketBusy");
    env.warp(RECLAIM_IDLE_S + 1);
    let t0 = env.lamports(&treasury_pda());
    let ix = env.ix_reclaim(&fx);
    env.ok(&[ix], &admin, &[]);
    assert!(!env.exists(&market));
    assert!(!env.exists(&amm_uva(&seller)), "UVA closed through pump close_user_volume_accumulator");
    assert!(!env.exists(&ata(&seller, &WSOL, &SPL_TOKEN)));
    assert!(env.lamports(&treasury_pda()) > t0);
    let _ = AccountMeta::new(seller, false);
}

/// D4-L4: reclaiming a market closes its DiamondMarket (rent to the treasury), so a market
/// relisted at the same address starts with Diamond off: open_diamond cannot load the
/// account until an admin `raise_diamond` creates it again.
#[test]
fn reclaim_closes_the_diamond_market() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.enable_diamond(&fx);
    let dm = diamond_pda(&market_pda(&fx.mint));
    assert!(env.dmarket(&fx).enabled);
    env.warp(RECLAIM_IDLE_S + 1);
    let t0 = env.lamports(&treasury_pda());
    let rent = env.lamports(&dm);
    let admin = env.admin.insecure_clone();
    let ix = env.ix_reclaim(&fx);
    env.ok(&[ix], &admin, &[]);
    assert!(!env.exists(&dm), "DiamondMarket closed with the market");
    assert!(env.lamports(&treasury_pda()) >= t0 + rent);
}

/// L-8: a loan that reached Repaid but was never closed keeps its market from being
/// reclaimed (its loan, lock and vault rent would be stranded); anyone may close it, after
/// which the reclaim goes through. Before the fix the reclaim went through and the loan's
/// close then failed for want of a Market.
#[test]
fn l8_reclaim_waits_for_unclosed_loans_and_anyone_can_close_them() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    // repaid with its own collateral: debt 0, the rest of the collateral returned, the
    // market's totals back to 0, but the loan, lock and vault accounts still hold rent
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c, 300);
    env.ok(&[ix_cu(400_000), ix], &b, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
    assert_eq!((env.market(&fx).total_debt, env.market(&fx).total_collateral), (0, 0));
    env.warp(RECLAIM_IDLE_S + 1);
    let admin = env.admin.insecure_clone();
    let ix = env.ix_reclaim(&fx);
    env.fails(&[ix], &admin, &[], "MarketBusy");
    assert_eq!(env.market(&fx).open_loans, 1, "a settled but unclosed loan still counts");
    // a stranger closes it: rent to the rent payer, nothing left to return
    let stranger = env.user(1);
    let rent: u64 = [loan, lock_pda(&market_pda(&fx.mint), &b.pubkey()), ata(&loan, &fx.mint, &fx.mint_owner)].iter().map(|k| env.lamports(k)).sum();
    let b_sol0 = env.lamports(&b.pubkey());
    // R3-2: a third party must pay the borrower's canonical ATA, not another account the
    // borrower owns (a byte copy of the ATA at a fresh address stands in for one)
    let real_ata = ata(&b.pubkey(), &fx.mint, &fx.mint_owner);
    let other = Pubkey::new_unique();
    let copy = env.svm.get_account(&real_ata).unwrap();
    env.set(other, copy);
    let mut ix = env.ix_close_by(&fx, &stranger.pubkey(), &b.pubkey(), &loan, &b.pubkey());
    for m in ix.accounts.iter_mut().filter(|m| m.pubkey == real_ata) {
        m.pubkey = other;
    }
    env.fails(&[ix], &stranger, &[], "BadAddress");
    env.next_slot();
    let ix = env.ix_close_by(&fx, &stranger.pubkey(), &b.pubkey(), &loan, &b.pubkey());
    env.ok(&[ix], &stranger, &[]);
    assert!(!env.exists(&loan));
    assert_eq!(env.lamports(&b.pubkey()), b_sol0 + rent, "rent back to the borrower who paid it");
    assert_eq!(env.market(&fx).open_loans, 0);
    let ix = env.ix_reclaim(&fx);
    env.ok(&[ix], &admin, &[]);
    assert!(!env.exists(&market_pda(&fx.mint)));
}

/// L-1: once creator fees go through a pump-fees SharingConfig (pool.coin_creator is that
/// PDA), its admin is the creator and may open the Backing; a stranger still may not.
#[test]
fn l1_sharing_config_admin_opens_backing() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let creator = env.user(100);
    write_sharing_config(&mut env, &fx, true, 10_000);
    let sc = sharing_pda(&fx.mint);
    let mut a = env.svm.get_account(&sc).unwrap();
    a.data[43..75].copy_from_slice(creator.pubkey().as_ref());
    env.set(sc, a);
    let stranger = env.user(10);
    let ix = ix_init_backing(&fx, &stranger.pubkey());
    env.fails(&[ix], &stranger, &[], "Unauthorized");
    let ix = ix_init_backing(&fx, &creator.pubkey());
    env.ok(&[ix], &creator, &[]);
    let b: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(b.owner, creator.pubkey());
}

/// L-1: the protocol admin may open a Backing on the creator's behalf, but the coin's
/// creator owns it (otherwise the creator's deposits would be the admin's to withdraw).
#[test]
fn l1_admin_opens_backing_owned_by_the_creator() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let creator = env.user(10);
    set_coin_creator(&mut env, &fx, &creator.pubkey());
    let admin = env.admin.insecure_clone();
    let ix = ix_init_backing(&fx, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    let b: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(b.owner, creator.pubkey());
}
