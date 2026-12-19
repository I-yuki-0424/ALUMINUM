# Documentation map

Start of a session: search the knowledge-DB and run `schedule_check` (runtime state lives there since MASTER_GUIDANCE v11), then read
[core/GOAL.md](core/GOAL.md) (purpose, DPOD link) or [ARCHITECTURE.md](ARCHITECTURE.md) only for the sections the task needs. The rules are
[core/MASTER_GUIDANCE.xml](core/MASTER_GUIDANCE.xml); [core/STATE.yaml](core/STATE.yaml) is a frozen v10 snapshot (history, not updated).

| Where | What | Changes how |
| :-- | :-- | :-- |
| `core/` | Rules (`MASTER_GUIDANCE.xml`), goal (`GOAL.md`), frozen v10 state (`STATE.yaml`). Read only the parts a task needs. | Edited in place; `STATE.yaml` no longer updated |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Original design spec: FML3 bridge, registry injector, middleware, process model | Rarely; code wins on conflict |
| [LESSONS.md](LESSONS.md) | Incidents and the rule each one produced (read before changing LFS, Node, ports) | Append |
| `references/` | Facts: [variable_map.md](references/variable_map.md) (env vars, IPC), `forge-fml3/` (Forge source copies used to reverse-engineer the handshake, LGPL-2.1, not built), `PROJECTSTART_MANUAL` moved to archive | Rarely |
| `proposed/` | Specs and open work. **Start with [PLAN-20261212.md](proposed/PLAN-20261212.md)** (the reworked plan: goal, owner decisions of 2026-12-12, units, gates; method: [DEBUG-PLAN-20261212.md](proposed/DEBUG-PLAN-20261212.md)), then [REMAINING-WORK-20261206.md](proposed/REMAINING-WORK-20261206.md): everything still to do, ordered by dependency (its items A1, A2, A5 and B2 are superseded by the plan). The Rust server: [FABRIC-ENGINE-v1.md](proposed/FABRIC-ENGINE-v1.md) with one page per ported unit in `proposed/fabric-engine/` (`unit-*.md`, the differential test `dt.md`, the generation oracle `wg-oracle.md`, the 2026-12-03 audits `audit-*.md`), SIM-SERVER-v1 (its use as the CI backend). The Rust bot: `proposed/bot-rust/` (one page per module of `rust/aipbot`), CORE-RUST-v1. Efficiency: `proposed/efficiency/unit-*.md` (measured before/after of each unit, the repeatable simulated CI, the move_b fix). Builder: CONSTRUCT-FAULTS-v1, CIRCUIT-CLASSES-v1, [MAIN-STORAGE-v1](proposed/MAIN-STORAGE-v1.md) (the target blueprint), `proposed/build-order/` (static order planner; the sweep builder, the default (`BUILD_SWEEP=0` = off): [unit-sweep.md](proposed/build-order/unit-sweep.md)), `proposed/sim-real/unit-msbench.md` (the throughput bench). RL and ML: ROADMAP-20261030, RL-TRAINING-v2, SIM-RUST-v1, SCENARIO-v1, TRAIN-STATUS-v1, MOE-v1/v2, RL-MOVE-v3, WORKERS-v1, ACCEPTANCE-v1, OWNER-LIST-5. The fabric-engine, bot-rust and efficiency pages describe implemented work but stay here because several hundred source comments cite these paths. | New spec = new file; a unit page is written by the unit that did the work |
| `implemented/` | One file per finished system: BOT-RUST-v1, BUILD-v2, WORK-CONSOLE-v1, TEST-WORLDS-T26 (the binding test standard), CI-v1, SIM-PARITY-v1, NAV-v1, NATIVE-v1, SKILLS-v1, COMMAND-STACK-v1 (binding architecture), MIGRATION-1.21.1, SYNCMATICA-v1, OPS-GATE-DEPLOY-v1 (main-stage gate, auto-deploy), the trained experts (MOVE-v3, PIT-EXPERT-v1, EXPERTS-v1, ROUTE-v1), worlds and tooling. [REAL-WORLD-VERIFICATION-v1.md](implemented/REAL-WORLD-VERIFICATION-v1.md) is the earlier measuring standard (history since the play world was deleted) | Append a dated status note when figures go stale; do not rewrite history |
| `results/` | Results of evaluations and gate runs, with rules fixed before the run. **Start with [REPORT-101.md](results/REPORT-101.md)**: which figures count, which are withdrawn, what was not done. Its sources: [eval-101-sim.md](results/eval-101-sim.md), [eval-101-real.md](results/eval-101-real.md), [gate-101.md](results/gate-101.md) | A new page per evaluation; a later finding is added with its date |
| `guides/` | How-to: [AI_DEBUGGING.md](guides/AI_DEBUGGING.md); `guides/briefs/` = the shared instructions given to unit agents (COMMON, DT, WG, EFF) | Edited |
| `archive/` | History: before the 2026-10-30 cleanup, plus the 2026-03/04 task notes and superseded proposals archived on 2026-12-06 ([archive/README.md](archive/README.md)). Not maintained | Never |

## Knowledge-DB

Everything under `docs/` is indexed automatically after each push (search path prefix
`repos/ALUMINUM/`), which makes it searchable from every other repo's sessions. Two
consequences:

1. Give each doc a specific first heading and a one-sentence opening: the index summarises from them.
2. Problems that cost real time (cause, fix, failed attempts) go to the knowledge-DB as a `rare-case`
   note (`record_memory`), not only here. This repo's entries are tagged `forge1201-moded-aiplayer`.
   Short rule-shaped lessons also go to [LESSONS.md](LESSONS.md).

Related notes already in the knowledge-DB: `repo-notes/decision-process-order-driven/` (research method
failures: e.g. check a positive control before trusting a null result), `LLM-records/` (operational fixes).

## Task workflow

1. Pick or create the task in the knowledge-DB (schedule entry + one memory record, MASTER_GUIDANCE `<task_tracking>`); large specs go to `proposed/` and are referenced by `spec_ref`.
2. Implement; run `npm test` (see [../CLAUDE.md](../CLAUDE.md) for the docker command).
3. Record the change and `smoke_status` in the knowledge-DB, move the spec to `implemented/`, commit as
   `TASK:<id> <type>: <description>`, push.
