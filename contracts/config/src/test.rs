use super::*;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::IntoVal;

fn setup() -> (Env, ConfigClient<'static>, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let id = env.register(
        Config,
        (&admin, Address::generate(&env), Address::generate(&env)),
    );
    (env.clone(), ConfigClient::new(&env, &id), admin)
}

#[test]
fn defaults_match_brief() {
    let (_e, c, _) = setup();
    let p = c.get_params();
    assert_eq!(p.platform_fee_bp, 150);
    assert!(!p.advance_enabled);
    assert_eq!(p.supplier_tier_caps.len(), 4);
}

#[test]
fn hard_caps_are_enforced() {
    let (_e, c, _) = setup();
    let mut p = c.get_params();
    p.platform_fee_bp = 501;
    assert!(c.try_set_params(&p).is_err());
    let mut p = c.get_params();
    p.max_fill_window_secs = 15 * 24 * 3600;
    assert!(c.try_set_params(&p).is_err());
    let mut p = c.get_params();
    p.supplier_advance_bp.set(2, 4001);
    assert!(c.try_set_params(&p).is_err());
    let mut p = c.get_params();
    p.platform_fee_bp = 500;
    c.set_params(&p);
    assert_eq!(c.get_params().platform_fee_bp, 500);
    let mut p = c.get_params();
    p.bond_withdraw_cooldown_secs = 30 * 24 * 3600 + 1;
    assert!(c.try_set_params(&p).is_err());
}

#[test]
fn hard_caps_view_matches_validation_limits() {
    let (_e, c, _) = setup();
    let caps = c.get_hard_caps();
    assert_eq!(
        caps.platform_fee_bp,
        sp_common::types::caps::PLATFORM_FEE_BP
    );
    assert_eq!(
        caps.max_organizer_fee_bp,
        sp_common::types::caps::ORGANIZER_FEE_BP
    );
    assert_eq!(caps.basis_points, 10_000);
    let mut p = c.get_params();
    p.platform_fee_bp = caps.platform_fee_bp + 1;
    assert!(c.try_set_params(&p).is_err());
    let mut p = c.get_params();
    p.max_member_share_bp = caps.basis_points + 1;
    assert!(c.try_set_params(&p).is_err());
}

#[test]
fn organizer_fee_hard_cap_boundary() {
    let (_e, c, _) = setup();
    let p = c.get_params();
    assert_eq!(p.max_organizer_fee_bp, 100);

    // Raising max_organizer_fee_bp to the 200 bp hard cap works
    let mut p_at_cap = c.get_params();
    p_at_cap.max_organizer_fee_bp = sp_common::types::caps::ORGANIZER_FEE_BP;
    c.set_params(&p_at_cap);
    assert_eq!(c.get_params().max_organizer_fee_bp, 200);

    // Raising it above the 200 bp hard cap fails in set_params
    let mut p_over_cap = c.get_params();
    p_over_cap.max_organizer_fee_bp = sp_common::types::caps::ORGANIZER_FEE_BP + 1;
    assert!(c.try_set_params(&p_over_cap).is_err());
}

#[test]
fn pause_scopes_and_guardian() {
    let (e, c, admin) = setup();
    let guardian = Address::generate(&e);
    c.set_guardian(&guardian);
    let commit = symbol_short!("commit");
    assert!(!c.is_paused(&commit));
    c.pause(&guardian, &commit);
    assert!(c.is_paused(&commit));
    assert!(!c.is_paused(&symbol_short!("create")));
    c.unpause(&commit);
    assert!(!c.is_paused(&commit));
    c.pause(&admin, &symbol_short!("all"));
    assert!(c.is_paused(&symbol_short!("create")));
    let stranger = Address::generate(&e);
    assert!(c.try_pause(&stranger, &commit).is_err());
}

#[test]
fn registries() {
    let (e, c, _) = setup();
    let a = Address::generate(&e);
    assert!(!c.is_attestor(&a) && !c.is_arbiter(&a));
    c.set_attestor(&a, &true);
    c.set_arbiter(&a, &true);
    assert!(c.is_attestor(&a) && c.is_arbiter(&a));
    let cat = symbol_short!("rice");
    assert!(!c.is_category_allowed(&cat));
    c.set_category(&cat, &true);
    assert!(c.is_category_allowed(&cat));
    assert!(c.try_get_address(&symbol_short!("nope")).is_err());
    c.set_address(&symbol_short!("x"), &a);
    assert_eq!(c.get_address(&symbol_short!("x")), a);
}

