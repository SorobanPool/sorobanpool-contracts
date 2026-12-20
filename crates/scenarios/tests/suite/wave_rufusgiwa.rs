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
fn refunds_pending_only_goes_down_once_the_pool_is_settled() {
    let c = setup();
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 400); // 20 units short, so allocation has to run first
    c.advance(48 * 3600);
    assert!(c.gb.allocate_shortfall(&pool, &10));
    c.gb.settle(&pool);

    let (mut last_members, mut last_amount) = c.gb.refunds_pending(&pool);
    assert!(last_members > 0 && last_amount > 0);

    // Alternate keeper pages of one member and individual claims.
    for (i, member) in members.iter().enumerate() {
        c.gb.push_refunds(&pool, &1);
        let (m, a) = c.gb.refunds_pending(&pool);
        assert!(m <= last_members && a <= last_amount, "after push {i}");
        (last_members, last_amount) = (m, a);

        let _ = c.gb.try_claim_refund(member, &pool);
        let (m, a) = c.gb.refunds_pending(&pool);
        assert!(m <= last_members && a <= last_amount, "after claim {i}");
        (last_members, last_amount) = (m, a);
    }
    c.gb.push_refunds(&pool, &50);
    let (m, a) = c.gb.refunds_pending(&pool);
    assert!(m <= last_members && a <= last_amount);
    assert_eq!(c.gb.refunds_pending(&pool), (0, 0));
}

use sp_common::math::{bp_of, round_supplier_payable};
use sp_common::types::{DisputeReason, Outcome};

const PRICE: i128 = USDC * 8 / 10;

/// A fully delivered standard pool with one dispute of 10 units resolved with `outcome`.
/// Returns the pool and the amount the arbiter moved to members.
fn resolved_pool(c: &Ctx, outcome: Outcome) -> (u64, i128) {
    let pool = c.pool(0);
    let members = c.fill_standard(pool);
    c.deliver(pool, 420);
    let id = c.dis.open(
        &members[0],
        &pool,
        &DisputeReason::Damaged,
        &10,
        &h(&c.env, 3),
    );
    let claimed = 10 * PRICE;
    let to_member = match &outcome {
        Outcome::ReleaseToSupplier => 0,
        Outcome::RefundMember(units) => *units as i128 * PRICE,
        Outcome::Split(bp) => claimed - round_supplier_payable(claimed, *bp).unwrap(),
        Outcome::RefundPool => claimed,
    };
    c.dis.resolve(&c.arbiter, &id, &outcome, &h(&c.env, 4));
    (pool, to_member)
}

#[test]
fn payout_preview_is_conserved_and_unchanged_by_each_dispute_outcome() {
    for outcome in [
        Outcome::ReleaseToSupplier,
        Outcome::RefundMember(4),
        Outcome::Split(5_000),
        Outcome::RefundPool,
    ] {
        let c = setup();
        let pool = c.pool(0);
        let members = c.fill_standard(pool);
        c.deliver(pool, 420);
        let before = c.gb.payout_preview(&pool);
        let id = c.dis.open(
            &members[0],
            &pool,
            &DisputeReason::Damaged,
            &10,
            &h(&c.env, 3),
        );
        c.dis.resolve(&c.arbiter, &id, &outcome, &h(&c.env, 4));

        let (net, plat, org, refunds) = c.gb.payout_preview(&pool);
        // The preview is the undisputed split of what members paid.
        assert_eq!((net, plat, org, refunds), before, "{outcome:?}");
        assert_eq!(
            net + plat + org + refunds,
            c.gb.pool(&pool).total_paid,
            "{outcome:?}"
        );
    }
}

