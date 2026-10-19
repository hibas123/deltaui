#!/usr/bin/env python3
"""Benchmarks the gallery on this machine: every page, forced redraws plus synthetic scrolling.

    cargo build --release -p gallery
    scripts/bench-desktop.py [--size 980x680] [--seconds 5] [page ...]

Needs a display (a window appears for a few seconds per page). Prints, per page, the frames per
second (capped by the display's vsync), the time per frame spent in each phase and the CPU time
the process used per frame. No real input is used (see `DELTAUI_BENCH` in desktop.rs).
"""
import argparse, os, re, subprocess, sys, statistics

PAGES = ["counter", "inputs", "forms", "layout", "todos", "lists", "async", "overlays", "menus",
         "table", "more", "visuals", "canvas", "gestures", "windows", "theme", "languages"]
LINE = re.compile(r"deltaui gpu: (\d+) frames/s \| per frame: scene ([\d.]+) ms, acquire ([\d.]+), "
                  r"encode ([\d.]+), present ([\d.]+), gpu wait ([\d.]+) \| frame gap avg ([\d.]+) max ([\d.]+)")
ANSI = re.compile(r"\x1b\[[0-9;]*m")

def run(binary, page, size, seconds):
    env = dict(os.environ, DELTAUI_PAGE=page, DELTAUI_FRAME_STATS="1", DELTAUI_BENCH=str(seconds))
    if size:
        env["DELTAUI_WINDOW_SIZE"] = size
    proc = subprocess.run(["/usr/bin/time", "-f", "TIME %U %S %M %e", binary], env=env,
                          capture_output=True, text=True, timeout=seconds + 30)
    text = ANSI.sub("", proc.stderr)
    rows = [tuple(map(float, m.groups())) for m in LINE.finditer(text)][2:]  # the first seconds warm up
    t = re.search(r"TIME ([\d.]+) ([\d.]+) (\d+) ([\d.]+)", text)
    return proc.returncode, rows, t

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", default="")
    ap.add_argument("--seconds", type=float, default=5)
    ap.add_argument("--binary", default="target/release/gallery")
    ap.add_argument("pages", nargs="*")
    args = ap.parse_args()
    print(f"{'page':10} {'fps':>5} {'scene':>6} {'encode':>7} {'present':>8} {'work':>6} {'cpu/frame':>10} {'rss MB':>7} {'worst gap':>10}  exit")
    for page in args.pages or PAGES:
        code, rows, t = run(args.binary, page, args.size, args.seconds)
        if not rows or not t:
            print(f"{page:10} no data (exit {code})")
            continue
        fps = statistics.mean(r[0] for r in rows)
        scene, encode, present, wait = (statistics.mean(r[i] for r in rows) for i in (1, 3, 4, 5))
        work = scene + encode + present + wait
        user, system, rss, wall = float(t[1]), float(t[2]), int(t[3]), float(t[4])
        frames = fps * wall
        cpu = (user + system) * 1000 / max(frames, 1)
        print(f"{page:10} {fps:5.0f} {scene:6.2f} {encode:7.2f} {present:8.2f} {work:6.2f} {cpu:8.2f}ms {rss/1024:7.0f} {max(r[7] for r in rows):8.1f}ms  {code}")

if __name__ == "__main__":
    sys.exit(main())
