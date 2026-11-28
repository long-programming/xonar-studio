# Hardware settings in the development build

In KDE’s application launcher, choose **Multimedia → Xonar Studio**. For a per-user installation, you can also run `~/.local/bin/xonar-studio`. On the **Live hardware** panel, open **Hardware settings…** beside the Essence STX heading.

Choose a setting and edit its value. **Apply** submits one ALSA mixer element and reads it back. Stereo Aux capture levels can be set independently. Opening the panel, selecting a setting, and staging a reset use read-only observations. The CLI and session D-Bus status interface remain read-only.

The editor identifies the original STX by PCI ID, subsystem, slot, ALSA ID and the current kernel card instance. Both the standard Linux driver and the anti-pop trial expose the same mixer interface. A setting appears when the driver exposes the expected writable type, channel count, options and, for levels, dB mapping. ALSA locks cover the comparison with the observed value, the write and the readback. A busy control, replacement card or conflicting edit requires a fresh reading. The editor never replays a request after interruption.

The STX couples several recording inputs. Enabling Line can disable Mic and Aux. Enabling Mic or Aux can disable Line. The editor checks the three switches together before applying a change and rereads the mixer afterward. A microphone boost can add 20 dB to the capture signal. These settings also affect other applications using the same card. [Linux capture switch implementation](https://github.com/torvalds/linux/blob/v7.0/sound/pci/oxygen/oxygen_mixer.c#L527)

## Headphone gain and KDE output switches

Open **Hardware settings… → Headphone gain…**. Choose a band for **Headphones 1 · Rear jack** or **Headphones 2 · Front-panel jack** and click **Save**. For the active jack, Save also applies the band. You can configure both jacks while the speaker output is selected. **Leave gain unchanged → Save** clears that jack’s preference. Each jack starts with this choice.

The STX has one hardware gain control with four bands. Its Linux initialization value is **< 32 ohms**. Xonar Studio stores your two preferences per card in your user configuration. On a switch in KDE, the running panel or tray recalls the destination jack’s saved band once PipeWire and ALSA agree on the route. KDE continues to manage its per-output volumes. The speaker route uses line output and receives no gain writes.

Opening the app, reconnecting the card or audio service, and changing gain in another mixer on the same route leave the current gain alone. A move to higher gain waits for all observed playback PCMs on the card to close. Switching away, losing the card, or changing its gain externally cancels a pending increase. An unsuccessful write is reported in the gain dialog. **Save** can reapply a preference after review. KDE controls the actual output switch, so a headphone jack can briefly inherit the previous band before recall completes.

## Driver defaults and previous values

Only the selected setting shows a default hint. **Reset… → Use driver default** stages the Linux 7.0 initialization value below. **Reset… → When opened** stages the selected setting’s actual value at the beginning of this editing session, including separate left and right values. Review the value and choose **Apply** to write it. The editor remembers the opening values across a temporary read failure on the same card. They expire when the dialog closes or the card instance changes. Recalling a single capture switch can affect its coupled inputs as described above.

| Hardware setting | Linux 7.0 original STX initialization |
|---|---|
| DAC filter | Sharp Roll-off |
| DAC de-emphasis | Off |
| Microphone capture, Aux capture | Off |
| Line capture | On |
| Microphone boost | Off |
| Microphone and Aux capture levels | 0 dB, raw 23 per channel |
| Microphone jack, S/PDIF capture validity check | Unverified. The editor offers the opening value. |

The table comes from the source corresponding to the inspected Kubuntu driver. DAC initialization selects the sharp filter and leaves the de-emphasis bit clear. The codec initialization writes Mic and Aux registers with their mute bits set and Line with its mute bit clear. Each level field starts at 8, which the mixer exposes as raw 23 and the verified gain scale maps to 0 dB. The STX jack initializer sets other routing bits without specifying the front-mic selector, and the S/PDIF initializer leaves the validity-check bit outside its mask. [DAC initialization](https://github.com/torvalds/linux/blob/v7.0/sound/pci/oxygen/xonar_pcm179x.c#L318) · [Codec initialization](https://github.com/torvalds/linux/blob/v7.0/sound/pci/oxygen/oxygen_lib.c#L507) · [Mixer interpretation](https://github.com/torvalds/linux/blob/v7.0/sound/pci/oxygen/oxygen_mixer.c#L582)

ASUS Windows factory presets and Linux driver initialization have different sources. Saved ALSA mixer state or desktop policy can change the active values after startup. KDE can remember different volumes for speakers and headphones. The editor's reset choices apply only to the selected ALSA setting and leave these desktop volumes alone.

The trial driver's compiled defaults are **300 ms before switching**, **300 ms after switching**, and protection **disabled**. The live status shows the loaded values. Hover over a trial parameter to see its reference default. Stock drivers without the extension display **Unavailable** for those readings. The editor does not write module parameters. [Audit of the trial driver](anti-pop-audit.md)

## Verification

The isolation test requires Bubblewrap, a C compiler and libasound development headers. It creates an ALSA external-control device and a private device namespace. It exercises the production ALSA editor with both stock and extended driver metadata. Add `--panel` in a graphical test session with AT-SPI to exercise Reset, Apply, recall of the opening value, and per-jack gain preferences. The test supplies private PipeWire route events and playback state for both simulated drivers.

```sh
scripts/verify-hardware-settings.py target/debug/xonar-studio
```

On an original Essence STX running the anti-pop driver, both playback PCMs stayed closed during an idle recall test. Starting on Speaker, the tester selected **Headphones 1 → Headphones 2 → Headphones 1 → Headphones 2 → Speaker** in KDE Sound settings. On both visits to each jack, direct ALSA reads and the live panel showed **32–64 Ω** on the rear and **< 32 Ω** on the front. KDE recalled each route’s saved left and right levels. After returning to Speaker, all 25 ALSA controls, the loaded driver identity and parameters, and the saved desktop routes and volumes matched the baseline. A temporary copy of the gain preferences kept the account’s saved bands intact.

The mock backend also exercises guarded output switching, master mute, monitoring and profiles. Acoustic transient measurements remain open.

To check an upgrade from the read-only panel, use a private graphical test session and export a temporary `XDG_CACHE_HOME`. Run the previous package’s `verify-panel.py` with its binary in mock mode to populate the Qt cache. Using the same cache, run the candidate’s `verify-panel.py` with its binary and `--live`. The live check opens the hardware editor and reads the displayed default.
