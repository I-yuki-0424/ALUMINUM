# Unit bp-machines: circuits that fire during the build, order faults and the dry build's false faults (TASK-20261214-098, 2026-12-14)

This unit works through the survey's `circuit_fired` row, the dry-build (`plan_fault`) faults, and the order-caused wrong cells of unit-bp-survey.md and unit-bp-sizes.md. Each row ends fixed or explained below.

## Result

- **SelectiveShulker (`circuit_fired`): 3 wrong -> 1.**
  - A piston no longer pushes the column up one cell.
  - The cell left is a composter at `level=1`. That level is made by composting an item (a chance), not by a placement, so it is not an order fault.
  - The row is still not `built`. The run state went from `finished` to `stalled`: the builder retries the composter (clear, place, `got composter[level=0]`) until the stall stop. That is the `unplaceable_state` class, not this unit's.
- **temp-original (bp-sizes, 4 bots):**
  - Firings in the middle of the build went from 32 to 0, and wrong cells from 54 to 28.
  - No cell now holds a displaced block (`air <- observer` / `air <- dropper` are gone).
- **Dry build** (`aipbot sequence verify --whole` of the static order, 60 blueprints, final HEAD): 10,790 faults -> 10,685; blueprints with 0 faults 19 -> 21. **CI-build: 0 -> 0**, both the owner's copy and `tests/fixtures/CI-build.litematic` (4 bots: 1,899 cells, PASS).
- **Control:** `1gt_dropper_line_observer` (built before) is still built: 0 / 117 wrong, finished in 2.9 game minutes.
- **The 90m and 100m dropper lines:**
  - Their dry builds pass now: 33 and 32 faults -> 0, all false.
  - Their Rust-server builds still stall. The cause is the temporary plain `rail` the kit does not hold, which is outside this unit's files (see below).

All runs were on the PC: dry builds with `RUST_ON=pc`, builds with `MSBENCH_ON=pc JUDGE=1`. The blueprints are the owner's files in `/mnt/data/forgeaip-play/schematics/pc-20261214/`, not in this repository.

## Changes

1. **The dry build's state comparison** (`sequence/dry.rs` `holds_decided`; also used by `repair.rs` and `procs.rs`).
   - A property the blueprint does not name is now free, as in `state::matches`.
   - Blueprints from before 1.17 have no `waterlogged` on their rails, while the 1.21.1 state has `waterlogged=false`. Every such rail was a `Disturbed` fault on the step that placed it.
   - Test: `dry_a_legacy_rail_without_waterlogged_holds`.
2. **An observer that watches a piston head** (`machine.rs` `watches_head`, `job.rs` `late_observer`, `job/work.rs` `head_waits`).
   - The head is in the blueprint because the machine has run: the piston is placed retracted and extends only when power comes.
   - Often that power comes only when the late stage fills the chest a comparator reads.
   - Such an observer is now placed in the late stage, once the head stands. Only the stall rule's relaxed mode bypasses the wait. Before this, the observer saw the head arrive and fired the machine a second time.
   - Test: `machine_observer_watching_a_piston_head`.
3. **The survey's "other phase" of an extended sticky piston** (`survey.rs`).
   - A sticky piston that the blueprint shows extended, and that the world holds retracted with nothing built in front of it, has never run.
   - The block it would have pulled now goes into its own blueprint cell, two in front.
   - Before, the survey switched to the pulled phase and placed that block into the head's cell. When the machine ran, the piston pushed it on, and the move fired the observers around it. In SelectiveShulker that observer was the one watching the head, which led to the column push.
   - Test: the `sv6` case of `pistons_other_phase_in_the_survey`.
