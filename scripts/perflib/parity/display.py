"""A virtual Hyprland output of a fixed size and refresh rate, so a run is the same on every machine.

The output is a headless monitor: the GPU really renders and presents into it, nothing is shown.
It sits far to the left of every real monitor so the cursor cannot reach it, and it has its own
workspace, so nothing a benchmark opens lands on the user's screen. Everything is removed again
on exit, and the real monitors are never touched.

A process is started by Hyprland with `hl.exec_cmd`, inside its own systemd scope, so the window
rule (workspace, fullscreen) and the resource accounting both apply from the first instant.
After the start every window of the run is checked: one that is not on the virtual output ends the
run at once.
"""
import json, os, re, shlex, subprocess, time
from pathlib import Path

CLASS = "perf-bench"  # the app id / window class every benchmark window must carry


def _signature():
    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        return os.environ["HYPRLAND_INSTANCE_SIGNATURE"]
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")) / "hypr"
    found = sorted(runtime.glob("*"), key=lambda p: p.stat().st_mtime) if runtime.is_dir() else []
    if not found:
        raise SystemExit("no Hyprland instance found: the parity benchmarks need Hyprland (virtual output)")
    return found[-1].name


def hyprctl(*args, check=True):
    env = dict(os.environ, HYPRLAND_INSTANCE_SIGNATURE=_signature())
    done = subprocess.run(["hyprctl", *args], env=env, capture_output=True, text=True, timeout=20)
    if check and done.returncode:
        raise RuntimeError(f"hyprctl {' '.join(args)}: {done.stdout}{done.stderr}")
    return done.stdout


def lua(code):
    """Runs Lua in Hyprland (0.56+ configures through Lua, `hyprctl keyword/dispatch` do nothing)."""
    out = hyprctl("repl", code).strip()
    if out.startswith("error") or "Traceback" in out:
        raise RuntimeError(f"hyprland lua: {out}")
    return out


def _clients():
    return json.loads(hyprctl("clients", "-j") or "[]")


def _monitors():
    return json.loads(hyprctl("monitors", "-j") or "[]")


class VirtualDisplay:
    def __init__(self, width=3840, height=2160, hz=120, scale=1, name="perf-bench"):
        self.width, self.height, self.hz, self.scale, self.name = width, height, hz, scale, name
        self.workspace = None
        self.units = []

    def __enter__(self):
        if any(m["name"] == self.name for m in _monitors()):
            raise SystemExit(f"the output {self.name} exists already (a run that did not clean up?): "
                             f"`hyprctl output remove {self.name}`")
        hyprctl("output", "create", "headless", self.name)
        try:
            # Far left of everything: the pointer can never move onto it.
            lua(f'hl.monitor({{output="{self.name}", mode="{self.width}x{self.height}@{self.hz}", '
                f'position="-30000x0", scale={self.scale}}}) return "ok"')
            mon = self._wait_monitor()
            self.workspace = mon["activeWorkspace"]["id"]
            lua(f'hl.window_rule({{name="{CLASS}", match={{class="^{CLASS}"}}, '
                f'workspace="{self.workspace} silent", fullscreen=true}}) return "ok"')
        except BaseException:
            self.__exit__(None, None, None)
            raise
        return self

    def __exit__(self, *exc):
        for unit in self.units:
            subprocess.run(["systemctl", "--user", "stop", unit], capture_output=True)
        try:
            lua(f'hl.window_rule({{name="{CLASS}", match={{class="^{CLASS}"}}, enable=false}}) return "ok"')
        except Exception:
            pass
        hyprctl("output", "remove", self.name, check=False)

    def _wait_monitor(self):
        for _ in range(50):
            for m in _monitors():
                if m["name"] == self.name and m["width"] == self.width and m["height"] == self.height:
                    return m
            time.sleep(0.1)
        raise RuntimeError(f"the virtual output did not come up at {self.width}x{self.height}")

    def info(self):
        m = next(m for m in _monitors() if m["name"] == self.name)
        return {"width": m["width"], "height": m["height"], "refresh": round(m["refreshRate"], 2),
                "scale": m["scale"], "compositor": hyprctl("version").splitlines()[0].strip()}

    # -- processes --------------------------------------------------------------------------

    def launch(self, argv, unit, env=None, stderr=None):
        """Starts `argv` in the systemd scope `unit` on the virtual workspace; returns the cgroup path."""
        assert re.fullmatch(r"[A-Za-z0-9_.-]+", unit), unit
        exports = "".join(f"{k}={shlex.quote(str(v))} " for k, v in (env or {}).items())
        cmd = (f"systemd-run --user --scope --quiet --unit={unit} --collect "
               f"env {exports}{' '.join(shlex.quote(str(a)) for a in argv)}"
               + (f" 2>>{shlex.quote(str(stderr))}" if stderr else ""))
        lua(f'hl.exec_cmd([==[sh -c {shlex.quote(cmd)}]==], {{workspace="{self.workspace} silent", '
            f'fullscreen=true}}) return "ok"')
        self.units.append(f"{unit}.scope")
        return self.cgroup(unit)

    def cgroup(self, unit, wait=10):
        deadline = time.time() + wait
        while time.time() < deadline:
            out = subprocess.run(["systemctl", "--user", "show", f"{unit}.scope", "-p", "ControlGroup", "--value"],
                                 capture_output=True, text=True).stdout.strip()
            if out and (Path("/sys/fs/cgroup") / out.lstrip("/")).is_dir():
                return Path("/sys/fs/cgroup") / out.lstrip("/")
            time.sleep(0.1)
        raise RuntimeError(f"{unit}: the process did not start")

    def stray_windows(self, pids):
        """Windows of `pids` that are not on the virtual output."""
        mon = next(m for m in _monitors() if m["name"] == self.name)
        return [c for c in _clients() if c["pid"] in pids and c["monitor"] != mon["id"]]

    def windows(self, pids):
        return [c for c in _clients() if c["pid"] in pids]
