# Unit 099-survival: the owner's survival Litematica build asked for Smooth_stone, dug far from the site and ran twice after a restart

TASK-20261214-099, task t3. Three faults the owner hit in one survival build of `easy-ironfarm-lowcost` (bot Work1, placement (334,69,260),
CLOCKWISE_180, origin (312,68,235); region size x 45, y -23, z 46). Evidence was read only from
`/mnt/data/forgeaip-play/survival121/console-data/survival/state.json` (jobs j2 and j3, both `construct`, `running`, `bots: [Work1]`, same file
and placement). No command was sent to the live world.

## (1) Phantom Smooth_stone

**Cause.** `BuildJob::item_of` (rust/aipbot/src/build/job.rs) returned `temp_item` for Fill/Seal/Scaffold cells, or else `seal_item`, which
defaulted to `"smooth_stone"`. While `temp_item` is still None (before the first supply read, after a restart, or when no chest holds any
temporary block) the bot asked for smooth_stone. The blueprint's palette has no smooth block, and the chests held none.

**Fix.** `seal_item` defaults to empty (`opts.sealItem` in job/load.rs still sets it). `item_of` returns the chosen temporary block. If none is
chosen, it returns the operator's seal item only when the stock index holds that item, and otherwise None. `item_ok` treats a temporary cell
with no item as not placeable yet, so the bot waits until `supply::temp_from` (drive/run.rs:394) picks a temporary block from what the
containers hold. A build now asks only for items in the blueprint, in the chests, or chosen as the temporary block.

**Test.** `build::job::unit099_tests::unit099_temp_cells_ask_only_for_stock`.

## (2) Digging far from the blueprint

**Cause.** `quarry` (rust/aipbot/src/build/drive/trips.rs) digs natural ground for temporary blocks when the chests have none. It searched a
29x29 area around the first supply site (the chest), and only excluded the box plus a margin of 3. The owner's chest stands at (302,73,354),
about 75 blocks past the box's far side, so after the restart the bot dug the ground there. The restart left temp_item unset, and nothing
on the stone-free chest qualified as a temporary block, so the quarry was triggered.

**Fix.** The quarry's candidate cells come from `quarry_cells(bx, size)`: a ring around the blueprint's box, from `QUARRY_KEEP + 1` = 4 to
`QUARRY_RING` = 8 cells beyond the box edge, and from 4 below to 4 above the box floor. Candidates are sorted by distance from the bot. The
chest's position no longer matters. The `run.rs` call site is unchanged (it fires only when a chosen temporary block has run out of every
chest).

The cause is inferred from the chest's position and the old search area, not reproduced on the Rust server. The other two leads were ruled
out: a stale or shifted origin does not fit (placement (334,69,260), region Position (-22,21,-20), Size (45,-23,46), rotated CLOCKWISE_180,
gives the minimum corner (312,68,235), which equals the saved `origin`); and Fill/Seal cells come from the box's own cells.

**Test.** `build::drive::trips::unit099_tests::unit099_quarry_stays_next_to_the_site` checks, on the owner's box, that every cell lies in
that ring and that none lies near the chest.

## (3) Two running jobs after a restart

**Cause.** The roster is not saved with a bot's record, so after a restart Work1 came back online with `job: null`. In
`construct_resume` (host/service/construct.rs) a drive was given back only to a bot whose record named the job. j2 therefore stayed
`running` with no live drive. `create_construct`'s conflict check looked only at live drives (`b.ended.is_none()`), so the operator's
second create for the same bot and blueprint succeeded and made j3.

**Fix.**
- `create_construct` refuses a create when a running job has the bot as a live drive or as a saved member that has no ended drive (a member
  whose drive ended has left the job and may join another), or when it builds the same
  placement (file, pos, rotation, mirror, dimension: `same_placement`).
- `construct_resume` gives a member back to its first running job when the member is online and idle and its record has no job.
- On restore, a second unfinished job of the same placement that shares a bot with an earlier one comes back `cancelled`, with a warning
  note. The owner's state.json (j2 + j3) therefore restores one running job, j2.

**Test.** `host::service::construct::unit099_tests::unit099_restarted_build_keeps_one_job` restores the owner's case (with the
easy-ironfarm fixture litematic already in the repo, not the owner's file). It checks the refused second create, the bot going back to j2,
and the j2 + j3 state restoring one running job.

## Check

`RUST_ON=vps DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q build'` passed on 2026-12-14: in the lib target,
122 passed, 0 failed and 2 ignored (the retired JS oracles); all the other targets were ok. The three tests above are in it
(`cargo test unit099 -- --list` lists all three). The first try on the PC gave no output for 50 minutes and was stopped. It was rerun on the VPS.

## Not done
- With no temporary block chosen, a Fill or Scaffold cell is now parked by `stage.rs:145` as `missing_item undefined` (the label that
  stage.rs already gives an item-less cell). It is unparked once `temp_from` picks a temporary block. That label is in t4's file and was
  left as it is.

- No end-to-end Rust-server run (a survival construct job, a stone-free chest and a host restart). The three faults are covered by unit tests
  on the code paths named above.
- The owner's live state.json still holds j3 as `running`. It is restored `cancelled` only when their bot host runs this code (after
  deploy). Nothing was changed on the live world.
