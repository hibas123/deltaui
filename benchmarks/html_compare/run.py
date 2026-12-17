#!/usr/bin/env python3
"""Compare the standalone Gallery fixtures with equivalent browser DOM pages."""

import argparse
import asyncio
from contextlib import contextmanager, ExitStack
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
from threading import Thread
import time
from urllib.request import Request, urlopen

import websockets

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from perflib.web import free_port, percentile

SCENARIOS = ("inventory", "inventory-large", "messages", "forms", "live-tiles")
EXPERIMENTS = ("forms-virtual", "forms-tiles", "forms-retained-live", "forms-retained")
DEEP_SCROLL_START = 120000
MEDIAN_METRICS = (
    "raf_hz", "raf_p50_ms", "raf_p95_ms", "raf_p99_ms", "late_percent", "main_thread_percent",
    "paint_hz",
)
DRIVE = (HERE / "drive.js").read_text()


@contextmanager
def serve(dist):
    class Handler(SimpleHTTPRequestHandler):
        def translate_path(self, path):
            if path.startswith("/html/"):
                self.directory = str(HERE)
                return super().translate_path(path.removeprefix("/html"))
            self.directory = str(dist)
            return super().translate_path(path)

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join()


def http_json(url, method="GET"):
    with urlopen(Request(url, method=method), timeout=3) as response:
        return json.load(response)


def adb(*args):
    return subprocess.check_output(["adb", *args], text=True).strip()


@contextmanager
def browser(args, page_port):
    with ExitStack() as cleanup:
        if getattr(args, "launcher", None):
            # The caller owns the browser (its own window, display and accounting).
            ws, version = args.launcher()
            yield ws, version
            return
        if args.android:
            port = int(adb("forward", "tcp:0", "localabstract:chrome_devtools_remote"))
            cleanup.callback(adb, "forward", "--remove", f"tcp:{port}")
            adb("reverse", f"tcp:{page_port}", f"tcp:{page_port}")
            cleanup.callback(adb, "reverse", "--remove", f"tcp:{page_port}")
        else:
            port = free_port()
            profile = cleanup.enter_context(tempfile.TemporaryDirectory(prefix="html-compare-"))
            process = subprocess.Popen(
                [
                    args.chromium, *([] if args.headed else ["--headless=new"]),
                    "--disable-dev-shm-usage", "--enable-gpu", "--ignore-gpu-blocklist",
                    "--enable-unsafe-webgpu", "--use-angle=vulkan",
                    "--enable-features=Vulkan,WebGPU",
                    f"--user-data-dir={profile}", f"--remote-debugging-port={port}",
                    "about:blank",
                ],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )

            def close():
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

            cleanup.callback(close)

        cdp = f"http://127.0.0.1:{port}"
        for _ in range(60):
            try:
                info = http_json(f"{cdp}/json/version")
                break
            except (OSError, ValueError):
                time.sleep(0.2)
        else:
            raise RuntimeError("Cannot reach Chrome DevTools. On Android, open Chrome first.")

        if args.android:
            # Android Chrome may reject /json/new even though its browser target can open tabs.
            from websockets.sync.client import connect

            with connect(info["webSocketDebuggerUrl"]) as control:
                def target_command(call_id, method, **params):
                    control.send(json.dumps(dict(id=call_id, method=method, params=params)))
                    while True:
                        reply = json.loads(control.recv(timeout=5))
                        if reply.get("id") == call_id:
                            if "error" in reply:
                                raise RuntimeError(f'{method}: {reply["error"]}')
                            return reply["result"]

                target = target_command(1, "Target.createTarget", url="about:blank")["targetId"]
                try:
                    yield f"ws://127.0.0.1:{port}/devtools/page/{target}", info["Browser"]
                finally:
                    target_command(2, "Target.closeTarget", targetId=target)
            return

        tab = http_json(f"{cdp}/json/new?about:blank", method="PUT")
        def close_tab():
            with urlopen(f'{cdp}/json/close/{tab["id"]}', timeout=3):
                pass

        cleanup.callback(close_tab)
        yield tab["webSocketDebuggerUrl"], info["Browser"]


