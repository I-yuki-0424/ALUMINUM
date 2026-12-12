//! The executor's reader of the order planner's plan file (`build/sequence/planfile.rs`): version 1 (`K x y z face [b:i,...]`) and
//! version 2 (`K x y z face sx sy sz [b:i,...]`, header `bots N`, one area per bot). Its own reader so that the planner's file can change
//! without touching it; a version-1 step has no stance (the executor derives one: `exec::stance_for`).

/// One step of an area's queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// P place, B bucket, F fill, T/U temporary block on/off, R/Q temporary rail on/off
    pub kind: u8,
    /// blueprint cell (x, y, z from the box's minimum corner)
    pub c: [i32; 3],
    /// FACES index toward the clicked block (0 down 1 up 2 north 3 south 4 west 5 east)
    pub face: Option<u8>,
    /// the stance (feet cell, blueprint coordinates) of a version-2 plan
    pub stance: Option<[i32; 3]>,
    /// wait until area b has done its steps 0..=i
    pub deps: Vec<(u16, u32)>,
}

/// One area: its footprint (x0, z0, x1, z1, blueprint cells) and its queue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    pub bbox: [i32; 4],
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub version: u32,
    /// `bots N` (version 2), else the number of areas
    pub bots: usize,
    pub size: [i32; 3],
    pub temp_block: String,
    pub summary: String,
    pub areas: Vec<Area>,
}

impl Area {
    /// The middle of the footprint (blueprint x, z).
    pub fn mid(&self) -> [f64; 2] {
        [
            f64::from(self.bbox[0] + self.bbox[2]) / 2.0,
            f64::from(self.bbox[1] + self.bbox[3]) / 2.0,
        ]
    }
}

fn int(w: &[&str], k: usize, l: &str) -> Result<i32, String> {
    w.get(k)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("bad line: {l}"))
}

fn deps_of(d: &str, l: &str) -> Result<Vec<(u16, u32)>, String> {
    let mut v = Vec::new();
    for x in d.split(',') {
        let (b, i) = x.split_once(':').ok_or_else(|| format!("bad dep: {l}"))?;
        v.push((
            b.parse().map_err(|_| format!("bad dep: {l}"))?,
            i.parse().map_err(|_| format!("bad dep: {l}"))?,
        ));
    }
    Ok(v)
}

/// Reads an `AIPORDER 1` or `AIPORDER 2` file.
pub fn read(text: &str) -> Result<Plan, String> {
    let mut p = Plan::default();
    let mut lines = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    p.version = match lines.next().map(str::trim) {
        Some("AIPORDER 1") => 1,
        Some("AIPORDER 2") => 2,
        other => return Err(format!("not an AIPORDER 1 or 2 file: {other:?}")),
    };
    let mut ended = false;
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.first().copied() {
            Some("size") => p.size = [int(&w, 1, l)?, int(&w, 2, l)?, int(&w, 3, l)?],
            Some("summary") => p.summary = w[1..].join(" "),
            Some("temp_block") => p.temp_block = w.get(1).unwrap_or(&"dirt").to_string(),
            Some("bots") => p.bots = int(&w, 1, l)?.max(0) as usize,
            Some("area") => p.areas.push(Area {
                bbox: [
                    int(&w, 3, l)?,
                    int(&w, 4, l)?,
                    int(&w, 5, l)?,
                    int(&w, 6, l)?,
                ],
                steps: Vec::new(),
            }),
            Some("end") => ended = true,
            Some(k) if k.len() == 1 => {
                let kind = k.as_bytes()[0];
                let face = match w.get(4) {
                    Some(&"-") | None => None,
                    Some(f) => Some(f.parse::<u8>().map_err(|_| format!("bad face: {l}"))?),
                };
                // version 2: three stance fields after the face ('-' in the first: none)
                let (stance, rest) = if p.version >= 2 && w.len() >= 8 {
                    let s = if w[5] == "-" {
                        None
                    } else {
                        Some([int(&w, 5, l)?, int(&w, 6, l)?, int(&w, 7, l)?])
                    };
                    (s, 8)
                } else {
                    (None, 5)
                };
                let deps = match w.get(rest) {
                    Some(d) => deps_of(d, l)?,
                    None => Vec::new(),
                };
                let a = p.areas.last_mut().ok_or("a step before any area")?;
                a.steps.push(Step {
                    kind,
                    c: [int(&w, 1, l)?, int(&w, 2, l)?, int(&w, 3, l)?],
                    face,
                    stance,
                    deps,
                });
            }
            _ => return Err(format!("bad line: {l}")),
        }
    }
    if !ended {
        return Err("plan file cut off (no `end`)".into());
    }
    if p.bots == 0 {
        p.bots = p.areas.len();
    }
    Ok(p)
}

/// The planner's in-memory plan (BUILD_PLAN=auto) as the executor's (version 1: no stances).
pub fn of_file(f: &crate::build::sequence::planfile::PlanFile) -> Plan {
    let areas = f
        .areas
        .iter()
        .map(|q| {
            let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for s in q {
                x0 = x0.min(s.c[0]);
                z0 = z0.min(s.c[2]);
                x1 = x1.max(s.c[0]);
                z1 = z1.max(s.c[2]);
            }
            Area {
                bbox: if q.is_empty() {
                    [0; 4]
                } else {
                    [x0, z0, x1, z1]
                },
                steps: q
                    .iter()
                    .map(|s| Step {
                        kind: s.kind as u8,
                        c: s.c,
                        face: s.face,
                        stance: None,
                        deps: s.deps.clone(),
                    })
                    .collect(),
            }
        })
        .collect::<Vec<_>>();
    Plan {
        version: 1,
        bots: areas.len(),
        size: f.size,
        temp_block: f.temp_block.clone(),
        summary: f.summary.clone(),
        areas,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_line_reads_version_1_and_2() {
        let v1 = "AIPORDER 1\nsize 3 2 3\nsummary cells=2\ntemp_block packed_mud\narea 0 2 0 0 1 1\nP 0 0 0 0\nT 1 0 1 0 1:4\nend\n";
        let p = read(v1).expect("v1");
        assert_eq!((p.version, p.bots, p.areas.len()), (1, 1, 1));
        assert_eq!(p.areas[0].steps[1].deps, vec![(1, 4)]);
        assert_eq!(p.areas[0].steps[1].stance, None);
        assert_eq!(p.temp_block, "packed_mud");
        let v2 = "AIPORDER 2\nsize 3 2 3\nbots 2\ntemp_block dirt\narea 0 1 0 0 1 1\nP 0 1 0 0 1 0 0 1:3,0:2\narea 1 1 2 0 2 2\nF 2 0 2 - - - -\nend\n";
        let p = read(v2).expect("v2");
        assert_eq!((p.version, p.bots, p.areas.len()), (2, 2, 2));
        assert_eq!(p.areas[0].steps[0].stance, Some([1, 0, 0]));
        assert_eq!(p.areas[0].steps[0].deps, vec![(1, 3), (0, 2)]);
        assert_eq!(p.areas[1].steps[0].stance, None);
        assert_eq!(p.areas[1].steps[0].face, None);
        assert_eq!(p.areas[1].mid(), [2.0, 1.0]);
        assert!(read("AIPORDER 3\nend\n").is_err());
        assert!(read("AIPORDER 1\narea 0 0 0 0 0 0\n").is_err(), "no end");
    }
}
