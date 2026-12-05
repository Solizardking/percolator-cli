# Round-3 Track A (R3-A) — Deployed-Byte Verification

**Date:** 2026-11-26 ~17:36–17:50 EST (reads at mainnet slots 474,317,514–474,317,764)
**Scope/method:** READ-ONLY. Mainnet `getAccountInfo` via the Helius helper only; no transactions sent/signed/submitted; no PoCs built or run; repo scripts read as text, never executed. ELF analysis = ELF-header parsing + instruction-aligned immediate search + a hand decoder for the sBPF instructions around each marker (host `objdump` cannot disassemble eBPF: "can't disassemble for architecture UNKNOWN").

## Verdict

**The deployed mainnet bytes are consistent with percolator-lean `161ed3c`-era code on every checkable marker.** The round-2 C-1 fix (full zero-fill + `MAGIC_CLOSED` tombstone) is present in the deployed core ELF as executable code, the new-in-`161ed3c` surface (insurance fronting fields, reward fields, market status byte, 400B market / 912B portfolio layouts) is present in both the ELF immediates and the live on-chain accounts, and live conservation holds exactly at read time. **No new prize-reaching finding from the deployed-byte track.** Two non-prize anomalies are recorded below (a stale/mismatched hash claim in the CLI constants comment, and over-provisioned programdata buffers); neither reaches a prize surface.

## 1. Deployed ELFs (evidence: `findings/round3/evidence/`)

Program accounts (owner `BPFLoaderUpgradeab1e11111111111111111111111`, 36B, variant 2) point at:

| Program | Programdata account | Programdata space | Deploy slot | Upgrade authority (option=1) |
|---|---|---|---|---|
| Core `6NeT5VYzF2DAj8RcUJtLfgv21CR8WiehNpABFV1t4M3Q` | `8FtY18vLZHGWsf9bSjpwWRBWvNCgpycm3jv6gucE9xCN` | 160,045 B | 474,298,723 | `A3Mu2nQdjJXhJkuUDBbF2BdvgDs5KodNE9XsetXNMrCK` |
| Reward `D8V9aNXEPjgan1Kz4wjYrW5UJZzJWsGYsVJpa6NPtEMw` | `2QSUfSpQyHvM4f6Myc6hkViYV3inj5RDjFMriZFNR7hP` | 40,045 B | 474,298,743 | `A3Mu2nQdjJXhJkuUDBbF2BdvgDs5KodNE9XsetXNMrCK` |

Programdata header (45B): variant=3, slot as above, authority option byte=1 followed by the authority pubkey — matches the README's stated upgrade authority exactly, for both programs. Both programs remain **upgradeable** (authority not burned) — a standing trust assumption, unchanged from rounds 1–2, not a new finding.

The programdata buffers are **zero-padded past the end of the ELF** (buffer sized 160,000 / 40,000 B; ELF section table ends earlier). Both hash forms are recorded; the "true ELF" form (through the end of the section-header table) is the canonical artifact:

| Artifact | Size | SHA-256 |
|---|---|---|
| Core true ELF (`core.so`) | **86,152 B** | `44d1aa55f6bf8fb12a964ab05462fa88f913b632325c18fae08324f4097b5c5d` |
| Core padded buffer (`core-padded.so`) | 160,000 B | `dea2742e8c8a23251d5c6330ad2aebefe5893c94ca3e7fbc79770ad71a28f045` |
| Reward true ELF (`reward.so`) | **19,776 B** | `03ec4d33fcdfb8e2ef173ba7381317523606c3c93052895c36c2822ab7f48be4` |
| Reward padded buffer (`reward-padded.so`) | 40,000 B | `698fb089b3486d2df2d3cfc618f391d2d18cc825deb8bc88d8ef78fee671e7db` |

ELF structure (both): ELF64 LSB eBPF, stripped, 7 sections; core `.text` @0xb0 size 0x14ba0 (85,472B), section headers @0x14ec8 → end 86,152; reward `.text` @0xb0 size 0x48d8 (18,616B), section headers @0x4b80 → end 19,776. Dynamic symbols are only the standard syscalls (`sol_invoke_signed_c`, `sol_log_64_`, `sol_get_clock_sysvar` in reward; core likewise syscall-only) — no unexpected imports.

**Size vs round 2:** round-2 core ELF was 73,224 B; round-3 core is 86,152 B (**+12,928 B / +17.7%**), consistent with the added surface (fronting, rewards routing, TradeWithMatcher, flip mode) between the round-2 build and `161ed3c`.

## 2. Lean source availability

