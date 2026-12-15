//! `aipbot sweep show <plan.txt>`: one human-readable line per stroke.
//! `aipbot sweep features <blueprint.litematic> [--top N]`: the analysis as a summary (default 12 lines per list).
//! `aipbot sweep plan <blueprint.litematic> --bots N [--temp BLOCK] [--out plan.txt]`: the plan and its check; the last line is `SWEEP-PLAN ...`.
//! `aipbot sweep verify <blueprint.litematic> <plan.txt>`: the check of a plan file; exit 1 when it finds a fault.

use super::types::{Axis, Features, Stroke};
use super::verify::Report;
use super::{analyze, levels, order, scaffold, text, verify};
use std::fmt::Write;

/// `#12 run X+ 202..366 at y30 z180, jump, period 1: 5 observer, 5 white_concrete`
pub fn describe(s: &Stroke) -> String {
    let (ax, cross) = match s.axis {
        Axis::X => ("X", "z"),
        Axis::Z => ("Z", "x"),
    };
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for c in &s.clicks {
        let i = usize::from(c.item);
        match counts.iter_mut().find(|e| e.0 == i) {
            Some(e) => e.1 += 1,
            None => counts.push((i, 1)),
        }
    }
    counts.sort_unstable();
    let items: Vec<String> = counts
        .iter()
        .map(|&(i, n)| format!("{n} {}", s.items.get(i).map_or("?", String::as_str)))
        .collect();
    format!(
        "#{} run {ax}{} {}..{} at y{} {cross}{}{}, period {}: {}",
        s.id,
        if s.dir < 0 { '-' } else { '+' },
        s.from,
        s.to,
        s.feet[0],
        s.feet[1],
        if s.jump { ", jump" } else { "" },
        s.period,
        if items.is_empty() {
            "no clicks".to_string()
        } else {
            items.join(", ")
        }
    )
}

