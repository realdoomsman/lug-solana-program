//! Malicious CPI targets and account substitution (README gap 15, SPEC §6.11).
//!
//! Fake on-chain programs live in tests/fake_programs/ (their own crates, outside the
//! Anchor workspace); scripts/build-test-fixtures.sh builds them into gitignored
//! fixtures/fake_*.so.
//! - a) a fake pump AMM with sell_v2's account interface: pays nothing, re-enters
//!   VOUCH, or drains the signer it is handed. Substituted for `amm_program` it is
//!   refused by address; installed *at* the real pump address (a compromised pump)
//!   every sale still fails and nothing moves.
//! - b) a fake token program substituted for every token-program slot.
//! - c) account-substitution sweeps over every slot of liquidate, execute_protection
//!   and bid_auction (random key, same-owner lookalike, fake-owned copy).
//! - d) the runtime refuses A→B→A reentrancy through a CPI target.
//!
//! Run with `-- --nocapture` to print the sweep tables.
mod adv;
mod common;
use adv::*;
use anchor_lang::prelude::AccountMeta;
use anchor_lang::solana_program::instruction::Instruction;
use anchor_lang::{solana_program::system_program, InstructionData, ToAccountMetas};
use common::*;
use solana_signer::Signer;
use std::collections::HashMap;
use vouch::constants::*;
use vouch::pump::ata;

type Kp = solana_keypair::Keypair;
type Pk = anchor_lang::prelude::Pubkey;

const FAKE_AMM_NOPAY: Pk = Pk::new_from_array([0xf1; 32]);
const FAKE_AMM_REENTER_REPAY: Pk = Pk::new_from_array([0xf2; 32]);
const FAKE_AMM_REENTER_LIQUIDATE: Pk = Pk::new_from_array([0xf3; 32]);
const FAKE_AMM_DRAIN: Pk = Pk::new_from_array([0xf4; 32]);
const FAKE_AMM_DRAIN_NOCLOSE: Pk = Pk::new_from_array([0xf6; 32]);
const FAKE_TOKEN: Pk = Pk::new_from_array([0xf5; 32]);

const FAKE_AMMS: [(&str, Pk, &str); 5] = [
    ("nopay", FAKE_AMM_NOPAY, "fake_amm_nopay.so"),
    ("reenter_repay", FAKE_AMM_REENTER_REPAY, "fake_amm_reenter_repay.so"),
    ("reenter_liquidate", FAKE_AMM_REENTER_LIQUIDATE, "fake_amm_reenter_liquidate.so"),
    ("drain", FAKE_AMM_DRAIN, "fake_amm_drain.so"),
    ("drain_noclose", FAKE_AMM_DRAIN_NOCLOSE, "fake_amm_drain_noclose.so"),
];
const MAX_FEE: u64 = 20_000;

fn deploy_fakes(env: &mut Env) {
    for (_, id, so) in FAKE_AMMS {
        env.svm.add_program(id, &fixture_so(so)).unwrap();
    }
    env.svm.add_program(FAKE_TOKEN, &fixture_so("fake_token.so")).unwrap();
    env.next_slot();
}

/// 2 SOL loan against ~10 SOL of collateral (LTV ≈ 20%).
fn open(env: &mut Env, fx: &Fx) -> (Kp, Pk) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
    // 5 SOL of collateral: two of these stay inside the market's Flex collateral bound
    // (k·f_a·R/LTV0 ≈ 11.5 SOL at the k ceiling 0.8)
    let b = env.user(10);
    let c = env.tokens_for_value(fx, 5 * SOL);
    env.fund_tokens(fx, &b, c);
    let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0))
}

fn flag(env: &mut Env, fx: &Fx, loan: &Pk) {
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(fx, loan);
    env.ok(&[ix], &k, &[]);
}

/// Two loans; the pool crashes 70% and keepers crank densely (confirmation ring),
/// loan 1 is flagged HARD and liquidatable in the current slot.
struct Hard {
    env: Env,
    fx: Fx,
    b: Kp,
    loan: Pk,
    b2: Kp,
    loan2: Pk,
}

fn hard_scene() -> Hard {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    deploy_fakes(&mut env);
    let (b, loan) = open(&mut env, &fx);
    let (b2, loan2) = open(&mut env, &fx);
    env.move_price(&fx, 30, 100);
    env.crank_dense(&fx, 130);
    flag(&mut env, &fx, &loan);
    env.next_slot();
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Hard);
    Hard { env, fx, b, loan, b2, loan2 }
}

