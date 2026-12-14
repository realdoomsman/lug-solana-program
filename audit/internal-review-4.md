# VOUCH program — internal review 4 (Diamond product)

| | |
|---|---|
| Range | `219b7e3..b822395` (Diamond: state, instructions, shared caps, default sale and brake, auction, Flex valuation changes; DIA-4/5/6 already fixed) |
| Inputs | `program/audit/diamond-design-notes.md`, SPEC §3.6 and §13, the source at b822395 |
| Method | Manual read-only review; no tests run. Exploit numbers are analytic (constant-product model, the pump fee tiers from round 1) and marked as such |
| Pending | The DiamondBuild delta (12 h post-default floor, amortised fee, grace fee, auction floor with unsold lots to insurance, penalty fixed at open, substitution tests) has not landed and is not reviewed here |

## Severity count

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 1 | 1 | 4 | 5 |

D4-H1 was sent to `agent://DiamondBuild`.

## Summary

| ID | Sev | Title | Pending delta covers? |
|---|---|---|---|
| D4-H1 | High | A borrower who defaults and then holds a dump extracts lender principal (T-4 made profitable) | **Partly.** A 12 h floor alone is insufficient; it needs a persistent, pre-default-anchored floor on slices **and** the auction |
| D4-M1 | Medium | The final round decays to 0: the defaulter (or anyone) takes the lot free while lenders write off (SPEC §13 Q11) | Yes ("auction floor, unsold lots → insurance"), to be verified |
| D4-L1 | Low | The upfront fee is booked at open, so a just-in-time LP can capture it (T-9) | Yes (amortised fee) |
| D4-L2 | Low | `penalty_bps` is read at default, not at open (T-10) | Yes |
| D4-L3 | Low | `start_diamond_auction` needs only 12 h since default, not "stuck", so anyone can switch a progressing slice sale to a discounted Dutch auction | No |
| D4-L4 | Low | `reclaim_market` leaves `DiamondMarket` (incl. `enabled`) behind; a relisted market inherits Diamond enablement | No |
| D4-I1 | Info | Diamond auction start/reset values use the whole-market collateral exit (`loan_value(.., market.total_collateral)`) | No |
| D4-I2 | Info | One slice per market per 600 s at a 25% window share: at the max caps a genuine default takes ~18 h to clear (market risk on lenders) | — |
| D4-I3 | Info | Flex valuations ignore Diamond collateral that will later exit through the same pool (the DIA-4 trade-off) | — |
| D4-I4 | Info | The grace period is free (§13 Q10) | Yes (grace fee) |
| D4-I5 | Info | No per-slot substitution sweep yet for `sell_diamond_slice`/`bid_diamond_auction` (T-7). The manual check passed (see Coverage) | Yes |

---

## High

### D4-H1 A borrower who defaults and then holds a dump extracts lender principal

**Location:**
- `instructions/diamonds.rs` `handle_sell_diamond_slice`: brake `brake_clear(p_mid, max(TWAP30, TWAP_2m))`; size and `min_out` from spot.
- `handle_start_diamond_auction` / `handle_bid_diamond_auction`: `auction_price` floors are spot, TWAP_2m and 0.5/0.9·TWAP30.
- `handle_open_diamond`: Diamond debt is bounded by the shared §3.7 cap (`effective_debt_cap(.., u64::MAX)`), not by k·f_a·R.

