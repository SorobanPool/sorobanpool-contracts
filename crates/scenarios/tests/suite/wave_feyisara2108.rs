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
fn dispatch_is_rejected_from_every_state_that_is_not_accepted() {
    let c = setup();

    // Open: nothing to dispatch yet.
    let open_pool = c.pool(0);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &open_pool, &None)),
        Some(group_buy::Error::WrongState as u32)
    );

    // Failed: the supplier rejected the pool.
    let rejected = c.pool(0);
    c.fill_standard(rejected);
    c.gb.reject(&c.supplier, &rejected, &None);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &rejected, &None)),
        Some(group_buy::Error::WrongState as u32)
    );

    // Delivered: the pool is past dispatch.
    let delivered = c.pool(0);
    c.fill_standard(delivered);
    c.deliver(delivered, 420);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &delivered, &None)),
        Some(group_buy::Error::WrongState as u32)
    );
    assert_eq!(c.gb.pool(&delivered).state, PoolState::Delivered);
}

#[test]
fn a_second_dispatch_with_a_different_waybill_changes_nothing() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &Some(h(&c.env, 1)));
    let before = c.gb.pool(&pool);

    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &pool, &Some(h(&c.env, 2)))),
        Some(group_buy::Error::WrongState as u32)
    );
    assert_eq!(c.gb.pool(&pool), before);
}
