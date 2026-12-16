//! The map methods (docs/proposed/bot-rust/unit-console-where.md): surface heights from the bots' live chunks or the saved region files, and
//! the region maps read from the mounted world folder (`--world`): operator.js `surface`, world.js `mapIndex` / `mapRegion` / `mapRefresh`.
//! The decoded maps travel as base64 strings (`idx`, `h`: 512 x 512 bytes each); remote_where.js turns them back into Buffers.

use super::players::rcon;
use super::proto::{args_of, get, int_in, Error};
use super::Service;
use crate::proto::json::{b64_encode, Json};
use crate::skills::runner::j;
use crate::skills::world::{kind_of_state, K};
use crate::work::world::dimensions;
use crate::work::world::maps::{MapError, MapStore};
use crate::work::world::mca;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// common.js COORD
const COORD: i64 = 29_999_000;
/// The farthest region of a world border at COORD (29,999,000 / 512, rounded up).
const REGION: i64 = 58_600;
/// common.js MIN_Y, MAX_Y: the live scan of operator.js
const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
/// world.js: 'no world folder is mounted (WORK_WORLD)'
const NO_WORLD: &str = "no world folder is mounted (--world)";

/// `dim` of the map methods: absent = overworld; otherwise overworld, nether, end or a dimension id (`dimensions::canon`).
fn dim_arg(o: &[(String, Json)]) -> Result<String, Error> {
    match get(o, "dim") {
        Json::Null => Ok("overworld".into()),
        Json::Str(s) => dimensions::canon(Some(s))
            .ok_or_else(|| Error::invalid("dim: overworld, nether, end or a dimension id")),
        _ => Err(Error::invalid(
            "dim: overworld, nether, end or a dimension id",
        )),
    }
}

fn map_err(e: MapError) -> Error {
    let code = match e.status {
        503 => "unavailable",
        500 => "internal",
        _ => "invalid",
    };
    Error::new(code, e.message)
}

/// A bot's view of a column for the surface scan: the kind and the name of a cell, None when its chunk is not loaded.
pub type Column<'a> = Box<dyn FnMut(i32, i32, i32) -> Option<(K, String)> + 'a>;

