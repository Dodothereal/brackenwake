# Release plan

Finish and review each playable slice on its own commit. Keep a Git tag and reproducible launch path for each released version.

| Milestone | Playable scope | Evidence |
| --- | --- | --- |
| Survey | Three seeded realms, first-person movement and collision, field kit and recipes, construction, two-way Wayposts, persistent expedition. | Capture the complete field route and reproduce the saved return trip. |
| Fieldlife | Three original animated species with terrain-aware flight, underwater breath, impact damage, heat and shelter. Keep terrain meshes resident on the GPU. | Dated captures, hazard and legacy-save tests, warmed frame timing on the target Mac. |
| Outpost | Timed harvesting, fitted tools and wear, a field trestle, and a 16-pocket cache with realm-specific storage. | Starting-kit route to a functioning outpost, with item conservation, tool wear, and save migration scenarios. |
| Workshop | Directional and filtered runway networks, draft kilns with feed and fuel, and caches that exchange items on fixed simulation pulses. Extend the system with vertical transport, splitters, and more material processing. | Motion and interaction capture, deterministic routing, item conservation under contention, and blocked-output recovery through reload. |
| Living Terrain | Save-backed daylight and weather, distinct ground wildlife, versioned caverns with compass surveys, and local lighting. Extend the ecosystem with regrowth and ambient and positional sound. | Day, dusk, and night captures, all three first-person cavern routes, wildlife reaction footage, old-save migration, and clear and peak-weather timings. |
| Field Kit | Batch crafting, material and space feedback, stack distribution, and belt shortcuts. Apply the same controls to supply caches and Workshop fixtures where their rules allow. Expand the recipe catalog alongside readable browsing and pinned recipes. | Record a starting-kit craft and restock route. Exercise full and partial stacks, incompatible slots, a tool or machine input, and closing or saving with a held stack. Audit item conservation before and after reload. |
| Expeditions | Variety within every realm, challenging discoveries, progress tracking, configurable key bindings and display settings, world management. | Scenario scripts for every shipped mechanic, interaction coverage, and hardware budgets. |
| Shared worlds | Authoritative simulation, compatible saves, reliable edit reconciliation, dedicated-server operations. | Two-client route, interrupted-session recovery, and a long-session performance run. |

## Development contracts

- The simulation uses Y-up integer voxels. Chunks are 16 by 16 columns. Address horizontal positions with Euclidean division, including the negative quadrants. Each realm has independent edits keyed by world coordinate.
- Save snapshots include explicit format and terrain generator versions. Keep old content IDs stable and supply tested migrations when upgrading an existing schema or generator.
- Rendering obtains world data through the simulation and invalidates dependent geometry at chunk edges. The simulation owns collision and interaction. Future worker jobs must reject stale scene revisions after an edit, chunk eviction, or travel.
- Preserve explicit module ownership during parallel work. Terrain, movement, inventory, presentation, and persistence can be implemented separately when their interfaces are agreed first. Integrate and validate in the version intended for publication.
- Measure chunk generation, meshing, frame times, memory, and worst-case traversal in release builds. Retain GPU chunk buffers, then move terrain jobs off the frame thread where measured results justify it. Separate startup, warmed steady state, travel, and frame capture in results.
