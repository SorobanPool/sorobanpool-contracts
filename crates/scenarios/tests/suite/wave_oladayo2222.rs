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
