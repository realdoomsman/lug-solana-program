# VOUCH (LUG) program — internal review 8 (re-review of the R7 fixes)

| | |
|---|---|
| Target | RC **28e47bd** (code = `c95b39b`; fixes `ef0ef5f`; docs/tests `0660b31`, `28e47bd`). Verifiable-build executable hash `b2ca8abc…408c`, file SHA-256 `487f99ca…c058` |
| Diff reviewed | `66d8409..28e47bd`: `programs/vouch/src` (15 files, +342/−42; this includes the `devnet-gates` commits `5e8999f`/`35e9ca0` that review 7 already covered), the new and changed tests, `scripts/check-release-id.sh` and the IDL. App mirror commits `81fa933`, `7e90126`, `838851c` and `f3f49c1` (keeper, core, indexer, API, web and bot) |
| Method | Manual read-only review of every changed handler, with the code around it: `liquidation.rs` (flag, liquidate, start/bid auction, write-off), `loans.rs` (add_collateral, repay, withdraw), `diamonds.rs` (default, slice, auction, settle, repay), `markets.rs` (list, reclaim), `pool.rs`, `lender.rs` (the junior paths), `wind_down.rs`, `oracle.rs` (the pair functions, `twap_conf`), `io.rs`. For each fix: the closure argument, plus a hunt for regressions (new DoS paths, traps, value moves). Numbers are analytic samples. No program code was changed |
| Tests run | WSL mirror synced to `28e47bd` (`scripts/wsl-sync.sh`). `target/deploy/vouch.so` SHA-256 = `487f99ca…c058`, the RC file hash, so the LiteSVM suites ran against the RC binary. Commands, each through `scripts/heavy.sh` with `source scripts/wsl-env.sh`: `cargo test -p vouch --no-fail-fast --lib` plus every integration target. **218 passed, 0 failed**: lib 64, diamond 27, liquidation 41, loans 17, market 16, pool 9, upgrade 1, fuzz_lifecycle 1, golden 1, prop_math 16, backing 7, lp_withdraw 1, malicious_cpi 9, oracle_attack 5, wind_down 3. `scripts/check-release-id.sh` exits 1 by design (devnet `declare_id!`; no `[programs.mainnet]` in `Anchor.toml`) |
| Reviewer | InternalReview8, 2026-12-12 |

## Verdict: **PASS**

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 0 | 0 | 0 | 2 |

- R7-H1, M1, M2, L2, I2, I5 and I6 are **closed**.
- R7-I1 is **partly closed**. A final round that starts now runs its full 600 s. A reset in the last 600 s before 7 d can still leave a window as short as 1 s in which to *start* the final round (**R8-I1**, Info, same impact class as R7-I1).
- The R7-M1 fix leaves the TWAP_2m hold-off already noted in the fix status. It is the existing C-1 trade-off, now at roughly 15× the R7 cost (**R8-I2**, Info, accepted).
- I found no regression at High or Medium. The new required accounts, the `add_collateral` refusal, the grace fee taken from the surplus and the move of junior leftovers to senior all check out (see "Regression hunt").
- **R7-L1:** accept it for this RC as a documented Low, with a launch condition on the Diamond book (see the recommendation below).

---

## R7 closure

