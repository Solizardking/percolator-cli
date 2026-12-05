//! Faithful bit-exact model of the on-chain u64 arithmetic in
//! aeyakovenko/percolator-lean `Percolator/RewardModule.lean` @ commit 161ed3c
//! and `lean-svm/LeanSVM/Math.lean` @ commit 0bd9670.
//!
//! Every function below mirrors the EXACT Lean source. Citations are the Lean
//! line numbers at the pinned commits. All intermediate products use u128 to
//! match `mulDiv64`'s "full 128-bit intermediate precision" (Math.lean:65-78),
//! which is what the compiled sBPF does; the *result* is a u64, as on-chain.

pub const POS_SCALE: u64 = 1_000_000; // Layout.lean:15
pub const MAX_RATE_E6: u64 = 1_000_000_000_000; // RewardModule.lean:50
pub const MIN_EPOCH_SLOTS: u64 = 32; // RewardModule.lean:51

/// `mulDiv64 a b denom = floor(a*b/denom)` — Math.lean:69-78 (exact 128-bit).
pub fn mul_div64(a: u64, b: u64, denom: u64) -> u64 {
    assert!(denom != 0, "arithmeticOverflow: denom==0");
    if a == 0 || b == 0 {
        return 0;
    }
    let prod = (a as u128) * (b as u128);
    let q = prod / (denom as u128);
    assert!(q <= u64::MAX as u128, "arithmeticOverflow: quotient > u64");
    q as u64
}

/// `mulDiv64Ceil a b denom = ceil(a*b/denom)` — Math.lean:80-93.
pub fn mul_div64_ceil(a: u64, b: u64, denom: u64) -> u64 {
    assert!(denom != 0, "arithmeticOverflow: denom==0");
    if a == 0 || b == 0 {
        return 0;
    }
    let prod = (a as u128) * (b as u128);
    let q = prod / (denom as u128);
    let r = prod % (denom as u128);
    let q = if r == 0 { q } else { q + 1 };
    assert!(q <= u64::MAX as u128, "arithmeticOverflow: quotient > u64");
    q as u64
}

/// `nextReserveRateU64 prevRate Q B Bvirt` — RewardModule.lean:400-411.
/// (B = totalBids this epoch, Bvirt = epoch.virtBids, Q = quotePot.)
pub fn next_reserve_rate(prev_rate: u64, q: u64, b: u64, b_virt: u64) -> u64 {
    if b >= b_virt && b > 0 && q > 0 {
        if q != 0 && b / q >= 4_000_000 {
            return MAX_RATE_E6;
        }
        let cleared_rate = mul_div64(b, POS_SCALE, q); // floor(B*1e6/Q)
        let r4 = cleared_rate >> 2; // /4
        if r4 < 1 {
            1
        } else if r4 > MAX_RATE_E6 {
            MAX_RATE_E6
        } else {
            r4
        }
    } else {
        let half = prev_rate >> 1;
        if half < 1 {
            1
        } else {
            half
        }
    }
}

/// Immutable per-epoch state the contract writes in `handleStartEpoch`
/// (RewardModule.lean:605-629) and reads back in settle/claim.
#[derive(Clone, Debug)]
pub struct Epoch {
    pub quote_pot: u64, // Q_e  (EpochOff.quotePot)
    pub virt_bids: u64, // B_virt (EpochOff.virtBids, locked at StartEpoch)
    pub total_bids: u64, // B_e (EpochOff.totalBids, accrues in SubmitBid)
    pub quote_paid: u64, // set in SettleEpoch
    pub settled: bool,
}

/// Minimal `RewardCfg` conservation buckets (RewOff.*).
#[derive(Clone, Debug)]
pub struct Cfg {
    pub reserve_rate_e6: u64, // RewOff.reserveRateE6
    pub rollover_quote: u64, // RewOff.rolloverQuote
    pub active_quote: u64, // RewOff.activeQuote
    pub pending_claims: u64, // RewOff.pendingClaims
    pub min_batch_quote: u64,
}

