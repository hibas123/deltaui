"""Compares two results metric by metric and flags regressions."""

# A change counts only beyond the relative threshold AND the absolute floor of its unit
# (a 40% change of 0.02 ms is noise).
FLOOR = {"ms": 0.05, "fps": 2.0, "MB": 2.0, "bytes": 2048, "%": 1.0}


def best(m):
    """The least disturbed sample: timings only get slower through interference (other load,
    clocks, thermals), so the best of several runs is the stablest number to compare."""
    samples = m.get("samples") or [m["value"]]
    return min(samples) if m["better"] == "lower" else max(samples)


def compare(old, new, threshold=0.10, only=None):
    """Returns (rows, regressions): rows are (name, unit, old, new, change, verdict)."""
    a = {m["name"]: m for m in old["metrics"]}
    rows, bad = [], 0
    for m in new["metrics"]:
        if only and only not in m["name"]:
            continue
        o = a.get(m["name"])
        if o is None:
            rows.append((m["name"], m["unit"], None, best(m), None, "new"))
            continue
        old_v, new_v = best(o), best(m)
        delta = new_v - old_v
        change = delta / old_v if old_v else (0.0 if not delta else float("inf"))
        worse = delta > 0 if m["better"] == "lower" else delta < 0
        significant = m.get("gate", True) and abs(change) > threshold and abs(delta) > FLOOR.get(m["unit"], 0.0)
        verdict = "ok"
        if significant:
            verdict = "WORSE" if worse else "better"
            bad += worse
        rows.append((m["name"], m["unit"], old_v, new_v, change, verdict))
    gone = [n for n in a if n not in {m["name"] for m in new["metrics"]} and (not only or only in n)]
    for n in gone:
        rows.append((n, a[n]["unit"], best(a[n]), None, None, "gone"))
    return rows, bad


def fmt(v):
    return "-" if v is None else (f"{v:.0f}" if abs(v) >= 1000 else f"{v:.3f}")


def table(rows, show_all=False):
    # "gone" is only listed with --all: a run of some pages leaves the others out on purpose.
    shown = [r for r in rows if show_all or r[5] not in ("ok", "gone")]
    width = max([len(r[0]) for r in shown] + [10])
    lines = [f"{'metric':{width}} {'unit':>5} {'old':>10} {'new':>10} {'change':>8}  verdict"]
    for name, unit, old, new, change, verdict in shown:
        pct = "" if change is None else f"{change * 100:+.1f}%"
        lines.append(f"{name:{width}} {unit:>5} {fmt(old):>10} {fmt(new):>10} {pct:>8}  {verdict}")
    return "\n".join(lines)