| ID | Status | Evidence (HEAD `28e47bd`) |
|---|---|---|
| R7-H1 | **Closed** | Trigger A can't happen: `loans.rs:522` refuses `add_collateral` in `Auction`, and the lot is always the whole collateral (`liquidation.rs:687`, `:719`). Trigger B can't happen: `flex_auction_price` (`liquidation.rs:568-572`) never quotes below ⌈2⁶⁴/c⌉, and a bid that empties the collateral always runs the write-off (`:751-765`). Tests: `r7_h1_top_up_during_auction_cannot_strand_the_loan`, `r7_h1_dust_left_at_a_cusp_reset_still_sells`, lib `every_lot_has_a_bid_price` (all green on the RC binary) |
| R7-M1 | **Closed** (residual R8-I2) | `flag_liquidatable` clears a breach only through `cured_on_prior_prices` (`liquidation.rs:54-60`, `:273-276`): the spot must be healthy, `Prices::p_cure` (`Oracle::cure_pair`, `oracle.rs:387`, the lower of the two newest earlier-slot samples, newer ≤ 15 s) must be healthy, and TWAP_2m must be healthy when it exists. Test: `r7_m1_same_tx_pump_cannot_clear_a_breach`; the honest cure is covered by `r7_m1_a_held_recovery_still_clears_the_breach` |
| R7-M2 | **Closed** | `list_market` no longer checks the seller base balance (`markets.rs:104-110`). `reclaim_market` burns the balance with the seller PDA's signature, then closes the account (`markets.rs:492-496`). Test: `r7_m2_seller_dust_blocks_neither_listing_nor_reclaim` |
| R7-L1 | Not fixed, documented | Decision recommendation below |
| R7-L2 | **Closed** | `Pool::burn_shares` (`pool.rs:168-177`). Lib test `junior_residual_after_last_exit_goes_to_senior` |
| R7-I1 | **Partly closed** | A late final round now runs in full (`state/diamond.rs:189-196`), and `start_diamond_auction` refuses past the bound (`diamonds.rs:1016`). The window in which the final round can *start* can still shrink to 1 s (R8-I1) |
| R7-I2 | **Closed** | Grace accrued at default (`diamonds.rs:731`). Slices and bids are sized for payoff + grace (`:894`, `:1116`). `take_grace_fee` takes it from the surplus only (`:63-75`, `:944`, `:1143`) |
| R7-I3 | Accepted (unchanged) | — |
| R7-I4 | Confirmed intended | App copy and API `BORROW_PAUSED` (`838851c`) |
| R7-I5 | **Closed** | `borrower_stats` is updated in `bid_auction` (`liquidation.rs:765`), `sell_diamond_slice` and `bid_diamond_auction` (`diamonds.rs` after each `write_off_diamond`) |
| R7-I6 | **Closed as a gate** | `lib.rs:228-241` compile guard plus `scripts/check-release-id.sh` (run here: FAIL while P-7 is open, as intended) |

---

## Verification detail

### R7-H1: lot, price floor, rounding, write-off

**Lot accounting.**
- `add_collateral` is the only instruction that raises `Loan.collateral` (the other matches for collateral increases are Diamond, `open_loan` totals and `add_collateral` itself).
- It now rejects `Auction` after `require_open` (`loans.rs:521-522`).
- Independently of that, `bid_auction` sets `lot_remaining = collateral` before pricing (`:687`) and after each fill (`:719`), and sizes on `c` alone (`tokens = max_tokens.min(c).min(needed)`, `:692`). So the lot and the collateral cannot diverge even if a future path adds collateral.
- `lot_remaining` is now reporting-only for Flex. Diamond still uses it, but Diamond collateral cannot be added.

**Floor math.** `flex_auction_price` returns max(⌊start·(10⁴ − decay)/10⁴⌋, ⌈2⁶⁴/c⌉), with `elapsed` clamped to [0, 600].
- *Whole-lot cost.* For the whole lot c (1 ≤ c < 2⁶⁴), 2⁶⁴ ≤ c·⌈2⁶⁴/c⌉ < 2⁶⁴ + c < 2·2⁶⁴. So the cost ⌈c·⌈2⁶⁴/c⌉/2⁶⁴⌉ is exactly 1 lamport when c divides 2⁶⁴ (a power of two) and 2 otherwise. This matches the "1–2 lamports" claim and the lib test's range (lots 1 … u64::MAX).
- *Partial bids.* Any t ≥ 1 tokens cost ≥ 1 lamport (ceil). Buying the dust in pieces is never cheaper than buying it whole.
- *Rounding direction.* The price floors and the cost ceils (`mul_div_ceil`, `:697`), both against the bidder. At the floor price, `needed` = ⌈target·2⁶⁴/price⌉ ≈ target·c ≥ c for any target ≥ 1. So a floor-priced bid always takes the whole lot (capped only by `max_tokens`), and the bid that empties the collateral is reachable.
- *Real lots.* The floor binds only when the decayed price values the whole lot below about 1 lamport. The start price is still anchored by `auction_price` (spot, TWAP_2m, 50/90% of TWAP30; C-1 unchanged). So the floor can neither undercut nor meaningfully raise a real lot.
- `cost > 0` is now always true for `tokens > 0`, so the old `AuctionPrice` dead end (`price == 0`) is gone.

