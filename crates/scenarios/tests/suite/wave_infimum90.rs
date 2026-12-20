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
