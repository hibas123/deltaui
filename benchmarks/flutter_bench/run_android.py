#!/usr/bin/env python3
"""The Flutter benchmark page as an app on a connected Android phone: installs the APK, starts it,
reads the app's own `flutterbench:` lines from logcat and the process's CPU time and memory from
/proc (the same window for both). The phone must stay awake and unlocked.

    fvm flutter build apk --release --dart-define=BENCH=true            # build/variants/live-on.apk
    fvm flutter build apk --release --dart-define=BENCH=true --dart-define=LIVE=false   # live-off.apk
    ./run_android.py [--repeat 3] [--live on|off]
"""
import argparse, json, os, re, statistics, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
PKG = "dev.hibas.flutter_bench"
LINE = re.compile(r"flutterbench: (\d+) frames/s \| per frame: build ([\d.]+) ms, raster ([\d.]+) ms, "
                  r"total ([\d.]+) ms \(p95 ([\d.]+), max ([\d.]+)\) \| frame gap avg ([\d.]+) max ([\d.]+)")


def adb(*a, check=False):
    r = subprocess.run(["adb", *a], capture_output=True, text=True)
    return r.stdout


def cpu_ticks(pid):
    stat = adb("shell", f"cat /proc/{pid}/stat").split(")")[-1].split()
    return int(stat[11]) + int(stat[12])  # utime + stime, in 10 ms ticks


def rss_mb(pid):
    m = re.search(r"VmRSS:\s+(\d+) kB", adb("shell", f"cat /proc/{pid}/status"))
    return int(m.group(1)) / 1024 if m else 0


DELTAUI = "dev.hibas.deltaui.gallery"
DLINE = re.compile(r"deltaui gpu: (\d+) frames/s \| per frame: scene ([\d.]+) ms, acquire ([\d.]+), "
                   r"encode ([\d.]+), present ([\d.]+), gpu wait ([\d.]+) \| frame gap avg ([\d.]+) max ([\d.]+)")


def run_deltaui(live, seconds=14):
    """The Rust page (profile APK with the bench page, installed by `scripts/perf.py run android
    --install`), started with the same duration, and measured over the same window."""
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "svc", "power", "stayon", "usb")
    adb("shell", "am", "force-stop", "com.android.chrome")  # it would stay in front of the app
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    adb("shell", "am", "force-stop", DELTAUI)
    adb("logcat", "-c")
    adb("shell", "am", "start", "-W", "-n", f"{DELTAUI}/.MainActivity", "--es", "env_DELTAUI_PAGE", "bench",
        "--es", "env_DELTAUI_BENCH", str(seconds), "--es", "env_DELTAUI_FRAME_STATS", "1",
        "--es", "env_DELTAUI_LIVE", "1" if live else "0",
        *(["--es", "env_VELLO_NO_OP_CACHE", os.environ["VELLO_NO_OP_CACHE"]] if "VELLO_NO_OP_CACHE" in os.environ else []))
    time.sleep(5)
    pid = adb("shell", f"pidof {DELTAUI}").strip().split()[0:1]
    if not pid:
        return None
    pid = pid[0]
    t0 = cpu_ticks(pid)
    log0 = len(DLINE.findall(adb("logcat", "-d", "-s", "RustStdoutStderr:I")))
    time.sleep(6)
    t1 = cpu_ticks(pid)
    rss = rss_mb(pid)
    time.sleep(seconds - 11 + 3)
    rows = [tuple(map(float, m.groups())) for m in DLINE.finditer(adb("logcat", "-d", "-s", "RustStdoutStderr:I"))]
    window = rows[log0:log0 + 6] or rows[-6:]
    if not window:
        return None
    fps = statistics.mean(r[0] for r in window)
    scene, encode, present, wait = (statistics.mean(r[i] for r in window) for i in (1, 3, 4, 5))
    return {"fps": fps, "scene": scene, "encode": encode, "work": scene + encode + present + wait,
            "cpu-per-frame": (t1 - t0) * 10 / (fps * 6), "worst-gap": max(r[7] for r in window), "rss": rss}


def run_once(apk, seconds):
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "svc", "power", "stayon", "usb")
    adb("shell", "am", "force-stop", "com.android.chrome")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    adb("shell", "am", "force-stop", PKG)
    adb("install", "-r", apk)
    adb("logcat", "-c")
    adb("shell", "monkey", "-p", PKG, "-c", "android.intent.category.LAUNCHER", "1")
    time.sleep(5)
    pid = adb("shell", f"pidof {PKG}").strip()
    if not pid:
        return None
    t0 = cpu_ticks(pid)
    log0 = len(LINE.findall(adb("logcat", "-d", "-s", "flutter:I")))
    time.sleep(6)
    t1 = cpu_ticks(pid)
    rss = rss_mb(pid)
    log1 = adb("logcat", "-d", "-s", "flutter:I")
    deadline = time.time() + seconds + 10
    while "flutterbench: done" not in log1 and time.time() < deadline:
        time.sleep(1)
        log1 = adb("logcat", "-d", "-s", "flutter:I")
    rows = [tuple(map(float, m.groups())) for m in LINE.finditer(log1)]
    window = rows[log0:log0 + 6] or rows[-6:]  # the seconds the CPU time was taken over
    if not window:
        return None
    fps = statistics.mean(r[0] for r in window)
    build, raster = statistics.mean(r[1] for r in window), statistics.mean(r[2] for r in window)
    return {"fps": fps, "build": build, "raster": raster, "work": build + raster,
            "cpu-per-frame": (t1 - t0) * 10 / (fps * 6), "worst-gap": max(r[7] for r in window), "rss": rss}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--live", choices=["on", "off"], default="on")
    ap.add_argument("--app", choices=["flutter", "deltaui"], default="flutter")
    ap.add_argument("--save")
    args = ap.parse_args()
    apk = os.path.join(HERE, f"build/variants/live-{args.live}.apk")
    runs = []
    for n in range(args.repeat):
        run = run_deltaui(args.live == "on") if args.app == "deltaui" else run_once(apk, 14)
        if not run:
            print(f"run {n + 1}: no data (is the phone unlocked?)")
            continue
        runs.append(run)
        print(f"run {n + 1}: " + ", ".join(f"{k} {v:.2f}" for k, v in run.items()))
    if not runs:
        sys.exit("no data")
    med = {k: statistics.median(r[k] for r in runs) for k in runs[0]}
    print("median: " + ", ".join(f"{k} {v:.2f}" for k, v in med.items()))
    info = adb("shell", "getprop ro.product.model").strip()
    print("device:", info)
    if args.save:
        os.makedirs(os.path.dirname(os.path.join(HERE, args.save)), exist_ok=True)
        json.dump({"target": "flutter-android", "device": info, "runs": runs, "median": med},
                  open(os.path.join(HERE, args.save), "w"), indent=1)


main()
