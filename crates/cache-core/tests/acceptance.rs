use std::{
    io::Cursor as Reader,
    sync::Arc,
    time::{Duration, Instant},
};

use cache_core::*;

fn policy(id: &str) -> &'static PolicySpec {
    policies().iter().find(|p| p.id == id).unwrap()
}

fn geometry(capacity: u64, block_size: u64, ways: usize) -> Geometry {
    Config {
        capacity,
        block_size,
        ways,
        ..Config::default()
    }
    .validate()
    .unwrap()
}

fn default_geometry() -> Geometry {
    Config::default().validate().unwrap()
}

fn workload(id: &str, args: &[&str], geometry: Geometry) -> Vec<u64> {
    workloads()
        .iter()
        .find(|w| w.id == id)
        .unwrap()
        .generate(args, geometry)
        .unwrap()
        .addresses
}

fn run(geometry: Geometry, addresses: &[u64], left: &str, right: Option<&str>) -> Experiment {
    Experiment::run(geometry, addresses, policy(left), right.map(policy)).unwrap()
}

fn assert_totals(track: &Track, hits: u32, misses: u32) {
    assert_eq!(
        track.final_totals(),
        Totals { hits, misses },
        "{}",
        track.policy().id
    );
}

const A: u64 = 0;
const B: u64 = 4;
const C: u64 = 8;
const D: u64 = 12;

#[test]
fn a1_reuse_protection_benefit() {
    let result = run(
        geometry(8, 4, 2),
        &[A, A, B, C, A],
        "lru",
        Some("protected-lru"),
    );
    let right = result.right.as_ref().unwrap();
    assert_eq!(result.left.step(4).unwrap().evicted_block(), Some(0));
    assert_eq!(right.step(4).unwrap().evicted_block(), Some(1));
    assert_eq!(result.first_eviction_difference, Some(4));
    assert_eq!(result.next_hit_difference(0), Some(5));
    assert_eq!(result.previous_hit_difference(5), None);
    assert_eq!(result.previous_hit_difference(6), Some(5));
    assert_eq!(result.left.next_miss(1), Some(3));
    assert_eq!(result.left.previous_miss(3), Some(1));
    assert_eq!(right.previous_miss(5), Some(4));
    assert_totals(&result.left, 1, 4);
    assert_totals(right, 2, 3);
}

#[test]
fn a2_protection_can_keep_a_cold_block() {
    let result = run(
        geometry(8, 4, 2),
        &[A, A, B, C, B, C],
        "lru",
        Some("protected-lru"),
    );
    let right = result.right.as_ref().unwrap();
    assert_totals(&result.left, 3, 3);
    assert_totals(right, 1, 5);
    let mut cursor = right.cursor();
    right.seek(&mut cursor, 6).unwrap();
    assert_eq!(
        cursor.way(0, 0),
        WayState {
            block: Some(0),
            metadata: "P".into()
        }
    );
}

#[test]
fn a3_all_protected_falls_back_to_lru_and_clears_protection() {
    let result = run(geometry(8, 4, 2), &[A, A, B, B, C], "protected-lru", None);
    let track = &result.left;
    let mut cursor = track.cursor();
    track.seek(&mut cursor, 4).unwrap();
    assert_eq!(
        (cursor.way(0, 0).metadata, cursor.way(0, 1).metadata),
        ("P".into(), "P".into())
    );
    track.seek(&mut cursor, 5).unwrap();
    assert_eq!(track.step(5).unwrap().evicted_block(), Some(0));
    assert_eq!(
        cursor.way(0, 0),
        WayState {
            block: Some(2),
            metadata: "".into()
        }
    );
    assert_eq!(
        cursor.way(0, 1),
        WayState {
            block: Some(1),
            metadata: "".into()
        }
    );
}

#[test]
fn a4_fifo_hits_do_not_update_insertion_order() {
    let result = run(geometry(8, 4, 2), &[A, B, A, C, A], "fifo", Some("lru"));
    let right = result.right.as_ref().unwrap();
    assert_eq!(result.left.step(4).unwrap().evicted_block(), Some(0));
    assert_eq!(right.step(4).unwrap().evicted_block(), Some(1));
    assert_totals(&result.left, 1, 4);
    assert_totals(right, 2, 3);
}

