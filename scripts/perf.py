#!/usr/bin/env python3
"""Performance measurements of the gallery on every platform, in one result format.

    scripts/perf.py run headless              # tests without window or GPU (CPU renderer); also fits CI
    scripts/perf.py run desktop               # real window + GPU: every page, forced redraws, synthetic scrolling
    scripts/perf.py run web                   # headless Chromium: per page frame cost and rAF rate
    scripts/perf.py run android               # connected phone: start-up, per page frame times, CPU, memory
    scripts/perf.py run parity                # DeltaUI against the same page in HTML: CPU, GPU, memory (virtual 4K output)
    scripts/perf.py compare desktop           # latest result against perf/baselines/desktop.json
    scripts/perf.py baseline desktop          # make the latest desktop result the baseline
    scripts/perf.py list

`run` writes perf/results/<target>-<time>.json (gitignored); baselines in perf/baselines/ are
committed. `--repeat N` runs the measurement N times and keeps the median per metric (the
samples stay in the file). `run --compare` compares right after, `--fail` makes a regression
(beyond --threshold, default 10%) the exit code. See docs/performance.md.
"""
import argparse, sys, json
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from perflib import compare as cmp
from perflib import result

BUSY_LIMIT = 15  # percent CPU in use before a run starts; above it the result is marked noisy
TARGETS = ["headless", "desktop", "web", "android", "parity"]


def backend(target):
    import importlib
    return importlib.import_module(f"perflib.{target}")


def do_run(args):
    mod = backend(args.target)
    runs, busy = [], []
    for i in range(args.repeat):
        if args.repeat > 1:
            print(f"--- run {i + 1} of {args.repeat}", file=sys.stderr)
        # The load of everything else, measured before the run (our own load comes after).
        # Not for android: the load of the phone is what matters there, not this machine's.
        load = None if args.target == "android" else result.cpu_busy()
        if load is not None:
            busy.append(load)
            if load > BUSY_LIMIT:
                print(f"warning: the machine is busy ({load:.0f}% CPU in use by other programs): "
                      "timings are unreliable", file=sys.stderr)
        runs.append(mod.run(args))
    metrics = result.merge_runs(runs)
    extra = mod.extra(args) if hasattr(mod, "extra") else {}
    config = dict(mod.config(args), repeat=args.repeat)
    data = result.build(args.target, metrics, config, args.label, extra)
    if busy:
        data["host"]["busy_before_runs"] = busy
        data["host"]["noisy"] = max(busy) > BUSY_LIMIT
    path = result.save(data) if not args.no_save else None
    for m in metrics:
        spread = ""
        if "samples" in m:
            spread = f"   (min {min(m['samples']):.3g}, max {max(m['samples']):.3g})"
        print(f"{m['name']:<56} {m['value']:>11.3f} {m['unit']}{spread}")
    if path:
        print(f"\nsaved {path.relative_to(result.ROOT)}")
    if args.compare:
        return show_compare(args.target, "baseline", data, args.threshold, False, args.fail, args.only)
    return 0


