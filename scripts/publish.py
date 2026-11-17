#!/usr/bin/env python3
"""Publishes deltaui's crates and the crates of its forks to crates.io, in dependency order
(FORK-08; see docs/forks.md).

    scripts/publish.py            what would be published: each crate whose version isn't on
                                  crates.io yet, and what stands in the way
    scripts/publish.py --publish  publish those, in order (cargo verifies and builds each one)
    scripts/publish.py --publish deltaui_winit   only the named crates (still in order)

The forks are looked for next to this repository in `deltaui-forks/` (set `DELTAUI_FORKS` for
another place). A crate is only published from its fork's publish branch with no uncommitted
changes in its directory, and only when the version deltaui asks for is the one in the fork,
so a fork change is never published without deltaui using it.
"""

import json
import os
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FORKS = Path(os.environ.get("DELTAUI_FORKS", ROOT.parent / "deltaui-forks"))

# (crate, repository, directory of the crate in it, branch to publish from). The order is the
# order of publishing: every crate after the ones it depends on. `None` is this workspace.
CRATES = [
    ("deltaui_vello_common", "vello-0.4", "vello_common", "publish-0.4"),
    ("deltaui_glifo", "vello-0.4", "glifo", "publish-0.4"),
    ("deltaui_vello_cpu", "vello-0.4", "vello_cpu", "publish-0.4"),
    ("deltaui_vello_gpu", "vello-0.4", "vello_gpu", "publish-0.4"),
    ("deltaui_winit", "winit", ".", "publish"),
    ("deltaui_accesskit_winit", "accesskit-0.25", "adapters/winit", "publish-0.25"),
    ("deltaui_reactive", None, "crates/reactive", None),
    ("deltaui_macros", None, "crates/macros", None),
    ("deltaui", None, "crates/deltaui", None),
]


def run(*args, cwd=None, check=True):
    return subprocess.run(args, cwd=cwd, check=check, capture_output=True, text=True)


def repo_dir(repo):
    return ROOT if repo is None else FORKS / repo


def package(repo, path):
    """The crate's manifest data (version and dependencies) as cargo sees it."""
    manifest = repo_dir(repo) / path / "Cargo.toml"
    meta = json.loads(
        run("cargo", "metadata", "--no-deps", "--format-version", "1",
            "--manifest-path", str(manifest)).stdout
    )
    for p in meta["packages"]:
        if Path(p["manifest_path"]) == manifest.resolve():
            return p
    sys.exit(f"{manifest}: no package")


def published(name):
    """The versions of `name` on crates.io, from the sparse index."""
    n = name.lower()
    prefix = {1: "1", 2: "2", 3: f"3/{n[0]}"}.get(len(n), f"{n[:2]}/{n[2:4]}")
    req = urllib.request.Request(
        f"https://index.crates.io/{prefix}/{n}", headers={"User-Agent": "deltaui-publish-script"}
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            return {json.loads(line)["vers"] for line in r.read().decode().splitlines() if line}
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return set()
        raise


def problems(repo, path, branch):
    """What keeps a crate from being published from its checkout."""
    found = []
    d = repo_dir(repo)
    if branch is not None:
        current = run("git", "branch", "--show-current", cwd=d).stdout.strip()
        if current != branch:
            found.append(f"{d.name} is on {current!r}, not {branch!r}")
    # The root manifest too: versions and dependencies are often inherited from the workspace.
    dirty = run("git", "status", "--porcelain", "--", path, "Cargo.toml", cwd=d).stdout.rstrip()
    if dirty:
        files = ", ".join(line[3:] for line in dirty.splitlines())
        found.append(f"uncommitted changes in {d.name}: {files}")
    return found


def main():
    args = sys.argv[1:]
    publish = "--publish" in args
    only = {a for a in args if not a.startswith("--")}
    unknown = only - {c[0] for c in CRATES}
    if unknown:
        sys.exit(f"unknown crates: {', '.join(sorted(unknown))}")

    deltaui = package(None, "crates/deltaui")
    # By package name, also where deltaui renames it (`vello_cpu = { package = "deltaui_vello_cpu" }`).
    wanted = {d["name"]: d["req"] for d in deltaui["dependencies"]}

    plan, blocked = [], False
    for name, repo, path, branch in CRATES:
        version = package(repo, path)["version"]
        on_crates_io = version in published(name)
        notes = []
        if not on_crates_io:
            notes = problems(repo, path, branch)
            req = wanted.get(name)
            # `^0.4.0` or `0.4`: the parts given must be the fork's.
            given = req.lstrip("^=~ ").split(".") if req else []
            if repo is not None and req is not None and version.split(".")[: len(given)] != given:
                notes.append(f"deltaui asks for {req}: raise it in Cargo.toml")
        selected = not only or name in only
        state = "published" if on_crates_io else ("blocked" if notes else "to publish")
        if not selected and not on_crates_io:
            state += " (not selected)"
        print(f"{name:<26} {version:<10} {state}")
        for n in notes:
            print(f"{'':<37}- {n}")
        if not on_crates_io and selected:
            plan.append((name, repo, path))
            blocked |= bool(notes)

    if not plan:
        print("\nnothing to publish")
        return
    if blocked:
        sys.exit("\nnot publishing: fix what is listed above first")
    if not publish:
        print("\nrun with --publish to publish " + ", ".join(p[0] for p in plan))
        return
    for name, repo, path in plan:
        print(f"\npublishing {name} …", flush=True)
        # Waits until the index has the version, so the next crate finds it.
        subprocess.run(["cargo", "publish", "-p", name], cwd=repo_dir(repo) / path, check=True)
    print("\ndone; tag the release and push the publish branches")


if __name__ == "__main__":
    main()
