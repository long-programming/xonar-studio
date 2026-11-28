# Kirigami status panel

Run `xonar-studio` in the Plasma session to see the active analog output, ALSA master attenuation and mute, headphone band, DAC settings, playback PCM state and the loaded driver's anti-pop parameters. Alongside those readings, the panel shows the STX's PipeWire profile, output route, graph clock, sink state, desktop volume, desktop mute and default-sink status. For multiple original STX cards a selector changes the displayed card. The narrow layout stacks the status sections vertically.

![Live STX panel showing the speaker route, desktop volume and driver delays](images/status-panel.png)

The hardware and desktop readings have different units and owners. In the capture above, the hardware master was −41.5 dB per channel, the desktop volume was 20%, and the graph clock was 48 kHz while playback PCM was closed. The headphone band is the driver's configured gain range. The panel cannot detect a headphone's nominal impedance.

## Event handling

- The Rust projection reuses the existing `Backend` interface. It selects original-STX cards, matches PipeWire devices by PCI bus path when present, and joins output nodes by device ID within each snapshot. A replacement card at the same ALSA index with a different PCI path cannot supply the previous card's session data.
- A Qt socket notifier watches ALSA control events on a verified, read-only nonblocking hardware handle for each detected STX. A long-lived `pw-dump -m` observer notices PipeWire device, node, link, session-manager and metadata changes, including changes originating in Plasma.
- Event bursts schedule one read after 180 ms. Live snapshot collection runs in a child process. At most one collection runs at once, with a single pending refresh for subsequent notifications. The QObject publishes changes only when the resulting view data differ. New read-only clients do not themselves invalidate the model.
- Every five seconds the panel also checks sysfs/procfs values, refreshes handles and retries a disconnected monitor. A partial read exposes available data and an error. Device removal clears its readings. Default and mute states come from the graph when available.
- `--mock` opens a private session using the bundled fixture entirely offline. Its controls, the rendered status and the tray share the same mock worker. [Using the mock controls](mock-controls.md) `--mock-file PATH` follows a schema-v1 report, including atomic file replacement. The mock report must have complete kernel and routing sections. Missing or invalid mock data produces an explicit error and the observer retries as the file changes.

The tray and session D-Bus interface follow the same observer while the window is open or hidden. [Tray usage and D-Bus API](desktop-integration.md)

The native executable contains the Rust status reader, Qt adapter and QML resources. Build with `cargo build --release --locked -p xonar-panel --features desktop`. The runtime uses Qt Quick, Qt Quick Controls, Qt Quick Layouts, Kirigami, Qt Widgets, Qt D-Bus and KDE Frameworks 6 StatusNotifierItem. The live backend also uses libasound, pw-dump and GNU timeout. Tested with Qt 6.10.2, Kirigami 6.24, PipeWire 1.6.2 and WirePlumber 0.5.13 on Kubuntu 26.04.1. The CLI can still build separately without Qt. [Qt QML application engine](https://doc.qt.io/qt-6/qqmlapplicationengine.html) · [PipeWire monitor mode](https://docs.pipewire.org/page_man_pw-dump_1.html) · [ALSA control API](https://www.alsa-project.org/alsa-doc/alsa-lib/group___control.html)

## Initial panel verification on 28 November 2026

| Check | Evidence |
|---|---|
| Mock window | The rendered window followed an atomically replaced fixture from speakers to rear headphones, −41.5 to −13.0 dB, hardware and desktop mute, asymmetric 20%/50% volume, a new desktop route, and a running default sink. The release run displayed the changes in 0.73 s. Invalid data cleared stale readings, removal showed the empty state, and restoring the fixture repopulated the window. |
| Physical STX | The rendered window's card ID, PCI slot, kernel driver, analog output, active profile and output route matched a separate live read on chupacabra. The test ran on an isolated X display connected to the existing desktop audio server. |
| PipeWire notifications | A separate server with a unique private socket, no device or node objects, and no hardware modules supplied a test graph. Three metadata changes (48 → 44.1 → 96 → 48 kHz) reached the visible panel in 0.52 s each in the release run, inside the five-second reconciliation interval. |
| Live access trace | Across startup and reconciliation, the GUI and its descendants opened only `/dev/snd/controlC0` among sound devices. All five opens used O_RDONLY, including the nonblocking event subscriber. The trace contained only control metadata/value/TLV reads, protocol and card queries, element listing, and per-handle event subscription. |
| Workspace and release build | All ten Rust tests passed with the desktop feature enabled. Formatting and all-target Clippy passed. Two independent release target directories produced byte-identical binaries, SHA-256 `01851b36cb19bdee4e78fbd91b4d6e38ddb62c4d0afa3fac805c1771f3342499`. |
| Mock access trace | The built-in mock opened zero sound devices and started zero pw-dump processes. |
| Before/after | The projected live snapshots immediately before and after the release UI tests matched byte for byte. The loaded snd_virtuoso srcversion remained `33E21B5D61ED0231705BC0D` with protection enabled at 100/100 ms. |

The host test was passive. Volume, mute and route transitions were driven in the mock. The private-server event test changed only its own graph clock. No physical switch, tone, microphone capture or active-playback transient test was performed.

## Repeat the checks

The GUI checks inspect visible AT-SPI names in the actual Kirigami window. They require a graphical display, a session bus, Python GI and the Atspi 2.0 typelib. If the accessibility bus or desktop is unavailable at startup, the verifier prints a skip reason and exits with status 77 before starting a panel. The tray and status D-Bus checks run independently. For unattended runs, use a dedicated Xvfb display and a private session bus. When isolating the test's XDG runtime directory for the live check, point `PIPEWIRE_RUNTIME_DIR` at the existing audio server's socket directory.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --features xonar-panel/desktop -- -D warnings
cargo test --workspace --locked --features xonar-panel/desktop
cargo build --release --locked -p xonar-panel --features desktop
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
scripts/verify-panel.py target/release/xonar-studio
scripts/verify-panel.py target/release/xonar-studio --live
scripts/verify-panel.py target/release/xonar-studio --private-graph
```

The private-graph check creates and verifies its own PipeWire server before addressing its metadata by explicit unique socket name and directory. It requires a discoverable STX so that the panel's graph-clock reading is visible. The default mock tests require no sound hardware.
