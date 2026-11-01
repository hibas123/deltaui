#!/usr/bin/env python3
"""The Flutter benchmark page in headless Chromium, measured like scripts/perflib/web.py measures
the Rust one: no frame rate limit (the rate is what the machine can do), requestAnimationFrame
intervals, main-thread time per frame, the app's own `flutterbench:` lines, and the bytes the
browser had to download. `--device phone` drives Chrome on a connected Android phone instead
(adb reverse + DevTools), `--live off` measures without the ticks.

    fvm flutter build web --release --dart-define=BENCH=true
    ./run_web.py [--repeat 3] [--seconds 8] [--live on|off] [--device desktop|phone]
"""
import argparse, asyncio, functools, gzip, http.server, json, os, re, shutil, socket, statistics
import subprocess, sys, tempfile, threading, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
DIST = os.path.join(HERE, "build/web")
LINE = re.compile(r"flutterbench: (\d+) frames/s \| per frame: build ([\d.]+) ms, raster ([\d.]+) ms, "
                  r"total ([\d.]+) ms")
RAF = "window.__perf={on:false,t:[]};(function l(t){if(window.__perf.on)window.__perf.t.push(t);requestAnimationFrame(l)})(0);"
served = {}


class Handler(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, fmt, *args):
        path = self.path.split("?")[0]
        f = os.path.join(DIST, path.lstrip("/"))
        if os.path.isfile(f):
            served[path] = os.path.getsize(f)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def percentile(v, p):
    return v[min(len(v) - 1, int(len(v) * p))]


async def measure(ws_url, url, seconds, warm):
    import websockets
    async with websockets.connect(ws_url, max_size=1 << 28) as ws:
        n, lines = 0, []

        def collect(e):
            if e.get("method") == "Runtime.consoleAPICalled":
                txt = " ".join(str(a.get("value", a.get("description", ""))) for a in e["params"]["args"])
                if "flutterbench:" in txt:
                    lines.append(txt)

        async def call(m, **p):
            nonlocal n
            n += 1
            await ws.send(json.dumps({"id": n, "method": m, "params": p}))
            while True:
                r = json.loads(await ws.recv())
                if r.get("id") == n:
                    return r.get("result", {})
                collect(r)

        async def pump(d):
            end = time.time() + d
            while time.time() < end:
                try:
                    collect(json.loads(await asyncio.wait_for(ws.recv(), 0.1)))
                except asyncio.TimeoutError:
                    pass

        async def metrics():
            got = await call("Performance.getMetrics")
            m = {x["name"]: x["value"] for x in got["metrics"]}
            return m["TaskDuration"], m["JSHeapUsedSize"]

        await call("Runtime.enable")
        await call("Page.enable")
        await call("Performance.enable")
        await call("Page.addScriptToEvaluateOnNewDocument", source=RAF)
        await call("Page.navigate", url=url)
        await pump(warm)
        lines.clear()
        t0, _ = await metrics()
        await call("Runtime.evaluate", expression="window.__perf.t=[];window.__perf.on=true")
        await pump(seconds)
        t1, heap = await metrics()
        stamps = (await call("Runtime.evaluate", expression="window.__perf.on=false;window.__perf.t",
                             returnByValue=True))["result"]["value"]
        await call("Page.navigate", url="about:blank")
        return stamps, lines, t1 - t0, heap


