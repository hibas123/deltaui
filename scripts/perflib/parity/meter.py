"""What a run costs: CPU time, GPU time, memory and GPU power of everything in one cgroup.

The CPU time comes from the cgroup (`cpu.stat` counts exited children too, so a short-lived
helper process is not lost), the peak memory from `memory.peak`. The GPU time comes from the
kernel's per-client DRM statistics (`/proc/<pid>/fdinfo`, `drm-engine-*` in nanoseconds). Those
disappear with their process, so a sampler remembers the last value of every (process, client)
and the total is their sum. A process that is started and ends between two samples is missed;
the browser's GPU process lives for the whole run, which is what matters here.
"""
import os, threading, time
from pathlib import Path

ENGINES = ("drm-engine-gfx", "drm-engine-compute")  # what rendering uses; video decode etc. is separate
SAMPLE_HZ = 5


def _read(path):
    try:
        return Path(path).read_text()
    except OSError:
        return ""


def gpu_cards():
    """pdev -> (drm card directory) for every amdgpu card, to find the power sensor of a card."""
    cards = {}
    for card in sorted(Path("/sys/class/drm").glob("card[0-9]")):
        dev = card / "device"
        try:
            pdev = dev.resolve().name
        except OSError:
            continue
        cards[pdev] = dev
    return cards


def gpu_power_watts(device):
    """Average power of one GPU (amdgpu hwmon), or None."""
    for hwmon in (device / "hwmon").glob("hwmon*"):
        for name in ("power1_average", "power1_input"):
            text = _read(hwmon / name).strip()
            if text.isdigit():
                return int(text) / 1e6
    return None


CLOCK_TICKS = os.sysconf("SC_CLK_TCK")


def process_type(pid):
    """What a Chromium process is (`renderer`, `gpu-process`, `utility`, ...); `browser` for the main one."""
    # Chromium rewrites its argv in place (one string with spaces), so split on both.
    args = _read(f"/proc/{pid}/cmdline").replace("\0", " ").split()
    for a in args:
        if a.startswith("--type="):
            return a[7:]
    return "browser" if any("chrom" in a for a in args[:1]) else "app"


def thread_ticks(pid):
    """{(tid, comm): utime+stime in clock ticks} of the threads of one process."""
    found = {}
    try:
        tids = os.listdir(f"/proc/{pid}/task")
    except OSError:
        return found
    for tid in tids:
        text = _read(f"/proc/{pid}/task/{tid}/stat")
        if not text:
            continue
        # "pid (comm) state ..." : comm may hold spaces and brackets, so split at the last ")"
        head, _, rest = text.rpartition(")")
        fields = rest.split()
        found[(int(tid), head.partition("(")[2])] = int(fields[11]) + int(fields[12])
    return found


def fdinfo_clients(pid):
    """{(pdev, client-id): gpu_ns} of one process, from every DRM file it has open."""
    found = {}
    fddir = Path(f"/proc/{pid}/fdinfo")
    try:
        names = [p.name for p in fddir.iterdir()]
    except OSError:
        return found
    for name in names:
        text = _read(fddir / name)
        if "drm-client-id" not in text:
            continue
        fields = dict(line.split(":", 1) for line in text.splitlines() if ":" in line)
        pdev = fields.get("drm-pdev", "?").strip()
        client = fields.get("drm-client-id", "?").strip()
        ns = 0
        for engine in ENGINES:
            value = fields.get(engine, "").strip().split(" ")[0]
            ns += int(value) if value.isdigit() else 0
        key = (pdev, client)
        found[key] = max(found.get(key, 0), ns)  # the same client through several fds counts once
    return found


class Meter:
    """Samples one cgroup while the benchmark runs. `with Meter(cgroup) as m: ...` then `m.result()`."""

    def __init__(self, cgroup, watch_power=True):
        self.cgroup = Path(cgroup)
        self.watch_power = watch_power
        self.gpu = {}  # (pid, pdev, client) -> last gpu ns
        self.gpu_base = {}
        self.power = {}  # pdev -> [watts]
        self.mem_samples = []
        self.threads = {}  # (pid, tid) -> (process type, comm, ticks), the last seen
        self.thread_base = {}
        self._stop = threading.Event()
        self._thread = None

    def _cpu_usec(self):
        for line in _read(self.cgroup / "cpu.stat").splitlines():
            if line.startswith("usage_usec"):
                return int(line.split()[1])
        return 0

    def pids(self):
        return [int(p) for p in _read(self.cgroup / "cgroup.procs").split()]

    def _sample(self):
        cards = gpu_cards()
        for pid in self.pids():
            for (pdev, client), ns in fdinfo_clients(pid).items():
                key = (pid, pdev, client)
                self.gpu_base.setdefault(key, ns)
                self.gpu[key] = ns
        for pdev in {k[1] for k in self.gpu}:
            watts = gpu_power_watts(cards[pdev]) if pdev in cards and self.watch_power else None
            if watts is not None:
                self.power.setdefault(pdev, []).append(watts)
        for pid in self.pids():
            kind = process_type(pid)
            for (tid, comm), ticks in thread_ticks(pid).items():
                self.threads[(pid, tid)] = (kind, comm, ticks)
        mem = _read(self.cgroup / "memory.current").strip()
        if mem.isdigit():
            self.mem_samples.append(int(mem))

    def _loop(self):
        while not self._stop.wait(1 / SAMPLE_HZ):
            self._sample()

    def start(self):
        """Begins the measured window: everything before it (start-up, warm-up) is subtracted."""
        self.t0 = time.monotonic()
        self.cpu0 = self._cpu_usec()
        self._sample()
        self.gpu_base = dict(self.gpu)
        self.thread_base = {k: v[2] for k, v in self.threads.items()}
        self.power.clear()
        self.mem_samples.clear()
        self._stop.clear()
        self._thread = threading.Thread(target=self._loop, daemon=True)
        self._thread.start()
        return self

    def stop(self):
        self._stop.set()
        if self._thread:
            self._thread.join()
        self._sample()
        self.t1 = time.monotonic()
        self.cpu1 = self._cpu_usec()
        return self

    def result(self):
        """Totals for the window, per GPU: gpu_ms is the busy time of that GPU's rendering engines."""
        seconds = self.t1 - self.t0
        gpu = {}
        for key, ns in self.gpu.items():
            gpu[key[1]] = gpu.get(key[1], 0) + (ns - self.gpu_base.get(key, 0))
        by_type, by_thread = {}, {}
        for key, (kind, comm, ticks) in self.threads.items():
            ms = (ticks - self.thread_base.get(key, 0)) * 1000 / CLOCK_TICKS
            by_type[kind] = by_type.get(kind, 0) + ms
            name = f"{kind}/{comm}"
            by_thread[name] = by_thread.get(name, 0) + ms
        top = dict(sorted(by_thread.items(), key=lambda kv: -kv[1])[:8])
        peak = _read(self.cgroup / "memory.peak").strip()
        power = {p: sum(v) / len(v) for p, v in self.power.items() if v}
        return {
            "seconds": seconds,
            "cpu_ms": (self.cpu1 - self.cpu0) / 1000,
            "gpu_ms": {pdev: ns / 1e6 for pdev, ns in gpu.items()},
            "gpu_watts": power,
            "memory_peak": int(peak) if peak.isdigit() else (max(self.mem_samples) if self.mem_samples else 0),
            "cpu_by_type_ms": by_type,
            "cpu_top_threads_ms": top,
            "memory_mean": sum(self.mem_samples) / len(self.mem_samples) if self.mem_samples else 0,
        }