**Exploit** (analytic; the design's own no-arb premise, research/11):
1. Open Diamond loans at 25% LTV from sybil wallets up to the §3.7 cap (L1 max 2%·R). D = 0.02·R, collateral ≈ 4D.
2. Don't repay. At `term_end + 24 h` anyone calls `mark_diamond_default`.
3. Dump the pool to exit factor φ (inventory ≈ B·(1/√φ − 1), ≈ 1–2×B for φ ≈ 0.25–0.1) and hold it. Alternatively, walk the price down about 10% per step so `brake_clear` stays true while TWAP30 follows the clamp.
4. Once TWAP30 converges (−90% after ≈ 355 min, design notes T-4), slices sell at about φ, one per 600 s, each up to the 25% window share. After 12 h the auction opens with the same converged anchors. Through to termination, the whole lot is sold at about φ.
5. Buy back the dumped inventory plus the sold collateral.

**Gain over honest repayment:** G ≈ D·(1 − 4.2·φ) − 2·f·R·(1 − √φ), where f is the per-side fee the attacker cannot recapture (≈ 0.25% for a creator-attacker, up to ≈ 1.2%). Lender loss ≈ D·(1 − 4.2·φ).

At φ = 0.1, R = 1000 SOL, D = 20 SOL:

| | Value |
|---|---|
| Lender loss | ≈ 11.6 SOL |
| Attacker net, f = 0.25% | ≈ +8 SOL |
| Attacker net, f ≈ 0.85% | ≈ 0 |
| Attacker net, f = 1.2% | negative |

The gain scales with R, because the Diamond book scales with the §3.7 cap.

**Impact:** lender principal loss through the §6.10 waterfall, profitable on low-fee tiers or for creator-attackers. The precondition is the hold assumption the design itself adopts ("deep dumps are not bought back"). The −76% lender threshold in T-4 is reached deliberately, by the party that benefits.

**Why the pending 12 h floor is insufficient:**
- After 12 h, slices (still allowed in `Defaulted`) and the auction re-anchor to TWAP30, which a multi-hour hold has already dragged down.
- An unsold lot at termination currently goes to bidders at 0 (D4-M1).

**Recommended fix:**
- Apply one floor to every slice and every auction round (start, cusp and final) for the life of the default. Anchor it to data fixed before the default, for example `floor = min(β · price at open or the default-time P_stable, price covering the remaining payoff)` with β ≈ 0.3–0.5.
- Below the floor nothing sells. At the termination bound the remaining tokens go to insurance or lenders (not sold, not to the borrower). The write-off then books the shortfall net of the tokens received.
- Alternatively (product cost): bound per-market Diamond debt by a k_D·f_a·R manipulation cap.

**Test:** open at the §3.7 cap, default, then hold −90% with 60 s cranks until the brake releases. Run slices, the auction and termination. Assert that lenders and insurance lose 0 lamports, that the remaining tokens sit in the insurance-controlled account, and that the borrower gets no tokens back.

---

## Medium

### D4-M1 The final round decays to 0, so the lot goes free while lenders write off

**Location:** `diamond_auction_price(.., final_round = true)`; `handle_bid_diamond_auction` (`require!(cost <= max_lamports && (cost > 0 || fin))`); SPEC §13 Q11.

**Scenario:** from `defaulted_at + 7 d` the next round decays to 0. The defaulter, or a second wallet, bids near 0 (each bid is limited by the 25% window share, so it takes a few windows). Debt is written off in full, and the borrower recovers the collateral nearly free.

**Impact:** lender and first-loss write-off equal to the full remaining principal, together with a near-free transfer of the collateral.

**Fix:** the pending "auction floor; unsold lots → insurance". Verify that the floor holds in the final round, and that the transfer to insurance happens before or instead of the write-off, with the write-off reduced accordingly.

**Test:** the existing `termination_round_decays_to_zero_and_writes_off`, inverted: the borrower bids in the final round below the floor and must be refused; at the bound the lot goes to insurance.

---

## Low

### D4-L1 Upfront fee capture by a just-in-time LP (T-9)
**Location:** `handle_open_diamond` (`pool.book_lender_income(fee_l)` at open).
**Exploit:** deposit senior just before a large open and withdraw instantly after, capturing a pro-rata share of 85% of the fee. Bounded by fee ≤ 5%/7 d × max_loan.
**Fix:** amortise the fee (pending).
**Test:** deposit, open, withdraw; the gain must be ≈ 0.

### D4-L2 Penalty read at default time (T-10)
**Location:** `handle_repay_diamond`, `handle_sell_diamond_slice`, `handle_bid_diamond_auction` read `config.penalty_bps`.
**Impact:** an admin raise (≤ 8%) applies to existing loans.
**Fix:** snapshot at open (pending).
**Test:** open, raise penalty_bps, default, repay. The old penalty applies.

### D4-L3 The auction can be forced at 12 h even while slices are progressing
**Location:** `handle_start_diamond_auction`: `since >= DIAMOND_AUCTION_AFTER_S` only.
**Scenario:** at 12 h anyone moves a default that is being sold normally into `Auction`. Slices stop (they require `Defaulted`), and the lot is sold through Dutch rounds that decay to 50% of the anchored start every 600 s.
**Impact:** the borrower's surplus goes to bidders. Lenders are covered while 0.5·value ≥ 1.05·D.
**Fix:** require stuck-ness, e.g. `now − dm.last_slice_ts ≥ DIAMOND_AUCTION_AFTER_S` (or no slice of this loan since `defaulted_at + 12 h`), or sell disabled.
**Test:** slices every 600 s for 12 h, then `start_diamond_auction` → `AuctionNotReady`.

### D4-L4 `reclaim_market` leaves `DiamondMarket` behind
**Location:** `instructions/markets.rs` `handle_reclaim_market` (no Diamond handling); `DiamondMarket` seeds are `["diamond", market]`, and a relisted market has the same address.
**Impact:** a relisted L1 market inherits `enabled = true` and the old terms. This bypasses the "30 days of monitoring, then admin `raise_diamond`" gate. Relisting is itself an admin action, so this is Low.
**Fix:** require `!dm.enabled` (or close `DiamondMarket`) in `reclaim_market`, or reset it in `list_market`.
**Test:** enable Diamond, reclaim, relist, `open_diamond` → `DiamondDisabled`.

---

## Info

- **D4-I1:** `start_diamond_auction` and the cusp reset value the lot with `loan_value(c, market.total_collateral)`, the exit of Flex and Diamond collateral together. The start is below this lot's own exit when Flex collateral is present. The `auction_price` floors limit it.
- **D4-I2:** `DiamondMarket.last_slice_ts` serialises slices across every defaulted loan in a market (one per 600 s), each ≤ 25% of the window. At R = 1000 SOL and the max cap, about 8%·R of collateral clears in roughly 18 h of slices. That is a deliberate brake, but lenders carry the coin's market risk over that time.
- **D4-I3:** Flex `health`, origination and cure checks price only Flex collateral (DIA-4). Diamond collateral will still exit through the same pool during defaults. Accepted trade-off; document it in the risk model.
- **D4-I4:** the grace period is free; a pending grace fee addresses this.
- **D4-I5:** a per-slot substitution sweep is still missing (pending).

---

## Cross-product, accounting and waterfall checks (no issue found)

**Book and shared-cap drift.** `reduce_debt` moves `Pool.total_principal` (rate 0, so `acc_a` is untouched), `Market.total_debt`, `DiamondMarket.debt`, `DiamondBook.principal` and `loan.principal` together.
- Collateral moves in step at the slice, the bid, `return_rest` and close.
- `write_off_diamond` removes the loss from all four debt totals before `absorb_bad_debt`.
- The vault is conserved at open (out = p − fee_l), at repay (in = debt + lender fee; insurance fee direct), at the slice (proceeds in; keeper, insurance and surplus out; idle += debt + lender fee) and at the bid (same, without the keeper).

**Flex interference.**
- A Diamond slice or bid uses ≤ 25% of the shared forced-sale window: `ForcedSale::Diamond` measures room against the total used, so Diamond plus Protection ≤ 50% and liquidations always keep ≥ 50%.
- A Diamond slice uses ≤ 25% of the gated dislocation budget (`fit_dislocation_share`, steps down at most one token).
- Flex manipulation caps and valuations use the Flex parts (`diamond_totals` checks owner, discriminator and market; a missing account reads (0, 0), the stricter side).
- Diamond has its own growth window. The shared `LoanLock` allows one loan per wallet per market. The shared §3.7 cap means capacity competition only.

**Waterfall.** `absorb_bad_debt` runs inline with `penalty_collected`: backing → insurance → junior → senior. `settle_diamond` is the fallback.

**Wind-down.** `open_diamond` and `raise_diamond` are refused. Repay, default, slices and auction continue. Distribution waits for `total_principal == 0`, which includes Diamond.

**Pauses.** `repay`, `close`, `mark_default` and `settle` take no pause. Slices and the auction honour `PAUSE_LIQUIDATE`. Open honours `BORROW`.

## Coverage

- `state/diamond.rs` (all).
- `instructions/diamonds.rs` (all 11 handlers: `set_diamond_book`, `raise_diamond`, `tighten_diamond`, `open_diamond`, `repay_diamond`, `close_diamond`, `mark_diamond_default`, `sell_diamond_slice`, `start_diamond_auction`, `bid_diamond_auction`, `settle_diamond`).
- `liquidation.rs` `sale_cap` (Diamond class), `flex_collateral`, `health`.
- `loans.rs` `origination_check_ltv`, `diamond_totals`.
- `markets.rs` `reclaim_market` (for D4-L4).
- Every Flex instruction that takes the Diamond slot (flag, liquidate, start/bid auction, protection, open, add_collateral, withdraw, extend): checked by seeds.

**Account substitution (manual):** every Diamond account is seed- or address-constrained:
- book and `DiamondMarket` by seeds;
- `loan.market` matched to the market or sale market;
- `vault = loan.vault`, `borrower = loan.borrower`;
- token returns checked by owner;
- a third-party close pays the canonical ATA;
- the sale set uses Flex `SaleAccounts` validation.

**Not reviewed:** the tests (`test_diamond.rs`, the fuzzer), the TS client and the pending delta.
