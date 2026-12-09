# Essence STX: register-level comparison target

Evidence: upstream Linux `sound/pci/oxygen/xonar_pcm179x.c` and `oxygen_regs.h` inspected 2026-11-27. This is a **static source inspection**, not a measurement on the installed Kubuntu kernel or a Windows disassembly.

## CMI8788 relevant registers (offsets relative to controller PCI I/O BAR)

| Register | Offset | Meaning |
|---|---:|---|
| `OXYGEN_GPIO_DATA` | `0xA6` | 16-bit GPIO state used for STX output switching |
| `OXYGEN_GPIO_CONTROL` | `0xA8` | GPIO direction: output-enable etc. |
| `OXYGEN_2WIRE_BUS_STATUS` | `0x94` | Serial bus control for PCM1792A |
| `OXYGEN_PLAY_ROUTING` | `0xC0` | Playback routing/muting (different from analog relay GPIO) |

## STX-specific GPIO DATA mask map

| Mask | Meaning |
|---|---|
| `0x0001` | Analog output enable (set = enabled) |
| `0x0002` | Headphone rear/front select (set = rear) |
| `0x0080` | Speakers versus headphones (set = headphones) |

The driver encodes these three routes:

| Route | GPIO bit 7 (`0x80`) | GPIO bit 1 (`0x02`) |
|---|---:|---:|
| Rear RCA speakers | 0 | 0 |
| Rear headphone | 1 | 1 |
| Front-panel headphone | 1 | 0 |

In upstream `st_output_switch_put`, selection happens by writing the new GPIO DATA value **directly**, then updating `data->hp_active`, then updating the DAC volume. It has no intervening analog-output gate or wait.

In `xonar_stx_init`, the driver sets `data->generic.anti_pop_delay = 800` (milliseconds), but this routine is **initialization**; the value is not used inside `st_output_switch_put`.

## What Windows binaries must prove

To conclude that the Windows driver has an anti-pop sequence, reverse engineering must locate the *specific code path that handles STX's three-way analog-output switch* and show an ordered sequence such as:

1. Write `0x0001` cleared to `OXYGEN_GPIO_DATA` (offset `0xA6`, leaving all other GPIO bits intact).
2. Wait (possibly a timer or work-queue operation rather than a blocking sleep).
3. Write new route GPIO bit combination (`0x0080` and `0x0002`) to `0xA6` and update the PCM1792A via I2C if required.
4. Wait for the relay / output stage.
5. Write GPIO enable bit `0x0001` set to `0xA6`.

**Absence** of a recognizable delay API in imports is not conclusive: timing may be implemented by timer callbacks, IRP completions, or hardware sequencing. Similarly, a present `KeDelayExecutionThread` import alone proves nothing about this route.

## Independent field evidence

The 2014 Ubuntu report states that Windows muted the output for almost a second during analog switching while Ubuntu performed an immediate switch; this is a user's observation, not recovered Windows code. See https://www.mail-archive.com/search?f=1&l=kernel-packages%40lists.launchpad.net&o=newest&q=date%3A20141012 .

A 2016 experimental Linux patch added gating of GPIO0 and 800 ms waits before and after changing route; it was reported to reduce the pop. That patch should be treated as a research artifact, not installed unchanged.
