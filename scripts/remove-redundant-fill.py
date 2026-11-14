#!/usr/bin/env python3
"""Removes `fill_width` calls that the container default made redundant, in an app that uses deltaui.

    scripts/remove-redundant-fill.py PROJECT_DIR [--dry-run] [--no-run] [report.tsv ...]

Runs the project's tests (`cargo test --workspace --no-fail-fast`) with `DELTAUI_FILL_REPORT`
set: deltaui's `testing` feature then records, for every `fill_width` call that was laid out,
whether the column's default width already applied. A call is removed only when it was seen
redundant and never needed in any test, so what no test renders stays as it is. Check the result
with the app's tests and screenshots (`DELTAUI_SHOT_DIR=<dir>` saves the last frame of every
harness as PNG: run once before and once after, and compare).

  --dry-run   only list what would be removed
  --no-run    don't run the tests; use the report files given as arguments
"""
import re, sys, os, collections, subprocess, tempfile

args = [a for a in sys.argv[1:] if not a.startswith('--')]
dry = '--dry-run' in sys.argv
if not args:
    sys.exit(__doc__)
root = args[0]
reports = args[1:]
if '--no-run' not in sys.argv:
    report = tempfile.NamedTemporaryFile(suffix='.tsv', delete=False).name
    env = dict(os.environ, DELTAUI_FILL_REPORT=report)
    subprocess.run(['cargo', 'test', '--workspace', '--no-fail-fast'], cwd=root, env=env, check=False)
    reports = [report]
if not reports:
    sys.exit('no report: run without --no-run, or pass report files')
sys.argv = [sys.argv[0], root] + reports
seen = collections.defaultdict(set)
for f in sys.argv[2:]:
    for line in open(f):
        loc, kind = line.rstrip('\n').split('\t')
        path, ln, col = loc.rsplit(':', 2)
        seen[(path, int(ln), int(col))].add(kind)
safe = {k for k, v in seen.items() if v == {'redundant'}}
files = collections.defaultdict(list)
removed = 0; skipped = 0
for (path, ln, col) in safe:
    if path.startswith('/'): continue
    files[path].append((ln, col))
for path, locs in files.items():
    full = os.path.join(root, path)
    if not os.path.exists(full): continue
    lines = open(full).read().split('\n')
    for ln, col in sorted(locs, reverse=True):
        l = lines[ln-1]
        if l[col-1:col-1+10] != 'fill_width':
            skipped += 1; print('skip (no token)', path, ln, col, l.strip()[:60]); continue
        end = col-1+10
        if l[end:end+2] == '()':
            # method call: remove ".fill_width()" and the dot before it (maybe on the previous line)
            if col-2 >= 0 and l[col-2] == '.':
                lines[ln-1] = l[:col-2] + l[end+2:]
            elif l[:col-1].strip() == '' and ln >= 2:
                # ".fill_width()" starts the line? then dot is at col-2 handled; else a leading chain
                lines[ln-1] = l[:col-1] + l[end+2:]
            else:
                skipped += 1; print('skip (shape)', path, ln, col, l.strip()[:60]); continue
        else:
            # bare ident in a style block
            rest = l[end:]
            m = re.match(r'\s*,\s*', rest)
            if m:
                lines[ln-1] = l[:col-1] + rest[m.end():]
            else:
                # last item: remove a preceding comma
                before = l[:col-1]
                before2 = re.sub(r',\s*$', '', before)
                lines[ln-1] = before2 + rest
        removed += 1
    if dry:
        removed += len(locs); print(path, len(locs)); continue
    open(full, 'w').write('\n'.join(lines))
    # cleanups
    s = open(full).read()
    s = re.sub(r'\n\s*\.style\((move )?\|s\| s\)', '', s)
    s = re.sub(r'\.style\((move )?\|s\| s\)', '', s)
    s = re.sub(r'(\n\s*)style \{\s*\},?', '', s)
    s = re.sub(r'style \{\s*\},?\s*', '', s)
    s = re.sub(r',\s*style:\s*\{\s*\}', '', s)
    s = re.sub(r'style:\s*\{\s*\}\s*,\s*', '', s)
    s = re.sub(r'\(style:\s*\{\s*\}\)', '()', s)
    open(full, 'w').write(s)
print('removed', removed, 'skipped', skipped, 'of', len(safe), 'safe locations')