#[test]
fn a5_eviction_difference_without_hit_difference() {
    let result = run(geometry(8, 4, 2), &[A, A, A, B, B, C], "lfu", Some("lru"));
    let right = result.right.as_ref().unwrap();
    assert_eq!(result.left.step(6).unwrap().evicted_block(), Some(1));
    assert_eq!(right.step(6).unwrap().evicted_block(), Some(0));
    assert_eq!(result.first_eviction_difference, Some(6));
    assert_eq!(result.next_hit_difference(0), None);
    assert_totals(&result.left, 3, 3);
    assert_totals(right, 3, 3);
}

#[test]
fn a6_lfu_lru_tiebreak_and_counter_reset() {
    let result = run(
        geometry(8, 4, 2),
        &[A, A, B, B, B, C, C, C, A, D],
        "lfu",
        None,
    );
    assert_eq!(result.left.step(9).unwrap().evicted_block(), Some(1));
    let mut cursor = result.left.cursor();
    result.left.seek(&mut cursor, 9).unwrap();
    assert_eq!(
        cursor.way(0, result.left.step(9).unwrap().way()).metadata,
        "cnt=1"
    );
    assert_eq!(result.left.step(10).unwrap().evicted_block(), Some(0));
}

const BUILTINS: [&str; 6] = [
    "fifo",
    "lru",
    "lfu",
    "random",
    "protected-lru",
    "aging-protected-lru",
];

#[test]
fn a7_direct_mapping_and_block_offsets() {
    let geometry = geometry(16, 4, 1);
    let reference = run(geometry, &[0, 1, 16, 0], "fifo", None);
    assert_eq!(
        geometry.split(1),
        AddressParts {
            block: 0,
            set: 0,
            tag: 0,
            offset: 1
        }
    );
    assert_eq!(
        geometry.split(16),
        AddressParts {
            block: 4,
            set: 0,
            tag: 1,
            offset: 0
        }
    );
    assert_eq!(
        reference
            .left
            .steps()
            .iter()
            .map(Step::is_hit)
            .collect::<Vec<_>>(),
        [false, true, false, false]
    );
    for id in BUILTINS {
        let result = run(geometry, &[0, 1, 16, 0], id, None);
        for (a, b) in result.left.steps().iter().zip(reference.left.steps()) {
            assert_eq!((a.access, a.event, a.totals), (b.access, b.event, b.totals));
        }
    }
}

#[test]
fn a8_replacement_is_local_to_the_addressed_group() {
    for id in BUILTINS {
        let result = run(geometry(16, 4, 2), &[0, 4, 8, 16], id, None);
        let track = &result.left;
        let fourth = track.step(4).unwrap();
        assert_eq!(fourth.access.set, 0);
        assert!(matches!(fourth.evicted_block(), Some(0 | 2)));
        let mut cursor = track.cursor();
        track.seek(&mut cursor, 4).unwrap();
        assert_eq!(cursor.way(1, 0).block, Some(1));
    }
}

#[test]
fn a9_belady_anomaly_uses_two_valid_capacities() {
    let addresses = [1, 2, 3, 4, 1, 2, 5, 1, 2, 3, 4, 5];
    for (ways, fifo, lru) in [(3, 9, 10), (4, 10, 8)] {
        let geometry = geometry(ways as u64, 1, ways);
        assert_eq!(geometry.sets(), 1);
        let result = run(geometry, &addresses, "fifo", Some("lru"));
        assert_totals(&result.left, 12 - fifo, fifo);
        assert_totals(&result.right.unwrap(), 12 - lru, lru);
    }
}

fn check_workload(geometry: Geometry, id: &str, args: &[&str], expected: &[(&str, u32, u32)]) {
    let addresses = workload(id, args, geometry);
    for &(policy, hits, misses) in expected {
        assert_totals(&run(geometry, &addresses, policy, None).left, hits, misses);
    }
}

#[test]
fn b1_sequential_scan() {
    check_workload(
        default_geometry(),
        "scan",
        &["0", "4096", "1"],
        &BUILTINS.map(|p| (p, 3840, 256)),
    );
}

#[test]
fn b2_working_set_fits() {
    check_workload(
        geometry(128, 16, 8),
        "cycle",
        &["8", "100", "16"],
        &BUILTINS.map(|p| (p, 792, 8)),
    );
}

