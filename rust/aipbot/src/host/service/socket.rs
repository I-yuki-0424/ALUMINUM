//! The control socket: a unix socket (mode 0600) and nothing else. Each client gets a reader thread (lines up to `proto::MAX_LINE`, a
//! longer line closes the connection) and a writer thread fed by a bounded queue (a client that does not read is dropped, it never
//! blocks the host). At most [`MAX_CLIENTS`] at once. A request that takes long and needs no service state (the Litematica preview, a
//! pure function of a file) is answered from a worker thread of its own through the same writer queue, so the requests behind it on
//! the connection (the console's metrics poll) are answered meanwhile; replies carry the request's `id`, the client matches by it. The
//! console's player list and map reads (RCON round trips, region decodes: players.rs, world_view.rs) run the same way.

use super::proto;
use super::Service;
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::Duration;

pub const MAX_CLIENTS: usize = 4;
/// Previews computed at once (each is a thread running for seconds): more are refused as `unavailable`.
pub const MAX_PREVIEWS: usize = 4;
static PREVIEWS: AtomicUsize = AtomicUsize::new(0);
/// Player lists and map reads answered at once off the reader thread (RCON waits, region decodes); more are refused as `unavailable`.
pub const MAX_READS: usize = 4;
static READS: AtomicUsize = AtomicUsize::new(0);

/// The console methods that wait on RCON or decode a region file (players.rs, world_view.rs).
const SLOW_CONSOLE: [&str; 4] = ["players", "map_index", "map_region", "map_refresh"];

/// Lines queued for one client before it counts as gone.
pub const QUEUE: usize = 4096;

/// A client's outgoing side.
pub struct Out {
    tx: SyncSender<String>,
    open: Arc<AtomicBool>,
}

impl Clone for Out {
    fn clone(&self) -> Self {
        Out {
            tx: self.tx.clone(),
            open: self.open.clone(),
        }
    }
}

impl Out {
    pub fn alive(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    /// Queues a line; false (and the client is closed) when it is gone or its queue is full.
    pub fn send(&self, line: &str) -> bool {
        if !self.alive() {
            return false;
        }
        match self.tx.try_send(line.to_string()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.open.store(false, Ordering::SeqCst);
                false
            }
        }
    }
}

/// Binds the socket: an old socket file at the path is replaced, anything else there is an error; the file is made 0600.
pub fn bind(path: &Path) -> std::io::Result<UnixListener> {
    if let Ok(m) = std::fs::symlink_metadata(path) {
        if m.file_type().is_socket() {
            std::fs::remove_file(path)?;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "a file that is not a socket is in the way",
            ));
        }
    }
    let l = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(l)
}

/// The accept loop (its own thread).
pub fn accept(l: UnixListener, svc: Arc<Service>) {
    for s in l.incoming() {
        let Ok(mut s) = s else { continue };
        if svc.clients() >= MAX_CLIENTS {
            let e = proto::Error::new("unavailable", "too many clients");
            let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
            let _ = writeln!(s, "{}", proto::refuse(0, &e));
            continue;
        }
        let _ = client(s, svc.clone());
    }
}

fn client(s: UnixStream, svc: Arc<Service>) -> std::io::Result<()> {
    let w = s.try_clone()?;
    w.set_write_timeout(Some(Duration::from_secs(5)))?;
    let (tx, rx) = sync_channel::<String>(QUEUE);
    let open = Arc::new(AtomicBool::new(true));
    let out = Out {
        tx: tx.clone(),
        open: open.clone(),
    };
    let me = Out {
        tx,
        open: open.clone(),
    };
    let o2 = open.clone();
    std::thread::Builder::new()
        .name("client-w".into())
        .spawn(move || writer(w, rx, o2))?;
    svc.add_client(out);
    std::thread::Builder::new()
        .name("client-r".into())
        .spawn(move || reader(s, svc, me, open))?;
    Ok(())
}

fn writer(mut w: UnixStream, rx: Receiver<String>, open: Arc<AtomicBool>) {
    use std::sync::mpsc::RecvTimeoutError;
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(mut line) => {
                line.push('\n');
                if w.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
            // the reader ended and everything queued is written
            Err(RecvTimeoutError::Timeout) if !open.load(Ordering::SeqCst) => break,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    open.store(false, Ordering::SeqCst);
    let _ = w.shutdown(std::net::Shutdown::Both);
}

/// Splits the stream into lines (bytes; a line that is not UTF-8 is a bad request) and answers each.
fn reader(mut s: UnixStream, svc: Arc<Service>, out: Out, open: Arc<AtomicBool>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    'conn: while open.load(Ordering::SeqCst) {
        let n = match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        while let Some(p) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=p).collect();
            let line = &line[..line.len() - 1];
            if line.len() > proto::MAX_LINE {
                out.send(&proto::refuse(
                    0,
                    &proto::Error::new("bad_request", "line too long: closing"),
                ));
                break 'conn;
            }
            let reply = match std::str::from_utf8(line) {
                Ok(t) => match dispatch(&svc, t.trim_end_matches('\r'), &out) {
                    Some(r) => r,
                    // answered later, from a worker thread
                    None => continue,
                },
                Err(_) => proto::refuse(0, &proto::Error::new("bad_request", "not UTF-8")),
            };
            if !out.send(&reply) {
                break 'conn;
            }
        }
        if buf.len() > proto::MAX_LINE {
            out.send(&proto::refuse(
                0,
                &proto::Error::new("bad_request", "line too long: closing"),
            ));
            break;
        }
    }
    // the writer drains what is queued, then closes
    drop(out);
    open.store(false, Ordering::SeqCst);
}

