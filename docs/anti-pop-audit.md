# Anti-pop trial audit

On 28 November 2026 the original Essence STX at `0000:02:04.0` was bound to a live experimental `snd_virtuoso`. The module reported `stx_relay_antipop=Y`, `stx_antipop_pre_ms=100` and `stx_antipop_post_ms=100`. The owner reports that 100 ms delays eliminated the audible pop with music stopped. There is no recorded analog waveform or controlled active-music A/B result in the inspected trial. Headphone playback observed during this audit confirms a working playback path.

## Module and source identity

| Evidence | Finding |
|---|---|
| Running ABI and installed modules package | `7.0.0-44-generic`, package `linux-modules-7.0.0-44-generic` version `7.0.0-44.44` |
| Source tree | `~/src/xonar-kernel/linux-7.0.0`, Ubuntu changelog starts at `7.0.0-44.44` |
| Loaded image | sysfs state `live`, srcversion `33E21B5D61ED0231705BC0D`, GNU build ID `549c5a38d769b767c9b47c6e9b851ae50d4152dc`, module taint `OE` |
| Trial binary | `~/xonar_stx_live_antipop_trial/build/7.0.0-44-generic/sound/pci/oxygen/snd-virtuoso.ko`. Both the GNU build ID and srcversion match the loaded image |
| Installed distro image | `/lib/modules/7.0.0-44-generic/kernel/sound/pci/oxygen/snd-virtuoso.ko.zst`, srcversion `E5E2B71DFDA2BDB51C7D96C`, distro build-time signature. A name-only `modinfo` query resolves this file |
| Kernel journal this boot | 02:27:12 EST PCI enable, 02:31:26 EST module verification warning about the key/signature. Module taint flags are consistent with an external, unsigned module |
| Preserved listening log | `TRIAL_RESULTS.tsv` contains proposed delay combinations and blank result cells. The reported 100/100 result came from the owner |
| Previous static analysis | `REPORT.md` records the author’s Windows binary comparison and conditional gate inference. Its build-status paragraph predates the matching live build. The Windows sequencing and timer defaults do not establish effective STX switch timing |

The preserved output archive alongside the repository contains all 74 files in `~/xonar_stx_live_antipop_trial`, its directory metadata, and the original v2 ZIP. A `tar --compare` against the originals succeeded. The distro source and source package archives remain in their original location. The separate archive contains historical loader scripts and a kernel module. Normal Xonar Studio operation uses neither.

| SHA-256 subject | Digest |
|---|---|
| Preservation tar.gz | `018cd22a171dc54c828ccb97d2aac13c6910054981774c1b7e72a4261b3b581c` |
| Original v2 ZIP | `88b448f976a3de4ba469f413cf5eedf3ff8dcb4b585413feccea5cc34bf9fd16` |
| Both named trial patches | `f1096be7027e249484df98bc9388c98875796ce28e46609dc4365eafa4b17a2c` |
| Stock source, xonar_pcm179x.c | `296ede7cf0b18391c7a8aeeb5f55dba1271fa133c5f82d8a6611f76fb45ab856` |
| Patched source, xonar_pcm179x.c | `aeee598986b8c66e54a51f0411f86e24d32feb3e8f3aaf2b0151ad83401b71a9` |
| Trial .ko | `9170d65c300c2d0566c22076a49214394d9cebdce6aea353b1254a62f947556f` |
| Distro .ko.zst | `2ce801ba5b0a2cc21259e4c64858b07c4f23bea176ad6098ff99c09c95adf46c` |
| Ubuntu .dsc / linux_7.0.0-44.44 | `5e117ef9142bb272825dc10f0abab822d1d0cfb744de91d062ddbab725851986` |
| Ubuntu .diff.gz / linux_7.0.0-44.44 | `fbfcc40c9367170fb6a83e5b0528cb94a992352785ac87fc7d8cdcd9426837c3` |
| Upstream source tarball / linux_7.0.0.orig | `c6343795c8c7e4feff55f5b309365c8e0eaf49cd6abcb412e32315313f149536` |

## Behavior established from the local code

The two patch files are identical. Applying the patch to a workspace copy of the matching Ubuntu source reproduced the trial build’s C file byte for byte. GNU patch used a four-line offset and fuzz 2 on the final hunk. Match the resulting source when porting the experiment. The original loader, builder, restorer, parameter utility and inspection scripts were read and shell syntax-checked. The preserved C model was separately compiled and executed in scratch space. It passed 76 transition/state cases.

The route callback rejects invalid choices and exits early on an unchanged route. The special gate requires the original subsystem `1043:835c`, the opt-in flag, an already-enabled output and a transition between speakers and a headphone path. Under the chip mutex it disables output, waits, updates the two route bits and DAC volume, waits, and restores the enable bit. Each sleep is bounded at 2,000 ms. Rear-to-front headphone changes bypass the gate. The compiled parameter defaults are 300/300 ms with gating disabled. The running values were explicitly enabled and differ from those defaults. [Upstream driver](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_pcm179x.c)

The callback has no PCM ramp or playback-phase synchronization. Its sleeps hold the chip mutex and can delay other hardware controls. The existing shell utility updates three module parameters in separate writes, briefly disables protection, and can race an independent desktop route change. Its values are module-wide. Keep it out of the future app’s automatic profile path. The generic callback also changes the no-op return path and masks route bits on related ST-family devices; those cases merit regression tests before upstream submission.

## Next physical experiment

After explicit approval for live changes, capture externally into an attenuated measurement input or suitable dummy load with headphones disconnected. Record route direction, before/after ALSA and graph levels, PCM state, sample rate, delay settings, analog peak relative to a calibrated reference, and a time-aligned waveform. Start with idle and digital silence on an open PCM, then a low-level continuous signal. Include each directed route and both headphone-only transitions. Repeat comparable trials before choosing defaults. Stop if unexpected levels or state changes occur. Seek separate approval for any driver or persistent configuration change. All results in this audit came from inspection, archival copying, or userspace model execution.
