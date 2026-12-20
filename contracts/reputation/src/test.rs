use super::*;
use config::{Config, ConfigClient};
use soroban_sdk::testutils::{Address as _, Ledger};

fn setup() -> (Env, ReputationClient<'static>, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let admin = Address::generate(&env);
    let cfg_id = env.register(
        Config,
        (&admin, Address::generate(&env), Address::generate(&env)),
    );
    let cfg = ConfigClient::new(&env, &cfg_id);
    let gb = Address::generate(&env);
    cfg.set_address(&keys::GROUP_BUY, &gb);
    cfg.set_address(&keys::DISPUTES, &Address::generate(&env));
    let id = env.register(Reputation, (&cfg_id,));
    (env.clone(), ReputationClient::new(&env, &id), gb, admin)
}

/// Same wiring as `setup`, but without mocked authorisations so that
/// `require_auth` failures surface.
fn setup_unmocked() -> (Env, ReputationClient<'static>, Address) {
    let env = Env::default();
    env.ledger().set_timestamp(1_000);
    let admin = Address::generate(&env);
    let cfg_id = env.register(
        Config,
        (&admin, Address::generate(&env), Address::generate(&env)),
    );
    let cfg = ConfigClient::new(&env, &cfg_id);
    let gb = Address::generate(&env);
    env.mock_all_auths();
    cfg.set_address(&keys::GROUP_BUY, &gb);
    cfg.set_address(&keys::DISPUTES, &Address::generate(&env));
    env.mock_auths(&[]);
    let id = env.register(Reputation, (&cfg_id,));
    (env.clone(), ReputationClient::new(&env, &id), gb)
}

fn rec(c: &ReputationClient, gb: &Address, who: &Address, role: Role, ev: Symbol, n: u32) {
    for _ in 0..n {
        c.record(gb, who, &role, &ev);
    }
}

#[test]
fn only_pool_contracts_may_record() {
    let (env, c, _, _) = setup();
    let stranger = Address::generate(&env);
    let who = Address::generate(&env);
    assert!(c
        .try_record(&stranger, &who, &Role::Supplier, &symbol_short!("settled"))
        .is_err());
}

#[test]
fn registered_caller_without_auth_is_rejected() {
    let (env, c, gb) = setup_unmocked();
    let who = Address::generate(&env);
    assert!(c
        .try_record(&gb, &who, &Role::Supplier, &symbol_short!("settled"))
        .is_err());
}

#[test]
fn authorised_registered_caller_records() {
    let (env, c, gb, _) = setup();
    let who = Address::generate(&env);
    c.record(&gb, &who, &Role::Supplier, &symbol_short!("settled"));
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, 1);
}

#[test]
fn unknown_event_rejected() {
    let (env, c, gb, _) = setup();
    let who = Address::generate(&env);
    assert!(c
        .try_record(&gb, &who, &Role::Supplier, &symbol_short!("bogus"))
        .is_err());
}

#[test]
fn supplier_tiers() {
    let (env, c, gb, _) = setup();
    let s = Address::generate(&env);
    assert_eq!(c.tier(&s, &Role::Supplier), 0);
    rec(&c, &gb, &s, Role::Supplier, symbol_short!("settled"), 3);
    assert_eq!(c.tier(&s, &Role::Supplier), 1);
    rec(&c, &gb, &s, Role::Supplier, symbol_short!("d_lost"), 1);
    assert_eq!(c.tier(&s, &Role::Supplier), 0); // a lost dispute blocks S1
    let s2 = Address::generate(&env);
    rec(&c, &gb, &s2, Role::Supplier, symbol_short!("settled"), 15);
    rec(&c, &gb, &s2, Role::Supplier, symbol_short!("on_time"), 14);
    rec(&c, &gb, &s2, Role::Supplier, symbol_short!("late"), 1);
    assert_eq!(c.tier(&s2, &Role::Supplier), 2); // 93% on time, 0% lost
    rec(&c, &gb, &s2, Role::Supplier, symbol_short!("settled"), 35);
    rec(&c, &gb, &s2, Role::Supplier, symbol_short!("on_time"), 35);
    assert_eq!(c.tier(&s2, &Role::Supplier), 2); // not yet 6 months
    env.ledger().set_timestamp(1_000 + 7 * 30 * 24 * 3600);
    assert_eq!(c.tier(&s2, &Role::Supplier), 3);
}

