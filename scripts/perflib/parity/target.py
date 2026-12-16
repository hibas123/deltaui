"""The `parity` target of scripts/perf.py (see __init__)."""
import asyncio, importlib.util, json, os, shutil, signal, statistics, subprocess, sys, tempfile, threading, time
import urllib.request
from pathlib import Path

from ..result import Metrics, ROOT
from ..web import free_port
from .display import CLASS, VirtualDisplay
from .meter import Meter

SCENARIOS = ("inventory", "messages", "forms", "live-tiles")
SUBJECTS = ("html", "deltaui", "native")  # DOM, DeltaUI as Wasm in the browser, the native gallery
DEFAULT_DIST = ROOT / "target" / "parity-dist"
# Hyprland's headless output presents at 60 Hz whatever mode it is given (30 Hz is honoured, 120 and
# 240 are not). The costs per frame are real; the cost per second at 120 Hz is twice the one measured.
PRESENT_HZ = 60
_runs = 0  # runs so far in this process: which implementation goes first alternates between them


def _html_compare():
    spec = importlib.util.spec_from_file_location("html_compare_run", ROOT / "benchmarks" / "html_compare" / "run.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def chromium_command(args, profile, port):
    """A browser that cannot open anything but its one benchmark window: fresh profile, no restore."""
    return [
        "chromium", "--ozone-platform=wayland", f"--class={CLASS}", "--kiosk", "--no-first-run",
        "--no-default-browser-check", "--disable-session-crashed-bubble", "--hide-crash-restore-bubble",
        "--disable-infobars", "--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan",
        "--enable-features=Vulkan,WebGPU", "--enable-unsafe-webgpu",
        f"--user-data-dir={profile}",
        f"--remote-debugging-port={port}", "about:blank",
    ]


class Guard(threading.Thread):
    """Ends the run the moment a window of it is anywhere but on the virtual output."""

    def __init__(self, display, meter, unit):
        super().__init__(daemon=True)
        self.display, self.meter, self.unit = display, meter, unit
        self.stop = threading.Event()
        self.violation = None

    def run(self):
        while not self.stop.wait(0.1):
            stray = self.display.stray_windows(set(self.meter.pids()))
            if stray:
                self.violation = [(c["class"], c["workspace"].get("name"), c["monitor"]) for c in stray]
                subprocess.run(["systemctl", "--user", "kill", "--signal=SIGKILL", f"{self.unit}.scope"],
                               capture_output=True)
                return


def run(args):
    import websockets  # noqa: F401  (fail early with a clear message)
    global _runs
    # SIGTERM must still remove the virtual output and stop the browser (the `with` blocks below).
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    hc = _html_compare()
    dist = (ROOT / args.dist) if args.dist else DEFAULT_DIST
    if args.build or not (dist / "index.html").is_file():
        hc.build(dist, args.scenario or SCENARIOS)
    scenarios = args.scenario or list(SCENARIOS)
    profile = tempfile.mkdtemp(prefix="parity-profile-")
    unit = f"perf-parity-{os.getpid()}"
    port = free_port()
    state = {}
    subjects = args.subject or list(SUBJECTS)
    rows = []
    try:
        if "html" in subjects or "deltaui" in subjects:
            rows += _measure(args, hc, dist, scenarios, profile, unit, port, state)
        if "native" in subjects:
            rows += _measure_native(args, scenarios, state)
    finally:
        shutil.rmtree(profile, ignore_errors=True)  # after the browser has stopped
    rows = [r for r in rows if r["implementation"] in subjects]
    _runs += 1
    args._parity_state = state
    return _metrics(rows, scenarios)


def _measure(args, hc, dist, scenarios, profile, unit, port, state):
    with hc.serve(dist) as page_port, VirtualDisplay(args.width, args.height, args.hz, scale=args.dpr) as display:
        def launcher():
            cgroup = display.launch(chromium_command(args, profile, port), unit)
            state["meter"] = Meter(cgroup)
            opts.meter = state["meter"]
            for _ in range(100):
                try:
                    version = hc.http_json(f"http://127.0.0.1:{port}/json/version")
                    tabs = hc.http_json(f"http://127.0.0.1:{port}/json")
                    ws = next(t["webSocketDebuggerUrl"] for t in tabs if t["type"] == "page")
                    break
                except (OSError, ValueError, StopIteration):
                    time.sleep(0.2)
            else:
                raise RuntimeError("could not reach Chromium")
            guard = Guard(display, state["meter"], unit)
            guard.start()
            state["guard"] = guard
            return ws, version["Browser"]

        class Opts:  # what html_compare's runner expects
            pass

        opts = Opts()
        opts.__dict__.update(
            scenario=scenarios, seconds=args.seconds or 6, warmup=args.warmup, repeat=1, order_offset=_runs, gpu=args.gpu,
            refresh=min(args.hz, PRESENT_HZ), prime_sections=False, android=False, real_window=True, launcher=launcher,
            idle_seconds=args.idle_seconds, width=args.width, height=args.height, dpr=args.dpr,
            url_extra=("&cache=on" if args.cache else "") + ("" if getattr(args, "layer", False) else "&layers=off")
            + os.environ.get("HC_URL_EXTRA", ""))
        try:
            with hc.browser(opts, page_port) as (ws, version):
                state["browser"] = version
                state["display"] = display.info()
                rows = asyncio.run(hc.run(ws, f"http://localhost:{page_port}", opts))
        finally:
            guard = state.get("guard")
            if guard:
                guard.stop.set()
                if guard.violation:
                    raise SystemExit(f"aborted: a window opened outside the virtual output: {guard.violation}")
    return rows


def _native_binary(args):
    binary = ROOT / args.binary
    if args.build or not binary.is_file():
        print("building the native comparison pages (cargo, release, html-bench)...")
        subprocess.run(["cargo", "build", "--release", "-p", "gallery", "--features", "html-bench"],
                       cwd=ROOT, check=True)
    return binary


def _wait_marker(log, text, timeout, pids):
    """Waits for a line starting with `text` in the benchmark's log; returns its painted-frame count."""
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            for line in log.read_text().splitlines():
                if line.startswith(text):
                    return int(line.rsplit("frames=", 1)[1])
        except OSError:
            pass
        if not pids():
            raise RuntimeError(f"the native page ended before '{text}'")
        time.sleep(0.02)
    raise RuntimeError(f"timeout waiting for '{text}'")


def _measure_native(args, scenarios, state):
    binary = _native_binary(args)
    rows = []
    seconds = args.seconds or 6
    for scenario in scenarios:
        with tempfile.TemporaryDirectory(prefix="parity-native-") as tmp, \
                VirtualDisplay(args.width, args.height, args.hz, scale=args.dpr) as display:
            log = Path(tmp) / "log"
            unit = f"perf-parity-native-{os.getpid()}"
            stats = os.environ.get("DELTAUI_PARITY_STATS")  # the gallery's frame statistics go here
            cgroup = display.launch([binary], unit, stderr=stats, env={**({"DELTAUI_FRAME_STATS": 1} if stats else {}),
                **dict(kv.split("=", 1) for kv in os.environ.get("DELTAUI_PARITY_ENV", "").split(",") if "=" in kv),
                "DELTAUI_COMPARE": scenario, "DELTAUI_COMPARE_CACHE": int(args.cache), "DELTAUI_SCROLL_LAYER": int(getattr(args, "layer", False)), "DELTAUI_COMPARE_LOG": log, "DELTAUI_APP_ID": CLASS + "-native",
                "DELTAUI_COMPARE_WARMUP": args.warmup, "DELTAUI_COMPARE_SECONDS": seconds,
                "DELTAUI_COMPARE_IDLE": args.idle_seconds})
            meter = Meter(cgroup)
            guard = Guard(display, meter, unit)
            guard.start()
            try:
                f0 = _wait_marker(log, "begin scroll", args.warmup + 60, meter.pids)
                meter.start()
                f1 = _wait_marker(log, "end scroll", seconds + 30, meter.pids)
                resources = meter.stop().result()
                row = {"scenario": scenario, "implementation": "native", "raf_hz": (f1 - f0) / resources["seconds"],
                       "raf_p95_ms": None, "late_percent": None, "resources": resources, "idle_resources": None}
                if args.idle_seconds:
                    g0 = _wait_marker(log, "begin idle", 30, meter.pids)
                    meter.start()
                    g1 = _wait_marker(log, "end idle", args.idle_seconds + 30, meter.pids)
                    idle = meter.stop().result()
                    idle["raf_hz"] = (g1 - g0) / idle["seconds"]
                    row["idle_resources"] = idle
                rows.append(row)
                state["display"] = display.info()
                print(f"{scenario:16} native   {row['raf_hz']:5.1f} frames/s", flush=True)
            except RuntimeError:
                if guard.violation:
                    raise SystemExit(f"aborted: a window opened outside the virtual output: {guard.violation}")
                raise
            finally:
                guard.stop.set()
    return rows


def _mean_gpu(resource):
    """(gpu ms, watts) of the GPU that did the work."""
    gpu = resource["gpu_ms"]
    if not gpu or max(gpu.values()) <= 0:
        return 0.0, 0.0
    pdev = max(gpu, key=gpu.get)
    return gpu[pdev], resource["gpu_watts"].get(pdev, 0.0)


def _metrics(rows, scenarios):
    metrics = Metrics()
    for scenario in scenarios:
        med = {}
        for impl in SUBJECTS:
            mine = [r for r in rows if r["scenario"] == scenario and r["implementation"] == impl]
            if not mine:
                continue

            def m(f):
                return statistics.median(f(r) for r in mine)

            prefix = f"parity/{scenario}/{impl}"
            sec = lambda r: r["resources"]["seconds"]
            frames = lambda r: max(r["raf_hz"] * sec(r), 1)
            med[impl] = {
                "cpu-ms-per-s": m(lambda r: r["resources"]["cpu_ms"] / sec(r)),
                "cpu-ms-per-frame": m(lambda r: r["resources"]["cpu_ms"] / frames(r)),
                "gpu-ms-per-s": m(lambda r: _mean_gpu(r["resources"])[0] / sec(r)),
                "gpu-ms-per-frame": m(lambda r: _mean_gpu(r["resources"])[0] / frames(r)),
                "gpu-watts": m(lambda r: _mean_gpu(r["resources"])[1]),
                "memory": m(lambda r: r["resources"]["memory_mean"] / 1048576),
                "raf-hz": m(lambda r: r["raf_hz"]),
                **({"frame-p95": m(lambda r: r["raf_p95_ms"]), "late": m(lambda r: r["late_percent"])}
                   if mine[0]["raf_p95_ms"] is not None else {}),
            }
            units = {"cpu-ms-per-s": "ms", "cpu-ms-per-frame": "ms", "gpu-ms-per-s": "ms", "gpu-ms-per-frame": "ms",
                     "gpu-watts": "W", "memory": "MB", "raf-hz": "fps", "frame-p95": "ms", "late": "%"}
            for name, value in med[impl].items():
                metrics.add(f"{prefix}/{name}", value, units[name], gate=name not in ("raf-hz", "late", "gpu-watts"))
            # Where the CPU time goes (informational; the cgroup total above is the number that counts).
            sec_of = lambda r: r["resources"]["seconds"]
            for kind in sorted({k for r in mine for k in r["resources"].get("cpu_by_type_ms", {})}):
                metrics.add(f"{prefix}/cpu-by-process/{kind}",
                            m(lambda r: r["resources"].get("cpu_by_type_ms", {}).get(kind, 0) / sec_of(r)), "ms", gate=False)
            for name in sorted({k for r in mine for k in r["resources"].get("cpu_top_threads_ms", {})}):
                metrics.add(f"{prefix}/cpu-by-thread/{name}",
                            m(lambda r: r["resources"].get("cpu_top_threads_ms", {}).get(name, 0) / sec_of(r)), "ms", gate=False)
            idle = [r["idle_resources"] for r in mine if r.get("idle_resources")]
            if idle:
                metrics.add(f"{prefix}/idle-cpu-ms-per-s",
                            statistics.median(i["cpu_ms"] / i["seconds"] for i in idle), "ms")
                metrics.add(f"{prefix}/idle-gpu-ms-per-s",
                            statistics.median(_mean_gpu(i)[0] / i["seconds"] for i in idle), "ms")
                metrics.add(f"{prefix}/idle-raf-hz", statistics.median(i["raf_hz"] for i in idle), "fps", gate=False)
        for impl in ("deltaui", "native"):
            if "html" in med and impl in med:
                for name in ("cpu-ms-per-s", "gpu-ms-per-s", "memory"):
                    if med["html"][name] > 0:
                        metrics.add(f"parity/{scenario}/ratio-{impl}/{name}", med[impl][name] / med["html"][name], "x")
    return metrics


def config(args):
    state = getattr(args, "_parity_state", {})
    return {"device": "virtual-output", "display": state.get("display"), "browser": state.get("browser"),
            "dpr": args.dpr, "gpu": args.gpu, "seconds": args.seconds or 6, "warmup": args.warmup,
            "idle_seconds": args.idle_seconds, "cache": args.cache, "layer": getattr(args, "layer", False), "subjects": args.subject or list(SUBJECTS), "scenarios": args.scenario or list(SCENARIOS)}
