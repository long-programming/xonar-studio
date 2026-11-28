# Hardware and routing on chupacabra

The inventory below comes from a read-only capture started on 28 November 2026 at 02:44:04 EST. It shows the speaker route after the brief headphone listening session. The full report contains both cards, all element IDs and values, enum labels, complete IEC958 payloads, access flags, raw TLVs, gain mappings, PCM states and PipeWire parameters. [Machine-readable capture](evidence/chupacabra.json)

| Layer | Observed |
|---|---|
| Host | Ubuntu 26.04.1 LTS, kernel 7.0.0-44-generic, KDE Plasma 6.6.7 |
| Platform | Supermicro K1SPE, Xeon Phi 7250, 68 cores / 272 threads, 404,200,112 KiB memory as reported by procfs, GTX 1660 SUPER |
| Audio software | libasound 1.2.15.3, alsa-utils 1.2.15.2, PipeWire 1.6.2, WirePlumber 0.5.13 |
| STX | ALSA 0 / STX, C-Media 13f6:8788, ASUS 1043:835c, PCI 0000:02:04.0, snd_virtuoso. Multichannel PCM device 0 and digital PCM device 1 both expose playback and capture |
| HDMI | ALSA 1 / NVidia, PCI 0000:03:00.1, 10de:1aeb / 1462:c75a, snd_hda_intel, four HDMI playback PCMs, 28 controls. Its PipeWire device was present with the off profile |
| Driver trial | Loaded srcversion 33E21B5D61ED0231705BC0D. Protection enabled, pre/post delays 100/100 ms. [Source and binary audit](anti-pop-audit.md) |

## All STX controls

Raw integer step 0 is the value reported by the driver. The separate gain step gives the change in dB per raw unit. Switch values are booleans. For enumerations, the option index is zero-based. Numeric IDs belong to this card instance. The PCM-interface entries below belong to digital device 1. The remaining entries belong to the mixer interface. All STX element indices and subdevice indices were 0.

| ID | Element | Access | Count | Permitted values | Reading | dB range / step |
|---:|---|---|---:|---|---|---|
| 1 | Master Playback Volume | RW | 2 | 135…255 (raw step 0) | 172, 172 (-41.5, -41.5 dB) | -60…0 dB / 0.5 dB |
| 2 | Master Playback Switch | RW | 1 | off / on | on | — |
| 3 | IEC958 Playback Switch | RW | 1 | off / on | off | — |
| 4 | IEC958 Playback Default | RW | 1 | IEC958 status, constrained by #5 | AES0–3: 04 82 00 00 | — |
| 5 | IEC958 Playback Con Mask | R | 1 | driver-reported IEC958 mask | AES0–3: 3e ff 00 00 | — |
| 6 | IEC958 Playback PCM Stream | RW · inactive | 1 | IEC958 status, constrained by #5 | AES0–3: 04 82 00 00 | — |
| 7 | IEC958 Capture Mask | R | 1 | driver-reported IEC958 mask | AES0–3: ff ff ff ff | — |
| 8 | IEC958 Capture Default | R | 1 | IEC958 status, see #7 | AES0–3: 00 00 00 00 | — |
| 9 | IEC958 Loopback Switch | RW | 1 | off / on | off | — |
| 10 | IEC958 Validity Check Capture Switch | RW | 1 | off / on | off | — |
| 11 | Analog Input Monitor Playback Switch | RW | 1 | off / on | off | — |
| 12 | Analog Input Monitor Playback Volume | RW | 1 | 0…1 (raw step 0) | 1 (0 dB) | -6…0 dB / 6 dB |
| 13 | Digital Input Monitor Playback Switch | RW | 1 | off / on | off | — |
| 14 | Digital Input Monitor Playback Volume | RW | 1 | 0…1 (raw step 0) | 1 (0 dB) | -6…0 dB / 6 dB |
| 15 | Mic Capture Volume | RW | 1 | 0…31 (raw step 0) | 23 (0 dB) | -34.5…12 dB / 1.5 dB |
| 16 | Mic Capture Switch | RW | 1 | off / on | off | — |
| 17 | Mic Boost (+20dB) | RW | 1 | off / on | off | — |
| 18 | Mic Source Capture Enum | RW | 1 | 0 = Mic Jack / 1 = Front Panel | Mic Jack | — |
| 19 | Line Capture Switch | RW | 1 | off / on | on | — |
| 20 | Aux Capture Volume | RW | 2 | 0…31 (raw step 0) | 23, 23 (0, 0 dB) | -34.5…12 dB / 1.5 dB |
| 21 | Aux Capture Switch | RW | 1 | off / on | off | — |
| 22 | Analog Output | RW | 1 | 0 = Speakers / 1 = Headphones / 2 = FP Headphones | Speakers | — |
| 23 | Headphones Impedance Playback Enum | RW | 1 | 0 = < 32 ohms / 1 = 32-64 ohms / 2 = 64-300 ohms / 3 = 300-600 ohms | < 32 ohms | — |
| 24 | DAC Filter Playback Enum | RW | 1 | 0 = Sharp Roll-off / 1 = Slow Roll-off | Sharp Roll-off | — |
| 25 | De-emphasis Playback Switch | RW | 1 | off / on | off | — |