#[test]
fn b3_working_set_exceeds_fully_associative_cache() {
    check_workload(
        geometry(128, 16, 8),
        "cycle",
        &["9", "100", "16"],
        &[
            ("fifo", 0, 900),
            ("lru", 0, 900),
            ("lfu", 0, 900),
            ("protected-lru", 0, 900),
            ("aging-protected-lru", 0, 900),
            ("random", 703, 197),
        ],
    );
}

#[test]
fn b4_one_group_thrashes() {
    check_workload(
        default_geometry(),
        "cycle",
        &["9", "100", "16"],
        &[
            ("fifo", 594, 306),
            ("lru", 594, 306),
            ("lfu", 594, 306),
            ("protected-lru", 594, 306),
            ("aging-protected-lru", 594, 306),
            ("random", 694, 206),
        ],
    );
}

#[test]
fn b5_row_major_matrix() {
    check_workload(
        geometry(1024, 16, 2),
        "matrix",
        &["64", "64", "4", "0", "行优先"],
        &BUILTINS.map(|p| (p, 3072, 1024)),
    );
}

#[test]
fn b6_column_major_matrix() {
    check_workload(
        geometry(1024, 16, 2),
        "matrix",
        &["64", "64", "4", "0", "列优先"],
        &[
            ("fifo", 0, 4096),
            ("lru", 0, 4096),
            ("lfu", 0, 4096),
            ("protected-lru", 0, 4096),
            ("aging-protected-lru", 0, 4096),
        ],
    );
}

#[test]
fn b7_scan_resistance() {
    check_workload(
        default_geometry(),
        "hot-scan",
        &["4", "2", "8", "100"],
        &[
            ("fifo", 400, 1200),
            ("lru", 400, 1200),
            ("lfu", 796, 804),
            ("protected-lru", 796, 804),
            ("aging-protected-lru", 796, 804),
        ],
    );
}

#[test]
fn b8_phase_switch() {
    check_workload(
        default_geometry(),
        "phases",
        &["2", "100"],
        &[
            ("fifo", 796, 12),
            ("lru", 796, 12),
            ("lfu", 4, 804),
            ("protected-lru", 4, 804),
            ("aging-protected-lru", 776, 32),
        ],
    );
}

fn state(cursor: &Cursor) -> Vec<WayState> {
    (0..4)
        .flat_map(|group| (0..2).map(move |way| cursor.way(group, way)))
        .collect()
}

#[test]
fn c1_deterministic_replay_including_checkpoint_boundaries() {
    let geometry = default_geometry();
    let addresses = workload("random-hot", &["100000", "8", "0.8", "128"], geometry);
    let first = run(geometry, &addresses, "random", Some("lru"));
    let second = run(geometry, &addresses, "random", Some("lru"));
    for (a, b) in [
        (&first.left, &second.left),
        (
            first.right.as_ref().unwrap(),
            second.right.as_ref().unwrap(),
        ),
    ] {
        assert_eq!(a.steps(), b.steps());
        let checkpoints = [0, 1, 1023, 1024, 1025, 2137, 65536, 99999, 100000];
        let mut straight = a.cursor();
        let mut expected = Vec::new();
        for step in 0..=first.len() {
            a.seek(&mut straight, step).unwrap();
            if checkpoints.contains(&step) {
                expected.push((step, state(&straight), straight.recent_groups().to_vec()));
            }
        }
        let mut jumping = b.cursor();
        for (step, ways, groups) in expected.into_iter().rev() {
            b.seek(&mut jumping, step).unwrap();
            assert_eq!(state(&jumping), ways);
            assert_eq!(jumping.recent_groups(), groups);
            if step < first.len() {
                b.seek(&mut jumping, step + 1).unwrap();
                let step_record = b.step(step + 1).unwrap();
                assert_eq!(
                    jumping.way(step_record.access.set, step_record.way()).block,
                    Some(step_record.access.block)
                );
            }
        }
    }
    // The first replacement draws after both fills and hits were processed without drawing.
    let result = run(geometry, &[0, 0, 64, 64, 128, 192], "random", None);
    assert_eq!(result.left.step(5).unwrap().way(), 1);
    assert_eq!(result.left.step(6).unwrap().way(), 0);
}