4. **Two observer order rules of the old builder** (`machine.rs` `waits`, `rests`, `chain`).
   - **Rests:** an observer whose watched cell rests on it (a repeater or comparator on an observer facing up, by the recipe's `deps`) no longer waits for that cell.
     - It was a two-way wait: the cell waits for its support, and the observer waited for the cell.
     - The stall rule then relaxed every order rule at once.
     - The static order already does this (`edges.rs` `early_obs`).
   - **Chain:** an observer that watches another observer also waits for the cells further down that chain.
     - In temp-original, the relaxed burst placed such chains out of order.
     - The lower observer saw the upper one change and fired a sticky piston by quasi-connectivity, 32 times.
   - Test: `machine_observer_rests_and_chain`.

Which side holds each rule:
- Change 1 is the dry build's own comparison.
- Change 2 (late observer) is in the old builder only. The static order has no edge for it, because the dry build does not model contents; this stays open there.
- Change 3 is the old builder's survey; the static order never places the pulled phase.
- The rests rule was already in the static order (`early_obs`).
- The chain rule is in the old builder only (see "tried and dropped").

Files outside the task's list: `survey.rs` (change 3), `job.rs`, `job/stage.rs` and `job/work.rs` (where the old builder reads changes 2 and 4), `sequence/{dry,repair,procs,mod}.rs` (change 1 and its test).

The owner's sorter rule (rule 1, lower hopper contents before the upper) is untouched: no contents order and no `contents_first` code changed. No device class was added to `circuits/rules.rs`.

## Rows before -> after

Builds: `MS_LITEMATIC=<file> JUDGE=1 BOTS=<n> GAME_MIN=<m> CKPT=0 MSBENCH_ON=pc scripts/sim/msbench.sh`. Results are in `/mnt/data/forgeaip-play/t26/out/msbench-pc/*-t11*`.

| blueprint | class before | judge before | judge after | firings before -> after | what is left |
|---|---|---|---|---|---|
| SelectiveShulkerCallLine (1 bot) | circuit_fired | 3 / 80 wrong | 1 / 80 (`composter <- composter`) | the column push -> none | composter `level=1` is unplaceable (`parked: got composter[level=0]`) |
| temp-original (4 bots) | stall | 54 / 780 | 28 / 780 | 32 mid-build -> 0 | `powered_rail <- air` 8 (the temporary rail is missing), chests and contents, `no stance` |
| 100m_s_dropper_line (1 bot) | stall | 30 / 114 | 30 / 114 | - | `place powered_rail: ?` 29, `place rail: parked: missing_item rail` 1 |
| temp-original-1slice (4 bots) | wrong_cells | 114 / 1560 (done, 60 min) | 117 / 1560 (stalled at 57 min) | 7 mid-build -> 0; 33 after a source stood -> 34 | `no stance` 42, `out of stock: chest` 17, rails (temporary rail); still 4 `air <- observer` and 1 `white_shulker_box <- composter` from firings after the sources stood: not diagnosed |
| 1gt_dropper_line_observer (control, 1 bot) | built | 0 / 117 | 0 / 117 | 0 -> 0 | - |

### Dry-build faults, before -> after (the static order of `aipbot sequence static --bots N`, verify `--whole`)

Only the rows that changed; the other 54 are equal.

| blueprint | before | after |
|---|---|---|
| 100m_s_dropper_line | 33 {Disturbed:33} | 0 |
| 90m_s_dropper_line | 32 {Disturbed:32} | 0 |
| SelectiveShulkerCallLine | 9 {Disturbed:6,Outside:1,Refused:1,Spill:1} | 4 {Disturbed:1,Outside:1,Refused:1,Spill:1} |
| 1.16locked acaciachan 8gt box sorter v4 | 10 {Disturbed:4,Final:1,NoClick:3,Refused:2} | 6 {Final:1,NoClick:3,Refused:2} |
| Mechanists_DigSort_v6 | 430 (Disturbed 111) | 400 (Disturbed 81) |
| DigSort_V4-CL | 556 | 555 |
| **CI-build** | **0** | **0** |
| all 60 | 10,790 | 10,685 |

The four SelectiveShulker faults left are explained:
- `Disturbed white_concrete -> piston_head`: the torch is `lit=false` only once the chest the comparator reads holds its item, and the dry build does not model contents (`fills_unmodelled=1`).
- `Outside`: the same push, which moved the concrete out of the box.
- `Refused air`: the untemp of a temporary block.
- `Spill composter`: the composter level.

## Explained, not fixed here

- **Dropper lines 90m / 100m (`stall`): the survey's lead was incomplete.**
  - The two-way wait (rail on its observer, observer on its watched rail) is real, and the rests rule removes it.
  - But the builder still stalls: the rail plan (`build/rails.rs`, `job/rails.rs` `rail_hold`) needs a temporary plain `rail` for each row's first step.
  - The kit holds only the blueprint's items: `scripts/t26/build_t.js` stocks `target.items` of the JS target, and no `rail` is in it. So that task parks with `missing_item rail`, and `rail_hold` holds the whole group.
  - The stall log says `ready` for these held tasks, because `why_not` does not report `rail_hold`.
  - Fix, for the supply owner: temporary rails in the bill (or the kit) whenever `rail_groups()` has temps.
  - The same `missing_item rail` shows in temp-temp1 and temp-original.
- **The other bp-sizes `wrong_cells` rows** (temp-original-1slice, temp-sloce-bace, the three storage slices, the 16-wide crops):
  - The cells are mostly `X <- air`, tasks never tried by time-up: `place observer: ?` 61 to 607 per run, plus `no stance`.
  - Those are time and reach, not order.
  - Mid-build firings were 7 (1slice), 4 (bulk-2-2) and 40 (bulk-4-2-single) before this unit. Their pattern is the same observer / note_block / sticky_piston chain as temp-original, fixed above, but these rows were not rerun.
- **`bubble_column` in 8gt Water Stream:** not reached in this unit, still open.
- **A static-order observer-chain edge was tried and dropped.**
  - The edge went from the cell over a resting observer to the observer that watches that observer.
  - Gain: the three storage slices and temp-original-1slice went from 12 / 12 / 12 / 4 faults to 0.
  - Loss: compact_bulk went from 718 to 1,148, all water leaving its basin (`Outside water` 278 -> 633) in the reshuffled order.
  - The edge needs the fluid order made robust first. The old builder keeps the chain rule.

## Questions for the owner

- **A redstone torch that is `lit=false` in the blueprint** (inverted by a comparator that reads a container): should its contents go before the torch, so that the torch is placed unlit?
  - Today the torch is placed lit, fires its piston once, and the machine sets itself right when the late stage fills the chest.
  - That rule would be a device class (CIRCUIT-CLASSES-v1 section 4), so it was not added.

## Checks

All on the final HEAD:

- Tests, filtered, on the PC (`RUST_ON=pc RUST_JOBS=4 ... cargo test --release -q --lib <filter>`), all pass:
  - `survey` 3, `machine` 6, `dry_` 2, `a_state_holds` 1, `build::sequence::` 59 (1 ignored as before), `build::job` 11, `build::` 105 (2 ignored).
- `cargo clippy --lib --tests -D warnings` finds one error, in `circuits/rules.rs:516` (`unnecessary_get_then_check`). This unit did not touch that file and left it alone: that file is only for owner-given rules.
- `cargo fmt --check` lists diffs only in files this unit did not touch (`bot.rs`, `skills/mod.rs`, `pit_job.rs`, `world/store.rs`).