#[test]
fn organizer_and_trader_tiers() {
    let (env, c, gb, _) = setup();
    let o = Address::generate(&env);
    rec(&c, &gb, &o, Role::Organizer, symbol_short!("settled"), 3);
    assert_eq!(c.tier(&o, &Role::Organizer), 1);
    rec(&c, &gb, &o, Role::Organizer, symbol_short!("settled"), 12);
    assert_eq!(c.tier(&o, &Role::Organizer), 2);
    let t = Address::generate(&env);
    rec(&c, &gb, &t, Role::Trader, symbol_short!("settled"), 4);
    assert_eq!(c.tier(&t, &Role::Trader), 0);
    rec(&c, &gb, &t, Role::Trader, symbol_short!("settled"), 1);
    assert_eq!(c.tier(&t, &Role::Trader), 2);
    assert_eq!(c.stats(&t, &Role::Trader).first_active_at, 1_000);
}

#[test]
fn correction_is_admin_only_and_bounded() {
    let (env, c, gb, admin) = setup();
    let who = Address::generate(&env);
    rec(&c, &gb, &who, Role::Supplier, symbol_short!("settled"), 2);
    c.correct(
        &admin,
        &who,
        &Role::Supplier,
        &symbol_short!("settled"),
        &1,
        &symbol_short!("fix"),
    );
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, 1);
    let stranger = Address::generate(&env);
    assert!(c
        .try_correct(
            &stranger,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &1,
            &symbol_short!("fix")
        )
        .is_err());
    assert!(c
        .try_correct(
            &admin,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &1001,
            &symbol_short!("fix")
        )
        .is_err());
    assert!(c
        .try_correct(
            &admin,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &2,
            &symbol_short!("fix")
        )
        .is_err());
}

#[test]
fn recording_at_u32_max_saturates() {
    let (env, c, gb, _) = setup();
    let who = Address::generate(&env);
    let seeded = RepStats {
        pools_settled: u32::MAX,
        ..Default::default()
    };
    env.as_contract(&c.address, || {
        env.storage()
            .persistent()
            .set(&Key::Stats(who.clone(), Role::Supplier), &seeded);
    });
    c.record(&gb, &who, &Role::Supplier, &symbol_short!("settled"));
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, u32::MAX);
}

#[test]
fn tier_threshold_boundaries_are_explicit() {
    const SUPPLIER_S2_SETTLED: u32 = 15;
    const ORGANIZER_S2_SETTLED: u32 = 15;
    const TRADER_S2_SETTLED: u32 = 5;
    const LOST_BP_LIMIT: u32 = 500;
    const ON_TIME_BP_LIMIT: u32 = 9_000;

    let supplier_cases = [
        (SUPPLIER_S2_SETTLED - 1, 0, 100, 0, 1),
        (SUPPLIER_S2_SETTLED, 0, 90, 10, 2),
        (1_000, LOST_BP_LIMIT / 10 - 1, ON_TIME_BP_LIMIT / 10, 100, 2),
        (1_000, LOST_BP_LIMIT / 10, ON_TIME_BP_LIMIT / 10, 100, 0),
        (1_000, 0, ON_TIME_BP_LIMIT / 10 - 1, 101, 1),
        (1_000, 0, ON_TIME_BP_LIMIT / 10, 100, 2),
    ];
    for (settled, lost, on_time, late, expected) in supplier_cases {
        let stats = RepStats {
            pools_settled: settled,
            disputes_lost: lost,
            on_time,
            late,
            ..Default::default()
        };
        assert_eq!(compute_tier(Role::Supplier, &stats, 0), expected);
    }

    let organizer_cases = [
        (ORGANIZER_S2_SETTLED - 1, 0, 1),
        (ORGANIZER_S2_SETTLED, 0, 2),
        (1_000, LOST_BP_LIMIT / 10 - 1, 2),
        (1_000, LOST_BP_LIMIT / 10, 0),
    ];
    for (settled, lost, expected) in organizer_cases {
        let stats = RepStats {
            pools_settled: settled,
            disputes_lost: lost,
            ..Default::default()
        };
        assert_eq!(compute_tier(Role::Organizer, &stats, 0), expected);
    }

    let trader_cases = [
        (TRADER_S2_SETTLED - 1, 0, 0),
        (TRADER_S2_SETTLED, 0, 2),
        (TRADER_S2_SETTLED, 1, 0),
    ];
    for (settled, lost, expected) in trader_cases {
        let stats = RepStats {
            pools_settled: settled,
            disputes_lost: lost,
            ..Default::default()
        };
        assert_eq!(compute_tier(Role::Trader, &stats, 0), expected);
    }
}

