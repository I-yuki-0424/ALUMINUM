//! The text file of a sweep plan (`AIPSWEEP 1`): header lines, then per stroke one `stroke` line, `items`, `states`, `after` and one `click` line each;
//! `end` is the last line. Reader and writer; the reader refuses what it cannot take whole.
//!
//! ```text
//! AIPSWEEP 1
//! size X Y Z / bots N / temp NAME
//! stroke id bundle level axis dir from to fy fc jump period floor nitems nstates nclicks nafter
//! items a b c            (only when nitems > 0)
//! state NAME k=v;k=v     (`-` = no properties; one line per state)
//! after STROKE GAP       (GAP `-` = finished)
//! click phase lead y c item state face cx cy cz yaw pitch head touch   (touch `e` or `x,y,z`)
//! temp-cell x y z / rest-cell x y z
//! end
//! ```

use super::types::*;
use crate::build::state::St;

fn axis_s(a: Axis) -> &'static str {
    match a {
        Axis::X => "X",
        Axis::Z => "Z",
    }
}

fn floor_s(f: Floor) -> &'static str {
    match f {
        Floor::Ground => "ground",
        Floor::Built => "built",
        Floor::Own => "own",
        Floor::Temp => "temp",
    }
}

/// Plan -> text.
pub fn write(p: &Plan) -> String {
    let mut o = String::from("AIPSWEEP 1\n");
    o += &format!(
        "size {} {} {}\nbots {}\ntemp {}\n",
        p.size[0], p.size[1], p.size[2], p.bots, p.temp_block
    );
    for s in &p.strokes {
        o += &format!(
            "stroke {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n",
            s.id,
            s.bundle,
            s.level,
            axis_s(s.axis),
            s.dir,
            s.from,
            s.to,
            s.feet[0],
            s.feet[1],
            u8::from(s.jump),
            s.period,
            floor_s(s.floor),
            s.items.len(),
            s.states.len(),
            s.clicks.len(),
            s.after.len()
        );
        if !s.items.is_empty() {
            o += &format!("items {}\n", s.items.join(" "));
        }
        for st in &s.states {
            let pr = if st.props.is_empty() {
                "-".to_string()
            } else {
                st.props
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(";")
            };
            o += &format!("state {} {pr}\n", st.name);
        }
        for a in &s.after {
            match a.gap {
                None => o += &format!("after {} -\n", a.stroke),
                Some(g) => o += &format!("after {} {g}\n", a.stroke),
            }
        }
        for c in &s.clicks {
            let t = match c.touch {
                Touch::Edge => "e".to_string(),
                Touch::Face(f) => format!("{},{},{}", f[0], f[1], f[2]),
            };
            o += &format!(
                "click {} {} {} {} {} {} {} {} {} {} {} {} {} {t}\n",
                c.phase,
                c.lead,
                c.y,
                c.c,
                c.item,
                c.state,
                c.face,
                c.cursor[0],
                c.cursor[1],
                c.cursor[2],
                c.yaw,
                c.pitch,
                u8::from(c.head)
            );
        }
    }
    for t in &p.temps {
        o += &format!("temp-cell {} {} {}\n", t[0], t[1], t[2]);
    }
    for t in &p.rest {
        o += &format!("rest-cell {} {} {}\n", t[0], t[1], t[2]);
    }
    o + "end\n"
}

fn num<T: std::str::FromStr>(w: &[&str], k: usize, l: &str) -> Result<T, String> {
    w.get(k)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("bad line: {l}"))
}

fn cell(w: &[&str], l: &str) -> Result<[i32; 3], String> {
    Ok([num(w, 1, l)?, num(w, 2, l)?, num(w, 3, l)?])
}

fn axis_of(s: Option<&&str>, l: &str) -> Result<Axis, String> {
    match s.copied() {
        Some("X") => Ok(Axis::X),
        Some("Z") => Ok(Axis::Z),
        _ => Err(format!("bad axis: {l}")),
    }
}

fn done(o: Option<(usize, usize, usize, usize)>) -> Result<(), String> {
    match o {
        Some(o) if o != (0, 0, 0, 0) => Err("stroke cut short".into()),
        _ => Ok(()),
    }
}

