#!/usr/bin/env python3
"""Drives the web build in headless Chromium (no window) over the DevTools protocol.

    trunk build --release --cargo-profile web --dist /tmp/web-dist   (in crates/gallery)
    python3 -m http.server 8123 --directory /tmp/web-dist &
    scripts/web-check.py [--gpu webgpu|webgl|off] [--page overlays] [--click X,Y ...] [--zoom 2] [--shot out.png]

Loads `?gpu=<mode>#<page>`, performs the clicks (viewport pixels, 1280x800), waits, prints every
console message (warnings and errors flagged) and saves a screenshot.
"""
import argparse, asyncio, base64, json, subprocess, sys, tempfile, time, urllib.request

import websockets

async def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", default="http://127.0.0.1:8123/")
    ap.add_argument("--gpu", default="webgpu")
    ap.add_argument("--extra", default="", help="more query parameters, e.g. deltaui-bench")
    ap.add_argument("--page", default="overlays")
    ap.add_argument("--click", action="append", default=[], help="X,Y in viewport pixels")
    ap.add_argument("--wait", type=float, default=1.5, help="seconds after each step")
    ap.add_argument("--shot", default="")
    ap.add_argument("--resize", default="", help="WxH viewport override applied after the clicks")
    ap.add_argument("--zoom", type=float, default=0,
                    help="emulates the browser's page zoom (2 = 200%%) after the clicks: the viewport "
                         "shrinks in CSS pixels and the device pixel ratio grows by that factor; applied before the clicks")
    ap.add_argument("--init-script", default="", help="JavaScript that runs before the page's own scripts")
    ap.add_argument("--eval", default="", help="JavaScript to evaluate before the screenshot")
    ap.add_argument("--fail-on-errors", action="store_true",
                    help="exit with 1 on console errors, exceptions or failed loads (CI)")
    ap.add_argument("--expect", action="append", default=[],
                    help="text a console message must contain, else exit with 1 (CI)")
    args = ap.parse_args()
    failed = False

    profile = tempfile.mkdtemp(prefix="deltaui-web-")
    proc = subprocess.Popen(
        ["chromium", "--headless=new", "--no-sandbox", "--disable-dev-shm-usage", "--enable-gpu",
         "--ignore-gpu-blocklist", "--use-angle=vulkan", "--enable-features=Vulkan,WebGPU",
         "--enable-unsafe-webgpu", "--window-size=1280,800", f"--user-data-dir={profile}",
         "--remote-debugging-port=9333", "about:blank"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        ws_url = None
        for _ in range(50):
            try:
                tabs = json.load(urllib.request.urlopen("http://127.0.0.1:9333/json"))
                ws_url = next(t["webSocketDebuggerUrl"] for t in tabs if t["type"] == "page")
                break
            except Exception:
                await asyncio.sleep(0.2)
        if not ws_url:
            sys.exit("could not reach the browser")
        async with websockets.connect(ws_url, max_size=64 * 1024 * 1024) as ws:
            next_id = 0
            messages = []

            async def call(method, **params):
                nonlocal next_id
                next_id += 1
                await ws.send(json.dumps({"id": next_id, "method": method, "params": params}))
                while True:
                    reply = json.loads(await ws.recv())
                    if reply.get("id") == next_id:
                        return reply.get("result", {})
                    collect(reply)

            def collect(event):
                if event.get("method") == "Runtime.consoleAPICalled":
                    p = event["params"]
                    text = " ".join(str(a.get("value", a.get("description", ""))) for a in p["args"])
                    messages.append((p["type"], text))
                elif event.get("method") == "Log.entryAdded":
                    entry = event["params"]["entry"]
                    messages.append((f"browser {entry['level']}", entry["text"]))
                elif event.get("method") == "Runtime.exceptionThrown":
                    messages.append(("exception", json.dumps(event["params"]["exceptionDetails"])[:300]))

            async def pump(seconds):
                end = time.time() + seconds
                while time.time() < end:
                    try:
                        collect(json.loads(await asyncio.wait_for(ws.recv(), 0.2)))
                    except asyncio.TimeoutError:
                        pass

            await call("Runtime.enable")
            await call("Log.enable")
            await call("Page.enable")
            if args.init_script:
                await call("Page.addScriptToEvaluateOnNewDocument", source=args.init_script)
            await call("Page.navigate", url=f"{args.url}?gpu={args.gpu}{'&' + args.extra if args.extra else ''}#{args.page}")
            await pump(args.wait * 3)
            if args.zoom:
                await call("Emulation.setDeviceMetricsOverride", width=round(1280 / args.zoom),
                           height=round(800 / args.zoom), deviceScaleFactor=args.zoom, mobile=False)
                await pump(args.wait)
            for xy in args.click:
                x, y = (float(v) for v in xy.split(","))
                for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
                    await call("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="left", clickCount=1)
                await pump(args.wait)
            if args.resize:
                w, h = (int(v) for v in args.resize.split("x"))
                await call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=1, mobile=False)
                await pump(args.wait)
            if args.eval:
                got = await call("Runtime.evaluate", expression=args.eval, returnByValue=True, awaitPromise=True)
                print("[eval]", json.dumps(got.get("result", {}).get("value")))
            if args.shot:
                await pump(args.wait)
                shot = await call("Page.captureScreenshot", format="png")
                open(args.shot, "wb").write(base64.b64decode(shot["data"]))
        for kind, text in messages:
            if "integrity" in text:
                continue
            print(f"[{kind}] {text[:240]}")
        if args.fail_on_errors:
            # A 404 is the favicon the page doesn't have (the browser asks for one anyway); a missing
            # script or wasm file shows as the app not starting, which `--expect` catches.
            errors = [(k, t) for k, t in messages
                      if k in ("error", "exception", "browser error") and "404" not in t]
            for kind, text in errors:
                print(f"FAIL: {kind}: {text[:240]}")
            failed |= bool(errors)
        for want in args.expect:
            if not any(want in t for _, t in messages):
                print(f"FAIL: no console message contains {want!r}")
                failed = True
    finally:
        # Wait for it to be gone: the next run uses the same debugging port and would otherwise
        # reach this browser while it shuts down.
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    if failed:
        sys.exit(1)

asyncio.run(main())
