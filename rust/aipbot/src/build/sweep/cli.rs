//! `aipbot sweep show <plan.txt>`: one human-readable line per stroke.

use super::text;
use super::types::{Axis, Stroke};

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
        if items.is_empty() { "no clicks".to_string() } else { items.join(", ") }
    )
}

pub fn main(args: &[String]) -> i32 {
    let r = match args.first().map(String::as_str) {
        Some("show") => args.get(1).ok_or_else(|| "usage: aipbot sweep show <plan.txt>".to_string()).and_then(|f| {
            let t = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
            let p = text::read(&t)?;
            println!("size {:?} bots {} temp {}: {} strokes, {} temps, {} rest", p.size, p.bots, p.temp_block, p.strokes.len(), p.temps.len(), p.rest.len());
            for s in &p.strokes {
                println!("{}", describe(s));
            }
            Ok(())
        }),
        _ => Err("usage: aipbot sweep show <plan.txt>".to_string()),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("sweep: {e}");
            1
        }
    }
}
