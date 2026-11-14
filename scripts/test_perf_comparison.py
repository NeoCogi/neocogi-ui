"""The performance gate must reject either cost regression independently of improvements."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("profile_vulkan", Path(__file__).resolve().parents[1] / "tools/perf/profile_vulkan.py")
profile = importlib.util.module_from_spec(spec)
spec.loader.exec_module(profile)


class PerformanceThreshold(unittest.TestCase):
    """Exact boundaries, opposite-direction metrics and multiple candidates are retained."""

    def compare(self, fps, cpu):
        """Use one fixed reference to distinguish throughput loss from CPU cost growth."""
        return profile.check_regression({
            "before": {"median_fps": 1000, "median_full_process_cpu_ms_per_frame": 1},
            "after": {"median_fps": fps, "median_full_process_cpu_ms_per_frame": cpu},
        }, "before", 2)

    def test_exact_two_percent_is_admitted(self):
        """The inclusive boundary must not fail from percentage conversion rounding."""
        self.assertTrue(self.compare(980, 1.02)["passed"])

    def test_improvement_cannot_hide_another_regression(self):
        """Lower CPU cost does not excuse slower presentation, nor the reverse."""
        for fps, cpu in [(979, 0.5), (2000, 1.021), (979, 1.021)]:
            with self.subTest(fps=fps, cpu=cpu):
                self.assertFalse(self.compare(fps, cpu)["passed"])
        self.assertTrue(self.compare(2000, 0.5)["passed"])

    def test_each_candidate_is_gated_against_the_named_baseline(self):
        """A passing build cannot hide a second failing build in an aggregate median."""
        summaries = {label: {"median_fps": fps, "median_full_process_cpu_ms_per_frame": cpu}
                     for label, fps, cpu in [("before", 1000, 1), ("fast", 2000, 0.5), ("slow", 900, 1)]}
        result = profile.check_regression(summaries, "before", 2)
        self.assertFalse(result["passed"])
        self.assertEqual(set(result["comparisons"]), {"fast", "slow"})
        self.assertTrue(result["comparisons"]["fast"]["passed"])
        self.assertFalse(result["comparisons"]["slow"]["passed"])


if __name__ == "__main__":
    unittest.main()
