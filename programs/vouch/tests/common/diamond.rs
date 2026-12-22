//! Diamond (SPEC §3.6) instruction builders and invariant checks.
#![allow(dead_code)]
use super::*;
use vouch::pump::ata;

impl Env {
    pub fn ix_set_diamond_book(&self, who: &Pubkey, book_cap_bps: u16) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SetDiamondBook { book_cap_bps }.data(),
            vouch::accounts::SetDiamondBook { authority: *who, config: config_pda(), book: diamond_book_pda(), system_program: system_program::ID }
                .to_account_metas(None),
        )
    }

    pub fn diamond_args(&self) -> vouch::DiamondArgs {
        vouch::DiamondArgs {
            enabled: true,
            ltv_bps: DIAMOND_MAX_LTV_BPS,
            max_term_days: DIAMOND_MAX_TERM_DAYS,
            fee_bps_7d: DIAMOND_FEE_FLOOR_BPS,
            fee_min_lamports: DIAMOND_FEE_MIN_LAMPORTS,
        }
    }

    pub fn ix_raise_diamond(&self, fx: &Fx, who: &Pubkey, args: vouch::DiamondArgs) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::RaiseDiamond { args }.data(),
            vouch::accounts::RaiseDiamond {
                admin: *who,
                config: config_pda(),
                market,
                diamond: diamond_pda(&market),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_tighten_diamond(&self, fx: &Fx, who: &Pubkey, args: vouch::DiamondTightenArgs) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::TightenDiamond { args }.data(),
            vouch::accounts::TightenDiamond { authority: *who, config: config_pda(), diamond: diamond_pda(&market_pda(&fx.mint)) }
                .to_account_metas(None),
        )
    }

    /// Diamond needs Config.penalty_bps ≤ DIAMOND_MAX_PENALTY_BPS (8%, review 9 R9-I2): lower a
    /// higher default penalty to it (admin `set_params`), so new loans of both products freeze 8%.
    pub fn lower_penalty_for_diamond(&mut self) {
        let cfg: vouch::Config = self.account(&config_pda());
        if cfg.penalty_bps > DIAMOND_MAX_PENALTY_BPS {
            let admin = self.admin.insecure_clone();
            let mut p = self.params();
            p.penalty_bps = DIAMOND_MAX_PENALTY_BPS;
            let ix = self.ix_set_params(p, &admin.pubkey());
            self.ok(&[ix], &admin, &[]);
        }
    }

    /// Admin creates the book at 20% and enables Diamond on the market with default terms,
    /// after `lower_penalty_for_diamond`.
    pub fn enable_diamond(&mut self, fx: &Fx) {
        self.lower_penalty_for_diamond();
        let admin = self.admin.insecure_clone();
        let a = admin.pubkey();
        let ix1 = self.ix_set_diamond_book(&a, DIAMOND_BOOK_MAX_BPS);
        let ix2 = self.ix_raise_diamond(fx, &a, self.diamond_args());
        self.ok(&[ix1, ix2], &admin, &[]);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ix_open_diamond(&self, fx: &Fx, borrower: &Pubkey, id: u64, amount_in: u64, principal: u64, term_days: u16, max_fee: u64) -> Instruction {
        let market = market_pda(&fx.mint);
        let loan = dloan_pda(borrower, &fx.mint, id);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::OpenDiamond { args: vouch::DiamondOpenArgs { loan_id: id, amount_in, principal, term_days, max_fee } }.data(),
            vouch::accounts::OpenDiamond {
                borrower: *borrower,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                px: self.px_accounts(fx),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                book: diamond_book_pda(),
                diamond: diamond_pda(&market),
                loan,
                loan_vault: ata(&loan, &fx.mint, &fx.mint_owner),
                loan_lock: lock_pda(&market, borrower),
                borrower_stats: borrower_pda(borrower),
                blocked: blocked_pda(&market, borrower),
                backing: backing_pda(&fx.mint),
                token_program: fx.mint_owner,
                associated_token_program: ATA_PROGRAM,
                system_program: system_program::ID,
                limits: limits_pda(),
            }
            .to_account_metas(None),
        )
    }

    /// Fund a fresh borrower with collateral worth ≈ `value` and open a Diamond loan.
    pub fn open_diamond(&mut self, fx: &Fx, value: u64, principal: u64, term: u16) -> (Keypair, Pubkey) {
        let b = self.user(10);
        let c = self.tokens_for_value(fx, value);
        self.fund_tokens(fx, &b, c);
        let id = self.next_loan_id(&b.pubkey());
        let ix = self.ix_open_diamond(fx, &b.pubkey(), id, c, principal, term, u64::MAX);
        self.ok(&[ix], &b, &[]);
        (b.insecure_clone(), dloan_pda(&b.pubkey(), &fx.mint, id))
    }

    pub fn next_loan_id(&self, w: &Pubkey) -> u64 {
        match self.svm.get_account(&borrower_pda(w)) {
            Some(a) if a.lamports > 0 => self.account::<vouch::Borrower>(&borrower_pda(w)).loans_opened,
            _ => 0,
        }
    }

    pub fn ix_repay_diamond(&self, fx: &Fx, payer: &Pubkey, loan: &Pubkey, borrower: &Pubkey, amount: u64) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::RepayDiamond { amount }.data(),
            vouch::accounts::RepayDiamond {
                payer: *payer,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                treasury: treasury_pda(),
                backing: backing_pda(&fx.mint),
                market,
                diamond: diamond_pda(&market),
                book: diamond_book_pda(),
                loan: *loan,
                borrower_stats: borrower_pda(borrower),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_close_diamond(&self, fx: &Fx, closer: &Pubkey, borrower: &Pubkey, loan: &Pubkey) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::CloseDiamond {}.data(),
            vouch::accounts::CloseDiamond {
                closer: *closer,
                borrower: *borrower,
                market,
                diamond: diamond_pda(&market),
                loan: *loan,
                loan_lock: lock_pda(&market, borrower),
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                mint: fx.mint,
                rent_payer: *borrower,
                token_program: fx.mint_owner,
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_mark_default(&self, loan: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::MarkDiamondDefault {}.data(),
            vouch::accounts::MarkDiamondDefault { pool: pool_pda(), book: diamond_book_pda(), loan: *loan }.to_account_metas(None),
        )
    }

    pub fn ix_accrue_diamond_fee(&self, loan: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::AccrueDiamondFee {}.data(),
            vouch::accounts::AccrueDiamondFee { pool: pool_pda(), book: diamond_book_pda(), loan: *loan }.to_account_metas(None),
        )
    }

    pub fn ix_sell_slice(&self, fx: &Fx, keeper: &Pubkey, loan: &Pubkey, borrower: &Pubkey) -> Instruction {
        self.ix_sell_slice_floor(fx, keeper, loan, borrower, 0)
    }

    /// `sell_diamond_slice` with the keeper's `min_px_q64` (R4-1).
    pub fn ix_sell_slice_floor(&self, fx: &Fx, keeper: &Pubkey, loan: &Pubkey, borrower: &Pubkey, min_px_q64: u128) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SellDiamondSlice { min_px_q64 }.data(),
            vouch::accounts::SellDiamondSlice {
                keeper: *keeper,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                backing: backing_pda(&fx.mint),
                sale: self.sale_accounts(fx),
                diamond: diamond_pda(&market),
                book: diamond_book_pda(),
                loan: *loan,
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                borrower: *borrower,
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                treasury: treasury_pda(),
                borrower_stats: borrower_pda(borrower),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_start_diamond_auction(&self, fx: &Fx, loan: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::StartDiamondAuction {}.data(),
            vouch::accounts::StartDiamondAuction { config: config_pda(), px: self.px_accounts(fx), loan: *loan }.to_account_metas(None),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ix_bid_diamond(&self, fx: &Fx, bidder: &Pubkey, loan: &Pubkey, borrower: &Pubkey, max_tokens: u64, max_lamports: u64) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::BidDiamondAuction { max_tokens, max_lamports }.data(),
            vouch::accounts::BidDiamondAuction {
                bidder: *bidder,
                config: config_pda(),
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                backing: backing_pda(&fx.mint),
                px: self.px_accounts(fx),
                diamond: diamond_pda(&market),
                book: diamond_book_pda(),
                loan: *loan,
                loan_vault: ata(loan, &fx.mint, &fx.mint_owner),
                bidder_token: ata(bidder, &fx.mint, &fx.mint_owner),
                borrower: *borrower,
                borrower_token: ata(borrower, &fx.mint, &fx.mint_owner),
                token_program: fx.mint_owner,
                system_program: system_program::ID,
                treasury: treasury_pda(),
                borrower_stats: borrower_pda(borrower),
            }
            .to_account_metas(None),
        )
    }

    pub fn ix_settle_diamond(&self, fx: &Fx, loan: &Pubkey, borrower: &Pubkey) -> Instruction {
        let market = market_pda(&fx.mint);
        Instruction::new_with_bytes(
            vouch::ID,
            &vouch::instruction::SettleDiamond {}.data(),
            vouch::accounts::SettleDiamond {
                pool: pool_pda(),
                pool_vault: vault_pda(),
                insurance: insurance_pda(),
                market,
                diamond: diamond_pda(&market),
                book: diamond_book_pda(),
                loan: *loan,
                backing: backing_pda(&fx.mint),
                borrower_stats: borrower_pda(borrower),
                system_program: system_program::ID,
            }
            .to_account_metas(None),
        )
    }

    pub fn dloan(&self, k: &Pubkey) -> vouch::DiamondLoan {
        self.account(k)
    }
    pub fn dmarket(&self, fx: &Fx) -> vouch::DiamondMarket {
        self.account(&diamond_pda(&market_pda(&fx.mint)))
    }
    pub fn dbook(&self) -> vouch::DiamondBook {
        self.account(&diamond_book_pda())
    }

    /// §6.11 #1 and #9 across both products: Σ collateral (Flex + Diamond) == Σ vaults ==
    /// Market.total_collateral; Diamond parts == DiamondMarket; Market.total_debt ==
    /// Σ Flex principal + DiamondMarket.debt; DiamondBook.principal == DiamondMarket.debt
    /// (one market per test).
    pub fn assert_mixed_invariants(&self, fx: &Fx, flex: &[Pubkey], diamond: &[Pubkey]) {
        let m = self.market(fx);
        let live = |k: &Pubkey| self.svm.get_account(k).map(|a| a.lamports > 0).unwrap_or(false);
        let (mut fc, mut fv, mut fd) = (0u64, 0u64, 0u64);
        for l in flex.iter().filter(|k| live(k)) {
            let loan: vouch::Loan = self.account(l);
            fc += loan.collateral;
            fv += self.token_amount_of(&loan.vault);
            fd += loan.principal;
        }
        let (mut dc, mut dv, mut dd) = (0u64, 0u64, 0u64);
        for l in diamond.iter().filter(|k| live(k)) {
            let loan: vouch::DiamondLoan = self.account(l);
            dc += loan.collateral;
            dv += self.token_amount_of(&loan.vault);
            dd += loan.principal;
        }
        let dm = self.dmarket(fx);
        assert_eq!(fc + dc, m.total_collateral, "Σ collateral vs market.total_collateral");
        assert_eq!(fv + dv, m.total_collateral, "Σ vaults vs market.total_collateral");
        assert_eq!(dc, dm.collateral, "Σ Diamond collateral vs DiamondMarket.collateral");
        assert_eq!(dd, dm.debt, "Σ Diamond principal vs DiamondMarket.debt");
        assert_eq!(fd + dd, m.total_debt, "Market.total_debt vs Flex + Diamond principal");
        assert_eq!(self.dbook().principal, dm.debt, "DiamondBook.principal vs DiamondMarket.debt");
        self.assert_vault_invariant();
    }
}

pub fn ata_of(owner: &Pubkey, fx: &Fx) -> Pubkey {
    ata(owner, &fx.mint, &fx.mint_owner)
}
