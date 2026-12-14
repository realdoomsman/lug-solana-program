## Round 4b — DiamondBuild delta (`b822395..3f2be2b`)

| | |
|---|---|
| Range | `b822395..3f2be2b` in `program/`: 4a03b5c, f012878, dc86225, dc8918f, bf3e25e, 6762bd9, e09c1ae, 8b13014, docs. SPEC §3.6/§3.6.5 at root 3bbdcbc |
| Method | Manual read-only review of `instructions/diamonds.rs`, `state/diamond.rs`, `markets.rs` (reclaim), and the Flex `penalty_bps` use in `liquidation.rs`; no tests run. The 199 green tests, the long fuzz and the Surfpool cases are DiamondBuild's report |

### Severity count (delta)

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 0 | 0 | 1 | 3 |

### Status of the round-4 findings

| ID | Status | Verification |
|---|---|---|
| D4-H1 | **Closed** | **Floor.** `DiamondLoan::floor_q64` = ⌈payoff·2⁶⁴/collateral⌉, where payoff = ⌈principal·(1+π)⌉ and π is fixed at open; after a surrender it is the frozen `recovery_floor_q64`. It depends only on the loan's principal, open-time penalty and collateral, so no TWAP or caller input can lower it.<br>**Enforcement.**<br>• Slices and recovery: `expected ≥ floor_proceeds` and `min_out = max(97%·quote, ⌈t·floor⌉)`.<br>• Bids: `price = max(decayed, floor)` and `cost = ⌈t·price⌉ ≥ ⌈t·floor⌉`.<br>• Cusp resets and the final round go through `diamond_auction_price(.., floor)`.<br>**Why the floor never rises.** A sale at or above the floor repays at least `t·D/c` net of the penalty (capped at D·π), so the next floor is no higher.<br>**Result.** The analytic attack no longer sells below the payoff; lender loss arises only at surrender, where insurance and the waterfall carry it and recovery repays it |
| D4-M1 | **Closed** | The final round is floored. Past `default_ends_at` there are no bids or slices (`AuctionOver`); `settle_diamond` surrenders the lot and writes off the debt. The lot stays in both collateral totals (D-3, `flex_part` unchanged) and is never returned to the borrower (`close_diamond` needs `collateral == 0` for `Surrendered`) |
| D4-L1 | **Closed** | The lender share is held in `DiamondBook.unearned` (outside idle), so `check_vault` (≥ rent + idle) still holds. `book_earned_fee` is idempotent (`fee_earned − fee_lender_booked`) and books everything once the loan is not `Active`. Every Active → non-Active transition books: `repay_diamond` after `book_split`, and `mark_diamond_default`. Residual: a crank-to-crank step (accepted) |
| D4-L2 | **Closed** | `penalty_bps` is stored at open on `DiamondLoan` and the Flex `Loan`, and read from the loan in repay, slices, bids and Flex liquidate (`liquidation.rs:361`, `:626`) |
| D4-L3 | **Closed** | `start_diamond_auction` needs `since ≥ 12 h && stalled(now)`, i.e. no slice of this loan for 2 h, or sell disabled |
| D4-L4 | **Closed** | `reclaim_market` requires the `DiamondMarket` totals and `open_loans` to be 0, then closes it (direct debit after the CPIs) |
| D4-I1 | **Closed** | Start and cusp use `loan_value(c, c)`, the lot's own exit |
| D4-I4 | **Closed** | Grace fee = 1.5 × the daily fee rate, pro rata, accrued on the remaining principal before each repay (`accrue_grace`). It is paid first and split like interest |
| D4-I5 | **Closed** | Sweeps were added to `test_malicious_cpi.rs` (I did not re-run them) |
| D4-I2, D4-I3 | Accepted | |

### Answers to diamond-design-notes §5

1. **Floor on every forced-sale path:** verified (see D4-H1). No path lowers the floor.
2. **Surrender accounting:**
   - `write_off_diamond` returns absorb_bad_debt's (junior, senior) split, stored on the loan with `surrender_epoch`.
   - `credit_recovery` pays senior first, then junior only if `junior_epoch == surrender_epoch` and junior shares exist, and the rest to insurance.
   - Tranche assets and idle rise together.
   - The lot stays in `Market.total_collateral` and `DiamondMarket.collateral`.
3. **Fee amortisation:** verified (D4-L1).
4. **Grace fee:** verified (D4-I4). It is not part of the forced-sale payoff, so a default forfeits it (minor revenue loss, acceptable).
5. **Insurance tie (2×):** consistent with the S3 half-book stress. Insurance is shared with Flex: a Flex bad debt shrinks it, which lowers the Diamond capacity at the next open (correct direction). Donations raise it (same as I-5).
6. **Slice spacing:** keep 600 s at launch. The floor makes faster slices safe for lenders, but the borrower-surplus residual (D4-N1) scales with the sale rate.

### New findings

#### D4-N1 Low — a dump held above the floor still takes a defaulter's entire equity

**Location:** `handle_sell_diamond_slice` and `handle_bid_diamond_auction`. The floor is the payoff price, so selling the whole lot at the floor exactly repays debt × (1+π) and returns nothing.

