"""The common result format, git/host metadata, repeated runs and storage.

A result file (`perf/results/<target>-<time>[-<label>].json`):

    {"schema": 1, "target": "desktop", "label": "", "time": "...", "git": {...}, "host": {...},
     "config": {...},
     "metrics": [{"name": "lists/fps", "value": 238.0, "unit": "fps", "better": "higher",
                  "samples": [...]}]}

Metric names are `<group>/<what>` and stay stable between runs: that is what `compare` matches.
"""
import datetime, json, os, platform, statistics, subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESULTS = ROOT / "perf" / "results"
BASELINES = ROOT / "perf" / "baselines"

# Units where a bigger number is better; everything else (ms, bytes, MB, %, counts) is "lower is better".
HIGHER_IS_BETTER = {"fps"}


class Metrics:
    """What one run of a backend measured."""

    def __init__(self):
        self.items = {}

    def add(self, name, value, unit, better=None, gate=True):
        better = better or ("higher" if unit in HIGHER_IS_BETTER else "lower")
        base, n = name, 2
        while name in self.items:  # equal names inside one run stay apart
            name, n = f"{base}#{n}", n + 1
        self.items[name] = {"name": name, "value": float(value), "unit": unit, "better": better}
        if not gate:  # recorded and shown, but never a regression (single outliers)
            self.items[name]["gate"] = False


def merge_runs(runs):
    """Several runs of the same backend -> one list of metrics holding the median and all samples."""
    names = []
    for run in runs:
        names += [n for n in run.items if n not in names]
    merged = []
    for name in names:
        found = [r.items[name] for r in runs if name in r.items]
        values = [m["value"] for m in found]
        entry = dict(found[0], value=statistics.median(values))
        if len(values) > 1:
            entry["samples"] = values
        merged.append(entry)
    return merged


def sh(*cmd, cwd=ROOT):
    try:
        return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=30).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def cpu_busy(seconds=1.0):
    """System-wide CPU use in percent over `seconds` (Linux; None elsewhere). Other programs
    (a game, a build) are the biggest source of noise, and this makes them visible."""
    import time

    def read():
        try:
            f = [int(v) for v in open("/proc/stat").readline().split()[1:]]
        except OSError:
            return None
        return f[3] + f[4], sum(f)  # idle + iowait, total
    a = read()
    if a is None:
        return None
    time.sleep(seconds)
    b = read()
    return round(100 * (1 - (b[0] - a[0]) / max(b[1] - a[1], 1)), 1)


def git_info():
    return {"commit": sh("git", "rev-parse", "--short", "HEAD"),
            "branch": sh("git", "rev-parse", "--abbrev-ref", "HEAD"),
            "dirty": bool(sh("git", "status", "--porcelain", "--untracked-files=no"))}


def host_info():
    cpu = ""
    try:
        cpu = next(l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name"))
    except (OSError, StopIteration):
        pass
    return {"os": platform.platform(), "cpu": cpu, "cores": os.cpu_count()}


def build(target, metrics, config, label="", extra=None):
    now = datetime.datetime.now().astimezone()
    data = {"schema": 1, "target": target, "label": label, "time": now.isoformat(timespec="seconds"),
            "git": git_info(), "host": host_info(), "config": config, "metrics": metrics}
    data.update(extra or {})
    return data


def save(data):
    RESULTS.mkdir(parents=True, exist_ok=True)
    when = datetime.datetime.fromisoformat(data["time"])
    name = (f"{data['target']}-{when.strftime('%Y%m%d-%H%M%S')}"
            + (f"-{data['label']}" if data["label"] else "") + ".json")
    path = RESULTS / name
    path.write_text(json.dumps(data, indent=1) + "\n")
    return path


def load(ref, target=None):
    """A path, `baseline` (for `target`) or `latest` (the newest result of `target`)."""
    if ref == "baseline":
        path = BASELINES / f"{target}.json"
    elif ref == "latest":
        found = sorted(RESULTS.glob(f"{target}-*.json"))
        if not found:
            raise SystemExit(f"no results for {target} in {RESULTS}")
        path = found[-1]
    else:
        path = Path(ref)
        if not path.exists() and (RESULTS / path.name).exists():
            path = RESULTS / path.name
    if not path.exists():
        raise SystemExit(f"{path} does not exist")
    return path, json.loads(path.read_text())