def pct(v):
    return v


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--seconds", type=int, default=8)
    ap.add_argument("--live", choices=["on", "off"], default="on")
    ap.add_argument("--device", choices=["desktop", "phone"], default="desktop")
    ap.add_argument("--save")
    args = ap.parse_args()
    import websockets  # noqa: F401

    handler = functools.partial(Handler, directory=DIST)
    port = 8766 if args.device == "phone" else 0
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    live = "" if args.live == "on" else "?live=0"
    browser = profile = None
    if args.device == "phone":
        sh = lambda *a: subprocess.run(["adb", *a], capture_output=True, text=True).stdout
        sh("reverse", f"tcp:{server.server_port}", f"tcp:{server.server_port}")
        sh("forward", "tcp:9334", "localabstract:chrome_devtools_remote")
        base, cdp = f"http://localhost:{server.server_port}/{live}", 9334
    else:
        cdp = free_port()
        profile = tempfile.mkdtemp(prefix="flutter-bench-web-")
        browser = subprocess.Popen(
            [shutil.which("chromium"), "--headless=new", "--no-sandbox", "--disable-dev-shm-usage",
             "--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan", "--enable-features=Vulkan",
             "--disable-gpu-vsync", "--disable-frame-rate-limit", "--window-size=1280,800",
             f"--user-data-dir={profile}", f"--remote-debugging-port={cdp}", "about:blank"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        base = f"http://127.0.0.1:{server.server_port}/{live}"
    runs = []
    try:
        for n in range(args.repeat):
            if args.device == "phone":
                sh("shell", "am", "force-stop", "com.android.chrome")
                time.sleep(1)
                sh("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", base, "com.android.chrome")
                time.sleep(4)
            ws_url = None
            for _ in range(100):
                try:
                    tabs = json.load(urllib.request.urlopen(f"http://127.0.0.1:{cdp}/json"))
                    ws_url = next(t["webSocketDebuggerUrl"] for t in tabs if t["type"] == "page" and
                                  (args.device == "desktop" or "localhost" in t["url"]))
                    break
                except Exception:
                    time.sleep(0.2)
            if not ws_url:
                sys.exit("could not reach Chromium")
            url = "about:blank" if args.device == "phone" else base
            if args.device == "phone":
                url = base
            stamps, lines, task, heap = asyncio.run(measure(ws_url, url, args.seconds, 10 if args.device == "phone" else 6))
            if len(stamps) < 10:
                print(f"run {n + 1}: no frames")
                continue
            d = sorted(b - a for a, b in zip(stamps, stamps[1:]))
            span = (stamps[-1] - stamps[0]) / 1000
            parsed = [m for m in (LINE.search(l) for l in lines) if m][1:]
            run = {"fps": (len(stamps) - 1) / span, "frame-p50": percentile(d, .5), "frame-p95": percentile(d, .95),
                   "main-thread-per-frame": task * 1000 / len(stamps), "js-heap": heap / 1048576}
            if parsed:
                run["build"] = statistics.mean(float(m.group(2)) for m in parsed)
                run["raster"] = statistics.mean(float(m.group(3)) for m in parsed)
            runs.append(run)
            print(f"run {n + 1}: " + ", ".join(f"{k} {v:.2f}" for k, v in run.items()))
    finally:
        if browser:
            browser.terminate()
            shutil.rmtree(profile, ignore_errors=True)
        server.shutdown()
    if not runs:
        sys.exit("no data")
    med = {k: statistics.median(r[k] for r in runs if k in r) for k in runs[0]}
    print("median: " + ", ".join(f"{k} {v:.2f}" for k, v in med.items()))
    raw = sum(served.values())
    gz = sum(len(gzip.compress(open(os.path.join(DIST, p.lstrip("/")), "rb").read(), 6)) for p in served)
    print(f"downloaded: {len(served)} files, {raw / 1e6:.2f} MB raw, {gz / 1e6:.2f} MB gzip")
    for p, size in sorted(served.items(), key=lambda kv: -kv[1])[:4]:
        print(f"   {size / 1e6:6.2f} MB  {p}")
    if args.save:
        os.makedirs(os.path.dirname(os.path.join(HERE, args.save)), exist_ok=True)
        json.dump({"target": f"flutter-web-{args.device}", "runs": runs, "median": med,
                   "bytes": raw, "gzip": gz}, open(os.path.join(HERE, args.save), "w"), indent=1)


main()
