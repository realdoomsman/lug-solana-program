# Handoff: program hardening, round 2 (ProgramHardening2, 2026-11-29)

Range: `be34982..HEAD` on `master` (C:\tech\lend-lab\program), on top of round 1
(`b9eb59d..be34982`). Findings and dispositions: `SECURITY-FINDINGS.md`. Review reports:
`audit/internal-review-1.md`, `audit/internal-review-2.md`; InternalReview-3 (be34982..0c3494e)
closed every round-2 item and raised R3-1..R3-3 (Info), handled below. Manipulation design and
proofs: `docs/oracle-attack.md` (§4.2 voluntary sales, §7 residuals and keeper contract).

## State

Every finding from both review rounds has a final disposition (fixed, verified, or accepted with
reasoning). Nothing is open.

| Item | Commit | Status |
|---|---|---|
| F-1 sale-window freeze | 89aa302 | Fixed. Forced sales (liquidations, auction fills, ADL, SL) charge the window, ADL/SL ≤ 50% of it; self-repay and take-profit are not charged and sell at most what repays the debt; `repay_with_collateral(tokens, max_slippage_bps, min_proceeds)`; `add_collateral` takes `px` and applies the manipulation bound unless the loan needs the collateral. Proof in docs §4.2. |
| F-2 + N-3 + N-4 + L-6 | f0ff351 | Fixed together (shared auction code). Only pump's sell bit (4) blocks sales / means venue down; a sell-disabled auction skips TWAP30; auction floor 90% of TWAP30 value without a TWAP_2m; `StartAuction` takes `config`, start/bid honour `PAUSE_LIQUIDATE`. |
| F-3 post-sale cure | e0a4f09 | Fixed: `PoolSnapshot::after_trade` re-reads the pool's parked fees. |
| F-4 R gate | 6e00c7c, fcf76fe | Fixed: gate on R at the anchor price; fcf76fe makes R_ref exact with virtual reserves, R_real + Qe·(√(p_ref/p_mid) − 1), also for the sale window and the add_collateral bound. |
| F-5 LP-recapture premise | b5842bd | Verified true three ways (LiteSVM mainnet binary, Surfpool fork, decoded mainnet withdraw). f_a formula unchanged. |
| L-5 TWAP_2m freshness | 3d218e6 | Fixed: `twap_conf(window, before_slot, now_ts)`. |
| L-1, L-2, L-3, I-6, I-2, L-8 | 073d4e9, 446fe4c, 0ec0042, ad0504a, c3ad1f4, 0979464 | Fixed, one commit each. Follow-ups: d4d7f91 (L-1: the creator owns an admin-opened Backing), 2261998 (L-2: only when the relayer was fully reimbursed), 8a94a64 (I-2: the last keeper cannot be removed). |
| R3-1, R3-2 | 7a28f7c, 07dcdbb | M-5 guard also on total_debt/total_collateral; third-party close pays the borrower's ATA. |
| E2E-1 zero-gain protective sale | 46f40b9 | SOFT-2/ADL/SL with zero dislocation gain pass a window already used by HARD/SOFT-1. |
| M-5 evidence | 67527f4 | New test fails on the exploit itself against 1faf142. |
| Fuzz/property merge | f4b4017 | `prop_math.rs` (16) and `fuzz_lifecycle.rs` merged from 666608c; green at HEAD. |
| Surfpool e2e | 35227d8 | Passes, 2 cases (default k 0.5 SOL; admin k = 2.0, 2 SOL), H-1 keeper flow, SellEvent reconciled to the lamport. |
| IDL / TS client | f357160 | Regenerated; 46 instructions. |
| Docs | 2a5808e + final docs commit | oracle-attack.md, SECURITY-FINDINGS.md, README tests/gaps, this file. |

Each fix's regression test was run against the pre-fix binary (be34982 for round-2 items,
f4b4017 for the Lows, 1faf142 for M-5, 0c3494e for the round-3 follow-ups) and failed on the
exploit path; the exceptions are listed in the SECURITY-FINDINGS header. For tests whose
instruction layout changed (`StartAuction`, `InitBacking`), that run used the old layout.

## Interface changes (BackendE2E mirrors these)

- `repay_with_collateral(tokens, max_slippage_bps, min_proceeds)`: clamps `tokens` to
  `size_sale(repay_need(debt, 25 bps))`, scales `min_proceeds` with it; not charged to the window.
- Take-profit sells `min(sell_bps·c, size_sale(repay_need(debt, 25 bps)))`; not charged; books no
  dislocation gain. ADL/SL limited to 50% of the window.
