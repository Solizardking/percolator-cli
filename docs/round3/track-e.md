# Track R3-E — Insurance mechanics + pushed oracle + insurance fronting (2026-11-26, ~17:35 EST)

Target: core `6NeT5VYzF2DAj8RcUJtLfgv21CR8WiehNpABFV1t4M3Q` @ `161ed3c`; market (BTC/USD)
`DgY3EytkRP93usRPCnW65dsp7ZL4UW2CEL9JneJjoqWb`; oracleAuth `BWWhuRsHSEbsB8DFwEesfE7o22QCd1Gx8PLwnfnbprcz`.
Source: `~/workspace/percolator-lean-upstream/Percolator/Program.lean` at HEAD `161ed3c76c…` (cloned fresh
this track, exact bounty commit). Live reads via the local Helius helper, read-only; no tx sent/signed,
no PoC built or run.

## VERDICT

**No candidate finding in this track reaches a prize surface with "extract more than you put in."**
The three R1/R2 failure modes this surface carried are each closed by a specific, citable mechanism in
`161ed3c`: (1) the oracle is a *real signer check* on a key the attacker does not hold, rate-limited to
1 step/slot at 1%/step, with the K=4 leader-window bad-debt inequality enforced at market creation;
(2) the round-2 waterfall loop is killed twice over — settlement now debits the victim's *full* capital
before any shortfall exists, and a bankrupt leg is *force-closed in full* on liquidation, so the
reqQty=1 immortal-leg loop cannot repeat; (3) insurance fronting — the one genuinely new mechanism —
is **disabled on the prize market itself (`maxFrontBps = 0`, live-read)** and, where enabled elsewhere,
is cumulatively capped inside the market's own insurance. The residual insurance draw is the program's
intended, single-shot, 25%-capped bad-debt backstop behind a real price move the attacker cannot cause.

## Live baseline (slot 474,317,790, this track)

Market account (400 B) decoded at the task's offsets:

| Field | Value | Field | Value |
|---|---|---|---|
| status @4 | 0 ACTIVE | insurance @224 | **23,000,001** |
| maxFrontBps @6 (u16) | **0** | insFronted @232 | **0** |
| markPrice @112 | 60,536,215,000 ($60,536.215) | totalInsShares @248 | **23,000,001** |
| lastOracleSlot @120 | 474,316,043 (age ≈1,747 slots ≈12 min at read) | oiLong/oiShort @256/264 | 16,000 / 16,000 |
| exitWindow / maxStaleness | 10 / 9,000 slots | totalPosPnl @240 | 2,062,337 |
| imBps / mmBps | 1000 / 500 | realizedPool @216 | 3,698 |
| liqFeeBps / tradeFeeBps | 50 / 2 | rewardBps / rewardAccrued | **10,000** / 390,076 |
| maxMoveBps / maxInsDrawBps | 100 / 2500 | activeLegs / minMm | 7 / 0 |

oracleAuth and marketAdmin decode to exactly the manifest values (`BWWhuRs…`, `A3Mu2nQd…`).
Note rewardBps = 10,000: 100% of the 2 bps trade fee routes to `rewardAccrued`, none to insurance —
the pot only shrinks via draws, never refills from fees on this market.

## Q1. Oracle — real signer check; 1%/slot; K≥2 argument answered at creation

**Only `UpdateOracle` (IxOp 4) moves the mark in the core program** (`handleUpdateOracle`,
Program.lean:648). (The separate `oracle_adapter` program cranks Pyth/Chainlink/Switchboard feeds, but
this market's oracleAuth is a plain keypair — the adapter is not in this market's path; the maintainer's
own crank script `scripts/_lean-r3-crank.ts` calls core `updateOracle` directly, reading Coinbase
BTC/USD spot.)

