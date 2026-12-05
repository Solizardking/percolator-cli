# Track R3-B — Cross-market isolation audit (round 3, percolator-lean @161ed3c)

Scope: core program `6NeT5VYzF2DAj8RcUJtLfgv21CR8WiehNpABFV1t4M3Q`, DEX
`HqEbFccTn82RgLwD6NBLhtGmwX84XfYcgrqBEVnaTUFB`, prize market (BTC/USD, marketId 1)
`DgY3EytkRP93usRPCnW65dsp7ZL4UW2CEL9JneJjoqWb`. Read-only: source review of
`aeyakovenko/percolator-lean` @ `161ed3c76c8698bbca1a8d9042c9e5b2072a80fe` (present at
`~/workspace/percolator-lean-upstream`, exact bounty commit) + read-only mainnet RPC
account reads via the local Helius helper. No transactions sent, no PoCs executed.
Maintainer scripts were read as data only, never run.

## VERDICT: isolation claim CONFIRMED (for the prize surfaces, as deployed)

The maintainer's claim — since `a056eee`, one market's losses cannot touch another
market's insurance, realized pool, or a third party's capital — holds in the @161ed3c
source and on the live prize DEX. Every mutation of a per-market pool field
(`insurance`, `realizedPool`, `insFronted`, `totalPosPnl`, `rewardAccrued`) is scoped
to the single market account passed into that instruction (exhaustive write-site
audit, §3). The one fungible quantity is a portfolio's *own* shared capital — that is
the advertised cross-margin feature, it is bounded by that portfolio's own funds, and
the pre-fix shielding hole that turned it into an insurance drain is closed.

Caveat on wording: "user capital … 100% untouchable" is true only *across owners*.
A portfolio's own capital is deliberately reachable by losses on any of its own legs
on any market of the DEX (§2, §4). No path lets a hostile market reach the prize
portfolios' capital, because adding a leg to a portfolio requires its owner's
signature on every leg-allocating path (§3.7).

## Q1 — CreateMarket is permissionless on the prize DEX; creator sets the oracle

`handleCreateMarket` (`Percolator/Program.lean:538-620`):

- Only authority required: `creator` must sign (`requireSigner creator`, L542). No DEX
  admin check, no whitelist. The market account must be fresh (`checkFreshAccount`,
  L544) and the mint must equal the DEX's `quoteMint` (L549).
- `oracleAuth` is an arbitrary account argument stored verbatim into
  `MktOff.oracleAuth` (L601, `pubkeyCopy (mData + MktOff.oracleAuth) …`). It is never
  validated against any program or registry. The creator also becomes `marketAdmin`
  (L602) and can later rotate `oracleAuth` at will (`handleUpdateMarketAuth` role 1,
  `Program.lean:622-646`).
- The sole price feed for the core program is `handleUpdateOracle` (`Program.lean:648-703`):
  signer must equal the market's stored `oracleAuth` (L655); one step per slot
  (L659-662); each step's move + funding is clamped to that market's own `maxMoveBps`
  of its own mark price (L671-674). So a market creator fully controls their market's
  price path within the per-step clamp — a hostile oracle is a designed-in capability,
  contained per-market (see §3).
- Creator-chosen parameters (bounded at L571-586): `maxMoveBps ≤ 2500`,
  `mmBps < imBps ≤ 10000`, `k4MoveBps + liqFeeBps ≤ mmBps`, `mmBps + maxMoveBps ≤ imBps`,
  `maxFrontBps ≤ maxInsDrawBps ≤ 10000`, `tradeFeeBps ≤ 1000`, `maxOi ≤ MAX_OI`,
  `minMm`, `rewardBps`. A hostile market may therefore set `maxFrontBps = maxInsDrawBps
  = 10000` (100% fronting/draw) — against *its own* insurance only.
- Cost: DEX `createFee` is charged only if > 0 (L588-594). **On-chain: the prize DEX's
  `createFee` (DexOff+152) reads 0** — creating a market on the prize DEX is free
  apart from account rent.

