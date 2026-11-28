# Working on Xonar Studio

Use the Cargo workspace and the read-only Backend interface in xonar-discovery. Keep card-specific rules behind verified PCI/subsystem matches. Keep xonarctl usable without Qt, a session service, or administrator privileges. Preserve the fixture mode as a fully offline entry point.

On chupacabra, inspect live audio read-only. The owner requires explicit approval before privileged operations, changing live routes, volume, PCM state or anti-pop parameters, replacing/unloading a driver, rebooting or changing persistent system configuration. The existing trial and distro source are evidence. Work on copies in scratch space. Loading the preservation archive or starting an output test is outside normal discovery.

Resolve stable card identity on the handle used for access. Include inactive controls, enum labels, integer ranges, dB metadata and partial-read errors. Preserve the distinction between hardware state, session policy and source format. Record observed behavior separately from listening reports and remaining hypotheses.

Run cargo fmt --all --check, cargo clippy --workspace --all-targets --locked -- -D warnings and cargo test --workspace --locked. Exercise changed public commands in mock mode. On a real STX, scripts/verify-live.py compares metadata using query operations. DSP additions require offline signal fixtures and callback performance checks. Update the chapter 6 matrix when a behavior is actually implemented and verified.