/// The analysis in a few lines. `cells`: blocks to place, `bundles0`: bundles before they were split by level.
pub fn summary(f: &Features, cells: usize, derived: usize, bundles0: usize, top: usize) -> String {
    let mut o = String::new();
    let covered = cells - f.rest.len();
    let lanes: usize = f.bundles.iter().map(|b| b.lanes.len()).sum();
    let levels = f.bundles.iter().map(|b| b.level + 1).max().unwrap_or(0);
    let _ = writeln!(
        o,
        "cells {cells} (+ {derived} the world makes), in lanes {covered} = {:.1} %, rest {}; {lanes} lanes, {bundles0} bundles, {} after the split into {levels} levels",
        100.0 * covered as f64 / cells.max(1) as f64,
        f.rest.len(),
        f.bundles.len()
    );
    let mut periods: std::collections::BTreeMap<u16, usize> = Default::default();
    let mut per_level: std::collections::BTreeMap<u16, (usize, usize)> = Default::default();
    for b in &f.bundles {
        let n = analyze::blocks(b);
        *periods.entry(b.period).or_default() += n;
        let e = per_level.entry(b.level).or_default();
        e.0 += 1;
        e.1 += n;
    }
    let _ = writeln!(
        o,
        "blocks per period: {}",
        periods
            .iter()
            .map(|(p, n)| format!("{p}: {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for (l, (n, c)) in per_level.iter().take(top) {
        let _ = writeln!(o, "level {l}: {n} bundles, {c} blocks");
    }
    let mut by: Vec<_> = f.bundles.iter().collect();
    by.sort_by_key(|b| (std::cmp::Reverse(b.lanes.len()), b.id));
    for b in by.iter().take(top) {
        let _ = writeln!(
            o,
            "bundle #{} {} {}..{} level {} period {}: {} lanes, {} blocks, {} states, {} to run on, {} clicked on",
            b.id,
            levels::letters(b.axis).0,
            b.from,
            b.to,
            b.level,
            b.period,
            b.lanes.len(),
            analyze::blocks(b),
            b.states.len(),
            b.scaffold.len(),
            b.targets.len()
        );
    }
    for x in f.features.iter().take(top) {
        let _ = writeln!(
            o,
            "feature {}: {} in {} groups",
            x.name,
            x.count,
            x.groups.len()
        );
        for (i, g) in x.groups.iter().enumerate().take(4) {
            let _ = writeln!(
                o,
                "  [{i}] {} {}{} {:?}..{:?}{}",
                g.count,
                g.place,
                g.axis.map_or(String::new(), |a| format!(
                    " along {}",
                    levels::letters(a).0
                )),
                g.from,
                g.to,
                g.continues
                    .map_or(String::new(), |k| format!(" goes on from [{k}]"))
            );
        }
    }
    o
}

fn features(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or(USAGE)?;
    let top = match args.get(1).map(String::as_str) {
        Some("--top") => args.get(2).and_then(|v| v.parse().ok()).ok_or(USAGE)?,
        None => 12,
        _ => return Err(USAGE.into()),
    };
    let buf = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    // wall: profiling only (the seconds of the last line)
    let t = std::time::Instant::now();
    let bp =
        crate::work::jobs::litematic::read(&buf, false).map_err(|e| format!("{file}: {e:?}"))?;
    let read = t.elapsed().as_secs_f64();
    let mut f = analyze::features(&bp);
    let (found, n) = (t.elapsed().as_secs_f64(), f.bundles.len());
    levels::assign(&bp, &mut f);
    let levelled = t.elapsed().as_secs_f64();
    scaffold::mark(&bp, &mut f);
    let all = t.elapsed().as_secs_f64();
    let g = analyze::Grid::new(&bp);
    print!("{}", summary(&f, g.cells, g.derived, n, top));
    println!(
        "analysis {:.2} s (features {:.2}, levels {:.2}, scaffold {:.2}), reading the file {read:.2} s",
        all - read,
        found - read,
        levelled - found,
        all - levelled
    );
    Ok(())
}

const USAGE: &str =
    "usage: aipbot sweep show <plan.txt> | features <blueprint.litematic> [--top N] | \
     plan <blueprint.litematic> --bots N [--temp BLOCK] [--out plan.txt] | verify <blueprint.litematic> <plan.txt>";

/// The one line a plan is judged by.
pub fn plan_line(r: &Report, strokes: usize) -> String {
    format!(
        "SWEEP-PLAN cells={} strokes={strokes} in_strokes={} rest={} later={} temps={} metres={} ideal_min={:.1} faults={}",
        r.cells, r.in_strokes, r.rest, r.later, r.temps, r.metres, r.ideal_min, r.wrong
    )
}

fn report(r: &Report, strokes: usize) {
    for n in &r.notes {
        println!("{n}");
    }
    for f in r.faults.iter().take(20) {
        println!(
            "fault {} stroke {} at {:?}: {}",
            f.kind, f.stroke, f.cell, f.note
        );
    }
    if r.wrong > 0 {
        println!("faults by kind: {:?}", r.kinds());
    }
    println!("{}", plan_line(r, strokes));
}

fn blueprint(file: &str) -> Result<crate::work::jobs::blueprint::Blueprint, String> {
    let buf = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    crate::work::jobs::litematic::read(&buf, false).map_err(|e| format!("{file}: {e:?}"))
}

fn plan(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or(USAGE)?;
    let opt = |k: &str| {
        let i = args.iter().position(|a| a == k)?;
        args.get(i + 1).map(String::as_str)
    };
    let bots: usize = opt("--bots").and_then(|v| v.parse().ok()).ok_or(USAGE)?;
    let bp = blueprint(file)?;
    let f = analyze::all(&bp);
    let p = order::planned(&bp, &f, bots, opt("--temp").unwrap_or("dirt"))?;
    if let Some(out) = opt("--out") {
        std::fs::write(out, text::write(&p.plan)).map_err(|e| format!("{out}: {e}"))?;
    }
    println!("plans made: {}", p.rounds);
    report(&p.report, p.plan.strokes.len());
    Ok(())
}

fn check(args: &[String]) -> Result<(), String> {
    let (Some(file), Some(plan)) = (args.first(), args.get(1)) else {
        return Err(USAGE.into());
    };
    let t = std::fs::read_to_string(plan).map_err(|e| format!("{plan}: {e}"))?;
    let p = text::read(&t)?;
    let r = verify::check(&blueprint(file)?, &p);
    report(&r, p.strokes.len());
    if r.wrong > 0 {
        return Err(format!("{} faults", r.wrong));
    }
    Ok(())
}

pub fn main(args: &[String]) -> i32 {
    let r = match args.first().map(String::as_str) {
        Some("show") => args
            .get(1)
            .ok_or_else(|| "usage: aipbot sweep show <plan.txt>".to_string())
            .and_then(|f| {
                let t = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
                let p = text::read(&t)?;
                println!(
                    "size {:?} bots {} temp {}: {} strokes, {} temps, {} rest",
                    p.size,
                    p.bots,
                    p.temp_block,
                    p.strokes.len(),
                    p.temps.len(),
                    p.rest.len()
                );
                for s in &p.strokes {
                    println!("{}", describe(s));
                }
                Ok(())
            }),
        Some("features") => features(&args[1..]),
        Some("plan") => plan(&args[1..]),
        Some("verify") => check(&args[1..]),
        _ => Err(USAGE.to_string()),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("sweep: {e}");
            1
        }
    }
}