**Remaining preconditions on a dust bid.** All are temporary:
- `PAUSE_LIQUIDATE` (6 h, one-shot);
- same slot as the start;
- `sale_cap`, which only needs the window at ≥ 1% of its limit; dust has ~0 anchor value, so the charge is 0.

None depends on the lot's value.

**The waterfall always completes.** When `needs_write_off` holds (`collateral == 0`, debt > 0, `:1171`), `write_off_bad_debt → absorb_bad_debt` runs inline (`:751-765`). Every step is bounded by a `min`:
- backing: ≤ balance above rent;
- insurance: ≤ `spendable`;
- tranches: `Pool::absorb_loss` takes `min` per tranche (`pool.rs:113-126`), and `bad_debt_total` still books any excess.

So the write-off cannot revert for lack of funds. `settle_bad_debt` stays the permissionless fallback.

**Phantom accrual and wind-down/reclaim blocking** (the impacts R7 listed) end with the loan.

### R7-M1: clearing on the lower prior-slot price, and the TWAP_2m residual

**The rule.**
- `observe` computes `p_cure` before it appends this transaction's sample (`io.rs:251`, then `observe_with`). So a same-transaction pump never counts.
- `newest_pair` (`oracle.rs:367-376`) takes the two newest samples from earlier slots (≥ 2 s apart, distinct slots) and requires the newer one to be ≤ 15 s old. `cure_pair` takes the min of the two.
- The cure therefore needs **both** samples healthy. One pumped sample left by an earlier bundle is not enough.
- Health is measured on the current collateral and debt (`value_at(h.value, p, p_mid)`). A real top-up or partial repay therefore cures on the next flag once the samples exist. The borrower can produce those samples permissionlessly: each flag writes one.

**Not cured.** Nothing is reset: `breach_since`, `breach_slot`, `liq_rounds` and `Liquidating` stay. The breach can still not hurt a healthy loan:
- `liquidate` needs a spot breach (`Healthy`);
- `start_auction` needs spot, TWAP_2m and TWAP30 breaches (`:597-603`).

**TWAP_2m = None** (ring under 80% coverage) lets `p_cure` alone clear the breach. This adds no auction exposure: in the same state `start_auction` fails `NotConfirmed` (`ltv_conf` = 0 < LT).

**`Flagged.kind`** is now the breach kept. The app indexer (`7e90126`, `indexer.ts:306-317`) treats 0 as clear and anything else as keeping `breachSince`, which matches.

**Residual: R8-I2.**

### R7-M2: dust burn and the authority used

- **Accounts.** The ATA address is pinned to `market.seller_base_ata`, the authority to `market.seller` (PDA `["seller", market]`, the ATA owner checked at listing), the token program to `market.mint_owner`, and the mint to `address = market.mint` (writable, as `burn_checked` requires). The burn is signed with the seller seeds and skipped at 0 (`cpi.rs` `token_burn`). After it the balance is 0, so `close_account` succeeds.
- **Nothing a third party can do blocks the burn or the close.**
  - The mint has no freeze authority (allowlist and fingerprint).
  - Transfer-fee withheld amounts and pausable mints are rejected.
  - An ATA-program account carries only ImmutableOwner.
  - Account-level extensions (CpiGuard, MemoTransfer) and delegates need the owner's signature, i.e. the seller PDA's.
- **At listing.** The removed check protected nothing: every sale measures base and quote by delta and requires the seller base balance to return to its pre-sale value (`execute_sale`, `liquidation.rs:203-205`). Donated WSOL ends up in the pool vault (at sale) or the treasury (at reclaim, where a native account can be closed with a balance).

### R7-L2: junior leftovers move to senior

- The move fires only when the junior tranche's **total** shares reach 0. A pending `JuniorUnstake` keeps its shares in the tranche until `complete` burns them, so no holder or pending exit is skipped.
- Shares can reach 0 only after a wipe dropped the dead shares.
- After the move, every inflow to junior is gated on shares > 0 or assets > 0:
  - `book_lender_income` gives junior 0 when its assets are 0;
  - `credit_recovery` requires `shares > 0` (`diamonds.rs:852`);
  - `book_distribution` in wind-down gives an empty junior nothing.

  So no new ownerless balance can build up.
- The vault idle total is unchanged, so `check_vault` holds.

### R7-I2: grace fee taken only from the surplus