class DevTools:
    def __init__(self, socket):
        self.socket = socket
        self.id = 0
        self.console = []
        self.exceptions = []
        self.trace = []
        self.trace_done = False

    async def call(self, method, **params):
        self.id += 1
        await self.socket.send(json.dumps(dict(id=self.id, method=method, params=params)))
        while True:
            message = json.loads(await asyncio.wait_for(self.socket.recv(), 30))
            if message.get("id") == self.id:
                if "error" in message:
                    raise RuntimeError(f'{method}: {message["error"]}')
                return message.get("result", {})
            match message.get("method"):
                case "Tracing.dataCollected":
                    self.trace.extend(message["params"]["value"])
                case "Tracing.tracingComplete":
                    self.trace_done = True
                case "Runtime.consoleAPICalled":
                    self.console.extend(str(arg.get("value", "")) for arg in message["params"]["args"])
                case "Runtime.exceptionThrown":
                    self.exceptions.append(message["params"]["exceptionDetails"])

    async def evaluate(self, expression):
        result = await self.call(
            "Runtime.evaluate", expression=expression, returnByValue=True, awaitPromise=True
        )
        if "exceptionDetails" in result:
            raise RuntimeError(result["exceptionDetails"])
        return result["result"].get("value")

    async def metrics(self):
        return {item["name"]: item["value"] for item in (await self.call("Performance.getMetrics"))["metrics"]}


# HC_WEBGPU_CALLS=1: counts the WebGPU calls of the page (window.__gpuCalls), printed after the run.
COUNT_WEBGPU = """
(() => {
  const counts = {}, bytes = {};
  const wrap = (proto, names) => {
    if (!proto) return;
    for (const name of names) {
      const original = proto[name];
      if (typeof original !== 'function') continue;
      proto[name] = function (...args) {
        const key = proto.constructor.name + '.' + name;
        counts[key] = (counts[key] || 0) + 1;
        if (name === 'writeBuffer' && args[2]) bytes[key] = (bytes[key] || 0) + (args[2].byteLength || 0);
        if (name === 'writeTexture' && args[1]) bytes[key] = (bytes[key] || 0) + (args[1].byteLength || 0);
        if (name === 'createBuffer' && args[0]) bytes[key] = (bytes[key] || 0) + (args[0].size || 0);
        return original.apply(this, args);
      };
    }
  };
  if (!window.GPUDevice) return;
  const all = (cls) => Object.getOwnPropertyNames(cls.prototype).filter((n) => n !== 'constructor' && !/^(label|features|limits|lost|queue|adapterInfo|size|usage|mapState|width|height|depthOrArrayLayers|format|dimension|mipLevelCount|sampleCount|onuncapturederror)$/.test(n));
  for (const cls of [GPUDevice, GPUQueue, GPUCommandEncoder, GPURenderPassEncoder, GPUComputePassEncoder, GPUBuffer, GPUTexture, GPUCanvasContext]) {
    if (cls) wrap(cls.prototype, all(cls).filter((n) => { try { return typeof Object.getOwnPropertyDescriptor(cls.prototype, n).value === 'function'; } catch { return false; } }));
  }
  window.__gpuCalls = () => ({ counts: { ...counts }, bytes: { ...bytes } });
  window.__gpuCallsReset = () => { for (const k in counts) delete counts[k]; for (const k in bytes) delete bytes[k]; };
})();
"""


# HC_MEMORY=1: where the memory of the browser is: per process (smaps_rollup), the JS heap and the
# WebAssembly memories of the page.
TRACK_WASM_MEMORY = """
(() => {
  const memories = [];
  const Original = WebAssembly.Memory;
  WebAssembly.Memory = new Proxy(Original, { construct(target, args) { const m = new target(...args); memories.push(m); return m; } });
  const instantiate = WebAssembly.instantiate;
  window.__wasmMemory = () => memories.map((m) => m.buffer.byteLength);
})();
"""


