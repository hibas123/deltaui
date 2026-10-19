#!/usr/bin/env python3
"""Frame rate of the gallery on a connected Android phone while it scrolls.

    scripts/android-fps.py [seconds]

Open a page with something long to scroll first (e.g. "Big lists"). Scrolls with `adb shell input
swipe` (the phone's coordinates: a 1440x3216 screen) and reads SurfaceFlinger's present timestamps
of the app's surface: frames per second and the spread of the intervals. Also prints the display
mode before, during and after (the refresh rate the system chose).
"""
import re, subprocess, sys, threading, time

def sh(*args):
    return subprocess.run(["adb", "shell", " ".join(args)], capture_output=True, text=True).stdout

def mode():
    m = re.search(r"mActiveModeId=(\d+)", sh("dumpsys", "display"))
    return m.group(1) if m else "?"

def main():
    seconds = float(sys.argv[1]) if len(sys.argv) > 1 else 6
    layers = [l.strip() for l in sh("dumpsys", "SurfaceFlinger", "--list").splitlines()
              if "gallery" in l and "(BLAST)" in l]
    if not layers:
        sys.exit("the gallery is not running")
    layer = layers[0]
    print("display mode before:", mode())
    stop = False
    def scroll():
        a, b = 2400, 900
        while not stop:
            subprocess.run(["adb", "shell", "input", "swipe", "720", str(a), "720", str(b), "350"])
            a, b = b, a
    thread = threading.Thread(target=scroll)
    thread.start()
    time.sleep(1.0)
    sh("dumpsys", "SurfaceFlinger", "--latency-clear", f"'{layer}'")
    time.sleep(seconds)
    print("display mode while scrolling:", mode())
    out = [l for l in sh("dumpsys", "SurfaceFlinger", "--latency", f"'{layer}'").strip().splitlines()
           if not l.startswith("----")]
    stop = True
    thread.join()
    period = int(out[0])
    present = sorted(int(r.split()[1]) for r in out[1:] if len(r.split()) == 3 and 0 < int(r.split()[1]) < 10**18)
    d = sorted((b - a) / 1e6 for a, b in zip(present, present[1:]))
    n = len(d)
    print(f"refresh period {period/1e6:.2f} ms; {len(present)} frames")
    print(f"fps {1000*n/sum(d):.1f} | interval ms p50 {d[n//2]:.1f} p90 {d[int(n*.9)]:.1f} "
          f"p99 {d[int(n*.99)]:.1f} max {d[-1]:.1f} | over 20 ms: {sum(x > 20 for x in d)} of {n}")
    time.sleep(2)
    print("display mode 2 s after:", mode())

if __name__ == "__main__":
    main()
