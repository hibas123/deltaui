"""Desktop target: the real gallery window with the GPU renderer, via `DELTAUI_BENCH` (forced
redraws plus synthetic scrolling, no real input) and `DELTAUI_FRAME_STATS`.

The frame rate is capped by the display's vsync, so the time per phase ("work") and the CPU time
per frame are the numbers to compare; fps only shows whether a page keeps up. On Hyprland the
window opens floating on workspace 7 (`scripts/bench-desktop.py` explains why).
"""
import importlib.util, shutil, statistics

from .result import Metrics, ROOT

PAGES = ["counter", "inputs", "forms", "layout", "todos", "lists", "async", "overlays", "menus",
         "table", "more", "visuals", "canvas", "charts", "gestures", "windows", "theme", "languages"]


def _bench_script():
    spec = importlib.util.spec_from_file_location("bench_desktop", ROOT / "scripts" / "bench-desktop.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def run(args):
    bench = _bench_script()
    workspace = 7 if shutil.which("hyprctl") else 0
    seconds = args.seconds or 5
    if seconds < 4:  # the first two one-second statistics are warm-up and dropped
        raise SystemExit("desktop: --seconds must be at least 4")
    metrics = Metrics()
    for page in args.pages or PAGES:
        code, rows, t, window = bench.run(str(ROOT / args.binary), page, args.size, seconds, workspace)
        if not rows or not t:
            print(f"{page}: no data (exit {code})")
            continue
        fps = statistics.mean(r[0] for r in rows)
        scene, acquire, encode, present, wait = (statistics.mean(r[i] for r in rows) for i in range(1, 6))
        user, system, rss, wall = float(t[1]), float(t[2]), int(t[3]), float(t[4])
        metrics.add(f"desktop/{page}/fps", fps, "fps")
        metrics.add(f"desktop/{page}/scene", scene, "ms")
        metrics.add(f"desktop/{page}/encode", encode, "ms")
        metrics.add(f"desktop/{page}/present", present, "ms")
        metrics.add(f"desktop/{page}/work", scene + encode + present + wait, "ms")
        metrics.add(f"desktop/{page}/cpu-per-frame", (user + system) * 1000 / max(fps * wall, 1), "ms")
        metrics.add(f"desktop/{page}/worst-gap", max(r[7] for r in rows), "ms", gate=False)
        metrics.add(f"desktop/{page}/rss", rss / 1024, "MB")
    if not metrics.items:
        raise SystemExit("no data: is the gallery built (cargo build --release -p gallery) and a display available?")
    return metrics


def config(args):
    return {"binary": args.binary, "size": args.size or "default", "seconds": args.seconds or 5,
            "pages": args.pages or "all", "device": "desktop"}
