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
fn confirm_pickup_is_rejected_in_every_state_before_delivery() {
    let c = setup();

    let open_pool = c.pool(0);
    let early = c.trader();
    c.gb.commit(&early, &open_pool, &10);
    assert_eq!(
        code!(c.gb.try_confirm_pickup(&early, &open_pool)),
        Some(group_buy::Error::WrongState as u32)
    );

    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    let wrong_state = Some(group_buy::Error::WrongState as u32);
    // Filled
    assert_eq!(
        code!(c.gb.try_confirm_pickup(&members[0], &pool)),
        wrong_state
    );
    // Accepted
    c.gb.accept(&c.supplier, &pool, &0);
    assert_eq!(
        code!(c.gb.try_confirm_pickup(&members[0], &pool)),
        wrong_state
    );
    // Dispatched
    c.gb.dispatch(&c.supplier, &pool, &None);
    assert_eq!(
        code!(c.gb.try_confirm_pickup(&members[0], &pool)),
        wrong_state
    );
    assert_eq!(c.gb.pool(&pool).picked_units, 0);

    // Once the organizer confirms delivery, the same call works.
    c.gb.confirm_delivery(&c.organizer, &pool, &420, &h(&c.env, 5));
    c.gb.confirm_pickup(&members[0], &pool);
    assert_eq!(c.gb.pool(&pool).picked_units, 60);
}

#[test]
fn settle_waits_for_the_dispute_window_to_close() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.deliver(pool, 420);
    let too_early = Some(group_buy::Error::SettleTooEarly as u32);

    assert_eq!(code!(c.gb.try_settle(&pool)), too_early);

    let deadline = c.gb.dispute_deadline(&pool);
    c.set_time(deadline - 1);
    assert_eq!(code!(c.gb.try_settle(&pool)), too_early);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Delivered);

    // At the deadline the window is over and anyone can settle.
    c.set_time(deadline);
    c.gb.settle(&pool);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Settled);
}

#[test]
fn claim_refund_is_rejected_while_the_pool_is_not_final() {
    let c = setup();
    let not_final = Some(group_buy::Error::NotFinal as u32);

    // Open
    let open_pool = c.pool(0);
    let m = c.trader();
    c.gb.commit(&m, &open_pool, &10);
    assert_eq!(code!(c.gb.try_claim_refund(&m, &open_pool)), not_final);

    // Delivered in full but not settled yet.
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 420);
    assert_eq!(code!(c.gb.try_claim_refund(&members[0], &pool)), not_final);
}

#[test]
fn claim_refund_waits_for_shortfall_allocation_and_settlement() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 400); // 20 units short
    let not_final = Some(group_buy::Error::NotFinal as u32);

    // Allocation has not run and the pool is still Delivered.
    assert_eq!(code!(c.gb.try_claim_refund(&members[0], &pool)), not_final);

    c.advance(48 * 3600);
    assert!(c.gb.allocate_shortfall(&pool, &10));
    // Allocation alone does not make the pool final.
    assert_eq!(code!(c.gb.try_claim_refund(&members[0], &pool)), not_final);

    c.gb.settle(&pool);
    assert!(c.gb.claim_refund(&members[0], &pool) > 0);
}

#[test]
fn sweep_dust_is_rejected_before_the_pool_is_final() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.deliver(pool, 420);
    assert_eq!(
        code!(c.gb.try_sweep_dust(&pool)),
        Some(group_buy::Error::NotFinal as u32)
    );
}

#[test]
fn sweep_dust_never_takes_refunds_that_are_still_owed() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.reject(&c.supplier, &pool, &None);
    let treasury_before = c.bal(&c.treasury);

    // Nobody has been refunded yet: all of the escrow is still owed.
    assert_eq!(c.gb.sweep_dust(&pool), 0);
    assert_eq!(c.bal(&c.treasury), treasury_before);
    let (expected, actual) = c.gb.escrow_invariant(&pool);
    assert!(actual >= expected);

    // Every member can still claim in full afterwards.
    for m in &members {
        assert!(c.gb.claim_refund(m, &pool) > 0);
    }
    assert_eq!(c.bal(&c.gb.address), 0);
}

#[test]
fn sweep_dust_is_rejected_while_funds_are_frozen_by_a_dispute() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 420);
    c.dis.open(
        &members[0],
        &pool,
        &sp_common::types::DisputeReason::Damaged,
        &10,
        &h(&c.env, 3),
    );
    c.advance(48 * 3600);
    c.gb.settle(&pool);
    c.gb.push_refunds(&pool, &50);

    assert!(c.gb.pool(&pool).frozen_amount > 0);
    assert_eq!(
        code!(c.gb.try_sweep_dust(&pool)),
        Some(group_buy::Error::NotFinal as u32)
    );
}