- `penalty_split` caps the penalty at D·π. Proceeds above D·(1+π) therefore fall entirely into `surplus`, and the extra tokens sold for the grace fee raise the grace fee and nothing else. A slice at the D4-H1 floor pays at most the payoff, so the grace fee can never create a shortfall or move the floor.
- **Lamport flow.** Proceeds = keeper + insurance + lender penalty + debt + grace (lender part booked to idle; insurance part sent with `insurance_fee`; treasury part via `pay_treasury_share`, `backing` is `mut` in both structs) + the reduced surplus. `check_vault` closes each handler.
- `accrue_grace` after default is a no-op: the accrual window ends at `term_end + 24 h`, before `defaultable`. Calling it in the slice and the bid is harmless.

### R7-I5, R7-I6

- **I5.** All three inline write-off paths now add `loss` to `borrower_stats.bad_debt_lamports`.
- **I6.** `check-release-id.sh` parses `declare_id!`, `DEVNET_PROGRAM_ID` and `[programs.mainnet]`. It fails today on the first two conditions, as intended until P-7.

---

## Regression hunt (no finding above Info)

- **New required accounts (DoS check).**
  - `bid_auction`, `sell_diamond_slice` and `bid_diamond_auction` now need `borrower_stats` (`Account<Borrower>`, `bump = borrower_stats.bump`). It is `init_if_needed` at `open_loan` (`loans.rs:265`) and `open_diamond` (`diamonds.rs:363`), and no instruction closes it. Every loan's borrower has one, so a borrower cannot block bids or slices on their own loan by removing it.
  - `treasury` is the pool's treasury PDA (a system account that always exists).
  - The `mint` in `reclaim_market` cannot be closed: Token-2022 close authority is rejected, and SPL mints can't be closed.
  - All are appended last.
  - The app resolves them from IDL seeds (`81fa933`) and keeps `borrower_stats` inline in the Diamond lookup-table transactions.
  - CU at the new code (fix status): slice 194.5k, Diamond bid 89.9k, under the 300k keeper limit.
- **`add_collateral` refusal: no trap.**
  - A loan in `Auction` can always leave by `repay`: never paused, oracle-free, `Auction` counts as open, and a full repay → `Repaid` → `close_loan` returns the vault.
  - A top-up during the auction never ended it before either; it only added unsellable tokens (trigger A).
  - Racing a top-up against `start_auction` now fails cleanly (`BadLoanStatus`) instead of stranding tokens.
  - The API refuses with `LOAN_IN_AUCTION`, and the web and bot hide the top-up (`838851c`).
- **M1 side effects.**
  - An uncured breach keeps `withdraw_collateral` and `extend_loan` blocked (`breach_since == 0` gates, `loans.rs:711`, `:761`) until a confirmed flag.
  - On a re-breach the loan keeps the old `breach_since`, so the slip ladder and the 60 s auction clock run from the original breach.
  - Both are the intended M1 semantics (the cure lags real recovery by at most ~2 min of TWAP_2m). The borrower can force the samples with permissionless flags.
- **Grace fee and the D4-H1 floor:** see R7-I2 above; no shortfall path.
- **Junior → senior move:** see R7-L2 above; no pending exit or same-epoch holder loses value.
- **Wind-down:** `require_distributing` needs `total_principal == 0`. With H1 closed, no Flex loan can hold that open forever. Diamond ends at surrender (unchanged).
- **Keeper mirror** (`7e90126`, `f3f49c1`):
  - `decide` now returns only a `dust_bid` for `Auction` loans: the whole lot, ≤ 100,000 lamports, passed as `max_lamports`, so the program caps the spend.
  - The flag-clear rule mirrors `cure_pair` and TWAP_2m, with paced samples instead of a flag per tick.
  - `curePair`/`confirmPair` share `newestPair` like the program.
  - Live decisions read the chain Loan (`loanFromAccount`, which reads `auction.start_ts`). The dry-run DB path is approximate, as documented.
  - The indexer keeps `lotRemaining = collateralAfter`.

---

## Info

### R8-I1 The final Diamond round can still be skipped when a non-final round resets in the 600 s before 7 d (R7-I1 partly closed)

**Location:**
- `instructions/diamonds.rs:1091` (`require!(n.ts < default_ends_at())`, evaluated before the reset);
- `:1102-1108` (the reset sets `auction_final = n.ts − defaulted_at ≥ 7 d`);
- `:1028` (the same rule in `start_diamond_auction`);
- `state/diamond.rs:189-196` (`default_ends_at` = the bound unless a final round is running).

