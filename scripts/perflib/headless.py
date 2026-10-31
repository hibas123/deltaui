"""Headless native target: the interaction timings of `crates/gallery/tests/{perf,bench_page}.rs`.

No window and no GPU (CPU rasterizer), so it runs anywhere, also in CI, and is the most
repeatable target: layout, reactivity, event handling and CPU rendering of the real gallery.
"""
import json, os, re, subprocess, tempfile

from .result import Metrics, ROOT


def slug(text):
    return re.sub(r"[^a-z0-9()+._/#-]+", "-", text.lower()).strip("-")


def run(args):
    out = tempfile.mktemp(prefix="deltaui-perf-", suffix=".jsonl")
    env = dict(os.environ, DELTAUI_PERF_JSON=out)
    # One test at a time: parallel tests would measure each other.
    cmd = ["cargo", *(["--config", args.cargo_config] if args.cargo_config else []), "test", "--release", "-p", "gallery", "--features", "testing,bench",
           "--test", "perf", "--test", "bench_page"]
    if args.filter:
        cmd.append(args.filter)
    cmd += ["--", "--test-threads=1", "--nocapture"]
    proc = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=not args.verbose, text=True)
    if proc.returncode:
        raise SystemExit(f"the tests failed:\n{(proc.stdout or '')[-2000:]}\n{(proc.stderr or '')[-3000:]}")
    metrics = Metrics()
    if os.path.exists(out):
        for line in open(out):
            m = json.loads(line)
            metrics.add(f"headless/{slug(m['name'])}", m["value"], m["unit"])
        os.remove(out)
    if not metrics.items:
        raise SystemExit("the tests recorded no metrics")
    return metrics


def config(args):
    return {"profile": "release", "features": "testing,bench", "filter": args.filter, "cargo_config": args.cargo_config}
