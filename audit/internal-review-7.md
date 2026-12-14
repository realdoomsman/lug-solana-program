# VOUCH (LUG) program — internal review 7 (independent fresh-eyes pass)

| | |
|---|---|
| Target | RC **66d8409**, `programs/vouch/src` |
| Scope | Deliberately away from the oracle and manipulation-cap work of rounds 1–6b: arithmetic and rounding, account validation, Token-2022, Diamond deadlines and grace, tranche accounting under losses, pause semantics, init and upgrade ordering, the PumpSwap CPI, rent and close paths |
| Method | Manual read-only review of every instruction handler and the state, ledger, risk, io, cpi, pump and mint_check modules. Exploit numbers are analytic and labelled as samples. No program code was changed and no PoC tests were written |
| Tests run | `cargo test -p vouch --lib` in WSL (wrapped in `scripts/heavy.sh`, `CARGO_BUILD_JOBS=4`): **61 passed, 0 failed**. The run synced HEAD 06c50b7. Its default build matches the RC: the only source changes after 66d8409 are `devnet-gates` `cfg` lines and `MANIP_CAP_MULT = 1`. The LiteSVM integration suites were not run (they need an SBF build) |
| Reviewer | InternalReview7, 2026-12-12 |

## Verdict: **FAIL — 1 High, 2 Medium**

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 1 | 2 | 2 | 6 |

- **R7-H1:** a Flex auction can be left holding collateral it can never sell. The loan then stays in `Auction` forever: no write-off, interest keeps accruing to lenders on dead principal, and wind-down and reclaim are blocked.
- **R7-M1:** `flag_liquidatable` clears a breach on a same-transaction spot price. A borrower can pump, flag and dump atomically to reset the breach clock, which blocks the auction fallback and can pre-empt keeper liquidations.
- **R7-M2:** one base unit sent to a market's deterministic seller ATA permanently blocks `list_market` for that coin (and `reclaim_market` after listing).

---

## High

### R7-H1 A Flex auction can strand collateral: the loan never leaves `Auction` and its bad debt is never written off

**Location:**
- `instructions/loans.rs:515-547` (`handle_add_collateral`): `require_open()` (`:518`, and `state/loan.rs:129` counts `Auction` as open). `loan.collateral` grows (`:543-544`), but `loan.auction.lot_remaining` does not.
- `instructions/liquidation.rs:580`: `lot_remaining = collateral` is set only at `start_auction`.
- `instructions/liquidation.rs:642-649`: the cusp reset re-prices the lot but does not reset `lot_remaining`.
- `instructions/liquidation.rs:650-652`: `require!(price > 0)`.
- `instructions/liquidation.rs:657`: `tokens = …min(lot_remaining)`.
- `instructions/liquidation.rs:1134-1136` (`needs_write_off`) and `:1143-1144` (`settle_bad_debt`) both require `collateral == 0`.