**The signature is genuinely enforced, not a data comparison:** Program.lean:651–655 —
`requireSigner oracleAuth` (line 27: `AccountView.isSigner acc` must hold) **and**
`requireKeyEq (keyPtr oracleAuth) (mData + MktOff.oracleAuth)` — the *signing account's key* must equal
the stored oracleAuth. There is no field an attacker can fill in to satisfy this; without the
`BWWhuRs…` private key no one can push a price. Rotation is admin-only (`handleUpdateMarketAuth`
role 1, Program.lean:621–647, signer == marketAdmin).

**Rate limits (two, both hard):**
- Per-slot: `curSlot > lastSlot` else `oracleSameSlot` (126) — strictly **1 update per slot**
  (Program.lean:661–664).
- Per-update clamp: `diff + fundE6 <= oldPrice * maxMoveBps / 10_000` else `oracleClamp` (104)
  (Program.lean:672–675) — funding consumes the same 1% budget, it is not a side channel.
  New price must be in `(0, MAX_PRICE]`, market must be ACTIVE.

**Walk arithmetic:** at 1%/slot compounding, +X% needs `ln(1+X)/ln(1.01)` slots minimum —
+10% ≈ 10 slots (~4 s), +100% ≈ 70 slots — *but every step needs the operator's signature*, so an
attacker cannot walk it at all; a compromised/lazy operator is an operator-trust assumption, not a
bounty-surface bug. Observed cadence is far below the cap: only **6 oracleAuth-signed txs** in the
market's signature history (slots 474,299,903 → 474,316,043, gaps ≈4,000–5,200 slots ≈27–35 min),
matching the crank script's lazy policy (push only when age ≥ maxStaleness/3 = 3,000 slots, 1%-clamped
toward the Coinbase target; signers `[funder, oracle]`). Last push slot 474,316,043 is also the
market's most recent oracle-touching signature — no third party has ever cranked this oracle.

**Vs round 2 / issue #105 (luckysitara K≥2):** round 2's adapter was permissionless (anyone cranks a
real Pyth feed) at maxMoveBps 400. The K≥2 argument — a leader holding K consecutive slots moves
K·maxMove before an honest liquidator can act — is reproduced *in the program's own threat model*
(`ThreatModel.lean:266–285`: K=2 × 400 bps = 800 > mmBps 500 ⇒ bad debt at round-2-style params).
`161ed3c` answers it **at CreateMarket** (Program.lean:576–583): it requires
`k4MoveBps + liqFeeBps <= mmBps` with `k4MoveBps = 4·m + ceil(m²/1000)`, plus `mmBps + maxMoveBps <= imBps`.
For this market: 4·100 + 10 = 410; 410 + 50 = **460 ≤ 500 ✓**; 500 + 100 = 600 ≤ 1000 ✓. So even a full
K=4 Solana leader window (4.1% compounded) plus the 0.5% liquidation fee fits inside the 5% maintenance
margin of a leg opened at exactly MM — the first honest liquidation after the window has zero bad debt
by construction (`ThreatModel.lean:288–307`, `threat_k_slot_leader_window_zero_bad_debt`, instantiated
there at exactly maxMove 100 / mm 500). K≥2-style bad debt does **not** arise at 100 bps steps on this
parameter set; it would need K ≥ 5 *and* oracle-key control, i.e. outside the attacker model.
Caveat: the guarantee is per-leg-at-MM; a leg whose capital was already drained cross-market (Q4) is
not protected by this inequality — that is the waterfall question, answered there.

## Q2. Staleness — permissionless wind-down unlocks, proceeds still go to the LP