- `AddCollateral` accounts: `{borrower, px: PriceAccounts, loan, loan_vault, borrower_token, token_program}`.
- `StartAuction` accounts: `{config, px, loan}`. `auction_price` floor: 50% of value at TWAP30 with a
  TWAP_2m, 90% without.
- `InitBacking` accounts: `{creator, config, market, amm_pool, sharing_config, backing, fee_sink, system_program}`;
  `Backing.owner` is the coin's creator (coin_creator or the SharingConfig admin) even when the admin signs.
- `CloseLoan` accounts: `{closer (signer), borrower, market, loan, loan_lock, loan_vault, borrower_token, mint, rent_payer, token_program}`;
  permissionless; a non-borrower closer must pass the borrower's ATA.
- New `remove_keeper(keeper)` (guardian/admin; never the last keeper), event `KeeperRemoved`.
- `market.open_loans` counts unclosed loans (drops at `close_loan`); `raise_market`'s M-5 guard
  applies while open_loans, total_debt or total_collateral is non-zero.
- `Oracle::twap_conf(window, before_slot, now_ts)`; `validate_venue` checks bit 4 only.
- `risk::reserve_at_anchor(r_real, qe, p_mid, p_ref)` = R_real + Qe·(√(p_ref/p_mid) − 1);
  `sale_window_limit(r_ref_locked, f_a, k, ltv0)` (`Px::r_locked_at`); the R gate uses the same R_ref.
- A relayed loan's `rent_payer` is the borrower when the reimbursement was not clamped at
  `RELAYER_REIMB_MAX`. `set_params`: lender share cannot drop while `acc_a > 0`; rate bounds
  base ≤ 7,200, slope1 ≤ 2,000, slope2 ≤ 16,000, U_opt 4,000–9,000.
- Golden vectors: identical through 0c3494e (the copy was checked against the WSL mirror);
  fcf76fe regenerated them (`reserve_at_anchor` added, `sale_window_limit` values changed).

## Commands (WSL; TOOLCHAIN.md hard safety rules: sync with git only, never rsync --delete)

```bash
bash scripts/build-test-fixtures.sh all
bash scripts/wsl-run.sh 'anchor build'
bash scripts/wsl-run.sh 'cargo test --no-fail-fast'
bash scripts/wsl-run.sh 'anchor build && bash scripts/surfpool-e2e.sh'      # port 18899
bash scripts/wsl-run.sh 'bash scripts/surfpool-lp-withdraw.sh'               # F-5 on the fork
cd clients/ts && npm test
```

`scripts/stop-surfpool.sh` now kills only the fork on `$SURFPOOL_PORT` (18899 by default).

Final run at HEAD (sBPF v3, e_flags 03): **160 tests, all passing**; long fuzz
(`FUZZ_EPISODES=64 FUZZ_STEPS=300`, release) green: 64 episodes, 113,334 successful txs; Surfpool
e2e both cases green (198,749 / 199,300 CU; SellEvent 525000029 / 2100000113 lamports ==
VOUCH proceeds); `clients/ts` 4/4. Per suite:

| Suite | Tests |
|---|---|
| lib | 50 |
| fuzz_lifecycle | 1 (8 episodes × 300 steps) |
| golden | 1 |
| prop_math | 16 |
| backing | 6 |
| liquidation | 29 |
| loans | 17 |
| lp_withdraw | 1 |
| malicious_cpi | 7 |
| market | 14 |
| oracle_attack | 5 |
| pool | 9 |
| upgrade | 1 |
| wind_down | 3 |
| **total** | **160** |

## Known limits (not findings)

- The fuzzer does not issue `repay_with_collateral`, protection rules or auctions, and cannot
  reach queued senior withdrawals (README gap 15).
- Residuals accepted in docs/oracle-attack.md §7: indefinite no-arb hold, ≥ 3 dump bundles,
  LP-deposit dilution of f_a, dump-assisted `add_collateral`, sell-disabled auction timing,
  self-repay without `min_proceeds` (borrower-side), and the keeper contract (liquidate within
  15 s of the second confirmation sample, lookup table pre-built).
- The fuzzer's ledger `losses` counts only tranche absorption replayed for `settle_bad_debt`
  (insurance pays first); an inline write-off inside `liquidate` takes the chain's booking and
  shows up as negative income. So `bad-debt txs > 0` with `losses: 0` means insurance covered
  the settled losses, and any inline write-off is netted in `income`.
