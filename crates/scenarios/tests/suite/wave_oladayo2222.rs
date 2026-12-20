#![allow(unused_imports)]
use scenarios::*;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::Address;
use sp_common::types::{PoolState, Role};

/// Contract error code of a failed `try_*` call.
#[allow(unused_macros)]
macro_rules! code {
    ($call:expr) => {
        $call.err().and_then(|r| r.ok()).map(|e| e.get_code())
    };
}

#[test]
fn quote_commit_matches_what_commit_charges_across_tiers() {
    let c = setup();
    let pool = c.pool(0);
    // 60 + 60 + 100 + 100 + 100 crosses the 100, 200 and 400 unit tiers.
    for units in [60u32, 60, 100, 100, 100] {
        let member = c.trader();
        let quote = c.gb.quote_commit(&pool, &units);
        let balance_before = c.bal(&member);
        let escrow_before = c.gb.pool(&pool).escrow_balance;

        let charged = c.gb.commit(&member, &pool, &units);

        assert_eq!(charged, quote, "quote for {units} units");
        assert_eq!(balance_before - c.bal(&member), quote);
        assert_eq!(c.gb.pool(&pool).escrow_balance - escrow_before, quote);
    }
}

#[test]
fn quote_commit_matches_what_increase_charges() {
    let c = setup();
    let pool = c.pool(0);
    let member = c.trader();
    c.gb.commit(&member, &pool, &50);
    c.gb.commit(&c.trader(), &pool, &60);

    let quote = c.gb.quote_commit(&pool, &40);
    assert_eq!(c.gb.increase(&member, &pool, &40), quote);
}

#[test]
fn current_tier_changes_exactly_at_each_threshold() {
    let c = setup();
    let pool = c.pool(0);
    let tier = |expected_index: u32, expected_price: i128, total: u32| {
        assert_eq!(c.gb.pool(&pool).total_units, total);
        assert_eq!(
            c.gb.current_tier(&pool),
            (expected_index, expected_price),
            "tier at {total} units"
        );
    };

    tier(0, USDC, 0);
    // (units to add, expected total, tier index, unit price): thresholds are 100, 200 and 400.
    let steps: [(u32, u32, u32, i128); 6] = [
        (99, 99, 0, USDC),
        (1, 100, 0, USDC),
        (99, 199, 0, USDC),
        (1, 200, 1, USDC * 9 / 10),
        (199, 399, 1, USDC * 9 / 10),
        (1, 400, 2, USDC * 8 / 10),
    ];
    for (add, total, index, price) in steps {
        c.gb.commit(&c.trader(), &pool, &add);
        tier(index, price, total);
    }
}

#[test]
fn commit_with_zero_units_is_rejected_and_charges_nothing() {
    let c = setup();
    let pool = c.pool(0);
    let member = c.trader();
    let before = c.bal(&member);

    assert_eq!(
        code!(c.gb.try_commit(&member, &pool, &0)),
        Some(group_buy::Error::ZeroUnits as u32)
    );
    assert_eq!(c.bal(&member), before);
    assert_eq!(c.gb.pool(&pool).total_units, 0);
    assert!(c.gb.commitment(&pool, &member).is_none());
}

#[test]
fn increase_with_zero_extra_units_is_rejected_for_a_committed_member() {
    let c = setup();
    let pool = c.pool(0);
    let member = c.trader();
    c.gb.commit(&member, &pool, &10);

    assert_eq!(
        code!(c.gb.try_increase(&member, &pool, &0)),
        Some(group_buy::Error::ZeroUnits as u32)
    );
    assert_eq!(c.gb.commitment(&pool, &member).unwrap().units, 10);
}

#[test]
fn push_refunds_pays_unclaimed_members_and_skips_claimed_ones() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.reject(&c.supplier, &pool, &None);

    // Members 0 and 2 claim for themselves before the keeper runs.
    c.gb.claim_refund(&members[0], &pool);
    c.gb.claim_refund(&members[2], &pool);
    let claimed_balances = [c.bal(&members[0]), c.bal(&members[2])];
    let unclaimed_before = [c.bal(&members[1]), c.bal(&members[3])];
    let due_1 = c.gb.refundable_of(&pool, &members[1]);
    let due_3 = c.gb.refundable_of(&pool, &members[3]);

    // One page covers all four members: two claimed, two not.
    assert_eq!(c.gb.push_refunds(&pool, &4), 4);

    assert_eq!(c.bal(&members[0]), claimed_balances[0]);
    assert_eq!(c.bal(&members[2]), claimed_balances[1]);
    assert_eq!(c.bal(&members[1]), unclaimed_before[0] + due_1);
    assert_eq!(c.bal(&members[3]), unclaimed_before[1] + due_3);
    assert_eq!(c.gb.refunds_pending(&pool), (0, 0));
    assert_eq!(c.bal(&c.gb.address), 0);
}

#[test]
fn a_page_that_ends_inside_the_claimed_members_leaves_the_rest_for_the_next_page() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.reject(&c.supplier, &pool, &None);
    c.gb.claim_refund(&members[0], &pool);

    // First page: member 0 (claimed) and member 1 (unclaimed).
    assert_eq!(c.gb.push_refunds(&pool, &2), 2);
    assert_eq!(c.gb.refundable_of(&pool, &members[1]), 0);
    assert!(c.gb.refundable_of(&pool, &members[2]) > 0);

    // Second page finishes the rest and the cursor never revisits anyone.
    assert_eq!(c.gb.push_refunds(&pool, &10), 2);
    assert_eq!(c.gb.push_refunds(&pool, &10), 0);
    assert_eq!(c.bal(&c.gb.address), 0);
}
