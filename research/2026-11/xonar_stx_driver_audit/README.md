# Xonar Essence STX — Windows vs Linux anti-pop investigation

**Research state (2026-11-27):** Linux upstream `st_output_switch_put()` changes its GPIO output route followed by `update_pcm1796_volume()`; it does not gate the STX's analog output or wait for relay settling in this function. The 2016 anti-pop patch adds GPIO 0 gating and long waits, but has not been validated on the user's Kubuntu 26.04 kernel. Windows driver binaries have **not yet been obtained/decompiled**, so their specific sequences are **unknown**.

## Sources

- Official ASUS Win10 driver 8.1.8.1823, 18.19 MB: https://www.asus.com/us/supportonly/xonar_essence_stx/helpdesk_download/
- UNi Xonar 1.80a r3 / 1823: https://uni.maxedtech.com/download/uni-xonar-1823-v1-80a-r3/ (primary currently gives HTTP 404; follow its Mirror 1)
- UNi Xonar 1.81a r2 / 1825: https://uni.maxedtech.com/download/uni-xonar-w10-1825-v1-81a-r2/
- Linux upstream: https://raw.githubusercontent.com/torvalds/linux/master/sound/pci/oxygen/xonar_pcm179x.c
- Register offsets: https://raw.githubusercontent.com/torvalds/linux/master/sound/pci/oxygen/oxygen_regs.h
- Historical 2016 patch: https://gist.github.com/kevinlekiller/f533f4d1f7318a7cf81a

## Kubuntu 26.04 procedure (offline binary analysis)

```bash
sudo apt install 7zip binutils python3
# If 7zip is unavailable, try: sudo apt install p7zip-full
cd xonar_stx_driver_audit
./fetch.sh
# Download both remaining binaries manually via the URLs printed by fetch.sh:
# drivers/STX_8_1_8_1823_Win10.zip
# drivers/UNi-Xonar-1823-v1.80a-r3.exe
# drivers/UNi-Xonar-W10-1825-v1.81a-r2.exe
uname -r
# For exact source, obtain xonar_pcm179x.c from your running Ubuntu kernel source.
# Do not mistake mainline/master for the exact Kubuntu-patched running source.
python3 audit_drivers.py \
   --asus drivers/STX_8_1_8_1823_Win10.zip \
   --uni180 drivers/UNi-Xonar-1823-v1.80a-r3.exe \
   --uni181 drivers/UNi-Xonar-W10-1825-v1.81a-r2.exe \
   --output comparison_results
# Optional enhanced PE import parsing:
# uv run --with pefile audit_drivers.py [same arguments]
```

Report files `comparison_results/comparison_report.md` and `driver_manifest.json` identify embedded `.sys` versions and SHA-256 hashes. There may be multiple architectures; compare x64 to x64, not x64 to x86. `7z` is used only to **extract** Windows installers, never to execute them. An extractor cannot always unpack proprietary installer formats; if no `.sys` files appear, use another unpacking tool / manually unpack the driver package on Windows without installing.

## Ghidra: precisely what to establish

1. Import matching x64 `.sys` files found by the script; choose x86-64 PE analysis, then compare the **ASUS 1823 vs UNi 180a 1823** driver file hashes. Byte-identical code settles that comparison. If dissimilar, use Ghidra's Function ID / Version Tracking to match corresponding routines.
2. Locate the CMI8788 PCI I/O read/write helpers (often through inlined port instructions or port I/O wrapper imports), and identify stores to the `OXYGEN_GPIO_DATA` register. The relevant GPIO **bit masks** for the STX are `0x0001` (output enable), `0x0002` (rear versus front headphones), `0x0080` (speaker/headphone route). `OXYGEN_GPIO_DATA` is PCI I/O register offset `0xA6`; `OXYGEN_GPIO_CONTROL` is `0xA8`. A literal mask alone is not evidence that code controls this register: trace the I/O base and offset.
3. Find the Windows control handler translating the **three** output selections to these GPIO masks, especially the path selecting rear RCA speakers (`GPIO_ST_HP=0`) and headphones (`GPIO_ST_HP=1`). Track I2C writes to the PCM1792A DAC near the GPIO write.
4. Check the **temporal order**: analog output enable bit cleared; delay/stall; route bit(s) changed; DAC volume/mute updated; delay/stall; output bit set. Trace calls through their wrappers; do not infer sequence from the presence of delay-related imports alone.
5. Repeat the same analysis for **UNi 1.81a / C-Media 1825**. The independent 1825 binary matters even if 1823 is identical between ASUS and UNi.
6. Document whether Windows output switching actually pops using real hardware (with speakers low). A driver's source sequence alone does not prove subjective silence.

## Safety and open questions

- Do not run foreign Windows executables or drivers. Static analysis only.
- Do not change the Linux kernel module based on this comparison alone. The historical 2016 patch did not undergo a modern kernel API/stability review. In particular, its `gpio &= GPIO_ST_OUTPUT_ENABLE` expression obscures the intended change-detection return value.
- Switching in KDE persists separate output volumes, but digital mute did not eliminate the amplified speaker pop. This supports an analog transient hypothesis, not definitive proof of its electrical source.
- For a candidate Linux patch: preserve all non-routing GPIO bits, avoid toggling when the requested route is unchanged, keep `chip->mutex` across state transitions, test both transitions (speaker→rear HP, rear HP→speaker, speaker→front HP, front HP→speaker) and **do not** leave outputs disabled on an error. Start with powered speakers at minimum gain.