/// One loan with an armed stop-loss (sell 50%) that a sustained -20% move has fired.
fn sl_scene() -> (Env, Fx, Kp, Pk, Kp, Pk) {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    deploy_fakes(&mut env);
    let (b, loan) = open(&mut env, &fx);
    let (b2, loan2) = open(&mut env, &fx);
    let o = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    // last.p_q64 lives after the ring: 8 + 32 + 64*48 + 16
    let off = 8 + 32 + 64 * 48 + 16;
    let p_now = u128::from_le_bytes(o[off..off + 16].try_into().unwrap());
    let mut r = vouch::ProtectionArgs::default();
    r.sl = vouch::PriceRule { armed: true, trigger_q64: p_now - p_now / 20, sell_bps: 5_000, persist_s: 60 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan, r);
    env.ok(&[ix], &b, &[]);
    env.move_price(&fx, 80, 100);
    env.crank_dense(&fx, 130);
    env.next_slot();
    (env, fx, b, loan, b2, loan2)
}

fn amm_slot(ix: &Instruction) -> usize {
    ix.accounts.iter().position(|m| m.pubkey == PUMP_AMM).expect("amm_program slot")
}

/// A sale instruction with its fee payer.
struct SaleIx {
    name: &'static str,
    ix: Instruction,
    payer: Kp,
}

fn sale_ixs_hard(h: &Hard) -> Vec<SaleIx> {
    let k = h.env.keeper.insecure_clone();
    let c = h.env.loan(&h.loan).collateral;
    vec![
        SaleIx { name: "liquidate", ix: h.env.ix_liquidate(&h.fx, &k.pubkey(), &h.loan, &h.b.pubkey()), payer: k },
        SaleIx { name: "repay_with_collateral", ix: h.env.ix_rwc(&h.fx, &h.b2.pubkey(), &h.loan2, c / 4, 1_000), payer: h.b2.insecure_clone() },
    ]
}

fn sale_ixs_sl(env: &Env, fx: &Fx, b: &Kp, loan: &Pk) -> Vec<SaleIx> {
    let k = env.keeper.insecure_clone();
    let c = env.loan(loan).collateral;
    vec![
        SaleIx { name: "execute_protection", ix: env.ix_execute_protection(fx, &k.pubkey(), loan, &b.pubkey(), 2), payer: k },
        SaleIx { name: "repay_with_collateral", ix: env.ix_rwc(fx, &b.pubkey(), loan, c / 4, 1_000), payer: b.insecure_clone() },
    ]
}

/// Every fake AMM, substituted for `amm_program`, is refused before anything runs.
fn check_fake_amm_substitution(env: &mut Env, sales: &[SaleIx]) {
    for s in sales {
        let real = [ix_cu(400_000), s.ix.clone()];
        simulate(env, &real, &s.payer, &[]).unwrap_or_else(|e| panic!("control {} must succeed: {e}", s.name));
        for (variant, id, _) in FAKE_AMMS {
            let mut ix = s.ix.clone();
            let slot = amm_slot(&ix);
            ix.accounts[slot].pubkey = id;
            let mut keys = keys_of(&[ix.clone()]);
            keys.extend(keys_of(&real));
            let before = snap(env, &keys);
            let e = env.send(&[ix_cu(400_000), ix], &s.payer, &[]).expect_err("fake AMM accepted");
            println!("{:<22} fake_amm_{variant:<18} at other address -> {}", s.name, err_label(&e));
            assert!(e.contains("ConstraintAddress") && e.contains("amm_program"), "{}: {e}", s.name);
            assert!(!e.contains("fake_amm"), "the fake never ran");
            before.assert_unchanged(env, &s.payer.pubkey(), MAX_FEE, s.name);
        }
    }
}

/// A compromised pump (the fake installed at the real pump address): every sale
/// still fails and no lamports or tokens move.
fn check_compromised_pump(env: &mut Env, sales: &[SaleIx]) {
    let real_pump = fixture_so("pump_amm.so");
    for (variant, _, so) in FAKE_AMMS {
        deploy(env, PUMP_AMM, &fixture_so(so));
        for s in sales {
            let keys = keys_of(&[s.ix.clone()]);
            let before = snap(env, &keys);
            let e = env.send(&[ix_cu(400_000), s.ix.clone()], &s.payer, &[]).expect_err("sale through a fake pump succeeded");
            let label = err_label(&e);
            println!("{:<22} fake_amm_{variant:<18} AT pump address -> {label}", s.name);
            assert!(e.contains("fake_amm"), "the fake ran: {e}");
            match variant {
                // tokens never left the seller ATA: measured-delta check
                "nopay" => assert_eq!(label, "SellerDirty", "{e}"),
                // VOUCH is not among the sell_v2 accounts, so the fake cannot even name it as
                // a CPI target ("Unknown program", MissingAccount; the runtime looks the callee
                // up in the caller's accounts). Reentrancy proper: runtime_rejects_reentrancy_*.
                "reenter_repay" | "reenter_liquidate" => {
                    assert!(e.contains(&format!("Unknown program {}", vouch::ID)) && label == "MissingAccount", "{e}")
                }
                // the seller's WSOL account was closed under VOUCH: post-sale read refuses it
                "drain" => assert_eq!(label, "BadOwner", "{e}"),
                // tokens stolen, nothing paid: seller base back at pre_base, WSOL delta 0 < min_out
                "drain_noclose" => assert_eq!(label, "Slippage", "{e}"),
                _ => unreachable!(),
            }
            before.assert_unchanged(env, &s.payer.pubkey(), MAX_FEE, s.name);
        }
    }
    deploy(env, PUMP_AMM, &real_pump);
}