**Trigger:**
- Any bidder buys 1 token at the round-start price at 7 d − 1 s, just after a non-final round expired. This resets a **non-final** round that runs to 7 d + 599 s.
- At reset time `default_ends_at()` is the plain bound, 7 d + 600 s. So the only bids that can open the final round fall in [7 d + 599 s, 7 d + 600 s), a 1 s window. In general the window is D + 7 d − s for a non-final round started at s ∈ (D + 7 d − 600, D + 7 d).
- If no bid lands in it, bids fail `AuctionOver` from the bound, and `settle_diamond` surrenders. `start_diamond_auction` at the same time hits the same window.
- The R7-I1 lib test sets `start_ts = bound − 1` directly, so it does not exercise this path.

**Impact:** the same class as R7-I1.
- Lenders lose nothing: the preceding round already decays to max(cusp, floor).
- A borrower surplus that a re-anchored final round would have paid after a late recovery goes through surrender and recovery to junior and insurance instead.
- The write-off also lands at surrender rather than being avoided by a final sale.

**Fix:**
- Make the round that straddles 7 d the final one, in both `start_diamond_auction` and the bid reset: `auction_final = n.ts + AUCTION_TAIL_S > defaulted_at + DIAMOND_FINAL_AFTER_S`.
- Then a round started in (7 d − 600, 7 d) runs as the final round to its own end, which is within the bound, and a round started earlier leaves a ≥ 600 s window.
- Keep `default_ends_at = max(bound, start_ts + 600)`.
- Test: reset at 7 d − 1 (or `start_diamond_auction` at 7 d − 1); assert `auction_final` and that bids are accepted until 7 d + 599.

### R8-I2 TWAP_2m hold-off of the auction remains (R7-M1 residual, the existing C-1 trade-off)

**Location:**
- `liquidation.rs:599-600` (`start_auction` needs `ltv_conf ≥ LT`);
- `oracle.rs` `twap_conf` (each sample holds ≤ 15 s; ≥ 80% coverage).

**What remains:** the cheap breach reset is gone. A borrower can still keep TWAP_2m healthy by owning enough confirmation samples with pumped `[pump, crank, dump]` bundles. That blocks `start_auction` (`NotConfirmed`). With two pumped earlier-slot samples it also makes `p_confirm` read healthy, which blocks keeper HARD and SOFT-1 sales (the R6-L1 class). The fix-status note describes this.

**Cost** (R7 sample: Qe = 300 SOL, δ = 10%, f ≈ 0.25–0.3% per side, ≈ 0.07–0.09 SOL per round trip):
- Samples are ≥ 2 s apart, and keepers take a share of them, so the attacker gets about 15 per minute.
- That is ≈ 1.1–1.4 SOL per minute, about 65–80 SOL per hour, against 4–5 SOL per hour for the R7-M1 path: roughly 15×.
- It grows with how far underwater the loan is, because δ must cover LTV/LT − 1 over the attacker's time share.

**Recommendation:** accept for this RC, since it was not introduced here. Keep it in the external audit's oracle scope together with R6b-L1. Keepers should alert on a breached loan whose TWAP_2m keeps reading healthy while the spot does not.

---

## R7-L1 decision recommendation

**Accept for this RC as a documented Low (do not block A-14), with one launch condition.**

**Why not fix now:** both fixes in the fix status are design changes, not a contained patch:
- a provision means a `DiamondLoan` layout change plus a manipulation-resistant lot value at every slice and bid;
- a senior-exit gate means a market-wide state and a change to the promised instant senior liquidity.

Either would need a new review round. The external audit is the right place to choose between them.

**Exposure today:**
- A senior loss needs the Diamond shortfall to exceed backing, spendable insurance and junior together.
- At open, the Diamond book is capped at ≤ 2 × spendable insurance (`DIAMOND_BOOK_INSURANCE_MULT`), and the total book at ≤ 5 × junior and ≤ 10 × insurance (`diamonds.rs:455-467`).
- Diamond is off by default (book cap 0) and L1-only.