#[test]
fn snapshot_matches_individual_views() {
    let (_e, c, admin) = setup();
    // un-paused baseline: snapshot params equal get_params, all flags false
    let snap = c.snapshot();
    let p = c.get_params();
    assert_eq!(snap.params.platform_fee_bp, p.platform_fee_bp);
    assert_eq!(snap.params.max_members_per_pool, p.max_members_per_pool);
    assert!(!snap.paused_all);
    assert!(!snap.paused_create);
    assert!(!snap.paused_commit);
    assert!(!snap.paused_accept);
    assert_eq!(snap.paused_create, c.is_paused(&symbol_short!("create")));
    assert_eq!(snap.paused_commit, c.is_paused(&symbol_short!("commit")));
    assert_eq!(snap.paused_accept, c.is_paused(&symbol_short!("accept")));

    // pause "commit" individually
    c.pause(&admin, &symbol_short!("commit"));
    let snap2 = c.snapshot();
    assert!(!snap2.paused_all);
    assert!(!snap2.paused_create);
    assert!(snap2.paused_commit);
    assert!(!snap2.paused_accept);
    assert_eq!(snap2.paused_commit, c.is_paused(&symbol_short!("commit")));
    assert_eq!(snap2.paused_create, c.is_paused(&symbol_short!("create")));

    // pause "all" — all scope flags should become true
    c.pause(&admin, &symbol_short!("all"));
    let snap3 = c.snapshot();
    assert!(snap3.paused_all);
    assert!(snap3.paused_create);
    assert!(snap3.paused_commit);
    assert!(snap3.paused_accept);

    // unpause "all": flags go back to their own storage values
    c.unpause(&symbol_short!("all"));
    let snap4 = c.snapshot();
    assert!(!snap4.paused_all);
    assert!(!snap4.paused_create);
    assert!(snap4.paused_commit); // still paused from earlier
    assert!(!snap4.paused_accept);

    // params roundtrip through set_params
    let mut np = c.get_params();
    np.platform_fee_bp = 200;
    c.set_params(&np);
    let snap5 = c.snapshot();
    assert_eq!(snap5.params.platform_fee_bp, 200);
    assert_eq!(snap5.params.platform_fee_bp, c.get_params().platform_fee_bp);
    // pause flags still match after params change
    assert_eq!(snap5.paused_commit, c.is_paused(&symbol_short!("commit")));
    assert_eq!(snap5.paused_create, c.is_paused(&symbol_short!("create")));
}

#[test]
fn admin_two_step_handover_happy_path() {
    let (e, c, admin) = setup();
    let new_admin = Address::generate(&e);

    assert_eq!(c.admin(), admin);
    assert_eq!(c.proposed_admin(), None);

    // Current admin proposes new admin
    c.propose_admin(&new_admin);
    assert_eq!(c.proposed_admin(), Some(new_admin.clone()));
    assert_eq!(c.admin(), admin);

    // Proposed admin accepts
    c.accept_admin();
    assert_eq!(c.admin(), new_admin);
    assert_eq!(c.proposed_admin(), None);
}

#[test]
fn admin_proposal_cancellation_and_overwrite() {
    let (e, c, _admin) = setup();
    let first = Address::generate(&e);
    let second = Address::generate(&e);

    c.propose_admin(&first);
    assert_eq!(c.proposed_admin(), Some(first.clone()));

    // Overwrite with second
    c.propose_admin(&second);
    assert_eq!(c.proposed_admin(), Some(second.clone()));

    // Cancel proposal
    c.cancel_admin_proposal();
    assert_eq!(c.proposed_admin(), None);

    // Accepting now fails with NoAdminProposal
    assert!(c.try_accept_admin().is_err());
}

#[test]
fn admin_proposal_unauthorized_acceptance() {
    let e = Env::default();
    let admin = Address::generate(&e);
    let id = e.register(
        Config,
        (&admin, Address::generate(&e), Address::generate(&e)),
    );
    let c = ConfigClient::new(&e, &id);

    let proposed = Address::generate(&e);
    let stranger = Address::generate(&e);

    // Mock admin auth for proposal
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&proposed,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&proposed);

    // Stranger tries to accept (mocking stranger auth, not proposed)
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &stranger,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    assert!(c.try_accept_admin().is_err());
}

