//! Experiments comparing LRU, the one-reuse protected LRU and the aging protected LRU.
//!
//! `cargo run --release -p cache-core --example aging_protected_lru` prints the
//! report tables as Markdown. With the argument `rounds` it prints the per-round
//! working-set switch hit counts as CSV instead, for the figure in the report.

use std::{error::Error, sync::Arc};

use cache_core::{
    AgingOptions, Config, DecayClock, Experiment, Geometry, PolicySpec, Track, policies, workloads,
};

/// Every phase of the switching workloads cycles through eight blocks.
const ROUND: u32 = 8;

#[derive(Clone, Copy)]
struct Variant {
    label: &'static str,
    policy: &'static PolicySpec,
    options: AgingOptions,
}

fn main() -> Result<(), Box<dyn Error>> {
    let geometry = Config::default().validate()?;
    let set = AgingOptions::default();
    let global = AgingOptions::new(set.strength(), set.decay(), DecayClock::GlobalAccesses)?;
    let variants = [
        variant("LRU", "lru", set),
        variant("一次复用保护 LRU", "protected-lru", set),
        variant("衰减保护 LRU（本组替换）", "aging-protected-lru", set),
        variant("衰减保护 LRU（全局访问）", "aging-protected-lru", global),
    ];

    if std::env::args().nth(1).as_deref() == Some("rounds") {
        return print_rounds(geometry, &variants);
    }

    let hot_scan = generate("hot-scan", &["4", "2", "8", "100"], geometry)?;
    let phase_switch = generate("phases", &["2", "100"], geometry)?;

    println!("## 热点加扫描与工作集切换\n");
    println!("| 策略 | 热点加扫描命中数 | 工作集切换命中数 | 切换后首个全命中轮 |");
    println!("|---|---:|---:|---:|");
    for variant in &variants {
        let hot_scan = run(geometry, &hot_scan, variant)?;
        let phase_switch = run(geometry, &phase_switch, variant)?;
        println!(
            "| {} | {} | {} | {} |",
            variant.label,
            hits(&hot_scan),
            hits(&phase_switch),
            recovery_round(&phase_switch, 8, 100)
                .map_or("未恢复".into(), |round| round.to_string()),
        );
    }

    println!("\n## 扫描强度\n");
    println!("热点命中率 = 热点访问中的命中次数 / 800。\n");
    let scans = [0, 4, 8, 16, 24, 28, 32];
    print_header("每轮扫描块数", &scans);
    for variant in &variants {
        let row = scans
            .iter()
            .map(|&scan| {
                let addresses =
                    generate("hot-scan", &["4", "2", &scan.to_string(), "100"], geometry)?;
                let track = run(geometry, &addresses, variant)?;
                Ok(percent(hot_hits(&track, scan), 800))
            })
            .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
        println!("| {} | {} |", variant.label, row.join(" | "));
    }

    println!("\n## 周期切换\n");
    println!("每阶段访问 8 个新块若干轮，共 1024 轮，表中为总命中率。\n");
    let periods = [2, 4, 8, 32, 128];
    print_header("每阶段轮数", &periods);
    for variant in &variants {
        let row = periods
            .iter()
            .map(|&period| {
                let addresses = periodic_switch(geometry, period);
                let track = run(geometry, &addresses, variant)?;
                Ok(percent(
                    track.final_totals().hits,
                    track.steps().len() as u32,
                ))
            })
            .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
        println!("| {} | {} |", variant.label, row.join(" | "));
    }

    println!("\n## 参数扫描（本组替换计时）\n");
    println!("单元格为「切换后首个全命中轮 / 每轮最多可容忍的扫描块数」。\n");
    let decays = [5., 10., 20., 40., 80.];
    print_header("B 与 T", &decays);
    for strength in [0., 10., 20., 30., 60.] {
        let row = decays
            .iter()
            .map(|&decay| {
                let options = AgingOptions::new(strength, decay, DecayClock::SetReplacements)?;
                let variant = variant("", "aging-protected-lru", options);
                let phase_switch = run(geometry, &phase_switch, &variant)?;
                let round =
                    recovery_round(&phase_switch, 8, 100).map_or("—".into(), |r| r.to_string());
                Ok(format!("{round} / {}", scan_tolerance(geometry, &variant)?))
            })
            .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
        println!("| B={strength} | {} |", row.join(" | "));
    }
    Ok(())
}