/// Text -> Plan. Refuses a file without `end`, a stroke with more than 9 items, a click whose item or state index is out of range,
/// and any line it cannot read.
pub fn read(text: &str) -> Result<Plan, String> {
    let mut lines = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    match lines.next().map(str::trim) {
        Some("AIPSWEEP 1") => {}
        other => return Err(format!("not an AIPSWEEP 1 file: {other:?}")),
    }
    let mut p = Plan::default();
    let mut ended = false;
    // what the current stroke still expects: (items, states, afters, clicks)
    let mut open: Option<(usize, usize, usize, usize)> = None;
    for l in lines {
        if ended {
            return Err("text after end".into());
        }
        let w: Vec<&str> = l.split_whitespace().collect();
        let tag = w.first().copied().unwrap_or("");
        if !matches!(tag, "items" | "state" | "after" | "click") {
            done(open.take())?;
        }
        match tag {
            "size" => p.size = cell(&w, l)?,
            "bots" => p.bots = num(&w, 1, l)?,
            "temp" => {
                p.temp_block = w
                    .get(1)
                    .ok_or_else(|| format!("bad line: {l}"))?
                    .to_string()
            }
            "stroke" => {
                // the previous stroke is complete before the next begins
                done(open.take())?;
                let ni: usize = num(&w, 13, l)?;
                let ns: usize = num(&w, 14, l)?;
                let nc: usize = num(&w, 15, l)?;
                let na: usize = num(&w, 16, l)?;
                if ni > 9 {
                    return Err(format!("more than 9 items: {l}"));
                }
                let floor = match w.get(12).copied() {
                    Some("ground") => Floor::Ground,
                    Some("built") => Floor::Built,
                    Some("own") => Floor::Own,
                    Some("temp") => Floor::Temp,
                    _ => return Err(format!("bad floor: {l}")),
                };
                p.strokes.push(Stroke {
                    id: num(&w, 1, l)?,
                    bundle: num(&w, 2, l)?,
                    level: num(&w, 3, l)?,
                    axis: axis_of(w.get(4), l)?,
                    dir: num(&w, 5, l)?,
                    from: num(&w, 6, l)?,
                    to: num(&w, 7, l)?,
                    feet: [num(&w, 8, l)?, num(&w, 9, l)?],
                    jump: num::<u8>(&w, 10, l)? != 0,
                    period: num(&w, 11, l)?,
                    items: Vec::new(),
                    states: Vec::new(),
                    clicks: Vec::new(),
                    floor,
                    after: Vec::new(),
                });
                open = Some((usize::from(ni > 0), ns, na, nc));
                if let Some(s) = p.strokes.last_mut() {
                    s.items = vec![String::new(); ni];
                }
            }
            "items" => {
                let s = p.strokes.last_mut().ok_or("items before stroke")?;
                let o = open.as_mut().ok_or("items outside a stroke")?;
                if o.0 == 0 || w.len() - 1 != s.items.len() {
                    return Err(format!("bad items line: {l}"));
                }
                s.items = w[1..].iter().map(|x| x.to_string()).collect();
                o.0 = 0;
            }
            "state" => {
                let s = p.strokes.last_mut().ok_or("state before stroke")?;
                let o = open.as_mut().ok_or("state outside a stroke")?;
                if o.1 == 0 || w.len() != 3 {
                    return Err(format!("bad state line: {l}"));
                }
                let mut props = Vec::new();
                if w[2] != "-" {
                    for kv in w[2].split(';') {
                        let (k, v) = kv
                            .split_once('=')
                            .ok_or_else(|| format!("bad state line: {l}"))?;
                        props.push((k.to_string(), v.to_string()));
                    }
                }
                s.states.push(St::new(w[1], props));
                o.1 -= 1;
            }
            "after" => {
                let s = p.strokes.last_mut().ok_or("after before stroke")?;
                let o = open.as_mut().ok_or("after outside a stroke")?;
                if o.2 == 0 {
                    return Err(format!("bad after line: {l}"));
                }
                let gap = match w.get(2).copied() {
                    Some("-") => None,
                    _ => Some(num(&w, 2, l)?),
                };
                s.after.push(After {
                    stroke: num(&w, 1, l)?,
                    gap,
                });
                o.2 -= 1;
            }
            "click" => {
                let s = p.strokes.last_mut().ok_or("click before stroke")?;
                let o = open.as_mut().ok_or("click outside a stroke")?;
                if o.3 == 0 || o.0 != 0 || o.1 != 0 || o.2 != 0 {
                    return Err(format!("bad click line: {l}"));
                }
                let touch = match w.get(14).copied() {
                    Some("e") => Touch::Edge,
                    Some(t) => {
                        let v: Vec<i32> = t.split(',').filter_map(|x| x.parse().ok()).collect();
                        if v.len() != 3 {
                            return Err(format!("bad touch: {l}"));
                        }
                        Touch::Face([v[0], v[1], v[2]])
                    }
                    None => return Err(format!("bad line: {l}")),
                };
                let c = Click {
                    phase: num(&w, 1, l)?,
                    lead: num(&w, 2, l)?,
                    y: num(&w, 3, l)?,
                    c: num(&w, 4, l)?,
                    item: num(&w, 5, l)?,
                    state: num(&w, 6, l)?,
                    face: num(&w, 7, l)?,
                    cursor: [num(&w, 8, l)?, num(&w, 9, l)?, num(&w, 10, l)?],
                    yaw: num(&w, 11, l)?,
                    pitch: num(&w, 12, l)?,
                    head: num::<u8>(&w, 13, l)? != 0,
                    touch,
                };
                if usize::from(c.item) >= s.items.len()
                    || usize::from(c.state) >= s.states.len()
                    || c.face > 5
                {
                    return Err(format!("click index out of range: {l}"));
                }
                s.clicks.push(c);
                o.3 -= 1;
            }
            "temp-cell" => p.temps.push(cell(&w, l)?),
            "rest-cell" => p.rest.push(cell(&w, l)?),
            "end" => {
                done(open.take())?;
                ended = true;
            }
            _ => return Err(format!("unknown line: {l}")),
        }
    }
    if !ended {
        return Err("no end line".into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a small deterministic generator (no clock, no rand crate)
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn plan(seed: u64) -> Plan {
        let mut r = Rng(seed);
        let mut p = Plan {
            size: [40, 20, 30],
            bots: 1 + r.below(8) as usize,
            temp_block: "cobblestone".into(),
            ..Plan::default()
        };
        for id in 0..(1 + r.below(4)) as u32 {
            let ni = 1 + r.below(9) as usize;
            let ns = 1 + r.below(4) as usize;
            let states: Vec<St> = (0..ns)
                .map(|k| {
                    let props = if k % 2 == 0 {
                        vec![]
                    } else {
                        vec![
                            ("facing".to_string(), "north".to_string()),
                            ("powered".to_string(), "false".to_string()),
                        ]
                    };
                    St::new(&format!("block_{k}"), props)
                })
                .collect();
            let clicks = (0..r.below(6))
                .map(|_| Click {
                    phase: r.below(4) as u16,
                    lead: r.below(5) as i16 - 2,
                    y: r.below(20) as i32,
                    c: r.below(30) as i32,
                    item: r.below(ni as u64) as u8,
                    state: r.below(ns as u64) as u16,
                    face: r.below(6) as u8,
                    cursor: [0.5, r.below(100) as f32 / 100.0, 0.25],
                    yaw: r.below(360) as f32 - 180.0,
                    pitch: r.below(180) as f32 / 2.0 - 45.0,
                    head: r.below(2) == 0,
                    touch: if r.below(2) == 0 {
                        Touch::Edge
                    } else {
                        Touch::Face([0, -1, 0])
                    },
                })
                .collect();
            p.strokes.push(Stroke {
                id,
                bundle: r.below(3) as u32,
                level: r.below(3) as u16,
                axis: if r.below(2) == 0 { Axis::X } else { Axis::Z },
                dir: if r.below(2) == 0 { 1 } else { -1 },
                from: r.below(10) as i32,
                to: 10 + r.below(30) as i32,
                feet: [r.below(20) as i32, r.below(30) as i32],
                jump: r.below(2) == 0,
                period: 1 + r.below(3) as u16,
                items: (0..ni).map(|k| format!("item_{k}")).collect(),
                states,
                clicks,
                floor: [Floor::Ground, Floor::Built, Floor::Own, Floor::Temp][r.below(4) as usize],
                after: if id > 0 {
                    vec![
                        After {
                            stroke: 0,
                            gap: None,
                        },
                        After {
                            stroke: id - 1,
                            gap: Some(3),
                        },
                    ]
                } else {
                    vec![]
                },
            });
        }
        p.temps = vec![[1, 2, 3], [4, 5, 6]];
        p.rest = vec![[7, 8, 9]];
        p
    }

    #[test]
    fn sweep_text_round_trip() {
        for seed in 0..200 {
            let p = plan(seed);
            let t = write(&p);
            assert_eq!(read(&t).as_ref(), Ok(&p), "seed {seed}\n{t}");
        }
    }

    #[test]
    fn sweep_text_refusals() {
        let p = plan(3);
        let t = write(&p);
        // no end line
        assert!(read(&t.replace("end\n", "")).is_err());
        // more than 9 items
        let mut q = plan(3);
        q.strokes[0].items = (0..10).map(|k| format!("i{k}")).collect();
        q.strokes[0].clicks.clear();
        assert!(read(&write(&q)).is_err());
        // click index out of range (item, then state)
        let mut q = plan(9);
        q.strokes[0].clicks = plan(5).strokes[0].clicks.clone();
        if q.strokes[0].clicks.is_empty() {
            q.strokes[0]
                .clicks
                .push(plan(11).strokes[0].clicks[0].clone());
        }
        let (ni, ns) = (
            q.strokes[0].items.len() as u8,
            q.strokes[0].states.len() as u16,
        );
        let mut bad_item = q.clone();
        bad_item.strokes[0].clicks[0].item = ni;
        assert!(read(&write(&bad_item)).is_err());
        q.strokes[0].clicks[0].item = 0;
        q.strokes[0].clicks[0].state = ns;
        assert!(read(&write(&q)).is_err());
        // header and garbage
        assert!(read("AIPSWEEP 2\nend\n").is_err());
        assert!(read("AIPSWEEP 1\nbogus\nend\n").is_err());
        // a stroke announcing more clicks than the file holds
        if let Some(c) = t.lines().find(|l| l.starts_with("click ")) {
            assert!(read(&t.replacen(&format!("{c}\n"), "", 1)).is_err());
        }
    }
}