**Public.** `git ls-remote https://github.com/aeyakovenko/percolator-lean.git HEAD` → `161ed3c76c8698bbca1a8d9042c9e5b2072a80fe` — exactly the manifest commit `161ed3c`. A clone already exists at `~/workspace/percolator-lean-upstream` (HEAD `161ed3c` "fix: close ABI duplicate-stub & HlpVault owner gaps; strip dead code"; history includes `16ed3fc` reward module, `ee69211`, `a611b8a`, `fb67248`). Source is Lean (`Percolator/*.lean`: `Layout.lean`, `Program.lean`, `RewardModule.lean`, …) — the same source the CLI's `src/lean/constants.ts` says it is pinned to. All marker checks below were cross-read against this source.

## 3. Marker verification (ELF file offsets; .text starts at file offset 0xb0, 8-byte instructions, imm = LE i32 at insn+4)

### 3.1 Round-2 C-1 fix — PRESENT in deployed code
- **`MAGIC_CLOSED` 0x44454144 ("DEAD")**: exactly **one** immediate occurrence in each ELF, and in both cases it is a **store**, not a comparison:
  - Core: insn at file **0x8ef0** — `st32 [r6+96] = 0x44454144` (raw `6206600044414544`; imm bytes at 0x8ef4). Source counterpart: `Program.lean:1704 storeU32 data 0 MAGIC_CLOSED` (Layout.lean:42 defines the constant), the single CloseAccount tombstone site.
  - Reward: insn at file **0x11b0** — `st32 [r9+88] = 0x44454144` (raw `6209580044414544`). Source counterpart: `RewardModule.lean:872 storeU32 rData BidOff.magic MAGIC_CLOSED` (ClaimQuote auto-close of the bid receipt), the reward module's single tombstone site.
- **Full zero-fill before the tombstone store** — the call immediately preceding each store is a zero-fill loop call with (value=0, word-count) matching the account being closed:
  - Core @0x8ee8: `call` with r2=0, **r3=114** → 114 u64 words = **912 B = portfolio size**; before it, four `jne imm 0` guards on u64 fields at +176/+184/+192/+200 of the account struct (nonzero-state checks). Matches source: "Zeroes ALL account bytes AND writes permanent MAGIC_CLOSED before draining" (`Program.lean:1671`, `zeroWordsLoop`).
  - Reward @0x11a8: `call` with r2=0, **r3=15** → 15 u64 words = **120 B = bidder-receipt size** (`BIDDER_SIZE 120`). Matches `zeroRewardWords + MAGIC_CLOSED` in `RewardModule.lean:869-872`.
- Account magics present as immediates throughout core .text: `PDEX` ×18 (first @0x61cc), `MKTP` ×17 (first @0x56c), `PFLO` ×16, `INSR` ×4, seed `dvlt` ×7; reward ELF: `REWM` ×2, `EPCH` ×2, `BIDR` ×3, seed `rewm` ×3.

