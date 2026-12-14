//! Slice 1: initialize, roles, pause, deposits, instant + queued senior
//! withdrawals, junior cooldown, dead shares.
mod common;
use common::*;
use solana_signer::Signer;
use vouch::constants::*;

#[test]
fn initialize_is_gated_on_upgrade_authority() {
    let mut env = Env::new();
    let stranger = env.user(10);
    let mut ix = env.ix_initialize(SOL, SOL);
    ix.accounts[0].pubkey = stranger.pubkey();
    env.fails(&[ix], &stranger, &[], "Unauthorized");
    env.initialize();
    let p = env.pool();
    assert_eq!(p.tranches[0].shares, DEAD_SHARES_LAMPORTS as u128);
    assert_eq!(p.tranches[1].shares, DEAD_SHARES_LAMPORTS as u128);
    assert_eq!(p.lender_share_bps, 8_500);
    env.assert_vault_invariant();
    // second initialize fails (accounts exist)
    let ix = env.ix_initialize(SOL, SOL);
    let admin = env.admin.insecure_clone();
    assert!(env.send(&[ix], &admin, &[]).is_err());
}

#[test]
fn lender_share_floor_enforced() {
    let mut env = Env::new();
    env.initialize();
    let admin = env.admin.insecure_clone();
    let mut a = env.params();
    a.lender_share_bps = 8_400;
    a.insurance_share_bps = 1_100;
    let ix = env.ix_set_params(a, &admin.pubkey());
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    // origination above 2% and penalty above 10% (MAX_PENALTY_BPS) rejected
    let mut a = env.params();
    a.origination_bps = 201;
    let ix = env.ix_set_params(a, &admin.pubkey());
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    let mut a = env.params();
    a.penalty_bps = 1_001;
    let ix = env.ix_set_params(a, &admin.pubkey());
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    // non-admin rejected
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_params(env.params(), &g.pubkey());
    env.fails(&[ix], &g, &[], "Unauthorized");
}

#[test]
fn outside_deposits_gated_until_enabled() {
    let mut env = Env::new();
    env.initialize();
    let lp = env.user(100);
    let ix = env.ix_deposit(&lp.pubkey(), 0, 10 * SOL);
    env.fails(&[ix], &lp, &[], "OutsideLpDisabled");
    // admin (treasury) can deposit during beta-0
    let admin = env.admin.insecure_clone();
    let ix = env.ix_deposit(&admin.pubkey(), 1, 10 * SOL);
    env.ok(&[ix], &admin, &[]);
    env.open_outside_lp();
    let ix = env.ix_deposit(&lp.pubkey(), 0, 10 * SOL);
    env.ok(&[ix], &lp, &[]);
    let pos: vouch::LenderPosition = env.account(&lender_pda(0, &lp.pubkey()));
    assert_eq!(pos.shares, 10 * SOL as u128);
    env.assert_vault_invariant();
}

#[test]
fn deposit_withdraw_instant_roundtrip() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let lp = env.user(100);
    let ix = env.ix_deposit(&lp.pubkey(), 0, 40 * SOL);
    env.ok(&[ix], &lp, &[]);
    let before = env.lamports(&lp.pubkey());
    let ix = env.ix_withdraw_senior(&lp.pubkey(), 40 * SOL as u128);
    env.ok(&[ix], &lp, &[]);
    let after = env.lamports(&lp.pubkey());
    assert_eq!(after - before, 40 * SOL - 5_000);
    // dead shares remain, never withdrawable
    let p = env.pool();
    assert_eq!(p.tranches[0].shares, DEAD_SHARES_LAMPORTS as u128);
    env.assert_vault_invariant();
}

#[test]
fn withdraw_more_than_owned_fails() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let lp = env.user(100);
    let ix = env.ix_deposit(&lp.pubkey(), 0, SOL);
    env.ok(&[ix], &lp, &[]);
    let ix = env.ix_withdraw_senior(&lp.pubkey(), SOL as u128 + 1);
    env.fails(&[ix], &lp, &[], "InsufficientShares");
    // another wallet cannot use lp's position (seeds bind owner)
    let thief = env.user(1);
    let mut ix = env.ix_withdraw_senior(&lp.pubkey(), 1);
    ix.accounts[0].pubkey = thief.pubkey();
    assert!(env.send(&[ix], &thief, &[]).is_err());
}

#[test]
fn pause_scopes_and_expiry() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let lp = env.user(100);
    let ix = env.ix_deposit(&lp.pubkey(), 0, 5 * SOL);
    env.ok(&[ix], &lp, &[]);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LP_DEPOSIT | PAUSE_LP_WITHDRAW, 0, false);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_deposit(&lp.pubkey(), 0, SOL);
    env.fails(&[ix], &lp, &[], "Paused");
    let ix = env.ix_withdraw_senior(&lp.pubkey(), SOL as u128);
    env.fails(&[ix], &lp, &[], "Paused");
    // guardian cannot renew LP_WITHDRAW
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LP_WITHDRAW, 0, false);
    env.fails(&[ix], &g, &[], "BadPause");
    // auto-expires after 24 h
    env.warp(LP_PAUSE_MAX_S + 1);
    let ix = env.ix_withdraw_senior(&lp.pubkey(), SOL as u128);
    env.ok(&[ix], &lp, &[]);
    // stranger cannot pause
    let s = env.user(1);
    let ix = env.ix_set_pause(&s.pubkey(), PAUSE_BORROW, 0, false);
    env.fails(&[ix], &s, &[], "Unauthorized");
}

