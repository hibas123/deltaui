"""Parity target: what DeltaUI costs compared with the same page in HTML, on a fixed virtual display.

    scripts/perf.py run parity --build            # 4K at DPR 2, HTML and DeltaUI (Wasm) in Chromium
    scripts/perf.py run parity --scenario forms --repeat 3

See docs/performance.md ("Parity with HTML").
"""
from .target import config, run  # noqa: F401
