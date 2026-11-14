#!/usr/bin/env python3
"""Checks that the Java methods your Rust code calls exist in the compiled classes.

A call through `deltaui::android::calls` fails when it runs if the method is missing or has other
parameter types. This script catches the missing ones earlier: it collects the method names from
`activity().call*("name", ..)` and `class("pkg.Cls").call*("name", ..)` in the Rust sources and
compares them with `javap` output of the compiled classes.

    check_jni.py <rust src dir> <classes dir> [<activity class>]

Run it in CI after the Gradle build (classes: android/app/build/intermediates/javac/*/classes).
"""
import pathlib
import re
import subprocess
import sys


def called(src):
    activity, classes = set(), {}
    for f in pathlib.Path(src).rglob("*.rs"):
        text = f.read_text()
        for m in re.finditer(r'activity\(\)\s*\.call\w*(?:::<[^>]*>)?\(\s*"(\w+)"', text):
            activity.add(m.group(1))
        for m in re.finditer(r'class\("([\w.]+)"\)\s*\.call\w*(?:::<[^>]*>)?\(\s*"(\w+)"', text):
            classes.setdefault(m.group(1), set()).add(m.group(2))
    return activity, classes


def methods(classes_dir, cls):
    out = subprocess.run(
        ["javap", "-cp", classes_dir, "-p", cls], capture_output=True, text=True
    )
    return set(re.findall(r"(\w+)\(", out.stdout)) if out.returncode == 0 else None


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    src, classes_dir = sys.argv[1:3]
    activity_class = sys.argv[3] if len(sys.argv) > 3 else None
    activity, classes = called(src)
    missing = []
    if activity and activity_class:
        have = methods(classes_dir, activity_class) or set()
        missing += [f"{activity_class}.{m}" for m in sorted(activity - have)]
    for cls, names in classes.items():
        have = methods(classes_dir, cls)
        if have is None:
            missing.append(f"{cls} (class not found)")
            continue
        missing += [f"{cls}.{m}" for m in sorted(names - have)]
    for m in missing:
        print("missing:", m)
    sys.exit(1 if missing else 0)


main()