Empirical confirmation (read-only `getProgramAccounts`, dataSize 400, memcmp DEX at
offset 16): **8 markets already exist on the prize DEX** (ids 1–8; `nextMarketId = 9`).
Ids 2–7 were created by a non-operator admin (`J7ak7pzSnU3Wpy2adKKPSDvrjz4bAedpyowg3m7oGbwD`)
and id 8 by another (`BEmX1nfeZT5i4VpSEeZmhiYxpZ9z4Y1LQLjAtPR9c3re`), each with a
*distinct arbitrary `oracleAuth`* and zero insurance — i.e. permissionless creation
with creator-controlled oracles is not hypothetical; it has already happened on the
prize DEX, and none of those markets holds or has drawn any prize value (all I = 0;
id 8 holds R = 5 dust of its own).

## Q2 — Portfolios are DEX-scoped; capital is shared across up to 8 markets

- `handleInitPortfolio` (`Program.lean:705-719`) binds a portfolio to exactly one DEX
  (`PflOff.dex`); every handler re-checks `pfl.dex == dex`.
- A portfolio has **one** capital field (`PflOff.capital`, Layout.lean:88 — commented
  "shared cross-margin collateral!") and 8 leg slots (`MAX_LEGS = 8`, Layout.lean:24).
- `findOrAllocLegSlot` (`Program.lean:219-245`) is explicitly permissionless
  cross-margin: "any market sharing this DEX's base collateral mint may occupy any of
  the portfolio's 8 leg slots (zero special market 0, zero admin whitelist)" (L225-228).
  Yes — one portfolio can and does hold legs on two (up to eight) markets
  simultaneously, all margined against the single shared `capital`
  (`totalMm`/`totalIm` are sums over legs, `syncLegMargins`, `Program.lean:300-322`).
- Withdrawal is gated on the *sum*: `handleWithdrawCollateral` requires every open
  leg refreshed in the same slot and `capital − amount ≥ totalIm` (all markets)
  (`Program.lean:743-775`).

## Q3 — Every cross-market value path, traced

### 3.0 Write-site audit (the deciding evidence)
Grepping every store/add/sub on `MktOff.insurance | realizedPool | insFronted |
totalPosPnl | rewardAccrued` in `Program.lean` gives exactly these sites, and in
every one the pointer is the single `mData`/`mktData` of the market account passed
to that instruction: `sweepResolvedDust` L128-140, `creditMarketFromLoser` L346-351,
`realizeFrontedPnl` L362-370, `realizeWinnerPnl` L388-392, `writeOffShortfall` L423,
`settleAndRefreshLeg` L445-450, `handleDepositInsurance` L801/844,
`handleWithdrawInsurance` L886, `tradeCore` fee split L1016-1019, `handleLiquidate`
L1372-1374, `handleClaimResolved` L1647-1651, `handleClaimReward` L1762. **No
instruction ever writes two markets' pool fields** — the only multi-market
instruction, `TradeWithMatcher`, loops over distinct markets and invokes the same
single-market `tradeCore` per market with that market's own data pointer
(`settleMatcherOffersLoop`, `Program.lean:1910-1961`).