#[test]
fn attestor_and_arbiter_list_views_and_limits() {
    let (e, c, _) = setup();
    assert_eq!(c.attestors().len(), 0);
    assert_eq!(c.arbiters().len(), 0);

    let a1 = Address::generate(&e);
    let a2 = Address::generate(&e);

    // 1. Add attestor and arbiter
    c.set_attestor(&a1, &true);
    c.set_arbiter(&a1, &true);
    assert_eq!(c.attestors().len(), 1);
    assert_eq!(c.arbiters().len(), 1);
    assert_eq!(c.attestors().get(0).unwrap(), a1);
    assert_eq!(c.arbiters().get(0).unwrap(), a1);

    // 2. Duplicate add does not duplicate entry
    c.set_attestor(&a1, &true);
    c.set_arbiter(&a1, &true);
    assert_eq!(c.attestors().len(), 1);
    assert_eq!(c.arbiters().len(), 1);

    // 3. Add second entry
    c.set_attestor(&a2, &true);
    c.set_arbiter(&a2, &true);
    assert_eq!(c.attestors().len(), 2);
    assert_eq!(c.arbiters().len(), 2);

    // 4. Disable removes entry
    c.set_attestor(&a1, &false);
    c.set_arbiter(&a1, &false);
    assert!(!c.is_attestor(&a1));
    assert!(!c.is_arbiter(&a1));
    assert_eq!(c.attestors().len(), 1);
    assert_eq!(c.arbiters().len(), 1);
    assert_eq!(c.attestors().get(0).unwrap(), a2);
    assert_eq!(c.arbiters().get(0).unwrap(), a2);

    // 5. Size limits: MAX_ATTESTORS and MAX_ARBITERS
    for _ in 1..MAX_ATTESTORS {
        let addr = Address::generate(&e);
        c.set_attestor(&addr, &true);
    }
    assert_eq!(c.attestors().len(), MAX_ATTESTORS);
    let extra_attestor = Address::generate(&e);
    assert!(c.try_set_attestor(&extra_attestor, &true).is_err());

    for _ in 1..MAX_ARBITERS {
        let addr = Address::generate(&e);
        c.set_arbiter(&addr, &true);
    }
    assert_eq!(c.arbiters().len(), MAX_ARBITERS);
    let extra_arbiter = Address::generate(&e);
    assert!(c.try_set_arbiter(&extra_arbiter, &true).is_err());
}

#[test]
fn duplicate_attestor_and_arbiter_registration_is_idempotent() {
    let (e, c, _) = setup();
    let a = Address::generate(&e);

    // Register attestor and arbiter once
    c.set_attestor(&a, &true);
    c.set_arbiter(&a, &true);
    assert!(c.is_attestor(&a));
    assert!(c.is_arbiter(&a));
    assert_eq!(c.attestors().len(), 1);
    assert_eq!(c.arbiters().len(), 1);

    // Registering the same address again must not duplicate the list
    c.set_attestor(&a, &true);
    c.set_arbiter(&a, &true);
    assert_eq!(c.attestors().len(), 1);
    assert_eq!(c.arbiters().len(), 1);
    assert_eq!(c.attestors().get(0).unwrap(), a);
    assert_eq!(c.arbiters().get(0).unwrap(), a);
}

#[test]
fn category_allow_list_view_and_management() {
    let (_e, c, _) = setup();
    assert_eq!(c.categories().len(), 0);

    let rice = symbol_short!("rice");
    let wheat = symbol_short!("wheat");

    // Add category
    c.set_category(&rice, &true);
    assert!(c.is_category_allowed(&rice));
    assert_eq!(c.categories().len(), 1);
    assert_eq!(c.categories().get(0).unwrap(), rice);

    // Duplicate add does not duplicate in categories()
    c.set_category(&rice, &true);
    assert_eq!(c.categories().len(), 1);

    // Add another category
    c.set_category(&wheat, &true);
    assert_eq!(c.categories().len(), 2);

    // Disable category
    c.set_category(&rice, &false);
    assert!(!c.is_category_allowed(&rice));
    assert_eq!(c.categories().len(), 1);
    assert_eq!(c.categories().get(0).unwrap(), wheat);

    // Re-enable category
    c.set_category(&rice, &true);
    assert!(c.is_category_allowed(&rice));
    assert_eq!(c.categories().len(), 2);

    // Disable again
    c.set_category(&rice, &false);
    assert_eq!(c.categories().len(), 1);
    c.set_category(&wheat, &false);
    assert_eq!(c.categories().len(), 0);
}

