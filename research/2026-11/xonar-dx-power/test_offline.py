"""Replay the archived read-only diagnostic without touching a PCI device."""
import contextlib
import io
import unittest
from unittest.mock import mock_open, patch

import xonar_dx_power_check as monitor


class PowerIndicationTests(unittest.TestCase):
    def test_samples_and_transitions(self):
        # Three virtual one-second intervals, sampled on GPI0.
        clock = [0, 0, 0, 1, 1, 2, 2, 3]
        output = io.StringIO()
        with patch("builtins.open", mock_open(read_data="e000 e0ff 100")), \
             patch.object(monitor.sys, "argv", ["monitor", "3", "1"]), \
             patch.object(monitor.os, "open", return_value=5) as device, \
             patch.object(monitor.os, "pread", side_effect=[b"\x03", b"\x02", b"\x01"]) as sample, \
             patch.object(monitor.os, "close") as close, \
             patch.object(monitor.time, "monotonic", side_effect=clock), \
             patch.object(monitor.time, "sleep"), contextlib.redirect_stdout(output):
            monitor.main()
        device.assert_called_once_with("/dev/port", monitor.os.O_RDONLY)
        self.assertEqual(sample.call_count, 3)
        for call in sample.call_args_list:
            self.assertEqual(call.args, (5, 1, 0xe0a4))
        close.assert_called_once_with(5)
        self.assertIn("Samples=3, absent=1, transitions=2", output.getvalue())

    def test_invalid_bar(self):
        with patch("builtins.open", mock_open(read_data="e000 e020 100")), \
             patch.object(monitor.sys, "argv", ["monitor"]), \
             patch.object(monitor.os, "open") as device:
            with self.assertRaisesRegex(RuntimeError, "Unexpected PCI I/O resource"):
                monitor.main()
        device.assert_not_called()