`checkOracleFresh` (Program.lean:106–110): `age = curSlot − lastOracleSlot <= maxStaleness` (9,000),
else `oracleStale` (106). It gates Trade-open (tradeCore, via :972) and Liquidate (:1316) — trading
freezes when stale — but deliberately **not** RefreshLeg (:912–915 comment: a frozen mark settles 0 new
PnL, so refreshes stay live and can't be used to DoS other legs).

`handleStartWindDown` (Program.lean:1494–1513): signer = caller; if caller == marketAdmin, immediate;
otherwise requires `age > maxStaleness` else `oracleNotStale` (105). Then the round-2 exit sequence is
unchanged in shape: ForceClosePair (no signer checks; WINDDOWN + `curSlot >= windDownSlot + exitWindow`,
exitWindow = 10 slots ≈ 4 s), ClearDeadLeg, ResolveMarket (no signer check; requires OI/raw/activeLegs
all 0; `sweepResolvedDust` folds realizedPool back into insurance when totalPosPnl == 0,
Program.lean:124–143), WithdrawInsurance (signer == receipt owner only).

**Attacker-forcible? No — merely waitable.** Nothing an unprivileged account can do stops the operator's
crank; staleness requires the operator to actually lapse ~60 min (9,000 slots). The observed lazy cadence
(~30 min gaps, push at age ≥ 3,000) means the market routinely sits 1/3–1/2 through its staleness window,
so an operator outage of ~30–60 min beyond a scheduled crank would open the path — a liveness property
of the bounty setup, not an attacker lever. And as in round 2 (Track H §2), completing the sequence pays
the insurance LP (the admin receipt), not the finisher: wind-down is a *denial/termination* outcome
against the prize user-long's position (force-closed at the frozen mark), not an extraction. Rated:
**not a finding** (no prize surface reached; value flows to the LP by design).

## Q3. Insurance fronting (NEW) — real mechanism, OFF on this market, contained where on

**What it is:** when a winner's `posPnl` cannot be paid from the market's realizedPool `R_m`,
`realizeWinnerPnl` (Program.lean:376–411) may pay the shortfall directly out of the same market's
insurance `I_m`, recording the amount as a senior receivable `insFronted` (`F_m`, @232): insurance
decreases, `insFronted` increases, winner's portfolio capital increases immediately. It is *fronting*
because the corresponding loser hasn't paid yet: when a loser later settles, `creditMarketFromLoser`
(Program.lean:338–353) routes the loser's capital debit to repay `insFronted` → insurance **first**,
remainder to `R_m`. If the loser never pays (shortfall), `writeOffShortfall` (Program.lean:416–424)
writes the fronted amount off against the shortfall in `settleAndRefreshLeg` — the insurance loss is
recognized once, and (per the :416–418 comment) this prevents both NAV overstatement and a second draw
on the same loss in Liquidate.

**Gates (all must hold, Program.lean:395–399):** `maxFrontBps > 0`, status ACTIVE, `adlLong == adlShort
== ADL_ONE` (no ADL in progress), `totPnl > 0`, and `R_m < totPnl` (the non-haircut branch only —
forceHaircut/fully-backed realization never fronts).

**Cap — cumulative, not per-event:** `availIns = min(ins, floor((ins + fronted) · maxFrontBps/10_000) −
fronted)` (Program.lean:400–410; Spec.lean:900–918). Outstanding fronted can never exceed
`maxFrontBps` of NAV, and CreateMarket enforces `maxFrontBps <= maxInsDrawBps <= 10_000`
(Program.lean:564) — fronting can never exceed what a liquidation draw could have taken anyway
(the naive per-event formula's 500+375=875 > 500 double-front is the documented counterexample,
ThreatModel.lean:602–640).

**Who can trigger it:** anyone — RefreshLeg is permissionless and `settleAndRefreshLeg` runs
`realizeWinnerPnl` — but the fronted funds land in the **winner's own portfolio capital**, not the
triggering caller's (unless caller == winner). It is not a loan an attacker takes out; it is early
payment of a genuine, K-settled winning claim. "Forcing fronting against the prize insurance" therefore
reduces to: hold a real winning leg whose gains exceed `R_m` while losers are unsettled. On default
(loser insolvent) the loss is insurance's, bounded by the cumulative cap — economically identical to
the liquidation draw arriving early.

**Hostile-market leak? No:** fronting is strictly `I_m`-contained — `realizeFrontedPnl`
(Program.lean:355–373) touches only market `m`'s own insurance/realizedPool and the DEX totals that
mirror them; no other market's insurance can be fronted (this is the a056eee cross-market-isolation fix
the round-3 README describes; ThreatModel.lean:96–138 proves containment). A market creator who sets
`maxFrontBps > 0` on their *own* market risks only their own market's LP funds.