### 3.1 Settlement (`settleAndRefreshLeg`, `Program.lean:431-469`) — the a056eee fix
- Gain: accrues to the leg's `posPnl` and that market's `totalPosPnl` only (L443-446).
- Loss: burns the leg's own `posPnl` first, then debits the portfolio's **full**
  shared capital — `capDeb = min(rem1, cap)` over the *entire* `PflOff.capital`
  (L456-462) — crediting only the settled market via `creditMarketFromLoser`
  (repay that market's `insFronted` senior, remainder to that market's
  `realizedPool`, L340-352). Residual `shortfall` is passed through
  `writeOffShortfall` (writes off that market's fronted bad debt, L418-424) and
  *returned to the caller* — settlement itself never draws insurance.
- This is the structural change vs the round-2 code. At `02295c0` (pre-`a056eee`)
  the same function read: `availCap = cap − otherMm; capDeb = min(rem1, availCap)`
  ("NEVER debit below `otherMm = totalMm − leg.cachedMm`") — capital was *shielded*
  behind the other legs' maintenance margin, so a leg could manufacture a shortfall
  (→ insurance draw) while the portfolio still held capital. @161ed3c the comment is
  inverted: "Full-capital settlement (closes Bug 1B): NEVER shield `pfl.capital`
  behind another leg" (L455-456), with the invariant `shortfall > 0 ⇒ capital' == 0`.

### 3.2 RefreshLeg (`Program.lean:894-941`)
Permissionless, but the returned shortfall is **discarded** (`let _ ←
settleAndRefreshLeg`, L940) — a refresh can debit the portfolio's own capital into
that market's pool but can never draw any insurance. Unpaid shortfall stays as
unbacked `totalPosPnl` *of that same market*, i.e. a future pro-rata haircut for
that market's winners (`haircutPayoutU64`, L272-274), not a claim on any other
market. `forceHaircut = true` now requires the portfolio owner's signature (L929-937)
— in round 2 it was permissionless (Track G's ratchet abused it; the owner happened
to be the signer there anyway).

### 3.3 Trade / tradeCore (`Program.lean:960-1248`)
Settles only the two counterparties' legs **on the traded market** (L986-987 etc.);
shortfalls from those settles are likewise discarded (no insurance draw in Trade).
Fees split within the same market: `insFee → MktOff.insurance` of that market,
`rewFee → MktOff.rewardAccrued` of that market (L1014-1020). `applyExecSpread`
(L943-958) moves capital directly between the two *trading* portfolios — both of
whom signed (`handleTrade` requires both owners, L1250-1287). Mode 4
(`tradeNettedCore`, L1222-1248) is a composition of the same `tradeCore` modes on
one market.

### 3.4 Liquidate (`Program.lean:1289-1449`) — waterfall is per-market
- Victim solvency is portfolio-wide (A1 fix: `checkAllLegsFreshLoop` L1339 — all of
  the victim's legs, on all markets, must be refreshed in the same slot before the
  solvency test, so cross-market losses are settled into capital first; each such
  refresh debits capital per §3.1).
- The insurance draw is strictly same-market and doubly gated (L1367-1376):
  `if shortfall > 0 && cap == 0` — shared capital across *all* markets must be
  exactly zero — then `insDraw = min(shortfall, insurance_m × maxInsDrawBps_m /
  10000, insurance_m)`, moved `I_m → R_m` of the victim leg's market only.
- The liquidation fee is paid from the victim's own capital (L1352-1365), never
  from a pool. Mode 1 (takeover, L1378-1407) transfers the leg within the same
  market/side, OI/ADL bit-invariant, taker must post full cross-margin IM.
  Mode 0 (L1408-1435) reduces **both sides of the same market** by
  `eff ≤ min(oiLong, oiShort)` and re-derives that market's ADL indices — ADL is
  per-market by construction (`adlLong/adlShort` are fields of the market account;
  `deriveAdlU64`, L266-268).

### 3.5 ForceClosePair (`Program.lean:1514-1598`), ClearDeadLeg (L1451-1492)
Both take exactly one market, settle only legs on that market (shortfalls
discarded), and adjust only that market's OI/rawBasis/ADL. ForceClosePair
additionally requires WindDown + exit window elapsed (L1528-1532).

### 3.6 Resolve / ClaimResolved / dust sweeps — one narrow, non-attacker path
`handleClaimResolved` pays from the resolved market's own `R_m` pro-rata
(L1622-1655). `sweepResolvedDust` (L124-142) moves a market's `R_m` dust to *its
own* `I_m` if LP shares exist, else to DEX `totalSurplus`; on a RESOLVED market
with `totalInsShares == 0` it also moves orphan (donated) `I_m` into
`totalSurplus`, which the DEX admin alone can sweep to the fee vault
(`handleSweepSurplus`, L1714-1740). This is a real cross-bucket path, but it cannot
reach the prize insurance: the prize market has `totalInsShares = 23,000,001 > 0`,
is ACTIVE, and resolution first requires OI/rawBasis/activeLegs all zero
(`handleResolveMarket`, L1600-1620). Rated: not a finding against any prize surface.

### 3.7 Can a hostile leg be attached to a *prize* portfolio?
No. Legs are allocated only inside `tradeCore`/`tradeNettedCore` (both owners sign
in `handleTrade`; in `handleTradeWithMatcher` the taker owner signs, L1994, and the
LP portfolio must have pre-bound the matcher context by its own owner's signed
`handleSetPortfolioMatcher`, L1775-1792 + check at L2013-2015), inside Liquidate
mode 1 (the *taker's own* portfolio, owner-signed, L1383-1393), and nowhere else.
`RefreshLeg`/`ClearDeadLeg`/`Liquidate` on someone else's portfolio can only settle
or shrink legs that already exist. On-chain: the vault prize portfolio
(`DdJ7fuDL…n88b`) has `legCount = 0`, capital 23,000,000, no matcher context — there
is no instruction by which a third party can give it a hostile leg.

### 3.8 Fronting (`realizeWinnerPnl` / `realizeFrontedPnl`, `Program.lean:356-416`)
The only `I → capital` channel besides the liquidation draw. It is same-market
contained in three ways: (i) funds come only from that market's `I_m`, capped at
`maxFrontBps_m` of `I_m + insFronted_m` NAV (L398-410); (ii) it fires only when
`R_m + availIns ≥ totalPosPnl_m` — the market's aggregate winner claims are fully
covered — and only while ACTIVE with both ADL indices == 1 (L393-397); (iii) the
fronted amount is tracked as `insFronted_m`, repaid *senior* by that market's
future loser debits (L340-352) and written off against that market's shortfalls
(L418-424), so it cannot be double-drawn in Liquidate. **On-chain: the prize
market's `maxFrontBps = 0`** — fronting is disabled on the prize market entirely,
and `insFronted` reads 0. (All 8 markets on the DEX currently have `maxFrontBps =
0`.) A hostile market may enable fronting against its *own* seeded insurance;
fronted cash lands in the winner's shared capital and can subsequently be lost on
another market — but that cash was the winner's fully-backed claim on the hostile
market, and the flow is value-neutral to every other market's pools.

## Q4 — Does global conservation permit inter-market movement?

Formally yes, substantively no (for pools). The identity is DEX-global
(`DexOff.vaultBalance = totalCapital + totalInsurance + totalResidual +
totalSurplus + totalRewards`, Layout.lean:160-200) and the totals are plain sums
over per-market fields — verified on-chain at read time: C 152,041,265 +
I 23,000,001 + R 3,703 + S 0 + Rewards 390,076 = V 175,435,045, exact; and the
R total decomposes exactly as prize-market R 3,698 + market-id-8 R 5. A global
identity alone would not detect value hopping between markets. What prevents it
is not the identity but the write-site scoping in §3.0 plus the two gates in
§3.4/§3.8. The quantities that *do* legitimately move between markets are:
(a) a portfolio's own capital (deposited once, debited/credited by its legs on any
market — cross-margin by design); (b) resolved-market dust/orphan insurance into
DEX surplus (§3.6, admin-only onward sweep, unreachable for the prize market);
(c) liquidation fees out of the vault to the liquidator, debited solely from the
victim's capital bucket (L1352-1365). None of these can move value *out of* a
market's `I_m`/`R_m` into another market.

## Q5 — Verdict and deciding code locations

**CONFIRMED.** The round-2 cross-margin + hostile-oracle drain is structurally
closed @161ed3c. Deciding locations:
1. `Program.lean:456-462` — full-capital settlement (shielding removed; this is
   the `a056eee` change, cf. `02295c0` L313-314 `availCap = cap − otherMm`).
2. `Program.lean:1367-1376` — insurance draw only from the victim leg's own
   market, only when portfolio-wide capital == 0, capped by that market's
   `maxInsDrawBps`.
3. `Program.lean:380-416` + L340-352 + L418-424 — winner realization/fronting
   contained to `R_m + capped I_m` of the same market, with senior repayment and
   bad-debt write-off preventing double-draws.
4. `Program.lean:929-937` — `forceHaircut` is owner-signed (was permissionless).
5. §3.0 write-site audit — no multi-market pool writes exist in the program.

### Discrepancy note: README history vs our round-2 Track G
The README says round 2 "was claimed via a cross-margin + hostile-oracle insurance
drain — a throwaway market with an attacker-controlled oracle, cross-margined
against the honest prize market, bled its insurance through shared capital."
Our Track G audit of the *actual* round-2 mainnet drain (`findings/track-g.md`)
found a different proximate flow: the pot was drawn by repeated `Liquidate`
(mode 0, reqQty 1) on a zero-capital house portfolio's leg **on the prize market
itself**, through the designed capped `I_m → R_m` waterfall, paid out to the house
short — with cross-market structure as an *amplifier*, not the draw path: the
victim portfolio's second leg sat on an uninsured market 2, pinning its shared
capital at 0, and force-haircut refreshes siphoned its realized gains cross-market
into market 2's pool (Track G verified a window where market-2 `R` rose by exactly
market-1's paid-out 563,032). The maintainer's `_lean-xmargin-drain.ts` repro
(read as data) constructs yet another variant — attacker SHORT on the honest
market + LONG on a crashed attacker-oracle market, liquidating on both — which
exploits the pre-`a056eee` `otherMm` shielding (§3.1) that Track G's flow did not
need. Assessment: the two accounts are compatible at the level of the *fix* (both
variants die under full-capital settlement + the `cap == 0` draw gate +
owner-signed forceHaircut), but the README's one-line history does not match the
flow our on-chain forensics documented for the round-2 pot itself; if the bounty
pays on "the round-2 bug", which of the two flows was actually claimed is worth
the maintainer clarifying. For round 3 it does not matter: both are blocked.

## On-chain state at audit time (read-only, 2026-11-26 ~17:40 EST)

- DEX: createFee 0; V 175,435,045 = C 152,041,265 + I 23,000,001 + R 3,703 + S 0 +
  Rewards 390,076 (exact; drift vs the brief's baseline is ordinary live trading —
  C moved, prize surfaces unchanged).
- Prize market (id 1): status ACTIVE, insurance **23,000,001 (intact)**,
  totalInsShares 23,000,001, R 3,698, insFronted 0, totalPosPnl 2,062,337,
  oiLong = oiShort = 16,000, maxFrontBps **0**, maxInsDrawBps 2500,
  tradeFeeBps 2, rewardBps 10,000 (all fees to the reward module),
  oracleAuth `BWWhuRsHSEbsB8DFwEesfE7o22QCd1Gx8PLwnfnbprcz` (matches
  lean-mainnet-r3.json), marketAdmin = upgrade authority
  `A3Mu2nQdjJXhJkuUDBbF2BdvgDs5KodNE9XsetXNMrCK`.
- Vault prize portfolio `DdJ7fuDL…n88b`: capital **23,000,000 (intact)**,
  legCount 0, totalMm/totalIm 0, matcherCtx unset.
- User-long prize portfolio `8zJmB4Qc…LXzg`: capital 22,963,479, one leg — LONG on
  the prize market, rawBasis 3,000 (0.003 BTC), posPnl 0.
- Markets 2–8 on the same DEX: all insurance 0; none has touched a prize surface.

## Candidate findings

None that reach a prize surface. Specifically:

| Candidate | Reaches prize surface? | New vs rounds 1–2? | Disposition |
|---|---|---|---|
| Hostile-oracle market creation on prize DEX (free; Q1) | No — oracle control is confined to the created market's own K/pools (§3) | No (designed-in; maintainer's own repro uses it) | Not a finding |
| Shared-capital fungibility across a portfolio's own markets | Only the owner's own capital, by design (§3.1, §4a) | No — this is the cross-margin feature itself | Not a finding |
| Resolved-market orphan insurance → DEX surplus (§3.6) | No — prize market has shares > 0, is ACTIVE, and resolution needs zero OI | No | Not a finding |
| Fronting on a self-created market (maxFrontBps up to 100%) | No — draws only the creator-seeded `I_m`, fully-backed gate (§3.8); prize market has maxFrontBps = 0 | No | Not a finding |

## Proposed executable test (not run, per constraints)
A LiteSVM test replicating the maintainer's `_lean-xmargin-drain.ts` scenario
*plus* the Track G variant (zero-capital victim whose second leg sits on the
hostile market, repeated reqQty-1 liquidations on the prize-market leg) against
the @161ed3c ELF would settle the isolation claim empirically for both round-2
flow shapes. Source analysis already decides it (§3.1, §3.4); the test is
confirmatory only.