def memory_report(meter):
    import re
    rows = []
    for pid in meter.pids():
        try:
            cmdline = Path(f"/proc/{pid}/cmdline").read_bytes().decode(errors="replace").split("\0")
            kind = next((a.split("=", 1)[1] for a in cmdline if a.startswith("--type=")), "browser")
            if kind == "utility":
                kind += ":" + next((a.split("=", 1)[1] for a in cmdline if a.startswith("--utility-sub-type=")), "?").rsplit(".", 1)[-1]
            roll = {k: int(v) for k, v in re.findall(r"^(\w+):\s+(\d+) kB", Path(f"/proc/{pid}/smaps_rollup").read_text(), re.M)}
        except OSError:
            continue
        rows.append((kind, pid, roll))
    print("MEMORY per process (MiB: Pss, private dirty, shared)")
    for kind, pid, roll in sorted(rows, key=lambda r: -r[2].get("Pss", 0)):
        print(f"  {kind:28} {pid:8} pss {roll.get('Pss', 0) / 1024:7.1f}  private {roll.get('Private_Dirty', 0) / 1024:7.1f}  shared {(roll.get('Shared_Clean', 0) + roll.get('Shared_Dirty', 0)) / 1024:7.1f}")
    cg = meter.cgroup
    stat = {k: int(v) for k, v in (l.split() for l in (cg / "memory.stat").read_text().splitlines())}
    print("MEMORY cgroup (MiB): " + ", ".join(f"{k} {stat[k] / 2**20:.1f}" for k in ("anon", "file", "shmem", "file_mapped", "kernel") if k in stat))


