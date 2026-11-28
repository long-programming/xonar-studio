#!/usr/bin/python3
"""PipeWire registry and Device change notifications inside the virtual STX test."""

from pathlib import Path
import sys
import time

graph = Path("/mnt/graph.json")
if "-m" in sys.argv:
    stamp = None
    while True:
        current = graph.stat().st_mtime_ns
        if current != stamp:
            print(
                '[\n  {"id": 42, "type": "PipeWire:Interface:Device", "info": {}}\n]',
                flush=True,
            )
            stamp = current
        time.sleep(0.025)
else:
    print(graph.read_text())
