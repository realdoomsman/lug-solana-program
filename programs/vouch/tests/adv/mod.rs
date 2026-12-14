//! Helpers shared by the adversarial test files (test_malicious_cpi.rs, test_upgrade.rs):
//! locally built fixtures (scripts/build-test-fixtures.sh), balance snapshots and
//! simulation with logs.
#![allow(dead_code)]
use crate::common::*;
use anchor_lang::prelude::{AccountMeta, Pubkey};
use anchor_lang::solana_program::instruction::Instruction;
use solana_account::Account;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;
use vouch::constants::*;
use vouch::pump::ata;

/// Read a gitignored fixture built by scripts/build-test-fixtures.sh.
pub fn fixture_so(name: &str) -> Vec<u8> {
    let p = fixtures_dir().join(name);
    std::fs::read(&p).unwrap_or_else(|_| panic!("missing {}: run scripts/build-test-fixtures.sh (in WSL)", p.display()))
}

/// Deploy `so` at `id` (upgradeable loader) and step a slot so it is visible.
pub fn deploy(env: &mut Env, id: Pubkey, so: &[u8]) {
    env.svm.add_program(id, so).unwrap();
    env.next_slot();
}

/// Lamports, owner and data of every listed account.
pub struct Snap(Vec<(Pubkey, Option<(u64, Pubkey, Vec<u8>)>)>);

pub fn snap(env: &Env, keys: &[Pubkey]) -> Snap {
    let mut ks = keys.to_vec();
    ks.sort();
    ks.dedup();
    Snap(ks.into_iter().map(|k| (k, env.svm.get_account(&k).map(|a| (a.lamports, a.owner, a.data)))).collect())
}

impl Snap {
    /// Nothing moved: every account is byte-identical, except that the fee payer may
    /// have paid at most `max_fee` lamports.
    pub fn assert_unchanged(&self, env: &Env, payer: &Pubkey, max_fee: u64, what: &str) {
        for (k, before) in &self.0 {
            let after = env.svm.get_account(k).map(|a| (a.lamports, a.owner, a.data));
            if k == payer {
                let (b, a) = (before.as_ref().unwrap(), after.as_ref().unwrap());
                assert!(a.0 <= b.0 && b.0 - a.0 <= max_fee, "{what}: fee payer {k} moved {} lamports", b.0 as i128 - a.0 as i128);
                assert_eq!((&b.1, &b.2), (&a.1, &a.2), "{what}: fee payer {k} data changed");
                continue;
            }
            assert!(before == &after, "{what}: account {k} changed");
        }
    }
}

/// Every account an instruction list touches.
pub fn keys_of(ixs: &[Instruction]) -> Vec<Pubkey> {
    ixs.iter().flat_map(|ix| ix.accounts.iter().map(|m| m.pubkey).chain([ix.program_id])).collect()
}

/// Simulate without committing; Err carries the error and the logs (like Env::send).
pub fn simulate(env: &Env, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair]) -> Result<u64, String> {
    let mut signers: Vec<&Keypair> = vec![payer];
    signers.extend_from_slice(extra);
    let bh = env.svm.latest_blockhash();
    let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &bh);
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &signers).map_err(|e| format!("signing: {e:?}"))?;
    match env.svm.simulate_transaction(tx) {
        Ok(r) => Ok(r.meta.compute_units_consumed),
        Err(e) => Err(format!("{:?}\n{}", e.err, e.meta.logs.join("\n"))),
    }
}

/// Short label for a failure: the Anchor error code if any, else the runtime error.
pub fn err_label(e: &str) -> String {
    if let Some(i) = e.find("Error Code: ") {
        let rest = &e[i + 12..];
        return rest.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string();
    }
    let first = e.lines().next().unwrap_or("");
    // TransactionError::InstructionError(i, X) -> X
    match first.rfind(", ") {
        Some(i) => first[i + 2..].trim_end_matches(')').to_string(),
        None => first.to_string(),
    }
}

/// Replace the account at `pubkey` (first match) in `ix`.
pub fn swap(ix: &Instruction, from: &Pubkey, to: &Pubkey) -> Instruction {
    let mut ix = ix.clone();
    let pos = ix.accounts.iter().position(|m| m.pubkey == *from).unwrap_or_else(|| panic!("{from} not in ix"));
    ix.accounts[pos].pubkey = *to;
    ix
}

/// Pump AMM user_volume_accumulator for `user`, created with the real program.
pub fn init_amm_uva(env: &mut Env, fx: &Fx, user: &Pubkey) -> Pubkey {
    let admin = env.admin.insecure_clone();
    let uva = amm_uva(user);
    let ix = Instruction {
        program_id: PUMP_AMM,
        accounts: vec![
            AccountMeta::new(admin.pubkey(), true),
            AccountMeta::new_readonly(*user, false),
            AccountMeta::new(uva, false),
            AccountMeta::new_readonly(anchor_lang::solana_program::system_program::ID, false),
            AccountMeta::new_readonly(fx.event_auth, false),
            AccountMeta::new_readonly(PUMP_AMM, false),
        ],
        data: vec![94, 6, 202, 115, 255, 96, 232, 183],
    };
    env.ok(&[ix], &admin, &[]);
    uva
}

/// A second market lookalike: the same pool listed under a cloned mint, with its own
/// Market and Oracle PDAs (vouch-owned, valid seeds and bumps). Returns (mint2, market2, oracle2).
pub fn clone_market(env: &mut Env, fx: &Fx) -> (Pubkey, Pubkey, Pubkey) {
    let mint2 = Pubkey::new_unique();
    let macc = env.svm.get_account(&fx.mint).unwrap();
    env.set(mint2, macc);
    let (market2, mbump) = Pubkey::find_program_address(&[SEED_MARKET, mint2.as_ref()], &vouch::ID);
    let (oracle2, obump) = Pubkey::find_program_address(&[SEED_ORACLE, market2.as_ref()], &vouch::ID);
    let mut m = env.market(fx);
    m.mint = mint2;
    m.bump = mbump;
    m.oracle_bump = obump;
    let mut acc = env.svm.get_account(&market_pda(&fx.mint)).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&m, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(market2, acc);
    let mut o = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap();
    o.data[8..40].copy_from_slice(market2.as_ref());
    env.set(oracle2, o);
    (mint2, market2, oracle2)
}

/// A token account of `mint` for `owner` (ATA created by the real ATA program).
pub fn token_account(env: &mut Env, payer: &Keypair, owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Pubkey {
    let ix = ix_create_ata(&payer.pubkey(), owner, mint, token_program);
    env.ok(&[ix], payer, &[]);
    ata(owner, mint, token_program)
}

/// Copy of `k` at a fresh address, owned by `owner` (a rent-exempt empty account
/// when `k` does not exist).
pub fn owned_copy(env: &mut Env, k: &Pubkey, owner: &Pubkey, at: Pubkey) -> Pubkey {
    let mut a = env.svm.get_account(k).unwrap_or(Account {
        lamports: env.svm.minimum_balance_for_rent_exemption(0),
        data: vec![],
        owner: *owner,
        executable: false,
        rent_epoch: 0,
    });
    a.owner = *owner;
    a.executable = false;
    env.set(at, a);
    at
}
