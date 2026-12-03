# Candidate review

Freeze the exact commit, lockfile, release binary, capture route, screenshots and animation video. Record the platform, Rust version, candidate hashes and the exact build commands. A changed candidate needs a fresh verdict for the affected claims.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
./target/release/brackenwake --capture .review/survey --encoder ffmpeg
```

For warmed frame timings, run `./target/release/brackenwake --benchmark .review/frame-times.csv`. It pans a native, fully loaded 1152×720 scene in each realm. Each realm skips 30 warm-up frames and then samples 240. `frame_ms` is the elapsed frame interval with swap throttling requested off. `submit_ms` measures CPU wall time for the draw and command flush, and excludes capture, disk writes, and waiting for the next frame.

The capture opens the native game and uses a fresh expedition. It includes a camera cut from the opening view to a nearby worksite, then gathers a log, builds, crafts and uses a Waypost, visits every realm, returns to the Lowlands, and saves. Fieldlife adds a lake transect with verified breath depletion and recovery. Outpost continues to a trestle and cache, then checks tool wear and stored supplies after loading the saved expedition. Workshop stages a circuit on a lakeside gallery, stocks three feedstocks, then reloads while a filter is holding the first output. After clearing the filter, it verifies all three products in the receiving cache and places a sample of each material. The final reload checks the placed and stored products. The CSV records each action and the result checked by the replay. The route runs at 20 simulation sample frames per second for recording. Run `--benchmark-workshop PATH` for 720 frame samples of an operating network with real machine models, fixed-step simulation, and delivered cargo counts. Run the keyboard and mouse controls manually as a separate check on input.

Living Terrain has a separate route and a clear-versus-weather benchmark. The route includes a daylight time-lapse at a fixed lookout, separate shots of all three kinds of precipitation and ground wildlife, and a walking descent from each camp. The replay places a lamp through the same raycast path as normal play and verifies the survey, lamp, clock, and location after reopening each checkpoint. It also reopens the Skyreach camp save from after the return on foot.

```sh
./target/release/brackenwake --capture-terrain .review/living-terrain --encoder ffmpeg
./target/release/brackenwake --benchmark-terrain .review/weather-times.csv
```

The weather benchmark samples 120 clear and 120 weather frames per realm after each warm-up. It reports frame interval, fixed-step simulation, CPU draw submission, and weather intensity. Check that cave lighting stays continuous when a lamp is placed or removed across chunk boundaries. Test native controls separately from the replay.

Field Kit records a fresh expedition from the starter outpost through material gathering in three realms, tool fitting, kiln firing, and placement of five finishes. The replay labels camera cuts to harvesting sites and uses ordinary raycast placement, timed gathering, recipes, and Wayposts. The stock receipts record acquisitions, spending, transfers, and reloading. Reopen the checkpoints to verify inventory, tool wear, pins, and fixtures. Use direct native input to check recipe previews, search, drags, double-clicks, and full, partial, and refused transfers.

```sh
./target/release/brackenwake --capture-kit .review/field-kit --encoder ffmpeg
./target/release/brackenwake --benchmark-kit .review/batch-times.csv
```

The batch benchmark interleaves 240 samples each for starter stock, a full pack with no output space, and mixed stock. It compares the bounded planner with the previous descending search and checks that both commit the same items. Its nanosecond timings cover the inventory operation. Use `--benchmark-route` for gameplay frame intervals.

| Evidence | Reviewer checks |
| --- | --- |
| PNG and MP4 | Three visually distinct original realms, legible Field Kit, responsive harvesting and placement feedback, motion during travel, particles or ambient movement visible at normal speed. |
| Native play and replay | Movement, jump, focus and mouse release, inventory transfer and crafting, cross-boundary construction, three-realm round trip and reloading the expedition from disk. |
| Code and tests | Deterministic generation, signed chunk addressing, inventory totals, digital differential analyzer ray traversal, collision, edit invalidation, and save recovery. |
| Performance | Report settings, hardware, sample size, frame-time percentiles and terrain readiness for an agreed route. Include any unverified case or platform. |

Record **Pass**, **Revise**, or **Unverified** for build and code, gameplay and persistence, visual design, motion, and performance. Include a candidate hash, file and line evidence, screenshot observations and video timestamps. Scope the decision to the candidate’s milestone. The final project gate requires full product scope, a complete replay and independent sign-off.

## Genre reference

The reference is the stable desktop line, Java Edition 26.3. These official pages supply product screenshots for discussing broad expectations for exploration, block readability and variation between worlds. Brackenwake supplies its own sprites, materials, interface, terrain, and animations.

- [Java Edition 26.3 release notes and screenshots](https://www.minecraft.net/en-us/article/minecraft-java-edition-26-3)
- [Official stable-release index](https://feedback.minecraft.net/hc/en-us/sections/360001186971-Release-Changelogs)
- [Official Basalt Deltas visual reference](https://www.minecraft.net/en-us/article/around-block--basalt-deltas)
- [Official End Highlands visual reference](https://www.minecraft.net/en-us/article/around-block--end-highlands)
- [Official Dripstone Caves visual reference](https://www.minecraft.net/en-us/article/around-block--dripstone-caves)
- [Official inventory and recipe book screenshots](https://www.minecraft.net/en-us/article/how-craft)
