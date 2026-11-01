#!/usr/bin/env python3
"""Puts the Rust page (deltaui) and the Flutter page side by side, from the runs the drivers saved.

The frame rates of the two differ (Flutter's Linux embedder renders at 60 fps on a 144 Hz display),
and the page ticks every 16 ms regardless: a frame of Flutter at 60 fps carries one tick, a frame of
deltaui at 144 fps 0.43. So the cost per frame alone flatters the faster one. Each is therefore
measured with the live data off and on, and split into

    cost of a frame  = what a frame costs with no data changing (the page scrolls)
    cost of a tick   = (cost per frame on - cost per frame off) * frames per second / 62.5 ticks per second

Both in CPU ms (all threads for desktop and phone, the main thread for the browser).
"""
import glob, json, os, statistics, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "../.."))
TICKS = 1000 / 16


def load(path):
    return json.load(open(path))["median"]


def perf_median(label, prefix, key_map):
    """The newest perf.py result with this label: {metric: median}."""
    files = sorted(glob.glob(os.path.join(ROOT, "perf/results", f"*-{label}.json")))
    if not files:
        return None
    data = json.load(open(files[-1]))
    out = {}
    for m in data["metrics"]:
        name = m["name"]
        if name.startswith(prefix):
            out[key_map.get(name[len(prefix):], name[len(prefix):])] = m["value"]
    return out


def row(title, a, b, unit="ms", digits=2, lower_better=True):
    if a is None or b is None:
        print(f"  {title:<34} {'-':>10} {'-':>10}")
        return
    ratio = (b / a) if a else float("inf")
    print(f"  {title:<34} {a:>10.{digits}f} {b:>10.{digits}f}   {unit:<4} Flutter is {ratio:.2f}x deltaui" if lower_better
          else f"  {title:<34} {a:>10.{digits}f} {b:>10.{digits}f}   {unit:<4} Flutter is {ratio:.2f}x deltaui")


def section(name, du_off, du_on, fl_off, fl_on, cpu_key):
    print(f"\n== {name}")
    print(f"  {'':<34} {'deltaui':>10} {'Flutter':>10}")
    if not (du_off and du_on and fl_off and fl_on):
        print("  (missing data)")
        return
    for label, d, f in (("live off", du_off, fl_off), ("live on", du_on, fl_on)):
        print(f"  [{label}]")
        row("  frames per second", d["fps"], f["fps"], "fps", 1)
        if "work" in d and "work" in f:
            row("  work per frame (renderer phases)", d["work"], f["work"])
        row("  CPU per frame", d[cpu_key], f[cpu_key])
        if "rss" in d and "rss" in f:
            row("  memory (RSS)", d["rss"], f["rss"], "MB", 0)
    c_du, c_fl = du_off[cpu_key], fl_off[cpu_key]
    t_du = (du_on[cpu_key] - du_off[cpu_key]) * du_on["fps"] / TICKS
    t_fl = (fl_on[cpu_key] - fl_off[cpu_key]) * fl_on["fps"] / TICKS
    print("  [split, independent of the frame rate]")
    row("  CPU of a frame (no data change)", c_du, c_fl)
    row("  CPU of a tick (all data change)", t_du, t_fl)


def main():
    dkeys = {"cpu-per-frame": "cpu-per-frame"}
    # Desktop
    d_off = perf_median("cmp-desktop-live0", "desktop/bench/", dkeys)
    d_on = perf_median("cmp-desktop-live1", "desktop/bench/", dkeys)
    f = lambda n: load(os.path.join(HERE, "results", n)) if os.path.exists(os.path.join(HERE, "results", n)) else None
    section("Desktop (1920x1080, Wayland, GPU)", d_off, d_on, f("flutter-desktop-off.json"),
            f("flutter-desktop-on.json"), "cpu-per-frame")
    # Web, headless Chromium without frame limit
    w_off = perf_median("cmp-web-live0", "web/webgpu/bench/", {})
    w_on = perf_median("cmp-web-live1", "web/webgpu/bench/", {})
    section("Web (Chromium, no frame limit, main thread)", w_off, w_on, f("flutter-web-off.json"),
            f("flutter-web-on.json"), "main-thread-per-frame")
    # Phone, native apps
    section("Phone (Android, native app)", f("deltaui-android-off.json"), f("deltaui-android-on.json"),
            f("flutter-android-off.json"), f("flutter-android-on.json"), "cpu-per-frame")
    # Phone, Chrome
    section("Phone (Chrome, main thread)", f("deltaui-phoneweb-off.json"), f("deltaui-phoneweb-on.json"),
            f("flutter-phoneweb-off.json"), f("flutter-phoneweb-on.json"), "main-thread-per-frame")


main()
