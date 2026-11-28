"""Exercise the rendered verifier's startup when its accessibility bus is unavailable."""
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest


VERIFIER = Path(__file__).resolve().parents[1] / "scripts/verify-panel.py"


class PanelAccessibilityTest(unittest.TestCase):
    def test_unreachable_socket_skips_before_launch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            endpoint = root / "a11y"
            marker = root / "launched"
            panel = root / "panel"
            panel.write_text('#!/bin/sh\ntouch "$LAUNCH_MARKER"\n')
            panel.chmod(0o755)
            env = {**os.environ, "AT_SPI_BUS_ADDRESS": f"unix:path={endpoint}",
                   "DBUS_SESSION_BUS_ADDRESS": f"unix:path={root / 'session'}",
                   "LAUNCH_MARKER": str(marker)}
            for case in ("missing", "stale"):
                with self.subTest(case=case):
                    if case == "stale":
                        with socket.socket(socket.AF_UNIX) as sock:
                            sock.bind(str(endpoint))
                    result = subprocess.run([sys.executable, VERIFIER, panel], env=env,
                                            capture_output=True, text=True, timeout=10)
                    self.assertEqual(result.returncode, 77, result.stderr)
                    self.assertIn("AT-SPI accessibility bus unavailable", result.stderr)
                    self.assertNotIn("Traceback", result.stderr)
                    self.assertFalse(marker.exists())


if __name__ == "__main__":
    unittest.main()
