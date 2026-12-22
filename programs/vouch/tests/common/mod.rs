//! Shared LiteSVM harness for VOUCH integration tests.
#![allow(dead_code)]
use anchor_lang::{
    prelude::Pubkey,
    solana_program::{instruction::Instruction, system_program},
    AccountDeserialize, InstructionData, ToAccountMetas,
};
use litesvm::{types::TransactionMetadata, LiteSVM};
use solana_account::Account;
use solana_clock::Clock;
use solana_keypair::Keypair;
use solana_message::{Message, VersionedMessage};
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;
use vouch::constants::*;

pub mod diamond;
pub mod market;
#[allow(unused_imports)]
pub use diamond::*;
#[allow(unused_imports)]
pub use market::*;

pub const SOL: u64 = 1_000_000_000;

pub struct Env {
    pub svm: LiteSVM,
    pub admin: Keypair,
    pub guardian: Keypair,
    pub attestor: Keypair,
    pub keeper: Keypair,
    pub now: i64,
    pub slot: u64,
}

pub fn program_so() -> &'static [u8] {
    include_bytes!(concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/vouch.so"))
}

pub fn pda(seeds: &[&[u8]]) -> Pubkey {
    Pubkey::find_program_address(seeds, &vouch::ID).0
}
pub fn config_pda() -> Pubkey {
    pda(&[SEED_CONFIG])
}
pub fn limits_pda() -> Pubkey {
    pda(&[SEED_LIMITS])
}
pub fn pool_pda() -> Pubkey {
    pda(&[SEED_POOL])
}
pub fn vault_pda() -> Pubkey {
    pda(&[SEED_POOL_VAULT, pool_pda().as_ref()])
}
pub fn insurance_pda() -> Pubkey {
    pda(&[SEED_INSURANCE, pool_pda().as_ref()])
}
pub fn treasury_pda() -> Pubkey {
    pda(&[SEED_TREASURY, pool_pda().as_ref()])
}
pub fn lender_pda(tranche: u8, owner: &Pubkey) -> Pubkey {
    pda(&[SEED_LENDER, pool_pda().as_ref(), &[tranche], owner.as_ref()])
}
pub fn wreq_pda(seq: u64) -> Pubkey {
    pda(&[SEED_WREQ, pool_pda().as_ref(), &seq.to_le_bytes()])
}
pub fn junstake_pda(owner: &Pubkey) -> Pubkey {
    pda(&[SEED_JUNSTAKE, pool_pda().as_ref(), owner.as_ref()])
}
pub fn programdata_pda() -> Pubkey {
    Pubkey::find_program_address(&[vouch::ID.as_ref()], &anchor_lang::solana_program::bpf_loader_upgradeable::ID).0
}

impl Env {
    pub fn new() -> Self {
        // pump AMM on mainnet is an sBPF v0 binary: allow deploying it in tests
        let mut fs = LiteSVM::mainnet_feature_set();
        fs.deactivate(&agave_feature_set::disable_sbpf_v0_v1_v2_deployment::id());
        let mut svm = LiteSVM::default()
            .with_feature_set(fs)
            .with_builtins()
            .with_lamports(1_000_000 * SOL)
            .with_sysvars()
            .with_feature_accounts()
            .with_default_programs()
            .with_sigverify(true)
            .with_blockhash_check(true);
        svm.add_program(vouch::ID, program_so()).unwrap();
        // litesvm 0.15 ships but does not load the SPL ATA program (v0 ELF, BPF loader 2)
        let ata_so = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spl_ata.so")).unwrap();
        svm.add_program_with_loader(ATA_PROGRAM, &ata_so, anchor_lang::solana_program::bpf_loader_upgradeable::ID)
            .unwrap();
        // the native (WSOL) mint, as on every cluster
        let mut mint = vec![0u8; 82];
        mint[44] = 9;
        mint[45] = 1;
        svm.set_account(
            WSOL,
            Account { lamports: 1_461_600, data: mint, owner: SPL_TOKEN, executable: false, rent_epoch: 0 },
        )
        .unwrap();
        let admin = Keypair::new();
        // make `admin` the program's upgrade authority (initialize is gated on it)
        let pd = programdata_pda();
        let mut acc = svm.get_account(&pd).unwrap();
        acc.data[12] = 1;
        acc.data[13..45].copy_from_slice(admin.pubkey().as_ref());
        svm.set_account(pd, acc).unwrap();
        let guardian = Keypair::new();
        let attestor = Keypair::new();
        let keeper = Keypair::new();
        for k in [&admin, &guardian, &attestor, &keeper] {
            svm.airdrop(&k.pubkey(), 50_000 * SOL).unwrap();
        }
        let mut env = Env { svm, admin, guardian, attestor, keeper, now: 1_800_000_000, slot: 1_000 };
        env.set_clock();
        env
    }