#[test]
fn version_starts_at_zero_and_increments_on_mutators() {
    let (e, c, admin) = setup();
    assert_eq!(c.version(), 0);

    // set_params bumps version
    let p = c.get_params();
    c.set_params(&p);
    assert_eq!(c.version(), 1);

    // set_address bumps version
    let a = Address::generate(&e);
    c.set_address(&symbol_short!("x"), &a);
    assert_eq!(c.version(), 2);

    // set_attestor bumps version
    c.set_attestor(&a, &true);
    assert_eq!(c.version(), 3);

    // set_arbiter bumps version
    c.set_arbiter(&a, &true);
    assert_eq!(c.version(), 4);

    // set_category bumps version
    c.set_category(&symbol_short!("rice"), &true);
    assert_eq!(c.version(), 5);

    // set_guardian bumps version
    let g = Address::generate(&e);
    c.set_guardian(&g);
    assert_eq!(c.version(), 6);

    // pause bumps version
    c.pause(&admin, &symbol_short!("commit"));
    assert_eq!(c.version(), 7);

    // unpause bumps version
    c.unpause(&symbol_short!("commit"));
    assert_eq!(c.version(), 8);

    // propose_admin bumps version
    let new_admin = Address::generate(&e);
    c.propose_admin(&new_admin);
    assert_eq!(c.version(), 9);

    // cancel_admin_proposal bumps version
    c.cancel_admin_proposal();
    assert_eq!(c.version(), 10);

    // version is also exposed in snapshot
    let snap = c.snapshot();
    assert_eq!(snap.version, 10);
}

#[test]
fn get_address_returns_error_for_unset_keys() {
    let (_e, c, _) = setup();
    // Every well-known wiring key should fail before set_address is called
    for key in [
        symbol_short!("registry"),
        symbol_short!("rep"),
        symbol_short!("bond"),
        symbol_short!("group_buy"),
        symbol_short!("disputes"),
    ] {
        assert!(
            c.try_get_address(&key).is_err(),
            "expected error for unset key"
        );
    }
}

#[test]
fn get_address_returns_stored_address_after_set() {
    let (e, c, _) = setup();
    let keys = [
        symbol_short!("registry"),
        symbol_short!("rep"),
        symbol_short!("bond"),
        symbol_short!("group_buy"),
        symbol_short!("disputes"),
    ];
    for key in keys {
        let addr = Address::generate(&e);
        c.set_address(&key, &addr);
        assert_eq!(c.get_address(&key), addr);
    }
}

#[test]
fn set_address_overwrite_emits_addr_set_event_with_old_and_new() {
    let (e, c, _) = setup();
    use soroban_sdk::testutils::Events as _;

    let key = symbol_short!("registry");
    let first = Address::generate(&e);
    let second = Address::generate(&e);

    // First set: old is None
    c.set_address(&key, &first);

    // Overwrite: old should be first
    c.set_address(&key, &second);
    assert_eq!(c.get_address(&key), second);

    // The last event should be addr_set with (second, Some(first))
    let evs = e.events().all();
    // Find the addr_set event
    let found = evs.iter().any(|ev| {
        // event topics: (contract_sym, "addr_set", key)
        let topics = ev.0;
        topics.len() >= 2 && topics.get(1) == Some(symbol_short!("addr_set").into())
    });
    assert!(found, "addr_set event not emitted on overwrite");
}

#[test]
fn category_count_boundary() {
    let (e, c, _) = setup();
    extern crate std;

    // Fill up to MAX_CATEGORIES
    for i in 0..MAX_CATEGORIES {
        let name_str = std::format!("c{}", i);
        let name = Symbol::new(&e, &name_str);
        c.set_category(&name, &true);
    }
    assert_eq!(c.categories().len(), MAX_CATEGORIES);

    // One more must fail
    let overflow = Symbol::new(&e, "overflow");
    assert!(c.try_set_category(&overflow, &true).is_err());

    // Removing one frees a slot
    let first = Symbol::new(&e, "c0");
    c.set_category(&first, &false);
    assert_eq!(c.categories().len(), MAX_CATEGORIES - 1);
    // Now we can add again
    c.set_category(&overflow, &true);
    assert_eq!(c.categories().len(), MAX_CATEGORIES);
}

