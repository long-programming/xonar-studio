#!/usr/bin/env python3
"""Read Xonar DX auxiliary FDD-power presence from CMI8788 GPI0.

Read-only status check. Does not measure voltage or prove audio playback.
"""
import os
import sys
import time

PCI = '/sys/bus/pci/devices/0000:02:04.0/resource'
GPI_OFFSET = 0xA4
IORESOURCE_IO = 0x100


def main():
    seconds = float(sys.argv[1]) if len(sys.argv) > 1 else 30.0
    poll_ms = float(sys.argv[2]) if len(sys.argv) > 2 else 10.0
    if seconds <= 0 or poll_ms < 1:
        raise ValueError('seconds must be > 0 and polling interval >= 1 ms')
    with open(PCI, encoding='ascii') as f:
        base, end, flags = (int(x, 16) for x in f.readline().split()[:3])
    port = base + GPI_OFFSET
    if not flags & IORESOURCE_IO or base == 0 or port > end:
        raise RuntimeError('Unexpected PCI I/O resource')
    try:
        fd = os.open('/dev/port', os.O_RDONLY)
    except OSError as e:
        raise RuntimeError('Cannot open /dev/port; use sudo; kernel may block raw I/O') from e
    try:
        start = time.monotonic()
        previous = None
        absent = transitions = samples = 0
        print(f'Xonar DX FDD-power sensor: PCI I/O port 0x{port:x}')
        print('Reading GPI0 (1=present, 0=absent); Ctrl-C to stop')
        while time.monotonic() - start < seconds:
            raw = os.pread(fd, 1, port)[0]
            present = bool(raw & 1)
            samples += 1
            absent += not present
            if previous is None or present != previous:
                if previous is not None:
                    transitions += 1
                print(f'{time.monotonic()-start:7.3f}s  '
                      f'{"PRESENT" if present else "ABSENT"} (raw=0x{raw:02x})', flush=True)
            previous = present
            time.sleep(poll_ms / 1000)
        print(f'Samples={samples}, absent={absent}, transitions={transitions}')
        print('Presence is only a digital indication, not voltage-quality verification.')
    finally:
        os.close(fd)


if __name__ == '__main__':
    try:
        main()
    except KeyboardInterrupt:
        print('\nStopped')
    except (OSError, ValueError, RuntimeError) as e:
        sys.exit(f'Error: {e}')