fn print_header(name: &str, columns: &[impl std::fmt::Display]) {
    let columns: Vec<_> = columns.iter().map(ToString::to_string).collect();
    println!("| {name} | {} |", columns.join(" | "));
    println!("|---|{}|", vec!["---:"; columns.len()].join("|"));
}

fn print_rounds(geometry: Geometry, variants: &[Variant]) -> Result<(), Box<dyn Error>> {
    let phase_switch = generate("phases", &["2", "100"], geometry)?;
    let tracks = variants
        .iter()
        .map(|variant| run(geometry, &phase_switch, variant))
        .collect::<Result<Vec<_>, _>>()?;
    let labels: Vec<_> = variants.iter().map(|variant| variant.label).collect();
    println!("round,{}", labels.join(","));
    for round in 1..=20 {
        let end = 8 + round * ROUND;
        let row: Vec<_> = tracks
            .iter()
            .map(|track| {
                (track.totals_at(end).hits - track.totals_at(end - ROUND).hits).to_string()
            })
            .collect();
        println!("{round},{}", row.join(","));
    }
    Ok(())
}

fn variant(label: &'static str, id: &str, options: AgingOptions) -> Variant {
    Variant {
        label,
        policy: policies()
            .iter()
            .find(|policy| policy.id == id)
            .expect("registered policy"),
        options,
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

fn run(
    geometry: Geometry,
    addresses: &Arc<[u64]>,
    variant: &Variant,
) -> Result<Track, Box<dyn Error>> {
    Ok(Experiment::run_with_aging(
        geometry,
        Arc::clone(addresses),
        variant.policy,
        None,
        variant.options,
    )?
    .left)
}

fn hits(track: &Track) -> String {
    let totals = track.final_totals();
    format!(
        "{} / {}（{:.2}%）",
        totals.hits,
        totals.accesses(),
        100. * f64::from(totals.hits) / f64::from(totals.accesses())
    )
}

fn percent(hits: u32, total: u32) -> String {
    format!("{:.2}%", 100. * f64::from(hits) / f64::from(total))
}

/// The first round after `prior` accesses in which all eight blocks hit.
fn recovery_round(track: &Track, prior: u32, rounds: u32) -> Option<u32> {
    (1..=rounds).find(|round| {
        let end = prior + round * ROUND;
        track.totals_at(end).hits - track.totals_at(end - ROUND).hits == ROUND
    })
}

/// Hits on the hot blocks of the hot-scan workload with four hot blocks read twice.
fn hot_hits(track: &Track, scan: u32) -> u32 {
    let round = 8 + scan;
    (0..100)
        .map(|index| {
            let start = index * round;
            track.totals_at(start + 8).hits - track.totals_at(start).hits
        })
        .sum()
}

/// The largest per-round scan length that leaves every hot access after the first round a hit.
fn scan_tolerance(geometry: Geometry, variant: &Variant) -> Result<u32, Box<dyn Error>> {
    let mut tolerated = 0;
    for scan in (4..=64).step_by(4) {
        let addresses = generate("hot-scan", &["4", "2", &scan.to_string(), "100"], geometry)?;
        if hot_hits(&run(geometry, &addresses, variant)?, scan) < 796 {
            break;
        }
        tolerated = scan;
    }
    Ok(tolerated)
}

/// Two warm-up rounds for the working-set switch, then phases of eight fresh blocks, 1024 rounds in all.
fn periodic_switch(geometry: Geometry, period: u32) -> Arc<[u64]> {
    let block_size = geometry.config().block_size;
    let mut blocks: Vec<u64> = (0..2).flat_map(|_| 0..4).collect();
    for phase in 0..1024 / period {
        let base = 4 + u64::from(phase * ROUND);
        for _ in 0..period {
            blocks.extend(base..base + u64::from(ROUND));
        }
    }
    blocks.into_iter().map(|block| block * block_size).collect()
}