/// `handleStartEpoch` (RewardModule.lean:552-629), given `pulled` newly-accrued
/// quote fees from the core via ClaimReward. Returns the opened Epoch.
pub fn start_epoch(cfg: &mut Cfg, pulled: u64) -> Epoch {
    assert_eq!(cfg.active_quote, 0, "epochActive"); // line 574
    let total_pot = cfg.rollover_quote + pulled; // line 601
    assert!(total_pot >= cfg.min_batch_quote, "belowMinBatch"); // line 603
    let virt_bids = mul_div64_ceil(total_pot, cfg.reserve_rate_e6, POS_SCALE); // line 606
    cfg.active_quote = total_pot; // line 627
    cfg.rollover_quote = 0; // line 628
    Epoch {
        quote_pot: total_pot,
        virt_bids,
        total_bids: 0,
        quote_paid: 0,
        settled: false,
    }
}

/// `handleSubmitBid` credit (RewardModule.lean:699-714) — `received` = exact
/// target-token delta escrowed (here: the raw amount, no transfer fee).
pub fn submit_bid(ep: &mut Epoch, received: u64) {
    assert!(received > 0);
    ep.total_bids = ep.total_bids.checked_add(received).expect("overflow");
    // overflow guard: totalBids + virtBids must fit u64 (line 710)
    ep.total_bids.checked_add(ep.virt_bids).expect("overflow");
}

/// `handleSettleEpoch` (RewardModule.lean:730-799). Returns `total_bids` burned.
pub fn settle_epoch(cfg: &mut Cfg, ep: &mut Epoch) -> u64 {
    assert!(!ep.settled);
    let mut quote_paid = 0u64;
    if ep.total_bids > 0 {
        let denom = ep.total_bids + ep.virt_bids; // line 768
        quote_paid = mul_div64(ep.quote_pot, ep.total_bids, denom); // line 769
        // burn ALL total_bids target tokens (line 772/779)
    }
    let rollover = ep.quote_pot - quote_paid; // line 782
    let next_rate = next_reserve_rate(cfg.reserve_rate_e6, ep.quote_pot, ep.total_bids, ep.virt_bids); // line 784
    ep.settled = true;
    ep.quote_paid = quote_paid;
    cfg.active_quote = 0; // line 789
    cfg.rollover_quote += rollover; // line 790
    cfg.pending_claims += quote_paid; // line 791
    cfg.reserve_rate_e6 = next_rate; // line 798
    ep.total_bids
}

/// `handleClaimQuote` payout (RewardModule.lean:858-887) for a bidder of `bid_amt`.
pub fn claim_quote(cfg: &mut Cfg, ep: &Epoch, bid_amt: u64) -> u64 {
    assert!(ep.settled, "epochNotEnded");
    let mut payout = 0u64;
    if bid_amt > 0 && ep.total_bids > 0 {
        let denom = ep.total_bids + ep.virt_bids; // line 866
        payout = mul_div64(ep.quote_pot, bid_amt, denom); // line 867
    }
    if payout > 0 {
        cfg.pending_claims = cfg.pending_claims.checked_sub(payout).expect("pendingClaims underflow");
    }
    payout
}

#[cfg(test)]
mod tests {
    use super::*;

    // Conservative mainnet-ish valuation to express the *economic safety* property
    // ("a dust bidder cannot steal the quote pot", RewardModule.lean:234-245 THEOREM 4).
    // quote = USDC (6 dp): 1 atom = $1e-6.  target = wSOL (9 dp): 1 atom(lamport) = SOL/1e9.
    // SOL ~= $230 -> 1 lamport ~= $2.3e-7 = 0.23 USDC-atoms. Use 0.23 (as a ratio 23/100).
    fn wsol_lamports_to_usdc_atoms(lamports: u64) -> u128 {
        // value in USDC atoms = lamports * 0.23  (floor)
        (lamports as u128) * 23 / 100
    }

    // The "fair" reserveRate that would make Bvirt lamports worth ~ the pot:
    // reserveRate/1e6 = lamports_per_usdc_atom = 1/0.23 ~= 4.35 -> ~4_350_000.
    const FAIR_RATE_E6: u64 = 4_350_000;

