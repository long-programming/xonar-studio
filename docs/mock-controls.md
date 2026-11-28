# Guarded mock controls

Run `xonar-studio --mock` and choose **Mock controls…**. Select speakers, rear headphones or front-panel headphones. Either headphone output exposes all four gain bands. **Mute master** and **Unmute master** operate the simulated hardware playback switch. The panel, tray and read-only mock D-Bus endpoint follow each step. The desktop sink has its own independent mute and volume.

The bundled mock starts a fresh session each time. To supply external observations, run `xonar-studio --mock-file PATH` with a schema-v1 fixture. Control changes are held in the worker's memory. Reopening the panel starts from the input file. A complete snapshot received from an external writer becomes authoritative, including any level and mute values it contains.

## What happens during a switch

1. Validate the card ID, PCI slot and subsystem, mixer controls, DAC scale and active mock graph route. The same card must advertise the requested destination. One transition can run at a time.
2. Mute immediately, then lower each DAC channel to −60 dB in steps of at most 6 dB. The panel advances the simulation on a 100 ms timer.
3. Change the selected output or gain. An output switch also updates that card’s simulated desktop output route. Read back the hardware controls and active graph route before restoring attenuation.
4. Restore each channel up to the quieter of its initial level and the destination ceiling. Check both channels before releasing mute. A previously muted master stays muted. Raising the headphone gain, or entering headphones from speakers with an elevated gain band, also leaves the master muted until **Unmute master**. An explicit unmute applies the current ceiling.

| Simulated destination | Maximum restored DAC level per channel |
|---|---:|
| Speakers | −20 dB |
| Either headphone output, < 32 ohms | −30 dB |
| Either headphone output, 32–64 ohms | −35 dB |
| Either headphone output, 64–300 ohms | −40 dB |
| Either headphone output, 300–600 ohms | −45 dB |

These ceilings are simulation defaults. Physical headphone sensitivity, output voltage and SPL require separate measurements. Opening the panel simply reports the fixture’s initial levels.

## Interruption and external changes

**Cancel transition**, **Mute master** or closing the controls dialog stops an in-flight switch. The worker keeps the last applied output, gain and levels with master mute engaged. A failed readback discards all remaining steps. Fresh user input is required to proceed. Ending the process discards the private session.

The worker reads the external fixture before every request and timed step. It rejects stale requests and discards pending work on a changed report, an unreadable file or card removal. Formatting-only rewrites preserve the transaction. A recovered or replacement card starts from its newly reported state. A returned card cannot inherit a queued unmute from a previous source generation.

The bundled fixture advertises the output routes `speaker`, `rear-headphones` and `front-headphones`. The worker also recognizes the three original-STX ACP analog route names found in the archived hardware report. File-backed switching requires an unambiguous active output matching the hardware selector, a destination available to the current profile and device when the fixture supplies those constraints, and the original STX control shapes. Older fixtures remain readable and offer only their supported destinations.

## Verification

- The backend exercised all six output-switch directions, both starting mute states and every pair of gain bands on each headphone output. Tests checked each channel independently, the order of route and mute changes, and readback failures.
- Cancellation and an interrupting mute were injected at successive steps. Separate tests interrupted gain changes and explicit unmutes. Conflicting requests, inconsistent DAC metadata, a wrong subsystem and unavailable routes were rejected.
- An offline replay of the archived STX report exercised the ACP route names and preserved the route’s active device, profile and properties. One-sided hardware or graph readback stopped the transition at full attenuation.
- The process tests killed and restarted the worker in each of the five phases. They replaced the fixture during the same five phases, delivered stale timer and control requests, removed the card and returned a different card at the same slot.
- A rendered Kirigami test drove output, gain, mute, unmute and cancellation through accessibility actions. It compared the results with the mock D-Bus status and checked that panel actions preserved the input file.

The release passed 20 Rust workspace tests, formatting, all-target Clippy, the process interruption tests, the rendered controls test and the mock tray regression. A syscall trace of the rendered control test covered the panel and its worker. It recorded zero sound-device opens, PipeWire connections, graph utility launches or kernel module operations. Two independent release builds produced SHA-256 `3e8db8825d2ea2d6e28b9543e1c05148937e9985d0052651fd0b30272465132c`.

Run the tests from the repository root after building the desktop executable.

```sh
cargo test --workspace --locked --features xonar-panel/desktop
scripts/verify-mock-controls.py target/release/xonar-studio
QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=software QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 \
  xvfb-run -a dbus-run-session -- scripts/verify-panel.py target/release/xonar-studio --mock-controls
```
