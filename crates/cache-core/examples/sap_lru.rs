//! Reproduce the SAP-LRU ablations. Optional arguments are CS:APP Lackey trace files.

use std::{
    error::Error,
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::Path,
    sync::Arc,
};

use cache_core::{
    AgingOptions, Config, DecayClock, Experiment, Geometry, MAX_ACCESSES, PolicySpec, Track,
    policies, workloads,
};

const SEEDS: u64 = 32;
const PHASE_WIDTH: u32 = 8;

struct Case {
    name: String,
    geometry: Config,
    addresses: Arc<[u64]>,
    phases: Vec<Phase>,
}

struct Phase {
    prior_accesses: u32,
    rounds: u32,
}

#[derive(Default)]
struct Recovery {
    reached: u32,
    total_rounds: u32,
    early_hits: u32,
    early_accesses: u32,
}

#[derive(Clone, Copy)]
struct Variant {
    label: &'static str,
    policy: &'static PolicySpec,
    options: AgingOptions,
    seeds: u64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let config = Config::default();
    let b7 = hot_scan("B7".into(), config, "8")?;
    let b8 = Case {
        name: "B8".into(),
        geometry: config,
        addresses: generate("phases", &["2", "100"], config.validate()?)?,
        phases: vec![Phase {
            prior_accesses: 8,
            rounds: 100,
        }],
    };

    let defaults = AgingOptions::default();
    let global = AgingOptions::new(
        defaults.tau(),
        defaults.decay(),
        defaults.beta(),
        DecayClock::GlobalAccesses,
    )?;
    let no_decay = AgingOptions::new(defaults.tau(), 1e30, defaults.beta(), defaults.clock())?;
    let variants = [
        variant("LRU", "lru", defaults, false),
        variant("Random", "random", defaults, true),
        variant("Protected LRU", "protected-lru", defaults, false),
        variant("Stochastic LRU", "stochastic-lru", defaults, true),
        variant(
            "Aging Protected LRU",
            "aging-protected-lru",
            defaults,
            false,
        ),
        variant("Aging Protected LRU", "aging-protected-lru", global, false),
        variant("SAP-LRU", "sap-lru", defaults, true),
        variant("SAP-LRU", "sap-lru", global, true),
        variant("SAP-LRU constant", "sap-lru", no_decay, true),
    ];

    let mut output = BufWriter::new(io::stdout().lock());
    writeln!(
        output,
        "case\tpolicy\tclock\ttau\tdecay\tbeta\tseed\tcapacity\tblock_size\tways\taccesses\thits\tphases\trecovered\ttotal_recovery_rounds\tearly_hits\tearly_accesses"
    )?;
    for case in [&b7, &b8] {
        run_case(&mut output, case, &variants)?;
    }
    for scan in ["0", "4", "16", "32"] {
        let case = hot_scan(format!("scan-{scan}"), config, scan)?;
        run_case(&mut output, &case, &variants)?;
    }
    for rounds in [2, 8, 32, 128] {
        let case = periodic_switch(config, rounds);
        run_case(&mut output, &case, &variants)?;
    }

    for (tau, decay, beta) in [
        (2., 20., 3.),
        (40., 20., 3.),
        (10., 5., 3.),
        (10., 80., 3.),
        (10., 20., 0.),
        (10., 20., 1.),
        (10., 20., 6.),
    ] {
        let options = AgingOptions::new(tau, decay, beta, defaults.clock())?;
        let sweep = [variant("SAP-LRU sweep", "sap-lru", options, true)];
        for case in [&b7, &b8] {
            run_case(&mut output, case, &sweep)?;
        }
    }

    let trace_config = Config {
        capacity: 4096,
        block_size: 64,
        ways: 4,
        ..config
    };
    for path in std::env::args_os().skip(1) {
        let path = Path::new(&path);
        let name = path
            .file_name()
            .ok_or("expected a trace filename")?
            .to_str()
            .ok_or("expected a UTF-8 trace filename")?;
        if name.contains(['\t', '\n', '\r']) {
            return Err("trace filename must fit in one TSV field".into());
        }
        let addresses: Arc<[u64]> = read_lackey(path, trace_config.block_size)?.into();
        for capacity in [4096, 1024, 512] {
            let case = Case {
                name: format!("trace-{name}"),
                geometry: Config {
                    capacity,
                    ..trace_config
                },
                addresses: Arc::clone(&addresses),
                phases: Vec::new(),
            };
            run_case(&mut output, &case, &variants)?;
        }
    }
    output.flush()?;
    Ok(())
}

fn variant(
    label: &'static str,
    id: &'static str,
    options: AgingOptions,
    stochastic: bool,
) -> Variant {
    let policy = policies()
        .iter()
        .find(|policy| policy.id == id)
        .expect("registered policy");
    Variant {
        label,
        policy,
        options,
        seeds: if stochastic { SEEDS } else { 1 },
    }
}

