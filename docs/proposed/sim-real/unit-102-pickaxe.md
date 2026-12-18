# Unit 102-pickaxe: the crew wears out its last diamond pickaxe at the end of the natural-ground build (F3)

TASK-20261218-102, plan task t6c. The c/old run of the long simulated evaluation on world 1910909542698516191 ended INVALID with
`lost_tool_diamond_pickaxe_(none_left_in_the_crews_packs_and_chests)@180.0min`. This page names the commit and the mechanism, and gives the fix and the run after it.
All runs below use the c/old line of `scripts/eval/plans/p102-sim.txt`: `easy-ironfarm-lowcost`, `BOTS=4 GAME_MIN=180 CAP=150 EARLY=0 MS_TOOL_VOL=2000`,
`BENCH_ENV='MS_OWN_SRC=1 BENCH_MODE=supply'`, world seed 1910909542698516191. Rates in them are not compared here; only validity and tool counts are.
The bisect ran on the VPS (`MSBENCH_ON=vps`) because the PC gave no slot in 90 minutes (its two queued jobs were cancelled, rc 130, nothing left running).
The VPS repeat of the eval reproduced the PC's `[det]` exactly, so the host does not change the run. Commit hashes are those before jobd's rebase onto main-stage;
main-stage's later commits do not change `rust/` or `tools/sim`, so the run folders stay traceable.

## 1. What disappears, and why

**The whole stock of pickaxes wears out.** Nothing is dropped, nothing goes into a blueprint container, no dead bot's drop is involved, and the verdict is not a mistake at the last minute.