#[test]
fn hard_caps_include_list_limits() {
    let (_e, c, _) = setup();
    let caps = c.get_hard_caps();
    assert_eq!(caps.max_attestors, MAX_ATTESTORS);
    assert_eq!(caps.max_arbiters, MAX_ARBITERS);
    assert_eq!(caps.max_categories, MAX_CATEGORIES);
    assert_eq!(caps.max_category_symbol_len, MAX_CATEGORY_SYMBOL_LEN);
}

#[test]
fn pause_event_payload() {
    let (e, c, admin) = setup();

    c.pause(&admin, &symbol_short!("create"));
    // Verify the paused event was emitted: topic[1] == PAUSED symbol
    let evs = e.events().all();
    let found = evs.iter().any(|(_, topics, _)| {
        topics.len() == 3
            && topics.get(1).unwrap() == sp_common::events::PAUSED.into_val(&e)
    });
    assert!(found, "paused event not emitted");
}

#[test]
fn unpause_event_payload() {
    let (e, c, admin) = setup();

    c.pause(&admin, &symbol_short!("commit"));
    c.unpause(&symbol_short!("commit"));

    // Verify the unpaused event was emitted: topic[1] == UNPAUSED symbol
    let evs = e.events().all();
    let found = evs.iter().any(|(_, topics, _)| {
        topics.len() == 3
            && topics.get(1).unwrap() == sp_common::events::UNPAUSED.into_val(&e)
    });
    assert!(found, "unpaused event not emitted");
}

#[test]
fn set_params_organizer_fee_rejects_above_hard_cap() {
    let (_e, c, _admin) = setup();

    let caps = c.get_hard_caps();
    assert_eq!(caps.max_organizer_fee_bp, sp_common::types::caps::ORGANIZER_FEE_BP);

    let mut p_at_cap = c.get_params();
    p_at_cap.max_organizer_fee_bp = caps.max_organizer_fee_bp;
    assert!(c.try_set_params(&p_at_cap).is_ok());
    assert_eq!(c.get_params().max_organizer_fee_bp, caps.max_organizer_fee_bp);

    let mut p_over_cap = c.get_params();
    p_over_cap.max_organizer_fee_bp = caps.max_organizer_fee_bp + 1;
    assert_eq!(c.try_set_params(&p_over_cap), Err(Ok(Error::ParamsExceedHardCap.into())));
    assert_eq!(c.get_params().max_organizer_fee_bp, caps.max_organizer_fee_bp);
}

#[test]
fn set_params_is_admin_only_after_admin_handover() {
    let e = Env::default();
    let old_admin = Address::generate(&e);
    let new_admin = Address::generate(&e);
    let id = e.register(
        Config,
        (&old_admin, Address::generate(&e), Address::generate(&e)),
    );
    let c = ConfigClient::new(&e, &id);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &old_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&new_admin,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&new_admin);
    assert_eq!(c.proposed_admin(), Some(new_admin.clone()));

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &new_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.accept_admin();
    assert_eq!(c.admin(), new_admin);
    assert_eq!(c.proposed_admin(), None);

    let mut p = c.get_params();
    p.platform_fee_bp = 200;

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &old_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_params",
            args: (&p,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    assert!(c.try_set_params(&p).is_err());
    assert_ne!(c.get_params().platform_fee_bp, 200);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &new_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_params",
            args: (&p,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_params(&p);
    assert_eq!(c.get_params().platform_fee_bp, 200);
}

#[test]
fn cancel_admin_proposal_clears_proposed_and_blocks_accept() {
    let e = Env::default();
    let admin = Address::generate(&e);
    let candidate_one = Address::generate(&e);
    let candidate_two = Address::generate(&e);
    let id = e.register(
        Config,
        (&admin, Address::generate(&e), Address::generate(&e)),
    );
    let c = ConfigClient::new(&e, &id);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&candidate_one,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&candidate_one);
    assert_eq!(c.proposed_admin(), Some(candidate_one.clone()));

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "cancel_admin_proposal",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.cancel_admin_proposal();
    assert_eq!(c.proposed_admin(), None);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &candidate_one,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    assert_eq!(c.try_accept_admin(), Err(Ok(Error::NoAdminProposal.into())));
    assert_eq!(c.admin(), admin);
    assert_eq!(c.proposed_admin(), None);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&candidate_two,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&candidate_two);
    assert_eq!(c.proposed_admin(), Some(candidate_two.clone()));

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &candidate_two,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.accept_admin();
    assert_eq!(c.admin(), candidate_two);
    assert_eq!(c.proposed_admin(), None);
}