async def measure(cdp, base, implementation, scenario, args):
    if os.environ.get("HC_MEMORY"):
        await cdp.call("Page.addScriptToEvaluateOnNewDocument", source=TRACK_WASM_MEMORY)
    if os.environ.get("HC_WEBGPU_CALLS"):
        await cdp.call("Page.addScriptToEvaluateOnNewDocument", source=COUNT_WEBGPU)
    await cdp.call("Page.navigate", url="about:blank")
    cdp.console.clear()
    cdp.exceptions.clear()
    path = "/html/index.html" if implementation == "html" else "/"
    url = f"{base}{path}?compare={scenario}&gpu={args.gpu}&run={time.monotonic_ns()}{getattr(args, 'url_extra', '') if implementation == 'deltaui' else ''}"
    await cdp.call("Page.navigate", url=url)
    expects_gpu = implementation == "deltaui" and args.gpu != "off"
    gpu_marker = "deltaui: GPU rendering on "
    started = time.monotonic()
    while time.monotonic() - started < 25:
        status = await cdp.evaluate(
            """({url: location.href, ready: typeof window.__comparisonStep === 'function',
                 width: innerWidth, height: innerHeight, dpr: devicePixelRatio})"""
        )
        gpu_ready = any(line.startswith(gpu_marker) for line in cdp.console)
        if cdp.exceptions:
            raise RuntimeError(cdp.exceptions)
        if status["url"] == url and status["ready"] and (not expects_gpu or gpu_ready):
            break
        await asyncio.sleep(0.1)
    else:
        raise RuntimeError(f"{implementation}/{scenario} failed to become ready: {cdp.console[-10:]}")
    if scenario == "live-tiles" and status["height"] < 636:
        raise RuntimeError("The live grid needs at least 636 CSS px of viewport height.")
    if status["width"] < 360:
        raise RuntimeError("The comparison needs at least 360 CSS px of viewport width.")

    origin = DEEP_SCROLL_START if scenario == "inventory-large" else 0

    async def drive(seconds, active=True):
        options = dict(scenario=scenario, duration=seconds * 1000, refresh=args.refresh,
                       origin=origin, drive=active)
        return await cdp.evaluate(f"({DRIVE})({json.dumps(options)})")

    idle = await drive(0.5, active=False)
    if args.prime_sections and scenario in ("forms-retained-live", "forms-retained"):
        for offset in range(0, 1801, 360):
            await cdp.evaluate(f"window.__comparisonStep({offset}, 0)")
            await drive(0.35, active=False)
        await cdp.evaluate("window.__comparisonStep(0, 0)")
    await drive(args.warmup)
    if scenario != "live-tiles":
        await cdp.evaluate(f"window.__comparisonStep({origin}, 0)")
        await drive(0.15, active=False)
    painted_before = await cdp.evaluate("window.__comparisonDraws?.() ?? null")
    tiles_before = await cdp.evaluate("window.__comparisonTileStats?.() ?? null")
    metrics_before = await cdp.metrics()
    meter = getattr(args, "meter", None)  # resource accounting of the whole browser (see perflib/parity)
    if meter:
        meter.start()
    # HC_TRACE=<file prefix>: a Chromium trace of the measured seconds (all processes), for
    # scripts/trace-summary.py. HC_TRACE_CATEGORIES overrides the categories.
    trace_to = os.environ.get("HC_TRACE")
    if trace_to:
        categories = os.environ.get("HC_TRACE_CATEGORIES", "toplevel,gpu,viz,disabled-by-default-gpu.dawn,disabled-by-default-gpu.service")
        cdp.trace.clear()
        cdp.trace_done = False
        await cdp.call("Tracing.start", categories=categories, transferMode="ReportEvents")
    if os.environ.get("HC_WEBGPU_CALLS"):
        await cdp.evaluate("window.__gpuCallsReset?.()")
    active = await drive(args.seconds)
    if os.environ.get("HC_WEBGPU_CALLS"):
        calls = await cdp.evaluate("window.__gpuCalls ? window.__gpuCalls() : null")
        frames = await cdp.evaluate("window.__comparisonDraws?.() ?? null")
        painted = None if frames is None or painted_before is None else frames - painted_before
        print(f"WEBGPU CALLS {implementation}/{scenario}: {painted} painted frames in {args.seconds} s")
        for key, n in sorted((calls or {}).get("counts", {}).items(), key=lambda kv: -kv[1]):
            size = (calls["bytes"].get(key) or 0)
            per = f"{n / painted:8.2f}/frame" if painted else ""
            print(f"  {key:44} {n:7d} {per}  {size / 1024:10.1f} KiB" if size else f"  {key:44} {n:7d} {per}")
    if trace_to:
        await cdp.call("Tracing.end")
        while not cdp.trace_done:
            try:
                message = json.loads(await asyncio.wait_for(cdp.socket.recv(), 30))
            except TimeoutError:
                break
            match message.get("method"):
                case "Tracing.dataCollected":
                    cdp.trace.extend(message["params"]["value"])
                case "Tracing.tracingComplete":
                    cdp.trace_done = True
        Path(f"{trace_to}.{implementation}.{scenario}.json").write_text(json.dumps(cdp.trace))
    if os.environ.get("HC_MEMORY") and meter:
        print(f"MEMORY {implementation}/{scenario}")
        memory_report(meter)
        heap = await cdp.metrics()
        print("MEMORY JS heap (MiB): used %.1f total %.1f" % (heap.get("JSHeapUsedSize", 0) / 2**20, heap.get("JSHeapTotalSize", 0) / 2**20))
        wasm = await cdp.evaluate("window.__wasmMemory ? window.__wasmMemory() : null")
        print("MEMORY wasm memories (MiB): " + str([round(b / 2**20, 1) for b in wasm or []]))
    resources = meter.stop().result() if meter else None
    metrics_after = await cdp.metrics()
    idle_resources = None
    if meter and getattr(args, "idle_seconds", 0):
        await cdp.evaluate("window.__comparisonStep(%d, 0)" % origin)
        await drive(0.3, active=False)
        meter.start()
        idle_active = await drive(args.idle_seconds, active=False)
        idle_resources = meter.stop().result()
        idle_resources["raf_hz"] = len(idle_active["gaps"]) / idle_active["span"]
    # Let paint for the last requested offset or tick finish.
    await drive(0.15, active=False)
    painted_after = await cdp.evaluate("window.__comparisonDraws?.() ?? null")
    tiles_after = await cdp.evaluate("window.__comparisonTileStats?.() ?? null")
    if cdp.exceptions:
        raise RuntimeError(cdp.exceptions)
    # `?partial=verify` (HC_URL_EXTRA=&partial=verify): every frame was also drawn whole and compared.
    if os.environ.get("HC_PRINT_CONSOLE"):
        print("CONSOLE " + implementation + "/" + scenario + ": " + repr([l[:120] for l in cdp.console][:30]))
    verified = [line for line in cdp.console if line.startswith("deltaui verify")]
    if verified:
        bad = [line for line in verified if "MISMATCH" in line]
        print(f"VERIFY {implementation}/{scenario}: {len(verified) - len(bad)} frames identical, {len(bad)} differ"
              + "".join(f"\n  {line}" for line in bad[:5]))
    if expects_gpu and any(
        "GPU rendering lost" in line or "using the CPU" in line or "staying on the CPU" in line
        for line in cdp.console
    ):
        raise RuntimeError(f"GPU became unavailable: {cdp.console[-10:]}")
    if len(active["gaps"]) < 5 or not idle["gaps"]:
        raise RuntimeError(f"{implementation}/{scenario}: too few rAF samples")
    if scenario == "live-tiles":
        if active["applied"] != int(args.seconds * 1000 * 30 / 1000):
            raise RuntimeError(f"{implementation}/{scenario}: updates were not applied")
    elif active["error"] > 1 or active["maxOffset"] < min(900 * args.seconds, 1800) * 0.8:
        raise RuntimeError(f"{implementation}/{scenario}: viewport did not follow the scroll workload")
    painted = None if painted_before is None else painted_after - painted_before
    if implementation == "deltaui" and not painted:
        raise RuntimeError(f"{implementation}/{scenario}: no DeltaUI frames painted")
    tile_cache = None
    if tiles_before is not None and tiles_after is not None:
        tile_cache = {
            "hits": tiles_after[0] - tiles_before[0],
            "misses": tiles_after[1] - tiles_before[1],
            "retained_rgba_bytes": tiles_after[2],
        }

    gaps = sorted(active["gaps"])
    elapsed = metrics_after["Timestamp"] - metrics_before["Timestamp"]
    return {
        "scenario": scenario, "implementation": implementation,
        "renderer": next((line.removeprefix(gpu_marker) for line in reversed(cdp.console)
                          if line.startswith(gpu_marker)), "DOM" if implementation == "html" else "CPU"),
        "viewport": {key: status[key] for key in ("width", "height", "dpr")},
        "raf_hz": len(gaps) / active["span"],
        "raf_p50_ms": statistics.median(gaps),
        "raf_p95_ms": percentile(gaps, 0.95),
        "raf_p99_ms": percentile(gaps, 0.99),
        "late_percent": 100 * active["late"] / len(gaps),
        "idle_raf_p50_ms": statistics.median(idle["gaps"]),
        "main_thread_percent": 100 * (metrics_after["TaskDuration"] - metrics_before["TaskDuration"]) / elapsed,
        "painted_frames": painted,
        "paint_hz": None if painted is None else painted / active["span"],
        "tile_cache": tile_cache,
        "applied": active["applied"], "scroll_origin_px": origin, "max_scroll_px": active["maxOffset"],
        "resources": resources, "idle_resources": idle_resources,
    }


