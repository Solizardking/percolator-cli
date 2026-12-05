# Round 3 — Track C: Reward Auction Module (`D8V9aNXEPjgan1Kz4wjYrW5UJZzJWsGYsVJpa6NPtEMw`)

**Verdict:** The module's core accounting is sound — conservation holds by construction and is
machine-proven in the source; no path found from the auction to any of the three $23 prize
surfaces (insurance / vault portfolio / user long). **One candidate finding (C-1)**: the
virtual-reserve price (`reserveRateE6`) is initialized ~3–4 orders of magnitude below the fair
wSOL/USDC rate on the live config and can be permissionlessly halved further by cranking
zero-bid "quiet" epochs, so in a thin bidding window the accumulated fee pot can be captured
for far less wSOL than its fair value. Impact is strictly bounded to the reward fee stream
(390,076 micro-USDC accrued at baseline + future 2 bps fees) — it does **not** reach a prize
surface. Everything else in the Q1–Q6 checklist checks out as safe (details below).

**Sources:** program source at the exact bounty commit — `percolator-lean @161ed3c`
(`Percolator/RewardModule.lean`, `Percolator/Program.lean`), CLI client
(`percolator-cli/src/lean/constants.ts:142-156`, `parsers.ts`), bounty README round-3 section,
`lean-mainnet-r3.json`. Live state read read-only via Helius mainnet RPC at slot ≈474,317,776.
No transactions sent, no PoCs executed (read-only track rules).

**Mechanism (correcting the task framing):** bidders do not bid quote. They bid the *target*
token — here wSOL — irrevocably into `targetEscrow`; at settlement ALL bid wSOL is destroyed
(burnMode 1: transferred to the dead sink, see Q5), and every bidder is paid USDC quote from
the epoch pot at one uniform `xy=k` price: `payout_i = floor(Q_e · b_i / (B_e + B_virt))`
(RewardModule.lean:16-25, `handleClaimQuote`). It is a uniform-price batch auction selling the
fee pot for wSOL-to-be-burned.

---

## Live state (mainnet, slot ≈474.32M)

RewardCfg `71fBkQmB…` (owner = reward module, 400 B, magic `REWM`):

| field | value |
|---|---|
| burnMode | **1** (wSOL dead-sink) |
| quoteMint / targetMint | USDC / wSOL (`So111…112`), decimals 6 / 9 |
| epochSlots | **32** (= `MIN_EPOCH_SLOTS`, ≈13 s) |
| minBatchQuote | **1,000,000** (1 USDC) |
| reserveRateE6 | **1,000,000** |
| activeEpochId / activeQuote / rollover / pendingClaims | 0 / 0 / 0 / 0 — **no epoch has ever run** |
| totalQuoteSpent / totalTargetBurned | 0 / 0 |

Market `DgY3Eytk…`: `rewardBps = 10,000` (100 %), `rewardAccrued = 390,076`;
DEX `totalRewards = 390,076` — Σ agrees exactly. Insurance field = 23,000,001 (≈ Prize 1).
`quoteVault`, `targetEscrow`, `burnSink` balances: **0 / 0 / 0**. `rewAuth` PDA has no account
(normal for a PDA). Consequence: since 390,076 < minBatchQuote 1,000,000, `StartEpoch`
currently reverts `belowMinBatch` (408) — the module is dormant until ≈609,924 more micro of
fees accrue (≈$0.61).

## Q1 — Lifecycle accounting

- **StartEpoch** (Op 1, permissionless, RewardModule.lean `handleStartEpoch`): requires
  `cfg.activeQuote == 0` (no live epoch). Snapshot is *not* the vault balance: it CPI-calls
  `percolator::ClaimReward` for the market's full current `rewardAccrued` and measures the
  **actual `quoteVault` balance delta** (`pulled = postQ − preQ`), then sets the pot
  `Q_e = rolloverQuote + pulled` and requires `Q_e ≥ minBatchQuote`. Sets
  `B_virt = ceil(Q_e · reserveRateE6 / 10^6)` (≥1 via ceil), window
  `[curSlot, curSlot + epochSlots)`, `epochSlots ∈ [32, 216000]` enforced at InitReward.
  Epoch account is a fresh caller-supplied 104 B program-owned account (`magic == 0` required),
  not a PDA.
