#!/usr/bin/env python3
"""Compare the experimental rectangle pass with Vello on the same form page."""

import argparse
import asyncio
import base64
import hashlib
import json
from pathlib import Path
import re
import statistics
import time

from run import DRIVE, ROOT, DevTools, adb, browser, percentile, serve, websockets

SCROLL_RANGE = 640
DRIVER = DRIVE.replace("const scrollRange = 1800;", f"const scrollRange = {SCROLL_RANGE};")
FRAME_BUDGET_MS = 1000 / 120


def frame_profile(samples, frames, gaps):
    columns = samples[0][0]
    if any(names != columns for names, _ in samples):
        raise RuntimeError("Frame profile columns changed between swipes")
    rows = [row for _, values in samples for row in values]
    if len(rows) != frames:
        raise RuntimeError(f"Expected {frames} profiled frames, collected {len(rows)}")
    values = dict(zip(columns, zip(*rows), strict=True))
    passes = values.pop("vello_passes")
    totals = values["frame"]
    over_budget = [i for i, duration in enumerate(totals) if duration > FRAME_BUDGET_MS]
    return dict(
        mean_ms={name: statistics.mean(series) for name, series in values.items()},
        over_budget_mean_ms={name: statistics.mean(series[i] for i in over_budget)
                             for name, series in values.items()} if over_budget else {},
        frame_p95_ms=percentile(sorted(totals), .95),
        cpu_within_budget_pct=100 * (frames - len(over_budget)) / frames,
        # A midpoint between one and two refresh intervals tolerates clock rounding.
        raf_single_interval_pct=100 * sum(ms < 1.5 * FRAME_BUDGET_MS for ms in gaps) / len(gaps),
        mean_vello_passes=statistics.mean(passes),
        frames_by_vello_pass_count={int(count): passes.count(count) for count in sorted(set(passes))},
    )


async def drive(cdp, seconds, active=True, phase=0):
    options = dict(scenario="forms-retained", duration=seconds * 1000, refresh=60, origin=phase, drive=active)
    return await cdp.evaluate(f"({DRIVER})({json.dumps(options)})")


async def scroll_to(cdp, offset):
    await cdp.evaluate(f"window.__comparisonStep({offset}, 0)")