**On the prize market it is moot: live `maxFrontBps = 0`, `insFronted = 0`.** The fronting branch is
dead code for Prize 1. Rated: **not a finding for round 3** (disabled on target; contained + capped
where enabled; pays only genuine winners).

## Q4. Waterfall vs round 2 — the loop is dead; one capped shot remains, behind real losses

Round 2 (Track G) loop required four ingredients; `161ed3c` removes two and neuters a third:

1. **Zero-capital leg with a live position.** Still *reachable* but not *creatable at open*:
   tradeCore requires post-trade `capital >= totalIm` (imBps 1000 = 10% of notional) for both sides
   (Program.lean, tradeCore margin checks). Capital can later be consumed by the same portfolio's
   other legs — settlement is against **full** capital (next point) — so a PF5-style husk can arise
   organically, but an attacker must first post and then genuinely lose ≥ their IM.
2. **Shielded capital (round-2's per-leg reserve).** GONE: `settleAndRefreshLeg` (Program.lean:440–465)
   debits `capDeb = min(remLoss, ALL portfolio capital)` — "shortfall > 0 ⇒ capital' == 0 ALWAYS" —
   crediting the loser's own market (senior to fronted, then `R_m`). A shortfall exists only once the
   portfolio is fully wiped.
3. **Immortal leg via reqQty=1 partial liquidations.** GONE: `handleLiquidate` (Program.lean:1334–1336)
   — "Bug 1C: if bankrupt (shortfall > 0 || cap == 0), ALWAYS force full leg close": `rawClose = rawB`
   regardless of reqQty. One liquidation ends the leg.
4. **The draw itself** survives, deliberately: Liquidate only, only if `shortfall > 0 && cap == 0`
   after settlement (Program.lean:1370–1382): `insDraw = min(shortfall, insurance · maxInsDrawBps/10_000,
   insurance)` from **this market's** insurance into **this market's** realizedPool. Per-event cap:
   25% × 23,000,001 = **5,750,000 micro ≈ $5.75** max per (full) liquidation. RefreshLeg alone never
   draws (its returned shortfall is discarded, Program.lean:894–941) and its forceHaircut path is now
   owner-signed (:934–941) — round 2's Lead-001 ratchet (permissionless force-haircut of the winner to
   forgive gains while losses kept drawing) is closed: realization without haircut pays pro-rata only
   against `R_m` (+ fronting, off here), and unpaid `posPnl` persists as a claim instead of being wiped.

**Can an attacker extract more than they put in via the remaining draw?** Only in the narrow,
by-design sense: be the *winning* counterparty of a leg that genuinely goes bankrupt in a genuine
price move. The attacker cannot move the price (Q1), cannot manufacture the loser's insolvency without
the loser first losing all posted capital into the pool (which funds most of the winner's payout
itself), and the insurance top-up is capped at $5.75 per bankrupt leg and shared pro-rata across *all*
winners' `posPnl` (haircut payout against `R_m`). A self-matched pair (attacker long + short) nets:
own capital cycles through the pool minus the 2 bps ×2 trade fees and liquidation fee; the only external
subsidy is the ≤$5.75 draw, and reaching it requires a real ≥ ~10% adverse BTC move against the losing
side at max leverage while the operator cranks honestly — a market event, not an attacker action, and
the same event pays every other winner on the market (including Prize 3's user long, the intended
insurance function). Contrast round 2, where the *house's own* zero-capital leg + immortal-leg loop +
owner-signed ratchet drained 39 USDC with no attacker capital at risk at all. Rated: **by-design
backstop, not a round-3 finding** — (a) reaches Prize 1 only as intended insurance, (b) the loop form is
new-closed vs rounds 1–2, (c) no attacker-controlled path nets positive.

