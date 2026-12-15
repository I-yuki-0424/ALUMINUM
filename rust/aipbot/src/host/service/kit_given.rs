//! The given kit (`BUILD_KIT=given`): the stacks a stroke needs put straight into the bot's pack by RCON, to measure placement without the
//! supply (docs/proposed/build-order/unit-sweep-kit.md). Only on the simulated server or a T26 test world ([`allowed_on`]); every use is
//! logged as `[kit] given`, so a result cannot be taken for one with supply.

use super::rcon_link::{give_allowed, RconLink, Reply};
use super::Service;
use crate::build::supply::{self, get, Hands};
use crate::build::sweep::kit::{self, Body, Short, Source};
use crate::build::sweep::types::Stroke;
use crate::nav::env::Step;
use crate::work::ordmap::Counts;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// Whether the given kit may be used, else why not. A T26 test world is told by all three marks its harness sets (scripts/t26/profile.sh
/// `tw_bot_env`): the server is `mc` (the standing worlds are `creative` and `survival`), `T26_WORLD` is 1..9 and `TW_PROFILE` is set.
pub fn allowed_on(
    simulated: bool,
    server: &str,
    t26: Option<&str>,
    profile: Option<&str>,
) -> Result<(), String> {
    let world = t26.is_some_and(|w| w.len() == 1 && ("1"..="9").contains(&w));
    if simulated
        || (server.split(':').next() == Some("mc")
            && world
            && profile.is_some_and(|p| !p.is_empty()))
    {
        return Ok(());
    }
    Err(format!(
        "BUILD_KIT=given refused: {server} is neither the simulated server nor a T26 test world (the given kit puts items into the pack by RCON)"
    ))
}

/// The given kit of one bot.
#[derive(Clone)]
pub struct Given {
    rcon: Arc<RconLink>,
}

/// The reply of a command, waited for tick by tick (the simulator answers between two ticks).
async fn answer(h: &Hands, rx: Receiver<Reply>) -> Reply {
    loop {
        match rx.try_recv() {
            Ok(r) => return r,
            Err(TryRecvError::Empty) => h.sleep(50.0, "server: given kit").await,
            Err(TryRecvError::Disconnected) => return Err("rcon: the link is gone".into()),
        }
    }
}

impl Given {
    /// Refused outside the simulated server and the test worlds ([`allowed_on`]).
    pub fn new(rcon: Arc<RconLink>, world: Result<(), String>) -> Result<Given, String> {
        world?;
        Ok(Given { rcon })
    }
    /// The given kit on this service's server.
    pub fn of(svc: &Service) -> Result<Given, String> {
        let env = |k: &str| std::env::var(k).ok();
        let world = allowed_on(
            svc.simulated,
            &svc.cfg.server,
            env("T26_WORLD").as_deref(),
            env("TW_PROFILE").as_deref(),
        );
        world.clone()?;
        Given::new(
            svc.rcon
                .clone()
                .ok_or("BUILD_KIT=given needs the host's RCON")?,
            world,
        )
    }

