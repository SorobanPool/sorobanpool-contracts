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

/// Terms whose tiers start at `tiers[0].0` (the MOQ) with the given (min units, price) pairs.
fn create_with_tiers(c: &Ctx, tiers: &[(u32, i128)]) -> Result<u64, Option<u32>> {
    let mut terms = c.terms();
    terms.moq = tiers[0].0;
    let mut vector = SorobanVec::new(&c.env);
    for &(min_units, unit_price) in tiers {
        vector.push_back(Tier {
            min_units,
            unit_price,
        });
    }
    terms.tiers = vector;
    match c.gb.try_create_pool(
        &c.organizer,
        &terms,
        &h(&c.env, 7),
        &0,
        &None,
        &(c.now() + 3 * DAY),
    ) {
        Ok(Ok(id)) => Ok(id),
        other => Err(code!(other)),
    }
}

fn five_tiers() -> [(u32, i128); 5] {
    [
        (100, USDC),
        (150, USDC * 95 / 100),
        (200, USDC * 90 / 100),
        (300, USDC * 85 / 100),
        (400, USDC * 80 / 100),
    ]
}

#[test]
fn a_pool_with_the_maximum_five_tiers_is_accepted_and_prices_every_tier() {
    let c = setup();
    let tiers = five_tiers();
    let pool = create_with_tiers(&c, &tiers).expect("five tiers is the maximum and must be valid");
    assert_eq!(c.gb.pool(&pool).terms.tiers.len(), 5);

    // Walk the pool across every tier boundary: 100, 150, 200, 300, 400 units.
    for (add, expected_total, index) in [
        (100u32, 100u32, 0u32),
        (50, 150, 1),
        (50, 200, 2),
        (100, 300, 3),
        (100, 400, 4),
    ] {
        c.gb.commit(&c.trader(), &pool, &add);
        assert_eq!(c.gb.pool(&pool).total_units, expected_total);
        assert_eq!(c.gb.current_tier(&pool), (index, tiers[index as usize].1));
    }

    // Closing at 400 units settles the whole pool at the last tier's price.
    c.advance(3 * DAY);
    c.gb.close(&pool);
    assert_eq!(c.gb.pool(&pool).final_price, tiers[4].1);
}

#[test]
fn a_sixth_tier_is_rejected() {
    let c = setup();
    let six = [
        (100, USDC),
        (150, USDC * 95 / 100),
        (200, USDC * 90 / 100),
        (250, USDC * 87 / 100),
        (300, USDC * 85 / 100),
        (400, USDC * 80 / 100),
    ];
    assert_eq!(
        create_with_tiers(&c, &six),
        Err(Some(group_buy::Error::BadTerms as u32))
    );
    // Five of them are fine, so the limit is exactly five.
    assert!(create_with_tiers(&c, &six[..5]).is_ok());
}