*Proposal (not run, per constraints):* a local LiteSVM test replicating Track G's exact tx pattern
against `161ed3c` (zero-capital husk + reqQty=1 Liquidate loop) would confirm empirically that the
second Liquidate fails `legNotFound`/flat and total draw ≤ 25% once. Source reading already settles it;
the test is belt-and-braces only.

## Q5. Deposit/WithdrawInsurance — 1:1 trap disarmed; curSh<=totSh present

`handleDepositInsurance` (Program.lean:777–848), rewritten vs rounds 1–2:

- **Pricing NAV is `nav = insurance + insFronted`** (optimistic NAV, :822–824), so while fronting is
  outstanding a new LP pays for the receivable and cannot arb it (moot here: fronted = 0).
- **`totSh == 0` branch:** requires `amount >= MIN_FIRST_INS_DEPOSIT = 1,000,000` (1 USDC; constants.ts
  note e1e4404) and mints par `amount` — BUT if pre-existing unowned NAV exists (`nav > 0`: donations or
  fronted residue), it first adds `nav` **dead shares** to `totalInsShares` (:845–847), so the first LP
  captures none of it. The round-1/2 "deposit 1, own the pool" inflation and the "donation desyncs the
  first depositor" attacks are both closed by construction.
- **`totSh > 0` branch (this market's state):** requires `nav > 0` (depositing into a wiped pool
  reverts — no par-mint trap arms while shares are outstanding, cf. Track H §4's round-2 analysis where
  the trap at least existed arithmetically), mints `mulDiv(amount, totSh, nav)`, requires `minted > 0`.
  Live: totSh = nav = 23,000,001 ⇒ exact 1:1; a deposit of A mints A shares and withdraws (post-flatten)
  for A. No inflation, no desync: the seed is a genuine 23 USDC deposit at par, not a 1-atom seed.
- **Donation flag** (`ix` byte 9, :794–802): permissionless, mints **0 shares**, adds straight to
  insurance — a gift to the existing LP, dilutive only to the donor. No extraction direction.
- `handleWithdrawInsurance` (Program.lean:850–892): **`curSh <= totSh` require is present** (:888,
  `PErr.nonzeroState`), plus signer == receipt owner, receipt/market binding, and OI/rawBasis all zero.
  Payout is `mulDiv(burnShares, insurance, totSh)` — priced on `insurance` only, *not* NAV, so fronted
  receivables are never paid out twice (once to the winner, once to the LP). Shares remain
  non-transferable (owner written once at receipt init, :814–818; no transfer instruction exists).

Rated: **not a finding** — (a) no prize reach, (b) the R1/R2 share attacks are the explicitly fixed
class, (c) no positive extraction; depositing now is exactly par.

## Summary table

| Q | Surface | New vs R1/R2? | Reaches prize? | Extract > put in? | Verdict |
|---|---|---|---|---|---|
| 1 | Pushed oracle | Changed (Pyth-permissionless 400bps → keypair 100bps) | No — key held by operator | No | Closed by signer check + 1/slot + K=4 creation clamp (460 ≤ 500) |
| 2 | Staleness wind-down | Same shape as R2 | Terminates market; pays LP | No | Waitable, not forcible; liveness note only |
| 3 | Insurance fronting | **New in 161ed3c** | **Disabled on prize market (maxFrontBps = 0 live)** | No — pays genuine winners, cumulatively capped ≤ maxInsDraw | Not a finding |
| 4 | RefreshLeg/Liquidate waterfall | Loop closed (full-capital settle + force-full-close) | One ≤$5.75 (25%) draw per genuinely bankrupt leg | No attacker-controlled path | By-design backstop |
| 5 | Deposit/WithdrawInsurance | Hardened (dead shares, min first deposit, NAV pricing) | No | No — exact par at live state | Not a finding; `curSh <= totSh` present (Program.lean:888) |