fn generate(
    id: &str,
    parameters: &[&str],
    geometry: Geometry,
) -> Result<Arc<[u64]>, Box<dyn Error>> {
    let generator = workloads()
        .iter()
        .find(|generator| generator.id == id)
        .expect("registered generator");
    Ok(generator.generate(parameters, geometry)?.addresses.into())
}

fn hot_scan(name: String, geometry: Config, scan: &str) -> Result<Case, Box<dyn Error>> {
    Ok(Case {
        name,
        geometry,
        addresses: generate("hot-scan", &["4", "2", scan, "100"], geometry.validate()?)?,
        phases: Vec::new(),
    })
}

fn periodic_switch(geometry: Config, rounds: u32) -> Case {
    // Match B8's warmup. Each subsequent phase repeats eight fresh blocks.
    // Keep the measured portion at 1,024 rounds in every frequency condition.
    let mut addresses: Vec<_> = (0..2)
        .flat_map(|_| 0..4)
        .map(|block| block * geometry.block_size)
        .collect();
    let mut phases = Vec::new();
    for index in 0..(1024 / rounds) {
        phases.push(Phase {
            prior_accesses: addresses.len() as u32,
            rounds,
        });
        let base = 4 + u64::from(index * PHASE_WIDTH);
        for _ in 0..rounds {
            addresses.extend(
                (base..base + u64::from(PHASE_WIDTH)).map(|block| block * geometry.block_size),
            );
        }
    }

    Case {
        name: format!("switch-{rounds}"),
        geometry,
        addresses: addresses.into(),
        phases,
    }
}

fn recovery(track: &Track, phases: &[Phase]) -> Recovery {
    let mut recovery = Recovery::default();
    for phase in phases {
        let early_window = phase.rounds.min(4) * PHASE_WIDTH;
        recovery.early_accesses += early_window;
        recovery.early_hits += track.totals_at(phase.prior_accesses + early_window).hits
            - track.totals_at(phase.prior_accesses).hits;
        for round in 1..=phase.rounds {
            let end = phase.prior_accesses + round * PHASE_WIDTH;
            if track.totals_at(end).hits - track.totals_at(end - PHASE_WIDTH).hits == PHASE_WIDTH {
                recovery.reached += 1;
                recovery.total_rounds += round;
                break;
            }
        }
    }
    recovery
}

fn run_case(
    output: &mut impl Write,
    case: &Case,
    variants: &[Variant],
) -> Result<(), Box<dyn Error>> {
    for variant in variants {
        let clock = match variant.options.clock() {
            DecayClock::GlobalAccesses => "global",
            DecayClock::SetReplacements => "set",
        };
        for seed in 0..variant.seeds {
            let config = Config {
                seed,
                ..case.geometry
            };
            let result = Experiment::run_with_aging(
                config.validate()?,
                Arc::clone(&case.addresses),
                variant.policy,
                None,
                variant.options,
            )?;
            let totals = result.left.final_totals();
            let recovery = recovery(&result.left, &case.phases);
            writeln!(
                output,
                "{}\t{}\t{clock}\t{}\t{}\t{}\t{seed}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                case.name,
                variant.label,
                variant.options.tau(),
                variant.options.decay(),
                variant.options.beta(),
                config.capacity,
                config.block_size,
                config.ways,
                totals.accesses(),
                totals.hits,
                case.phases.len(),
                recovery.reached,
                recovery.total_rounds,
                recovery.early_hits,
                recovery.early_accesses,
            )?;
        }
    }
    Ok(())
}

fn read_lackey(path: &Path, block_size: u64) -> Result<Vec<u64>, Box<dyn Error>> {
    let mut addresses = Vec::new();
    for (index, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let line = line?;
        let error = || format!("{}:{}: invalid Lackey record", path.display(), index + 1);
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("I" | "S") | None => continue,
            Some("L" | "M") => {}
            _ => return Err(error().into()),
        }
        let (address, length) = parts
            .next()
            .and_then(|range| range.split_once(','))
            .ok_or_else(error)?;
        if parts.next().is_some() {
            return Err(error().into());
        }
        let start = u64::from_str_radix(address, 16).map_err(|_| error())?;
        let length = length.parse::<u64>().map_err(|_| error())?;
        let end = length
            .checked_sub(1)
            .and_then(|n| start.checked_add(n))
            .ok_or_else(error)?;
        // A modify contributes its load only. A load spanning multiple cache
        // lines contributes one representative address per touched line.
        for block in start / block_size..=end / block_size {
            if addresses.len() == MAX_ACCESSES {
                return Err(
                    format!("{} exceeds {MAX_ACCESSES} simulated reads", path.display()).into(),
                );
            }
            addresses.push(block * block_size);
        }
    }
    Ok(addresses)
}
