"""Android target: the gallery on a connected phone, driven through adb.

Modes:
  swipe      real touch input (`adb shell input swipe`); SurfaceFlinger's present timestamps of the
             app's layer give frame rate and frame intervals, /proc the CPU time, dumpsys the memory.
             Intervals above 150 ms are the pauses between two swipes and are left out. Before the
             swiping, the CPU use of the page sitting still (idle-cpu).
  synthetic  the app's own `DELTAUI_BENCH` mode (forced redraws, synthetic scrolling, then exit) with
             `DELTAUI_FRAME_STATS`, read from logcat: the same per-phase numbers as the desktop target.

The app must be a debug or profile build (`android/build.sh --profile --bench`, or `--install` here):
only those accept the `env_<NAME>` intent extras that choose the page and switch the statistics on.
A phone's clocks and thermal state move the numbers; keep the screen on, the phone cool and compare
runs of the same device only (the device name is stored with the result).
"""
import os, re, statistics, subprocess, threading, time

from .result import Metrics, ROOT

PAGES = ["lists", "inventory", "table", "visuals", "canvas", "bench"]
LINE = re.compile(r"deltaui (?:gpu|cpu|no renderer).*?: (\d+) frames/s \| per frame: scene ([\d.]+) ms, "
                  r"render ([\d.]+) ms \| frame gap avg ([\d.]+) max ([\d.]+)")
CACHE = re.compile(r"cached sections/frame: hit ([\d.]+) live ([\d.]+) unaligned ([\d.]+) "
                   r"rejected ([\d.]+), ([\d.]+) MiB")
TILES = re.compile(r"scroll tiles/s: drawn (\d+) mixed (\d+) live (\d+) rendered (\d+) changes (\d+)")
PAUSE_MS = 150
IDLE_SECONDS = 4


class Device:
    def __init__(self, serial):
        self.prefix = ["adb"] + (["-s", serial] if serial else [])

    def sh(self, *cmd, timeout=60):
        out = subprocess.run(self.prefix + ["shell", *cmd], capture_output=True, text=True, timeout=timeout)
        return out.stdout

    def adb(self, *cmd, timeout=600):
        return subprocess.run(self.prefix + list(cmd), capture_output=True, text=True, timeout=timeout).stdout

    def prop(self, name):
        return self.sh("getprop", name).strip()


def device_info(dev):
    size = re.search(r"(\d+)x(\d+)", dev.sh("wm", "size"))
    rate = re.search(r"mActiveModeId=\d+.*?fps=([\d.]+)", dev.sh("dumpsys", "display"), re.S)
    return {"model": dev.prop("ro.product.model"), "soc": dev.prop("ro.soc.model") or dev.prop("ro.board.platform"),
            "android": dev.prop("ro.build.version.release"), "screen": f"{size.group(1)}x{size.group(2)}" if size else "?",
            "refresh_hz": float(rate.group(1)) if rate else None}


def start(dev, package, page, extras):
    dev.sh("am", "force-stop", package)
    dev.sh("input", "keyevent", "KEYCODE_WAKEUP")
    # The activity's full class name: a build with another application id (to compare two builds
    # side by side) keeps the class.
    cmd = ["am", "start", "-W", "-n", f"{package}/dev.hibas.deltaui.gallery.MainActivity",
           "--es", "env_DELTAUI_PAGE", page]
    # Settings for an experiment (`VELLO_NO_OP_CACHE=1`) go along to the app.
    extras = {**extras, **{k: os.environ[k] for k in ("VELLO_NO_OP_CACHE", "DELTAUI_CACHE", "DELTAUI_SCROLL_LAYER", "DELTAUI_NO_DIRECT", "DELTAUI_SCROLL_LAYER_TRACE", "DELTAUI_PARTIAL", "DELTAUI_PARTIAL_VERIFY", "DELTAUI_LIVE") if k in os.environ}}
    for k, v in extras.items():
        cmd += ["--es", f"env_{k}", str(v)]
    out = dev.sh(*cmd)
    total = re.search(r"TotalTime: (\d+)", out)
    return int(total.group(1)) if total else None


def cpu_ticks(dev, pid):
    fields = dev.sh("cat", f"/proc/{pid}/stat").rsplit(")", 1)[-1].split()
    return int(fields[11]) + int(fields[12])  # utime + stime


def pss_mb(dev, package):
    m = re.search(r"TOTAL PSS:\s*(\d+)|^\s*TOTAL\s+(\d+)", dev.sh("dumpsys", "meminfo", package), re.M)
    return int(m.group(1) or m.group(2)) / 1024 if m else None