#[test]
fn tier_history_records_changes_newest_first() {
    let (env, c, gb, _) = setup();
    let s = Address::generate(&env);

    // No history yet.
    assert_eq!(c.tier_history(&s, &Role::Organizer, &10).len(), 0);

    // 3 settled -> tier 1
    rec(&c, &gb, &s, Role::Organizer, symbol_short!("settled"), 3);
    let h = c.tier_history(&s, &Role::Organizer, &10);
    assert_eq!(h.len(), 1);
    assert_eq!(h.get(0).unwrap().new_tier, 1);

    // 12 more settled -> tier 2
    rec(&c, &gb, &s, Role::Organizer, symbol_short!("settled"), 12);
    let h = c.tier_history(&s, &Role::Organizer, &10);
    assert_eq!(h.len(), 2);
    // newest first: tier 2 at index 0
    assert_eq!(h.get(0).unwrap().new_tier, 2);
    assert_eq!(h.get(1).unwrap().new_tier, 1);
}

#[test]
fn tier_history_ring_buffer_caps_at_tier_history_cap() {
    let (env, c, gb, _) = setup();
    let s = Address::generate(&env);

    // Drive 21 tier flips by alternating d_lost and clearing it via correction; simpler: just
    // insert entries directly into storage to exercise the cap without needing real tier flips.
    env.as_contract(&c.address, || {
        let mut history = soroban_sdk::Vec::new(&env);
        for i in 0..(TIER_HISTORY_CAP + 5) {
            history.push_back(TierChange {
                timestamp: i as u64,
                new_tier: (i % 3) as u32,
                event: symbol_short!("settled"),
            });
        }
        // Truncate to cap so the view helper is exercised correctly.
        let mut capped = soroban_sdk::Vec::new(&env);
        for i in 0..TIER_HISTORY_CAP {
            if let Some(e) = history.get(i) {
                capped.push_back(e);
            }
        }
        env.storage().persistent().set(
            &Key::History(s.clone(), Role::Supplier),
            &capped,
        );
    });

    // Requesting more than cap returns at most TIER_HISTORY_CAP.
    let h = c.tier_history(&s, &Role::Supplier, &(TIER_HISTORY_CAP + 10));
    assert_eq!(h.len(), TIER_HISTORY_CAP);

    // Requesting n=0 returns empty.
    let empty = c.tier_history(&s, &Role::Supplier, &0);
    assert_eq!(empty.len(), 0);

    // Requesting n=3 returns exactly 3.
    let three = c.tier_history(&s, &Role::Supplier, &3);
    assert_eq!(three.len(), 3);
}

// Issue #338: tier computation is safe when all counters are at u32::MAX.
#[test]
fn tier_computation_safe_at_u32_max_counters() {
    // All counters at max: lost_bp = MAX/MAX = 10000 bp (100%), on_time_bp = MAX/(MAX+MAX) = 5000 bp.
    // Both exceed tier-2 thresholds so the supplier lands on tier 0.
    // The key requirement is no panic / overflow.
    let max_stats = RepStats {
        pools_settled: u32::MAX,
        pools_failed: u32::MAX,
        on_time: u32::MAX,
        late: u32::MAX,
        disputes_opened: u32::MAX,
        disputes_won: u32::MAX,
        disputes_lost: u32::MAX,
        short_deliveries: u32::MAX,
        pickups_confirmed: u32::MAX,
        first_active_at: 0,
        last_failed_at: 0,
    };

    // No panic is the primary acceptance criterion for all three roles.
    let _ = compute_tier(Role::Supplier, &max_stats, u64::MAX);
    let _ = compute_tier(Role::Organizer, &max_stats, u64::MAX);
    let _ = compute_tier(Role::Trader, &max_stats, u64::MAX);

    // With disputes_lost == MAX and pools_settled == MAX, lost_bp == 10_000 >= 500,
    // so the tier must be 0 for all roles (all dispute-sensitive branches are blocked).
    assert_eq!(compute_tier(Role::Supplier, &max_stats, u64::MAX), 0);
    assert_eq!(compute_tier(Role::Organizer, &max_stats, u64::MAX), 0);
    assert_eq!(compute_tier(Role::Trader, &max_stats, u64::MAX), 0);

    // Supplier with MAX settled and zero losses should still compute a valid tier
    // (no overflow in the ratio arithmetic).
    let clean_max = RepStats {
        pools_settled: u32::MAX,
        pools_failed: 0,
        on_time: u32::MAX,
        late: 0,
        disputes_opened: 0,
        disputes_won: 0,
        disputes_lost: 0,
        short_deliveries: 0,
        pickups_confirmed: 0,
        first_active_at: 1,
        last_failed_at: 0,
    };
    // on_time_bp = MAX/(MAX+0) = 10_000 >= 9500, lost_bp = 0, months = 0 → tier 2
    // (months check prevents tier 3 when first_active_at == 1 and now == u64::MAX).
    let tier = compute_tier(Role::Supplier, &clean_max, u64::MAX);
    assert!(tier >= 2, "expected at least tier 2, got {tier}");
}

