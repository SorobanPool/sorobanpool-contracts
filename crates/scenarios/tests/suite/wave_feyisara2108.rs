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

/// A dispatched standard pool whose organizer-confirmation deadline has passed.
fn past_confirm_deadline() -> (Ctx, u64, [Address; 4]) {
    let c = setup();
    let pool = c.pool(0);
    let t = c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);
    c.set_time(c.gb.confirm_deadline(&pool) + 1);
    (c, pool, t)
}

#[test]
fn a_member_cannot_confirm_delivery_twice() {
    let (c, pool, t) = past_confirm_deadline();

    // 60 of 420 units is below the 50% needed to deliver the pool.
    c.gb.member_confirm_delivery(&t[0], &pool);
    assert_eq!(c.gb.pool(&pool).confirm_units, 60);

    assert_eq!(
        code!(c.gb.try_member_confirm_delivery(&t[0], &pool)),
        Some(group_buy::Error::AlreadyConfirmed as u32)
    );
    // The repeat did not add the member's weight again.
    let after = c.gb.pool(&pool);
    assert_eq!(after.confirm_units, 60);
    assert_eq!(after.state, PoolState::Dispatched);
}

#[test]
fn non_members_and_withdrawn_members_cannot_confirm_delivery() {
    let c = setup();
    let pool = c.pool(0);
    let a = c.trader();
    let b = c.trader();
    let withdrawn = c.trader();
    c.gb.commit(&a, &pool, &100);
    c.gb.commit(&b, &pool, &100);
    c.gb.commit(&withdrawn, &pool, &10);
    // Leaving does not lower the price tier, so the withdrawal is allowed.
    c.gb.withdraw_commitment(&withdrawn, &pool);

    c.advance(3 * DAY);
    c.gb.close(&pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);
    c.set_time(c.gb.confirm_deadline(&pool) + 1);

    let stranger = c.trader();
    for caller in [&stranger, &withdrawn] {
        assert_eq!(
            code!(c.gb.try_member_confirm_delivery(caller, &pool)),
            Some(group_buy::Error::NotCommitted as u32)
        );
    }
    assert_eq!(c.gb.pool(&pool).confirm_units, 0);

    // A real member still can.
    c.gb.member_confirm_delivery(&a, &pool);
    assert_eq!(c.gb.pool(&pool).confirm_units, 100);
}

#[test]
fn settle_is_rejected_on_a_failed_pool_after_every_refund_was_paid() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.reject(&c.supplier, &pool, &None);
    c.gb.push_refunds(&pool, &50);
    c.gb.sweep_dust(&pool);

    assert_eq!(c.gb.pool(&pool).state, PoolState::Failed);
    assert_eq!(c.bal(&c.gb.address), 0);
    for m in &members {
        assert_eq!(c.gb.refundable_of(&pool, m), 0);
    }
    assert_eq!(
        code!(c.gb.try_settle(&pool)),
        Some(group_buy::Error::WrongState as u32)
    );
    // Nothing moved.
    assert_eq!(c.bal(&c.gb.address), 0);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Failed);
}

#[test]
fn settle_is_rejected_on_an_expired_pool_that_refunded_everyone() {
    let c = setup();
    let pool = c.pool(0);
    c.gb.commit(&c.trader(), &pool, &50); // below the MOQ of 100
    c.advance(3 * DAY);
    c.gb.close(&pool);
    c.gb.push_refunds(&pool, &50);

    assert_eq!(c.gb.pool(&pool).state, PoolState::Expired);
    assert_eq!(
        code!(c.gb.try_settle(&pool)),
        Some(group_buy::Error::WrongState as u32)
    );
}
