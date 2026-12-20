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

/// `n` traders who commit 10 units each, in order.
fn commit_in_order(c: &Ctx, pool: u64, n: usize) -> std::vec::Vec<Address> {
    (0..n)
        .map(|_| {
            let member = c.trader();
            c.gb.commit(&member, &pool, &10);
            member
        })
        .collect()
}

#[test]
fn members_pages_follow_commit_order_and_concatenate_to_the_full_list() {
    let c = setup();
    let pool = c.pool(0);
    let expected = commit_in_order(&c, pool, 7);

    let mut paged = std::vec::Vec::new();
    for start in [0u32, 3, 6] {
        for member in c.gb.members(&pool, &start, &3).iter() {
            paged.push(member);
        }
    }
    assert_eq!(paged, expected);

    // The same page read twice is identical.
    assert_eq!(c.gb.members(&pool, &3, &3), c.gb.members(&pool, &3, &3));
}

#[test]
fn members_page_edges_are_clamped_and_never_repeat_entries() {
    let c = setup();
    let pool = c.pool(0);
    let expected = commit_in_order(&c, pool, 5);

    // A limit past the end returns what is left, a start past the end returns nothing.
    assert_eq!(c.gb.members(&pool, &3, &100).len(), 2);
    assert_eq!(c.gb.members(&pool, &5, &10).len(), 0);
    assert_eq!(c.gb.members(&pool, &u32::MAX, &10).len(), 0);
    assert_eq!(c.gb.members(&pool, &0, &0).len(), 0);
    // A huge limit from the start does not overflow and returns everyone once.
    let all = c.gb.members(&pool, &0, &u32::MAX);
    assert_eq!(all.len(), 5);
    assert_eq!(all.get(0).unwrap(), expected[0]);
    assert_eq!(all.get(4).unwrap(), expected[4]);
}

#[test]
fn earlier_pages_do_not_change_when_more_members_join() {
    let c = setup();
    let pool = c.pool(0);
    let first = commit_in_order(&c, pool, 3);
    let page_before = c.gb.members(&pool, &0, &3);

    commit_in_order(&c, pool, 4);
    assert_eq!(c.gb.members(&pool, &0, &3), page_before);
    assert_eq!(c.gb.members(&pool, &0, &3).get(2).unwrap(), first[2]);
    assert_eq!(c.gb.members(&pool, &0, &100).len(), 7);
}

#[test]
fn a_member_who_withdrew_keeps_their_slot_in_the_listing() {
    let c = setup();
    let pool = c.pool(0);
    let members = commit_in_order(&c, pool, 4);
    c.gb.commit(&c.trader(), &pool, &100);
    c.gb.withdraw_commitment(&members[1], &pool);

    // Listing is append-only: positions of the other members do not shift.
    let listed = c.gb.members(&pool, &0, &10);
    assert_eq!(listed.get(0).unwrap(), members[0]);
    assert_eq!(listed.get(1).unwrap(), members[1]);
    assert_eq!(listed.get(2).unwrap(), members[2]);
}

use sp_common::math::{bp_of, round_supplier_payable};