#[test]
fn c2_generator_registry_is_deterministic_and_round_trips() {
    let geometry = default_geometry();
    for generator in workloads() {
        let args: Vec<_> = generator
            .parameters
            .iter()
            .map(|p| p.default_value(geometry))
            .collect();
        let a = generator.generate(&args, geometry).unwrap();
        let b = generator.generate(&args, geometry).unwrap();
        assert_eq!(a.addresses, b.addresses, "{}", generator.id);
        let mut bytes = Vec::new();
        write_sequence(&mut bytes, &a.addresses).unwrap();
        let imported = read_sequence(Reader::new(bytes)).unwrap();
        assert_eq!(imported, a.addresses);
        assert_eq!(
            run(geometry, &a.addresses, "random", None).left.steps(),
            run(geometry, &imported, "random", None).left.steps()
        );
    }
    assert_eq!(
        workload("matrix", &["2", "3", "4", "8", "列优先"], geometry),
        [8, 20, 12, 24, 16, 28]
    );
    assert_eq!(workload("scan", &["3", "9", "4"], geometry), [3, 7, 11]);
    assert_eq!(
        workload("scan", &["0xFFFFFFFFFFFFFFFF", "1", "1"], geometry),
        [u64::MAX]
    );
}

#[test]
fn c3_statistics_and_residency_invariants() {
    let geometry = default_geometry();
    for generator in workloads() {
        let params: Vec<_> = generator
            .parameters
            .iter()
            .map(|p| p.default_value(geometry))
            .collect();
        let sequence = generator.generate(&params, geometry).unwrap().addresses;
        for policy in BUILTINS {
            let run = run(geometry, &sequence, policy, None);
            let track = &run.left;
            let mut cursor = track.cursor();
            for record in track.steps() {
                let step = record.access.step;
                assert_eq!(record.totals.accesses(), step);
                track.seek(&mut cursor, step).unwrap();
                for group in 0..geometry.sets() {
                    let first = cursor.way(group, 0).block;
                    let second = cursor.way(group, 1).block;
                    assert!(second.is_none() || first != second);
                    for block in [first, second].into_iter().flatten() {
                        assert_eq!(block % geometry.sets(), group);
                    }
                }
            }
        }
    }
}

#[cfg(feature = "test-policies")]
#[test]
fn c4_c5_registered_extensions_and_invalid_victim() {
    let geometry = geometry(8, 4, 2);
    let sequence = [A, A, B, C, A, D];
    let track = run(geometry, &sequence, "always-zero", Some("lru"));
    assert!(
        track
            .left
            .steps()
            .iter()
            .filter(|s| s.evicted_block().is_some())
            .all(|s| s.way() == 0)
    );
    let error = Experiment::run(
        geometry,
        sequence.as_slice(),
        policy("lru"),
        Some(policy("invalid-victim")),
    )
    .err()
    .unwrap();
    assert_eq!(
        error,
        RunError::InvalidVictim {
            policy: "invalid-victim",
            step: 4,
            way: 2,
            ways: 2
        }
    );
    assert_eq!(
        error.to_string(),
        "策略 invalid-victim 在第 4 步返回越界路号 2（共 2 路）"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "C6 is a release-build performance target")]
fn c6_million_accesses_and_bounded_navigation() {
    let geometry = default_geometry();
    let addresses: Arc<[u64]> =
        workload("random-hot", &["1000000", "8", "0.8", "128"], geometry).into();
    for (left, right) in [
        ("random", None),
        ("random", Some("lru")),
        ("aging-protected-lru", Some("lru")),
    ] {
        let start = Instant::now();
        let result = Experiment::run(
            geometry,
            Arc::clone(&addresses),
            policy(left),
            right.map(policy),
        )
        .unwrap();
        let elapsed = start.elapsed();
        println!("{left} + {}: {elapsed:?}", right.unwrap_or("single"));
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
        let mut left = result.left.cursor();
        let mut right = result.right.as_ref().map(Track::cursor);
        let mut worst = Duration::ZERO;
        for step in [0, 999_423, 213_941, 1023, 654_335, 1_000_000, 0] {
            let start = Instant::now();
            result.left.seek(&mut left, step).unwrap();
            if let Some((track, cursor)) = result.right.as_ref().zip(right.as_mut()) {
                track.seek(cursor, step).unwrap();
            }
            worst = worst.max(start.elapsed());
        }
        println!("worst jump: {worst:?}");
        assert!(worst < Duration::from_millis(16), "{worst:?}");
    }
}

