# Brackenwake

Brackenwake is a first-person voxel expedition and construction game written in Rust. Follow the waterways of the Lowlands, cross the ember gullies of Cinderdeep, and find your footing among the chalk islands of Skyreach. Gather materials to build a shelter, make a Waypost, and leave an expedition worth returning to.

## Play

Use a native binary from [GitHub Releases](https://github.com/Dodothereal/brackenwake/releases) or build from source.

Install [Rust](https://www.rust-lang.org/tools/install) and run this from a checkout.

```sh
cargo run --release --locked
```

The game opens a native window. Linux builds need an OpenGL driver and X11 development libraries. To start another expedition, give it a seed and an unused save path.

```sh
cargo run --release --locked -- --seed 67309 --save saves/river-study.json
```

| Input | Action |
| --- | --- |
| Click in the world, mouse | Capture the pointer, then look |
| WASD, Shift, Space | Move, sprint, jump |
| Hold left click, right click | Collect and place blocks |
| 1–8 or mouse wheel | Select a belt pocket |
| E | Open or close Field Kit |
| Click, right click, Shift-click in Field Kit | Pick up or move stacks, split or place one, transfer between belt and pack |
| F, Space, C | Toggle survey flight, rise, descend |
| T, Q | Inspect a fixture, draw or stow a fitted tool |
| R, Shift-R | Travel forward or backward through the realms while aiming at a Waypost |
| Escape | Close Field Kit or release pointer |
| Ctrl/Cmd-S, F2, F3 | Save, take a screenshot, toggle performance metrics |

In Field Kit, press **/** to find recipes by name, result, or ingredient. Pin recipes to keep them in the **Pinned** view across saves. Hover a recipe and hold Shift to see the total ingredients for the largest batch that fits. Click its **Batch** button while holding Shift to craft that amount. Left-drag a held stack across pockets to spread it evenly, or right-drag to put one in each. Double-click a stack to gather matching blocks into your hand. Hover a pocket and press 1–8 to swap it with a belt pocket. These stock controls also work across cache and Workshop panels. Kiln output pockets allow withdrawals, and runway filters still apply.

Collect a **log** in the Lowlands. In **Field Kit**, make a Waypost from the log, four boards, and two stones. Equip the Waypost and place it with right click. Aim at it and press **R**. Each arrival has a reciprocal marker near spawn. Your kit, condition, and terrain edits persist. The game saves periodically, on request, and when its window is closed.

In Fieldlife, deep water drains breath, long falls and ember seams can hurt, and resting under a dry roof restores condition. Survey flight helps you inspect difficult sites. Camp Wayposts are permanent landmarks.

In Outpost, build a **Supply Cache** to store materials and an **Outpost Trestle** to fit durable field tools. Aim at either fixture and press **T**. The Field Adze speeds up timber and brush. The Rift Pick excels at hard stone and crystal.

Field Kit adds the **Silt Spade** for soil, sand, and clay and the **Kiln Chisel** for fired masonry. At a trestle, use **1–4** to fit a tool or draw one you own. Switching keeps each tool's wear. Press **Shift+1–4** to refit a worn tool at the listed material cost. Build with Reed Mats, Rift Pavers, Chalk Mosaics, Marbled Bricks, and Copper Facets by combining materials from the realms and kiln products.

In Workshop, a **Copper Runway** pulls one item per pulse from a cache behind it. Runways take machine deliveries from either side or the rear and send them out the front. Aim at a runway and press **T** to set its heading or restrict incoming cargo to a block from your belt or held stack.

A **Draft Kiln** fires clay into Brick, sand into Blue Glaze, or basalt into Cinder Brick. Place fuel in its fuel pocket or supply it through a runway. Every batch takes one Log, Boards, or Ember and produces two blocks. Position a runway or cache at the kiln's front to collect its output. The kiln keeps blocked output in its pocket and resumes when the circuit can accept it. Buffers, directions, filters, and firing progress persist. Machines advance in the current realm while the expedition runs, including when a circuit is beyond the view distance.

In Living Terrain, follow the amber compass marker from camp to a cavern entrance. Each of the three routes can be explored on foot. The compass calls out nearby turns and guides you out after a grounded chamber visit records the survey. Follow the lanterns and blue-glazed treads down Red Sill. Select a **Lamp** on the belt to light the path as you walk. Place it to leave a permanent pool of light. Lowlands rain, Cinderdeep ash, and Skyreach spindrift ease with their seeded weather fronts, and solid roofs keep out precipitation. Reedcrowns, Kilnbacks, and Spindlers forage or move away when approached.

Existing expeditions keep their original terrain and constructions. Start a new save to explore the new caverns with any seed.

## Project

- [Release plan](docs/ROADMAP.md)
- [Candidate review and recording](docs/REVIEW.md)
