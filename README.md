# LUG program (`vouch` crate)

On-chain Anchor program for LUG (https://lug.fun): borrow SOL against pump.fun
coins without selling them. "VOUCH" is the project's former codename and is kept in the crate,
IDL and client names. Design references such as `../SPEC.md` point to the internal project
repository and are not part of this export. This README covers what is built, how to test it,
and the known gaps.

| | |
|---|---|
| Program ID | **Mainnet: `LUGef4EP4QPEsB6YX2k6qFYAzsVigat6wRmjjDJ1P5L`** (`declare_id!`, `Anchor.toml` `[programs.mainnet]`). Devnet staging runs the same code under `5ngdqLkba9i6Vy8Yaj7bq2d7CUZCZ7RyQ4MHcBrXgiBC` (`constants::DEVNET_PROGRAM_ID`, the only ID a `devnet-gates` build compiles with) |
| Verifiable build | `solana-verify build --library-name vouch --arch v3 --base-image solanafoundation/solana-verifiable-build@sha256:06efdbb110abe38f76b89e0a41ed0605884f854396ae8fafce5ec85cd7603996` at commit `9eb25d6` of https://github.com/realdoomsman/lug-solana-program gives executable hash **`3963df3af56858c19e02f1351df8aed17c78f7af61c575a8bad979e628d8ae69`**, the program on mainnet (release 1.1.0: Limits). The previous release 1.0.0 was commit `46dd51c`, hash `91f5d9737ed3329b3dce3397d7e0e559ebd7fd65fc7fd35f74645017c1b8e9d5` |
| Audit | No external audit yet; internal review rounds only (`audit/`, `SECURITY-FINDINGS.md`). Security contact: security@lug.fun, policy https://lug.fun/security |
| Toolchain | Anchor 1.2.2, Agave 4.4.2 (pinned in `Anchor.toml`), sBPF **v3** (ELF e_flags `03`) |
| IDL / types | `idl/vouch.json`, `idl/vouch.ts` (copied from `target/` on every build) |
| TS client | `clients/ts` (`@vouch/program-client`): IDL, Anchor types, every PDA from §6.3 (Diamond included), the `px`/`sale` account groups, Diamond fee/payoff helpers |
| Size | 1.70 MB `.so` (1,696,808 bytes) |

## Architecture

```
programs/vouch/src/
  lib.rs            #[program]: 57 instruction entrypoints
  constants.rs      seeds, external IDs, hard bounds (§6.2), tier constants, PROVISIONAL params
  math.rs           checked u128 math with a 256-bit mul_div slow path
  pump.rs           pump/PumpSwap/pump-fees readers (owner + discriminator + address checked,
                    zero-padded offsets) and the exact sell quote (§4.1, 09 §5.2)
  mint_check.rs     SPL / Token-2022 mint parsing, TLV allowlist walk, authorities
  risk.rs           P_orig, max principal, jump bound, health, P_needed, sale sizing, slip ladder
  ledger.rs         payment application (interest first, re-anchoring), sale distribution, write-off
  io.rs             account groups: PriceAccounts (read-only pump set), SaleAccounts (+ seller set)
  cpi.rs            system/token/ATA CPIs, raw pump_amm sell_v2 and close_user_volume_accumulator
  state/            Config, Pool, Market, Oracle (zero-copy), Loan, LoanLock, Borrower,
                    LenderPosition, WithdrawRequest, JuniorUnstake, BlockedWallet, Backing, BackingUnstake,
                    DiamondBook, DiamondMarket, DiamondLoan (diamond.rs: also the pure Diamond math)
  instructions/     admin, lender, markets, loans, liquidation, backing, diamonds, wind_down
```

How the pieces fit together:

- **Funds.** The pool vault, insurance and treasury are data-less, system-owned PDAs.
  Each loan's collateral sits in `ATA(loan PDA, mint)`. Backing is a program-owned PDA.
  No key can move user funds. Proceeds only ever go to program vaults and `loan.borrower`.
- **Pricing.** Every decision reads the canonical PumpSwap pool, its vaults, `GlobalConfig`
  and `FeeConfig` in the same instruction. `quote_sell` reproduces the mainnet `sell_v2`
  simulation from 09 §6.2 to the lamport (unit test `quote_matches_mainnet_sell_v2`).
  Origination prices at the worst creator fee: max(live, `max_configurable_creator_fee_bps`).
- **Oracle.** Each market has one zero-copy `Oracle`:
  - a 64-entry ring, spaced at 60 s and clamped to ±10% of TWAP30. The cumulative holds the
    *previous* price over each interval (Uniswap-style), so one manipulated crank after a
    quiet period does not count back over the gap (stricter than the SPEC formula; see gaps);
  - `last` plus `prior`, so the value from the previous slot survives a same-slot write;
  - a stable price that rises at most 6%/h.
  Decisions read TWAPs and `last` **before** recording the current observation. They ignore
  anything from the current slot, which defeats "pump → crank → borrow" bundles.
- **Interest.** The pool accrues `accA·Δt` at the base rate and books the lender share
  (≥ 85%) into the tranches, with a remainder carry. The protocol cut (insurance 10%,
  treasury 5%, or the coin's Backing for creator-backed coins) is realised only when
  interest is actually paid. The 1.5× grace surcharge is booked when paid. Capitalised
  interest is booked to lenders in full.
- **Liquidation** follows §6.7. The program:
  1. transfers `s` tokens to the seller PDA's ATA;
  2. CPIs `pump_amm::sell_v2(s, min_out)`;
  3. measures the WSOL delta;
  4. closes the WSOL ATA into the pool vault, then re-creates it with the pool vault paying (net 0);
  5. distributes the proceeds as penalty → debt → surplus to the borrower.
- **Diamond** (SPEC §3.6, `instructions/diamonds.rs`, design notes in
  `audit/diamond-design-notes.md`) is a second product next to Flex: fixed term 1–7 d, 25% LTV
  on the Flex P_orig, an upfront fee split like interest (≥ 85% lenders, earned over the term),
  and **no price trigger before `term_end + 24 h`** (grace used costs 1.5× the daily fee rate).
  It uses its own account types, so no Flex instruction can load a Diamond loan. Diamond debt
  and collateral sit in the same `Market` totals and in `Pool.total_principal` (rate 0), so the
  §3.7 caps, utilization, junior and book limits are shared; the Diamond book is also ≤ 20% of
  pool capital and ≤ 2 × insurance. The Flex manipulation cap k·f_a·R counts Flex debt only,
  and every Flex valuation (health, P_orig, auction price) prices the Flex collateral only, so
  a Diamond loan cannot move a Flex loan's LTV (DIA-4). The default penalty is fixed at open on
  both products.
  On default, keepers sell braked slices (no slice ≥ 10% under max(TWAP30, TWAP_2m), one per
  market per 600 s, ≤ 25% of the forced-sale window and of the dislocation budget). After 12 h,
  once the slices have stalled for 2 h, a keeperless auction opens. **No slice or fill ever goes
  below the payoff price** (debt × 1.05 / remaining collateral, D4-H1). A lot still unsold 7 d +
  600 s after the default is surrendered: the debt is written off through the waterfall, and
  keepers later sell the lot at ≥ the frozen payoff price into the tranches it cost, then
  insurance. It never returns to the borrower (SPEC §3.6.5).

## Instructions (SPEC §6.5)

| Group | Instructions |
|---|---|
| Admin | `initialize` (upgrade-authority only, dead shares), `set_roles`, `set_params` (hard bounds), `set_pause` (guardian; LP_WITHDRAW 24 h / LIQUIDATE 6 h auto-expiry, admin renews), `collect_treasury`, `enter_wind_down` |
| Lenders | `deposit_senior`, `deposit_junior`, `withdraw_senior` (instant or FIFO `WithdrawRequest`), `process_withdrawals` (permissionless, never paused), `request_junior_withdraw`, `complete_junior_withdraw` (13 d; min(value then, now); u ≤ 90%), `cancel_junior_withdraw` |
| Markets | `list_market` (every chain gate in §3.4; seller-ATA dust does not block it, R7-M2), `tighten_market` (guardian/attestor, tighten-only), `raise_market` (admin, ≤ 2×/24 h, tier constants), `block_wallet`, `unblock_wallet`, `crank_prices` (≤ 8 markets), `reclaim_market` (closes the seller UVA via pump CPI after 30 idle days; burns seller-ATA dust first) |
| Loans | `open_loan` (measured vault delta, §4.4 limit, every §3.7 cap, utilization ≤ 85%, junior ≥ 20%, queue priority, optional relayer reimbursement), `add_collateral` (refused once the loan is in auction, R7-H1), `repay` (anyone, never paused, no oracle), `close_loan`, `withdraw_collateral`, `extend_loan` (re-underwritten, ≤ 12 h into grace), `set_protection` |
| Health | `flag_liquidatable` (records a breach on the spot; clears one only when the two newest earlier-slot samples and TWAP_2m also show health, R7-M1), `liquidate` (keeper; SOFT-1 ≤ 20% on a prior-slot `last`, SOFT-2 ≤ 50% on TWAP_2m plus 10-slot spacing, HARD, EXPIRY; slip ladder 3/6/12/25%), `start_auction`, `bid_auction` (linear decay to 50% over 600 s, reset at the cusp; the whole remaining collateral every round, never below the price at which it costs 1 lamport, so a shortfall always reaches the write-off, R7-H1), `execute_protection` (ADL/TP/SL, fires once), `repay_with_collateral` (never paused), `settle_bad_debt` (waterfall: backing → insurance → junior → senior; junior epoch wipe) |
| Backing | `init_backing`, `deposit_backing`, `request_backing_withdraw`, `complete_backing_withdraw`, `refresh_fee_route`, `sweep_fee_sink` (spill above 2× required into insurance) |
| Diamond | `set_diamond_book` (admin creates, ≤ 20%; guardian lowers), `raise_diamond` (admin raise path, L1 only, off by default), `tighten_diamond` (guardian/attestor), `open_diamond` (25% of P_orig capped by LTV0, shared Market caps, book ≤ 20% of capital and ≤ 2 × insurance, fee ≥ 0.5%/7 d with `max_fee`, π fixed at open), `repay_diamond` (anyone, never paused, partial allowed, no collateral released; grace fee first; debt × 1.05 after a default), `accrue_diamond_fee` (books the earned fee share), `close_diamond` (100% of the collateral back), `mark_diamond_default` (time only; accrues the grace fee), `sell_diamond_slice` (keeper; default slices and recovery sales, never below the floor; a settling slice pays the grace fee from the surplus, R7-I2), `start_diamond_auction` (stalled sale or sell disabled; not past the termination bound), `bid_diamond_auction` (floored; a late final round still runs 600 s, R7-I1), `settle_diamond` (surrender or write-off) |
| Wind-down | `wind_down_distribute`, `wind_down_sweep_backing`, `wind_down_claim` (§10.3) |

Every instruction emits one event from §6.6 (`events.rs`).

## Invariants (SPEC §6.11) and where they are checked

| # | Invariant | Enforcement / test |
|---|---|---|
| 1 | Σ loan collateral (Flex + Diamond) == Σ vault balances == `Market.total_collateral` | `assert_collateral_invariant` after every loan/liquidation test; `assert_mixed_invariants` (both products, plus the DiamondMarket parts) after every Diamond test and fuzzer step |
| 2 | vault lamports ≥ rent + idle | `check_vault` at the end of every instruction that moves pool funds; `assert_vault_invariant` in tests |
| 3 | debt == 0 ⇔ Repaid/Closed (or written off as BadDebt) | `ledger::apply_payment`/`write_off`; `check_invariants` in liquidation tests |
| 4 | Vaults decrease only on the paths listed in §6.5 | Lamports leave vaults only through `sol_transfer` (signed by vault seeds) or `debit_program_account` (Backing). Both are called from the listed instructions only |
| 5 | Repay paths work in every pause state and with a stale oracle | `repay_never_paused_and_needs_no_oracle`, `repay_with_collateral_never_paused`, `junior_cooldown_and_min_value` |
| 6 | `lender_share_bps ≥ 8500` | `Pool::validate_shares` at init and in `set_params`; `lender_share_floor_enforced` |
| 7 | `vouch_mint` never listed | `list_market`, `open_loan`; `listing_rejects_vouch_mint_and_missing_seller_accounts` |
| 8 | Seller ATAs at 0 between instructions | Sales are measured as deltas. `assert_seller_clean` after every sale |
| 9 | `Market.total_debt` == Σ Flex principal + `DiamondMarket.debt`; `DiamondBook.principal` == Σ Diamond principal; Diamond principal ⊂ `Pool.total_principal` | `assert_mixed_invariants`; the fuzzer also checks `Pool.total_principal` |
| 10 | After `open_diamond` (one P_orig read), nothing changes a Diamond loan's status or collateral on price before `term_end + 24 h` | Distinct account type; sale paths need `Defaulted`, set only after maturity + grace with no price input. `no_liquidation_before_maturity_even_at_minus_99pct`, Surfpool case 3B |
| 11 | No forced Diamond sale (slice, auction fill, recovery) below ⌈tokens × payoff price⌉ | `floor_proceeds` in `sell_diamond_slice` (min_out) and `bid_diamond_auction` (cost); the fuzzer asserts it on every sale and fill; `held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance` |

## Tests

All tests run inside WSL (`TOOLCHAIN.md`). From Windows, `scripts/wsl-run.sh` syncs this
checkout to `/root/lend-lab/program` with git (`/c/tech/lend-lab/scripts/wsl-sync.sh`, never
`rsync --delete`), runs the command, and copies Cargo.lock, the IDL and golden vectors back.

CI-style commands (all must pass; counts at the HEAD named in HANDOFF-hardening.md):

```bash
bash scripts/build-test-fixtures.sh all                # gitignored fake programs + vouch_e09c1ae.so (upgrade baseline)
bash scripts/wsl-run.sh 'anchor build'                 # sBPF v3 .so + IDL
bash scripts/wsl-run.sh 'cargo test --no-fail-fast'    # 220 at the R8-I1 fix: lib 65, every LiteSVM suite (test_diamond 28, test_liquidation 41, test_market 16, test_malicious_cpi 9), prop_math 16, fuzz_lifecycle
bash scripts/wsl-run.sh 'FUZZ_EPISODES=64 FUZZ_STEPS=300 cargo test --release --test fuzz_lifecycle -- --nocapture'  # long fuzz (Flex + Diamond)
bash scripts/wsl-run.sh 'anchor build && bash scripts/surfpool-e2e.sh'        # mainnet fork: 2 Flex liquidation cases + 1 Diamond case
bash scripts/wsl-run.sh 'bash scripts/surfpool-lp-withdraw.sh'                 # F-5: PumpSwap withdraw payout on the fork
cd clients/ts && npm install && npm test               # TS client: PDAs + instruction building
```

Surfpool scripts use port 18899 (`SURFPOOL_PORT`), kill only their own PID, and
`scripts/stop-surfpool.sh` stops only the fork on that port.

- **Unit tests** (`cargo test --lib`, 57) cover:
  - the quote against the mainnet `sell_v2` simulation, and the post-sale snapshot (F-3);
  - tier selection;
  - unsellable clamping;
  - the TLV allowlist (bad extensions 1/3/6/9/10/12/14/25/26, malformed TLV);
  - 256-bit mul_div;
  - interest (the §3.3 cost example, grace 1.5×, round-up);
  - the accrual carry (no rounding drain);
  - the tranche split and the loss waterfall;
  - dead shares;
  - oracle same-slot pump / clamp / stable price / interpolation / persistence, the
    confirmation ring (−55% confirms in ~2 min, one-slot dump does not, freshness L-5);
  - the jump-bound worked example (§4.6);
  - hand-typed program IDs vs `anchor_spl` and the pump IDLs, and the pump config PDAs;
  - a wiped senior tranche refusing dilutive deposits;
  - partial-sale sizing, the penalty split and the slip ladder.
- **Property tests** (`tests/prop_math.rs`, 16 proptest properties): mul_div against a 256-bit
  reference, isqrt, bps rounding; random Pool operation sequences (exact conservation, accrual
  carry, no free value from rounding, share price monotone except on absorbed losses);
  payment/distribution, owed interest, and the risk caps.
- **Stateful fuzzer** (`tests/fuzz_lifecycle.rs`): seeded random instruction sequences on the
  real pump AMM binary; every successful transaction is replayed off chain and must match the
  pool field for field and every lamport flow, plus the §6.11 invariants after every step.
  Default 8 episodes × 300 steps; `FUZZ_EPISODES/FUZZ_STEPS/FUZZ_SEED/FUZZ_THREADS`.
- **LiteSVM integration tests** load the **real mainnet pump AMM binary** and real
  mainnet accounts: AMM `GlobalConfig`, `FeeConfig`, the ANSEM canonical pool, its vaults,
  the mint, the bonding curve and the buyback WSOL accounts (`programs/vouch/tests/fixtures/`,
  refreshed by `scripts/fetch-fixtures.sh`). The seller UVA is created with the real
  `init_user_volume_accumulator`, and every sale is a real `sell_v2` CPI. Files:
  - `test_pool.rs`: init gating, roles, bounds, pauses, deposits, FIFO queue, junior cooldown.
  - `test_market.rs`: every listing gate, including Token-2022 bad extensions, authorities, a
    copied pool at a fake address, a spoofed owner or discriminator, a fake creator,
    substituted vaults, mayhem/cashback, the R gate, the curve not complete, missing seller
    accounts and the VOUCH mint. Also tighten-only, raise limits and crank validation.
  - `test_loans.rs`: lifecycle, limits and caps, the same-slot pump attack, stale oracle,
    seasoning, holds/pauses/blocks/wind-down, the relayer, a rounding drain via dust repays,
    duplicate and substituted accounts, and a mint fingerprint change.
  - `test_liquidation.rs`: SOFT-1/SOFT-2/HARD/EXPIRY via the real CPI, same-slot
    flag+liquidate rejected, keeper-only, the bad-debt waterfall, dust donation to the
    seller, fake buyback/program/surplus destination, bounded liquidation pause (auction
    included, L-6), the Dutch auction, ADL/TP/SL plus repay-with-collateral, and the
    review regressions `c1_*`, `h1_*`, `h2_*`, `n1_*`, `m2_*`, `f1_*` (sale-window freeze),
    `f2_*` (sell-disabled auction), `n3_*` (only pump's sell flag stops sales).
  - `test_backing.rs`: the backing lifecycle (only the coin's creator opens it, L-1),
    fee-route gating, CTO break, first-loss in bad debt, and `reclaim_market` (waits for
    unclosed loans, L-8).
  - `test_oracle_attack.rs`: the no-arbitrage sustained-dump model (docs/oracle-attack.md).
  - `test_diamond.rs` (27, SPEC §3.6, one per property): off by default / L1 only / admin raise
    path; listing k = 0.35 and the §3.7 tier caps; fee split (≥ 85% lenders, earned over the
    term) and full repay returning 100% of the collateral; partial repay releasing none; fee
    minimum and `max_fee`; the penalty fixed at open on both products; the grace fee; one loan
    per wallet across products; **no liquidation before maturity at −99%** (every Diamond sale
    path and six Flex instructions refused); the book cap (20% of capital and 2 × insurance);
    Flex + Diamond sharing the Market caps while k·f_a·R counts Flex only; grace → default →
    braked, spaced slices; surplus and rest to the borrower; post-default cure; **a held −90%
    dump at the floor** (nothing sells, the lot is surrendered, lenders lose nothing, recovery
    at ≥ the floor when the dump unwinds); **a genuine crash that stays down** (insurance holds
    the lot for weeks, recovery only above the floor); insurance short (recovery restores junior
    first); the auction when sell is disabled, after the stall rule (D4-L3) and from the lot's
    own exit (D4-I1); pauses; wind-down; account substitution; a slice and a Flex SOFT-2 in one
    dislocation window (DIA-1); a 20 SOL Diamond loan leaving a Flex loan's LTV unchanged
    (DIA-4); CU per instruction.
  - `test_lp_withdraw.rs`: F-5, the real pump `withdraw` pays lp_in / pool.lp_supply.
  - `test_malicious_cpi.rs`: fake programs from `tests/fake_programs/` (own crates, outside the
    Anchor workspace). A fake pump AMM (pays nothing / re-enters VOUCH / drains the seller
    signer) is refused by address in `liquidate`, `execute_protection` and
    `repay_with_collateral`. Installed *at* the pump address it still cannot complete a sale
    (`SellerDirty`, `Slippage`, `BadOwner`, `MissingAccount`), and nothing moves. A fake token program is
    refused in every token-program slot. Account-substitution sweeps cover every slot of
    `liquidate`, `execute_protection`, `bid_auction`, `sell_diamond_slice` and
    `bid_diamond_auction`, each with a random key, a same-owner lookalike and a fake-owned copy;
    run with `--nocapture` for the tables. The only accepted substitution is another listed
    buyback recipient's WSOL account, which is equally valid.
    The test also shows the runtime's `ReentrancyNotAllowed` for pump → VOUCH → pump.
  - `test_upgrade.rs`: account layouts freeze at the first deploy. Until then the baseline is
    the frozen pre-deploy layout, commit e09c1ae. The test deploys it through the upgradeable
    loader and populates every account type: two Flex loans (one with a take-profit rule), a
    running and a defaulted Diamond loan, the DiamondMarket and DiamondBook, a queued
    `WithdrawRequest`, a `JuniorUnstake` and a `Backing`. It then upgrades through real loader
    instructions (buffer Write, ExtendProgram, Upgrade). `Pool` and `Market` grew at their end
    for the owner spec of 2026-12-14 (FreshBudget fields, stored Backing/DiamondMarket bumps),
    so the test then checks that every instruction loading a baseline-layout Pool or Market
    (crank, deposit, withdraw, repay, flag, liquidate) fails with `AccountDidNotDeserialize`
    and moves nothing, runs `migrate_pool` and `migrate_market` (only the appended bytes
    change, the bumps are the canonical ones, a second run is a no-op, other accounts are
    refused), and checks that every account deserializes with the new types and that every
    flow still works: Diamond slices, repay and close; Flex repay, a HARD liquidation and
    close; queue processing and an instant withdrawal; backing deposits; and that
    `migrate_oracle` refuses a current-layout oracle. The market keeps the baseline's stored
    k = 2.0, which now reads as the 0.8 ceiling (R9-I1): its ≈ 20 SOL Flex book is over the
    bound, so a new borrow and a top-up are refused. Once deployed, move the baseline to
    the deployed commit.
  - Fixtures for both files (`fixtures/fake_*.so`, `fixtures/vouch_e09c1ae.so`, gitignored) come
    from `scripts/build-test-fixtures.sh` (WSL).
  - `golden_vectors.rs`: writes `fixtures/golden-vectors.json` for the TS mirror (math, oracle
    sequence, and every PDA from fixed inputs). BackendBuild confirmed lamport parity in
    `app/packages/core`; `clients/ts` asserts the PDAs.
  - `same_slot_pump_cannot_raise_borrow_limit` bisects the largest passing principal before and
    after an in-band +8% pump (positive control) and asserts it does not grow.
- **Surfpool mainnet fork** (`scripts/surfpool-e2e.sh` → `clients/ts/e2e/surfpool-liquidation.mjs`
  and `surfpool-diamond.mjs`, shared setup in `e2e/fork.mjs`), three cases on fresh forks of the
  live ANSEM pool: the default manipulation k (0.35) with a 0.5 SOL loan, k raised to 2.0
  through admin `set_manip_k` with a 2 SOL loan, and Diamond (case 3 below).
  1. Rebuilds the TS client from the current IDL, deploys the program, runs initialize and
     LP deposits.
  2. Creates the seller ATAs and the UVA with the real pump AMM (measured rent: **1,346,200 lamports**, same as the curve UVA).
  3. Lists the live ANSEM market and seasons it with 72 h of time travel plus TWAP cranks.
  4. Opens the loan.
  5. A whale really sells 83% of the pool's base reserve on PumpSwap.
  6. Keeper flow (H-1): crank, ≥ 2 s later flag in a later slot, then `liquidate` in a later
     slot as a v0 transaction with a lookup table (`saleLookupAddresses()`; 318 B) under
     `LIQUIDATE_CU_LIMIT`.
  7. Result: the real `sell_v2` CPI sold the collateral, repaid the debt and returned the
     rest (≈ 200.7k / 201.3k CU at the final HEAD, ≥ 30% headroom asserted).
  8. It decodes pump's own `SellEvent` from the transaction: `user_quote_amount_out` equals the
     `proceeds` VOUCH booked, `base_amount_in` equals `tokens_sold`, and `min_quote_amount_out`
     is exactly 97% of the output, i.e. the on-chain `EV(s)` quote matched pump to the lamport.
  9. Case 3 (Diamond): `set_diamond_book` + `raise_diamond`; (A) a 2 SOL, 1-day Diamond loan on
     ~10 SOL of tokens; a Flex `flag_liquidatable` on it fails (`AccountDiscriminatorMismatch`);
     time travel past maturity + 24 h, keeper cranks, `mark_diamond_default`, then one
     `sell_diamond_slice` through the real `sell_v2` as a v0 transaction (318 B, ≈ 182k CU):
     debt × 1.05 sold, pump's `SellEvent` output equals the booked proceeds, the loan is Repaid
     and the unsold ≈ 79% went back to the borrower in the same transaction. (B) a 7-day
     Diamond loan, then a whale dumps 83% of the base reserve (≈ −70%): Flex `flag` cannot load
     it, `mark_diamond_default` fails `NotMatured`, a slice fails `BadLoanStatus`; the borrower
     repays and `close_diamond` returns every token.
- **F-5 on the fork** (`scripts/surfpool-lp-withdraw.sh`): a holder of the pool's outstanding
  LP withdraws with the live pump program and receives lp_in / pool.lp_supply of each reserve;
  it also decodes a real mainnet withdraw on the pool and checks the same formula.
- **Localnet for API work:** `scripts/localnet.sh` does the same setup, stops before the loan,
  writes `.keys/localnet-state.json` (RPC `http://127.0.0.1:18899`, keys, market addresses,
  a funded borrower) and keeps Surfpool running. `scripts/stop-surfpool.sh` stops it.

Measured compute (LiteSVM, real pump CPI): `liquidate` ≈ 200k CU for a SOFT-1 sale (240k
before the CU pass). The savings came from an exact `size_sale`, a cheap post-sale
snapshot, u64 fast paths in `mul_div` and no duplicate TWAP reads. Fixed costs: pump
`sell_v2` ≈ 52k and the WSOL ATA re-create ≈ 20k. Keepers request `LIQUIDATE_CU_LIMIT` =
300k (clients/ts), and every liquidation in `test_liquidation.rs` and `test_high_ltv.rs`
asserts that it stays at ≤ 70% of that limit. The launch-terms HARD sale
(`hard_sale_at_lt_sells_debt_plus_penalty_and_returns_the_rest`) measured 215,347 CU before
the 2026-12-14 pass and ≈ 197.1k after it: fixed-size reads of pump accounts (`pump::rd_*`),
one pass over the confirmation ring for TWAP_2m, the confirmation pair and the sale anchor
(`Oracle::conf_reads`, u64 multiplies), the anchor reserve computed once per instruction
(`Prices::r_ref`) and the PumpSwap event authority as a constant. Results are bit-identical
(unit tests `conf_reads_match_the_separate_scans`, `mul_small_is_checked_mul`). Every PDA in
the sale and price paths (liquidate, protection, auction, self-repay, flag, crank) is checked
with a stored bump, so the program ID changes none of their own CU (the per-borrower
`BlockedWallet` PDA in `open_loan`/`open_diamond` still searches); the ATA program's and
pump's own bump searches for the seller's accounts vary per market and program ID.

Diamond (`diamond_compute_units`, LiteSVM, real pump CPI; every value ≤ 70% of 300k is asserted):

| Instruction | CU | Instruction | CU |
|---|---|---|---|
| `set_diamond_book` | 13,570 | `mark_diamond_default` | 12,160 |
| `raise_diamond` | 13,802 | `sell_diamond_slice` | 183,587 (fork: ≈ 184k) |
| `tighten_diamond` | 7,366 | `close_diamond` | 20,384 |
| `open_diamond` | 130,520 | `start_diamond_auction` | 49,349 |
| `repay_diamond` | 38,828 | `bid_diamond_auction` | 84,081 |
| `settle_diamond` | 33,804 | `accrue_diamond_fee` | not measured |

Long fuzz at the final HEAD (64 episodes × 300 steps, release): passes; across the run the
Diamond ops landed 213 opens, 248 repays, 119 defaults, 47 fee accruals, 63 slices (12 of them
recovery sales of surrendered lots, counted separately in the episode summary), 33 auction
starts, 19 bids, 18 surrenders and 111 closes, beside 256 Flex opens and 110 liquidations,
with 55 bad-debt transactions (surrenders included), every one replayed off chain. Every
slice, fill and recovery is asserted at ≥ the floor, and every recovery split exactly.

## Verified builds (SPEC §10.1)

No mainnet deploy happened. In WSL (`solana-verify` 0.6.1 installed, Docker reachable), in a fresh
clone at the release commit (full guide and the first recorded run: `ops/mainnet/audit/`
`REPRODUCIBLE-BUILD.md`, `VERIFIED-BUILD.md`):

```bash
IMAGE=solanafoundation/solana-verifiable-build@sha256:06efdbb110abe38f76b89e0a41ed0605884f854396ae8fafce5ec85cd7603996  # 4.4.2
solana-verify build --library-name vouch --arch v3 --base-image "$IMAGE"   # v0 is the tool's default; 0.6.1 has no 4.4.2 entry
solana-verify get-executable-hash target/deploy/vouch.so
# after the Squads-timelocked deploy:
solana-verify get-program-hash -u mainnet-beta <PROGRAM_ID>        # must equal the hash above
solana-verify verify-from-repo -u mainnet-beta --program-id <PROGRAM_ID> --arch v3 --base-image "$IMAGE" \
  --library-name vouch --mount-path program <GIT_URL> --commit-hash <COMMIT>
solana-verify remote submit-job --program-id <PROGRAM_ID> --uploader <SQUADS_VAULT>   # OtterSec API
```

At `98cc2b1` (dev program ID) two clean-clone builds were byte-identical: executable hash
`96a36bffca289f15caf6191e55b6f3a9d0619e126f19a045f5cb7b65c771f7dd`, the same bytes as `anchor build`.

**Devnet staging build** (`devnet-gates`, owner approval 2026-12-12; never for mainnet):
`anchor build -- --features devnet-gates` (or `solana-verify build … -- --features devnet-gates`)
lowers the reserve gate to 20 SOL and seasoning to 10 min, multiplies the manipulation cap by 10
(`MANIP_CAP_MULT`) and raises the per-coin cap to 30% of pool equity (`TOKEN_CAP_EQUITY_BPS`;
constants.rs "devnet staging only"), so a 0.1 SOL Flex loan fits a ~100 SOL coin pool on the
1.5 SOL staging pool (the book still needs insurance: book ≤ 10 × insurance). It compiles only
with the devnet program ID (compile-time guard at the end of lib.rs); Solana has no on-chain
genesis check. The default build is byte-identical to the RC (at `35e9ca0`: two clean-clone
builds, executable hash `858a0592…b7b4`). Tests under the feature:
`cargo test --features devnet-gates` after the feature build (200 pass; 9 tests that pin mainnet
gate values are ignored; `devnet_gates_allow_a_tenth_sol_flex_loan_on_a_100_sol_pool` runs).

Publish the hash, the upgrade authority (Squads vault) and the timelock on the security page
(§10.1). Compare deployed bytes with the audited artifact, not the label. The devnet staging
deployment of `5ngdq…` is tracked in `ops/lug/devnet/STATUS.md`.

## Known gaps and deviations (honest list)

1. **Oracle confirmation (fixed).** Liquidation and protection confirmations now use an
   unclamped TWAP_2m from a per-slot confirmation ring.
   - A sustained −55% move confirms in ~2 min instead of ~96 min (unit test
     `sustained_minus_55_confirms_in_two_minutes_not_96`). A one-slot dump does not confirm.
   - HARD and SOFT-1 confirm on two confirmation samples from distinct slots (H-1).
   - The clamped ring and the stable price still price borrowing power.
   - The manipulation economics (k·f_a·R caps, sale-time window, dislocation budget) are in
     `docs/oracle-attack.md`.
   - Keepers must crank at least every 15 s while a breach or trigger is live, and must
     liquidate within 15 s of the second confirmation sample, with the liquidate transaction's
     address lookup table built in advance (docs/oracle-attack.md §7, keeper contract).
   - `migrate_oracle` (v1 → v2 oracles) remains for safety but has nothing to migrate: no
     oracle predates the frozen layout.
2. **Seasoning starts at listing.** `in_gate_since` starts at listing time, so a newly listed
   market waits 72 h on chain. `graduated_at` is an admin argument bounded by `now`; the
   program cannot read the migrate transaction.
3. **Attested signals only.** X, top-10 concentration, volume and Jupiter checks reach the
   program only as attestor actions, as the spec says. Lowering X needs `raise_market` (admin).
4. **Insurance target.** It uses the largest token cap seen at borrow time (cached in `Pool`),
   not a live max over all markets.
5. **Oracle cumulative.** SPEC §4.2 writes `cum += p_obs·Δt` (new price over the gap). The
   program holds the previous price instead, so a single dumped sample cannot cover a whole
   TWAP window. Confirmations lag one more sample as a result.
6. **Seller dust.** Sales are measured as balance **deltas** instead of asserting that seller
   ATAs start at 0 (§6.7 step 1). That assertion would let anyone brick liquidations by
   donating 1 token. Donated WSOL ends up in the pool vault untracked.
7. **Mint fingerprint.** `ext_fingerprint` is a u64 bitmask of extension types, not a 32-byte hash.
8. **Liquidation transaction size.** `liquidate` and `execute_protection` take 33 accounts.
   Keepers must send v0 transactions with an address lookup table (a legacy transaction is
   1,241 B, over the 1,232 B limit).
9. **CU (fixed).** ≈ 194k measured against a 300k requested limit (see Tests). The spec's
   250k budget is PROVISIONAL; the limit raise is justified by the fixed pump and ATA costs.
10. **Curve venue.** `sell_v3` is compiled out, per §3.5. `Venue::Curve` exists, but no
   instruction uses it.
11. **Backing withdrawals.** Only the backing's initializer can withdraw, and only their own
    net deposits. Third-party `deposit_backing` is a donation.
12. **Penalty cap.** The liquidation penalty is capped at `debt·π`. Without the cap, the spec's
    `P·π/(1+π)` would over-penalise surplus from full sales. The TS mirror matches.
13. **Penalty netting.** §6.10 step 1 is reported (`from_penalty`) but not moved separately.
    Penalties collected earlier already sit in insurance or the tranches, which steps 3–5 draw on.
14. **Wind-down (implemented).** `enter_wind_down` is irreversible. It blocks new loans,
    extensions, deposits, listings and `raise_market` on the flag itself, so clearing pause
    scopes does not reopen them. Loans run to term with no forced closes.
    - Once `total_principal == 0`, anyone may call `wind_down_distribute` (insurance) and
      `wind_down_sweep_backing` (only the routed part of a Backing; the creator's net deposits
      stay withdrawable). Both are repeatable and book funds to the tranches pro rata.
    - `wind_down_claim` can be triggered by anyone, has no deadline, and pays the owner.
      Dead shares and floor rounding stay in the vault forever.
    - `collect_treasury` waits for zero debt and an empty insurance fund.
    - Tests: `test_wind_down.rs`.
15. **Testing depth.**
    - Upgrade from the frozen pre-deploy layout (e09c1ae) with every account type populated:
      `test_upgrade.rs`. **Layouts freeze at the first deploy.** `Pool` and `Market` grew at
      their end after the baseline (owner spec 2026-12-14); an account written before that is
      grown by the permissionless, grow-only `migrate_pool` / `migrate_market` (as
      `migrate_oracle` does for v1 oracles). Until it runs, every instruction that loads the
      account fails with `AccountDidNotDeserialize` and changes nothing; the devnet staging
      deployment (319cceb state) runs both right after its upgrade.
    - Malicious pump/token programs, reentrancy, and account substitution in every slot of
      `liquidate`/`execute_protection`/`bid_auction`/`sell_diamond_slice`/`bid_diamond_auction`:
      `test_malicious_cpi.rs`.
    - The no-arbitrage attack model: `test_oracle_attack.rs`.
    - Property tests (`prop_math.rs`, proptest) and the stateful LiteSVM fuzzer
      (`fuzz_lifecycle.rs`) are merged and run in `cargo test`. The fuzzer mixes Flex and
      Diamond (open, repay with grace, fee accrual, default, slices, auction start and bids,
      surrender, recovery, close) and replays every Diamond transaction off chain. It does not yet issue `repay_with_collateral`, protection
      rules or the Flex auction, and queued senior withdrawals are unreachable in it (the setup
      LP's idle SOL is never exhausted).
    - Trident was not evaluated; proptest plus the LiteSVM fuzzer are the property and
      stateful coverage.
16. **LiteSVM version.** Tests use **litesvm 0.15** under the pinned Rust 1.89 toolchain, so
    `anchor test` works without `+stable`. TOOLCHAIN suggests 0.18.2. The test environment
    loads the SPL ATA program from `tests/fixtures/spl_ata.so`, because litesvm 0.15 ships it
    but does not load it. It also allows v0 deployment, because the mainnet pump AMM binary
    is sBPF v0. `pump_amm.so` (10 MB) is gitignored; fetch it with `scripts/fetch-fixtures.sh`.
17. **Fixed tier constants.** Tier constants and PROVISIONAL parameters live in `constants.rs`.
    Changing LTV0, LT or the caps beyond the hard bounds needs an upgrade.
18. **Forced and voluntary sales (F-1).** Only forced sales (keeper liquidations, auction
    fills, ADL, SL) are charged to the 120 s sale window; ADL/SL may take at most half of it.
    `repay_with_collateral` and take-profit are not charged and sell at most what repays the
    debt (the rest of the collateral is returned), so a TP no longer sells `sell_bps` of the
    collateral beyond the debt. `repay_with_collateral` takes an absolute `min_proceeds`.
    `add_collateral` reads the price set and refuses top-ups beyond the manipulation bound
    unless the loan needs them (post-add LTV ≥ LTV0). Proof: docs/oracle-attack.md §4.2.
19. **Pump venue flags.** Only `disable_flags` bit 4 (sell) stops VOUCH sales (N-3). While it
    is set, `start_auction` skips the slow TWAP30 check (F-2); see docs/oracle-attack.md §7.
20. **Loan close is permissionless (L-8).** Anyone may close a Repaid/BadDebt loan (tokens to the
    borrower's account, rent to the rent payer). `market.open_loans` counts unclosed loans,
    so `reclaim_market` and M-5's open-loan guard also wait for settled loans to be closed.
21. **Diamond (SPEC §3.6).** A second product with its own account types (Flex instructions
    gained the DiamondMarket PDA, so pre-Diamond clients are refused). Round 4
    (`audit/internal-review-4.md`) is dispositioned in SECURITY-FINDINGS (D4-*): the payoff-price
    floor on every forced sale with surrender and floored recovery, the fee earned over the
    term, the grace fee, the penalty fixed at open, the stall rule, the own-lot auction start,
    `reclaim_market` closing the DiamondMarket, and the book ≤ 2 × insurance. Open items for the
    delta review: `audit/diamond-design-notes.md` §5. Residual: a held dump above the floor
    can take the borrower's surplus (lenders whole).