**Launch condition (ops, no code; fold into owner decision O-20):**
- Until a provision lands, set `DiamondBook.max_book` at each `set_diamond_book`/`raise_diamond` so that the Diamond book is ≤ 1 × spendable insurance.
- That halves the worst case. A senior loss then needs every Diamond lot underwater at once *and* insurance already spent elsewhere in the same week.
- Re-check it at each raise, and record it in READINESS next to O-20.

**For the external audit:**
- the provision (book `payoff − value(lot at min(TWAP30, p_mid))` at default and on each fill; reverse it from recoveries);
- versus a FIFO-only senior exit while an underwater default is open.

---

## Coverage

- **Read in full at HEAD:** every hunk of `66d8409..28e47bd` under `programs/vouch/src`, with its surrounding handlers. That covers:
  - `liquidation.rs`: health, flag, liquidate, start/bid auction, the write-off functions;
  - `loans.rs`: add_collateral, repay, close, withdraw;
  - `diamonds.rs`: repay, default, slice, start/bid auction, settle, `credit_recovery`;
  - `markets.rs`: list, reclaim;
  - `state/pool.rs`, `state/loan.rs`, `state/diamond.rs`;
  - `lender.rs`: the junior request, complete and cancel paths;
  - `io.rs`: `observe`;
  - `oracle.rs`: the pair functions.
- **Also read:** the R7 integration tests and lib tests, `check-release-id.sh`, and the app diffs `7e90126` (core keeper/oracle/liquidation, services keeper/program/diamond-keeper, indexer), `f3f49c1` and `838851c` (API `tx.ts`).
- **Not done:**
  - the Surfpool fork re-runs K-1/K-2/K-17 at the new RC (they need the machine-wide fork lock; still listed as A-14 exit items in READINESS);
  - the app and `clients/ts` test suites;
  - the long fuzz run (the fix status reports 64×300 green);
  - PoC tests for R8-I1/I2 (no program changes in this review).

---

## Fix status and decisions (ProgramFix7, 2026-12-12)

| ID | Status | Detail |
|---|---|---|
| R8-I1 | **Fixed** in program `d7d03ab` | `DiamondLoan::round_is_final(start)` = `start + AUCTION_TAIL_S > defaulted_at + DIAMOND_FINAL_AFTER_S`, used by `start_diamond_auction` and the bid reset: the round that straddles 7 d is the final one. A round started in (7 d − 600, 7 d] runs as the final round to its own end (≤ the bound, `default_ends_at` keeps max(bound, start + 600)); a round started earlier ends by 7 d and leaves a full 600 s window to open the final round. Tests: lib `the_round_straddling_seven_days_is_final`; LiteSVM `the_round_straddling_seven_days_is_the_final_round` (a 1-token bid at 7 d − 1 s opens the final round; bids land at 7 d + 598 s; settle refused until the round's end; then `AuctionOver` and surrender). The LiteSVM test fails on the `28e47bd` binary (`auction_final` false). IDL unchanged |
| R8-I2 | **Accepted** (owner decision via Main, 2026-12-12) | The TWAP_2m hold-off residual (≈ 65–80 SOL/h at the R7 sample) stays; it goes into the external audit's oracle scope with R6b-L1 (`ops/mainnet/audit/AUDIT-PACKAGE.md`) |
| R7-L1 | **Accepted as a documented Low** (owner decision via Main, 2026-12-12) | Launch condition under O-20: the Diamond book cap stays ≤ 1 × spendable insurance (set `DiamondBook.max_book` at each `set_diamond_book` / `raise_diamond` and re-check at each raise) until a provision or senior-exit gate lands; the choice between them is for the external audit |

New release candidate: program **`d7d03ab`** (code) and the docs commit that adds this section (no code change), executable hash **`ba428424b09dbddb7fe3938d45b38212d4426e2d8716f41100a6559e70343e60`**, file SHA-256 `d6612522fc053312f939ccdc6c0de997f13446f120e4439da1c0bfa7709213d3` (1,610,640 bytes, e_flags 0x3): two byte-identical clean-clone `solana-verify` builds at `d7d03ab` (`ops/mainnet/audit/VERIFIED-BUILD.md`). `cargo test --no-fail-fast` 220/220 (lib 65, test_diamond 28, the rest unchanged); long fuzz 64×300 (release) green, 119,534 successful txs. At `d7d03ab` a `devnet-gates` build at a non-devnet ID still fails to compile. Delta review of `28e47bd..d7d03ab` requested from ProgramReview8.
