# REE-02 — Pinned round-3 commit does not compile: `Percolator.RewardModule` references an undefined identifier and an unimported one; the "formally verified" reward module has no building public source

**Round:** 3
**Status:** Confirmed locally (`lake build` fails at the pinned commit).
**Confidence:** HIGH that the published source does not build. INFERRED that the on-chain reward module therefore cannot be reproduced/verified from published source (requires an on-chain ELF diff to fully prove).

## 1. Summary
At the round-3 pinned commit `161ed3c`, `Percolator/RewardModule.lean` — the flagship permissionless buy-and-burn module and the central round-3 attack surface — **does not compile**. It calls two symbols that are not in scope:

- `checkTokenOr2022Prog` (line 470) — **defined nowhere** in the entire repo tree (`percolator-lean` + `lean-svm`). Only the call site exists.
- `checkTokenProg` (lines 468, 580, 856) — defined only in `Percolator/Program.lean:46`, which `RewardModule.lean` **does not import** (it imports only `LeanSVM` and `Percolator.Layout`).

Because the library root `Percolator.lean` imports `Percolator.RewardModule`, the default `lake build` target **fails**, so none of the repo's advertised proofs ("87 + 5 + 8 theorems, 0 sorry, 0 axioms, kernel-checked") can actually be reproduced by `lake build` at the pinned commit.

This defect has existed since the reward module was introduced today (`16ed3fc`) and persists through every round-3 commit up to `161ed3c`, so the deployed reward module (`D8V9aNXE…`, declared built from `161ed3c` by CLI commit `fa83fc9`) must have been built from a **local tree that differs from all published commits** — i.e. the on-chain program is not reproducible from GitHub, and its formal-verification claims are unverifiable by any third party.

## 2. Category
Supply chain / build reproducibility / unverifiable formal-verification claim.

## 3. Affected component
- Repo `github.com/aeyakovenko/percolator-lean`, commit `161ed3c76c8698bbca1a8d9042c9e5b2072a80fe`.
- `Percolator/RewardModule.lean:468,470,580,856`; imports at lines 35-36.
- Library root `Percolator.lean` (imports `Percolator.RewardModule`).

## 4. Impact
- `lake build` (the documented verification step, `scripts/build-and-test.sh` step 1) fails; the kernel never checks the proof set at the pinned commit.
- The reward module `.so` cannot be produced via the documented `lean-svm build` step, so the published, "formally verified" buy-and-burn module cannot be compiled, tested, or audited as shipped.
- The on-chain reward program cannot be reproduced from the pinned public source, so bidders/integrators cannot verify the deployed bytecode matches the proven source. For a bounty whose premise is "formally verified magic sauce," the premise is unmet for the headline round-3 component.

## 5. Evidence (local)
- `ree-02-evidence/lake-build-161ed3c.log` — full `lake build` run; terminates with:
  ```
  error: Percolator/RewardModule.lean:468:2: Unknown identifier `checkTokenProg`
  error: Percolator/RewardModule.lean:470:4: Unknown identifier `checkTokenOr2022Prog`
  error: Percolator/RewardModule.lean:580:2: Unknown identifier `checkTokenProg`
  error: Percolator/RewardModule.lean:856:2: Unknown identifier `checkTokenProg`
  ...
  - Percolator.RewardModule
  error: build failed
  ```
  (Everything else — Program, Matcher, OracleAdapter, HlpVault, Proofs, TraceProofs — builds; only RewardModule fails.)
- `ree-02-evidence/grep-undefined-identifiers.txt` — `checkTokenOr2022Prog` has zero definitions repo-wide; `checkTokenProg` is defined only in `Program.lean`, which RewardModule does not import; RewardModule's import list.

Reproduce:
```
cd <percolator-lean @ 161ed3c>
lake build        # fails on Percolator.RewardModule
```

## 6. Suggested fix
- Add `import Percolator.Program` to `RewardModule.lean` (brings `checkTokenProg` into scope), and **define** `checkTokenOr2022Prog` (accept either the SPL Token or Token-2022 program id) — it is referenced but never implemented.
- Add a CI gate that runs `lake build` on a clean checkout so a non-compiling commit cannot be tagged/deployed.
- Publish the exact commit the on-chain reward module was built from, with a reproducible-build hash, so bidders can verify deployed bytecode.

## 7. PoC gap
Full proof of "deployed ≠ published" needs an on-chain ELF dump of the reward program (`D8V9aNXE…`) compared against a build — but no build is possible from the pinned source, which itself is the finding. The compile failure is directly reproducible offline with `lake build`.

## 8. Note / relationship to REE-01
This defect is why REE-01 (the reward-auction drain) is confirmed via a bit-exact arithmetic model rather than a compiled LiteSVM end-to-end run: the pinned source cannot be compiled to a `reward_module.so` without first applying the fix in §6.