    /// The pack's loose stacks brought up to `want`, no more than fits; what is not wanted goes when the pack is full (never the bot's own).
    /// The commands of one refill go out together.
    async fn top_up(&mut self, b: &mut Body<'_>, want: &Counts) -> Result<(), String> {
        let h = b.hands;
        let size = |k: &str| supply::stack_of_bot(&h.io.bot(), k);
        let miss = kit::missing(want, &kit::loose(&h.pack()));
        let slots: f64 = miss.iter().map(|(k, n)| (n / size(k)).ceil()).sum();
        let mut open = Vec::new();
        if slots + 1.0 > h.free_slots() {
            for (k, _) in kit::loose(&h.pack()) {
                if !supply::has(want, &k) && !kit::own(&k, b.temp.as_deref()) {
                    let c = format!("clear {} minecraft:{k} 2304", h.name);
                    open.push(self.rcon.command(&c));
                }
            }
            let any = !open.is_empty();
            for rx in open.drain(..) {
                answer(h, rx).await?;
            }
            if any {
                h.sleep(100.0, "server: given kit").await;
            }
        }
        let mut log = Vec::new();
        let mut free = h.free_slots() - 1.0;
        for (k, n) in &miss {
            let st = size(k);
            // what fits into begun stacks, then whole slots
            let part = kit::room(&h.pack(), k, st) - (h.free_slots() - 1.0).max(0.0) * st;
            let n = n.min(part + free.max(0.0) * st).floor();
            if n < 1.0 {
                continue;
            }
            free -= ((n - part) / st).ceil().max(0.0);
            let cmd = format!("give {} minecraft:{k} {n}", h.name);
            let rx = self.rcon.command_if(&cmd, give_allowed);
            open.push(rx);
            log.push((cmd, k.clone(), n));
        }
        for (rx, (cmd, ..)) in open.into_iter().zip(&log) {
            let r = answer(h, rx).await?;
            if !r.contains("Gave ") {
                return Err(format!("{cmd}: {r}"));
            }
        }
        if !log.is_empty() {
            let l: Vec<String> = log.iter().map(|(_, k, n)| format!("{n} {k}")).collect();
            (b.log)(&format!("[kit] given: {} {}", h.name, l.join(", ")));
        }
        // the pack shows it a moment later
        let t = h.date_now() + 1000.0;
        while !log.is_empty() && h.date_now() < t {
            let now = kit::missing(want, &kit::loose(&h.pack()));
            if log
                .iter()
                .all(|(_, k, n)| get(&miss, k) - get(&now, k) >= *n || get(&now, k) <= 0.0)
            {
                break;
            }
            h.sleep(50.0, "server: given kit").await;
        }
        Ok(())
    }
}

impl Source for Given {
    /// Food and pickaxes only: the blocks come with every refill.
    fn fetch<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        _strokes: &'a [&'a Stroke],
    ) -> Step<'a, Result<Short, String>> {
        Box::pin(async move {
            self.top_up(b, &kit::extras()).await?;
            Ok(Counts::new())
        })
    }
    fn refill<'a>(
        &'a mut self,
        b: &'a mut Body<'_>,
        next: &'a [&'a Stroke],
        _later: &'a [&'a Stroke],
        _off: [i32; 3],
    ) -> Step<'a, Result<Short, String>> {
        Box::pin(async move {
            let want = kit::wants(next);
            let mut all = want.clone();
            let have = kit::loose(&b.hands.pack());
            // blocks to climb to a lane with
            let climb = b.temp.clone().map(|t| (t, 128.0));
            for (k, n) in kit::extras().into_iter().chain(climb) {
                // food for the next strokes, a pickaxe for a block in the way
                if get(&have, &k) < (n / 2.0).max(1.0) {
                    kit::raise(&mut all, &k, n);
                }
            }
            self.top_up(b, &all).await?;
            if let Some(s) = next.first() {
                kit::arrange(b.hands, &s.items).await?;
            }
            Ok(kit::missing(&want, &kit::loose(&b.hands.pack())))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_given_is_refused_outside_the_test_worlds() {
        let p = Some("fabric-1.21.1");
        assert_eq!(allowed_on(true, "sim:25565", None, None), Ok(()));
        assert_eq!(allowed_on(false, "mc:25565", Some("6"), p), Ok(()));
        for (server, w, p) in [
            ("creative:25565", Some("1"), p),
            ("survival:25565", Some("2"), p),
            ("mc:25565", None, p),
            ("mc:25565", Some("0"), p),
            ("mc:25565", Some("12"), p),
            ("mc:25565", Some("6"), None),
            ("mc.example.org:25565", Some("6"), p),
        ] {
            let e = allowed_on(false, server, w, p).expect_err(server);
            assert!(e.contains("refused") && e.contains(server), "{e}");
            let link = Arc::new(RconLink::direct(std::sync::mpsc::channel().0));
            assert_eq!(Given::new(link, Err(e.clone())).err(), Some(e));
        }
    }
}
