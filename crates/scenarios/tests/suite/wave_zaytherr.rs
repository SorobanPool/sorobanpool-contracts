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

fn enable_advance(c: &Ctx) {
    let mut p = c.cfg.get_params();
    p.advance_enabled = true;
    p.supplier_advance_bp.set(0, 2000);
    c.cfg.set_params(&p);
}

/// 10% of the 420 units at the 0.80 USDC final price.
const ADVANCE: i128 = 420 * (USDC * 8 / 10) / 10;

fn accepted_with_advance(c: &Ctx) -> u64 {
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &1000);
    pool
}

#[test]
fn two_pools_reserve_from_one_bond_until_it_runs_out() {
    let c = setup();
    enable_advance(&c);
    c.bond.deposit(&c.supplier, &(100 * USDC));

    let a = accepted_with_advance(&c);
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC, ADVANCE));
    let b = accepted_with_advance(&c);
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC, 2 * ADVANCE));

    // A third pool no longer fits in what is free (100 - 2 * 33.6 USDC).
    let third = c.pool(0);
    c.fill_standard(third);
    assert!(c.gb.try_accept(&c.supplier, &third, &1000).is_err());
    assert_eq!(c.gb.pool(&third).state, PoolState::Filled);
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC, 2 * ADVANCE));

    // Settling the first pool releases only its own reservation.
    c.gb.dispatch(&c.supplier, &a, &None);
    c.gb.confirm_delivery(&c.organizer, &a, &420, &h(&c.env, 5));
    c.advance(48 * 3600);
    c.gb.settle(&a);
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC, ADVANCE));
    assert_eq!(c.gb.pool(&b).advance_paid, ADVANCE);

    // The freed bond now covers a new pool (the third one's acceptance window has passed).
    accepted_with_advance(&c);
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC, 2 * ADVANCE));
}

#[test]
fn a_failed_pool_slashes_only_its_own_advance_and_the_other_keeps_its_reservation() {
    let c = setup();
    enable_advance(&c);
    c.bond.deposit(&c.supplier, &(100 * USDC));
    let a = accepted_with_advance(&c);
    let b = accepted_with_advance(&c);

    c.advance(5 * DAY + 2 * DAY + 1);
    c.gb.fail_delivery(&a);

    assert_eq!(c.gb.pool(&a).state, PoolState::Failed);
    // Pool A's advance left the bond; pool B's is still reserved against what remains.
    assert_eq!(c.bond.bond_of(&c.supplier), (100 * USDC - ADVANCE, ADVANCE));
    assert_eq!(c.gb.pool(&b).advance_paid, ADVANCE);
    assert_eq!(c.gb.pool(&b).state, PoolState::Accepted);
}

#[test]
fn only_the_free_part_of_a_shared_bond_can_be_withdrawn() {
    let c = setup();
    enable_advance(&c);
    c.bond.deposit(&c.supplier, &(100 * USDC));
    accepted_with_advance(&c);
    accepted_with_advance(&c);

    let free = 100 * USDC - 2 * ADVANCE;
    assert!(c.bond.try_withdraw(&c.supplier, &(free + 1)).is_err());
    c.bond.withdraw(&c.supplier, &free);
    assert_eq!(c.bond.bond_of(&c.supplier), (2 * ADVANCE, 2 * ADVANCE));
}

#[test]
fn a_pool_in_delivery_still_settles_when_its_supplier_is_suspended() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);

    // The supplier is suspended while the goods are on the way.
    c.reg.suspend(
        &c.admin,
        &c.supplier,
        &sp_common::types::Role::Supplier,
        &soroban_sdk::symbol_short!("test"),
    );

    // The pool is unaffected: delivery, settlement and payment go through.
    c.gb.confirm_delivery(&c.organizer, &pool, &420, &h(&c.env, 5));
    c.advance(48 * 3600);
    let before = c.bal(&c.supplier);
    c.gb.settle(&pool);
    assert_eq!(c.gb.pool(&pool).state, PoolState::Settled);
    assert!(c.bal(&c.supplier) > before);
}

#[test]
fn a_suspended_supplier_cannot_be_offered_new_pools_but_members_can_still_exit_old_ones() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.gb.accept(&c.supplier, &pool, &0);
    c.gb.dispatch(&c.supplier, &pool, &None);
    c.reg.suspend(
        &c.admin,
        &c.supplier,
        &sp_common::types::Role::Supplier,
        &soroban_sdk::symbol_short!("test"),
    );

    // New pools for the suspended supplier are refused.
    assert_eq!(
        code!(c.gb.try_create_pool(
            &c.organizer,
            &c.terms(),
            &h(&c.env, 8),
            &0,
            &None,
            &(c.now() + 3 * DAY),
        )),
        Some(group_buy::Error::NotVerified as u32)
    );

    // If the supplier never delivers, every member still gets their money back.
    c.advance(5 * DAY + 2 * DAY + 1);
    c.gb.fail_delivery(&pool);
    for m in &members {
        assert!(c.gb.claim_refund(m, &pool) > 0);
    }
    assert_eq!(c.bal(&c.gb.address), 0);
}