#[test]
fn organizer_at_the_fee_cap_and_the_member_cap_is_paid_and_refunded_exactly() {
    let c = setup();
    let max_fee = c.cfg.get_params().max_organizer_fee_bp;
    let pool = c.pool(max_fee);
    c.mint.mint(&c.organizer, &(1_000 * USDC));

    c.gb.commit(&c.trader(), &pool, &100);
    // The pool allows 250 units per member, which is also the 50% share cap of 500.
    assert_eq!(
        code!(c.gb.try_commit(&c.organizer, &pool, &251)),
        Some(group_buy::Error::OverMemberLimit as u32)
    );
    c.gb.commit(&c.organizer, &pool, &250);
    c.gb.commit(&c.trader(), &pool, &100);
    c.gb.commit(&c.trader(), &pool, &50); // 500 units: the pool maximum
    if c.gb.pool(&pool).state == PoolState::Open {
        c.advance(3 * DAY);
        c.gb.close(&pool);
    }

    c.deliver(pool, 500);
    let p = c.gb.pool(&pool);
    let gross = 500 * p.final_price;
    let org_fee = bp_of(gross, p.organizer_fee_bp).unwrap();
    let supplier_before = c.bal(&c.supplier);
    let organizer_before = c.bal(&c.organizer);

    c.advance(48 * 3600);
    c.gb.settle(&pool);

    assert_eq!(c.bal(&c.organizer) - organizer_before, org_fee);
    assert_eq!(
        c.bal(&c.supplier) - supplier_before,
        round_supplier_payable(gross, p.organizer_fee_bp + p.platform_fee_bp).unwrap()
    );

    // As a member the organizer is also refunded the gap to the final price.
    let refund = c.gb.refundable_of(&pool, &c.organizer);
    assert!(refund > 0);
    let before_claim = c.bal(&c.organizer);
    assert_eq!(c.gb.claim_refund(&c.organizer, &pool), refund);
    assert_eq!(c.bal(&c.organizer) - before_claim, refund);

    // Everyone else claims and nothing is left behind.
    c.gb.push_refunds(&pool, &50);
    c.gb.sweep_dust(&pool);
    assert_eq!(c.bal(&c.gb.address), 0);
}

#[test]
fn a_dispute_freeze_withholds_supplier_pay_but_not_other_members_refunds() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 420);
    let price = c.gb.pool(&pool).final_price;
    c.dis.open(
        &members[0],
        &pool,
        &sp_common::types::DisputeReason::Damaged,
        &10,
        &h(&c.env, 3),
    );
    assert_eq!(c.gb.pool(&pool).frozen_amount, 10 * price);

    // Settlement still runs, but the frozen slice is withheld from the supplier.
    c.advance(48 * 3600);
    let supplier_before = c.bal(&c.supplier);
    c.gb.settle(&pool);
    let gross = 420 * price;
    assert!(c.bal(&c.supplier) - supplier_before < gross);
    assert_eq!(c.gb.pool(&pool).frozen_amount, 10 * price);

    // A member who did not dispute can claim their refund while the dispute is open.
    let due = c.gb.refundable_of(&pool, &members[1]);
    assert!(due > 0);
    let before = c.bal(&members[1]);
    assert_eq!(c.gb.claim_refund(&members[1], &pool), due);
    assert_eq!(c.bal(&members[1]) - before, due);

    // The frozen amount stays covered by escrow and cannot be swept away.
    let (expected, actual) = c.gb.escrow_invariant(&pool);
    assert!(actual >= expected);
    assert!(actual >= 10 * price);
    assert_eq!(
        code!(c.gb.try_sweep_dust(&pool)),
        Some(group_buy::Error::NotFinal as u32)
    );
}

use sp_common::events;

#[test]
fn the_helper_sees_the_event_a_call_just_emitted() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);

    c.gb.accept(&c.supplier, &pool, &0);
    assert_event_emitted(&c.env, &events::ACCEPTED);
    assert!(event_names(&c.env).contains(&events::ACCEPTED));
    assert!(count_events(&c.env, &events::ACCEPTED) >= 1);

    c.gb.dispatch(&c.supplier, &pool, &None);
    assert_event_emitted(&c.env, &events::DISPATCH);
}

#[test]
fn the_helper_reports_events_that_were_never_emitted() {
    let c = setup();
    let pool = c.pool(0);
    c.fill_standard(pool);
    c.deliver(pool, 420);

    // A clean delivery never slashes the supplier's bond.
    assert_event_not_emitted(&c.env, &events::SLASHED);
    assert_eq!(count_events(&c.env, &events::SLASHED), 0);
}

#[test]
#[should_panic(expected = "expected an event named")]
fn assert_event_emitted_panics_when_the_event_is_missing() {
    let c = setup();
    assert_event_emitted(&c.env, &events::SLASHED);
}
