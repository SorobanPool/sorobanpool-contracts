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