async def measure(cdp, base, mode, args, device_size):
    cdp.console.clear()
    cdp.exceptions.clear()
    fixture = "&bars=on&livecards=on" if args.mixed or args.single else ("&bars=on" if args.layers else "")
    if args.profile:
        fixture += "&profile=on"
    url = f"{base}/?compare=forms-retained&gpu=webgpu&quad={mode}{fixture}&run={time.monotonic_ns()}"
    await cdp.call("Page.navigate", url=url)
    for _ in range(150):
        status = await cdp.evaluate("""({
            url: location.href, ready: typeof window.__comparisonQuadStats === 'function',
            width: innerWidth, height: innerHeight, dpr: devicePixelRatio
        })""")
        if status["url"] == url and status["ready"] and any("GPU rendering on " in line for line in cdp.console):
            break
        await asyncio.sleep(.2)
    else:
        raise RuntimeError(f"WebGPU page did not start: {cdp.console[-10:]}")
    if cdp.exceptions:
        raise RuntimeError(cdp.exceptions)

    # The short route, including the header, fits in the cache on the DPR 4 OnePlus.
    for offset in range(0, 1000, 160):
        await scroll_to(cdp, offset)
        await drive(cdp, .55, active=False)
    phase = .5 / status["dpr"] if args.subpixel else 0
    await drive(cdp, 1.4, phase=phase)
    await scroll_to(cdp, 240 + phase)
    await drive(cdp, .4, active=False)
    screenshot = await cdp.call("Page.captureScreenshot", format="png")
    if args.screenshots:
        args.screenshots.mkdir(parents=True, exist_ok=True)
        for part in (0, .25, .5, .75):
            await scroll_to(cdp, 240 + part / status["dpr"])
            await drive(cdp, .2, active=False)
            image = await cdp.call("Page.captureScreenshot", format="png")
            (args.screenshots / f"{mode}-{part}.png").write_bytes(base64.b64decode(image["data"]))


    before, reasons_before = await cdp.evaluate(
        "[window.__comparisonQuadStats(), window.__quadFallbacks()]"
    )
    start = await cdp.metrics()
    active = await drive(cdp, args.seconds, phase=phase)
    end = await cdp.metrics()
    after, reasons_after = await cdp.evaluate(
        "[window.__comparisonQuadStats(), window.__quadFallbacks()]"
    )
    frames, direct, render_ms = (b-a for a, b in zip(before, after))
    if active["maxOffset"] != SCROLL_RANGE or active["error"] > 1 or frames < 10:
        raise RuntimeError(f"Incomplete scroll workload: {active}")
    main_ms = 1000 * (end["TaskDuration"] - start["TaskDuration"])
    result = dict(mode=mode, viewport={k: status[k] for k in ("width", "height", "dpr")},
                  frames=frames, direct=direct, render_ms_per_frame=render_ms/frames,
                  main_ms_per_frame=main_ms/frames, raf_hz=len(active["gaps"])/active["span"],
                  p99_ms=percentile(sorted(active["gaps"]), .99),
                  fallbacks={key: count - reasons_before[key] for key, count in reasons_after.items()
                             if count != reasons_before[key]},
                  screenshot_sha256=hashlib.sha256(screenshot["data"].encode()).hexdigest())

    if mode not in ("off", "single"):
        # Jump outside the warm range and check the first frame, before idle capture can run.
        fallback = await cdp.evaluate("""new Promise(resolve => {
            const before = window.__comparisonQuadStats();
            window.__comparisonStep(4400, 0);
            let remaining = 20;
            function read() {
                const after = window.__comparisonQuadStats();
                if (after[0] > before[0] || --remaining === 0)
                    resolve([after[0] - before[0], after[1] - before[1]]);
                else
                    requestAnimationFrame(read);
            }
            requestAnimationFrame(read);
        })""")
        if fallback not in ([[1, 0], [1, 1]] if mode == "mixed" else [[1, 0]]):
            raise RuntimeError(f"Unexpected cold frame result: {fallback}")
        result["cold_frame_fell_back"] = fallback[1] == 0

    if device_size and args.swipes:
        await scroll_to(cdp, 320)
        await drive(cdp, .5, active=False)
        result["touch"] = await touch(cdp, device_size, args.swipes, 450, args.profile)
        if args.subpixel:
            result["slow_touch"] = await touch(cdp, device_size, args.swipes, 1000, args.profile)
    if cdp.exceptions or any("GPU rendering lost" in line for line in cdp.console):
        raise RuntimeError(cdp.exceptions or cdp.console[-10:])
    return result


