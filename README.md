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
| T, Q | Inspect a cache or trestle, draw or stow a fitted tool |
| R, Shift-R | Travel forward or backward through the realms while aiming at a Waypost |
| Escape | Close Field Kit or release pointer |
| Ctrl/Cmd-S, F2, F3 | Save, take a screenshot, toggle performance metrics |

Collect a **log** in the Lowlands. In **Field Kit**, make a Waypost from the log, four boards, and two stones. Equip the Waypost and place it with right click. Aim at it and press **R**. Each arrival has a reciprocal marker near spawn. Your kit, condition, and terrain edits persist. The game saves periodically, on request, and when its window is closed.

In Fieldlife, deep water drains breath, long falls and ember seams can hurt, and resting under a dry roof restores condition. Survey flight helps you inspect difficult sites. Camp Wayposts are permanent landmarks.

In Outpost, build a **Supply Cache** to store materials and an **Outpost Trestle** to fit durable field tools. Aim at either fixture and press **T**. The Field Adze speeds up timber and brush. The Rift Pick excels at hard stone and crystal.

## Project

- [Release plan](docs/ROADMAP.md)
- [Candidate review and recording](docs/REVIEW.md)