**Trigger A (lot accounting):** while the loan is in `Auction`, the borrower calls `add_collateral(1)`. The F-1 bound passes because a loan in auction has LTV ≥ LT > LTV0, so `needed` is true. Bidders exhaust `lot_remaining` with debt still outstanding (a shortfall auction, the case M-1's inline write-off exists for). Now `collateral = 1` and `lot_remaining = 0`:
- every `bid_auction` fails `ZeroAmount`;
- `needs_write_off` and `settle_bad_debt` see collateral > 0;
- `liquidate`, `start_auction`, `execute_protection` and `repay_with_collateral` all refuse `Auction`.

An honest borrower who tops up during an auction to rescue the loan, and then doesn't repay, ends up in the same state.

**Trigger B (dust at a cusp reset):** a bidder buys all but a few hundred base units of a shortfall lot late in a round and lets the round expire. At the next bid, `elapsed >= AUCTION_TAIL_S` re-prices the lot:
- `loan_value(dust, flex_collateral)` floors to 0 lamports. At pump prices of about 10⁻³ lamports per base unit, any lot under about 1,000 units is worth 0.
- `value_at(0, …) = 0` for both TWAP floors.
- So `start_price_q64 = 0`, and every bid reverts `AuctionPrice` before the reset can persist.

Within the old round the dust could still be bought for 1 lamport. After the round, nothing can buy it. Diamond is not affected: its floor is never 0, and surrender ends the default.

**Impact (permanent until a program upgrade, or until someone repays the full debt out of pocket):**
- The shortfall never runs the §6.10 waterfall. Backing, insurance and junior never absorb it, so the loss bypasses first-loss capital and is socialised later onto whoever withdraws last.
- `pool.acc_a` keeps the dead loan's `P·r`, so `accrue` credits the tranches with interest that will never be paid: phantom yield, unbounded in time. For example, 10 SOL at 34% APR books about 3.4 SOL per year (sample).
- Senior LPs withdraw instantly at the inflated share price, the M-1 class again (internal-review-1 M-1).
- `total_principal > 0` forever, so `wind_down_distribute` and `wind_down_claim` (`require_distributing`) can never run.
- `market.total_debt > 0` forever, so `reclaim_market` is blocked.

**Fix (all three):**
1. In `add_collateral`, either refuse `LoanStatus::Auction` or add `c` to `loan.auction.lot_remaining`.
2. In the `bid_auction` cusp reset, set `loan.auction.lot_remaining = loan.collateral`. Better, drop `lot_remaining` from the Flex auction (outside trigger A it always equals `collateral`).
3. Give the auction a non-zero price floor: when the re-priced lot is worth 0, keep the previous round's price, or price at least 1 lamport for the whole lot. Also let `settle_bad_debt` write off a loan whose remaining lot quotes to 0 lamports, sending the dust to the insurance vault.

**Tests:**
- Start an auction, `add_collateral(1)`, bid out the original lot below the debt. Assert the loan reaches `BadDebt` (today: stuck in `Auction`, every bid `ZeroAmount`).
- Bid out all but 100 base units of a shortfall lot, warp past `AUCTION_TAIL_S`, bid. Assert the dust sells or the loan is written off (today: `AuctionPrice` forever).

---

## Medium

### R7-M1 A same-transaction pump clears a breach: the borrower can hold off the auction and pre-empt keeper sales

**Location:**
- `instructions/liquidation.rs:243-257` (`handle_flag_liquidatable`): `kind` comes from `h.ltv_spot` only; `BreachKind::None` → `loan.clear_breach()`.
- `state/loan.rs:145` (`clear_breach`): resets `breach_since`, `breach_slot`, `breach_kind` and `liq_rounds`, and moves `Liquidating` back to `Active`.
- What the reset undoes:
  - `liquidation.rs:563-566`: the auction needs `now − breach_since ≥ 60 s` with no fill since;
  - `:378-379`: liquidate needs `breach_since > 0` from an earlier slot;
  - `:413`: the slip ladder is keyed to `breach_since`.

Setting a breach takes a prior-slot confirmation at sale time (H-1). Clearing one takes nothing: anyone can clear it from a spot price they set in the same transaction. Earlier rounds covered the dump-to-flag direction, not pump-to-clear.

**Exploit** (non-expired loan in SOFT or HARD breach): the borrower lands one atomic `[buy x on PumpSwap → flag_liquidatable(loan) → sell x]`, with x sized so the spot LTV dips below LT.
- `breach_since` returns to 0. The next keeper flag restarts the 60 s auction clock and the 3% ladder step.
- `liq_rounds` returns to 0, so the TWAP-gated SOFT-2 path is never reached (the L-7 class, now on demand).
- **Auction fallback:** one bundle every ≤ 59 s keeps `start_auction` permanently `AuctionNotReady`. That is the backstop for exactly the cases where keeper sales fail: the sale window is used up (`SaleCap`), a fast cascade trips `Slippage`, or the oracle is `StaleOracle`.
- **Keeper sales:** with slot priority (a Jito tip), the same bundle placed ahead of the keeper's `liquidate` in the slot after its flag makes that call fail `Healthy`.
- The pumped sample also enters the confirmation ring, raising the sale anchor (R6-L1).

**Cost** (analytic, sample): a round trip at depth x costs ≈ 2·f·x, where x ≈ Qe·(√(1+δ) − 1) lifts the price by δ.
- At Qe = 300 SOL, δ = 10% and f ≈ 0.25–0.3% per side: ≈ 0.07–0.09 SOL per clear, about 4–5 SOL per hour to hold the auction off.
- That is cheap next to the option value of a large under-collateralised loan in a falling market. The loss lands on lenders, since the loan is non-recourse.
- Expired loans are not affected: `Expiry` is time-based.

**Fix:**
- In `flag_liquidatable`, clear a breach only when the loan is also healthy on prior-slot data: require `prices.p_confirm.is_some() && h.ltv_last < lt`, and `h.ltv_conf < lt` when TWAP_2m exists. Otherwise leave the breach (and `breach_since`) as it is.
- Repay, `add_collateral` and the keeper's post-sale check (which uses the real post-trade pool) remain the cure paths.
- Optionally keep `breach_since` across a re-breach within, say, 120 s, so the auction clock can't be reset by a cure-then-re-breach.

**Test:** breach a loan, keeper flags. In the next slot, `[buy, flag, sell]` must leave `breach_since` unchanged (today it is 0). Repeating it every 50 s for 5 minutes must still allow `start_auction` after 60 s.

### R7-M2 Dust in the deterministic seller ATA permanently blocks listing a coin

**Location:** `instructions/markets.rs:104-108` (`list_market`: `require!(token_amount(seller_base_ata) == 0, SellerDirty)`) and `:486-489` (`reclaim_market`, same check before the close).

**Exploit:**
- The seller PDA is `["seller", market]` with `market = ["market", mint]`, and the ATA address is required exactly (`check_seller_token_account`). So `ATA(seller(mint), mint, mint_owner)` can be computed offline for every coin.
- Anyone can create that ATA (ATA create is permissionless) and transfer 1 base unit into it, before ops pre-create the seller accounts or at any time before `list_market`.
- No instruction can move tokens out of it before the market exists, because only the program signs for the seller. So `list_market` fails `SellerDirty` for that mint forever.
- Cost: about 0.002 SOL of ATA rent plus 1 base unit per coin. A competitor can pre-block every graduated coin over the listing threshold.
- After listing, the same dust blocks `reclaim_market` (rent stays locked, and a fresh relist is impossible).

`execute_sale` already tolerates pre-existing seller balances by measuring deltas (`liquidation.rs:171-208`, README invariant 8), so the zero check at listing protects nothing.

**Fix:**
- Drop the zero-balance requirement in `list_market`.
- In `reclaim_market`, burn any seller base balance with the seller's signature (`burn_checked`, signed by the seller seeds) before `token_close`, or transfer it to a treasury-owned token account.

**Test:**
- Pre-create the seller base ATA and send 1 unit to it. `list_market` must succeed (today: `SellerDirty`).
- Reclaim with 1 unit of dust must close the market.

---

## Low

### R7-L1 Seniors can exit at par ahead of a predictable Diamond surrender

**Location:** `instructions/diamonds.rs:1168-1193` (`settle_diamond`), `state/diamond.rs:185-191` (`default_ends_at`, `surrenderable`), `instructions/lender.rs:116-149` (instant senior withdrawal).

**Scenario:**
- A defaulted Diamond loan whose lot trades below its floor cannot sell: the brake and `DiamondFloor` stop slices, and the auction never goes below the floor. It is written off only at surrender, `defaulted_at + 7 d + 600 s`.
- Throughout that week the shortfall is public, but the share prices don't reflect it.
- Seniors withdraw instantly at par. Juniors can't (13-day cooldown, `min(value at request, now)`).
- When insurance and junior don't cover the shortfall, which takes a correlated multi-loan default since the Diamond book is ≤ 2× insurance, the senior part lands on the seniors who stayed.

The Flex M-1 fix made the write-off atomic. Diamond defers it by design (D4-H1), so this residual is new.

**Fix:**
- At `mark_diamond_default` (and on each slice or bid), book a provision of `max(0, payoff − value of the lot at min(TWAP30, p_mid))` through `absorb_loss`, and reverse it from recoveries, as `credit_recovery` does for junior.
- Or route senior withdrawals through the FIFO queue while any Diamond default with lot value < payoff is open.

At minimum, document it next to D4-N3 in SECURITY-FINDINGS.

### R7-L2 After a junior wipe the tranche has no dead shares; its residual assets have no owner

**Location:**
- `state/pool.rs:120-123`: the wipe sets junior shares to 0, which also drops the dead shares minted at `initialize`.
- `state/pool.rs:131-138`: `shares == 0` mints 1:1.
- `instructions/lender.rs:327-331`: the last holder burns every share for `min(value at request, now)` and leaves the difference in `assets`.
- `state/pool.rs:97-110`: the junior's 2×-weighted income keeps flowing to those assets.

**Scenario:** after a wipe the sole junior LP exits. The interest accrued during the 13-day cooldown stays as junior assets with `shares = 0`. That balance keeps taking income at weight 2 (taken from senior). The next junior depositor, even with 1 lamport, is minted shares 1:1 and owns all of it.

Small (≈ junior APR × 13 days on the last position, plus what it earns while ownerless), but it moves value from senior to an arbitrary depositor.

**Fix:**
- When a junior burn leaves `shares == 0 && assets > 0`, move the residual to senior assets.
- Re-seed `DEAD_SHARES_LAMPORTS` of junior dead shares after an epoch bump, funded from insurance, so the tranche never returns to `shares == 0`.

---

## Info

- **R7-I1 — the Diamond final round can last seconds.** Bids stop at `default_ends_at = defaulted_at + 7 d + 600 s` (`diamonds.rs:1042`). The final round, though, starts only at the first bid after 7 d that finds the previous round expired (`:1049-1059`). A non-final reset at 7 d − 1 s pushes the final round's start to 7 d + 599 s, leaving it 1 s.
  - Every round already decays to max(cusp, floor), so lenders lose nothing.
  - The borrower's surplus over the payoff, which the final round would have paid out, goes to junior and insurance via surrender.
  - Fix: store `final_ends_at = start_ts + AUCTION_TAIL_S` when the final round starts, and use it in `bid_diamond_auction` and `surrenderable`.
- **R7-I2 — the grace fee is dropped when a sale settles the loan.** Only `repay_diamond` collects `grace_fee_due` (`diamonds.rs:574-591`). Slices and auction fills split proceeds with `diamond_split` only (`:908-912`, `:1092`). A defaulted loan settled by sales never pays its accrued grace fee (up to 1.5 daily rates). Collect it from proceeds before the debt, or document that the penalty replaces it.
- **R7-I3 — D4-L1 residual.** An early full repay books the whole unearned lender fee in one step (`state/diamond.rs:209-215`, `diamonds.rs:593`). A borrower who is also a senior LP can deposit, repay early and withdraw, recapturing its pro-rata share of its own fee. The effect is bounded by the fee and needs capital comparable to the pool.
- **R7-I4 — wind-down freezes collateral withdrawals.** `withdraw_collateral` is gated on `PAUSE_BORROW` (`loans.rs:705`), which `enter_wind_down` sets (`admin.rs:329`). During wind-down a borrower can only repay and close, not withdraw excess collateral. A guardian `PAUSE_BORROW` also blocks `extend_loan`, so loans can run into expiry while paused. Confirm this is intended, and say so in the user-facing pause copy.
- **R7-I5 — bad-debt counter misses three paths.** `borrower_stats.bad_debt_lamports` is not updated by the inline write-offs in `bid_auction` (`liquidation.rs:714-729`, no `borrower_stats` account), `sell_diamond_slice` (`diamonds.rs:918-935`) or `bid_diamond_auction` (`:1103-1120`). The counter is reporting-only on chain; anything off chain that reads it (credit history, rewards eligibility) under-counts.
- **R7-I6 (post-RC, for the record) — the devnet guard depends on P-7.** The `devnet-gates` guard (HEAD `lib.rs:228-241`) compiles a gated build only with `5ngdq…`, but the RC's `declare_id!` is that same key. The guard protects mainnet only once P-7 replaces the program ID for the mainnet build. Add a CI check that the mainnet build's `declare_id!` ≠ `DEVNET_PROGRAM_ID`.

---

## Checked, no issue found

- **Shares and rounding:**
  - Deposits mint `floor`; withdrawals and wind-down claims pay `floor`.
  - Queued requests are valued at payment.
  - `queued_value` (floor of the sum) ≥ the sum of per-request floors, so the reserve covers the queue.
  - Junior completion pays `min(at request, now)` and burns all shares; the residue stays with the tranche (but see R7-L2).
  - Interest: per-loan `ceil` against pool `floor` with carry. `write_off` books principal plus the lender share of base interest, matching what `accrue` credited.
  - Capitalisation (`apply_payment` with 0) credits the unbooked protocol share to lenders, consistently with the principal increase.
- **Casts and overflow:** `overflow-checks = true` in release. Every u128→u64 goes through `to_u64` or a saturating `unwrap_or`. `value_at` saturating to `u64::MAX` makes `ltv_last` smaller, i.e. fails toward "not confirmed".
  - `idle_lamports − p` in `open_loan` and `open_diamond` is guarded by `p ≤ free_liquidity`.
  - Share supply can grow multiplicatively only through repeated near-wipes; that is not practical.
- **Accounts:**
  - Every loan-bound account is pinned by `has_one`, an `address =` or a market constraint.
  - Backing, Diamond and blocked-wallet PDAs are seed-derived; the optional ones are loaded with owner, discriminator and market checks.
  - `process_withdrawals` re-derives each request PDA and checks `seq`.
  - `crank_prices` re-derives the oracle and pins the pool, vaults and mint.
  - Third-party closes pay the canonical ATA.
  - `init` and `create_pda` take over pre-funded PDAs.
- **Token-2022:**
  - The mint TLV allowlist (18–23) rejects fee, hook, delegate, close-authority, pausable, scaled and interest extensions; the fingerprint is re-checked on every price read; there is no mint or freeze authority.
  - The loan vaults are ATAs owned by program PDAs, so nobody can add account extensions to them.
  - A borrower-side CpiGuard or MemoTransfer only affects the borrower's own account; keepers can pass any borrower-owned account, including a freshly created one.
- **Diamond deadlines:**
  - `defaultable` is time-only and `accrue_grace` is bounded to [maturity, maturity + 24 h].
  - `fee_earned` books in full at maturity, full repay or default, and `unearned` drains to 0 before `total_principal` can reach 0, so wind-down sees no stranded fee.
  - The floor holds in every round, and a sale at the floor never raises the next floor.
  - Surrender captures `surrender_epoch` before the write-off, so a wipe caused by the surrender itself routes recovery to insurance.
- **Tranche waterfall:**
  - `absorb_bad_debt` runs backing → insurance (CPI before direct debits) → junior → senior.
  - `absorb_loss` bumps the epoch only on a full junior wipe.
  - Epoch checks void stale positions and unstakes in `deposit`, `request`, `complete`, `cancel` and `wind_down_claim`.
- **Pauses:**
  - Repay, `close_*`, `mark_diamond_default`, `settle_*`, `process_withdrawals` and `complete_junior_withdraw` take no flag.
  - Guardian `LP_WITHDRAW` (24 h) and `LIQUIDATE` (6 h) are one-shot until an admin re-arm, and auto-expire in `paused()`.
  - Every caller passes a single scope.
- **Init and upgrade:**
  - `initialize` is gated on the upgrade authority and funds dead shares in both tranches.
  - Diamond needs both `set_diamond_book` and `raise_diamond`; a guardian-created book starts at cap 0.
  - v1 oracles fail closed in `observe` until the permissionless `migrate_oracle`; `add_collateral` handles v1.
- **PumpSwap CPI:**
  - Pool, vaults, global config, fee config, LP mint, event authority and program are all pinned; the buyback recipient is checked against `GlobalConfig`.
  - Base and quote deltas are measured, so a sale cannot report fake proceeds.
  - The WSOL close and re-create is rent-neutral, and donated WSOL ends up as untracked vault surplus.
- **Rent and close:**
  - The vault rent invariant holds (`check_vault`).
  - Direct lamport edits come after the last CPI (`process_withdrawals`, `wind_down_claim`, `absorb_bad_debt`, `reclaim_market`).
  - Rent always returns to the recorded `rent_payer`.

## Coverage

- **Read in full:**
  - `instructions/` (admin, lender, loans, liquidation, diamonds, markets, backing, wind_down);
  - `state/` pool, loan, diamond, market, config, misc;
  - `ledger.rs`, `math.rs`, `util.rs`, `io.rs`, `cpi.rs`, `mint_check.rs`;
  - `risk.rs` (at 66d8409);
  - `pump.rs` (parsers, snapshot, fee tiers, token readers).
- **Skimmed:** `state/oracle.rs`, the window and budget accounting only. TWAP, `confirm_pair` and `sale_anchor` were covered in rounds 1–6b.
- **Not done:**
  - LiteSVM integration and fuzz suites (they need an SBF build);
  - PoC tests for the findings (the assignment excluded program changes);
  - pump's own `sell_v2` behaviour beyond the account list.

---

## Fix status (ProgramFix7, 2026-12-12)

Code: program **`ef0ef5f`** (fixes, tests, IDL) and **`c95b39b`** (TS client IDL copies, its tests and the Surfpool Diamond e2e accounts). The commits after `c95b39b` that write this section change only docs and integration tests, so the binary equals `c95b39b`'s; the release-candidate commit is the newest of them, named in READINESS A-14 and `ops/mainnet/audit/VERIFIED-BUILD.md`. It replaces RC `66d8409`: verifiable-build executable hash **`b2ca8abc444bee08715f1b3ce0607570b502a61375a75abad7ef275a5a99408c`**, file SHA-256 `487f99ca3d1814bd2c0c3eaaf54b42de6f8a8d39a1ee16ff2fa391407becc058` (1,610,616 bytes, e_flags 0x3), two byte-identical clean-clone `solana-verify` builds at `c95b39b` with the pinned 4.4.2 image. It still carries the dev program ID (P-7).

Tests: `cargo test --no-fail-fast` in WSL (`heavy.sh`, `CARGO_BUILD_JOBS=4`): **218 passed, 0 failed** (lib 64, fuzz_lifecycle 1, golden 1, prop_math 16, backing 7, diamond 27, liquidation 41, loans 17, lp_withdraw 1, malicious_cpi 9, market 16, oracle_attack 5, pool 9, upgrade 1, wind_down 3). `clients/ts` `npm test` 6/6. Every new integration test was run against the RC binary (`66d8409` = HEAD `960c36a`, rebuilt on the host to the recorded file SHA `742c99b8…`) and failed on the exploit path: trigger A stuck in `Auction` with the 0.01 SOL top-up (363,307,749 tokens) left and `lot_remaining` 0, every bid `ZeroAmount`; trigger B `AuctionPrice` on the dust bid after the cusp reset; M1 `breach_since` 0 after the first pumped flag; M2 `SellerDirty` at listing; I2 no grace fee accrued at the default. Compute at the new code (LiteSVM, asserted ≤ 70% of the 300k keeper limit): `sell_diamond_slice` 194,502 CU, `bid_diamond_auction` 89,894.

| ID | Status | What changed | Tests |
|---|---|---|---|
| R7-H1 | **Fixed** | (1) `add_collateral` refuses `Auction` (`BadLoanStatus`). Refusing rather than growing `lot_remaining`: nothing takes a loan out of the auction except full repayment or selling the lot, so a top-up rescues nothing and would only be auctioned; the borrower's cure is `repay`. (2) Every bid offers the whole remaining `collateral`; `lot_remaining` is set to it at each round and after each fill (kept for the account layout and reporting), so the two cannot diverge by any path. (3) `flex_auction_price`: the decayed price never goes below ⌈2⁶⁴/lot⌉, at which the whole remaining lot costs 1–2 lamports. A lot whose anchored value floors to 0 (dust, a dead coin) therefore always sells; the bid that empties the collateral runs the inline write-off (backing → insurance → junior → senior). No separate write-off path was added: the floor makes the existing inline one reachable from every state, and anyone (the keeper included, off-chain) can close a dust lot for ≤ 2 lamports. The floor never lowers a real price | `r7_h1_top_up_during_auction_cannot_strand_the_loan`, `r7_h1_dust_left_at_a_cusp_reset_still_sells`, lib `every_lot_has_a_bid_price` |
| R7-M1 | **Fixed** | `flag_liquidatable` still records a breach on the spot, but clears one only if the loan is also healthy at `Prices::p_cure` = the **lower** of the two newest earlier-slot confirmation samples (`Oracle::cure_pair`, newer ≤ 15 s; the mirror of `confirm_pair`, which takes the higher) **and**, when the ring has one, on TWAP_2m. The review suggested `ltv_last` (`p_confirm`, the higher of the pair); one pumped sample left by an earlier bundle would pass that, so the lower is used. Without the samples the breach (and `breach_since`, `liq_rounds`, `Liquidating`) stays; full repay, a top-up then a flag, and the keeper's post-sale check (real post-trade pool) still cure. `Flagged.kind` now reports the breach kept. The optional 120 s re-breach memory was not added: a clear now needs a recovery that two keeper samples ≥ 2 s apart and TWAP_2m confirm | `r7_m1_same_tx_pump_cannot_clear_a_breach` (six `[pump, flag, dump]` bundles over 5 min between keeper cranks; `breach_since` unchanged; `start_auction` then succeeds), `r7_m1_a_held_recovery_still_clears_the_breach` |
| R7-M2 | **Fixed** | `list_market` no longer requires a zero seller base balance: `execute_sale` measures base and quote by delta and checks the seller base balance returns to its pre-sale value (invariant 8; `dust_donations_to_seller_do_not_brick_liquidation` already covered sales with 1,000 units of dust). `reclaim_market` burns whatever the seller base ATA holds (`burn_checked`, seller PDA seeds) and then closes it; `ReclaimMarket` gains a writable `mint` (address = `market.mint`), appended last | `r7_m2_seller_dust_blocks_neither_listing_nor_reclaim` (a real `transfer_checked` of 1 unit before listing; listing succeeds; reclaim closes the ATA and the mint supply drops by 1) |
| R7-L1 | **Not fixed; documented** | The provision (book `payoff − value(lot)` at default through `absorb_loss`, reverse it from recoveries) needs a per-loan provision field (a `DiamondLoan` layout change), a manipulation-resistant lot value at every slice and bid, and new interplay with `recover_junior`/insurance refills at surrender; routing senior exits through the FIFO queue while any underwater default is open needs a market-wide indicator and changes the instant senior liquidity the product promises. Both are design changes, not a small safe fix, and belong in the external audit's scope. The exposure is bounded: a senior loss needs a shortfall beyond insurance and junior, and the Diamond book is ≤ 2 × insurance and ≤ 20% of capital, so it takes correlated defaults. Documented next to D4-N3 in `SECURITY-FINDINGS.md` | — |
| R7-L2 | **Fixed** | `Pool::burn_shares`: a junior burn that leaves 0 shares moves the tranche's remaining assets to senior (vault idle unchanged), so the next junior depositor, minted 1:1, owns only its deposit. Re-seeding dead shares from insurance was not chosen (it spends insurance and needs the insurance account in every junior path) | lib `junior_residual_after_last_exit_goes_to_senior` |
| R7-I1 | **Fixed** | `DiamondLoan::default_ends_at` = max(bound, `auction.start_ts` + 600 s) while the final round runs (no layout change: the final round's start is `auction.start_ts`, and it never resets). `start_diamond_auction` now refuses past the bound (`AuctionOver`), so a final round can start at most at bound − 1 and ends at most one round after it. `surrenderable` follows | lib `late_final_round_runs_a_full_round` |
| R7-I2 | **Fixed** | `mark_diamond_default` accrues the grace fee to the end of the grace. `sell_diamond_slice` sizes the sale for payoff + `grace_fee_due` and `bid_diamond_auction` targets it; after `diamond_split`, the grace fee due comes out of the **borrower's surplus only** (never ahead of debt and π, so it cannot cause a shortfall or move the D4-H1 floor), split like interest as in `repay_diamond` (lender share booked, insurance, treasury/backing). What the surplus does not cover is dropped. `DiamondSliceSold` and `DiamondAuctionBid` gain `grace_fee`; both instructions gain `treasury` (appended) | `default_sale_returns_surplus_sol_and_rest_to_borrower` (grace accrued at default, paid by the settling slice, exact lender and insurance shares); the fuzzer checks every slice and bid split including the grace fee |
| R7-I3 | **Accepted** | Recapturing one's own unearned-fee step needs senior capital comparable to the pool and is bounded by the fee itself; smoothing the step would need a per-loan schedule unwound at repay. Unchanged | — |
| R7-I4 | **Confirmed intended** | `withdraw_collateral` and `extend_loan` are the oracle-priced ways to raise a loan's exposure, so they sit under `PAUSE_BORROW` with `open_loan`/`open_diamond`, which `enter_wind_down` sets. During a pause or wind-down a borrower can always repay (never paused), add collateral and close, which returns all collateral. A loan can reach expiry while paused; the user-facing pause copy now says so (app) | — |
| R7-I5 | **Fixed** | `bid_auction`, `sell_diamond_slice` and `bid_diamond_auction` take `borrower_stats` (appended) and add every inline write-off to `bad_debt_lamports` | `r7_h1_*` assert the counter |
| R7-I6 | **Gate added** | `scripts/check-release-id.sh` fails while `declare_id!` is the devnet key, while `Anchor.toml` has no matching `[programs.mainnet]` entry, or if `DEVNET_PROGRAM_ID` was edited. It fails today by design (P-7 not done); RUNBOOK-DEPLOY §2 step 1 runs it after the ID change. Checked at `c95b39b`: a `devnet-gates` build at a non-devnet ID fails to compile (`devnet-gates builds only with the devnet program ID`), and the default build at that ID compiles | — |

Notes for the re-review:
- **Diamond auction and dust (the R7-H1 pattern):** not affected. `diamond_auction_price` never goes below the D4-H1 floor ⌈payoff·2⁶⁴/collateral⌉, which is > 0 while debt is left, and a fill must pay ≥ ⌈tokens·floor⌉ ≥ 1 lamport; Diamond collateral cannot be added; and an unsold lot ends at `default_ends_at` through `settle_diamond` (surrender), so a Diamond default always ends.
- **R7-M1 test:** each round the attacker also leaves one pumped confirmation sample in an earlier slot (`[pump, crank, dump]` 3 s before `[pump, flag, dump]`); the breach holds. Those pumped samples also hold TWAP_2m up while the bundles run, so `start_auction`'s C-1 TWAP_2m confirmation (`NotConfirmed`) waits until keeper samples bring it back (the test then opens the auction on the original breach clock). That is the existing C-1 trade-off, paid for by a round trip per sample, not a breach reset.
- **Cure paths:** a top-up or a partial repay does not clear a breach by itself; the next flag does once two earlier-slot samples and TWAP_2m show health. Until then `withdraw_collateral` and `extend_loan` stay blocked (`breach_since == 0` gate).

Invariants kept: k ceiling 8000 bps untouched; R4-1 (`min_px_q64`, median-of-3 sale anchor, 6% oracle slip cap) untouched; `DEVNET_PROGRAM_ID` untouched. Interface changes (all accounts appended last, so older clients' account order is unchanged): `bid_auction` + `borrower_stats`; `sell_diamond_slice`, `bid_diamond_auction` + `treasury`, `borrower_stats`; `reclaim_market` + `mint` (writable); events `DiamondSliceSold`/`DiamondAuctionBid` + `grace_fee`; `Flagged.kind` semantics. No account layout changed (`test_upgrade` green).

Also run: long fuzz `FUZZ_EPISODES=64 FUZZ_STEPS=300 --release` green (64 episodes, 119,534 successful txs); `cargo test --features devnet-gates` 210 passed, 9 ignored (mainnet-pinned).

Left for the re-review: R7-L1 (design decision above) and the Surfpool fork cases at the new code (not run here; they need the machine-wide fork lock). Off-chain mirror (`@vouch/solana` IDL, keeper flag-clear rule and dust bid, Diamond grace sizing, API/UI copy) is in the app repo; see READINESS A-14.

**Outcome (2026-12-12):** internal review 8 (`audit/internal-review-8.md`) passed RC `28e47bd`. R7-I1's remaining start window (R8-I1) is fixed in `d7d03ab`. Owner decisions via Main: **R7-L1 accepted as a documented Low** with a launch condition under O-20 (Diamond book cap ≤ 1 × spendable insurance until a provision or senior-exit gate lands); the R7-M1 TWAP_2m hold-off residual (R8-I2) is accepted and goes into the external audit's oracle scope.
