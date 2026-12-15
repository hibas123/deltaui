"""Tests of the parts of the parity target that need no display or GPU:
    python3 -m unittest discover -s scripts -p 'test_parity.py' -t scripts
"""
import tempfile, unittest
from pathlib import Path

from perflib.parity import meter, target


class FdinfoTest(unittest.TestCase):
    def test_a_client_open_through_two_files_counts_once(self):
        with tempfile.TemporaryDirectory() as root:
            fd = Path(root)
            text = "drm-driver:\tamdgpu\ndrm-pdev:\t0000:03:00.0\ndrm-client-id:\t7\ndrm-engine-gfx:\t{} ns\n"
            (fd / "10").write_text(text.format(500))
            (fd / "11").write_text(text.format(900))  # the same client seen again, later
            (fd / "12").write_text("pos:\t0\nflags:\t0100002\n")  # not a DRM file
            (fd / "13").write_text(text.replace("7", "8").format(100) + "drm-engine-compute:\t50 ns\n")
            real = meter.Path
            meter.Path = lambda p: fd if str(p).endswith("fdinfo") else real(p)
            try:
                found = meter.fdinfo_clients(1)
            finally:
                meter.Path = real
            self.assertEqual(found, {("0000:03:00.0", "7"): 900, ("0000:03:00.0", "8"): 150})


class MetricsTest(unittest.TestCase):
    def row(self, impl, cpu):
        res = {"seconds": 5.0, "cpu_ms": cpu, "gpu_ms": {"0000:03:00.0": 50.0}, "gpu_watts": {"0000:03:00.0": 40.0},
               "memory_peak": 0, "memory_mean": 100 * 1048576}
        return {"scenario": "forms", "implementation": impl, "raf_hz": 60.0, "raf_p95_ms": 16.8,
                "late_percent": 0.0, "resources": res, "idle_resources": dict(res, raf_hz=60.0)}

    def test_costs_are_per_second_and_per_frame_with_a_ratio(self):
        metrics = target._metrics([self.row("html", 500), self.row("deltaui", 1500)], ["forms"]).items
        self.assertAlmostEqual(metrics["parity/forms/html/cpu-ms-per-s"]["value"], 100)
        self.assertAlmostEqual(metrics["parity/forms/deltaui/cpu-ms-per-frame"]["value"], 1500 / 300)
        self.assertAlmostEqual(metrics["parity/forms/ratio-deltaui/cpu-ms-per-s"]["value"], 3.0)
        self.assertAlmostEqual(metrics["parity/forms/html/gpu-ms-per-s"]["value"], 10)
        self.assertFalse(metrics["parity/forms/html/gpu-watts"].get("gate", True))


if __name__ == "__main__":
    unittest.main()
