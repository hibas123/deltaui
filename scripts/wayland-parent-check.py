#!/usr/bin/env python3
"""Exercise portal_parent under virtual KWin 6 with a GTK 4 exporter.

Requires kwin_wayland, qdbus6, dbus-run-session and Python GObject bindings for GTK 4.
Run from the repository root with python3 scripts/wayland-parent-check.py.
"""
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import time

EXAMPLE = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve() / "debug/examples/portal_parent"


def check(directory):
    assert os.environ["XDG_RUNTIME_DIR"] == str(directory)
    import gi
    gi.require_version("Gtk", "4.0")
    gi.require_version("GdkWayland", "4.0")
    from gi.repository import GLib, Gtk, GdkWayland, Gio

    def wait(predicate):
        deadline = time.monotonic() + 8
        while not predicate():
            GLib.MainContext.default().iteration(False)
            if time.monotonic() > deadline:
                raise TimeoutError("timed out waiting for the Wayland test")
            time.sleep(0.01)

    def script(name, code):
        source = directory / (name + ".js")
        source.write_text(code)

        def call(path, method, *args):
            return subprocess.check_output(["qdbus6", "org.kde.KWin", path, method, *args], text=True).strip()

        ident = call("/Scripting", "org.kde.kwin.Scripting.loadScript", str(source), name)
        call("/Scripting/Script" + ident, "org.kde.kwin.Script.run")

    events = []
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    interface = Gio.DBusNodeInfo.new_for_xml("""
        <node><interface name="dev.hibas.ParentTest">
          <method name="Report"><arg type="s" direction="in"/></method>
        </interface></node>
    """)
    def report(conn, sender, path, iface, method, params, invocation):
        events.append(params.unpack()[0])
        invocation.return_value(None)

    bus.register_object("/test", interface.interfaces[0], report)
    parent = Gtk.Window(title="Portal exporter")
    parent.present()
    wait(lambda: parent.get_mapped())
    handles = []
    exported = GdkWayland.WaylandToplevel.export_handle(
        parent.get_surface(), lambda _, handle, *args: handles.append(handle)
    )
    assert exported, "GTK could not export the parent"
    wait(lambda: handles)
    portal = "wayland:" + handles[0]
    # Check KWin's own Window.transientFor, independently of the client's success message.
    script("watch", """
        function send(value) {
            callDBus("BUS_NAME", "/test", "dev.hibas.ParentTest", "Report", value);
        }
        workspace.windowAdded.connect(function(w) {
            if (w.caption !== "DeltaUI portal dialog") return;
            let attached = false;
            function report() {
                if (!attached && w.transientFor && w.transientFor.caption === "Portal exporter") {
                    attached = true;
                    send(w.wantsInput ? "attached" : "not focusable");
                } else if (attached && !w.transientFor) {
                    send("gone");
                }
            }
            w.transientChanged.connect(report);
            report();
        });
    """.replace("BUS_NAME", bus.get_unique_name()))
    env = dict(os.environ, WAYLAND_DEBUG="client")
    for index in (1, 2):
        trace = directory / f"client{index}.log"
        with trace.open("w") as stream, subprocess.Popen(
            [EXAMPLE, portal], env=env, stdout=subprocess.PIPE, stderr=stream, text=True
        ) as child:
            try:
                wait(lambda: child.poll() is not None or "not focusable" in events
                     or events.count("attached") >= index)
                assert "not focusable" not in events, "KWin does not consider the dialog focusable"
                assert child.poll() is None, "dialog exited before KWin saw the parent"
                if index == 2:
                    before = events.count("gone")
                    parent.destroy()
                    wait(lambda: events.count("gone") > before)
                script(f"close{index}", """
                    for (const w of workspace.windowList())
                        if (w.caption === "DeltaUI portal dialog") w.closeWindow();
                """)
                status = child.wait(timeout=5)
                assert status == 0, trace.read_text()
                assert "Parent attached" in child.stdout.read()
            finally:
                if child.poll() is None:
                    child.kill()
        requests = trace.read_text()
        for operation in ("set_parent_of", "destroy"):
            assert len(re.findall(r"zxdg_imported_v2[@#]\d+\." + operation + r"\(", requests)) == 1, requests
        assert "protocol error" not in requests.lower(), requests

    for handle, error in [(portal, "ParentUnavailable"), ("wayland:unknown", "ParentUnavailable"),
                          ("wayland:", "InvalidHandle"), ("x11:deadbeef", "Unsupported")]:
        result = subprocess.run([EXAMPLE, handle], env=env, capture_output=True, text=True, timeout=6, check=True)
        assert f"Cannot attach dialog: {error}" in result.stderr, result.stderr
        assert "protocol error" not in result.stderr.lower(), result.stderr
        assert ".set_parent_of(" not in result.stderr, result.stderr


if __name__ == "__main__":
    if len(sys.argv) == 2:
        check(Path(sys.argv[1]))
        print("DELTAUI_TEST_OK", flush=True)
    else:
        subprocess.run(["cargo", "build", "--locked", "-p", "deltaui", "--example", "portal_parent"], check=True)
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            env = dict(os.environ, XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp, GDK_BACKEND="wayland",
                       DELTAUI_RENDERER="cpu", GTK_A11Y="none")
            env.pop("DISPLAY", None)
            env.pop("WAYLAND_DISPLAY", None)
            log = directory / "kwin.log"
            with log.open("w") as stream:
                result = subprocess.run(["dbus-run-session", "--", "kwin_wayland", "--virtual",
                    "--no-lockscreen", "--socket", "wayland-test", "--exit-with-session",
                    shlex.join([sys.executable, str(Path(__file__).resolve()), tmp])], env=env, stdout=stream,
                    stderr=subprocess.STDOUT, timeout=40)
            if result.returncode or "DELTAUI_TEST_OK" not in log.read_text():
                print(log.read_text(), file=sys.stderr)
                sys.exit(1)
            print("Wayland portal parent checks passed")