#[test]
fn settlement_after_each_outcome_pays_the_supplier_the_undiverted_amount() {
    for outcome in [
        Outcome::ReleaseToSupplier,
        Outcome::RefundMember(4),
        Outcome::Split(5_000),
        Outcome::RefundPool,
    ] {
        let c = setup();
        let (pool, to_member) = resolved_pool(&c, outcome.clone());
        let p = c.gb.pool(&pool);
        let gross = 420 * PRICE;
        let payable = gross - to_member;
        let fee_bp = p.organizer_fee_bp + p.platform_fee_bp;
        let supplier_before = c.bal(&c.supplier);
        let treasury_before = c.bal(&c.treasury);

        c.advance(48 * 3600);
        c.gb.settle(&pool);

        assert_eq!(
            c.bal(&c.supplier) - supplier_before,
            round_supplier_payable(payable, fee_bp).unwrap(),
            "supplier after {outcome:?}"
        );
        assert_eq!(
            c.bal(&c.treasury) - treasury_before,
            bp_of(payable, p.platform_fee_bp).unwrap(),
            "treasury after {outcome:?}"
        );
    }
}

#[test]
fn every_view_returns_pool_not_found_for_an_unknown_pool() {
    let c = setup();
    let missing = 9_999u64;
    let who = c.trader();
    let not_found = Some(group_buy::Error::PoolNotFound as u32);

    assert_eq!(code!(c.gb.try_pool(&missing)), not_found);
    assert_eq!(code!(c.gb.try_members(&missing, &0, &10)), not_found);
    assert_eq!(code!(c.gb.try_current_tier(&missing)), not_found);
    assert_eq!(code!(c.gb.try_quote_commit(&missing, &10)), not_found);
    assert_eq!(code!(c.gb.try_payout_preview(&missing)), not_found);
    assert_eq!(
        code!(c.gb.try_allocated_units_of(&missing, &who)),
        not_found
    );
    assert_eq!(code!(c.gb.try_confirm_deadline(&missing)), not_found);
    assert_eq!(code!(c.gb.try_dispute_deadline(&missing)), not_found);
    assert_eq!(code!(c.gb.try_refundable_of(&missing, &who)), not_found);
    assert_eq!(code!(c.gb.try_refunds_pending(&missing)), not_found);
    assert_eq!(code!(c.gb.try_escrow_invariant(&missing)), not_found);
}

#[test]
fn commitment_for_an_unknown_pool_is_none_and_actions_return_pool_not_found() {
    let c = setup();
    let missing = 9_999u64;
    let who = c.trader();
    let not_found = Some(group_buy::Error::PoolNotFound as u32);

    assert!(c.gb.commitment(&missing, &who).is_none());
    assert_eq!(code!(c.gb.try_commit(&who, &missing, &10)), not_found);
    assert_eq!(code!(c.gb.try_close(&missing)), not_found);
    assert_eq!(
        code!(c.gb.try_cancel_pool(&c.organizer, &missing)),
        not_found
    );
    assert_eq!(code!(c.gb.try_claim_refund(&who, &missing)), not_found);
}

#[test]
fn commit_by_an_unregistered_user_is_rejected() {
    let c = setup();
    let pool = c.pool(0);
    let stranger = Address::generate(&c.env);
    c.mint.mint(&stranger, &(100 * USDC));

    assert_eq!(
        code!(c.gb.try_commit(&stranger, &pool, &10)),
        Some(group_buy::Error::NotAllowedMember as u32)
    );
    assert_eq!(c.gb.pool(&pool).total_units, 0);
    assert_eq!(c.bal(&stranger), 100 * USDC);
}

#[test]
fn registration_under_another_role_does_not_allow_trading() {
    let c = setup();
    let pool = c.pool(0);
    let other_supplier = Address::generate(&c.env);
    c.verify(&other_supplier, Role::Supplier);
    c.mint.mint(&other_supplier, &(100 * USDC));

    assert_eq!(
        code!(c.gb.try_commit(&other_supplier, &pool, &10)),
        Some(group_buy::Error::NotAllowedMember as u32)
    );
}

#[test]
fn a_registered_but_unverified_trader_can_commit_within_the_lowest_cap() {
    let c = setup();
    let pool = c.pool(0);
    let newcomer = Address::generate(&c.env);
    c.reg
        .register(&newcomer, &Role::Trader, &h(&c.env, 1), &None);
    c.mint.mint(&newcomer, &(100 * USDC));

    // 10 units at 1 USDC is under the 50 USDC cap of an unverified trader.
    c.gb.commit(&newcomer, &pool, &10);
    assert_eq!(c.gb.pool(&pool).total_units, 10);
}
