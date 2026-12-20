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

#[test]
fn close_early_is_rejected_for_every_non_organizer_role() {
    let c = setup();
    let pool = pool_at_moq(&c);
    let member = c.gb.members(&pool, &0, &1).get(0).unwrap();

    for caller in [&c.supplier, &c.admin, &member] {
        assert_eq!(
            code!(c.gb.try_close_early(caller, &pool)),
            Some(group_buy::Error::NotOrganizer as u32)
        );
    }
    assert_eq!(c.gb.pool(&pool).state, PoolState::Open);
}

#[test]
fn the_organizer_check_comes_before_the_moq_check() {
    // An empty pool is below MOQ, but a stranger still gets NotOrganizer, not BelowMoq.
    let c = setup();
    let pool = c.pool(0);
    let stranger = c.trader();
    assert_eq!(
        code!(c.gb.try_close_early(&stranger, &pool)),
        Some(group_buy::Error::NotOrganizer as u32)
    );
}

#[test]
fn close_early_below_moq_is_rejected_and_succeeds_at_moq() {
    let c = setup();
    let pool = c.pool(0);
    c.gb.commit(&c.trader(), &pool, &99); // MOQ is 100

    assert_eq!(
        code!(c.gb.try_close_early(&c.organizer, &pool)),
        Some(group_buy::Error::BelowMoq as u32)
    );
    assert_eq!(c.gb.pool(&pool).state, PoolState::Open);

    // One more unit reaches MOQ exactly and the same call now works.
    c.gb.commit(&c.trader(), &pool, &1);
    c.gb.close_early(&c.organizer, &pool);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Filled);
}

#[test]
fn close_early_on_an_empty_pool_is_below_moq() {
    let c = setup();
    let pool = c.pool(0);
    assert_eq!(
        code!(c.gb.try_close_early(&c.organizer, &pool)),
        Some(group_buy::Error::BelowMoq as u32)
    );
}

fn accepted_pool(c: &Ctx) -> u64 {
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Accepted);
    pool
}

#[test]
fn the_organizer_cannot_cancel_after_the_supplier_accepted() {
    let c = setup();
    let pool = accepted_pool(&c);
    let escrow = c.gb.pool(&pool).escrow_balance;

    assert_eq!(
        code!(c.gb.try_cancel_pool(&c.organizer, &pool)),
        Some(group_buy::Error::CannotCancel as u32)
    );
    assert_eq!(c.gb.pool(&pool).state, PoolState::Accepted);
    assert_eq!(c.gb.pool(&pool).escrow_balance, escrow);
}

#[test]
fn other_callers_cannot_cancel_an_accepted_pool() {
    let c = setup();
    let pool = accepted_pool(&c);
    let member = c.gb.members(&pool, &0, &1).get(0).unwrap();

    for caller in [&c.supplier, &member] {
        assert_eq!(
            code!(c.gb.try_cancel_pool(caller, &pool)),
            Some(group_buy::Error::NotAdmin as u32)
        );
    }
    assert_eq!(c.gb.pool(&pool).state, PoolState::Accepted);
}