#[test]
fn c7_actionable_input_errors_and_limits() {
    let geometry = default_geometry();
    assert!(matches!(parse_manual(" , \n"), Err(SequenceError::Empty)));
    assert!(
        matches!(parse_manual("0, 0xGG, 4"), Err(SequenceError::ManualAddress { index: 2, value }) if value == "0xGG")
    );
    assert!(matches!(
        parse_manual("18446744073709551616"),
        Err(SequenceError::ManualAddress { index: 1, .. })
    ));
    assert_eq!(
        parse_manual("0xFFFFFFFFFFFFFFFF, 0\n1").unwrap(),
        [u64::MAX, 0, 1]
    );
    assert!(matches!(
        parse_manual(&"0 ".repeat(10_001)),
        Err(SequenceError::ManualLimit)
    ));
    assert_eq!(
        read_sequence(Reader::new(" # 注释\n\n 0x2 \n 3\n")).unwrap(),
        [2, 3]
    );
    assert!(
        matches!(read_sequence(Reader::new("# comment\n\n0xGG")), Err(SequenceError::FileAddress { line: 3, value }) if value == "0xGG")
    );
    assert!(
        matches!(read_sequence(Reader::new("0\n".repeat(MAX_ACCESSES + 1))), Err(SequenceError::FileLimit { line }) if line == MAX_ACCESSES + 1)
    );
    assert!(matches!(
        Experiment::run(geometry, &[][..], policy("lru"), None),
        Err(RunError::Empty)
    ));
    for (config, field) in [
        (
            Config {
                block_size: 3,
                ..Config::default()
            },
            ConfigField::BlockSize,
        ),
        (
            Config {
                ways: 0,
                ..Config::default()
            },
            ConfigField::Ways,
        ),
        (
            Config {
                ways: 3,
                ..Config::default()
            },
            ConfigField::Capacity,
        ),
        (
            Config {
                capacity: 96,
                ..Config::default()
            },
            ConfigField::Capacity,
        ),
    ] {
        assert_eq!(config.validate().unwrap_err().field, field);
    }
    let scan = workloads().iter().find(|w| w.id == "scan").unwrap();
    assert_eq!(
        scan.generate(&["0", "9", "0"], geometry)
            .unwrap_err()
            .parameter,
        Some(2)
    );
    assert!(scan.generate(&["0", "1000001", "1"], geometry).is_err());
    assert!(
        scan.generate(&["0xffffffffffffffff", "2", "1"], geometry)
            .is_err()
    );
}

#[test]
fn zero_protection_matches_lru() {
    let geometry = default_geometry();
    let addresses = workload("random-hot", &["8192", "8", "0.8", "128"], geometry);
    for clock in [DecayClock::GlobalAccesses, DecayClock::SetReplacements] {
        let options = AgingOptions::new(0., 20., clock).unwrap();
        let experiment = Experiment::run_with_aging(
            geometry,
            addresses.as_slice(),
            policy("aging-protected-lru"),
            Some(policy("lru")),
            options,
        )
        .unwrap();
        let right = experiment.right.unwrap();
        for (a, b) in experiment.left.steps().iter().zip(right.steps()) {
            assert_eq!((a.event, a.totals), (b.event, b.totals));
        }
    }
}

#[test]
fn aging_replay_preserves_evictions_and_decaying_metadata() {
    let geometry = default_geometry();
    let addresses = workload("random-hot", &["4096", "8", "0.8", "128"], geometry);
    for clock in [DecayClock::GlobalAccesses, DecayClock::SetReplacements] {
        let options = AgingOptions::new(10., 7., clock).unwrap();
        let replay = || {
            Experiment::run_with_aging(
                geometry,
                addresses.as_slice(),
                policy("aging-protected-lru"),
                None,
                options,
            )
            .unwrap()
            .left
        };
        let track = replay();
        assert_eq!(track.steps(), replay().steps());
        let mut sequential = track.cursor();
        let checkpoints = [0, 1023, 1024, 1025, 3073, 4096];
        let mut expected = Vec::new();
        for step in 0..=4096 {
            track.seek(&mut sequential, step).unwrap();
            if checkpoints.contains(&step) {
                expected.push((step, state(&sequential)));
            }
        }
        let mut jumping = track.cursor();
        for (step, expected) in expected.into_iter().rev() {
            track.seek(&mut jumping, step).unwrap();
            assert_eq!(state(&jumping), expected, "step {step}, {clock:?}");
        }
    }
}
