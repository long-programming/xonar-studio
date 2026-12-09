# ASUS Xonar Essence STX anti-pop: binary/source comparison

Audit date: **27 November 2026**. The original Windows driver and two UNi Xonar installers were supplied by the user. Examination was static; the Windows binaries were **not executed**. The proposed Linux patch is written independently, not copied from the proprietary driver.

## Verified kernel-driver identity

| Distribution | `cmudaxp64.sys` version | SHA-256 |
| --- | --- | --- |
| ASUS official Windows 10 x64 | 8.1.8.1823 | `29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44` |
| UNi Xonar 1.80a r3 | 8.1.8.1823 | `29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44` |
| UNi Xonar 1.81a r2 | 10.0.8.1825 | `4f6fe36df207268a074cfece9b7e9d480f87175fa439f8c7b769fd9d796455d0` |

**UNi 1823 and ASUS 1823 are byte-identical** after decoding the Inno Setup x86 CALL/JMP preprocessing, not merely equal-version packages. A repackaged control-panel application could still have different behavior; binary equality proves only kernel-driver identity.

## Hardware-specific constants

Both Windows generations contain `GpioAntipop`, `AntiPopDelayInterval`, `SpkAntiPopDelayInterval`, `RecSilenceForAntipop`, `RecAntiPopDelayInterval`, and `SpeakerChangeMute` identifiers. In the original STX `SUBSYS_835C1043` initialization path, the examined driver versions assign:

| Field | ASUS/UNi 1823 | UNi 1825 |
| --- | ---: | ---: |
| `GpioAntipop` mask | `0x0001` | `0x0001` |
| General anti-pop delay | 800 ms | 800 ms |
| Speaker anti-pop delay | 300 ms | 300 ms |
| Recording anti-pop delay | 600 ms | 600 ms |

These are **default configuration values**, not proof that the corresponding timers execute on every route change. Registry overrides can affect the effective runtime values.

## New: `SpeakerChangeMute` guards analog output gating

For ASUS/UNi **1823**:

- At virtual address `0x329203`, the driver prepares to read a parameter into `[rdi+0x820]`; the associated UTF-16 string at `0x210fc8` is `SpeakerChangeMute` (string file offset `0x1fe9c8`).
- At `0x366c4` a route-update function checks `[rcx+0x820]` against zero.
- If enabled, at `0x366cc`–`0x366d9` it performs a masked write to CMI8788 GPIO DATA `0xA6`, replacing the bits in the configured anti-pop mask `[rcx+0x7c0]` with zero.
- Subsequently, at `0x36777`–`0x36791`, it performs a GPIO route-selection write with speaker/headphone bits (`0x80`, or `0x82` on related hardware).

For UNi **1825**, the corresponding structure is readily visible:

- At `0x1401b548f`, test `[rcx+0x820]` against zero.
- At `0x1401b5498`–`0x1401b54aa`, if enabled, clear the configured anti-pop GPIO mask via register `0xA6`.
- At `0x1401b5540`–`0x1401b555b`, change the selected output GPIOs.

**Supported inference:** Both Windows drivers implement a *conditional* GPIO output-disable-before-route-write path. This is more specific than mere anti-pop string presence, but **not yet proof** that `SpeakerChangeMute` is enabled on the user's Windows STX default configuration, or of the exact timer/callback sequence restoring analog output after the change. Do not infer that 1825 improves switching simply because it is newer.

## Linux upstream contrast

`xonar_pcm179x.c` in the ALSA `snd_virtuoso` module defines:

- `GPIO_ST_OUTPUT_ENABLE = 0x0001`
- `GPIO_ST_HP_REAR = 0x0002`
- `GPIO_ST_HP = 0x0080`

`st_output_switch_put()` directly writes the routing GPIOs, updates the headphone-state variable and DAC volume, and returns. It contains no explicit analog-output gate or delay. `xonar_lib.c` provides existing `xonar_disable_output()` and `xonar_enable_output()` helpers. The latter sleeps 800 ms in STX **initialization**, not in route switching.

The opt-in patch calls the existing output-disable helper before changing the route and restores the enable GPIO only when it was on originally. It leaves original-STX rear↔front headphone switching undelayed, preserves unrelated GPIO data, and bounds both test delays.

Relevant open-source code:
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_pcm179x.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_lib.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/Makefile
- Historic experimental anti-pop patch: https://gist.github.com/kevinlekiller/f533f4d1f7318a7cf81a

## Validation completed / outstanding

- Exact ASUS↔UNi 1823 byte comparison: **PASS**.
- UNi 1825 driver extracted/decoded and disassembled: **PASS**.
- Windows conditional `SpeakerChangeMute` GPIO-clear path identified in both generations: **PASS**.
- Windows timer/callback/speaker routing full call graph: **INCOMPLETE**.
- Patch construction from upstream verified source fragments: **PASS**.
- `patch --dry-run`, apply and fixture comparison: **PASS**, synthetic fixture only.
- Userspace mock covering 76 transitions and invariants: **PASS**.
- Build against user's actual Ubuntu kernel: **NOT RUN**.
- Real STX sound/pop test: **NOT RUN**.
- Upstream submission: **NOT STARTED**.