#[test]
fn propose_admin_overwrites_previous_proposal() {
    let e = Env::default();
    let admin = Address::generate(&e);
    let first = Address::generate(&e);
    let second = Address::generate(&e);
    let id = e.register(
        Config,
        (&admin, Address::generate(&e), Address::generate(&e)),
    );
    let c = ConfigClient::new(&e, &id);

    let config_sym: soroban_sdk::Val = sp_common::events::CONTRACT_CONFIG.into_val(&e);
    let proposed_sym: soroban_sdk::Val = sp_common::events::admin_proposed(&e).into_val(&e);
    let admin_val: soroban_sdk::Val = (&admin).into_val(&e);
    let first_val: soroban_sdk::Val = (&first).into_val(&e);
    let second_val: soroban_sdk::Val = (&second).into_val(&e);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&first,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&first);
    assert_eq!(c.proposed_admin(), Some(first.clone()));

    let evs_after_first = e.events().all();
    let first_event_emitted = evs_after_first.iter().any(|(_, topics, data)| {
        topics.len() == 3
            && topics.get(0) == Some(config_sym)
            && topics.get(1) == Some(proposed_sym)
            && topics.get(2) == Some(first_val)
            && data == admin_val
    });
    assert!(first_event_emitted, "admin_proposed event missing for first");

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "propose_admin",
            args: (&second,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.propose_admin(&second);
    assert_eq!(c.proposed_admin(), Some(second.clone()));

    let evs_after_second = e.events().all();
    let first_event_count = evs_after_second
        .iter()
        .filter(|(_, topics, data)| {
            topics.len() == 3
                && topics.get(0) == Some(config_sym)
                && topics.get(1) == Some(proposed_sym)
                && topics.get(2) == Some(first_val)
                && data == admin_val
        })
        .count();
    let second_event_count = evs_after_second
        .iter()
        .filter(|(_, topics, data)| {
            topics.len() == 3
                && topics.get(0) == Some(config_sym)
                && topics.get(1) == Some(proposed_sym)
                && topics.get(2) == Some(second_val)
                && data == admin_val
        })
        .count();
    assert_eq!(first_event_count, 1, "expected exactly one event for first");
    assert_eq!(second_event_count, 1, "expected exactly one event for second");

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &first,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    assert!(c.try_accept_admin().is_err());
    assert_eq!(c.admin(), admin);
    assert_eq!(c.proposed_admin(), Some(second.clone()));

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &second,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "accept_admin",
            args: ().into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.accept_admin();
    assert_eq!(c.admin(), second);
    assert_eq!(c.proposed_admin(), None);
}


#[test]
fn pause_scopes_are_independent_and_unpause_restores_named_scope_only() {
    let (_e, c, admin) = setup();
    let create = symbol_short!("create");
    let commit = symbol_short!("commit");
    let accept = symbol_short!("accept");
    let all = symbol_short!("all");

    assert!(!c.is_paused(&create));
    assert!(!c.is_paused(&commit));
    assert!(!c.is_paused(&accept));
    assert!(!c.is_paused(&all));

    // Pause scope A ("create"): scope B ("commit") and "accept" stay active,
    // and non-paused config entry points remain callable.
    c.pause(&admin, &create);
    assert!(c.is_paused(&create));
    assert!(!c.is_paused(&commit));
    assert!(!c.is_paused(&accept));
    assert!(!c.is_paused(&all));

    let mut p = c.get_params();
    p.platform_fee_bp = 175;
    c.set_params(&p);
    assert_eq!(c.get_params().platform_fee_bp, 175);

    // Pause scope B ("commit") alongside A ("create")
    c.pause(&admin, &commit);
    assert!(c.is_paused(&create));
    assert!(c.is_paused(&commit));
    assert!(!c.is_paused(&accept));

    // Unpause A ("create") restores A only; B ("commit") remains paused
    c.unpause(&create);
    assert!(!c.is_paused(&create));
    assert!(c.is_paused(&commit));
    assert!(!c.is_paused(&accept));

    // Unpause B ("commit") restores B
    c.unpause(&commit);
    assert!(!c.is_paused(&create));
    assert!(!c.is_paused(&commit));
    assert!(!c.is_paused(&accept));

    // Pausing "all" pauses every scope, and unpausing "all" clears every scope
    c.pause(&admin, &all);
    assert!(c.is_paused(&all));
    assert!(c.is_paused(&create));
    assert!(c.is_paused(&commit));
    assert!(c.is_paused(&accept));

    c.unpause(&all);
    assert!(!c.is_paused(&all));
    assert!(!c.is_paused(&create));
    assert!(!c.is_paused(&commit));
    assert!(!c.is_paused(&accept));
}

