# Xonar DX auxiliary power indication

The November diagnostic captured the CMI8788 general-purpose input register at offset 0xA4 on an ASUS Xonar DX. Bit 0 was asserted and a 30-second poll at approximately 10 ms intervals reported no transition. This is a sampled digital indication. Supply voltage and the cause of the reported audio failure were unresolved.

The [Python reader](xonar_dx_power_check.py) and the [C reader](xonar_dx_power_monitor.c) preserve the original implementations. Three separately linked C files had identical bytes. Both tools contain the PCI address of the historical test card. The STX application uses its own device discovery.

Run `python3 -m unittest test_offline` here to test the Python reader on simulated register values. The test also checks that an invalid PCI resource is rejected before opening a device. On x86 Linux the archived C source compiles with `cc -std=c11 -Wall -Wextra -Werror xonar_dx_power_monitor.c -o /tmp/xonar-dx-monitor`. Its `--help` option and argument checks run offline.