#[test]
fn fake_amm_on_liquidate_and_repay_with_collateral() {
    let mut h = hard_scene();
    let sales = sale_ixs_hard(&h);
    check_fake_amm_substitution(&mut h.env, &sales);
    check_compromised_pump(&mut h.env, &sales);
    // the real pump still works from the same state
    for s in &sales {
        h.env.ok(&[ix_cu(400_000), s.ix.clone()], &s.payer, &[]);
        h.env.next_slot();
    }
    h.env.assert_vault_invariant();
    h.env.assert_collateral_invariant(&h.fx, &[h.loan, h.loan2]);
    h.env.assert_seller_clean(&h.fx);
}

#[test]
fn fake_amm_on_execute_protection() {
    let (mut env, fx, b, loan, _b2, loan2) = sl_scene();
    let sales = sale_ixs_sl(&env, &fx, &b, &loan);
    check_fake_amm_substitution(&mut env, &sales);
    check_compromised_pump(&mut env, &sales[..1]);
    env.ok(&[ix_cu(400_000), sales[0].ix.clone()], &sales[0].payer, &[]);
    assert!(!env.loan(&loan).protection.sl.armed);
    env.assert_collateral_invariant(&fx, &[loan, loan2]);
    env.assert_seller_clean(&fx);
}

// ------------------------------------------------------------------ b) fake token program

fn reclaim_ix(env: &Env, fx: &Fx) -> Instruction {
    let market = market_pda(&fx.mint);
    let seller = seller_pda(&market);
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::ReclaimMarket {}.data(),
        vouch::accounts::ReclaimMarket {
            admin: env.admin.pubkey(),
            config: config_pda(),
            pool: pool_pda(),
            treasury: treasury_pda(),
            market,
            oracle: oracle_pda(&market),
            diamond: diamond_pda(&market),
            seller,
            seller_base_ata: ata(&seller, &fx.mint, &fx.mint_owner),
            seller_wsol_ata: ata(&seller, &WSOL, &SPL_TOKEN),
            seller_uva: amm_uva(&seller),
            amm_event_authority: fx.event_auth,
            amm_program: PUMP_AMM,
            base_token_program: fx.mint_owner,
            quote_token_program: SPL_TOKEN,
            system_program: system_program::ID,
            mint: fx.mint,
        }
        .to_account_metas(None),
    )
}

/// Substitute FAKE_TOKEN for every token-program (and ATA-program) slot of `ix`;
/// each attempt must fail on that account and move nothing.
fn check_fake_token(env: &mut Env, name: &str, ix: &Instruction, payer: &Kp, extra: &[&Kp], control: bool) {
    if control {
        simulate(env, &[ix_cu(400_000), ix.clone()], payer, extra).unwrap_or_else(|e| panic!("control {name}: {e}"));
    }
    let slots: Vec<usize> = (0..ix.accounts.len())
        .filter(|&i| [SPL_TOKEN, TOKEN_2022, ATA_PROGRAM].contains(&ix.accounts[i].pubkey))
        .collect();
    assert!(!slots.is_empty(), "{name} takes no token program");
    for i in slots {
        let orig = ix.accounts[i].pubkey;
        let mut bad = ix.clone();
        bad.accounts[i].pubkey = FAKE_TOKEN;
        let before = snap(env, &keys_of(&[ix.clone(), bad.clone()]));
        let e = env.send(&[ix_cu(400_000), bad], payer, extra).expect_err("fake token program accepted");
        let label = err_label(&e);
        println!("{name:<22} slot {i:>2} ({orig}) -> {label}");
        assert!(label == "InvalidProgramId" || label == "ConstraintAddress", "{name} slot {i}: {e}");
        assert!(!e.contains("fake_token"), "the fake token program never ran");
        before.assert_unchanged(env, &payer.pubkey(), MAX_FEE, name);
    }
}