/// One request line -> its answer line (the request runs on this thread).
pub fn answer(svc: &Arc<Service>, line: &str) -> String {
    match proto::parse_line(line) {
        Err(reply) => reply,
        Ok(r) => run(svc, r),
    }
}

fn run(svc: &Arc<Service>, r: proto::Request) -> String {
    match svc.handle(r.m) {
        Ok(v) => proto::answer(r.id, v),
        Err(e) => proto::refuse(r.id, &e),
    }
}

/// One request line of a connection: its answer line, or None when a worker thread answers it through `out` when done (the
/// Litematica preview: seconds of work on a big file, and the connection's other requests must not wait behind it).
fn dispatch(svc: &Arc<Service>, line: &str, out: &Out) -> Option<String> {
    let r = match proto::parse_line(line) {
        Err(reply) => return Some(reply),
        Ok(r) => r,
    };
    let (count, max, label, busy): (&'static AtomicUsize, usize, &str, &str) = match &r.m {
        proto::Method::Litematica(super::litematica::Req::Preview { .. }) => (
            &PREVIEWS,
            MAX_PREVIEWS,
            "preview",
            "too many previews running: try again",
        ),
        proto::Method::Console { method, .. } if SLOW_CONSOLE.contains(method) => (
            &READS,
            MAX_READS,
            "console-read",
            "too many player or map reads running: try again",
        ),
        _ => return Some(run(svc, r)),
    };
    let id = r.id;
    if count.fetch_add(1, Ordering::SeqCst) >= max {
        count.fetch_sub(1, Ordering::SeqCst);
        let e = proto::Error::new("unavailable", busy);
        return Some(proto::refuse(id, &e));
    }
    /// Gives the slot back when the worker ends, however it ends.
    struct Slot(&'static AtomicUsize);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let (svc2, out2) = (svc.clone(), out.clone());
    let spawned = std::thread::Builder::new()
        .name(label.into())
        .spawn(move || {
            let _slot = Slot(count);
            let reply = run(&svc2, r);
            out2.send(&reply);
        });
    match spawned {
        Ok(_) => None,
        Err(e) => {
            count.fetch_sub(1, Ordering::SeqCst);
            let e = proto::Error::new("internal", format!("{label} thread: {e}"));
            Some(proto::refuse(id, &e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::service::{litematica, Config};
    use std::io::{BufRead, BufReader};
    use std::time::Instant;

    /// A slow preview and a fast request on one connection: the fast one is answered first, the preview's answer follows with its id.
    #[test]
    fn a3a_a_slow_preview_does_not_block_the_connection() {
        let d = std::env::temp_dir().join(format!("aipbot-a3a-conn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("jobs")).expect("tmp dir");
        let file = "sm-8452b188-941f-487a-a5db-c4c2a9cbf322.litematic";
        std::fs::write(
            d.join("jobs").join(file),
            include_bytes!("../../../tests/fixtures/litematic/sorter-cell.litematic"),
        )
        .expect("file");
        let sock = d.join("h.sock");
        let cfg = Config::from_args(&[
            "--socket".into(),
            sock.display().to_string(),
            "--data".into(),
            d.display().to_string(),
            "--server".into(),
            "127.0.0.1:1".into(),
        ])
        .expect("config");
        let svc = Service::new(cfg).expect("service");
        let l = bind(&sock).expect("bind");
        std::thread::spawn(move || accept(l, svc));
        litematica::PREVIEW_PAUSE_MS.store(1500, Ordering::SeqCst);
        let c = UnixStream::connect(&sock).expect("connect");
        c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut w = c.try_clone().unwrap();
        let mut r = BufReader::new(c);
        let t = Instant::now();
        writeln!(
            w,
            r#"{{"v":1,"id":1,"m":"litematic_preview","a":{{"file":"{file}","pos":{{"x":0,"y":64,"z":0}}}}}}"#
        )
        .unwrap();
        writeln!(w, r#"{{"v":1,"id":2,"m":"metrics","a":{{}}}}"#).unwrap();
        let mut got: Vec<(f64, bool, f64)> = Vec::new();
        for _ in 0..2 {
            let mut l = String::new();
            r.read_line(&mut l).expect("an answer");
            let v = crate::proto::json::Json::parse(l.trim_end()).expect("json");
            got.push((
                v.get("id").num().expect("id"),
                v.get("ok").bool() == Some(true),
                t.elapsed().as_secs_f64(),
            ));
        }
        litematica::PREVIEW_PAUSE_MS.store(0, Ordering::SeqCst);
        assert_eq!(got[0].0, 2.0, "the fast request first: {got:?}");
        assert!(got[0].1 && got[0].2 < 1.0, "fast and ok: {got:?}");
        assert_eq!(got[1].0, 1.0, "the preview's answer follows: {got:?}");
        assert!(got[1].1 && got[1].2 >= 1.4, "the preview ran: {got:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
