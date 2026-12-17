# Real-server evaluation on three worlds in parallel: rules and result (plan 101, task t18)

This page holds the conditions and decision rules of the real-server evaluation `scripts/eval/plans/final-real.txt`, committed before the first measured run, and (below the line "Result") what the runs gave.

## Rules, fixed before the first measured run (2026-12-17; not changed after the first result)

**Commit under test.** `bc1a83772a61c348ceb2d9b96258935f6971bebd`, the gated commit of `docs/results/eval-101-sim.md`. The runs use a detached checkout of exactly that commit plus the one commit that adds this page,
the plan file and the report's server table (`scripts/eval/report.py`, its test): no bot, server or harness code differs. The bot host is built once, before the first run. A fault found becomes a finding; no bot code is changed.

**Conditions** (the plan file is the truth). Each on three real Fabric 1.21.1 test worlds (1, 2, 3) at the same time, one condition after the other, 4 bots, `supply`, 20 ticks/s, early stop off:

| batch | condition | blueprint | ground | game min | builder | set beside |
|---|---|---|---|---|---|---|
| A | `a/sweep` | main storage, region `202,30,172,281,53,196` | superflat, world seeds 1601, 1602, 1603 | 30 | sweep (`BUILD_SWEEP=1`) | simulated `a/sweep` |
| B | `c/old` | `easy-ironfarm-lowcost` | three new random natural worlds (seeds drawn from the label) | 60 or until done | old (the default) | simulated `c/old` |
| C | `a/old` | as A | as A, the same seeds | 30 | old | simulated `a/old` |

- **Builder of batch B.** The simulated report says "Recommendation: not decided", so it recommends no new default, and the builder in force stays the old one (`BUILD_SWEEP` off). B therefore runs the old builder.
- **If the time runs out, C is left out**, with the reason written down.

**When the simulator counts as confirmed for a condition.** Only if the condition has 3 valid real worlds and their median lies inside the simulated min to max range widened by 15 % (minimum x 0.85, maximum x 1.15),
in new right cells per crew game minute, both counted by the server's judge:

| condition | simulated min to max (5 seeds) | widened by 15 % |
|---|---|---|
| `a/sweep` | 799.9 to 806.5 | 679.9 to 927.5 |
| `c/old` | 14.7 to 19.6 | 12.5 to 22.6 |
| `a/old` | 15.3 to 25.8 | 13.0 to 29.7 |

Outside it: not confirmed. Fewer than 3 valid worlds: INCONCLUSIVE, neither confirmed nor refuted. The verdict is about the rate only; wrong cells and containers are reported beside it.

**When a world is INVALID.** When the harness says so (`scripts/t26/validity.js`), and also when the server ran below 19 ticks/s over a window of more than 10 s during the measured run: game time is read every 2 s
through one open RCON session, and for each sample the shortest window after it that is longer than 10 s is judged. Setup (world generation, stock) and the judge's readout are outside the measured run. An INVALID world is
repeated at most twice, on its own seed. It stays in the list of INVALID runs.

**Before each batch:** the gate is idle and `main-stage` has no commit it has not judged, no deploy is running, worlds 1 to 3 are free, memory and load are noted. No build and no bench is started beside a batch. If the gate
starts by itself during a batch (somebody else's push), the batch goes on and the tick rule above decides; the page says so.

**Known differences between the real and the simulated runs, not removed:** the real servers have view distance 10 (the simulated one 32; the bots ask for 32 in both); seeds and sites of the natural worlds are others than
the five simulated ones (the spread of the ground is part of the sample); the flat worlds have the crew's normal start cells, the simulated ones `MS_START_SEED` 1 to 5.

A plumbing check with 2 game minutes under another label (`t101-smoke`) comes before the measured runs; its numbers are not used.
