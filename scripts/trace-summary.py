#!/usr/bin/env python3
"""Summarizes a Chromium trace written by `HC_TRACE=<prefix> scripts/perf.py run parity ...`:
the busiest events per process and thread, per second of the traced run.

    scripts/trace-summary.py target/trace.deltaui.inventory.json [--seconds 6] [--top 25] [--thread chromium]
"""
import argparse, collections, json


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("trace")
    ap.add_argument("--seconds", type=float, default=6.0, help="length of the traced run")
    ap.add_argument("--top", type=int, default=25)
    ap.add_argument("--thread", help="only threads whose name contains this")
    ap.add_argument("--process", help="only processes whose name contains this")
    args = ap.parse_args()
    events = json.load(open(args.trace))
    procs, threads = {}, {}
    for e in events:
        if e.get("ph") == "M" and e.get("name") == "process_name":
            procs[e["pid"]] = e["args"]["name"]
        if e.get("ph") == "M" and e.get("name") == "thread_name":
            threads[(e["pid"], e["tid"])] = e["args"]["name"]
    total = collections.Counter()
    by_event = collections.defaultdict(lambda: [0.0, 0])
    for e in events:
        if e.get("ph") != "X" or "dur" not in e:
            continue
        proc = procs.get(e["pid"], str(e["pid"]))
        thread = threads.get((e["pid"], e["tid"]), str(e["tid"]))
        if args.process and args.process not in proc or args.thread and args.thread not in thread:
            continue
        key = (proc, thread, e["name"])
        by_event[key][0] += e["dur"] / 1000.0
        by_event[key][1] += 1
        total[(proc, thread)] += e["dur"] / 1000.0
    print("busy time of the threads (ms/s, sum of top-level and nested events: nested ones count twice)")
    for (proc, thread), ms in total.most_common(12):
        print(f"  {ms / args.seconds:8.1f}  {proc} / {thread}")
    print("\nevents (ms/s, calls/s, µs per call)")
    for (proc, thread, name), (ms, n) in sorted(by_event.items(), key=lambda kv: -kv[1][0])[: args.top]:
        print(f"  {ms / args.seconds:8.2f} {n / args.seconds:8.1f} {1000 * ms / n:8.0f}  {proc} / {thread} / {name}")


main()
