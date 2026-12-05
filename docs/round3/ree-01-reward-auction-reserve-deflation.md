# REE-01 — Reward buy-and-burn auction: permissionless virtual-reserve deflation lets a dust bidder drain the quote (fee) pot

**Round:** 3 (Percolator "one tiny risk module" bounty, @toly)
**Status:** Confirmed by a local, bit-exact unit test of the pinned on-chain arithmetic. (End-to-end LiteSVM is blocked by REE-02: the pinned commit does not compile — see that report.)
**Confidence:**
- That the drain is reachable and the math is bit-exact to the pinned source: **HIGH** (local test passes).
- That the scoring judge counts it as an in-scope "break the reward auction": **MEDIUM** (it is a mechanism/economic break, not a memory/conservation-arithmetic break; conservation `quoteVault == activeQuote+rolloverQuote+pendingClaims` is preserved throughout).

## 1. Summary
The round-3 flagship surface is the permissionless **Gavel-style `xy=k` batch buy-and-burn reward module** (`Percolator/RewardModule.lean`), which routes the market's trade fees (quote = USDC) into an auction where bidders burn a target token (wSOL on the live bounty market) to claim the quote pot pro-rata against a *virtual reserve* `B_virt`.

`B_virt` is the **only** thing stopping a lone bidder from taking the whole pot, and it is computed purely from `(pot, reserveRateE6)` with **no reference to the target token's market value**:

```
B_virt = ceil(quotePot * reserveRateE6 / 1e6)            -- handleStartEpoch, line 606
```

`reserveRateE6` self-calibrates once per epoch (`nextReserveRateU64`, lines 400-411):
- **quiet / under-filled epoch** (`totalBids < virtBids`, which includes **every epoch with zero bids**): `reserveRateE6 := max(1, reserveRateE6 / 2)` — unconditional halving toward `1`, with **no floor tied to realized value**.
- **healthy epoch**: `reserveRateE6 := clamp((B*1e6/Q)/4, 1, MAX)` — note the `/4`, which under-sets the reserve to 1/4 of the realized clearing rate.

Because `StartEpoch` and `SettleEpoch` are **fully permissionless** and an epoch with no bids **rolls the entire pot forward untouched** (`quotePaid = 0`, `rollover = quotePot`, line 782), an attacker can run empty epochs at ~zero cost, halving `reserveRateE6` each time until it reaches `1`. At that point `B_virt = ceil(pot / 1e6)` — e.g. **23 lamports** of wSOL for a 23 USDC pot — and a dust bid captures essentially the entire pot.

This directly voids the module's own **THEOREM 4 `quiet_epoch_price_cap`** (comment: *"1-Atom Bidder Cannot Steal Pot!"*, lines 234-245). That theorem only proves `payout * B_virt ≤ Q * b`; once `B_virt` is deflated to dust the bound is non-binding, so the "cannot steal" guarantee is vacuous in a reachable state.

## 2. Category
Theft of protocol funds (accrued trade-fee pot) / reward-auction mechanism break. Explicitly matches the round-3 win condition "break the reward auction."

## 3. Affected component
- Repo: `github.com/aeyakovenko/percolator-lean`
- Pinned commit: **`161ed3c76c8698bbca1a8d9042c9e5b2072a80fe`** (round-3 HEAD; CLI commit `fa83fc9` declares this deployed on mainnet, reward module id begins `D8V9aNXE…`).
- File: `Percolator/RewardModule.lean`
  - `handleStartEpoch` (552-629): `B_virt = mulDiv64Ceil(totalPot, reserveRateE6, 1e6)` (606); empty-epoch rollover (594-601, 619-628).
  - `handleSettleEpoch` (730-799): `quotePaid = mulDiv64(qPot, totBids, totBids+virtBids)` (769); `rollover = qPot - quotePaid` (782); `reserveRateE6 := nextReserveRateU64(...)` (784, 798).
  - `nextReserveRateU64` (400-411): unconditional `/2` halving in the quiet branch; `/4` in the healthy branch.
  - `handleClaimQuote` (815-889): `payout = mulDiv64(qPot, bidAmt, totBids+virtBids)` (867).
  - `quiet_epoch_price_cap` theorem (238-245): the voided "cannot steal" bound.
- Supporting: `lean-svm/LeanSVM/Math.lean` `mulDiv64`/`mulDiv64Ceil` (69-93), `Percolator/Layout.lean` `POS_SCALE = 1_000_000` (15).

