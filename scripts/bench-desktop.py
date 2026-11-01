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

def run_on_hyprland(binary, page, size, seconds, workspace):
    """Starts the benchmark through `hyprctl dispatch exec` with inline window rules (nothing global
    changes), floating at `size` on `workspace`, and reads its output from a file."""
    import tempfile, time
    log = tempfile.mktemp(prefix="deltaui-bench-", suffix=".log")
    w, h = (size or "1920x1080").split("x")
    # Settings for an experiment: forwarded to the app (Hyprland starts it, with its own environment).
    live = "".join(f"{k}={os.environ[k]} " for k in ("DELTAUI_LIVE", "VELLO_NO_OP_CACHE") if k in os.environ)
    command = (f"cd {os.getcwd()} && env {live}DELTAUI_PAGE={page} DELTAUI_FRAME_STATS=1 "
               f"DELTAUI_BENCH={seconds} DELTAUI_WINDOW_SIZE={size or '1920x1080'} "
               f"/usr/bin/time -f 'TIME %U %S %M %e' {binary} 2> {log}")
    # Hyprland 0.56+ (Lua): window rules go with the command.
    lua = (f'hl.exec_cmd([==[sh -c "{command}"]==], {{float=true, workspace="{workspace} silent", '
           f'size="{w} {h}", move="0 0"}}) return "ok"')
    subprocess.run(["hyprctl", "repl", lua], check=True, capture_output=True)
    deadline = time.time() + seconds + 30
    text = ""
    while time.time() < deadline:
        time.sleep(0.5)
        if os.path.exists(log):
            text = ANSI.sub("", open(log).read())
            if "TIME " in text:
                break
    if os.path.exists(log):
        os.remove(log)
    return 0, text

def run(binary, page, size, seconds, workspace=0):
    if workspace:
        code, text = run_on_hyprland(binary, page, size, seconds, workspace)
    else:
        env = dict(os.environ, DELTAUI_PAGE=page, DELTAUI_FRAME_STATS="1", DELTAUI_BENCH=str(seconds))
        if size:
            env["DELTAUI_WINDOW_SIZE"] = size
        proc = subprocess.run(["/usr/bin/time", "-f", "TIME %U %S %M %e", binary], env=env,
                              capture_output=True, text=True, timeout=seconds + 30)
        code, text = proc.returncode, ANSI.sub("", proc.stderr)
    rows = [tuple(map(float, m.groups())) for m in LINE.finditer(text)][2:]  # the first seconds warm up
    t = re.search(r"TIME ([\d.]+) ([\d.]+) (\d+) ([\d.]+)", text)
    window = re.search(r"bench: window (\d+) x (\d+) logical, scale ([\d.]+)", text)
    return code, rows, t, window

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--size", default="")
    ap.add_argument("--seconds", type=float, default=5)
    ap.add_argument("--binary", default="target/release/gallery")
    ap.add_argument("--hypr-workspace", type=int, default=None,
                    help="Hyprland: open the window floating on this workspace at --size (a tiling "
                         "compositor would otherwise force its own size). Default: workspace 7 when "
                         "hyprctl exists, so benchmark windows never open on the workspaces in use")
    ap.add_argument("--here", action="store_true",
                    help="open the window wherever the compositor puts it")
    ap.add_argument("pages", nargs="*")
    args = ap.parse_args()
    import shutil
    if args.hypr_workspace is None:
        args.hypr_workspace = 0 if args.here or not shutil.which("hyprctl") else 7
    print(f"{'page':10} {'fps':>5} {'scene':>6} {'encode':>7} {'present':>8} {'work':>6} {'cpu/frame':>10} {'rss MB':>7} {'worst gap':>10}  exit")
    for page in args.pages or PAGES:
        code, rows, t, window = run(args.binary, page, args.size, args.seconds, args.hypr_workspace)
        if not rows or not t:
            print(f"{page:10} no data (exit {code})")
            continue
        fps = statistics.mean(r[0] for r in rows)
        scene, encode, present, wait = (statistics.mean(r[i] for r in rows) for i in (1, 3, 4, 5))
        work = scene + encode + present + wait
        user, system, rss, wall = float(t[1]), float(t[2]), int(t[3]), float(t[4])
        frames = fps * wall
        cpu = (user + system) * 1000 / max(frames, 1)
        size_note = f"  {window.group(1)}x{window.group(2)}@{window.group(3)}" if window else ""
        print(f"{page:10} {fps:5.0f} {scene:6.2f} {encode:7.2f} {present:8.2f} {work:6.2f} {cpu:8.2f}ms {rss/1024:7.0f} {max(r[7] for r in rows):8.1f}ms  {code}{size_note}")

if __name__ == "__main__":
    sys.exit(main())