- **SubmitBid** (Op 2, `handleSubmitBid`): bids are **target token (wSOL)**, transferred from
  the bidder's own token account into `targetEscrow` via TransferChecked, credited by **exact
  escrow balance delta** (Token-2022 fee-safe). **Irrevocable — there is no withdraw/cancel
  instruction anywhere in the 5-op dispatch** (`dispatch`: Init/Start/Bid/Settle/Claim only).
  A bidder may top up the same `BidReceipt` (bound to cfg+epoch+bidder+epochId); one receipt
  per bidder per epoch. Window check is `curSlot < endSlot` and epoch must be
  `cfg.activeEpochAcc`, unsettled.
- **SettleEpoch** (Op 3, `handleSettleEpoch`): permissionless, O(1), requires
  `curSlot ≥ endSlot` (no early settle; error 410) and `settled == 0`. Zero-bid settle is
  legal: `quotePaid = 0`, entire pot rolls over. Winner selection is not winner-take-all —
  uniform price: `quotePaid = floor(Q_e · B_e / (B_e + B_virt))`, `rollover = Q_e − quotePaid`
  (proven `quotePaid + rollover = Q_e`, Thm 1). No tie-breaking exists or is needed (batch
  clearing). All `B_e` wSOL is burned/sunk in one CPI at settle. Settle also performs the
  once-per-epoch `reserveRateE6` recalibration (see C-1). Long delay before settle is harmless:
  pot and bids are locked in program accounts; the next epoch simply cannot start until settle
  (`activeQuote > 0` gate), so a lazy cranker can delay but never divert funds.
- **ClaimQuote** (Op 4, `handleClaimQuote`): only the receipt's own `bidder` (signer, key
  checked against receipt) can claim, from any *settled* epoch (including non-active past
  epochs — overlapping claims supported). Payout `floor(Q_e · b_i / (B_e + B_virt))` paid from
  `quoteVault` under the `rewm` PDA. **Exactly once**: checks-effects-interactions — the
  receipt is zeroed and stamped `MAGIC_CLOSED` ("DEAD") and its rent lamports refunded to the
  bidder *before* the SPL transfer; `epoch.claimedQuote + payout ≤ epoch.quotePaid` is
  enforced, and `cfg.pendingClaims` is debited before the CPI. (This is the round-1
  close/revive fix pattern, applied correctly here.)

## Q2 — Double-claim / double-settle / epoch transitions / timing

All blocked: double-settle by `settled` flag + `activeQuote > 0` requirement; double-claim by
receipt destruction (re-presenting a closed receipt fails `magic == MAGIC_BID`); epoch-account
reuse by `magic == 0` requirement at StartEpoch; receipt revival across epochs by
cfg/epochAcc/epochId binding. Anyone can crank Start/Settle (by design), but cranking cannot
change amounts — only *when* an epoch runs, which matters only via C-1's rate decay. Slot
source is the Clock sysvar (`getSlot`); `epochSlots = 32` live is short (≈13 s), which
compresses the window in which competing bids can react (aggravates C-1 slightly).

## Q3 — Circular bidding / paying out more than collected

No. Bids must be wSOL from a token account the bidder controls (TransferChecked with bidder
as authority); portfolio capital inside percolator is USDC accounting, withdrawable only by
its owner through percolator, and cannot be routed into a bid by anyone else.
`ClaimReward` (Program.lean `handleClaimReward`) can only be signed by the market's immutable
`rewardRecipient` (the `rewm` PDA) and only pays the pinned destination in the CPI built by
StartEpoch (`quoteVault`) — accrued fees cannot be diverted to fund a bid. Recycling one's own
ClaimQuote proceeds into later epochs is ordinary re-bidding of one's own money. Payouts are
hard-capped: Σ payouts ≤ `quotePaid ≤ Q_e` (Thm 3, floor-superadditivity), and `Q_e` is backed
atom-for-atom by measured `quoteVault` delta + rollover. The module cannot pay out more quote
than fees actually pulled, nor more wSOL value than the pot (wSOL only ever flows *in*).