## 4. Impact
Any unprivileged account can, for a negligible wSOL burn plus a handful of cheap transactions and ~log2(reserveRateE6) × epochSlots of wall-clock time, extract ~100% of the quote (USDC) reward pot that the market's 2 bps trade fee feeds into the buy-and-burn auction. The target tokens they "burn" are worth orders of magnitude less than the quote they receive, so the buy-and-burn mechanism transfers protocol fee value to the attacker for free. Repeatable every time fees re-accrue. No admin key, no oracle, no special position required.

Conservation of the `quoteVault` buckets is **not** broken (the pot is paid out "legitimately" per the clearing formula), so this will not trip any conservation invariant — it defeats the auction economically, which is the point of the feature.

## 5. Root cause
`B_virt` (the auction's sole anti-sniping protection) is a pure function of `(pot, reserveRateE6)` and never references the target token's value, while `reserveRateE6` is permissionlessly drivable to its `1` floor via zero-bid epochs (`nextReserveRateU64` quiet branch halves unconditionally; zero-bid epochs are both free and roll the pot forward). The formal safety theorem (`quiet_epoch_price_cap`) is stated for a *fixed* `B_virt > 0` and says nothing about the reachable deflated-`B_virt` regime, so the "1-atom bidder cannot steal pot" claim does not hold on the live state machine.

## 6. Evidence (local test — bit-exact to pinned source)
`ree-01-repro/` is a standalone Rust crate that re-implements, line-for-line with citations, the exact u64 arithmetic of `mulDiv64`, `mulDiv64Ceil`, `nextReserveRateU64`, `handleStartEpoch`, `handleSubmitBid`, `handleSettleEpoch`, and `handleClaimQuote` at the pinned commit (all products via u128 to match "full 128-bit intermediate precision"). Run:

```
cd ree-01-repro && cargo test -- --nocapture
```

Observed (passing):
- `empty_epochs_deflate_reserve_rate_to_one`: starting from a *fair* wSOL/USDC `reserveRateE6 = 4_350_000`, **22 permissionless empty epochs** drive `reserveRateE6` to `1`; every empty epoch rolls the full 23 USDC pot forward untouched.
- `dust_bidder_drains_pot_after_deflation`: at `reserveRateE6 = 1`, `B_virt = 23`; a **2 300-lamport** wSOL bid (~$0.0005) claims **22 772 277 / 23 000 000 = 99%** of the pot.
- `conservation_guard_blocks_last_claimer_is_not_a_fix`: the `pendingClaims`/`newClaimed ≤ quotePaid` guard is slack for a sole bidder and does not prevent the drain.

Label: the arithmetic is **observed** (bit-exact model of the pinned Lean). The on-chain account/CPI plumbing around it is **inferred** from the handler source (a compiled end-to-end run is blocked by REE-02; see §8 PoC gap).

## 7. Suggested fix
- Tie `B_virt` to the target token's value, not just the pot size — e.g. derive the reserve from an oracle-quoted target/quote price (the module already ships an `OracleAdapter`), or require the market admin to set an **immutable floor on `reserveRateE6`** that `nextReserveRateU64` may never go below.
- Do not let zero-bid (or under-`B_virt`) epochs ratchet the reserve down for free: gate the quiet-branch halving (e.g. only decay after a genuinely contested-but-thin epoch), or decay geometrically from the *last healthy* rate rather than unconditionally halving each quiet epoch.
- Re-state and re-prove the safety theorem over the *reachable* `reserveRateE6`/`B_virt` trajectory (including the self-calibration transition), not for a fixed `B_virt`.

## 8. PoC gap (closing it locally — LiteSVM, no network)
An end-to-end LiteSVM PoC against the compiled `reward_module.so` cannot be produced from the pinned commit because `Percolator.RewardModule` does not compile there (REE-02). To close the gap locally without touching mainnet, either:
1. Apply the minimal local build fix from REE-02 (`import Percolator.Program` + supply the missing `checkTokenOr2022Prog`), compile `reward_module.so` via `lean-svm`, and drive the sequence in `svm-runner`: InitReward → N×(StartEpoch; advance ≥epochSlots; SettleEpoch) → StartEpoch → SubmitBid(dust) → SettleEpoch → ClaimQuote, asserting `payout ≈ pot`; **or**
2. Treat the bit-exact Rust model in `ree-01-repro/` as the arithmetic PoC (it is faithful to the pinned source) and attach it to the report.

---

*Filing note: this report is filed as written at audit time, minus its operational claim-plan section, which is not part of this disclosure. The finding, evidence, and fix above are complete without it. No transaction was sent for REE-01; the live round-3 module was dormant at audit time (see the consolidated audit).*