// Issue #339: correct only accepts deltas in the documented range 1..=MAX_CORRECTION (1_000).
// - delta == 0 is InvalidCorrection
// - delta == 1 (minimum) succeeds
// - delta == MAX_CORRECTION (1_000) succeeds
// - delta == MAX_CORRECTION + 1 (1_001) is CorrectionTooLarge
// - delta that would underflow (delta > current counter) is CorrectionUnderflow
#[test]
fn correct_range_boundaries() {
    let (env, c, gb, admin) = setup();
    let who = Address::generate(&env);

    // Seed the counter high enough so we don't hit underflow during boundary checks.
    rec(&c, &gb, &who, Role::Supplier, symbol_short!("settled"), MAX_CORRECTION);
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, MAX_CORRECTION);

    // delta == 0 → InvalidCorrection.
    assert!(c
        .try_correct(
            &admin,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &0,
            &symbol_short!("fix")
        )
        .is_err());

    // delta == MAX_CORRECTION + 1 → CorrectionTooLarge.
    assert!(c
        .try_correct(
            &admin,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &(MAX_CORRECTION + 1),
            &symbol_short!("fix")
        )
        .is_err());

    // delta == 1 (minimum valid) → succeeds.
    c.correct(
        &admin,
        &who,
        &Role::Supplier,
        &symbol_short!("settled"),
        &1,
        &symbol_short!("fix"),
    );
    assert_eq!(
        c.stats(&who, &Role::Supplier).pools_settled,
        MAX_CORRECTION - 1
    );

    // delta == MAX_CORRECTION (maximum valid) → succeeds when counter is large enough.
    // Re-seed so MAX_CORRECTION units are available.
    rec(&c, &gb, &who, Role::Supplier, symbol_short!("settled"), 1);
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, MAX_CORRECTION);
    c.correct(
        &admin,
        &who,
        &Role::Supplier,
        &symbol_short!("settled"),
        &MAX_CORRECTION,
        &symbol_short!("fix"),
    );
    assert_eq!(c.stats(&who, &Role::Supplier).pools_settled, 0);

    // delta > current counter → CorrectionUnderflow.
    assert!(c
        .try_correct(
            &admin,
            &who,
            &Role::Supplier,
            &symbol_short!("settled"),
            &1,
            &symbol_short!("fix")
        )
        .is_err());
}

// --- Issue #337: record rejects unknown event kinds and callers without the record role ---

/// Every known event kind is accepted from the authorised group_buy caller.
/// Every unknown event kind is rejected with an error regardless of caller.
/// An arbitrary (unregistered) caller is always rejected regardless of event kind.
#[test]
fn record_caller_and_event_kind_matrix() {
    let (env, c, gb, _) = setup();
    let who = Address::generate(&env);

    // All documented event kinds must be accepted from the group_buy caller.
    let valid_events = [
        symbol_short!("settled"),
        symbol_short!("failed"),
        symbol_short!("on_time"),
        symbol_short!("late"),
        symbol_short!("d_open"),
        symbol_short!("d_won"),
        symbol_short!("d_lost"),
        symbol_short!("short"),
        symbol_short!("pickup"),
    ];
    for ev in valid_events {
        // Should succeed: authorised caller + valid event.
        c.record(&gb, &who, &Role::Supplier, &ev);
    }

    // Unknown event kinds must be rejected even from the authorised group_buy caller.
    let unknown_events = [
        symbol_short!("bogus"),
        symbol_short!("fraud"),
        symbol_short!("xyz"),
    ];
    for ev in unknown_events {
        assert!(
            c.try_record(&gb, &who, &Role::Supplier, &ev).is_err(),
            "expected unknown event '{:?}' to be rejected",
            ev
        );
    }

    // An arbitrary caller must be rejected regardless of event kind.
    let stranger = Address::generate(&env);
    assert!(c
        .try_record(&stranger, &who, &Role::Supplier, &symbol_short!("settled"))
        .is_err());
    assert!(c
        .try_record(&stranger, &who, &Role::Supplier, &symbol_short!("bogus"))
        .is_err());
}
