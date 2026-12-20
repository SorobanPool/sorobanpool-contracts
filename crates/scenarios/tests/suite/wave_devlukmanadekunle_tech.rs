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

/// Terms whose tiers start at `tiers[0].0` (the MOQ) with the given (min units, price) pairs.
fn create_with_tiers(c: &Ctx, tiers: &[(u32, i128)]) -> Result<u64, Option<u32>> {
    let mut terms = c.terms();
    terms.moq = tiers[0].0;
    let mut vector = SorobanVec::new(&c.env);
    for &(min_units, unit_price) in tiers {
        vector.push_back(Tier {
            min_units,
            unit_price,
        });
    }
    terms.tiers = vector;
    match c.gb.try_create_pool(
        &c.organizer,
        &terms,
        &h(&c.env, 7),
        &0,
        &None,
        &(c.now() + 3 * DAY),
    ) {
        Ok(Ok(id)) => Ok(id),
        other => Err(code!(other)),
    }
}

fn five_tiers() -> [(u32, i128); 5] {
    [
        (100, USDC),
        (150, USDC * 95 / 100),
        (200, USDC * 90 / 100),
        (300, USDC * 85 / 100),
        (400, USDC * 80 / 100),
    ]
}

#[test]
fn a_pool_with_the_maximum_five_tiers_is_accepted_and_prices_every_tier() {
    let c = setup();
    let tiers = five_tiers();
    let pool = create_with_tiers(&c, &tiers).expect("five tiers is the maximum and must be valid");
    assert_eq!(c.gb.pool(&pool).terms.tiers.len(), 5);

    // Walk the pool across every tier boundary: 100, 150, 200, 300, 400 units.
    for (add, expected_total, index) in [
        (100u32, 100u32, 0u32),
        (50, 150, 1),
        (50, 200, 2),
        (100, 300, 3),
        (100, 400, 4),
    ] {
        c.gb.commit(&c.trader(), &pool, &add);
        assert_eq!(c.gb.pool(&pool).total_units, expected_total);
        assert_eq!(c.gb.current_tier(&pool), (index, tiers[index as usize].1));
    }

    // Closing at 400 units settles the whole pool at the last tier's price.
    c.advance(3 * DAY);
    c.gb.close(&pool);
    assert_eq!(c.gb.pool(&pool).final_price, tiers[4].1);
}

#[test]
fn a_sixth_tier_is_rejected() {
    let c = setup();
    let six = [
        (100, USDC),
        (150, USDC * 95 / 100),
        (200, USDC * 90 / 100),
        (250, USDC * 87 / 100),
        (300, USDC * 85 / 100),
        (400, USDC * 80 / 100),
    ];
    assert_eq!(
        create_with_tiers(&c, &six),
        Err(Some(group_buy::Error::BadTerms as u32))
    );
    // Five of them are fine, so the limit is exactly five.
    assert!(create_with_tiers(&c, &six[..5]).is_ok());
}

use soroban_sdk::Address as SorobanAddress;

const CPU_LIMIT: u64 = 400_000_000;
const MEM_LIMIT: u64 = 41_943_040;

/// Runs `f` and fails if it used more than `pct` percent of the per-transaction limits.
fn measured<R>(c: &Ctx, label: &str, pct: u64, f: impl FnOnce() -> R) -> R {
    let mut budget = c.env.cost_estimate().budget();
    budget.reset_tracker();
    let result = f();
    let (cpu, mem) = (budget.cpu_instruction_cost(), budget.memory_bytes_cost());
    assert!(cpu < CPU_LIMIT * pct / 100, "{label} cpu {cpu} over {pct}%");
    assert!(mem < MEM_LIMIT * pct / 100, "{label} mem {mem} over {pct}%");
    result
}

#[test]
fn a_full_pool_with_a_shortfall_allocates_settles_and_refunds_within_budget() {
    let c = setup();
    c.env.cost_estimate().budget().reset_unlimited();
    let max_members = c.cfg.get_params().max_members_per_pool as usize;
    let pool = c.pool(100);
    let members: std::vec::Vec<SorobanAddress> = (0..max_members).map(|_| c.trader()).collect();
    for member in &members {
        c.gb.commit(member, &pool, &2);
    }
    // The pool is full: one more member is turned away.
    assert_eq!(
        code!(c.gb.try_commit(&c.trader(), &pool, &2)),
        Some(group_buy::Error::TooManyMembers as u32)
    );

    c.advance(3 * DAY);
    c.gb.close(&pool);
    let ordered = 2 * max_members as u32;
    c.deliver(pool, ordered - 1); // one unit short, so allocation has to page through everyone

    // Allocation in pages of 25 members stays well inside the limits.
    let mut pages = 0;
    while !measured(&c, "allocate_shortfall(25)", 80, || {
        c.gb.allocate_shortfall(&pool, &25)
    }) {
        pages += 1;
        assert!(pages <= max_members / 25, "allocation did not finish");
    }
    let allocated: u32 = members
        .iter()
        .map(|m| c.gb.allocated_units_of(&pool, m))
        .sum();
    assert_eq!(allocated, ordered - 1);

    c.advance(48 * 3600);
    measured(&c, "settle", 50, || c.gb.settle(&pool));

    // Keeper pages pay everyone and leave nothing behind.
    let mut visited = 0;
    while visited < max_members {
        visited += measured(&c, "push_refunds(25)", 80, || c.gb.push_refunds(&pool, &25)) as usize;
    }
    c.gb.sweep_dust(&pool);
    assert_eq!(c.bal(&c.gb.address), 0);
}