### 3.2 New-in-`161ed3c` surface — PRESENT
Source of truth for offsets: `Layout.lean` (market: `maxFrontBps`@6 u16, `insFronted`@232, `rewardBps`@352, `rewardAccrued`@360, size 400; portfolio size 912) — identical to the CLI client's `MktOff`/`PflOff`.
- **Layout immediates in core .text:** imm 400 (market size) ×17 hits (first insn @0x560, paired with the `MKTP` magic load @0x56c — the CreateMarket length+magic check pattern repeats per handler); imm 912 (portfolio) ×16 (first @0x61f0, paired with `PFLO`); imm 208 (DEX size) ×19; imm 88 (insurance receipt) ×39; imm 232 (`insFronted` offset) ×13 (first @0x1720); imm 360 (`rewardAccrued` offset) ×2 (@0x5028, @0x7d48). imm 352 (`rewardBps`) has 0 direct hits — the offset is also reachable via the adjacent-field arithmetic (rewardRecipient @368 / rewardAccrued @360 are hit), and the live market account (below) carries the field with the expected value, so this is a codegen artifact, not an absence.
- **Live accounts confirm the layouts byte-for-byte:**
  - Market `DgY3EytkRP93usRPCnW65dsp7ZL4UW2CEL9JneJjoqWb`: space **400**, magic `MKTP`, **status byte @4 = 0 (ACTIVE)**, `maxFrontBps`@6 = 0, marketId 1, markPrice 60,536,215,000, tradeFeeBps 2, **insurance@224 = 23,000,001**, **insFronted@232 = 0**, totalInsShares@248 = 23,000,001, oiLong/oiShort = 16,000/16,000, **rewardBps@352 = 10,000 (100% of the 2bps fee)**, **rewardAccrued@360 = 390,076**.
  - DEX `HqEbFccTn82RgLwD6NBLhtGmwX84XfYcgrqBEVnaTUFB`: space **208**, magic `PDEX`; nextMarketId 9, nextPortfolioId 18, createFee 0.
  - Prize portfolios: vault portfolio `DdJ7fuDLLcnvsMMBaiz2bFH2okkPATkwj45wuX39n88b` space **912**, `PFLO`, capital@88 = **23,000,000** ($23, 0 legs); user long `8zJmB4Qc5HThhDp884iGrP2zymBhVU2vJ2vAPankLXzg` space **912**, capital 22,963,479, 1 leg: active, side=1 (LONG), marketId 1, rawBasis 3,000 (= 0.003 BTC at POS_SCALE 1e6 — matches the README's Prize-3 description).
  - Reward cfg `71fBkQmB8LGnX8ReU34obcpftcy9FonqWMPpaZnqGBkh`: space **400**, magic `REWM`, owned by the reward program; activeEpochId 0, totalTargetBurned 0; reward quote vault balance 0 (nothing settled yet).
- **Conservation at read time (DEX totals):** vaultBalance@160 = 175,435,045; C 152,041,265 + I 23,000,001 + R 3,703 + S 0 + totalRewards 390,076 = **175,435,045 — exact**. No conservation break in the deployed state.

## 4. Anomalies

1. **CLI constants comment hash does not match the deployed core ELF.** `src/lean/constants.ts` (in `percolator-cli-upstream`) states the mainnet programs are "Byte-identical to the devnet-validated 35cd13c build (core c6dc8329, matcher 9d79d159, adapter 4a49d558)". The deployed round-3 core ELF sha256 begins `44d1aa55…` (true ELF) or `dea2742e…` (padded buffer) — neither matches `c6dc8329…` under either hashing. The comment appears stale (it predates the round-3 re-pin in the same file, which correctly names `161ed3c` and the round-3 ids). **Rating: (a) does not reach a prize surface — documentation/comment only, no on-chain effect; (b) new in round 3 (the comment's build claim vs the fresh round-3 deployment).** Recommendation: maintainer should update or drop the parenthetical hashes; auditors should trust the programdata reads above, not the comment. (Devnet byte-identity itself was not re-checked — the provided RPC helper is mainnet-only.)
2. **Over-provisioned programdata buffers.** Core buffer 160,000 B vs 86,152 B ELF (73,848 B trailing zeros); reward 40,000 B vs 19,776 B. This is the standard "deploy with headroom" pattern and has no prize impact, but any future hash comparison must specify padded-vs-trimmed or it will mismatch (see anomaly 1). **(a) No prize surface. (b) New as a round-3 measurement; pattern itself is conventional.**
3. **Programs remain upgradeable** by `A3Mu2nQdjJXhJkuUDBbF2BdvgDs5KodNE9XsetXNMrCK` (both, deployed 20 slots apart in one session). Disclosed in the README; unchanged trust model from rounds 1–2. **(a) No (disclosed, by design). (b) Not new.**
4. **Observations for other tracks (not findings):** DEX shows nextMarketId 9 / nextPortfolioId 18 although the bounty describes one prize market — other markets/portfolios exist on the same DEX and are part of its totals (C = $152.04 across all of them). Market `rewardAccrued` = 390,076 e6 has accrued while the reward module's quote vault still holds 0 and no epoch has run — the accrual→ClaimReward→epoch path is live surface for the reward track.

## 5. Candidate findings from this track

**None.** Every deployed-byte claim in the round-3 manifest/README that this track could test (program ids, upgrade authority, 161ed3c layouts, C-1 tombstone + zero-fill, fronting/reward fields, prize account sizes and balances, conservation identity) **verified true against live mainnet state and the deployed ELFs**. The only discrepancies are the stale hash comment (anomaly 1, documentation-only) and buffer padding (anomaly 2, conventional).

## Evidence index
- `findings/round3/evidence/core.so`, `reward.so` — true ELFs (trimmed at section-table end)
- `findings/round3/evidence/core-padded.so`, `reward-padded.so`, `*-programdata.raw` — full on-chain buffers + raw programdata accounts
- `findings/round3/evidence/*-programdata.json` — programdata address, deploy slot, upgrade authority, hashes
- `findings/round3/evidence/SHA256SUMS.txt` — all four hashes
- Sources read (not executed): `~/workspace/percolator-cli-upstream/{README.md, lean-mainnet-r3.json, src/lean/constants.ts}`, `~/workspace/percolator-lean-upstream/Percolator/{Layout.lean, Program.lean, RewardModule.lean}` @ `161ed3c76c8698bbca1a8d9042c9e5b2072a80fe`
