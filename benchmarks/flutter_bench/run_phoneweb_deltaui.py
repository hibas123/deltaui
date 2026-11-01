"""deltaui's benchmark page in Chrome on a connected Android phone (adb reverse + DevTools), measured
the way run_web.py measures the Flutter page. Needs `scripts/perf.py run web --build` first (the dist).

    ./run_phoneweb_deltaui.py [--live on|off] [--repeat 3] [--save results/deltaui-phoneweb-on.json]
"""
import os, asyncio, functools, http.server, json, re, statistics, subprocess, sys, threading, time, urllib.request
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../scripts'))
from perflib.web import LINE, RAF, percentile
import websockets
import argparse
ap = argparse.ArgumentParser(); ap.add_argument('--live', choices=['on','off'], default='on'); ap.add_argument('--repeat', type=int, default=3); ap.add_argument('--gpu', default='webgl'); ap.add_argument('--save')
args = ap.parse_args(); gpu = args.gpu; pages = ['bench'] * args.repeat; PORT = 8765
import os
dist = os.environ.get('DIST', os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../target/perf-web-dist'))
class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store"); super().end_headers()
h = functools.partial(H, directory=dist); h.log_message = lambda *a, **k: None
srv = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), h); threading.Thread(target=srv.serve_forever, daemon=True).start()
sh = lambda *a: subprocess.run(["adb", *a], capture_output=True, text=True).stdout
sh("reverse", f"tcp:{PORT}", f"tcp:{PORT}"); sh("forward", "tcp:9333", "localabstract:chrome_devtools_remote")
async def run(page):
    url = f"http://localhost:{PORT}/?gpu={gpu}&deltaui-bench{'&live' if args.live == 'on' else ''}#{page}"
    sh("shell", "am", "force-stop", "com.android.chrome"); time.sleep(1)
    sh("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", url.replace("&", "\\&"), "com.android.chrome"); time.sleep(4)
    tabs = json.load(urllib.request.urlopen("http://127.0.0.1:9333/json"))
    t = next(t for t in tabs if t["type"] == "page" and "localhost" in t["url"])
    async with websockets.connect(t["webSocketDebuggerUrl"], max_size=1 << 28) as ws:
        n = 0; lines = []
        def collect(e):
            if e.get("method") == "Runtime.consoleAPICalled":
                txt = " ".join(str(a.get("value", a.get("description", ""))) for a in e["params"]["args"])
                if "deltaui bench:" in txt: lines.append(txt)
                elif e["params"]["type"] in ("error", "warning"): print("  [console]", txt[:200])
        async def call(m, **p):
            nonlocal n; n += 1
            await ws.send(json.dumps({"id": n, "method": m, "params": p}))
            while True:
                r = json.loads(await ws.recv())
                if r.get("id") == n: return r.get("result", {})
                collect(r)
        async def pump(d):
            end = time.time() + d
            while time.time() < end:
                try: collect(json.loads(await asyncio.wait_for(ws.recv(), 0.1)))
                except asyncio.TimeoutError: pass
        await call("Runtime.enable"); await call("Performance.enable")
        info = await call("Runtime.evaluate", expression="JSON.stringify({ua:navigator.userAgent,gpu:!!navigator.gpu,dpr:devicePixelRatio,w:innerWidth,h:innerHeight,hz:0})", returnByValue=True)
        await call("Runtime.evaluate", expression=RAF)
        await pump(6); lines.clear()
        m0 = {x["name"]: x["value"] for x in (await call("Performance.getMetrics"))["metrics"]}
        await call("Runtime.evaluate", expression="window.__perf.t=[];window.__perf.on=true")
        await pump(8)
        m1 = {x["name"]: x["value"] for x in (await call("Performance.getMetrics"))["metrics"]}
        st = (await call("Runtime.evaluate", expression="window.__perf.on=false;window.__perf.t", returnByValue=True))["result"]["value"]
        return json.loads(info["result"]["value"]), st, lines, m1["TaskDuration"] - m0["TaskDuration"]
first = True
results = []
for page in pages:
    info, st, lines, task = asyncio.run(run(page))
    if first: print(info); first = False
    if len(st) < 10: print(page, "no frames", lines[-1:]); continue
    d = sorted(b - a for a, b in zip(st, st[1:])); span = (st[-1] - st[0]) / 1000
    parsed = [m for m in (LINE.search(l) for l in lines) if m][1:]
    ex = ""
    if parsed: ex = " paint %.2f (scene %.2f + render %.2f) gpu-frame %s" % tuple([statistics.mean(float(m.group(i)) for m in parsed) for i in (2, 3, 4)] + [parsed[-1].group(5)])
    results.append({"fps": (len(st)-1)/span, "frame-p50": percentile(d,.5), "frame-p95": percentile(d,.95), "main-thread-per-frame": task*1000/len(st)})
    print(f"{page:8} {(len(st)-1)/span:6.1f} fps  p50 {percentile(d,.5):5.1f} p95 {percentile(d,.95):5.1f} ms  main-thread {task*1000/len(st):5.2f} ms/frame{ex}")

if results:
    med = {k: statistics.median(r[k] for r in results) for k in results[0]}
    print("median: " + ", ".join(f"{k} {v:.2f}" for k, v in med.items()))
    if args.save:
        import json
        os.makedirs(os.path.dirname(os.path.abspath(args.save)), exist_ok=True)
        json.dump({"target": "deltaui-phoneweb", "runs": results, "median": med}, open(args.save, "w"), indent=1)
