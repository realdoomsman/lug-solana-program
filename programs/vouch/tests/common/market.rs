//! Market, loan and liquidation helpers on top of mainnet pump fixtures.
#![allow(dead_code)]
use super::*;
use anchor_lang::prelude::AccountMeta;
use base64::Engine;
use vouch::pump::ata;

pub struct Fx {
    pub mint: Pubkey,
    pub mint_owner: Pubkey,
    pub pool: Pubkey,
    pub base_vault: Pubkey,
    pub quote_vault: Pubkey,
    pub curve: Pubkey,
    pub buyback: Pubkey,
    pub event_auth: Pubkey,
    pub lp_mint: Pubkey,
}

pub fn fixtures_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

pub fn market_pda(mint: &Pubkey) -> Pubkey {
    pda(&[SEED_MARKET, mint.as_ref()])
}
pub fn oracle_pda(market: &Pubkey) -> Pubkey {
    pda(&[SEED_ORACLE, market.as_ref()])
}
pub fn seller_pda(market: &Pubkey) -> Pubkey {
    pda(&[SEED_SELLER, market.as_ref()])
}
pub fn loan_pda(borrower: &Pubkey, mint: &Pubkey, id: u64) -> Pubkey {
    pda(&[SEED_LOAN, borrower.as_ref(), mint.as_ref(), &id.to_le_bytes()])
}
pub fn diamond_book_pda() -> Pubkey {
    pda(&[SEED_DIAMOND_BOOK])
}
pub fn diamond_pda(market: &Pubkey) -> Pubkey {
    pda(&[SEED_DIAMOND, market.as_ref()])
}
pub fn dloan_pda(borrower: &Pubkey, mint: &Pubkey, id: u64) -> Pubkey {
    pda(&[SEED_DLOAN, borrower.as_ref(), mint.as_ref(), &id.to_le_bytes()])
}
pub fn lock_pda(market: &Pubkey, borrower: &Pubkey) -> Pubkey {
    pda(&[SEED_LOAN_LOCK, market.as_ref(), borrower.as_ref()])
}
pub fn borrower_pda(w: &Pubkey) -> Pubkey {
    pda(&[SEED_BORROWER, w.as_ref()])
}
pub fn blocked_pda(market: &Pubkey, w: &Pubkey) -> Pubkey {
    pda(&[SEED_BLOCKED, market.as_ref(), w.as_ref()])
}
pub fn backing_pda(mint: &Pubkey) -> Pubkey {
    pda(&[SEED_BACKING, mint.as_ref()])
}
pub fn fresh_budget_pda() -> Pubkey {
    pda(&[SEED_FRESH_BUDGET, pool_pda().as_ref()])
}
pub fn fee_sink_pda(mint: &Pubkey) -> Pubkey {
    pda(&[SEED_FEE_SINK, mint.as_ref()])
}
pub fn amm_uva(user: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"user_volume_accumulator", user.as_ref()], &PUMP_AMM).0
}

