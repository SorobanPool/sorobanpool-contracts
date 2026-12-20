#![allow(unused_imports)]
use scenarios::*;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::Address;
use sp_common::types::PoolState;

/// Contract error code of a failed `try_*` call.
#[allow(unused_macros)]
macro_rules! code {
    ($call:expr) => {
        $call.err().and_then(|r| r.ok()).map(|e| e.get_code())
    };
}

/// A pool at MOQ that only its organizer may close early (#263).
fn pool_at_moq(c: &Ctx) -> u64 {
    let pool = c.pool(0);
    c.gb.commit(&c.trader(), &pool, &60);
    c.gb.commit(&c.trader(), &pool, &60);
    pool
}

#[test]
fn close_early_by_a_stranger_is_rejected_and_leaves_the_pool_open() {
    let c = setup();
    let pool = pool_at_moq(&c);
    let stranger = c.trader();

    assert_eq!(
        code!(c.gb.try_close_early(&stranger, &pool)),
        Some(group_buy::Error::NotOrganizer as u32)
    );
    assert_eq!(c.gb.pool(&pool).state, PoolState::Open);

    // The organizer can still close it.
    c.gb.close_early(&c.organizer, &pool);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Filled);
}