async def touch(cdp, size, swipes, duration, profile):
    width, height = size
    gaps, frames, direct = [], 0, 0
    profiles = []
    render_ms = 0
    for i in range(swipes):
        await scroll_to(cdp, 320)
        await drive(cdp, .5, active=False)
        await cdp.evaluate("""(() => {
            const sample = window.__quadTouch = { timestamps: [] };
            function frame(t) {
                if (sample.end) return;
                sample.timestamps.push(t);
                requestAnimationFrame(frame);
            }
            addEventListener("touchstart", () => {
                window.__deltauiFrameProfile?.(true);
                sample.begin = window.__comparisonQuadStats();
                requestAnimationFrame(frame);
            }, {capture: true, passive: true, once: true});
            addEventListener("touchend", () => {
                sample.end = window.__comparisonQuadStats();
                sample.profile = window.__deltauiFrameProfile?.(false);
            }, {capture: true, passive: true, once: true});
        })()""")
        top, bottom = int(height*.34), int(height*.70)
        start, end = (bottom, top) if i % 2 == 0 else (top, bottom)
        await asyncio.to_thread(adb, "shell", "input", "swipe", str(width//2), str(start),
                                str(width//2), str(end), str(duration))
        sample = await cdp.evaluate("window.__quadTouch")
        times = sample["timestamps"]
        if "end" not in sample or len(times) < 14:
            raise RuntimeError(f"Swipe failed to collect callbacks: {sample}")
        gaps.extend(b-a for a, b in zip(times, times[1:]))
        frames += sample["end"][0] - sample["begin"][0]
        direct += sample["end"][1] - sample["begin"][1]
        render_ms += sample["end"][2] - sample["begin"][2]
        if profile:
            profiles.append(sample["profile"])
    result = dict(swipes=swipes, frames=frames, direct=direct, raf_hz=1000/statistics.mean(gaps),
                  p50_ms=statistics.median(gaps), p99_ms=percentile(sorted(gaps), .99),
                  render_ms_per_frame=render_ms/frames)
    if profile:
        result["profile"] = frame_profile(profiles, frames, gaps)
    return result


async def run(ws, base, args, device_size, version, modes):
    rows = []
    async with websockets.connect(ws, max_size=30_000_000) as socket:
        cdp = DevTools(socket)
        for domain in ("Page", "Runtime", "Performance"):
            await cdp.call(f"{domain}.enable")
        await cdp.call("Page.bringToFront")
        if not args.android:
            await cdp.call("Emulation.setDeviceMetricsOverride",
                           width=390, height=720, deviceScaleFactor=3, mobile=False)
        for repeat in range(args.repeat):
            order = modes if repeat % 2 == 0 else modes[::-1]
            for mode in order:
                row = await measure(cdp, base, mode, args, device_size)
                row["repeat"] = repeat + 1
                rows.append(row)
                print(json.dumps(row), flush=True)
                args.save.write_text(json.dumps(dict(browser=version, android=args.android, runs=rows), indent=2) + "\n")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, default=ROOT / "target/html-compare-quads-dist")
    parser.add_argument("--android", action="store_true")
    parser.add_argument("--headed", action="store_true")
    parser.add_argument("--chromium", default="chromium")
    parser.add_argument("--seconds", type=float, default=4.2)
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--layers", action="store_true", help="compare a Vello scrollbar overlay against whole-frame fallback")
    parser.add_argument("--mixed", action="store_true", help="compare interleaved live form cards and cached images against the scrollbar-only mode")
    parser.add_argument("--single", action="store_true", help="also measure cached sections drawn within one Vello render")
    parser.add_argument("--subpixel", action="store_true", help="compare fractional offsets against the integer-only path")
    parser.add_argument("--screenshots", type=Path, help="save stills at four device-pixel phases for inspection")
    parser.add_argument("--swipes", type=int, default=0, help="real touch gestures per run on Android")
    parser.add_argument("--profile", action="store_true", help="record per-frame CPU timings during Android touch gestures")
    parser.add_argument("--save", type=Path, required=True)
    args = parser.parse_args()
    if args.single:
        modes = ("layers", "mixed", "single")
    elif args.mixed:
        modes = ("layers", "mixed")
    elif args.layers:
        modes = ("subpixel", "layers")
    elif args.subpixel:
        modes = ("on", "subpixel")
    else:
        modes = ("off", "on")
    args.subpixel |= args.layers or args.mixed or args.single
    if args.seconds < 1 or args.repeat < 1 or args.swipes < 0:
        parser.error("seconds must be at least one, repeats positive and swipes non-negative")
    if args.profile and not (args.android and args.swipes):
        parser.error("--profile requires --android and at least one swipe")
    device_size = None
    if args.android and args.swipes:
        size = re.findall(r"(\d+)x(\d+)", adb("shell", "wm", "size"))
        device_size = tuple(map(int, size[-1]))
    with serve(args.dist.resolve()) as port, browser(args, port) as (ws, version):
        print(version, flush=True)
        rows = asyncio.run(run(ws, f"http://localhost:{port}", args, device_size, version, modes))
    experimental = modes[-1]
    if any(row["direct"] == 0 for row in rows if row["mode"] == experimental):
        raise SystemExit("The direct path did not present a frame in every warm run.")