#[test]
fn fake_token_program_rejected_everywhere() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    deploy_fakes(&mut env);
    let (b, loan) = open(&mut env, &fx);
    let k = env.keeper.insecure_clone();
    // open_loan: a new borrower with tokens
    let b3 = env.user(10);
    let c = env.tokens_for_value(&fx, 5 * SOL);
    env.fund_tokens(&fx, &b3, c);
    let ix = env.ix_open(&fx, &b3.pubkey(), &b3.pubkey(), 0, c, SOL, 7);
    check_fake_token(&mut env, "open_loan", &ix, &b3, &[], true);
    // add_collateral / withdraw_collateral
    let extra = env.tokens_for_value(&fx, SOL);
    let bt = ata(&b.pubkey(), &fx.mint, &fx.mint_owner);
    env.set_token_amount(&bt, extra);
    let ix = env.ix_add_collateral(&fx, &b.pubkey(), &loan, extra);
    check_fake_token(&mut env, "add_collateral", &ix, &b, &[], true);
    let ix = env.ix_withdraw_collateral(&fx, &b.pubkey(), &loan, extra / 10);
    check_fake_token(&mut env, "withdraw_collateral", &ix, &b, &[], true);
    // sale paths (base, quote and ATA programs)
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, env.loan(&loan).collateral / 4, 1_000);
    check_fake_token(&mut env, "repay_with_collateral", &ix, &b, &[], true);
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    check_fake_token(&mut env, "liquidate", &ix, &k, &[], false);
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 2);
    check_fake_token(&mut env, "execute_protection", &ix, &k, &[], false);
    // bid_auction: account validation runs before the auction-state check
    let bidder = env.user(100);
    token_account(&mut env, &bidder, &bidder.pubkey(), &fx.mint, &fx.mint_owner);
    let ix = env.ix_bid(&fx, &bidder.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    check_fake_token(&mut env, "bid_auction", &ix, &bidder, &[], false);
    // reclaim_market (base + quote programs)
    let admin = env.admin.insecure_clone();
    let ix = reclaim_ix(&env, &fx);
    check_fake_token(&mut env, "reclaim_market", &ix, &admin, &[], false);
    // close_loan after a full repay
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let ix = env.ix_close(&fx, &b.pubkey(), &loan, &b.pubkey());
    check_fake_token(&mut env, "close_loan", &ix, &b, &[], true);
    env.ok(&[ix], &b, &[]);
}

// ------------------------------------------------------------------ c) substitution sweeps

/// Flattened account names of an instruction, from the IDL of the built program.
fn idl_slots(ix_name: &str) -> Vec<String> {
    let p = concat!(env!("CARGO_TARGET_TMPDIR"), "/../idl/vouch.json");
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).expect("target/idl/vouch.json (anchor build)")).unwrap();
    let ix = j["instructions"].as_array().unwrap().iter().find(|i| i["name"] == ix_name).unwrap();
    fn flat(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
        for a in v.as_array().unwrap() {
            let n = a["name"].as_str().unwrap();
            if a.get("accounts").is_some() {
                flat(&a["accounts"], &format!("{prefix}{n}."), out);
            } else {
                out.push(format!("{prefix}{n}"));
            }
        }
    }
    let mut out = Vec::new();
    flat(&ix["accounts"], "", &mut out);
    out
}

struct Alt {
    key: Pk,
    signer: Option<Kp>,
    what: String,
}