    #[test]
    fn empty_epochs_deflate_reserve_rate_to_one() {
        // Start at a *fair* initial rate and show permissionless empty epochs
        // (StartEpoch + SettleEpoch, zero bids) halve reserveRate down to 1.
        let pot = 23_000_000u64; // 23 USDC prize pot
        let mut cfg = Cfg {
            reserve_rate_e6: FAIR_RATE_E6,
            rollover_quote: pot, // pot sitting as rollover (or freshly pulled)
            active_quote: 0,
            pending_claims: 0,
            min_batch_quote: 1_000_000,
        };
        let mut epochs = 0;
        while cfg.reserve_rate_e6 > 1 {
            let mut ep = start_epoch(&mut cfg, 0); // no new fees; pot rolls forward
            // no SubmitBid at all
            settle_epoch(&mut cfg, &mut ep);
            // whole pot must roll over untouched when there are no bids
            assert_eq!(cfg.rollover_quote, pot, "pot must fully roll over on empty epoch");
            epochs += 1;
            assert!(epochs < 100, "should converge quickly");
        }
        println!("reserveRate hit 1 after {} permissionless empty epochs", epochs);
        assert_eq!(cfg.reserve_rate_e6, 1);
        // ~log2(4_350_000) ~= 22 epochs
        assert!(epochs <= 23 && epochs >= 20, "epochs to drain rate = {}", epochs);
    }

    #[test]
    fn dust_bidder_drains_pot_after_deflation() {
        let pot = 23_000_000u64; // 23 USDC
        let mut cfg = Cfg {
            reserve_rate_e6: FAIR_RATE_E6,
            rollover_quote: pot,
            active_quote: 0,
            pending_claims: 0,
            min_batch_quote: 1_000_000,
        };
        // Phase 1: deflate rate to 1 via empty epochs (all permissionless).
        while cfg.reserve_rate_e6 > 1 {
            let mut ep = start_epoch(&mut cfg, 0);
            settle_epoch(&mut cfg, &mut ep);
        }
        assert_eq!(cfg.reserve_rate_e6, 1);

        // Phase 2: open the drain epoch. Bvirt = ceil(pot * 1 / 1e6) = 23 lamports.
        let mut ep = start_epoch(&mut cfg, 0);
        assert_eq!(ep.virt_bids, 23, "Bvirt collapsed to dust: {}", ep.virt_bids);

        // Attacker submits a dust wSOL bid of 2300 lamports (= 0.0000023 SOL).
        let dust_lamports = 2300u64;
        submit_bid(&mut ep, dust_lamports);
        settle_epoch(&mut cfg, &mut ep);

        let payout = claim_quote(&mut cfg, &ep, dust_lamports);

        // Economic safety property that the module CLAIMS to guarantee:
        // quote received must not exceed the market value of target burned.
        let burned_value_usdc_atoms = wsol_lamports_to_usdc_atoms(dust_lamports);
        println!(
            "pot={} USDC-atoms | burned={} lamports (~{} USDC-atoms value) | payout={} USDC-atoms",
            pot, dust_lamports, burned_value_usdc_atoms, payout
        );
        println!(
            "attacker extracted {}% of the pot for ~${:.6} of wSOL",
            (payout as u128) * 100 / (pot as u128),
            (burned_value_usdc_atoms as f64) / 1e6
        );

        // VIOLATION 1: dust bidder captured a large share of the pot.
        assert!(
            payout as u128 > (pot as u128) / 2,
            "expected >50% pot capture, got {}",
            payout
        );
        // VIOLATION 2: quote received vastly exceeds value of target burned
        // (THEOREM 4's "1-atom bidder cannot steal pot" is vacuous once Bvirt is deflated).
        assert!(
            (payout as u128) > burned_value_usdc_atoms * 1000,
            "payout {} should dwarf burned value {}",
            payout,
            burned_value_usdc_atoms
        );
    }

    #[test]
    fn conservation_guard_blocks_last_claimer_is_not_a_fix() {
        // Even the per-epoch solvency guard (pendingClaims) does not stop the drain:
        // a single bidder's payout alone is the whole quotePaid, so the guard is slack.
        let pot = 23_000_000u64;
        let mut cfg = Cfg {
            reserve_rate_e6: 1,
            rollover_quote: pot,
            active_quote: 0,
            pending_claims: 0,
            min_batch_quote: 1_000_000,
        };
        let mut ep = start_epoch(&mut cfg, 0);
        submit_bid(&mut ep, 1_000_000); // 1e6 lamports = 0.001 SOL (~$0.23)
        let burned = settle_epoch(&mut cfg, &mut ep);
        assert_eq!(burned, 1_000_000);
        let payout = claim_quote(&mut cfg, &ep, 1_000_000);
        // ~0.001 SOL (~$0.23) extracts essentially the whole 23 USDC pot.
        assert!(payout as u128 >= (pot as u128) * 99 / 100, "payout={}", payout);
        assert_eq!(cfg.pending_claims, 0, "guard satisfied, drain fully claimed");
    }
}
