# VOUCH program — internal review 3 (fix-only re-review of round-2 items)

| | |
|---|---|
| Range | `be34982..0c3494e` (ProgramHardening2), plus the follow-ups 7a28f7c, 07dcdbb, fcf76fe, 8a94a64, d4d7f91 and 2261998 |
| Inputs | `SECURITY-FINDINGS.md` "Round 2" and the source at master |
| Method | Manual read-only review; no tests run. The pre-fix evidence is ProgramHardening2's claim. I read the code paths named in each disposition |

## Verdict: every round-1, round-2 and round-3 item is closed or accepted; no open findings

| ID | Status | What I checked |
|---|---|---|
| F-1 | **Closed** | Liquidations and auction fills sell up to the room left. ADL/SL fire whole, and only while total window use ≤ 50% (`PROTECTION_SALE_SHARE_BPS`), so liquidations always keep ≥ 50%. Self-repay and take-profit are outside the window but capped at `size_sale(debt)` (+ fee), so their total volume is bounded by the borrower's debt. `min_proceeds` gives the borrower an absolute floor. `add_collateral` enforces the manipulation bound unless the loan needs a rescue (post-add LTV ≥ tier LTV0). Exempting voluntary sales is sound: an attacker cannot force them, and M-2 still prevents bad debt |
| F-2 | **Closed** | The TWAP30 check is skipped only when the sell flag (bit 4) is set; `ltv_spot` and `ltv_conf` are still required. With sells disabled, a dump would need a base-token donation to the pool vault, which costs about R per −50% and far exceeds the capped gain |
| F-3 | **Closed** | `after_trade` re-reads the pool's parked fees and vqr |
| F-4 | **Closed** | The R gate is evaluated on R_ref. fcf76fe changes R_ref to `R_real + Qe·(√(p_ref/p_mid) − 1)`, which is exact for constant product on Qe with fixed virtual reserves and parked fees. An LP withdrawal still reads as thin |
| F-5 | **Closed (verified true)** | Accepted on the evidence in b5842bd. I did not re-run it |
| N-3 | **Closed** | `validate_venue` checks only `AMM_DISABLE_SELL` |
| N-4 | **Closed** | The start and cusp price floor is 0.9·TWAP30 when there is no fresh TWAP_2m |
| N-5 / L-5 | **Closed** | `twap_conf` needs its newest sample ≤ 15 s old |
| L-1 | Closed | `init_backing` is gated to coin_creator or the SharingConfig admin, or the protocol admin on their behalf (d4d7f91: the creator still owns the Backing). `sharing_config` is pinned by `address = pump::sharing_config(&market.mint)` (`backing.rs:24`) |
| L-2 | Closed | `rent_payer` is the borrower only when the relayer was fully reimbursed (2261998) |
| L-3 | Closed | The lender share cannot be lowered while `acc_a > 0` |
| L-6 | Closed | `PAUSE_LIQUIDATE` is checked in `start_auction` and `bid_auction` |
| L-8 | Closed | `open_loans` counts unclosed loans; `close_loan` is permissionless |
| I-2 | Closed | `remove_keeper` exists; the last keeper cannot be removed (8a94a64) |
| I-6 | Closed | The rate-curve bounds are tighter |
| M-5 | Closed | Exploit-level test 67527f4. Also guarded by `total_debt > 0 || total_collateral > 0` (7a28f7c) |
| R3-1 | **Closed** (7a28f7c) | The `raise_market` live-terms guard also holds while `total_debt` or `total_collateral` > 0, so an undercounted `open_loans` cannot bypass it |
| R3-2 | **Closed** (07dcdbb) | A third-party closer must pay `ata(borrower, mint, mint_owner)` |
| R3-3 | Accepted | ADL/SL can use up to 50% of a window |

**Withdrawn:** the earlier Info note about an unpinned `sharing_config` in `init_backing` was wrong. The account has been address-constrained to the canonical PDA since 073d4e9, and a canonical but invalid account gives `creator = None` (admin-only, owner = admin).

## Coverage

- `liquidation.rs`: `sale_cap`/`ForcedSale`, `start_auction`, `auction_price`, `execute_protection`, `repay_with_collateral`; the pause checks.
- `loans.rs`: `add_collateral`, `close_loan` (R3-2), relayer `rent_payer`, `open_loans`.
- `markets.rs`: `raise_market` guard (R3-1).
- `backing.rs`: `InitBacking` constraints, `init_backing`.
- `risk.rs`: `reserve_at_anchor`, `sale_window_limit`.
- `io.rs`: `observe` R gate, `validate_venue`.
- `pump.rs`: `after_trade`, `sell_disabled`.
- `oracle.rs`: `twap_conf` freshness.
- `SECURITY-FINDINGS.md` Low/Info table.