fn alt(key: Pk, what: &str) -> Alt {
    Alt { key, signer: None, what: what.into() }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sub {
    Random,
    Lookalike,
    FakeCopy,
}
const SUBS: [Sub; 3] = [Sub::Random, Sub::Lookalike, Sub::FakeCopy];

struct Row {
    idx: usize,
    name: String,
    lookalike: String,
    results: Vec<String>,
}

/// Same-owner lookalikes for every account a sale or bid instruction on loan 1
/// (borrower `b`) can carry: loan 2 / borrower 2 for the loan side, a cloned second
/// market, and other real accounts with the same owner for the rest.
#[allow(clippy::too_many_arguments)]
fn lookalikes(env: &mut Env, fx: &Fx, b: &Pk, loan: &Pk, b2: &Kp, loan2: &Pk, bidder: Option<&Pk>) -> HashMap<Pk, Alt> {
    let market = market_pda(&fx.mint);
    let seller = seller_pda(&market);
    let (mint2, market2, oracle2) = clone_market(env, fx);
    let k = env.keeper.insecure_clone();
    let keeper_wsol = token_account(env, &k, &k.pubkey(), &WSOL, &SPL_TOKEN);
    let keeper_uva = init_amm_uva(env, fx, &k.pubkey());
    let other_buyback: Pk = "GAFuhgcd328SkkBYHpfadzmef9hTGAFRCi9QoCnsZQug".parse().unwrap();
    assert_ne!(other_buyback, fx.buyback);
    let curve_event_auth = Pk::find_program_address(&[b"__event_authority"], &PUMP).0;
    // Flex and Diamond loans both escrow in ATA(loan, mint, mint_owner)
    let (v1, v2) = (ata(loan, &fx.mint, &fx.mint_owner), ata(loan2, &fx.mint, &fx.mint_owner));
    let mut m = HashMap::new();
    m.insert(k.pubkey(), Alt { key: env.admin.pubkey(), signer: Some(env.admin.insecure_clone()), what: "admin (not a keeper)".into() });
    m.insert(config_pda(), alt(pool_pda(), "Pool account (vouch)"));
    m.insert(pool_pda(), alt(config_pda(), "Config account (vouch)"));
    m.insert(vault_pda(), alt(insurance_pda(), "insurance PDA (system)"));
    m.insert(insurance_pda(), alt(treasury_pda(), "treasury PDA (system)"));
    m.insert(treasury_pda(), alt(vault_pda(), "pool vault PDA (system)"));
    m.insert(backing_pda(&fx.mint), alt(backing_pda(&mint2), "market 2's Backing PDA"));
    m.insert(market, alt(market2, "market 2 (vouch, valid seeds)"));
    m.insert(oracle_pda(&market), alt(oracle2, "market 2's oracle (vouch)"));
    m.insert(fx.pool, alt(AMM_GLOBAL_CONFIG, "AMM GlobalConfig (pump-owned)"));
    m.insert(fx.base_vault, alt(ata(&seller, &fx.mint, &fx.mint_owner), "seller base ATA (same mint)"));
    m.insert(fx.quote_vault, alt(ata(&seller, &WSOL, &SPL_TOKEN), "seller WSOL ATA (same mint)"));
    m.insert(fx.mint, alt(fx.lp_mint, "LP mint (Token-2022 mint)"));
    m.insert(AMM_GLOBAL_CONFIG, alt(fx.pool, "pump pool (pump-owned)"));
    m.insert(AMM_FEE_CONFIG, alt(AMM_GLOBAL_CONFIG, "AMM GlobalConfig (pump-owned)"));
    m.insert(seller, alt(b2.pubkey(), "borrower 2 wallet (system)"));
    m.insert(ata(&seller, &fx.mint, &fx.mint_owner), alt(v2, "loan 2 vault (same mint)"));
    m.insert(ata(&seller, &WSOL, &SPL_TOKEN), alt(keeper_wsol, "keeper WSOL ATA"));
    m.insert(amm_uva(&seller), alt(keeper_uva, "keeper's AMM UVA (pump-owned)"));
    m.insert(fx.buyback, alt(other_buyback, "another listed buyback WSOL acct"));
    m.insert(fx.event_auth, alt(curve_event_auth, "pump curve event authority"));
    m.insert(PUMP_AMM, alt(ATA_PROGRAM, "ATA program (executable)"));
    m.insert(fx.mint_owner, alt(SPL_TOKEN, "SPL Token (other token program)"));
    m.insert(SPL_TOKEN, alt(TOKEN_2022, "Token-2022"));
    m.insert(WSOL, alt(fx.mint, "collateral mint"));
    m.insert(ATA_PROGRAM, alt(SPL_TOKEN, "SPL Token program"));
    m.insert(system_program::ID, alt(anchor_lang::solana_program::bpf_loader_upgradeable::ID, "BPF upgradeable loader"));
    m.insert(fx.lp_mint, alt(fx.mint, "collateral mint (Token-2022)"));
    m.insert(*loan, alt(*loan2, "loan 2 (same market)"));
    m.insert(v1, alt(v2, "loan 2 vault (same mint)"));
    m.insert(diamond_pda(&market), alt(market, "the Market account (vouch, wrong type)"));
    m.insert(diamond_book_pda(), alt(pool_pda(), "Pool account (vouch)"));
    m.insert(*b, alt(b2.pubkey(), "borrower 2 wallet"));
    m.insert(ata(b, &fx.mint, &fx.mint_owner), alt(ata(&b2.pubkey(), &fx.mint, &fx.mint_owner), "borrower 2 token acct (same mint)"));
    m.insert(borrower_pda(b), alt(borrower_pda(&b2.pubkey()), "borrower 2 stats (vouch)"));
    if let Some(bidder) = bidder {
        let bidder2 = env.user(100);
        let t2 = token_account(env, &bidder2, &bidder2.pubkey(), &fx.mint, &fx.mint_owner);
        m.insert(*bidder, Alt { key: bidder2.pubkey(), signer: Some(bidder2), what: "another funded wallet (signs)".into() });
        m.insert(ata(bidder, &fx.mint, &fx.mint_owner), alt(t2, "bidder 2 token acct (same mint)"));
    }
    m
}

/// For every account slot of `ix`: random key, same-owner lookalike, fake-owned copy.
/// Each substituted tx is simulated (state never changes). Returns the table rows.
fn sweep(env: &mut Env, ix_name: &str, ix: &Instruction, payer: &Kp, look: &HashMap<Pk, Alt>) -> Vec<Row> {
    let names = idl_slots(ix_name);
    assert_eq!(names.len(), ix.accounts.len(), "{ix_name}: IDL and builder disagree");
    simulate(env, &[ix_cu(600_000), ix.clone()], payer, &[]).unwrap_or_else(|e| panic!("control {ix_name} must succeed: {e}"));
    let mut rows = Vec::new();
    for i in 0..ix.accounts.len() {
        let orig = ix.accounts[i].clone();
        let mut row = Row { idx: i, name: names[i].clone(), lookalike: String::new(), results: vec![] };
        for sub in SUBS {
            let fresh = Kp::new();
            let (key, signer): (Pk, Option<Kp>) = match sub {
                Sub::Random => (fresh.pubkey(), orig.is_signer.then_some(fresh)),
                Sub::Lookalike => match look.get(&orig.pubkey) {
                    Some(a) => {
                        row.lookalike = a.what.clone();
                        let s = a.signer.as_ref().map(|k| k.insecure_clone());
                        (a.key, if orig.is_signer { s } else { None })
                    }
                    _ => {
                        row.results.push("n/a".into());
                        continue;
                    }
                },
                Sub::FakeCopy => {
                    let exe = env.svm.get_account(&orig.pubkey).map(|a| a.executable).unwrap_or(false);
                    if exe {
                        (FAKE_TOKEN, None)
                    } else {
                        let k = owned_copy(env, &orig.pubkey, &FAKE_AMM_NOPAY, fresh.pubkey());
                        (k, orig.is_signer.then_some(fresh))
                    }
                }
            };
            let mut bad = ix.clone();
            bad.accounts[i] = AccountMeta { pubkey: key, ..orig.clone() };
            let extra: Vec<&Kp> = signer.iter().collect();
            let r = simulate(env, &[ix_cu(600_000), bad], payer, &extra);
            row.results.push(match r {
                Ok(_) => "ACCEPTED".into(),
                Err(e) => err_label(&e),
            });
        }
        rows.push(row);
    }
    println!("\n### {ix_name}: account substitution sweep ({} slots)", rows.len());
    println!("| # | slot | random key | same-owner lookalike | fake-owned copy | lookalike used |");
    println!("|---|---|---|---|---|---|");
    for r in &rows {
        println!("| {} | {} | {} | {} | {} | {} |", r.idx, r.name, r.results[0], r.results[1], r.results[2], r.lookalike);
    }
    rows
}

/// Assert every substitution was rejected, except the listed semantics-preserving ones.
fn assert_rejected(ix_name: &str, rows: &[Row], allowed: &[(&str, Sub)]) {
    let mut accepted = vec![];
    for r in rows {
        for (j, sub) in SUBS.iter().enumerate() {
            if r.results[j] == "ACCEPTED" {
                accepted.push((r.name.clone(), *sub));
            }
        }
    }
    let unexpected: Vec<_> = accepted.iter().filter(|(n, s)| !allowed.contains(&(n.as_str(), *s))).collect();
    assert!(unexpected.is_empty(), "{ix_name}: substitutions NOT rejected: {unexpected:?}");
    for a in allowed {
        assert!(accepted.iter().any(|(n, s)| n == a.0 && *s == a.1), "{ix_name}: expected {a:?} to be accepted (semantics-preserving)");
    }
}

#[test]
fn sweep_liquidate_every_slot() {
    let Hard { mut env, fx, b, loan, b2, loan2 } = hard_scene();
    let look = lookalikes(&mut env, &fx, &b.pubkey(), &loan, &b2, &loan2, None);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let rows = sweep(&mut env, "liquidate", &ix, &k, &look);
    // another of GlobalConfig's listed buyback recipients is equally valid for pump
    assert_rejected("liquidate", &rows, &[("sale.buyback_recipient_ata", Sub::Lookalike)]);
    // the unmodified instruction still liquidates
    env.ok(&[ix_cu(600_000), ix], &k, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
}

#[test]
fn sweep_execute_protection_every_slot() {
    let (mut env, fx, b, loan, b2, loan2) = sl_scene();
    let look = lookalikes(&mut env, &fx, &b.pubkey(), &loan, &b2, &loan2, None);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 2);
    let rows = sweep(&mut env, "execute_protection", &ix, &k, &look);
    assert_rejected("execute_protection", &rows, &[("sale.buyback_recipient_ata", Sub::Lookalike)]);
    env.ok(&[ix_cu(600_000), ix], &k, &[]);
}

#[test]
fn sweep_bid_auction_every_slot() {
    let Hard { mut env, fx, b, loan, b2, loan2 } = hard_scene();
    env.warp(AUCTION_AFTER_S + 1);
    // C-1: the auction starts only once the slow anchor (clamped TWAP30) agrees
    env.crank_for(&fx, 3 * 3600);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let anyone = env.user(1);
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    env.warp(AUCTION_TAIL_S / 2);
    let bidder = env.user(100);
    token_account(&mut env, &bidder, &bidder.pubkey(), &fx.mint, &fx.mint_owner);
    let look = lookalikes(&mut env, &fx, &b.pubkey(), &loan, &b2, &loan2, Some(&bidder.pubkey()));
    let ix = env.ix_bid(&fx, &bidder.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    let rows = sweep(&mut env, "bid_auction", &ix, &bidder, &look);
    assert_rejected("bid_auction", &rows, &[]);
    env.ok(&[ix], &bidder, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
}

/// Two defaulted Diamond loans (borrowers `b`, `b2`) on an L1 market with Diamond on.
fn diamond_scene() -> (Env, Fx, Kp, Pk, Kp, Pk) {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.enable_diamond(&fx);
    env.crank_for(&fx, 120);
    env.next_slot();
    // 1.5 SOL loans: a slice, or an auction fill at the half-decayed price, of debt × (1 + π)
    // fits one Diamond share of the sale window (k ceiling 0.8)
    let (b, d) = env.open_diamond(&fx, 15 * SOL / 2, 3 * SOL / 2, 1);
    env.crank_for(&fx, 3_600);
    env.next_slot();
    let (b2, d2) = env.open_diamond(&fx, 15 * SOL / 2, 3 * SOL / 2, 1);
    env.warp(env.dloan(&d2).term_end + DIAMOND_GRACE_S - env.now + 1);
    let anyone = env.user(1);
    for l in [d, d2] {
        let ix = env.ix_mark_default(&l);
        env.ok(&[ix], &anyone, &[]);
    }
    env.crank_for(&fx, 35 * 60);
    // the keeper's cadence: three fresh confirmation samples before a sale (R6-M1)
    env.keeper_samples(&fx);
    (env, fx, b, d, b2, d2)
}

/// T-7 / D4-I5: every account slot of `sell_diamond_slice`, substituted three ways.
#[test]
fn sweep_sell_diamond_slice_every_slot() {
    let (mut env, fx, b, d, b2, d2) = diamond_scene();
    let look = lookalikes(&mut env, &fx, &b.pubkey(), &d, &b2, &d2, None);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_sell_slice(&fx, &k.pubkey(), &d, &b.pubkey());
    let rows = sweep(&mut env, "sell_diamond_slice", &ix, &k, &look);
    assert_rejected("sell_diamond_slice", &rows, &[("sale.buyback_recipient_ata", Sub::Lookalike)]);
    env.ok(&[ix_cu(600_000), ix], &k, &[]);
    assert_eq!(env.dloan(&d).status, vouch::DiamondStatus::Repaid);
}

/// T-7 / D4-I5: every account slot of `bid_diamond_auction`, substituted three ways.
#[test]
fn sweep_bid_diamond_auction_every_slot() {
    let (mut env, fx, b, d, b2, d2) = diamond_scene();
    // no slice ran: the sale is stalled, so the keeperless auction may open at 12 h
    env.crank_for(&fx, DIAMOND_AUCTION_AFTER_S);
    env.next_slot();
    let anyone = env.user(1);
    let ix = env.ix_start_diamond_auction(&fx, &d);
    env.ok(&[ix], &anyone, &[]);
    env.warp(AUCTION_TAIL_S / 2);
    let bidder = env.user(100);
    token_account(&mut env, &bidder, &bidder.pubkey(), &fx.mint, &fx.mint_owner);
    let look = lookalikes(&mut env, &fx, &b.pubkey(), &d, &b2, &d2, Some(&bidder.pubkey()));
    let ix = env.ix_bid_diamond(&fx, &bidder.pubkey(), &d, &b.pubkey(), u64::MAX, 50 * SOL);
    let rows = sweep(&mut env, "bid_diamond_auction", &ix, &bidder, &look);
    assert_rejected("bid_diamond_auction", &rows, &[]);
    env.ok(&[ix], &bidder, &[]);
    assert_eq!(env.dloan(&d).status, vouch::DiamondStatus::Repaid);
}

// ------------------------------------------------------------------ d) reentrancy

/// The runtime refuses A→B→A with `InstructionError::ReentrancyNotAllowed` ("Cross-program
/// invocation reentrancy not allowed for this instruction"). It is raised when the callee
/// is pushed on the invoke stack: a program already on the stack may be invoked again only
/// by itself (direct self-recursion), so A never runs a second time.
///
/// 1. B → A (no reentrancy): a fake program CPIs VOUCH, which runs at depth 2.
/// 2. VOUCH → fake-at-pump-address → VOUCH: refused even earlier. VOUCH is not among the
///    sell_v2 accounts it hands the pump, and the runtime resolves a CPI callee among the
///    caller's accounts: "Unknown program", MissingAccount.
/// 3. A → B → A with every account present: the fake at the pump address, called at the
///    top level with the liquidate accounts, CPIs vouch::liquidate; VOUCH's sell_v2 CPI back
///    into the pump address is refused with ReentrancyNotAllowed.
#[test]
fn runtime_rejects_reentrancy_through_cpi_target() {
    let Hard { mut env, fx, b, loan, b2, loan2 } = hard_scene();
    let k = env.keeper.insecure_clone();
    let vouch_depth = |d: u8| format!("Program {} invoke [{d}]", vouch::ID);

    // 1. B → A: the fake (own address) CPIs vouch::repay with the Repay accounts it got
    let repay = env.ix_repay(&fx, &b2.pubkey(), &loan2, &b2.pubkey(), SOL);
    let mut metas = repay.accounts.clone();
    metas.push(AccountMeta::new_readonly(vouch::ID, false));
    let direct = Instruction { program_id: FAKE_AMM_REENTER_REPAY, accounts: metas, data: vec![] };
    let debt0 = env.loan(&loan2).principal;
    let m = env.send(&[direct], &b2, &[]).unwrap_or_else(|e| panic!("fake → vouch CPI (no reentrancy) should run: {e}"));
    assert!(m.logs.iter().any(|l| l.contains(&vouch_depth(2))), "{:?}", m.logs);
    assert!(env.loan(&loan2).principal < debt0, "VOUCH ran at depth 2 and booked the repay");

    // 2. VOUCH → fake(pump address) → VOUCH
    deploy(&mut env, PUMP_AMM, &fixture_so("fake_amm_reenter_liquidate.so"));
    let liq = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let before = snap(&env, &keys_of(&[liq.clone()]));
    let e = env.send(&[ix_cu(400_000), liq.clone()], &k, &[]).unwrap_err();
    println!("vouch → fake → vouch: {} / {}", err_label(&e), e.lines().find(|l| l.contains("Unknown program")).unwrap_or(""));
    assert!(e.contains("fake_amm reenter: CPI vouch::liquidate"), "{e}");
    assert!(e.contains(&format!("Unknown program {}", vouch::ID)) && err_label(&e) == "MissingAccount", "{e}");
    assert!(!e.contains(&vouch_depth(3)));
    before.assert_unchanged(&env, &k.pubkey(), MAX_FEE, "vouch → fake → vouch");

    // 3. fake(pump address) → VOUCH → fake(pump address)
    let mut metas = liq.accounts.clone();
    metas.push(AccountMeta::new_readonly(vouch::ID, false));
    let top = Instruction { program_id: PUMP_AMM, accounts: metas, data: vec![] };
    let e = env.send(&[ix_cu(400_000), top], &k, &[]).unwrap_err();
    println!("pump → vouch → pump: {}", e.lines().next().unwrap());
    assert!(e.contains(&vouch_depth(2)) && e.contains("Instruction: Liquidate"), "VOUCH ran at depth 2: {e}");
    assert!(e.contains("ReentrancyNotAllowed"), "{e}");
    assert!(!e.contains(&format!("Program {PUMP_AMM} invoke [3]")), "the pump never ran re-entered");
    before.assert_unchanged(&env, &k.pubkey(), MAX_FEE, "pump → vouch → pump");

    // the real pump liquidates from the same state
    deploy(&mut env, PUMP_AMM, &fixture_so("pump_amm.so"));
    env.ok(&[ix_cu(400_000), liq], &k, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
}
