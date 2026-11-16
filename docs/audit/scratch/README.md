# Audit scratch material (2026-11-14, deltaui 0.0.38)

Nothing here is part of the library. It backs the findings in `docs/audit/*.md`.

| Path | What |
|---|---|
| `bench/` | Its own Cargo workspace (path dependency on `crates/deltaui`, feature `testing`). `cargo run --release -- <case>` runs the measurements (`mount`, `write`, `hover`, `hoverb`, `list`, `wrap`, `textarea`, `blink`, `theme`, `a11y`, `reactive`, `leaks`, `growth`, `mem`, `sizes`, `scale`, or `all`). `cargo run --release --bin verify -- <case>` runs the behaviour checks (`handler`, `setvalue`, `editing`, `dupkeys`, `disposed`, `window`, `deep=<n>`). |
| `compile-fail/style_then_builder.rs` | Expected not to compile (API-03); copy it into `bench/src/bin/` and run `cargo check --bin style_then_builder`. |
| `logs/bench.txt`, `logs/verify.txt` | Output of the two programs. |
| `logs/{build,test,clippy,fmt,doc}.log` | The workspace built, tested and linted with CI's feature set. |
| `logs/{web,win,linux-release,android*}-build.log` | Release builds per target. |
| `logs/desk-*.log` | Gallery on Hyprland workspace 7 under `/usr/bin/time`. |
| `logs/wine*.log` | Windows build under Wine + Xvfb (default backend, CPU renderer, Vulkan). |
| `logs/web-check-*.txt` | `scripts/web-check.py` in headless Chromium. |
| `logs/android-fps.txt` | `scripts/android-fps.py` on the phone. |
| `shots/*.png` | Headless renders of gallery pages, headless Chromium (`web-*.png`), and phone screenshots (`android-*.png`). |

The phone measurements of INC-01 (idle CPU from `/proc/<pid>/stat`, the `simpleperf` report) were
read from the terminal and are quoted in `02-inconsistencies-and-bad-implementations.md`; the
profile data was deleted from the device.