def show_compare(target, old_ref, new_ref, threshold, show_all, fail, only):
    old_path, old = result.load(old_ref, target)
    new_path, new = (Path("(this run)"), new_ref) if isinstance(new_ref, dict) else result.load(new_ref, target)
    rows, bad = cmp.compare(old, new, threshold, only)
    print(f"old: {old_path.name} ({old['git']['commit']}{'+' if old['git']['dirty'] else ''})")
    print(f"new: {new_path.name} ({new['git']['commit']}{'+' if new['git']['dirty'] else ''})")
    for name, data in (("old", old), ("new", new)):
        if data["host"].get("noisy"):
            print(f"warning: the {name} result was measured on a busy machine "
                  f"({max(data['host']['busy_before_runs']):.0f}% CPU used by other programs)")
    if old.get("config", {}).get("device") != new.get("config", {}).get("device"):
        print("warning: the two results come from different devices")
    print(cmp.table(rows, show_all))
    better = sum(r[5] == "better" for r in rows)
    gone = sum(r[5] == "gone" for r in rows)
    print(f"\n{bad} worse, {better} better, {len(rows) - gone} compared, {gone} not measured this time "
          f"(threshold {threshold:.0%})")
    return 1 if (bad and fail) else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)

    run = sub.add_parser("run", help="measure one target and store the result")
    run.add_argument("target", choices=TARGETS)
    run.add_argument("--repeat", type=int, default=1, help="runs; the median of each metric is kept")
    run.add_argument("--label", default="", help="name part of the result file, e.g. an experiment")
    run.add_argument("--no-save", action="store_true")
    run.add_argument("--compare", action="store_true", help="compare with the baseline afterwards")
    run.add_argument("--fail", action="store_true", help="exit 1 on a regression (with --compare)")
    run.add_argument("--threshold", type=float, default=0.10)
    run.add_argument("--only", default="", help="compare only metrics containing this text")
    run.add_argument("--verbose", action="store_true")
    run.add_argument("--pages", nargs="*", default=None, help="gallery pages (desktop, web, android)")
    run.add_argument("--seconds", type=float, default=None, help="measuring time per page")
    run.add_argument("--size", default="", help="desktop: window size WxH")
    run.add_argument("--filter", default="", help="headless: only tests matching this name")
    run.add_argument("--cargo-config", default="", help="headless: extra cargo --config file, e.g. a local [patch] of a fork")
    run.add_argument("--binary", default="target/release/gallery", help="desktop: gallery binary")
    run.add_argument("--dist", default="", help="web: trunk output to serve (see --build)")
    run.add_argument("--build", action="store_true", help="web: build the gallery with trunk first")
    run.add_argument("--gpu", default="webgpu", choices=["webgpu", "webgl", "off"], help="web: renderer")
    run.add_argument("--scenario", action="append", help="parity: scenario (inventory, messages, forms, live-tiles)")
    run.add_argument("--subject", action="append", choices=["html", "deltaui", "native"],
                     help="parity: what to measure (default all: DOM, DeltaUI Wasm, native gallery)")
    run.add_argument("--cache", action="store_true",
                     help="parity: DeltaUI's rows are .cached() sections (the HTML side is unchanged)")
    run.add_argument("--layer", action="store_true",
                     help="parity: DeltaUI draws its scroll areas from retained tiles (the default; without this flag they are off: DELTAUI_SCROLL_LAYER=0 native, layers=off in the Wasm page)")
    run.add_argument("--width", type=int, default=3840, help="parity: virtual output width in device pixels")
    run.add_argument("--height", type=int, default=2160)
    run.add_argument("--hz", type=int, default=120, help="parity: refresh rate of the virtual output")
    run.add_argument("--dpr", type=float, default=2, help="parity: device pixel ratio of the browser")
    run.add_argument("--warmup", type=float, default=2, help="parity: warm-up seconds per page")
    run.add_argument("--idle-seconds", type=float, default=4, help="parity: seconds of the idle measurement per page")
    run.add_argument("--serial", default="", help="android: adb device")
    run.add_argument("--package", default="dev.hibas.deltaui.gallery", help="android: app id")
    run.add_argument("--mode", default="swipe", choices=["swipe", "synthetic"],
                     help="android: real swipes (SurfaceFlinger) or the app's own forced-redraw benchmark")
    run.add_argument("--install", action="store_true",
                     help="android: build a profile APK with the bench page and install it first")

    c = sub.add_parser("compare", help="compare two results (default: latest against the baseline)")
    c.add_argument("target", choices=TARGETS)
    c.add_argument("old", nargs="?", default="baseline", help="path, `baseline` or `latest`")
    c.add_argument("new", nargs="?", default="latest")
    c.add_argument("--threshold", type=float, default=0.10)
    c.add_argument("--all", action="store_true", help="also show unchanged metrics")
    c.add_argument("--fail", action="store_true", help="exit 1 if something got worse")
    c.add_argument("--only", default="")

    b = sub.add_parser("baseline", help="store a result as the baseline of its target")
    b.add_argument("target", choices=TARGETS)
    b.add_argument("result", nargs="?", default="latest")

    sub.add_parser("list", help="stored results and baselines")

    args = ap.parse_args()
    if args.cmd == "run":
        return do_run(args)
    if args.cmd == "compare":
        return show_compare(args.target, args.old, args.new, args.threshold, args.all, args.fail, args.only)
    if args.cmd == "baseline":
        path, data = result.load(args.result, args.target)
        result.BASELINES.mkdir(parents=True, exist_ok=True)
        dest = result.BASELINES / f"{args.target}.json"
        dest.write_text(json.dumps(data, indent=1) + "\n")
        print(f"{path.name} is now {dest.relative_to(result.ROOT)}")
        return 0
    for folder in (result.BASELINES, result.RESULTS):
        print(f"{folder.relative_to(result.ROOT)}/")
        for p in sorted(folder.glob("*.json")):
            d = json.loads(p.read_text())
            print(f"  {p.name:<44} {len(d['metrics']):>4} metrics  {d['git']['commit']}{'+' if d['git']['dirty'] else ''}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