**Exploit** (analytic):
1. A borrower defaults while still holding equity (absent or illiquid; at open-time prices the lot is worth ≈ 4D).
2. An external attacker dumps to just above the floor (≈ 26–27% of P_orig) and holds until TWAP30 converges and the brake releases.
3. Slices and auction fills sell the lot near the floor. The attacker buys it back.

**Numbers:** gain up to V − 1.05·D (≈ 2.95·D at full LTV with an unchanged price) against a cost of ≈ 2·f·R·(1 − √0.27) ≈ 0.96·f·R. At D = 2%·R and f = 1% that is ≈ 6× profitable. It is limited only by the 25% window share and one slice per market per 600 s; the dislocation budget fades as TWAP30 converges.

**Impact:**
- The borrower loses equity; lenders lose nothing.
- The borrower can cure (repay grace fee + debt × 1.05) at any time until surrender.
- This is the documented residual, but its size, up to ~3·D per loan, belongs in the borrower disclosure.

**Fix (owner decision):**
- Protect the surplus with a pre-default anchor. For example, allow slices only while spot ≥ 90% of the high-water P_stable from `term_end` to the mark. Below that, only the auction sells, starting at that anchor.
- Alternatively, cap the per-default rate at which the floor binds.

**Test:** default with the price unchanged, hold a −70% dump, run to termination. Assert the borrower receives ≥ x% of the pre-default equity (whatever the owner chooses), or document the measured loss.

#### D4-N2 Info — surrender forfeits the borrower's equity when the lot is worth more than the payoff
If the lot doesn't clear by the bound (window share, Flex using the window, no bidders) while it is worth more than the payoff, the surplus goes to the tranches and insurance (D-7). This is by design; the borrower had 7 days to cure. Document it.

#### D4-N3 Info — recovery restores current tranche holders
Depositors who join after a surrender, at the post-loss share price, and before recovery sales capture part of the recovery. Senior and junior holders who exited in between, including wind-down claimants, do not. Bounded by the recovery amount. Accept and document.

#### D4-N4 Info — a lot that never reaches its frozen floor stays forever
It keeps `Market.total_collateral`, `market.open_loans` and `dm.open_loans` non-zero. `reclaim_market` is blocked, and `raise_market` stays under the live-terms guard. The tokens are never sold below the floor.

### Coverage (delta)

- `diamonds.rs`:
  - `book_earned_fee`, `open_diamond` (unearned, 2× insurance tie), `repay_diamond` (grace first, split, earned fee);
  - `close_diamond` (Surrendered), `mark_diamond_default` (books the fee), `accrue_diamond_fee`;
  - `credit_recovery`, `sell_diamond_slice` (default and recovery), `start_diamond_auction` (stall rule, own lot), `bid_diamond_auction` (floor, final round, `AuctionOver`), `settle_diamond` (surrender, frozen floor, recovery split).
- `state/diamond.rs`: `floor_q64`, `surrenderable`, `stalled`, `accrue_grace`, `fee_earned`, `diamond_floor_q64`, `floor_proceeds`, `diamond_auction_price`, `diamond_grace_fee`.
- `markets.rs`: `reclaim_market`.
- `liquidation.rs`: Flex `penalty_bps` use.

**Not reviewed:** the tests and the fuzzer, the TS client, the SPEC §3.6.5 worked numbers.

## Round 4c — `3f2be2b..HEAD` (0701c7f `credit_recovery`, e94d8bc tests)

**Method:** read-only review of `credit_recovery` (`instructions/diamonds.rs` ~808-835) and of where `recover_senior` is used. No tests run. I did not review the fuzz-model and test-only changes beyond their stated intent.

**Verdict:** D4-N3 is closed. No new Critical, High, Medium or Low. Three Info notes follow.

**What changed (verified):**
- Recovery proceeds now restore only the junior loss recorded at surrender. That requires the same `junior_epoch` and junior shares > 0.
- The junior restore adds to junior assets and to idle together.
- Everything else goes to insurance by system transfer from the pool vault, so lamports are conserved.
- Junior exits take the 13-day cooldown and pay min(value at request, now). A just-in-time junior deposit therefore stays exposed for 13 days, which limits step capture.

**Info notes:**
- **R4c-1 (Info, disclosure).** A senior loss booked at surrender is never restored directly. Its share of recovery refills insurance, which stands in front of senior for later losses and returns to the tranches pro rata only at wind-down (`wind_down_distribute`). This moves value from the senior holders at surrender time to future holders and to insurance. It is acceptable as the price of not leaving a senior step open to capture, but disclose it in §3.6.5, next to D4-N3.
- **R4c-2 (Info).** `DiamondLoan.recover_senior` is still written at surrender (`diamonds.rs:1196`) but never read. Remove it before the layouts freeze at first deploy, or document that it is kept for reporting only.
- **R4c-3 (Info).** A junior deposit just before a recovery slice still captures a pro-rata part of the junior step. It cannot exit before 13 days, and a later loss in that window hits it. Bounded; accept.
