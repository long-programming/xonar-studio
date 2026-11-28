# Xonar Studio

Xonar Studio is a Rust-first Linux project for the original ASUS Xonar Essence STX. This release provides **xonarctl**, a read-only diagnostic CLI tested on the physical STX under KDE Plasma 6. It discovers the card and loaded driver, enumerates every ALSA control, and reports the desktop audio graph. Qt/Kirigami controls, DSP and writable profiles are on the [roadmap](docs/roadmap.md).

## Run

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