def swipe_page(dev, package, page, seconds, metrics, screen):
    w, h = (int(v) for v in screen.split("x"))
    # The bench page is a dashboard fed by live data: it only is the page it is with the data on.
    extras = {"DELTAUI_FRAME_STATS": 1}
    if page == "bench":
        extras["DELTAUI_LIVE"] = os.environ.get("DELTAUI_LIVE", "1")
    startup = start(dev, package, page, extras)
    prefix = f"android/swipe/{page}"
    if startup:
        metrics.add(f"{prefix}/start", startup, "ms")
    time.sleep(3)
    pid = dev.sh("pidof", package).strip().split()[0:1]
    layers = [l.strip() for l in dev.sh("dumpsys", "SurfaceFlinger", "--list").splitlines()
              if package in l and "BLAST" in l]
    if not pid or not layers:
        print(f"{page}: the app is not on screen (locked phone?)")
        return
    pid, layer = pid[0], layers[0]
    # Idle: the page shown and no input; an app that keeps drawing or polling shows here. The canvas
    # and visuals pages animate on purpose (their number is the animation's cost); the bench page's
    # live data keep it busy, so it is left out.
    if page != "bench":
        ticks0, t0 = cpu_ticks(dev, pid), time.time()
        time.sleep(IDLE_SECONDS)
        idle_ms = (cpu_ticks(dev, pid) - ticks0) * 10
        metrics.add(f"{prefix}/idle-cpu", 100 * idle_ms / ((time.time() - t0) * 1000), "%")
    stop = threading.Event()

    def scroll():
        a, b = int(h * 0.75), int(h * 0.28)
        while not stop.is_set():
            dev.sh("input", "swipe", str(w // 2), str(a), str(w // 2), str(b), "600")
            a, b = b, a

    dev.adb("logcat", "-c")
    thread = threading.Thread(target=scroll)
    thread.start()
    time.sleep(1.5)
    dev.sh("dumpsys", "SurfaceFlinger", "--latency-clear", f"'{layer}'")
    ticks0, t0 = cpu_ticks(dev, pid), time.time()
    time.sleep(seconds)
    ticks1, wall = cpu_ticks(dev, pid), time.time() - t0
    rows = [l for l in dev.sh("dumpsys", "SurfaceFlinger", "--latency", f"'{layer}'").strip().splitlines()
            if not l.startswith("----")]
    pss = pss_mb(dev, package)
    stop.set()
    thread.join()
    frame_stats(dev, prefix, metrics)
    present = sorted(int(r.split()[1]) for r in rows[1:] if len(r.split()) == 3 and 0 < int(r.split()[1]) < 10**18)
    gaps = sorted((b - a) / 1e6 for a, b in zip(present, present[1:]))
    d = [g for g in gaps if g < PAUSE_MS]
    if len(d) < 10:
        print(f"{page}: only {len(d)} frames while swiping")
        return
    period = int(rows[0]) / 1e6
    metrics.add(f"{prefix}/fps", 1000 * len(d) / sum(d), "fps")
    metrics.add(f"{prefix}/frame-p50", d[len(d) // 2], "ms")
    metrics.add(f"{prefix}/frame-p90", d[int(len(d) * 0.9)], "ms")
    metrics.add(f"{prefix}/frame-p99", d[int(len(d) * 0.99)], "ms", gate=False)
    metrics.add(f"{prefix}/janky", 100 * sum(x > period * 1.5 for x in d) / len(d), "%")
    cpu_ms = (ticks1 - ticks0) * 10  # 100 ticks per second
    # Not per frame: SurfaceFlinger keeps only the last 128 frames, so the frames of the window are unknown.
    metrics.add(f"{prefix}/cpu-load", 100 * cpu_ms / (wall * 1000), "%")
    if pss:
        metrics.add(f"{prefix}/pss", pss, "MB")


def frame_stats(dev, prefix, metrics):
    """The app's own per-second statistics of the swiping: what a frame costs on this side of
    the present, and (with `DELTAUI_CACHE=1`) how the scroll cache's sections were drawn."""
    log = dev.adb("logcat", "-d")
    frames = scene = render = 0.0
    cache = [0.0] * 5
    cache_frames = 0.0
    tiles = [0, 0, 0, 0, 0]
    tile_lines = 0
    for line in log.splitlines():
        m = LINE.search(line)
        if not m:
            continue
        n, sc, rd = float(m.group(1)), float(m.group(2)), float(m.group(3))
        frames, scene, render = frames + n, scene + sc * n, render + rd * n
        t = TILES.search(line)
        if t:
            tile_lines += 1
            tiles = [a + int(v) for a, v in zip(tiles, t.groups())]
        c = CACHE.search(line)
        if c:
            cache_frames += n
            cache = [a + float(v) * n for a, v in zip(cache, c.groups())]
    if frames < 10:
        return
    metrics.add(f"{prefix}/scene", scene / frames, "ms", gate=False)
    metrics.add(f"{prefix}/render", render / frames, "ms", gate=False)
    if tile_lines:
        drawn, mixed, live, rendered, changes = tiles
        metrics.add(f"{prefix}/tiles-drawn", 100 * drawn / ((drawn + mixed + live) or 1), "%", better="higher", gate=False)
        metrics.add(f"{prefix}/tiles-mixed", 100 * mixed / ((drawn + mixed + live) or 1), "%", gate=False)
        metrics.add(f"{prefix}/tiles-rendered", rendered / tile_lines, "/s", gate=False)
        metrics.add(f"{prefix}/tiles-changes", changes / tile_lines, "/s", gate=False)
    if cache_frames:
        hit, live, unaligned, rejected, mib = (v / cache_frames for v in cache)
        total = (hit + live + unaligned + rejected) or 1
        metrics.add(f"{prefix}/cache-hit", 100 * hit / total, "%", better="higher", gate=False)
        metrics.add(f"{prefix}/cache-unaligned", 100 * unaligned / total, "%", gate=False)
        metrics.add(f"{prefix}/cache-rejected", 100 * rejected / total, "%", gate=False)
        metrics.add(f"{prefix}/cache-live", 100 * live / total, "%", gate=False)
        metrics.add(f"{prefix}/cache-mib", mib, "MiB", gate=False)


def synthetic_page(dev, package, page, seconds, metrics):
    dev.adb("logcat", "-c")
    startup = start(dev, package, page, {"DELTAUI_BENCH": seconds, "DELTAUI_FRAME_STATS": 1})
    prefix = f"android/synthetic/{page}"
    time.sleep(seconds + 6)
    log = dev.adb("logcat", "-d", "-s", "deltaui:I", "RustStdoutStderr:I")
    rows = [tuple(map(float, m.groups())) for m in LINE.finditer(log)][2:]
    if not rows:
        print(f"{page}: no frame statistics in logcat (a release build without the extras?)")
        return
    if startup:
        metrics.add(f"{prefix}/start", startup, "ms")
    # "encode" is the render call (encoding, submitting, presenting), as in the stored baselines.
    scene, encode = (statistics.mean(r[i] for r in rows) for i in (1, 2))
    metrics.add(f"{prefix}/fps", statistics.mean(r[0] for r in rows), "fps")
    metrics.add(f"{prefix}/scene", scene, "ms")
    metrics.add(f"{prefix}/encode", encode, "ms")
    metrics.add(f"{prefix}/work", scene + encode, "ms")
    metrics.add(f"{prefix}/worst-gap", max(r[4] for r in rows), "ms", gate=False)


def run(args):
    if args.install:
        subprocess.run([str(ROOT / "android" / "build.sh"), "--profile", "--bench", "--install"], check=True)
    dev = Device(args.serial)
    if "device" not in dev.adb("devices"):
        raise SystemExit("no device connected (adb devices)")
    info = device_info(dev)
    args._info = info
    print(f"device: {info['model']} ({info['soc']}), Android {info['android']}, {info['screen']} @ {info['refresh_hz']} Hz")
    metrics = Metrics()
    seconds = args.seconds or (8 if args.mode == "swipe" else 6)
    for page in args.pages or PAGES:
        if args.mode == "swipe":
            swipe_page(dev, args.package, page, seconds, metrics, info["screen"])
        else:
            synthetic_page(dev, args.package, page, seconds, metrics)
    dev.sh("am", "force-stop", args.package)
    if not metrics.items:
        raise SystemExit("no data")
    return metrics


def extra(args):
    return {"device_info": getattr(args, "_info", {})}


def config(args):
    info = getattr(args, "_info", {})
    return {"mode": args.mode, "seconds": args.seconds or (8 if args.mode == "swipe" else 6),
            "pages": args.pages or "default", "package": args.package,
            "device": f"{info.get('model', '?')} {info.get('screen', '')}"}