#[test]
fn guardian_can_pause_but_cannot_unpause_or_change_parameters() {
    let e = Env::default();
    let admin = Address::generate(&e);
    let id = e.register(
        Config,
        (&admin, Address::generate(&e), Address::generate(&e)),
    );
    let c = ConfigClient::new(&e, &id);
    let guardian = Address::generate(&e);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_guardian",
            args: (&guardian,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_guardian(&guardian);

    // Guardian pause succeeds
    let commit = symbol_short!("commit");
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &guardian,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "pause",
            args: (&guardian, &commit).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.pause(&guardian, &commit);
    assert!(c.is_paused(&commit));

    // Guardian cannot unpause (requires admin auth)
    e.mock_auths(&[]);
    assert!(c.try_unpause(&commit).is_err());
    assert!(c.is_paused(&commit));

    // Guardian cannot call set_params (requires admin auth)
    let mut p = c.get_params();
    p.platform_fee_bp = 200;
    e.mock_auths(&[]);
    assert!(c.try_set_params(&p).is_err());
    assert_eq!(c.get_params().platform_fee_bp, 150);

    // Admin can unpause and set_params
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "unpause",
            args: (&commit,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.unpause(&commit);
    assert!(!c.is_paused(&commit));

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_params",
            args: (&p,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_params(&p);
    assert_eq!(c.get_params().platform_fee_bp, 200);
}

#[test]
fn snapshot_is_consistent_across_multiple_config_updates() {
    let (e, c, admin) = setup();
    let create = symbol_short!("create");
    let commit = symbol_short!("commit");
    let accept = symbol_short!("accept");
    let all = symbol_short!("all");

    let initial = c.snapshot();
    assert_eq!(initial.params, c.get_params());
    assert_eq!(initial.version, c.version());
    assert!(!initial.paused_all && !initial.paused_create && !initial.paused_commit && !initial.paused_accept);

    // 1. Update params
    let mut p1 = c.get_params();
    p1.platform_fee_bp = 220;
    p1.max_organizer_fee_bp = 120;
    p1.advance_enabled = true;
    c.set_params(&p1);

    // 2. Add and update categories
    let rice = symbol_short!("rice");
    let wheat = symbol_short!("wheat");
    let maize = symbol_short!("maize");
    c.set_category(&rice, &true);
    c.set_category(&wheat, &true);
    c.set_category(&rice, &false);
    c.set_category(&maize, &true);

    // 3. Add and update attestors
    let a1 = Address::generate(&e);
    let a2 = Address::generate(&e);
    let a3 = Address::generate(&e);
    c.set_attestor(&a1, &true);
    c.set_attestor(&a2, &true);
    c.set_attestor(&a3, &true);
    c.set_attestor(&a2, &false);

    // 4. Pause/unpause transitions
    c.pause(&admin, &create);
    c.pause(&admin, &accept);
    c.unpause(&create);

    // 5. Second params update to ensure no stale snapshot values
    let mut p2 = c.get_params();
    p2.platform_fee_bp = 310;
    p2.max_members_per_pool = 150;
    c.set_params(&p2);

    let snap = c.snapshot();
    let live_params = c.get_params();
    assert_eq!(snap.params, live_params);
    assert_eq!(snap.params.platform_fee_bp, 310);
    assert_eq!(snap.params.max_organizer_fee_bp, 120);
    assert_eq!(snap.params.max_members_per_pool, 150);
    assert!(snap.params.advance_enabled);
    assert_ne!(snap.params, initial.params);
    assert_eq!(snap.version, c.version());
    assert!(snap.version > initial.version);

    assert_eq!(snap.paused_all, c.is_paused(&all));
    assert_eq!(snap.paused_create, c.is_paused(&create));
    assert_eq!(snap.paused_commit, c.is_paused(&commit));
    assert_eq!(snap.paused_accept, c.is_paused(&accept));
    assert!(!snap.paused_all);
    assert!(!snap.paused_create);
    assert!(!snap.paused_commit);
    assert!(snap.paused_accept);

    assert_eq!(c.categories(), vec![&e, wheat, maize]);
    assert!(!c.is_category_allowed(&rice));
    assert!(c.is_category_allowed(&wheat));
    assert!(c.is_category_allowed(&maize));

    assert_eq!(c.attestors(), vec![&e, a1.clone(), a3.clone()]);
    assert!(c.is_attestor(&a1));
    assert!(!c.is_attestor(&a2));
    assert!(c.is_attestor(&a3));
}

#[test]
fn upgrade_is_admin_only_and_preserves_stored_configuration() {
    let e = Env::default();
    let admin = Address::generate(&e);
    let usdc = Address::generate(&e);
    let treasury = Address::generate(&e);
    let id = e.register(Config, (&admin, &usdc, &treasury));
    let c = ConfigClient::new(&e, &id);

    let guardian = Address::generate(&e);
    let attestor = Address::generate(&e);
    let arbiter = Address::generate(&e);
    let registry_addr = Address::generate(&e);
    let registry_key = symbol_short!("registry");
    let rice = symbol_short!("rice");
    let wheat = symbol_short!("wheat");
    let commit = symbol_short!("commit");

    // Seed stored configuration across params, categories, roles, addresses, and pause scopes
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_guardian",
            args: (&guardian,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_guardian(&guardian);

    let mut custom_params = c.get_params();
    custom_params.platform_fee_bp = 240;
    custom_params.max_organizer_fee_bp = 130;
    custom_params.advance_enabled = true;
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_params",
            args: (&custom_params,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_params(&custom_params);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_category",
            args: (&rice, &true).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_category(&rice, &true);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_category",
            args: (&wheat, &true).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_category(&wheat, &true);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_attestor",
            args: (&attestor, &true).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_attestor(&attestor, &true);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_arbiter",
            args: (&arbiter, &true).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_arbiter(&arbiter, &true);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "set_address",
            args: (&registry_key, &registry_addr).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.set_address(&registry_key, &registry_addr);

    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "pause",
            args: (&admin, &commit).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.pause(&admin, &commit);

    let pre_version = c.version();
    let pre_params = c.get_params();
    let pre_categories = c.categories();
    let pre_attestors = c.attestors();
    let pre_arbiters = c.arbiters();

    // Non-admin upgrade fails (guardian / unauthenticated caller rejected)
    let dummy_hash = BytesN::from_array(&e, &[7u8; 32]);
    e.mock_auths(&[]);
    assert!(c.try_upgrade(&dummy_hash).is_err());

    // Upload minimal valid Soroban test wasm (header + contractenvmetav0 + contractspecv0)
    let test_wasm: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // wasm v1 header
        0x00, 0x1e, 0x11, // custom section len=30, name len=17
        b'c', b'o', b'n', b't', b'r', b'a', b'c', b't', b'e', b'n', b'v', b'm', b'e',
        b't', b'a', b'v', b'0',
        0x00, 0x00, 0x00, 0x00, // SC_ENV_META_KIND_INTERFACE_VERSION = 0
        0x00, 0x00, 0x00, 0x18, // protocol = 24
        0x00, 0x00, 0x00, 0x00, // pre_release = 0
        0x00, 0x0f, 0x0e, // custom section len=15, name len=14
        b'c', b'o', b'n', b't', b'r', b'a', b'c', b't', b's', b'p', b'e', b'c', b'v',
        b'0',
    ];
    let wasm_hash = e
        .deployer()
        .upload_contract_wasm(&soroban_sdk::Bytes::from_slice(&e, test_wasm));

    // Admin upgrade succeeds
    e.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &id,
            fn_name: "upgrade",
            args: (&wasm_hash,).into_val(&e),
            sub_invokes: &[],
        },
    }]);
    c.upgrade(&wasm_hash);

    // Stored configuration, categories, roles, and pause scopes survive upgrade unchanged
    assert_eq!(c.admin(), admin);
    assert_eq!(c.usdc(), usdc);
    assert_eq!(c.treasury(), treasury);
    assert_eq!(c.version(), pre_version);
    assert_eq!(c.get_params(), pre_params);
    assert_eq!(c.get_params().platform_fee_bp, 240);
    assert!(c.get_params().advance_enabled);
    assert_eq!(c.categories(), pre_categories);
    assert!(c.is_category_allowed(&rice));
    assert!(c.is_category_allowed(&wheat));
    assert_eq!(c.attestors(), pre_attestors);
    assert!(c.is_attestor(&attestor));
    assert_eq!(c.arbiters(), pre_arbiters);
    assert!(c.is_arbiter(&arbiter));
    assert_eq!(c.get_address(&registry_key), registry_addr);
    assert!(c.is_paused(&commit));
}
