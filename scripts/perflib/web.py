"""Web target: the wasm build in headless Chromium, driven over the DevTools protocol.

Per page the gallery loads with `?gpu=<mode>&deltaui-bench` (repaints every frame and logs the
cost per 120 frames), a wheel event goes in every ~16 ms, and `requestAnimationFrame` intervals,
the renderer's CPU time and the `deltaui bench:` console lines are recorded. Chromium runs
without the frame rate limit, so the rate is what the machine can do, not the display's.
Also records the size of the wasm bundle (raw and gzip).

Needs `pip install websockets`, `chromium` and, for `--build`, `trunk`.
"""
import os, asyncio, functools, gzip, http.server, json, re, shutil, socket, statistics, subprocess
import tempfile, threading, time, urllib.request

from .result import Metrics, ROOT

PAGES = ["lists", "table", "visuals", "canvas", "charts", "overlays", "bench"]
DEFAULT_DIST = ROOT / "target" / "perf-web-dist"
LINE = re.compile(r"deltaui bench: (\d+) frames, paint call avg ([\d.]+) ms \(scene ([\d.]+) \+ render call "
                  r"([\d.]+)\), gpu frame avg ([\d.]+|-)")
RAF = "window.__perf={on:false,t:[]};(function l(t){if(window.__perf.on)window.__perf.t.push(t);requestAnimationFrame(l)})(0);"


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def percentile(sorted_values, p):
    return sorted_values[min(len(sorted_values) - 1, int(len(sorted_values) * p))]


def build(dist):
    print("building the web gallery (trunk, release, bench page)...")
    subprocess.run(["trunk", "build", "--release", "--cargo-profile", "web", "--features", "bench",
                    "--dist", str(dist)], cwd=ROOT / "crates" / "gallery", check=True)


async def measure_page(ws_url, base, gpu, page, seconds):
    import websockets
    async with websockets.connect(ws_url, max_size=64 * 1024 * 1024) as ws:
        next_id, lines = 0, []

        def collect(event):
            if event.get("method") == "Runtime.consoleAPICalled":
                p = event["params"]
                text = " ".join(str(a.get("value", a.get("description", ""))) for a in p["args"])
                if "deltaui bench:" in text:
                    lines.append((time.time(), text))
                elif p["type"] in ("error", "warning") and "integrity" not in text:
                    print(f"  [{p['type']}] {text[:160]}")
            elif event.get("method") == "Runtime.exceptionThrown":
                print("  [exception]", json.dumps(event["params"]["exceptionDetails"])[:200])

        async def call(method, **params):
            nonlocal next_id
            next_id += 1
            await ws.send(json.dumps({"id": next_id, "method": method, "params": params}))
            while True:
                reply = json.loads(await ws.recv())
                if reply.get("id") == next_id:
                    return reply.get("result", {})
                collect(reply)

        async def pump(duration):
            end = time.time() + duration
            while time.time() < end:
                try:
                    collect(json.loads(await asyncio.wait_for(ws.recv(), 0.1)))
                except asyncio.TimeoutError:
                    pass

        async def task_seconds():
            got = await call("Performance.getMetrics")
            m = {x["name"]: x["value"] for x in got["metrics"]}
            return m["TaskDuration"], m["JSHeapUsedSize"]

        await call("Runtime.enable")
        await call("Page.enable")
        await call("Performance.enable")
        await call("Emulation.setDeviceMetricsOverride", width=1280, height=800, deviceScaleFactor=1, mobile=False)
        await call("Page.addScriptToEvaluateOnNewDocument", source=RAF)
        await call("Page.navigate", url="about:blank")
        await pump(0.3)
        await call("Page.navigate", url=f"{base}/?gpu={gpu}&deltaui-bench{'&live' if page == 'bench' and os.environ.get('DELTAUI_LIVE') != '0' else ''}#{page}")
        await pump(3.0)  # load, compile, first frames
        lines.clear()
        task0, _ = await task_seconds()
        await call("Runtime.evaluate", expression="window.__perf.t=[];window.__perf.on=true")
        start = time.time()
        direction, n = 40, 0
        while time.time() - start < seconds:
            await call("Input.dispatchMouseEvent", type="mouseWheel", x=640, y=400, deltaX=0, deltaY=direction)
            n += 1
            if n % 60 == 0:
                direction = -direction
            await pump(0.012)
        task1, heap = await task_seconds()
        got = await call("Runtime.evaluate", expression="window.__perf.on=false;window.__perf.t", returnByValue=True)
        stamps = got["result"]["value"]
        await call("Page.navigate", url="about:blank")
        return stamps, [t for _, t in lines], task1 - task0, heap