## Q4 — Fee accrual integrity

Clean. Trade path (Program.lean, trade handler): each side is charged `fee`, `fee2 = 2·fee`,
`rewFee = floor(fee2 · rewardBps / 10000)` (live: 100 % → `insFee = 0`), credited to
`mkt.rewardAccrued` and `dex.totalRewards` in the same instruction — the fee never leaves the
DEX vault SPL account, it is pure bucket accounting inside `V == C+I+R+S+totalRewards`.
`ClaimReward` decrements `rewardAccrued`, `totalRewards`, and `vaultBalance` by the same
`claimAmt ≤ avail` and performs the real SPL transfer atomically; `reqAmt == 0 ⇒ claim all`
cannot over-claim. `SweepSurplus` touches only `totalSurplus` (runner suite 13.4 regression-
tests that it cannot touch `totalRewards`). No skim/desync path found: accounting moves
exactly once, in one direction, and StartEpoch measures the real token delta rather than
trusting the counter. Live cross-check: `rewardAccrued == totalRewards == 390,076`. ✓

## Q5 — wSOL burn accounting

Live `burnMode = 1`: SPL `Burn` is impossible on the native mint, so SettleEpoch instead does
a PDA-signed TransferChecked of exactly `totalBids` from `targetEscrow` to `burnSinkTok`
(9A7suGiu…, owner = `rewAuth` PDA, pinned in cfg at InitReward, sink-mismatch error 404,
aliasing vs escrow/vault rejected). **It accumulates, it does not burn** — by design and
disclosed in the source header (RewardModule.lean:11-13). It is nevertheless a true sink:
the module's dispatch contains **no instruction that can move tokens out of `burnSinkTok` or
`targetEscrow`** (the only PDA-signed outflows are escrow→sink/burn of exactly `totalBids` at
settle, and quoteVault→bidder of a computed payout at claim). The `rewm` PDA can only sign
through this program's code (plus the percolator ClaimReward CPI whose destination StartEpoch
pins to `quoteVault`), so escrowed/sunk wSOL cannot be redirected. Side note: direct wSOL
donations to `targetEscrow` are never credited to any bid (per-bid delta measurement) and
become permanently stuck — a donation trap for careless senders, not an extraction path.

## Q6 — Module conservation & prize reach

Module-level identity that should hold, and does (3-bucket escrow conservation, also asserted
in svm-runner suite 13.7):

```
quoteVault.balance  ≥  activeQuote + rolloverQuote + pendingClaims      (equality absent donations)
targetEscrow.balance == Σ totalBids over unsettled epochs (+ stuck donations)
per epoch: quotePaid + rollover == Q_e ;  Σ payouts ≤ quotePaid ;  claimedQuote ≤ quotePaid
```

Enforcement: checked arithmetic everywhere, delta-measured credits, bucket updates in the
same instruction as the token movements, CEI on claims. **Prize reach: none.** The module
only ever holds (a) fee quote pulled from the `totalRewards` bucket — disjoint from C/I/R/S by
the percolator conservation identity and by ClaimReward's `≤ rewardAccrued` cap — and (b)
bidders' own wSOL. No code path in either program lets the auction touch market insurance,
any portfolio's capital, or position legs. Maximum theoretical win from breaking the auction
is the fee stream itself: 390,076 micro baseline + future 2 bps fees on this market.

---

## Candidate finding C-1 — Mispriced/decaying virtual reserve lets a thin-window bidder capture the fee pot far below fair wSOL value

