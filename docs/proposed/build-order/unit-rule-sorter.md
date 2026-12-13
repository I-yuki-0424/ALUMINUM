# Unit rule-sorter: the owner's device rule 1 (sorters, double-speed sorters, lower hopper filled first) in the builder and the planner (TASK-20261214-098, 2026-12-14)

This unit implements the owner's first class rule (2026-12-14) from `docs/proposed/CIRCUIT-CLASSES-v1.md` section 4, "Rule 1". It detects sorters and double-speed sorters from a blueprint, and every builder path and the planner fill a sorter's lower hopper before its filter.

## What changed

| where | what |
| --- | --- |
| `rust/aipbot/src/circuits/rules.rs` (new) | `detect(bp)`: the sorters with upper, lower and comparator cells, `through`, sorted item and `double`. Also `counts`, `fill_order`, `conductor`, `stack_size`, and the CLI `aipbot circuits rules FILE`. |
| `rust/aipbot/src/circuits/mod.rs` | registers `rules` and the `rules` subcommand |
| `rust/aipbot/src/build/target.rs` | `Target::contents_first`: per H1 contents goal, the H2 goals that come first |
| `rust/aipbot/src/build/job.rs` | `BuildJob::contents_first_open(gi, done_now)`. `early_goal`: the lower hopper of a closed filter is set in the Place stage (`contents_task`, `contents_after`). |
| `rust/aipbot/src/build/job/work.rs` | `ready`: an H1 contents task waits for H2, relaxed mode included. It is parked and removed from the task list when H2 is parked. `why_not` says why. |
| `rust/aipbot/src/build/drive/work.rs` | the fill-at-placement shortcut (`contentsAtPlace`) skips H1 while H2 is open. A lower hopper set in the same batch counts as done. |
| `rust/aipbot/src/build/sequence/edges.rs` | `Model::fill_first`; edge Fill(H2) -> Fill(H1) with why `sorter` (`why::SORTER = 18`, `NAMES` now 19) |
| `rust/aipbot/src/build/sequence/verify.rs` | fault kind `FillOrder`: an H1 fill before H2's fill in the same replayed sequence |
| `tools/sim/src/data.rs` | `FACTS_1211` made `pub`, so the conductor table is the simulator's own and not a second copy |

The interpretation (renamed, locked, comparator direct or through a conductor, sorted item, full stack) is written out in CIRCUIT-CLASSES-v1 section 4.

## Counts on the owner's main-storage files (`aipbot circuits rules FILE`, 2026-12-14)

| file | sorters | double-speed sorters | read through a block |
| --- | --- | --- | --- |
| `/mnt/data/forgeaip-play/schematics/main-storage/mainstorage-Original-ver1.litematic` | **129** | **0** | 1 |
| `/mnt/data/forgeaip-play/schematics/owner-20261126/water-base-main-storage.litematic` | **948** | **414** | 820 |

- In `mainstorage-Original-ver1`, 128 filters hold only the renamed dummies, with an empty slot 0, so they have no sorted item. Their lower
  hoppers are empty, so no fill order applies there.
- The order applies to every sorter whose lower hopper has contents to set and whose filter has a goal. In the water base, these include the 414 double-speed sorters, whose lower hoppers hold 5 full stacks.
- `tests/fixtures/sorter-cell.litematic` holds no renamed item, so it is no sorter by this rule. The tests build their own sorter cells.

## Check

`DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q circuits::rules'` (VPS): **5 passed**.

| test | covers |
| --- | --- |
| `detects_a_sorter_and_a_double_speed_sorter` | a sorter; a double-speed sorter. Not double: one stack of 63, or one slot of another item. Ender pearls count as full at 16. |
| `rule_negatives` | unlocked lower hopper, no comparator, comparator facing away, no renamed item, no hopper below |
| `rule_comparator_through_a_block` | comparator through stone: a sorter (`through`). Through glass: not one. The conductor table, slabs included. |
| `rule_contents_order_of_a_built_target` | `Target::new` maps the filter goal to the lower hopper's goal. `contents_first_open` is open until the lower goal is done, or set in the same batch. A closed filter promotes its lower hopper's goal to Place. A plain sorter has no order. |
| `rule_planner_edge_and_verifier_fault` | `Model::fill_first` and the `sorter` edge. A dry replay filling the filter first gives one `FillOrder` fault; the right order gives none. |

## Not done / open

- `BuildJob::ready` and the placement shortcut have no direct test. There is no `JobBot` test double; the only one is the drive's
  `DBot`. The tests cover the predicate both call (`contents_first_open`) and the stage promotion.
- Not run: the full aipbot suite, clippy, `validate.sh`, and an msbench of the water base. Plans of the water base now carry one more hard edge
  per such sorter (at least 414). The planner's output there was not measured.
- Questions for the owner are in CIRCUIT-CLASSES-v1 section 4: filters with no sorted item, renamed items the builder cannot place,
  comparators reading through a block, and the order for sorters with an empty lower hopper.
