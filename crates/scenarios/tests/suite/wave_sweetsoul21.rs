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
fn accept_is_rejected_once_the_acceptance_window_has_passed() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    let window = c.cfg.get_params().accept_window_secs;
    let filled_at = c.gb.pool(&pool).filled_at;

    c.set_time(filled_at + window + 1);
    assert_eq!(
        code!(c.gb.try_accept(&c.supplier, &pool, &0)),
        Some(group_buy::Error::AcceptWindowPassed as u32)
    );
    // Nothing changed: the pool is still waiting for the supplier and can be failed.
    assert_eq!(c.gb.pool(&pool).state, PoolState::Filled);
    c.gb.fail_accept(&pool);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Failed);
}

#[test]
fn reject_by_anyone_but_the_pools_supplier_is_refused() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);

    // Another verified supplier, the organizer and a trader all fail the same way.
    let other_supplier = Address::generate(&c.env);
    c.verify(&other_supplier, Role::Supplier);
    for caller in [&other_supplier, &c.organizer, &c.admin] {
        assert_eq!(
            code!(c.gb.try_reject(caller, &pool, &None)),
            Some(group_buy::Error::NotSupplier as u32)
        );
    }
    assert_eq!(c.gb.pool(&pool).state, PoolState::Filled);

    // The pool's own supplier can still reject.
    c.gb.reject(&c.supplier, &pool, &None);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Failed);
}

#[test]
fn dispatch_before_acceptance_is_rejected() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &pool, &None)),
        Some(group_buy::Error::WrongState as u32)
    );
    assert_eq!(c.gb.pool(&pool).state, PoolState::Filled);
}

#[test]
fn dispatch_twice_is_rejected_and_keeps_the_first_dispatch_time() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);
    let first = c.gb.pool(&pool).dispatched_at;

    c.advance(3600);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.supplier, &pool, &None)),
        Some(group_buy::Error::WrongState as u32)
    );
    let after = c.gb.pool(&pool);
    assert_eq!(after.state, PoolState::Dispatched);
    assert_eq!(after.dispatched_at, first);
}

#[test]
fn only_the_pools_supplier_can_dispatch() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    assert_eq!(
        code!(c.gb.try_dispatch(&c.organizer, &pool, &None)),
        Some(group_buy::Error::NotSupplier as u32)
    );
}

#[test]
fn confirm_delivery_by_a_non_organizer_is_rejected() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);

    for caller in [&c.supplier, &c.admin, &members[0]] {
        assert_eq!(
            code!(c
                .gb
                .try_confirm_delivery(caller, &pool, &420, &h(&c.env, 5))),
            Some(group_buy::Error::NotOrganizer as u32)
        );
    }
    assert_eq!(c.gb.pool(&pool).state, PoolState::Dispatched);

    // The organizer's confirmation goes through.
    c.gb.confirm_delivery(&c.organizer, &pool, &420, &h(&c.env, 5));
    assert_eq!(c.gb.pool(&pool).state, PoolState::Delivered);
}