- **What:** The uniform-price cap is only as strong as `B_virt = ceil(Q_e · reserveRateE6/10^6)`
  (Thm 4: `payout · B_virt ≤ Q_e · b`). Two compounding weaknesses:
  1. **Live init value:** `reserveRateE6 = 1,000,000` ⇒ `B_virt = Q_e` (1 wSOL lamport of
     virtual reserve per micro-USDC of pot). Fair wSOL/USDC rate at ~$150/SOL is
     ≈ 6.7×10⁹ in the same units — the reserve is ~6,700× too small. A sole bidder committing
     `b = Q_e` lamports (for a 1-USDC pot: 0.001 SOL ≈ $0.15) clears
     `floor(Q_e · b/(b + B_virt)) = Q_e/2`; `b = 9·Q_e` lamports (≈$1.35) clears ≈90 % of the pot.
  2. **Permissionless decay:** `nextReserveRateU64` (RewardModule.lean, `nextReserveRateNat`)
     *halves* `reserveRateE6` on every under-filled epoch — **including zero-bid epochs** —
     framed as anti-freeze self-calibration (Thm 6 / "Gap R3"). Anyone can manufacture quiet
     epochs: once `Q_e ≥ minBatchQuote`, crank StartEpoch, place no bid, crank SettleEpoch
     after 32 slots, repeat. Each cycle costs two transaction fees and ~13 s; ~20 cycles take
     the rate from 10⁶ to 1, at which point `B_virt = 1` lamport and a **1-lamport bid claims
     `floor(Q_e/2)`**. (Healthy epochs recalibrate upward — `clamp(clearedRate/4, 1, MAX)` —
     so the decay only persists while bidding stays thin, which the attacker controls by
     choosing when to run the final epoch; the 32-slot live window leaves little reaction time.)
- **Why it is arguably intended:** it is an open auction — any competing bid during the window
  restores fair pricing, and the rate logic is documented and proven as designed. The finding
  is that the *security of the pot's price* rests entirely on third-party bidding showing up
  inside a 32-slot window, while the decay crank is free and permissionless. That is an
  economic/design weakness, not an accounting break.
- **Prize surface?** **No.** Bounded strictly by the epoch pot (fees): 390,076 micro accrued at
  baseline (currently locked below `minBatchQuote`) plus future 2 bps fees. Insurance, vault
  portfolio, and user long are unreachable (Q6).
- **New vs rounds 1–2?** **Yes** — the reward module is new in round 3; rounds 1–2 concerned
  the percolator program's insurance/cross-margin surfaces.
- **Rating:** Low–Medium economic finding, fee-stream only. Suggested maintainer mitigations
  (not tested): don't decay the rate on zero-bid epochs (decay only on epochs with bids but
  `B < B_virt`); floor `reserveRateE6` at an oracle-free conservative bound; lengthen
  `epochSlots`; sanity-bound `initReserveRateE6` against target/quote decimals at InitReward.
- **Proposed local test (not run, per track rules):** in the svm-runner suite-13 harness,
  init a wSOL cfg with `reserveRateE6 = 10^6`, fund a pot ≥ minBatch, run N zero-bid epochs,
  assert `reserveRateE6 == max(1, 10^6 >> N)`, then submit a 1-lamport bid in epoch N+1,
  settle, claim, and assert payout == `floor(Q/2)` with total attacker wSOL spent == 1 lamport.

## Minor observations (not findings)

- **Dormancy by configuration:** live `minBatchQuote` (1 USDC) > accrued fees ($0.39) — no
  epoch can start yet; not a bug, but the baseline "390,076 micro already at setup" is not yet
  auctionable.
- **First-epoch bootstrap pricing** is set unilaterally by `marketAdmin` at InitReward
  (`initReserveRateE6`); there is no on-chain sanity check vs the target mint's market price
  (the module is deliberately oracle-free). Folded into C-1.
- **Crank liveness:** epochs/bids require caller-funded fresh EpochState/BidReceipt accounts;
  a settled epoch's BidReceipts that are never claimed keep their rent locked (bidder's own
  choice; claims are permissionless for the bidder and rent is refunded on claim).