pub fn ix_create_ata(payer: &Pubkey, owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Instruction {
    Instruction {
        program_id: ATA_PROGRAM,
        accounts: vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(ata(owner, mint, token_program), false),
            AccountMeta::new_readonly(*owner, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(system_program::ID, false),
            AccountMeta::new_readonly(*token_program, false),
        ],
        data: vec![1],
    }
}

impl Env {
    pub fn ix_reclaim(&self, fx: &Fx) -> Instruction {
        let market = market_pda(&fx.mint);
        let seller = seller_pda(&market);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::ReclaimMarket {}.data(),
            vouch::accounts::ReclaimMarket {
                admin: self.admin.pubkey(),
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

    /// Load mainnet pump accounts + the pump AMM binary (scripts/fetch-fixtures.sh).
    pub fn load_pump(&mut self) -> Fx {
        let dir = fixtures_dir();
        let so = std::fs::read(dir.join("pump_amm.so"))
            .expect("missing tests/fixtures/pump_amm.so: run scripts/fetch-fixtures.sh");
        self.svm.add_program(PUMP_AMM, &so).unwrap();
        // programs deployed in slot N are visible from N+1
        self.next_slot();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("mainnet.json")).unwrap()).unwrap();
        for a in j["accounts"].as_array().unwrap() {
            let k: Pubkey = a["pubkey"].as_str().unwrap().parse().unwrap();
            let data = base64::engine::general_purpose::STANDARD.decode(a["data"].as_str().unwrap()).unwrap();
            let acc = Account {
                lamports: a["lamports"].as_u64().unwrap(),
                data,
                owner: a["owner"].as_str().unwrap().parse().unwrap(),
                executable: false,
                rent_epoch: 0,
            };
            self.set(k, acc);
        }
        let m = &j["meta"];
        let pk = |s: &str| -> Pubkey { m[s].as_str().unwrap().parse().unwrap() };
        Fx {
            mint: pk("mint"),
            mint_owner: pk("mint_owner"),
            pool: pk("pool"),
            base_vault: pk("base_vault"),
            quote_vault: pk("quote_vault"),
            curve: pk("bonding_curve"),
            buyback: m["buyback_token_accounts"][0].as_str().unwrap().parse().unwrap(),
            event_auth: pk("amm_event_authority"),
            lp_mint: pk("lp_mint"),
        }
    }

    /// Ops pre-creates the seller ATAs and AMM UVA with the real pump program (D16).
    pub fn create_seller_accounts(&mut self, fx: &Fx) -> (Pubkey, Pubkey, Pubkey, Pubkey) {
        let market = market_pda(&fx.mint);
        let seller = seller_pda(&market);
        let admin = self.admin.insecure_clone();
        let uva = amm_uva(&seller);
        let init_uva = Instruction {
            program_id: PUMP_AMM,
            accounts: vec![
                AccountMeta::new(admin.pubkey(), true),
                AccountMeta::new_readonly(seller, false),
                AccountMeta::new(uva, false),
                AccountMeta::new_readonly(system_program::ID, false),
                AccountMeta::new_readonly(fx.event_auth, false),
                AccountMeta::new_readonly(PUMP_AMM, false),
            ],
            data: vec![94, 6, 202, 115, 255, 96, 232, 183],
        };
        self.ok(
            &[
                ix_create_ata(&admin.pubkey(), &seller, &fx.mint, &fx.mint_owner),
                ix_create_ata(&admin.pubkey(), &seller, &WSOL, &SPL_TOKEN),
                init_uva,
            ],
            &admin,
            &[],
        );
        (seller, ata(&seller, &fx.mint, &fx.mint_owner), ata(&seller, &WSOL, &SPL_TOKEN), uva)
    }

    /// Listing args. The program has one terms set (owner spec 2026-12-14, tier byte 0); the
    /// per-market values are ceilings under it. `preset` keeps the two parameter sets most
    /// suites were written against: 0 = 30/40/50/60 % (30 d terms), 1 = 15/20/25/35 % (14 d),
    /// 2 = the launch ceilings 83/87/90/90 % (whole-position sale, 30 d). The screener
    /// reference price is u128::MAX, so the stable price starts at the listing spot.
    pub fn list_args(&self, preset: u8) -> vouch::ListArgs {
        let (ltv0_bps, warn_bps, lt_bps, lt_full_bps, max_term_days) = match preset {
            0 => (3_000, 4_000, 5_000, 6_000, 30),
            1 => (1_500, 2_000, 2_500, 3_500, 14),
            _ => (TIER.ltv0_bps, TIER.warn_bps, TIER.lt_bps, TIER.lt_full_bps, 30),
        };
        vouch::ListArgs {
            tier: TIER_ID,
            ltv0_bps,
            warn_bps,
            lt_bps,
            lt_full_bps,
            max_term_days,
            base_debt_cap: 10_000 * SOL,
            insider_bps: 0,
            graduated_at: self.now - 200 * DAY,
            ref_price_q64: u128::MAX,
            ref_ts: self.now,
        }
    }

    pub fn ix_list_market(&self, fx: &Fx, args: vouch::ListArgs) -> Instruction {
        let market = market_pda(&fx.mint);
        let seller = seller_pda(&market);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::ListMarket { args }.data(),
            vouch::accounts::ListMarket {
                admin: self.admin.pubkey(),
                config: config_pda(),
                mint: fx.mint,
                market,
                oracle: oracle_pda(&market),
                amm_pool: fx.pool,
                pool_base_vault: fx.base_vault,
                pool_quote_vault: fx.quote_vault,
                bonding_curve: fx.curve,
                amm_global: AMM_GLOBAL_CONFIG,
                amm_fee_config: AMM_FEE_CONFIG,
                seller,
                seller_base_ata: ata(&seller, &fx.mint, &fx.mint_owner),
                seller_wsol_ata: ata(&seller, &WSOL, &SPL_TOKEN),
                seller_uva: amm_uva(&seller),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn px_accounts(&self, fx: &Fx) -> vouch::accounts::PriceAccounts {
        let market = market_pda(&fx.mint);
        vouch::accounts::PriceAccounts {
            market,
            oracle: oracle_pda(&market),
            amm_pool: fx.pool,
            pool_base_vault: fx.base_vault,
            pool_quote_vault: fx.quote_vault,
            mint: fx.mint,
            amm_global: AMM_GLOBAL_CONFIG,
            amm_fee_config: AMM_FEE_CONFIG,
            lp_mint: fx.lp_mint,
        }
    }

    pub fn sale_accounts(&self, fx: &Fx) -> vouch::accounts::SaleAccounts {
        let market = market_pda(&fx.mint);
        let seller = seller_pda(&market);
        vouch::accounts::SaleAccounts {
            market,
            oracle: oracle_pda(&market),
            amm_pool: fx.pool,
            pool_base_vault: fx.base_vault,
            pool_quote_vault: fx.quote_vault,
            mint: fx.mint,
            amm_global: AMM_GLOBAL_CONFIG,
            amm_fee_config: AMM_FEE_CONFIG,
            seller,
            seller_base_ata: ata(&seller, &fx.mint, &fx.mint_owner),
            seller_wsol_ata: ata(&seller, &WSOL, &SPL_TOKEN),
            seller_uva: amm_uva(&seller),
            buyback_recipient_ata: fx.buyback,
            amm_event_authority: fx.event_auth,
            amm_program: PUMP_AMM,
            base_token_program: fx.mint_owner,
            quote_token_program: SPL_TOKEN,
            wsol_mint: WSOL,
            associated_token_program: ATA_PROGRAM,
            system_program: system_program::ID,
            lp_mint: fx.lp_mint,
        }
    }

    pub fn ix_crank(&self, fx: &Fx) -> Instruction {
        let market = market_pda(&fx.mint);
        let mut metas = vouch::accounts::CrankPrices { amm_global: AMM_GLOBAL_CONFIG, amm_fee_config: AMM_FEE_CONFIG }.to_account_metas(None);
        metas.push(AccountMeta::new(market, false));
        metas.push(AccountMeta::new(oracle_pda(&market), false));
        for k in [fx.pool, fx.base_vault, fx.quote_vault, fx.mint] {
            metas.push(AccountMeta::new_readonly(k, false));
        }
        Instruction::new_with_bytes(vouch::ID, &vouch::instruction::CrankPrices {}.data(), metas)
    }

    pub fn crank(&mut self, fx: &Fx) {
        let ix = self.ix_crank(fx);
        let k = self.keeper.insecure_clone();
        self.ok(&[ix], &k, &[]);
    }

    /// Crank every 60 s for `secs` seconds to build the TWAP ring.
    pub fn crank_for(&mut self, fx: &Fx, secs: i64) {
        let mut t = 0;
        while t < secs {
            self.warp(60);
            self.crank(fx);
            t += 60;
        }
    }

    /// Keeper cadence during a breach or near a trigger: crank every 10 s for `secs`.
    pub fn crank_dense(&mut self, fx: &Fx, secs: i64) {
        let mut t = 0;
        while t < secs {
            self.warp(10);
            self.crank(fx);
            t += 10;
        }
    }

    /// The keeper's cadence before a sale (R6-M1, `Oracle::sale_anchor`): two more
    /// confirmation samples 3 s apart after the last crank, so the three newest are all
    /// fresh; then a new slot for the sale.
    pub fn keeper_samples(&mut self, fx: &Fx) {
        for _ in 0..2 {
            self.warp(3);
            self.crank(fx);
        }
        self.next_slot();
    }

    pub fn ix_set_manip_k(&self, fx: &Fx, who: &Pubkey, k_bps: u16) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetManipK { k_bps }.data(),
            vouch::accounts::SetManipK { authority: *who, config: config_pda(), market, oracle: oracle_pda(&market) }
                .to_account_metas(None),
        )
    }

    /// Admin sets the market's manipulation cap k (bps).
    pub fn set_manip_k(&mut self, fx: &Fx, k_bps: u16) {
        let admin = self.admin.insecure_clone();
        let ix = self.ix_set_manip_k(fx, &admin.pubkey(), k_bps);
        self.ok(&[ix], &admin, &[]);
    }

    pub fn ix_migrate_oracle(&self, fx: &Fx, payer: &Pubkey) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::MigrateOracle {}.data(),
            vouch::accounts::MigrateOracle { payer: *payer, market, oracle: oracle_pda(&market), system_program: system_program::ID }
                .to_account_metas(None),
        )
    }

    /// Pool, liquidity, insurance and the coin's seller accounts, with nothing listed yet.
    pub fn setup_unlisted(&mut self) -> Fx {
        self.initialize();
        self.open_outside_lp();
        let fx = self.load_pump();
        let lp = self.user(5_000);
        let ix = self.ix_deposit(&lp.pubkey(), 0, 3_000 * SOL);
        self.ok(&[ix], &lp, &[]);
        let ix = self.ix_deposit(&lp.pubkey(), 1, 1_000 * SOL);
        self.ok(&[ix], &lp, &[]);
        // insurance funding (insurance ≥ 45% of the insured book)
        let ins = insurance_pda();
        let mut acc = self.svm.get_account(&ins).unwrap();
        acc.lamports += 100 * SOL;
        self.set(ins, acc);
        self.create_seller_accounts(&fx);
        fx
    }

    /// Full market setup: init pool, liquidity, insurance, seller accounts, listing, TWAP cranks.
    pub fn setup_market(&mut self, tier: u8) -> Fx {
        let fx = self.setup_unlisted();
        let ix = self.ix_list_market(&fx, self.list_args(tier));
        let admin = self.admin.insecure_clone();
        self.ok(&[ix], &admin, &[]);
        // Most tests size loans for the §3.7 caps; the manipulation cap at its default k
        // (≈ 3.6 SOL on this 5k-SOL pool) has its own tests in test_oracle_attack.rs.
        self.set_manip_k(&fx, MAX_MANIP_K_BPS);
        // no seasoning is required any more; the 72 h warp keeps the clocks (cap doubling
        // from listing, rate accrual) the suites were written against, then TWAP30 cranks
        self.warp(72 * HOUR);
        self.crank(&fx);
        self.crank_for(&fx, 35 * 60);
        fx
    }

    // ------------------------------------------------------------- pool manipulation
    pub fn token_amount_of(&self, k: &Pubkey) -> u64 {
        let a = self.svm.get_account(k).unwrap();
        u64::from_le_bytes(a.data[64..72].try_into().unwrap())
    }
    pub fn set_token_amount(&mut self, k: &Pubkey, amount: u64) {
        let mut a = self.svm.get_account(k).unwrap();
        let old = u64::from_le_bytes(a.data[64..72].try_into().unwrap());
        a.data[64..72].copy_from_slice(&amount.to_le_bytes());
        // native (WSOL) accounts carry their balance in lamports too
        if a.owner == SPL_TOKEN && a.data[0..32] == WSOL.to_bytes() {
            a.lamports = a.lamports - old + amount;
        }
        self.set(*k, a);
    }
    /// Scale the pool quote reserve (price move) by num/den.
    pub fn move_price(&mut self, fx: &Fx, num: u64, den: u64) {
        let v = self.token_amount_of(&fx.quote_vault);
        // keep effective reserves proportional: scale vault and vqr together
        let mut p = self.svm.get_account(&fx.pool).unwrap();
        let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
        let new_vqr = vqr * num as i128 / den as i128;
        p.data[245..261].copy_from_slice(&new_vqr.to_le_bytes());
        self.set(fx.pool, p);
        self.set_token_amount(&fx.quote_vault, (v as u128 * num as u128 / den as u128) as u64);
    }

    /// Give `owner` `amount` collateral tokens in their ATA.
    pub fn fund_tokens(&mut self, fx: &Fx, owner: &Keypair, amount: u64) -> Pubkey {
        let ix = ix_create_ata(&owner.pubkey(), &owner.pubkey(), &fx.mint, &fx.mint_owner);
        self.ok(&[ix], owner, &[]);
        let k = ata(&owner.pubkey(), &fx.mint, &fx.mint_owner);
        self.set_token_amount(&k, amount);
        k
    }

    pub fn market(&self, fx: &Fx) -> vouch::Market {
        self.account(&market_pda(&fx.mint))
    }

    // ------------------------------------------------------------- loans
    pub fn ix_open(&self, fx: &Fx, borrower: &Pubkey, payer: &Pubkey, id: u64, amount_in: u64, principal: u64, term_days: u16) -> Instruction {
        self.ix_open_with(fx, borrower, payer, id, amount_in, principal, term_days, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ix_open_with(
        &self,
        fx: &Fx,
        borrower: &Pubkey,
        payer: &Pubkey,
        id: u64,
        amount_in: u64,
        principal: u64,
        term_days: u16,
        protection: Option<vouch::ProtectionArgs>,
    ) -> Instruction {
        let market = market_pda(&fx.mint);
        let loan = loan_pda(borrower, &fx.mint, id);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::OpenLoan {
                args: vouch::OpenArgs { loan_id: id, amount_in, principal, term_days, protection },
            }
            .data(),
            vouch::accounts::OpenLoan {
                payer: *payer,
                borrower: *borrower,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                px: self.px_accounts(fx),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                loan,
                loan_vault: ata(&loan, &fx.mint, &fx.mint_owner),
                loan_lock: lock_pda(&market, borrower),
                borrower_stats: borrower_pda(borrower),
                blocked: blocked_pda(&market, borrower),
                backing: backing_pda(&fx.mint),
                diamond: diamond_pda(&market),
                fresh_budget: fresh_budget_pda(),
                token_program: fx.mint_owner,
                associated_token_program: ATA_PROGRAM,
                system_program: system_program::ID,
                limits: limits_pda(),
            }
            .to_account_metas(None),
        )
    }

    /// Top up the young-coin FreshBudget from a fresh funder (rent-exempt on the first top-up).
    pub fn fund_fresh(&mut self, lamports: u64) {
        let funder = self.user(lamports / SOL + 2);
        let ix = Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::FundFreshBudget { amount: lamports }.data(),
            vouch::accounts::FundFreshBudget {
                funder: funder.pubkey(),
                pool: pool_pda(),
                fresh_budget: fresh_budget_pda(),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        );
        self.ok(&[ix], &funder, &[]);
    }

    /// Max principal for `c` tokens at current spot (rough, for sizing test loans).
    pub fn spot_value(&self, fx: &Fx, c: u64) -> u64 {
        let b = self.token_amount_of(&fx.base_vault) as u128;
        let v = self.token_amount_of(&fx.quote_vault) as i128;
        let p = self.svm.get_account(&fx.pool).unwrap();
        let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
        let qe = (v + vqr) as u128;
        (qe * c as u128 / (b + c as u128)) as u64
    }

    pub fn ix_repay(&self, fx: &Fx, payer: &Pubkey, loan: &Pubkey, borrower: &Pubkey, amount: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::Repay { amount }.data(),
            vouch::accounts::Repay {
                payer: *payer,
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                market: market_pda(&fx.mint),
                loan: *loan,
                backing: backing_pda(&fx.mint),
                borrower_stats: borrower_pda(borrower),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_close(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, rent_payer: &Pubkey) -> Instruction {
        self.ix_close_by(fx, borrower, borrower, loan, rent_payer)
    }

    /// close_loan signed by anyone (L-8: permissionless for settled loans).
    pub fn ix_close_by(&self, fx: &Fx, closer: &Pubkey, borrower: &Pubkey, loan: &Pubkey, rent_payer: &Pubkey) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::CloseLoan {}.data(),
            vouch::accounts::CloseLoan {
                closer: *closer,
                borrower: *borrower,
                market,
                loan: *loan,
                loan_lock: lock_pda(&market, borrower),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                mint: fx.mint,
                rent_payer: *rent_payer,
                token_program: fx.mint_owner,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_add_collateral(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, amount: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::AddCollateral { amount }.data(),
            vouch::accounts::AddCollateral {
                borrower: *borrower,
                px: self.px_accounts(fx),
                diamond: diamond_pda(&market_pda(&fx.mint)),
                loan: *loan,
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                token_program: fx.mint_owner,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_withdraw_collateral(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, amount: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::WithdrawCollateral { amount }.data(),
            vouch::accounts::WithdrawCollateral {
                borrower: *borrower,
                config: config_pda(),
                pool: pool_pda(),
                px: self.px_accounts(fx),
                loan: *loan,
                diamond: diamond_pda(&market_pda(&fx.mint)),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                token_program: fx.mint_owner,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_extend(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, term_days: u16) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::ExtendLoan { term_days }.data(),
            vouch::accounts::ExtendLoan {
                borrower: *borrower,
                config: config_pda(),
                pool: pool_pda(),
                px: self.px_accounts(fx),
                loan: *loan,
                diamond: diamond_pda(&market_pda(&fx.mint)),
                fresh_budget: fresh_budget_pda(),
                limits: limits_pda(),
            }
                .to_account_metas(None),
        )
    }

    pub fn ix_set_protection(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, rules: vouch::ProtectionArgs) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetProtection { rules }.data(),
            vouch::accounts::SetProtection { borrower: *borrower, market, loan: *loan, oracle: oracle_pda(&market) }.to_account_metas(None),
        )
    }

    /// Oracle `last` raw price (q64): the newest observation.
    pub fn oracle_last(&self, fx: &Fx) -> u128 {
        let o = self.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
        let off = 8 + 32 + 64 * 48 + 16; // `last.p_q64` after the obs ring
        u128::from_le_bytes(o[off..off + 16].try_into().unwrap())
    }

    pub fn ix_flag(&self, fx: &Fx, loan: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::FlagLiquidatable {}.data(),
            vouch::accounts::FlagLiquidatable { px: self.px_accounts(fx), loan: *loan, diamond: diamond_pda(&market_pda(&fx.mint)) }
                .to_account_metas(None),
        )
    }

    pub fn ix_liquidate(&self, fx: &Fx, keeper: &Pubkey, loan: &Pubkey, borrower: &Pubkey) -> Instruction {
        self.ix_liquidate_floor(fx, keeper, loan, borrower, 0)
    }

    /// `liquidate` with the keeper's `min_px_q64` (R4-1).
    pub fn ix_liquidate_floor(&self, fx: &Fx, keeper: &Pubkey, loan: &Pubkey, borrower: &Pubkey, min_px_q64: u128) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::Liquidate { min_px_q64 }.data(),
            vouch::accounts::Liquidate {
                keeper: *keeper,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                backing: backing_pda(&fx.mint),
                fresh_budget: fresh_budget_pda(),
                sale: self.sale_accounts(fx),
                loan: *loan,
                diamond: diamond_pda(&market_pda(&fx.mint)),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower: *borrower,
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                borrower_stats: borrower_pda(borrower),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_execute_protection(&self, fx: &Fx, keeper: &Pubkey, loan: &Pubkey, borrower: &Pubkey, kind: u8) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::ExecuteProtection { kind, min_px_q64: 0 }.data(),
            vouch::accounts::ExecuteProtection {
                keeper: *keeper,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                backing: backing_pda(&fx.mint),
                fresh_budget: fresh_budget_pda(),
                sale: self.sale_accounts(fx),
                loan: *loan,
                diamond: diamond_pda(&market_pda(&fx.mint)),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower: *borrower,
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_rwc(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, tokens: u64, slip: u16) -> Instruction {
        self.ix_rwc_min(fx, borrower, loan, tokens, slip, 0)
    }

    /// repay_with_collateral with the borrower's absolute proceeds floor (F-1).
    pub fn ix_rwc_min(&self, fx: &Fx, borrower: &Pubkey, loan: &Pubkey, tokens: u64, slip: u16, min_proceeds: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::RepayWithCollateral { tokens, max_slippage_bps: slip, min_proceeds }.data(),
            vouch::accounts::RepayWithCollateral {
                borrower: *borrower,
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                backing: backing_pda(&fx.mint),
                fresh_budget: fresh_budget_pda(),
                sale: self.sale_accounts(fx),
                loan: *loan,
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_start_auction(&self, fx: &Fx, loan: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::StartAuction {}.data(),
            vouch::accounts::StartAuction { config: config_pda(), px: self.px_accounts(fx), loan: *loan, diamond: diamond_pda(&market_pda(&fx.mint)) }
                .to_account_metas(None),
        )
    }

    pub fn ix_bid(&self, fx: &Fx, bidder: &Pubkey, loan: &Pubkey, borrower: &Pubkey, max_tokens: u64, max_lamports: u64) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::BidAuction { max_tokens, max_lamports }.data(),
            vouch::accounts::BidAuction {
                bidder: *bidder,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                backing: backing_pda(&fx.mint),
                fresh_budget: fresh_budget_pda(),
                px: self.px_accounts(fx),
                loan: *loan,
                diamond: diamond_pda(&market_pda(&fx.mint)),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                bidder_token: ata(bidder, &fx.mint, &fx.mint_owner),
                borrower: *borrower,
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                token_program: fx.mint_owner,
                system_program: system_program::ID,
                borrower_stats: borrower_pda(borrower),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_settle(&self, fx: &Fx, loan: &Pubkey, borrower: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SettleBadDebt {}.data(),
            vouch::accounts::SettleBadDebt {
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                market: market_pda(&fx.mint),
                loan: *loan,
                backing: backing_pda(&fx.mint),
                fresh_budget: fresh_budget_pda(),
                borrower_stats: borrower_pda(borrower),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_tighten(&self, fx: &Fx, who: &Pubkey, args: vouch::TightenArgs) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::TightenMarket { args }.data(),
            vouch::accounts::TightenMarket { authority: *who, config: config_pda(), market: market_pda(&fx.mint) }.to_account_metas(None),
        )
    }

    pub fn ix_raise(&self, fx: &Fx, args: vouch::RaiseArgs) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::RaiseMarket { args }.data(),
            vouch::accounts::RaiseMarket { admin: self.admin.pubkey(), config: config_pda(), market: market_pda(&fx.mint) }.to_account_metas(None),
        )
    }

    pub fn ix_block(&self, fx: &Fx, wallet: &Pubkey) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::BlockWallet { wallet: *wallet, reason_code: 7 }.data(),
            vouch::accounts::BlockWallet {
                risk_attestor: self.attestor.pubkey(),
                config: config_pda(),
                market,
                blocked: blocked_pda(&market, wallet),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    /// Open a standard test loan: `frac_bps` of the max LTV0 principal.
    pub fn open_std_loan(&mut self, fx: &Fx, sol_value_collateral: u64, principal: u64, term: u16) -> (Keypair, Pubkey) {
        let b = self.user(10);
        // collateral sized so its spot value is ≈ sol_value_collateral
        let c = self.tokens_for_value(fx, sol_value_collateral);
        self.fund_tokens(fx, &b, c);
        let ix = self.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, principal, term);
        self.ok(&[ix], &b, &[]);
        (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0))
    }

    pub fn tokens_for_value(&self, fx: &Fx, lamports: u64) -> u64 {
        let b = self.token_amount_of(&fx.base_vault) as u128;
        let v = self.token_amount_of(&fx.quote_vault) as i128;
        let p = self.svm.get_account(&fx.pool).unwrap();
        let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
        let qe = (v + vqr) as u128;
        (lamports as u128 * b / qe) as u64
    }

    pub fn loan(&self, k: &Pubkey) -> vouch::Loan {
        self.account(k)
    }

    /// Invariant 1 (§6.11): Σ loan collateral == Σ vault balances == market.total_collateral.
    pub fn assert_collateral_invariant(&self, fx: &Fx, loans: &[Pubkey]) {
        let m = self.market(fx);
        let mut sum_c = 0u64;
        let mut sum_v = 0u64;
        for l in loans {
            if let Some(acc) = self.svm.get_account(l) {
                if acc.lamports == 0 {
                    continue;
                }
                let loan: vouch::Loan = self.account(l);
                sum_c += loan.collateral;
                sum_v += self.token_amount_of(&loan.vault);
            }
        }
        assert_eq!(sum_c, m.total_collateral, "Σ loan.collateral vs market.total_collateral");
        assert_eq!(sum_v, m.total_collateral, "Σ vault balances vs market.total_collateral");
    }

    /// Invariant 8: seller ATAs at 0 between instructions.
    pub fn assert_seller_clean(&self, fx: &Fx) {
        let market = market_pda(&fx.mint);
        let seller = seller_pda(&market);
        assert_eq!(self.token_amount_of(&ata(&seller, &fx.mint, &fx.mint_owner)), 0);
        assert_eq!(self.token_amount_of(&ata(&seller, &WSOL, &SPL_TOKEN)), 0);
    }
}

/// ComputeBudget::SetComputeUnitLimit
pub fn ix_cu(limit: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&limit.to_le_bytes());
    Instruction { program_id: "ComputeBudget111111111111111111111111111111".parse().unwrap(), accounts: vec![], data }
}

/// Compute-unit limit keepers request for `liquidate` / `execute_protection`
/// (clients/ts `LIQUIDATE_CU_LIMIT`). Measured use must stay ≤ 70% of it.
pub const LIQUIDATE_CU_LIMIT: u32 = 300_000;