def run(args):
    import websockets  # noqa: F401  (fail early with a clear message)
    dist = (ROOT / args.dist) if args.dist else DEFAULT_DIST
    if args.build or not (dist / "index.html").exists():
        build(dist)
    metrics = Metrics()
    wasm = sorted(dist.glob("*.wasm"))
    if wasm:
        raw = wasm[0].read_bytes()
        metrics.add("web/bundle/wasm", len(raw), "bytes")
        metrics.add("web/bundle/wasm-gzip", len(gzip.compress(raw, 6)), "bytes")

    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(dist))
    handler.log_message = lambda *a, **k: None
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"

    port = free_port()
    profile = tempfile.mkdtemp(prefix="deltaui-perf-web-")
    browser = subprocess.Popen(
        [shutil.which("chromium") or "chromium", "--headless=new", "--no-sandbox", "--disable-dev-shm-usage",
         "--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan", "--enable-features=Vulkan,WebGPU",
         "--enable-unsafe-webgpu", "--disable-gpu-vsync", "--disable-frame-rate-limit",
         "--window-size=1280,800", f"--user-data-dir={profile}", f"--remote-debugging-port={port}", "about:blank"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        ws_url = None
        for _ in range(100):
            try:
                tabs = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json"))
                ws_url = next(t["webSocketDebuggerUrl"] for t in tabs if t["type"] == "page")
                break
            except Exception:
                time.sleep(0.2)
        if not ws_url:
            raise SystemExit("could not reach Chromium")
        for page in args.pages or PAGES:
            stamps, lines, task, heap = asyncio.run(measure_page(ws_url, base, args.gpu, page, args.seconds or 5))
            if len(stamps) < 10:
                print(f"{page}: no frames")
                continue
            d = sorted(b - a for a, b in zip(stamps, stamps[1:]))
            span = (stamps[-1] - stamps[0]) / 1000
            prefix = f"web/{args.gpu}/{page}"
            metrics.add(f"{prefix}/fps", (len(stamps) - 1) / span, "fps")
            metrics.add(f"{prefix}/frame-p50", percentile(d, 0.5), "ms")
            metrics.add(f"{prefix}/frame-p95", percentile(d, 0.95), "ms")
            metrics.add(f"{prefix}/frame-p99", percentile(d, 0.99), "ms", gate=False)
            metrics.add(f"{prefix}/main-thread-per-frame", task * 1000 / len(stamps), "ms")
            metrics.add(f"{prefix}/js-heap", heap / 1048576, "MB")
            parsed = [LINE.search(t) for t in lines]
            parsed = [m for m in parsed if m][1:]  # the first window includes the warm-up
            if parsed:
                for i, name in ((2, "paint"), (3, "scene"), (4, "render-call")):
                    metrics.add(f"{prefix}/{name}", statistics.mean(float(m.group(i)) for m in parsed), "ms")
                gpu = [float(m.group(5)) for m in parsed if m.group(5) != "-"]
                if gpu:
                    metrics.add(f"{prefix}/gpu-frame", statistics.mean(gpu), "ms", gate=False)  # includes queueing when uncapped
    finally:
        browser.terminate()
        server.shutdown()
        shutil.rmtree(profile, ignore_errors=True)
    return metrics


def config(args):
    return {"gpu": args.gpu, "seconds": args.seconds or 5, "pages": args.pages or "default",
            "device": "headless-chromium", "viewport": "1280x800"}
