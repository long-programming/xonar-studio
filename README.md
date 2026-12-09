# Xonar Studio

Xonar Studio is a Rust-first Linux project for the original ASUS Xonar Essence STX. The native **Kirigami status panel** follows the STX hardware and KDE audio session and shares its readings through the Plasma tray and a read-only session D-Bus interface. The read-only **xonarctl** CLI provides a complete control inventory and audio graph report. Both run on the original STX without administrator privileges. The mock panel supports guarded analog output, headphone gain, master mute, DAC filter, de-emphasis, input monitoring, versioned headphone profiles and per-route DAC ceilings. Version 0.2.0 adds on-card DAC and capture settings and remembers a gain band for each headphone jack for use when KDE switches outputs. It supports the stock and anti-pop STX drivers. [Hardware settings and driver defaults](docs/hardware-settings.md)

[0.2.0 release, package quick start and profile format](docs/first-release.md)

![Xonar Studio 0.2.0 during rear-headphone playback on an Essence STX. The live panel shows the KDE route and volume, ALSA master level, DAC filter and driver delays.](docs/images/0.2.0/live-status.png)

## Open the status panel

On a Plasma 6 desktop with Kirigami, Qt Quick Controls and `pw-dump` available, run `xonar-studio` for live status or `xonar-studio --mock` for the offline panel. Choose **Hardware settings…** to edit a live DAC or capture setting. **Reset…** offers the documented driver default and the value when the editor opened. **Apply** submits your choice.

![Hardware settings with DAC filter selected and Sharp Roll-off shown as the current value and Linux driver default.](docs/images/0.2.0/hardware-settings.png)

Open **Headphone gain…** in the same dialog to save a band for KDE’s **Headphones 1** (rear jack) or **Headphones 2** (front-panel jack). The panel can recall the saved band while hidden in the tray.

![Headphone gain dialog with separate band selectors and Save buttons for the rear and front-panel jacks.](docs/images/0.2.0/headphone-gain.png)

In the offline panel, select **Mock controls…** for the **Output**, **DAC** and **Monitoring** tabs. Choose **Profiles and limits…** on the Output tab to save or import headphones, set the three route limits and apply a guarded change. Each input monitor has its own switch and level. Use **Hide panel** in the tray menu to keep observing in the background. Click the tray item to bring the window back. The executable delivered for chupacabra includes its QML resources and status reader.

<details>
<summary>See the offline mock controls</summary>

![Output tab in the offline simulator with speaker and headphone routes, a route level limit, master mute, and the Profiles and limits button.](docs/images/0.2.0/offline-controls.png)

</details>

To build from this checkout, use the Qt 6 base and declarative development packages (including moc and rcc), KDE Frameworks 6 StatusNotifierItem development files (`libkf6statusnotifieritem-dev` on Kubuntu), libasound2-dev, pkg-config, Rust and a C++17 compiler.

```sh
cargo build --release --locked -p xonar-panel --features desktop
./target/release/xonar-studio
```

To produce the Kubuntu package, install the build prerequisites above plus `dpkg-dev` and Python 3 on your build machine. From the checkout, run `cargo fetch --locked` once, then `scripts/package-deb.sh ./dist`. The script packages the binaries and declares their runtime dependencies.

[Guarded mock controls and test results](docs/mock-controls.md) · [Tray usage and D-Bus API](docs/desktop-integration.md) · [Panel behavior and GUI tests](docs/status-panel.md)

## Run the diagnostic CLI

From the repository root, with Rust/Cargo, a C build toolchain, pkg-config and libasound development files available. On Kubuntu the latter package is libasound2-dev. Routing needs pw-dump (pipewire-bin) and GNU timeout (coreutils) in the desktop session. The hardware verifier also uses alsa-utils and Python 3. Ordinary diagnostics run under the logged-in user.

```sh
cargo build --locked
./target/debug/xonarctl cards
./target/debug/xonarctl controls --card STX
./target/debug/xonarctl routing
./target/debug/xonarctl report --json
./target/debug/xonarctl report --mock
```

Use the ALSA card ID or its current index after discovery. The original STX is identified by PCI `13f6:8788` plus subsystem `1043:835c`. The mock includes all 25 STX control shapes at card index 3 and a synthetic idle graph. It works offline without an attached audio device. Snapshot output is labelled live or mock. JSON uses schema version 1. Exit status 0 indicates success, 1 indicates a diagnostic failure or partial report and 2 indicates invalid arguments. The control and routing commands provide focused views. The combined JSON report retains successfully collected sections on failure.

## Findings on the reference host

- The running kernel was 7.0.0-44-generic. The loaded driver’s GNU build ID matched the trial module. Its two settling delays were each 100 ms.
- ALSA exposed 25 STX elements, three output routes, four headphone gain bands and five controls with dB scales. The inactive IEC958 stream element is included.
- PipeWire advertised ten STX device profiles and eight routes. The documented idle capture used analog stereo output to speakers. A separate passive capture observed headphone playback.
- The owner reports pop-free switching with playback stopped at 100/100 ms. Active-playback transient suppression still needs an external measurement.

## Project guide

| File | Purpose |
|---|---|
| [Hardware report](docs/hardware.md) · [Live JSON](docs/evidence/chupacabra.json) | Control domains, current values, measured driver metadata, profiles and routes |
| [Anti-pop audit](docs/anti-pop-audit.md) | Source/binary provenance, preservation checksums and scope of the existing experiment |
| [Feature-parity matrix](docs/feature-parity.md) | ASUS manual chapter 6, planned extensions, implementation status and acceptance tests |
| [Architecture](docs/architecture.md) · [Roadmap](docs/roadmap.md) | Rust, Qt 6, Kirigami, ALSA, PipeWire, WirePlumber, DSP, D-Bus and licensing decisions |
| [Verification](docs/verification.md) | Build inputs, tests, benchmark, syscall trace and reproducibility results |
| [Contributor instructions](AGENTS.md) | Engineering conventions and live-system constraints |

The new software uses the GNU General Public License, version 3 or later. See [COPYING](COPYING). The private preservation archive and the downloaded ASUS manuals are separate from this repository.

[November 2026 research sources and verification code](research/2026-11/README.md).