async def run(ws, base, args):
    async with websockets.connect(ws) as socket:
        cdp = DevTools(socket)
        for domain in ("Page", "Runtime", "Performance"):
            await cdp.call(f"{domain}.enable")
        await cdp.call("Page.bringToFront")
        if not args.android and not getattr(args, "real_window", False):
            await cdp.call(
                "Emulation.setDeviceMetricsOverride",
                width=args.width, height=args.height, deviceScaleFactor=args.dpr, mobile=False,
            )
        results = []
        for repeat in range(args.repeat):
            order = ("html", "deltaui") if (repeat + getattr(args, "order_offset", 0)) % 2 == 0 else ("deltaui", "html")
            for scenario in args.scenario or SCENARIOS:
                for implementation in order:
                    row = await measure(cdp, base, implementation, scenario, args)
                    row["repeat"] = repeat + 1
                    results.append(row)
                    paint = "" if row["paint_hz"] is None else f"  {row['paint_hz']:.1f} paints/s"
                    print(
                        f"{scenario:16} {implementation:8} {row['raf_hz']:5.1f} rAF/s  "
                        f"p95 {row['raf_p95_ms']:5.1f} ms  late {row['late_percent']:5.1f}%  "
                        f"main {row['main_thread_percent']:5.1f}%  {row['renderer']}{paint}",
                        flush=True,
                    )
        return results


