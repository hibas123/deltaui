#!/usr/bin/env python3
"""Runs the Flutter benchmark page on the desktop the way scripts/perf.py runs the Rust one:
1920x1080, floating on Hyprland workspace 7 (never on your screen), live data on, the page
scrolls itself, `/usr/bin/time` for CPU and memory. Prints the numbers that can be compared.

    fvm flutter build linux --release --dart-define=BENCH=true
    ./run_desktop.py [--repeat 3] [--seconds 14] [--save results/flutter-desktop.json]
"""
import argparse, json, os, re, shutil, statistics, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
BINARY = os.path.join(HERE, "build/linux/x64/release/bundle/flutter_bench")
LINE = re.compile(r"flutterbench: (\d+) frames/s \| per frame: build ([\d.]+) ms, raster ([\d.]+) ms, "
                  r"total ([\d.]+) ms \(p95 ([\d.]+), max ([\d.]+)\) \| frame gap avg ([\d.]+) max ([\d.]+)")


def run_once(seconds, live=True, size="1920x1080", workspace=7):
    log = tempfile.mktemp(prefix="flutter-bench-", suffix=".log")
    w, h = size.split("x")
    cmd = f"cd {HERE} && env FLUTTER_BENCH_LIVE={1 if live else 0} /usr/bin/time -f 'TIME %U %S %M %e' {BINARY} > {log} 2>&1"
    if shutil.which("hyprctl"):
        lua = (f'hl.exec_cmd([==[sh -c "{cmd}"]==], {{float=true, workspace="{workspace} silent", '
               f'size="{w} {h}", move="0 0"}}) return "ok"')
        subprocess.run(["hyprctl", "repl", lua], check=True, capture_output=True)
    else:
        subprocess.Popen(["sh", "-c", cmd])
    text, deadline = "", time.time() + seconds + 40
    while time.time() < deadline:
        time.sleep(0.5)
        if os.path.exists(log):
            text = open(log).read()
            if "TIME " in text:
                break
    os.path.exists(log) and os.remove(log)
    rows = [tuple(map(float, m.groups())) for m in LINE.finditer(text)][2:]  # the first seconds warm up
    t = re.search(r"TIME ([\d.]+) ([\d.]+) (\d+) ([\d.]+)", text)
    return rows, t


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--seconds", type=int, default=14, help="must match BENCH_SECONDS of the build")
    ap.add_argument("--live", choices=["on", "off"], default="on")
    ap.add_argument("--save")
    args = ap.parse_args()
    runs = []
    for n in range(args.repeat):
        rows, t = run_once(args.seconds, args.live == "on")
        if not rows or not t:
            print(f"run {n + 1}: no data")
            continue
        fps = statistics.mean(r[0] for r in rows)
        build, raster, total = (statistics.mean(r[i] for r in rows) for i in (1, 2, 3))
        user, system, rss, wall = float(t[1]), float(t[2]), int(t[3]), float(t[4])
        run = {"fps": fps, "build": build, "raster": raster, "work": build + raster,
               "cpu-per-frame": (user + system) * 1000 / max(fps * wall, 1),
               "worst-gap": max(r[7] for r in rows), "rss": rss / 1024}
        runs.append(run)
        print(f"run {n + 1}: " + ", ".join(f"{k} {v:.2f}" for k, v in run.items()))
    if not runs:
        sys.exit("no data")
    med = {k: statistics.median(r[k] for r in runs) for k in runs[0]}
    print("median: " + ", ".join(f"{k} {v:.2f}" for k, v in med.items()))
    if args.save:
        os.makedirs(os.path.dirname(os.path.join(HERE, args.save)), exist_ok=True)
        json.dump({"target": "flutter-desktop", "runs": runs, "median": med}, open(os.path.join(HERE, args.save), "w"), indent=1)


main()
