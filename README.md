# ALUMINUM

Bots for Minecraft 1.21.1 with Fabric that walk, dig pits and build Litematica blueprints. Many bots run in one process. No language model is used at run time.

The source code of the bot will appear here after its check. For now this page is all there is.

## How it is meant to be used

- On your own server, or one whose owner has agreed to bots.
- In survival mode, without operator rights. The bots join as ordinary players and take materials and tools from chests you name.
- From a web page (the console) that creates the jobs.

## What works today

The figures are as of 2026-12-24.

- **Blueprint building, small:** a 14-block sorter cell (3 x 2 x 4) with its container contents passed with 0 wrong blocks and 0 wrong containers
  on 5 of 5 simulated seeds and on 1 real Fabric 1.21.1 server.
- **Pit digging, in trials:** for example, 2 bots emptying a box of 8 x 8 blocks, 3 deep.

So a small machine of a few blocks is what is promised today.

## What does not work yet

- **Larger blueprints** end unfinished: time runs out, or blocks and containers stay wrong. The next tier, 1,899 blocks, has not passed.
- **Pit sizes:** none is promised yet.
- **Building on natural terrain or clearing a site:** not promised. The site has to be cleared and lit.
- **Survival:** the bots can die on a dark or hostile site, and there is no promised protection from falling sand or water, mobs or creeper damage.
- **Other setups:** other Minecraft versions and other loaders (Forge, NeoForge, vanilla, Paper) are not promised.

The Rust server is private. There is no public release of it.

## Licence

Apache License 2.0 for this project's own work (`LICENSE`, `NOTICE`).

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