def summarize(results, scenarios):
    summary = {}
    for scenario in scenarios:
        rows = [row for row in results if row["scenario"] == scenario]
        if any(row["viewport"] != rows[0]["viewport"] for row in rows):
            raise RuntimeError(f"{scenario}: the viewport changed during the comparison")
        summary[scenario] = {}
        for implementation in ("html", "deltaui"):
            runs = [row for row in rows if row["implementation"] == implementation]
            summary[scenario][implementation] = {
                metric: statistics.median(r[metric] for r in runs)
                for metric in MEDIAN_METRICS if runs[0][metric] is not None
            }
    return summary


def build(dist, scenarios=None):
    """Builds the Wasm bundle of the benchmark pages (release, with the experiment features if asked)."""
    env = dict(os.environ)
    env.pop("NO_COLOR", None)  # Trunk 0.21 expects a bool, some shells export 1.
    features = "html-bench-tiles" if any(s in EXPERIMENTS for s in scenarios or ()) else "html-bench"
    subprocess.run(
        ["trunk", "build", "--release", "--locked", "--cargo-profile", "web",
         "--features", features, "--public-url", "./", "--dist", str(dist)],
        cwd=ROOT / "crates/gallery", env=env, check=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", action="store_true", help="build a release Wasm bundle with Trunk")
    parser.add_argument("--dist", type=Path, default=ROOT / "target/html-compare-dist")
    parser.add_argument("--scenario", action="append", choices=SCENARIOS + EXPERIMENTS)
    parser.add_argument("--seconds", type=float, default=6)
    parser.add_argument("--warmup", type=float, default=1)
    parser.add_argument("--prime-sections", action="store_true", help="pause along the form scroll path before measuring warm sections")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--gpu", choices=("webgpu", "webgl", "off"), default="webgpu")
    parser.add_argument("--refresh", type=float, default=60, help="target display Hz for late-frame accounting")
    parser.add_argument("--chromium", default="chromium")
    parser.add_argument("--headed", action="store_true")
    parser.add_argument("--android", action="store_true", help="use the real viewport and DPR of open Android Chrome via adb")
    parser.add_argument("--width", type=int, default=1200)
    parser.add_argument("--height", type=int, default=720)
    parser.add_argument("--dpr", type=float, default=1)
    parser.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.seconds <= 0 or args.warmup <= 0 or args.repeat < 1 or args.refresh <= 0:
        parser.error("seconds, warmup, repeat and refresh must be positive")
    args.dist = args.dist.resolve()
    if args.build:
        build(args.dist, args.scenario)
    if not (args.dist / "index.html").is_file():
        parser.error("missing benchmark build, run with --build")
    if args.android and adb("get-state") != "device":
        parser.error("connect an Android device to adb")

    with serve(args.dist) as port, browser(args, port) as (ws, version):
        print(f"{version} | {'Android Chrome' if args.android else 'Linux Chromium'} | target {args.refresh:g} Hz")
        results = asyncio.run(run(ws, f"http://localhost:{port}", args))
    summary = summarize(results, args.scenario or SCENARIOS)
    if args.save:
        args.save.parent.mkdir(parents=True, exist_ok=True)
        args.save.write_text(json.dumps({
            "workload_version": 2,
            "browser": version,
            "android": args.android,
            "headless": not (args.headed or args.android),
            "seconds": args.seconds,
            "primed_sections": args.prime_sections,
            "target_hz": args.refresh,
            "medians": summary,
            "runs": results,
        }, indent=2) + "\n")


if __name__ == "__main__":
    main()