/// operator.js `surface`: the first live view (bot name, reader) that has the chunk decides; else the saved world; else no answer.
pub fn surface_of(
    live: Vec<(String, Column<'_>)>,
    maps: &MapStore,
    d: &str,
    x: i32,
    z: i32,
) -> Json {
    for (name, mut at) in live {
        if at(x, 64, z).is_none() {
            continue;
        }
        for y in (MIN_Y..=MAX_Y).rev() {
            let Some((k, n)) = at(x, y, z) else { continue };
            if k != K::Solid || n.contains("leaves") || n.ends_with("_log") || n.ends_with("_wood")
            {
                continue;
            }
            return j::o(vec![
                ("y", j::i(y.into())),
                ("block", j::s(&n)),
                ("from", j::s(&name)),
            ]);
        }
        return j::o(vec![("y", Json::Null), ("why", j::s("no ground"))]);
    }
    if maps.available() {
        if let Ok(dir) = maps.dir_of(d) {
            if let Ok(Some((y, block))) = mca::top_at(&dir, x, z, &mca::ground) {
                return j::o(vec![
                    ("y", j::i(y.into())),
                    ("block", j::s(&block)),
                    ("from", j::s("saved world")),
                ]);
            }
        }
    }
    j::o(vec![
        ("y", Json::Null),
        (
            "why",
            j::s("no bot has that chunk loaded and the saved world has no ground there"),
        ),
    ])
}

pub fn surface(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let o = args_of(args, &["x", "z", "dim"])?;
    let x = int_in(get(o, "x"), -COORD, COORD, "x")? as i32;
    let z = int_in(get(o, "z"), -COORD, COORD, "z")? as i32;
    let d = dim_arg(o)?;
    let (reg, table) = (&svc.kit.reg, &svc.kit.table);
    let mut live: Vec<(String, Column<'_>)> = Vec::new();
    for c in super::lock(&svc.roster)
        .iter()
        .filter(|c| !c.gone.load(Ordering::SeqCst))
    {
        let bd = dimensions::canon(c.snap().dim.as_deref()).unwrap_or_else(|| "overworld".into());
        if bd != d {
            continue;
        }
        let Some(w) = c.world() else { continue };
        live.push((
            c.name.clone(),
            Box::new(move |x, y, z| {
                let s = w.state(x, y, z)?;
                Some((
                    kind_of_state(table, s, false),
                    reg.state_name(s).to_string(),
                ))
            }),
        ));
    }
    Ok(surface_of(live, &svc.maps, &d, x, z))
}

/// world.js `mapIndex`: {dim, regions: [{rx, rz, bytes, mtime}]}.
pub fn index_of(maps: &MapStore, o: &[(String, Json)]) -> Result<Json, Error> {
    let d = dim_arg(o)?;
    if !maps.available() {
        return Err(Error::new("unavailable", NO_WORLD));
    }
    let list = maps.index(&d).map_err(map_err)?;
    Ok(j::o(vec![
        (
            "dim",
            get(o, "dim").str().map_or_else(|| j::s("overworld"), j::s),
        ),
        (
            "regions",
            j::a(
                list.iter()
                    .map(|r| {
                        j::o(vec![
                            ("rx", j::i(r.rx)),
                            ("rz", j::i(r.rz)),
                            ("bytes", j::i(r.bytes as i64)),
                            ("mtime", j::n(r.mtime)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

/// The `top` a region map may look down from in dimension `d`: its build limits (one above the top block), -64..320 for others (maps.js).
fn top_limits(d: &str) -> (i64, i64) {
    match d {
        "overworld" | "nether" | "end" => match dimensions::profile(d, None) {
            Ok(p) => (p.min_y as i64, p.max_y as i64 + 1),
            Err(_) => (-64, 320),
        },
        _ => (-64, 320),
    }
}

/// world.js `mapRegion`: {rx, rz, mtime, chunks, names, idx, h} with idx and h as base64 (null when the file is missing).
pub fn region_of(maps: &MapStore, o: &[(String, Json)]) -> Result<Json, Error> {
    let d = dim_arg(o)?;
    let rx = int_in(get(o, "rx"), -REGION, REGION, "rx")?;
    let rz = int_in(get(o, "rz"), -REGION, REGION, "rz")?;
    let top = match get(o, "top") {
        Json::Null => None,
        v => {
            let (lo, hi) = top_limits(&d);
            Some(int_in(v, lo, hi, "top")?)
        }
    };
    if !maps.available() {
        return Err(Error::new("unavailable", NO_WORLD));
    }
    let r = maps
        .region(&d, rx as f64, rz as f64, top.map(|t| t as f64))
        .map_err(map_err)?;
    let (names, idx, h, chunks) = match &r.map {
        Some(m) => (
            j::a(
                m.names
                    .iter()
                    .map(|n| n.as_deref().map_or(Json::Null, j::s))
                    .collect(),
            ),
            j::s(&b64_encode(&m.idx)),
            j::s(&b64_encode(&m.h)),
            m.chunks,
        ),
        None => (j::a(vec![]), Json::Null, Json::Null, 0),
    };
    Ok(j::o(vec![
        ("rx", j::i(r.rx)),
        ("rz", j::i(r.rz)),
        ("mtime", j::n(r.mtime)),
        ("chunks", j::i(chunks as i64)),
        ("names", names),
        ("idx", idx),
        ("h", h),
    ]))
}

pub fn map_index(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    index_of(&svc.maps, args_of(args, &["dim"])?)
}

pub fn map_region(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    region_of(&svc.maps, args_of(args, &["dim", "rx", "rz", "top"])?)
}

/// world.js `mapRefresh`: the server writes its chunks (`save-all flush`), then the cached regions are forgotten. `flush: false`: plain
/// `save-all`, which does not make the server wait for the disk (the saves while somebody looks at a map, remote_where.js `mapWatch`).
pub fn map_refresh(svc: &Arc<Service>, args: &Json) -> Result<Json, Error> {
    let flush = match get(args_of(args, &["flush"])?, "flush") {
        Json::Null => true,
        v => v
            .bool()
            .ok_or_else(|| Error::invalid("flush: true or false"))?,
    };
    rcon(
        svc,
        if flush { "save-all flush" } else { "save-all" },
        "refreshing the map needs RCON (save-all)",
    )?;
    svc.maps.invalidate();
    Ok(j::o(vec![("ok", j::b(true))]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn a(s: &str) -> Json {
        Json::parse(s).expect("json")
    }
    fn fixtures() -> MapStore {
        MapStore::new(
            Some(PathBuf::from(format!(
                "{}/tests/fixtures/mca",
                env!("CARGO_MANIFEST_DIR")
            ))),
            4,
        )
    }

    /// A small fake world: stone up to y 62, an oak log and leaves above it at x=0; the chunk at x >= 16 is not loaded.
    fn fake<'a>() -> Column<'a> {
        Box::new(|x, y, _z| {
            if x >= 16 {
                return None;
            }
            Some(match y {
                ..=62 => (K::Solid, "stone".into()),
                63 if x == 0 => (K::Solid, "oak_log".into()),
                64 if x == 0 => (K::Solid, "oak_leaves".into()),
                63 if x == 1 => (K::Partial, "short_grass".into()),
                _ => (K::Air, "air".into()),
            })
        })
    }

    #[test]
    fn console_where_surface_live_then_saved_then_none() {
        let none = MapStore::new(None, 4);
        let got =
            |x| surface_of(vec![("Pit1".into(), fake())], &none, "overworld", x, 0).to_string();
        assert_eq!(got(0), r#"{"y":62,"block":"stone","from":"Pit1"}"#);
        assert_eq!(got(1), r#"{"y":62,"block":"stone","from":"Pit1"}"#);
        // the bot has no such chunk and no world folder: no answer
        assert_eq!(
            got(20),
            r#"{"y":null,"why":"no bot has that chunk loaded and the saved world has no ground there"}"#
        );
        // a loaded column without ground
        let air: Column = Box::new(|_, _, _| Some((K::Air, "air".to_string())));
        assert_eq!(
            surface_of(vec![("B".into(), air)], &none, "overworld", 0, 0).to_string(),
            r#"{"y":null,"why":"no ground"}"#
        );
    }

    #[test]
    fn console_where_surface_from_the_region_fixture() {
        let m = fixtures();
        let dir = m.dir_of("overworld").unwrap();
        let mut seen = 0;
        for (x, z) in [
            (0, 0),
            (5, 9),
            (100, 200),
            (511, 511),
            (2560, 2560),
            (2600, 2700),
        ] {
            let want = mca::top_at(&dir, x, z, &mca::ground);
            let got = surface_of(vec![], &m, "overworld", x, z);
            match want {
                Ok(Some((y, b))) => {
                    seen += 1;
                    assert_eq!(got.get("y").int(), Some(y as i64));
                    assert_eq!(got.get("block").str(), Some(b.as_str()));
                    assert_eq!(got.get("from").str(), Some("saved world"));
                }
                _ => assert!(got.get("y").is_null()),
            }
        }
        assert!(seen > 0, "the fixture has ground somewhere");
    }

    #[test]
    fn console_where_map_index_and_region_shapes() {
        let m = fixtures();
        let ix = index_of(&m, a(r#"{"dim":"overworld"}"#).obj()).unwrap();
        assert_eq!(ix.get("dim").str(), Some("overworld"));
        assert!(!ix.get("regions").items().is_empty());
        let r = region_of(&m, a(r#"{"dim":"overworld","rx":0,"rz":0}"#).obj()).unwrap();
        let idx = crate::proto::json::b64_decode(r.get("idx").str().unwrap()).unwrap();
        let h = crate::proto::json::b64_decode(r.get("h").str().unwrap()).unwrap();
        assert_eq!((idx.len(), h.len()), (512 * 512, 512 * 512));
        assert!(r.get("chunks").int().unwrap() > 0);
        // the reply over the socket: about 700 kB for one full region (unit page)
        let line = r.to_string().len();
        assert!(line > 600_000 && line < 800_000, "{line}");
        // a missing file: no map
        let r = region_of(&m, a(r#"{"rx":9,"rz":9,"top":10}"#).obj()).unwrap();
        assert_eq!(
            r.to_string(),
            r#"{"rx":9,"rz":9,"mtime":0,"chunks":0,"names":[],"idx":null,"h":null}"#
        );
    }

    #[test]
    fn console_where_refusals() {
        let m = fixtures();
        let none = MapStore::new(None, 4);
        let bad = |r: Result<Json, Error>| r.unwrap_err();
        assert_eq!(bad(index_of(&none, &[])).status, 503);
        assert_eq!(bad(index_of(&none, &[])).msg, NO_WORLD);
        assert_eq!(
            bad(region_of(&none, a(r#"{"rx":0,"rz":0}"#).obj())).status,
            503
        );
        for s in [
            r#"{"rx":0.5,"rz":0}"#,
            r#"{"rx":58601,"rz":0}"#,
            r#"{"rx":0}"#,
            r#"{"rx":"0","rz":0}"#,
            r#"{"rx":0,"rz":0,"top":321}"#,
            r#"{"rx":0,"rz":0,"top":2.5}"#,
            r#"{"dim":"nether","rx":0,"rz":0,"top":-1}"#,
            r#"{"dim":"../x","rx":0,"rz":0}"#,
            r#"{"dim":"a:../b","rx":0,"rz":0}"#,
            r#"{"dim":7,"rx":0,"rz":0}"#,
        ] {
            assert_eq!(bad(region_of(&m, a(s).obj())).status, 400, "{s}");
        }
        assert_eq!(bad(index_of(&m, a(r#"{"dim":"x y"}"#).obj())).status, 400);
        assert!(region_of(
            &m,
            a(r#"{"dim":"the_nether","rx":-58600,"rz":58600,"top":256}"#).obj()
        )
        .is_ok());
        assert!(region_of(
            &m,
            a(r#"{"dim":"twilightforest:twilight_forest","rx":0,"rz":0}"#).obj()
        )
        .is_ok());
    }

    /// A service on a fresh data dir, with `--world` when given.
    fn svc_with(tag: &str, world: Option<&str>) -> Arc<Service> {
        let d = std::env::temp_dir().join(format!("console_where_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("data dir");
        let mut args: Vec<String> = vec![
            "--socket".into(),
            d.join("h.sock").display().to_string(),
            "--data".into(),
            d.display().to_string(),
            "--server".into(),
            "127.0.0.1:1".into(),
        ];
        if let Some(w) = world {
            args.extend(["--world".into(), w.into()]);
        }
        let cfg = super::super::Config::from_args(&args).expect("config");
        Service::new(cfg).expect("service")
    }

    /// The whole path of a request line (parse, handle, the console methods) with `--world` on the fixture: the reply line of one full region.
    #[test]
    fn console_where_region_over_the_socket_path() {
        let w = format!("{}/tests/fixtures/mca", env!("CARGO_MANIFEST_DIR"));
        let svc = svc_with("sock", Some(&w));
        let line = super::super::socket::answer(
            &svc,
            r#"{"v":1,"id":7,"m":"map_region","a":{"dim":"overworld","rx":0,"rz":0}}"#,
        );
        let v = Json::parse(&line).expect("reply json");
        assert_eq!(
            v.get("ok").bool(),
            Some(true),
            "{}",
            &line[..line.len().min(300)]
        );
        assert_eq!(v.get("id").int(), Some(7));
        let r = v.get("r");
        assert_eq!(
            crate::proto::json::b64_decode(r.get("idx").str().unwrap())
                .unwrap()
                .len(),
            512 * 512
        );
        eprintln!(
            "console_where: one full region's reply line is {} bytes",
            line.len()
        );
        assert!(
            line.len() > 600_000 && line.len() < 800_000,
            "{}",
            line.len()
        );
        let ix = super::super::socket::answer(&svc, r#"{"v":1,"id":8,"m":"map_index","a":{}}"#);
        assert!(
            ix.contains(r#""ok":true"#) && ix.contains(r#""regions":[{"rx""#),
            "{ix}"
        );
        let bad = super::super::socket::answer(
            &svc,
            r#"{"v":1,"id":9,"m":"map_region","a":{"rx":0,"rz":0,"x":1}}"#,
        );
        assert!(bad.contains(r#""ok":false"#), "{bad}");
    }

    #[test]
    fn console_where_surface_arguments() {
        let svc = svc_with("args", None);
        for s in [
            r#"{"x":29999001,"z":0}"#,
            r#"{"x":0.5,"z":0}"#,
            r#"{"z":0}"#,
            r#"{"x":0,"z":0,"dim":"no such"}"#,
            r#"{"x":0,"z":0,"y":1}"#,
        ] {
            assert_eq!(surface(&svc, &a(s)).unwrap_err().status, 400, "{s}");
        }
        assert_eq!(
            surface(
                &svc,
                &a(r#"{"x":-29999000,"z":0,"dim":"minecraft:the_end"}"#)
            )
            .unwrap()
            .get("y"),
            &Json::Null
        );
        assert_eq!(map_index(&svc, &a("{}")).unwrap_err().status, 503);
        assert_eq!(map_refresh(&svc, &a("{}")).unwrap_err().status, 503);
        let r = |s| map_refresh(&svc, &a(s)).unwrap_err().status;
        assert_eq!(r(r#"{"flush":false}"#), 503);
        assert_eq!(r(r#"{"flush":1}"#), 400);
        assert_eq!(
            super::super::players::players(&svc, &a("{}"))
                .unwrap_err()
                .status,
            503
        );
    }
}