    pub fn set_clock(&mut self) {
        let mut c: Clock = self.svm.get_sysvar();
        c.unix_timestamp = self.now;
        c.slot = self.slot;
        self.svm.set_sysvar(&c);
        self.svm.warp_to_slot(self.slot);
        let mut c: Clock = self.svm.get_sysvar();
        c.unix_timestamp = self.now;
        self.svm.set_sysvar(&c);
    }

    /// Advance time and slots (≈ 400 ms per slot).
    pub fn warp(&mut self, secs: i64) {
        self.now += secs;
        self.slot += (secs.max(1) as u64 * 5 / 2).max(1);
        self.set_clock();
        self.svm.expire_blockhash();
    }
    /// Next slot, same second.
    pub fn next_slot(&mut self) {
        self.slot += 1;
        self.set_clock();
        self.svm.expire_blockhash();
    }

    pub fn user(&mut self, sol: u64) -> Keypair {
        let k = Keypair::new();
        self.svm.airdrop(&k.pubkey(), sol * SOL).unwrap();
        k
    }

    pub fn send(&mut self, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair]) -> Result<TransactionMetadata, String> {
        let mut signers: Vec<&Keypair> = vec![payer];
        signers.extend_from_slice(extra);
        let bh = self.svm.latest_blockhash();
        let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &bh);
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &signers).unwrap();
        let r = self.svm.send_transaction(tx);
        self.svm.expire_blockhash();
        match r {
            Ok(m) => Ok(m),
            Err(e) => Err(format!("{:?}\n{}", e.err, e.meta.logs.join("\n"))),
        }
    }

    /// Simulate without committing state; true when the tx would succeed.
    pub fn simulate(&mut self, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair]) -> bool {
        let mut signers: Vec<&Keypair> = vec![payer];
        signers.extend_from_slice(extra);
        let bh = self.svm.latest_blockhash();
        let msg = Message::new_with_blockhash(ixs, Some(&payer.pubkey()), &bh);
        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &signers).unwrap();
        self.svm.simulate_transaction(tx).is_ok()
    }

    pub fn ok(&mut self, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair]) -> TransactionMetadata {
        match self.send(ixs, payer, extra) {
            Ok(m) => m,
            Err(e) => panic!("tx failed: {e}"),
        }
    }

    /// Expect failure whose logs contain `needle` (an error name or message).
    pub fn fails(&mut self, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair], needle: &str) {
        match self.send(ixs, payer, extra) {
            Ok(_) => panic!("expected failure containing `{needle}`"),
            Err(e) => assert!(e.contains(needle), "expected `{needle}`, got:\n{e}"),
        }
    }

    pub fn account<T: AccountDeserialize>(&self, k: &Pubkey) -> T {
        let a = self.svm.get_account(k).unwrap_or_else(|| panic!("missing account {k}"));
        T::try_deserialize(&mut &a.data[..]).unwrap()
    }
    pub fn lamports(&self, k: &Pubkey) -> u64 {
        self.svm.get_account(k).map(|a| a.lamports).unwrap_or(0)
    }
    pub fn exists(&self, k: &Pubkey) -> bool {
        self.svm.get_account(k).map(|a| a.lamports > 0).unwrap_or(false)
    }
    pub fn set(&mut self, k: Pubkey, a: Account) {
        self.svm.set_account(k, a).unwrap();
    }

    // ------------------------------------------------------------ instruction builders
    pub fn ix_initialize(&self, max_loan: u64, max_book: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::Initialize {
                args: vouch::InitArgs {
                    admin: self.admin.pubkey(),
                    guardian: self.guardian.pubkey(),
                    risk_attestor: self.attestor.pubkey(),
                    relayer: Pubkey::default(),
                    vouch_mint: Pubkey::new_from_array([9; 32]),
                    max_loan,
                    max_book,
                },
            }
            .data(),
            vouch::accounts::Initialize {
                deployer: self.admin.pubkey(),
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                program: vouch::ID,
                program_data: programdata_pda(),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn initialize(&mut self) {
        let ix = self.ix_initialize(25 * SOL, 10_000 * SOL);
        let admin = self.admin.insecure_clone();
        self.ok(&[ix], &admin, &[]);
        // keeper role + open outside LPs for tests
        let mut keepers = [Pubkey::default(); 8];
        keepers[0] = self.keeper.pubkey();
        let ix = Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetRoles {
                args: vouch::RolesArgs {
                    admin: self.admin.pubkey(),
                    guardian: self.guardian.pubkey(),
                    risk_attestor: self.attestor.pubkey(),
                    relayer: Pubkey::default(),
                    keepers,
                    lp_allowlist: [Pubkey::default(); 4],
                },
            }
            .data(),
            vouch::accounts::AdminConfig { admin: self.admin.pubkey(), config: config_pda() }.to_account_metas(None),
        );
        self.ok(&[ix], &admin, &[]);
    }

    pub fn params(&self) -> vouch::ParamsArgs {
        let p: vouch::Pool = self.account(&pool_pda());
        let c: vouch::Config = self.account(&config_pda());
        vouch::ParamsArgs {
            lender_share_bps: p.lender_share_bps,
            insurance_share_bps: p.insurance_share_bps,
            treasury_share_bps: p.treasury_share_bps,
            rate: p.rate,
            util_cap_bps: p.util_cap_bps,
            junior_min_bps: p.junior_min_bps,
            junior_weight_bps: p.junior_weight_bps,
            origination_bps: c.origination_bps,
            penalty_bps: c.penalty_bps,
            max_loan: c.max_loan,
            max_book: c.max_book,
            outside_lp_enabled: c.outside_lp_enabled,
            team_registry_hash: c.team_registry_hash,
        }
    }

    pub fn ix_set_params(&self, a: vouch::ParamsArgs, signer: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetParams { args: a }.data(),
            vouch::accounts::SetParams { admin: *signer, config: config_pda(), pool: pool_pda() }.to_account_metas(None),
        )
    }

    /// `set_limits` signed by `signer` as admin; the admin pays the first call's rent.
    pub fn ix_set_limits(&self, a: vouch::LimitsArgs, signer: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetLimits { args: a }.data(),
            vouch::accounts::SetLimits {
                payer: *signer,
                admin: *signer,
                config: config_pda(),
                limits: limits_pda(),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    /// The launch limits as `set_limits` arguments.
    pub fn default_limits() -> vouch::LimitsArgs {
        let d = vouch::state::Limits::DEFAULT;
        vouch::LimitsArgs {
            token_cap_equity_bps: d.token_cap_equity_bps,
            per_loan_cap_bps: d.per_loan_cap_bps,
            growth_window_bps: d.growth_window_bps,
            cap_start_r_bps: d.cap_start_r_bps,
            cap_max_r_bps: d.cap_max_r_bps,
            insurance_book_min_bps: d.insurance_book_min_bps,
            young_gate_s: d.young_gate_s,
        }
    }

    pub fn set_limits(&mut self, a: vouch::LimitsArgs) {
        let ix = self.ix_set_limits(a, &self.admin.pubkey());
        let admin = self.admin.insecure_clone();
        self.ok(&[ix], &admin, &[]);
    }

    pub fn open_outside_lp(&mut self) {
        let mut a = self.params();
        a.outside_lp_enabled = true;
        let ix = self.ix_set_params(a, &self.admin.pubkey());
        let admin = self.admin.insecure_clone();
        self.ok(&[ix], &admin, &[]);
    }

    pub fn ix_set_pause(&self, who: &Pubkey, set: u16, clear: u16, rearm: bool) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetPause { set, clear, rearm }.data(),
            vouch::accounts::SetPause { authority: *who, config: config_pda() }.to_account_metas(None),
        )
    }

    pub fn ix_deposit(&self, owner: &Pubkey, tranche: u8, lamports: u64) -> Instruction {
        let accounts = vouch::accounts::Deposit {
            owner: *owner,
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            position: lender_pda(tranche, owner),
            system_program: system_program::ID,
        }
        .to_account_metas(None);
        let data = if tranche == 0 {
            vouch::instruction::DepositSenior { tranche, lamports }.data()
        } else {
            vouch::instruction::DepositJunior { tranche, lamports }.data()
        };
        Instruction::new_with_bytes(vouch::ID, &data, accounts)
    }

    pub fn ix_withdraw_senior(&self, owner: &Pubkey, shares: u128) -> Instruction {
        let p: vouch::Pool = self.account(&pool_pda());
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::WithdrawSenior { shares }.data(),
            vouch::accounts::WithdrawSenior {
                owner: *owner,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                position: lender_pda(0, owner),
                request: wreq_pda(p.queue.tail_seq),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_process(&self, reqs: &[(u64, Pubkey)], max: u8) -> Instruction {
        let mut metas = vouch::accounts::ProcessWithdrawals {
            pool: pool_pda(),
            pool_vault: vault_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None);
        for (seq, owner) in reqs {
            metas.push(anchor_lang::prelude::AccountMeta::new(wreq_pda(*seq), false));
            metas.push(anchor_lang::prelude::AccountMeta::new(*owner, false));
        }
        Instruction::new_with_bytes(vouch::ID, &vouch::instruction::ProcessWithdrawals { max }.data(), metas)
    }

    pub fn ix_request_junior(&self, owner: &Pubkey, shares: u128) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::RequestJuniorWithdraw { shares }.data(),
            vouch::accounts::RequestJuniorWithdraw {
                owner: *owner,
                config: config_pda(),
                pool: pool_pda(),
                position: lender_pda(1, owner),
                unstake: junstake_pda(owner),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_complete_junior(&self, owner: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::CompleteJuniorWithdraw {}.data(),
            vouch::accounts::CompleteJuniorWithdraw {
                owner: *owner,
                pool: pool_pda(),
                pool_vault: vault_pda(),
                position: lender_pda(1, owner),
                unstake: junstake_pda(owner),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_cancel_junior(&self, owner: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::CancelJuniorWithdraw {}.data(),
            vouch::accounts::CancelJuniorWithdraw {
                owner: *owner,
                pool: pool_pda(),
                position: lender_pda(1, owner),
                unstake: junstake_pda(owner),
            }
            .to_account_metas(None),
        )
    }

    pub fn pool(&self) -> vouch::Pool {
        self.account(&pool_pda())
    }

    /// Invariant 2: vault lamports ≥ rent + idle.
    pub fn assert_vault_invariant(&self) {
        let p = self.pool();
        let rent = self.svm.minimum_balance_for_rent_exemption(0);
        assert!(self.lamports(&vault_pda()) >= rent + p.idle_lamports, "vault below rent + idle");
        assert!(p.lender_share_bps >= 8_500, "invariant 6");
    }
}
