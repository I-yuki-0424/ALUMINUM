//! The operator's word (docs/implemented/WORK-CONSOLE-v1.md "Commands"): a direct command always wins. A bot that works on a job is taken off it for the
//! command and goes back when the command is over; a command or script that still runs is replaced; Stop stops everything, and the bot then stands until it
//! is told otherwise (its job waits for Resume, Start or an assignment). Every command leaves a line at its start (or its refusal) and one at its end.

use super::{lock, wall, Inner, Rec, Service};
use crate::proto::json::Json;
use crate::skills::runner::{j, Outcome};
use std::collections::VecDeque;

/// The command lines of the log: at most this many in [`LOG_MS`]; the rest are counted and the count is told.
const LOG_MAX: usize = 40;
const LOG_MS: f64 = 10000.0;

/// The rate limit of the command lines.
#[derive(Default)]
pub(super) struct CmdLog {
    at: VecDeque<f64>,
    skipped: u64,
}
impl CmdLog {
    /// The line as it is to be written, or None (too many just now).
    pub(super) fn pass(&mut self, now: f64, line: String) -> Option<String> {
        while self
            .at
            .front()
            .is_some_and(|t| now - t >= LOG_MS || *t > now)
        {
            self.at.pop_front();
        }
        if self.at.len() >= LOG_MAX {
            self.skipped += 1;
            return None;
        }
        self.at.push_back(now);
        Some(match std::mem::take(&mut self.skipped) {
            0 => line,
            n => format!("{line} ({n} command lines before it not shown)"),
        })
    }
}

/// A command's arguments for the log: short, on one line. Free text (a chat line may be `/login ...`) is given by its length only.
pub(super) fn args_text(a: &Json) -> String {
    if a.obj().is_empty() {
        return String::new();
    }
    let shown = |(k, v): &(String, Json)| match v.str() {
        Some(t) if matches!(k.as_str(), "text" | "message" | "password" | "token") => (
            k.clone(),
            j::s(&format!("({} characters)", t.chars().count())),
        ),
        _ => (k.clone(), v.clone()),
    };
    let a = Json::Obj(a.obj().iter().map(shown).collect());
    let t: String = a.to_string().chars().filter(|c| !c.is_control()).collect();
    format!(" {}", super::cut(&t, 120))
}

/// How far `pos` is from the x, (y,) z of a command's arguments; None: it names no place.
pub(super) fn left(a: &Json, pos: [f64; 3]) -> Option<f64> {
    let (x, z) = (a.get("x").num()?, a.get("z").num()?);
    let dy = a.get("y").num().map_or(0.0, |y| y - pos[1]);
    Some(aipcore::jsmath::hypot([
        x + 0.5 - pos[0],
        dy,
        z + 0.5 - pos[2],
    ]))
}

/// The line of a command that ended.
pub(super) fn end_line(
    name: &str,
    cmd: &str,
    args: &Json,
    o: &Outcome,
    ms: f64,
    r: &Rec,
) -> String {
    let how = if o.ok {
        "ok".to_string()
    } else {
        let why = o
            .detail
            .get("why")
            .str()
            .map_or(String::new(), |w| format!(" ({})", super::cut(w, 140)));
        format!("{}{why}", o.reason.map_or("error", |x| x.as_str()))
    };
    let far = o
        .detail
        .get("dist")
        .num()
        .or_else(|| left(args, r.snap.pos))
        .map_or(String::new(), |d| format!(", {d:.1} blocks left"));
    format!("cmd {name} {cmd}: {how} after {:.1} s{far}", ms / 1000.0)
}

impl Rec {
    /// Is the bot kept from its job `id` now: a command runs, or the operator's Stop holds it?
    pub(super) fn away(&self, id: &str) -> bool {
        self.hold.as_deref() == Some(id) || self.cmd.as_ref().is_some_and(|c| c.status == "running")
    }
}

impl Service {
    /// Ends the bot's work on its job (the job itself goes on); the id of the job when it is running. The service's lock is held.
    pub(super) fn off_job(&self, g: &Inner, n: &str) -> Option<String> {
        let id = g.bots.get(n)?.job.str()?.to_string();
        if let Some(w) = lock(&self.pits).bots.get(n).and_then(|b| b.worker.as_ref()) {
            w.cancel.cancel();
        }
        for jb in &mut lock(&self.builds).jobs {
            for b in jb.bots.iter_mut().filter(|b| b.name == n) {
                b.cancel.cancel();
                b.resume_at = None;
            }
        }
        for jb in &lock(&self.constructs).jobs {
            for b in jb.bots.iter().filter(|b| b.name == n && b.ended.is_none()) {
                b.cancel.cancel();
            }
        }
        (self.job_state(&id).as_deref() == Some("running")).then_some(id)
    }

    /// The bots may work on their jobs again (Resume, Start, an assignment).
    pub(super) fn unhold(&self, f: impl Fn(&Rec) -> bool) {
        for r in lock(&self.inner).bots.values_mut() {
            if r.hold.is_some() && f(r) {
                r.hold = None;
            }
        }
    }

    /// The running construct job that takes a bot of this name when it comes online (its crew names it), as the answer to `add_bot` says it.
    pub(super) fn claimed_by(&self, n: &str) -> Option<(String, String)> {
        lock(&self.constructs)
            .jobs
            .iter()
            .find(|jb| jb.state == "running" && jb.members.iter().any(|m| m == n))
            .map(|jb| (jb.id.clone(), jb.name.clone()))
    }

    /// Writes command lines (the service's lock is not held).
    pub(super) fn cmd_lines(&self, lines: Vec<(&'static str, String)>) {
        for (level, l) in lines {
            let l = lock(&self.cmd_log).pass(wall(), l);
            if let Some(l) = l {
                self.note(level, &l);
            }
        }
    }
}

/// `{name, job}` of the answers.
pub(super) fn said(text: String) -> Json {
    j::s(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_are_short_and_rate_limited() {
        let mut l = CmdLog::default();
        let n = (0..100)
            .filter(|_| l.pass(1000.0, "x".into()).is_some())
            .count();
        assert_eq!(n, LOG_MAX);
        let later = l.pass(1000.0 + LOG_MS, "x".into()).unwrap_or_default();
        assert_eq!(later, "x (60 command lines before it not shown)");
        let a = Json::parse(r#"{"x":3,"y":64,"z":4}"#).unwrap_or(Json::Null);
        assert_eq!(left(&a, [0.5, 64.0, 0.5]), Some(5.0));
        assert_eq!(left(&j::o(vec![]), [0.0; 3]), None);
        assert!(args_text(&j::o(vec![("a", j::s(&"y".repeat(900)))])).len() < 130);
        let t = args_text(&j::o(vec![("text", j::s("/login hunter2"))]));
        assert_eq!(t, r#" {"text":"(14 characters)"}"#);
    }
}