For IEC958, the JSON retains all 24 channel-status bytes, 147 subcode bytes and four digital subframe bytes. The first four status bytes are shown above. The playback consumer mask has bits `3e ff` in bytes 0 and 1, with subsequent bytes zero. The capture mask in this driver reports `ff ff ff ff` for bytes 0–3. These masks describe meaningful bits. Read-only control values come from the driver. The inactive PCM-stream element remains enumerable while its digital playback stream is closed.

In the matching driver, the four headphone bands select −18, −12, −6 and 0 dB offsets, applied to the first DAC’s left/right master values while a headphone path is selected. These are offsets relative to the driver’s maximum. The master control alone spans −60 to 0 dB in 0.5 dB increments. The headphone selector reports a user-selected band and cannot sense what is plugged into the jack. A front-panel header also depends on the case wiring. [Driver source](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_pcm179x.c)

## PipeWire and WirePlumber

The STX appeared as device 33, joined to card 0 by `api.alsa.card` and PCI bus path. Profile 3 (`output:analog-stereo`) and route 4 (`analog-output;output-speaker`) were active. The default sink was `alsa_output.pci-0000_02_04.0.analog-stereo`. The source default metadata pointed to the same name. The graph exposed one suspended stereo sink, two playback ports and two monitor ports, with zero active links or independent capture nodes. All four STX PCM substreams reported closed. A capture-class profile is advertised separately.

| STX profile index | Advertised profile |
|---:|---|
| 0 | Off |
| 1 | Analog stereo output and analog stereo input |
| 2 | Analog stereo output and IEC958 stereo input |
| 3 | Analog stereo output (selected) |
| 4 | IEC958 stereo output and analog stereo input |
| 5 | IEC958 stereo duplex |
| 6 | IEC958 stereo output |
| 7 | Analog stereo input |
| 8 | IEC958 stereo input |
| 9 | Pro Audio |

| STX route index | Direction | Advertised port |
|---:|---|---|
| 0 | In | Microphone |
| 1 | In | Line in |
| 2 | In | Aux |
| 3 | In | IEC958 digital input |
| 4 | Out | Analog speaker |
| 5 | Out | Headphones 1 |
| 6 | Out | Headphones 2 |
| 7 | Out | IEC958 digital output |

The graph clock was 48,000 Hz with allowed rates `[48000]`, quantum 1,024 frames, and forced rate 0. The sink was unmuted. WirePlumber’s CLI showed volume 0.20 while SPA reported channel volume 0.008 per side; these fields use different scales. Preserve the ALSA raw value, its dB conversion and the session volume as separate observations. Profile/route availability of “unknown” is meaningful. Software endpoints alone do not establish which physical jacks or front-panel cables are present.

At 02:42:51 EST, during the owner’s headphone listening session, a separate read-only snapshot showed ALSA rear headphones, the lowest impedance band, master 229/229 (−13 dB per side), and WirePlumber’s Headphones 1 route. An application stream had two links to the running stereo sink. Both the sink and configured analog playback PCM reported 48 kHz, stereo, signed 32-bit samples. This associates Headphones 1 with rear headphones in that observation. The supplied source audio format, analog level, and transition waveform were unknown. The owner then reported closing YouTube Music and unplugging the headphones. No output or capture probe was started for either observation.
