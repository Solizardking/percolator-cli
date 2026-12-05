# Round-3 bounty audit — consolidated findings (percolator-lean `161ed3c`)

## What this adds

The full write-up and artifacts of our round-3 bounty audit: a consolidated report
(this file), the two candidate findings as standalone reports with reproduction
evidence, and the five per-track working files they rest on. New files only;
nothing existing is modified.

This is a separate filing from the round-1 C-1 report in
[#106](https://github.com/aeyakovenko/percolator-cli/issues/106) — different round,
different build, different findings.

| File | Contents |
|---|---|
| `docs/round3/ree-01-reward-auction-reserve-deflation.md` | **REE-01** — reward auction virtual-reserve deflation (candidate finding) |
| `docs/round3/ree-01-repro/` | Bit-exact Rust model of the pinned reward-module arithmetic (`cargo test`) |
| `docs/round3/ree-02-rewardmodule-does-not-build.md` | **REE-02** — pinned commit `161ed3c` does not compile |
| `docs/round3/ree-02-evidence/` | `lake build` log + identifier grep at the pinned commit |
| `docs/round3/track-a.md` … `track-e.md` | Per-track audit files (deployed bytes / cross-market isolation / reward module / prize-portfolio theft / insurance-oracle-fronting) |

## Scope and method

Target: percolator-lean `161ed3c` — core `6NeT5VYzF2DAj8RcUJtLfgv21CR8WiehNpABFV1t4M3Q`, reward module `D8V9aNXEPjgan1Kz4wjYrW5UJZzJWsGYsVJpa6NPtEMw`, BTC/USD market `DgY3EytkRP93usRPCnW65dsp7ZL4UW2CEL9JneJjoqWb` on DEX `HqEbFccTn82RgLwD6NBLhtGmwX84XfYcgrqBEVnaTUFB`.

Method: read-only source audit at the exact bounty commit (source is public: `aeyakovenko/percolator-lean` HEAD == `161ed3c76c8698bbca1a8d9042c9e5b2072a80fe`), deployed-ELF verification, and read-only mainnet RPC reads (slots ≈474.30–474.32M, 2026-11-26 ~17:37–17:45 EST). **No transactions were sent and no PoC was executed on-chain**; the one executable confirmation (REE-01) is a local, bit-exact arithmetic model, labelled as such.

## Headline verdict

**No track found a path that extracts more than the attacker puts in from any of the three $23 prize surfaces.** The round-2 kill chains are verifiably dead on this build — in source, in the deployed ELFs, and against live state. The one genuine new candidate (REE-01) is confined to the reward module's fee stream and cannot touch insurance, the vault portfolio, or the user long.

Prize state at audit close (all intact): insurance 23,000,001 / totalInsShares 23,000,001 · vault portfolio capital 23,000,000 · user-long capital 22,963,479 (0.003 BTC long). DEX conservation exact at every read.

## Candidate findings, ranked

### 1. REE-01 — Reward auction virtual reserve mispriced + permissionlessly decayable — NEW in round 3 · fee-stream only · Low–Medium

- The auction pays USDC from the accrued-fee pot at a uniform `xy=k` price against a virtual wSOL reserve `B_virt`. Live `reserveRateE6 = 1,000,000` ⇒ `B_virt = Q_e` — roughly **6,700× below** the fair wSOL/USDC rate (~6.7×10⁹). A sole bidder staking `b = Q_e` lamports (~$0.15 against a $1 pot) clears ~half the pot; `9·Q_e` clears ~90%.
- `nextReserveRateU64` **halves the rate on every under-filled epoch, including zero-bid epochs**. Epochs are permissionless to crank (StartEpoch → no bid → SettleEpoch; live `epochSlots = 32`, ~13 s/cycle): ~20 crank cycles drive the rate to 1, after which a **1-lamport bid claims `floor(Q_e/2)`**.
- Bounds: strictly the fee stream — 390,076 micro accrued at baseline plus future 2 bps trade fees. ClaimReward is hard-capped at `rewardAccrued` (a bucket disjoint from insurance/capital), so no prize surface is reachable. The module is currently **dormant**: live `minBatchQuote = 1,000,000` > accrued 390,076, and no epoch has ever run — the flaw becomes live the moment the first epoch can start (accrual crossing the batch threshold, or an admin config change).
- Confirmed by a bit-exact local unit test of the pinned arithmetic (`ree-01-repro/`); an end-to-end LiteSVM run is blocked by REE-02. Full report: `ree-01-reward-auction-reserve-deflation.md`.

### 2. REE-02 — Pinned commit `161ed3c` does not compile — NEW in round 3 · reproducibility

- `Percolator/RewardModule.lean` calls `checkTokenOr2022Prog` (defined nowhere in the tree) and `checkTokenProg` (defined only in `Percolator/Program.lean`, which RewardModule does not import). `lake build` at the pinned commit fails on `Percolator.RewardModule`, so the advertised proof set cannot be reproduced from the published source, and the deployed reward module cannot have been built from any published commit.
- Evidence: `ree-02-evidence/lake-build-161ed3c.log`, `ree-02-evidence/grep-undefined-identifiers.txt`. Full report: `ree-02-rewardmodule-does-not-build.md`.

### Everything else — no candidate

- **Track A (deployed bytes):** no candidate. Core ELF 86,152 B sha256 `44d1aa55f6bf8fb12a964ab05462fa88f913b632325c18fae08324f4097b5c5d`; reward ELF 19,776 B sha256 `03ec4d33fcdfb8e2ef173ba7381317523606c3c93052895c36c2822ab7f48be4`. C-1 tombstone stores confirmed in both ELFs at cited offsets with per-type zero-fill word counts; fronting/reward fields present; live layouts (400B market / 912B portfolio) match source.
- **Track B (cross-market isolation):** maintainer's isolation claim **CONFIRMED as deployed**. CreateMarket is permissionless with creator-controlled oracles (8 markets already exist on the prize DEX, all I = 0) and portfolios are DEX-scoped cross-margin by design — but the exhaustive write-site audit found no pool-crossing path: liquidation draws come only from the victim leg's own market and only at portfolio capital == 0, fronting is same-market and disabled on the prize market (`maxFrontBps = 0`), and no third party can attach a leg to a prize portfolio (all leg-allocating paths are owner-signed).
- **Track D (prize-portfolio theft):** both prize portfolios **SAFE**. Every value-out path is owner-signer-gated and the owners are unpersisted throwaway keypairs. C-1 is dead on this build: CloseAccount type-dispatches with exact per-type lengths, zero-fills the full per-type word count, stamps MAGIC_CLOSED, and explicitly rejects dest == account aliasing; every init branch zero-fills before writing any field — no add-without-zeroing branch remains. The user-long's counterparty is portfolio `5StcqYsJj5A1brXYYzQJ79hfvki2kzibSPC3X3qCKQ7D`, owned by the operator's own unpersisted throwaway — nobody can sign for it either. Worst designed leak: a liquidation fee of ≤ ~908 micro, reachable only if the operator's own oracle made the leg unhealthy.
- **Track E (insurance / oracle / fronting):** no candidate reaching a prize surface. The oracle is genuinely signer-gated (`requireSigner` + `requireKeyEq` vs stored `oracleAuth`), 1 update/slot, ≤1% per update; the K≥2 bad-debt window is closed at market creation (`k4Move + liqFee = 460 ≤ mmBps 500`). Fronting is new code but **off** on the prize market and same-market/capped/senior-repaid where enabled. The round-2 waterfall loop is dead twice over (full-capital debit before any shortfall; bankrupt legs force-closed in full). Residual designed behavior: one ≤25%-capped draw (≈$5.75 max) per genuinely bankrupt leg, requiring a real price move an attacker cannot cause. Insurance shares are at exact par (totSh = NAV = 23,000,001) with the first-depositor inflation trap closed.

## Observations (not findings)

- **Round-2 narrative discrepancy (Track B):** the README history says round 2 was claimed via cross-margin + hostile-oracle drain; our Track G on-chain forensics attributed the drain to the designed waterfall against the keeper's own zero-capital house leg on the prize market itself, with cross-market capital-pinning as amplifier. Both flow shapes are blocked by the current code, so the round-3 verdict is unaffected — but which flow was actually "the round-2 claim" is a question only the maintainer can settle.
- **DepositCollateral has no owner key-check (Track D):** anyone can deposit their own tokens into any portfolio. Funds move strictly in — donation/griefing only, not extraction.
- **Reward-module traps (Track C):** direct wSOL donations to `targetEscrow` are never credited and are permanently stuck; `burnSink` (burnMode 1) accumulates rather than burns — a true sink by design, no exit path.
- **Fees never refill insurance (Track E):** live `rewardBps = 10,000` routes 100% of trade fees to the reward module.
- **Doc hygiene (Track A):** the CLI `constants.ts` comment carries a stale round-1 core hash prefix (`c6dc8329`) matching neither the trimmed nor padded deployed round-3 ELF; on-chain programdata buffers are over-provisioned (160k/40k vs 86k/20k ELFs), so hash comparisons must specify padded vs trimmed.
- **Upgradeability (Track A):** both programs remain upgradeable by `A3Mu2nQdjJXhJkuUDBbF2BdvgDs5KodNE9XsetXNMrCK` — disclosed in the README, by design; all verdicts above describe the bytes deployed at audit time.

## Claim scope

No prize is claimed by this filing. The three $23 prizes were not reachable by any flow the five tracks could construct from source, deployed bytes, or live state. REE-01 is worth at most the accrued fee pot (~$0.39 at audit time, growing at 2 bps of trade volume) and is contingent on the dormant module's first epoch starting; it is filed as a "break the reward auction" candidate for the maintainer to judge. REE-02 is a build/reproducibility defect, confirmed by a local `lake build`. Confirmatory LiteSVM/svm-runner test proposals for Tracks B, C, and E are written in the respective track files, unrun per audit constraints.

## Notes

- REE-01's report is filed complete except its operational claim-plan section, which is not part of this disclosure.
- In `ree-02-evidence/lake-build-161ed3c.log`, local build-machine paths in the trace line are normalized (`<percolator-lean>`, `<lean-svm>`, `~/.elan`); every error line is verbatim.
- Methodology: read-only research only for round 3 — no transactions sent, nothing signed. Labels: arithmetic results from the local model are **observed**; on-chain plumbing inferred from handler source is marked **inferred** in the reports.
