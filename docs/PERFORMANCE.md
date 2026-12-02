# Fieldlife performance

Measured on a 16 GB Apple M2 Mac mini at 1152×720 in a native optimized build. Each pass sampled 240 warmed frames in each realm from the default seed, for 720 frames per version. The camera panned at each realm's arrival without adding terrain or recording video.

| Metric across the three realms | Survey v0.1.0 | Fieldlife v0.2.0 |
| --- | ---: | ---: |
| Median CPU draw and flush | 2.63 ms | 1.94 ms |
| 95th-percentile CPU draw and flush | 4.16 ms | 3.47 ms |
| Median frame interval | 16.69 ms | 16.69 ms |
| 95th-percentile frame interval | 17.92 ms | 17.89 ms |

Survey was built from its release source with the same timing harness copied in. Fieldlife retains chunk surfaces in immutable GPU buffers and uploads them on generation or edits. Its run also includes wildlife and the expanded HUD. CPU measurements include frame preparation and command submission. Presentation remained close to 60 Hz with swap throttling requested off, so the frame intervals do not establish peak GPU throughput.

Reproduce the Fieldlife run with `cargo run --release --locked -- --benchmark .review/frame-times.csv`. The shipped benchmark covers fully loaded scenery. Streaming traversal, travel stalls, other hardware, and long-session memory use need separate measurement.