#[test]
fn fifo_queue_pays_in_order() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let a = env.user(100);
    let b = env.user(100);
    for k in [&a, &b] {
        let ix = env.ix_deposit(&k.pubkey(), 0, 10 * SOL);
        env.ok(&[ix], k, &[]);
    }
    // drain idle by simulating outstanding loans: move idle to a fake borrower
    // via direct state edit is not possible; instead pause-free path: queue when free is short
    // Make liquidity short by having `a` request more than free after b withdraws.
    let ix = env.ix_withdraw_senior(&b.pubkey(), 10 * SOL as u128);
    env.ok(&[ix], &b, &[]);
    // Force queue: lower idle by withdrawing via queue path requires free < value.
    // Use a pool edit to emulate 9 SOL lent out.
    let mut acc = env.svm.get_account(&pool_pda()).unwrap();
    let mut p: vouch::Pool = env.pool();
    p.idle_lamports -= 9 * SOL;
    p.total_principal += 9 * SOL as u128;
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&p, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    let vault = vault_pda();
    let mut v = env.svm.get_account(&vault).unwrap();
    v.lamports -= 9 * SOL;
    env.set(vault, v);
    env.set(pool_pda(), acc);

    let ix = env.ix_withdraw_senior(&a.pubkey(), 6 * SOL as u128);
    env.ok(&[ix], &a, &[]);
    let ix = env.ix_withdraw_senior(&a.pubkey(), 4 * SOL as u128);
    env.ok(&[ix], &a, &[]);
    let p = env.pool();
    assert_eq!(p.queue.tail_seq, 2);
    assert_eq!(p.queue.queued_shares, 10 * SOL as u128);
    // out-of-order processing rejected
    let ix = env.ix_process(&[(1, a.pubkey())], 5);
    env.fails(&[ix], &a, &[], "QueueOrder");
    // "repayment" returns 9 SOL, then the queue is paid in order
    let mut v = env.svm.get_account(&vault).unwrap();
    v.lamports += 9 * SOL;
    env.set(vault, v);
    let mut acc = env.svm.get_account(&pool_pda()).unwrap();
    let mut p: vouch::Pool = env.pool();
    p.idle_lamports += 9 * SOL;
    p.total_principal -= 9 * SOL as u128;
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&p, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(pool_pda(), acc);
    let before = env.lamports(&a.pubkey());
    let payer = env.user(1);
    // same owner twice in one tx (duplicate accounts must stay balanced)
    let ix = env.ix_process(&[(0, a.pubkey()), (1, a.pubkey())], 5);
    env.ok(&[ix], &payer, &[]);
    let p = env.pool();
    assert_eq!(p.queue.head_seq, 2);
    assert_eq!(p.queue.queued_shares, 0);
    assert!(env.lamports(&a.pubkey()) >= before + 10 * SOL);
    assert!(!env.exists(&wreq_pda(0)));
    env.assert_vault_invariant();
}

#[test]
fn junior_cooldown_and_min_value() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let j = env.user(100);
    let ix = env.ix_deposit(&j.pubkey(), 1, 20 * SOL);
    env.ok(&[ix], &j, &[]);
    let ix = env.ix_request_junior(&j.pubkey(), 20 * SOL as u128);
    env.ok(&[ix], &j, &[]);
    let ix = env.ix_complete_junior(&j.pubkey());
    env.fails(&[ix], &j, &[], "Cooldown");
    // cancel and re-request works
    let ix = env.ix_cancel_junior(&j.pubkey());
    env.ok(&[ix], &j, &[]);
    let ix = env.ix_request_junior(&j.pubkey(), 20 * SOL as u128);
    env.ok(&[ix], &j, &[]);
    env.warp(JUNIOR_COOLDOWN_S + 1);
    // complete_junior_withdraw is never paused
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_ALL, 0, false);
    env.ok(&[ix], &g, &[]);
    let before = env.lamports(&j.pubkey());
    let ix = env.ix_complete_junior(&j.pubkey());
    env.ok(&[ix], &j, &[]);
    assert!(env.lamports(&j.pubkey()) > before + 19 * SOL);
    env.assert_vault_invariant();
}

/// InternalReview H-3: pre-funding the next WithdrawRequest PDA (a plain lamport
/// transfer) must not block the FIFO queue.
#[test]
fn h3_prefunded_withdraw_request_pda_does_not_block_the_queue() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let a = env.user(100);
    let ix = env.ix_deposit(&a.pubkey(), 0, 10 * SOL);
    env.ok(&[ix], &a, &[]);
    // emulate 9 SOL lent out so a 6 SOL withdrawal must queue
    let mut acc = env.svm.get_account(&pool_pda()).unwrap();
    let mut p: vouch::Pool = env.pool();
    p.idle_lamports -= 9 * SOL;
    p.total_principal += 9 * SOL as u128;
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&p, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(pool_pda(), acc);
    let vault = vault_pda();
    let mut v = env.svm.get_account(&vault).unwrap();
    v.lamports -= 9 * SOL;
    env.set(vault, v);
    // attacker: system transfer of rent to the next two request PDAs
    let griefer = env.user(1);
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let ixs: Vec<_> = (0..2)
        .map(|s| anchor_lang::solana_program::system_instruction::transfer(&griefer.pubkey(), &wreq_pda(s), rent))
        .collect();
    env.ok(&ixs, &griefer, &[]);
    let ix = env.ix_withdraw_senior(&a.pubkey(), 6 * SOL as u128);
    env.ok(&[ix], &a, &[]);
    let ix = env.ix_withdraw_senior(&a.pubkey(), 2 * SOL as u128);
    env.ok(&[ix], &a, &[]);
    let p = env.pool();
    assert_eq!(p.queue.tail_seq, 2);
    let r: vouch::WithdrawRequest = env.account(&wreq_pda(0));
    assert_eq!(r.owner, a.pubkey());
    env.assert_vault_invariant();
}
