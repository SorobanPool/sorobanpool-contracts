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

use soroban_sdk::Vec as SorobanVec;
use sp_common::types::Tier;

/// Error code of `create_pool` for the standard terms with these tiers (MOQ taken from `moq`).
fn create_with(c: &Ctx, moq: u32, tiers: &[(u32, i128)]) -> Option<u32> {
    let mut terms = c.terms();
    terms.moq = moq;
    let mut vector = SorobanVec::new(&c.env);
    for &(min_units, unit_price) in tiers {
        vector.push_back(Tier {
            min_units,
            unit_price,
        });
    }
    terms.tiers = vector;
    code!(c.gb.try_create_pool(
        &c.organizer,
        &terms,
        &h(&c.env, 7),
        &0,
        &None,
        &(c.now() + 3 * DAY),
    ))
}

#[test]
fn a_strictly_decreasing_price_and_increasing_units_vector_is_accepted() {
    let c = setup();
    assert_eq!(
        create_with(
            &c,
            100,
            &[(100, USDC), (200, USDC * 9 / 10), (400, USDC * 8 / 10)]
        ),
        None
    );
}

#[test]
fn tier_vectors_that_break_the_ordering_are_rejected_with_bad_terms() {
    let c = setup();
    let bad = Some(group_buy::Error::BadTerms as u32);
    let high = USDC;
    let mid = USDC * 9 / 10;
    let low = USDC * 8 / 10;

    // Units must strictly increase.
    assert_eq!(
        create_with(&c, 100, &[(100, high), (100, mid)]),
        bad,
        "equal units"
    );
    assert_eq!(
        create_with(&c, 100, &[(100, high), (50, mid)]),
        bad,
        "decreasing units"
    );
    assert_eq!(
        create_with(&c, 100, &[(100, high), (300, mid), (200, low)]),
        bad,
        "units out of order later in the vector"
    );
    // Price must strictly decrease.
    assert_eq!(
        create_with(&c, 100, &[(100, high), (200, high)]),
        bad,
        "equal price"
    );
    assert_eq!(
        create_with(&c, 100, &[(100, mid), (200, high)]),
        bad,
        "increasing price"
    );
    assert_eq!(
        create_with(&c, 100, &[(100, high), (200, low), (300, mid)]),
        bad,
        "price rises again later in the vector"
    );
    // Zero values and an empty vector are never valid.
    assert_eq!(
        create_with(&c, 100, &[(100, high), (200, 0)]),
        bad,
        "zero price"
    );
    assert_eq!(create_with(&c, 100, &[(0, high)]), bad, "zero units");
    assert_eq!(create_with(&c, 100, &[]), bad, "no tiers");
}

#[test]
fn the_first_tier_must_start_at_the_moq() {
    let c = setup();
    let bad = Some(group_buy::Error::BadTerms as u32);
    assert_eq!(
        create_with(&c, 100, &[(120, USDC), (200, USDC * 9 / 10)]),
        bad
    );
    assert_eq!(
        create_with(&c, 150, &[(100, USDC), (200, USDC * 9 / 10)]),
        bad
    );
}

#[test]
fn a_pool_at_exactly_moq_is_filled_when_the_deadline_passes() {
    let c = setup();
    let pool = c.pool(0);
    c.gb.commit(&c.trader(), &pool, &60);
    c.gb.commit(&c.trader(), &pool, &40); // 100 units: exactly the MOQ

    c.advance(3 * DAY);
    c.gb.close(&pool);

    let p = c.gb.pool(&pool);
    assert_eq!(p.state, PoolState::Filled);
    assert_ne!(p.state, PoolState::Expired);
    assert_ne!(p.state, PoolState::Failed);
    assert_eq!(p.total_units, 100);
    assert!(p.filled_at > 0);
    // The supplier can accept it and nobody is owed a refund yet.
    c.gb.accept(&c.supplier, &pool, &0);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Accepted);
}

#[test]
fn one_unit_below_moq_expires_and_refunds_instead() {
    let c = setup();
    let pool = c.pool(0);
    let member = c.trader();
    c.gb.commit(&member, &pool, &99);

    c.advance(3 * DAY);
    c.gb.close(&pool);

    assert_eq!(c.gb.pool(&pool).state, PoolState::Expired);
    assert!(c.gb.claim_refund(&member, &pool) > 0);
}