- The kit has `BOTS*3 + ceil(TOOL_VOL/1500)` = 4×3 + 2 = **14 diamond pickaxes** (`scripts/t26/build_t.js`, the stock), so the crew can dig 14 × 1,561 = **21,854** times with them.
- The supply-trip lines show all 14 taken from the stock chest by about minute 110, in the INVALID run and in the VALID runs alike. No `pool`/toss line names a pickaxe.
- `keep_inventory` is on (`[validity] preconditions ... read back`). The only death in the INVALID run is Bd0c's fall at tick 216826 (minute 180.7). That comes after the job is paused and after the `[validity] event lost_tool` line, so it does not explain the loss.
- **How much was left in a VALID run.** The end checkpoint of the VALID run at 22885bdb with `BUILD_GREEDY=0` (`CKPT=1`, `$AIP_DATA/t26/out/msbench/ckpt/1219-061734-b4-pkg0-na4ef`, players' NBT read) shows two bots with no pickaxe at all. The other two hold one each, at damage 1,467 and 1,312 of 1,561. That leaves **343 uses** for the whole crew, 1.6 % of the kit.
  - The run at e695ea58 alone (`ckpt/1219-062451-b4-pke69-na4ef`) left 867 uses (damage 1,320 and 935).
- **What the pickaxes were used for.** About 21,500 uses went to packed_mud temporaries and the site's rock. Temporary blocks removed (`"removed"` of the temps table): 15,848 in that VALID run, 16,862 in the INVALID run. The rest is site clearing (the pit phase: first placement at minute 39) and `clear`/unblock digs. That part was not counted: it is derived as the kit's uses less the temporary blocks removed, about 5,000 to 5,700 depending on the run.
- **Why the last one broke.** `Mover::dig` (`DigTool::Auto`) chose its tool with `tool_for`, which does not look at wear. So each diamond pickaxe was used until it broke. That goes against the owner's setting `toolPolicy.diamond = "keep"` ("stops being used just before it breaks", `skills/options.rs` `ToolPolicy::Keep`). The skills layer's `best_tool` honours that setting; the build's mover did not.
- **Result.** With a margin of a few hundred uses, about 1,000 more temporary blocks dug were enough to use up the last pickaxe before minute 180.

## 2. Which commit

| run | commit (rust/) | CKPT | [det] | temps removed | `[path-retry]` lines | verdict | log |
|---|---|---|---|---|---|---|---|
| t5 baseline | b9b1e10a | 0 | c6c97aa0738f6cfa | 15,217 | 0 | VALID | `simci-1218-1954-b9b1e10a-msbb4-era0c-na4ef` |
| eval sample 1 and 2 | cdcc47d3 (= 22885bdb) | 0 | 639a6acd77ce8bae | 16,862 | 388 | **INVALID** lost_tool | `msbench-pc/1219-010003-b4-efit5-384d2bc6bf55` |
| after #156 (retry) | f7e984c9 | 1 | 2311b2f6873ae271 | 15,848 | 0 | VALID | `simci-1219-0545-f7e984c9-msbb4-pkf7-na4ef` |
| after #157 (containers) | 119e9287 | 1 | 2311b2f6873ae271 | 15,848 | 0 | VALID | `simci-1219-0552-119e9287-msbb4-pk119-na4ef` |
| #158's e695ea58 alone (without #156/#157) | e695ea58 | 1 | 65aa851dc8028d2f | 14,807 | 398 | VALID | `simci-1219-0626-e695ea58-msbb4-pke69-na4ef` |
| HEAD, greedy retry off | 22885bdb `BUILD_GREEDY=0` | 1 | 2311b2f6873ae271 | 15,848 | 0 | VALID | `simci-1219-0624-22885bdb-msbb4-pkg0-na4ef` |
| HEAD, repeat of the eval | 22885bdb | 0 | **639a6acd77ce8bae** | 16,862 | 388 | **INVALID** lost_tool | `simci-1219-0655-22885bdb-msbb4-pkh0-na4ef` |
| HEAD, greedy retry off | 22885bdb `BUILD_GREEDY=0` | 0 | 672b029c91eecdda | 15,292 | 0 | VALID | `simci-1219-0656-22885bdb-msbb4-pkhg0-na4ef` |
| **the fix** | 91d7bb4b | 0 | 4f2f9c4e72dccf5b | 13,702 | 418 | **VALID** | `simci-1219-0706-91d7bb4b-msbb4-pkfix-na4ef` |

Logs are under `$AIP_DATA/t26/out/` (`/mnt/data/forgeaip-play/t26/out/`).

- `CKPT=1` (msbench's default) changes the run from its first `[det]` tick: its lines read `startup_s=2464`, the `CKPT=0` lines read 2400. So only rows with the same CKPT are compared.
- **The commit is e695ea58** ("walks keep their way down ... a greedier second search after a node limit"), as merged by #158 (22885bdb) on top of #156 and #157. For the old builder (`ground_y` unset), its only change is the second search with the estimate weighted 4× after a node limit.
  - On the same commit and with the same CKPT, switching it off (`BUILD_GREEDY=0`) turns INVALID into VALID: 22885bdb, CKPT=0, rows 7 and 8.
  - With it on, the crew removes 1,570 more temporary blocks (16,862 against 15,292) on this seed. The greedier ways are longer and climb and bridge more.
  - e695ea58 alone, without #156 and #157, was VALID with the retry on. That run used `CKPT=1`, and there is no `CKPT=1` run of HEAD with the retry on, so it cannot separate "another history" from "the checkpoints". It shows only that the retry does not use up the kit in every run. On HEAD it removed the small margin this seed had.
  - The first `[det]` difference between the two `CKPT=0` runs of HEAD (retry on, retry off) is at `t=48000` (minute 40), right after the first `[path-retry]` line (minute 39). So the retry is the only thing that diverges.
- The eval repeat reproduces the eval's `[det] 639a6acd77ce8bae` and its verdict exactly.

## 3. The fix (91d7bb4b)

- `MoverHooks::keeps_tool(bot, item)` (default: false). `DriveHooks` answers it with the skills layer's `item::worn(bot, rules, it)`, which is options.js `isWorn` over the bot's rules: `retireWorn` and the tier's tool policy, reserve max(8, 6 % of the durability) = 94 uses for diamond. `OutHooks` passes the question to its inner hooks.
- `Mover::dig` with `DigTool::Auto` drops such stacks from its candidates. A fresh pickaxe goes before a worn one. Without any other one, the block is dug by hand, and the mover logs it once per tool name and mover:
  `[tools] <bot> keeps its worn diamond_pickaxe (the owner's keep policy): digs <block> by hand, ...`.
  A kept pickaxe is never used below its reserve, so it stays in the pack, and the crew cannot run out of pickaxes by wear.
- `use_up` tiers (wooden to golden in the owner's settings) and stacks with no durability are unchanged. `DigTool::Slot`, the recover dig's chosen tool, is unchanged.

**Check, at the fixed commit, same plan line, `CKPT=0`, on the VPS** (`$AIP_DATA/t26/out/simci-1219-0706-91d7bb4b-msbb4-pkfix-na4ef/msbench-fixed.log`, `[det] 4f2f9c4e72dccf5b`):

```
MSBENCH bots=4 game_min=180.0 placed=1150 right=47267 rate=1.67 ... state=time_up steady=2.13 startup_s=2400 temps_per_block=12.10 projected_min=216.6 right_server=1422 wrong_server=79 right_start=222 judged_share=1.000 valid=yes mode=supply end=time_up ...
RESULT validity=VALID progress=timeout correct=no wrong=95 unbuilt=64 misplaced=15 extra=16 containers_wrong=0/0 judged=cells+contents end=time_up
```

- End state: `time_up` with the build unfinished (1,422 of 1,501 cells right by the judge), as in every c/old run.
- `[tools]` lines show the rule at work. Bd0d keeps its worn pickaxe from minute 123 and digs stone, cobblestone_wall and packed_mud by hand from then on. Bd0b does the same from minute 179.
- So at the end the crew still holds kept pickaxes, and digs part of the time by hand. The fix keeps the tool the owner's policy says to keep. **It does not give the crew more digging.** In the last hour it digs part of the time by hand, which is slower.
- The run diverges from the HEAD repeat at `[det] t=48000` (minute 40). The likely cause, not checked: around the minute-39 supply trips a bot first holds a worn and a fresh pickaxe, and the choice between them changes. From there the run removed 13,702 temporary blocks, against 16,862.
- The fix was run once; its `[det]` was not repeated. The change reads only the pack and the rules, and adds nothing nondeterministic.

## 4. What is left (not done here)

- **What the validity check now sees.** `lost_tool` (end of run: "none left in the crew's packs and chests") now passes when the crew holds only kept pickaxes it no longer uses. Such a crew digs by hand, just as a crew without pickaxes would.
  - So a VALID verdict no longer says the crew could dig with a pickaxe to the end. The `[tools]` lines say from when it could not.
  - Whether the rule should also count kept tools as lost is a validity question for the owner. `validity.js` and `build_t.js` were not changed.

- **The kit is sized by volume, not by digging.** `build_t.js` draws pickaxes from `TOOL_VOL` (2,000 → 2 above the 12 per crew). The old builder removes 13 to 20 temporary blocks per placed block (`temps_per_block`), and each one costs a pickaxe use. So a 180-minute run of 4 bots needs about 22,000 uses, the whole kit.
  - A harness change (pickaxes from the expected temporary-block count, or `MS_TOOL_VOL` in the plan) is the owner's call. The plan files and `build_t.js` were not touched (task notes).
  - The real lever is the temporary churn itself (L5 of unit-102-limits).
- **Planning cost.** The planner's dig cost (`dig_ticks_of` over `pack_of`) still counts a kept pickaxe as usable. Once a bot has only kept tools, its plans underestimate the time of a dig by hand. This was not changed, to keep the fix small.
- **Stone dug by hand drops nothing** (it needs a pickaxe). For site clearing that does not matter.
- **Greedy retry.** It stays on, since it is the paths unit's (t4) change. This seed shows it costs about 10 % more temporary blocks for the old builder.
