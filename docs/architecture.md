# Architecture and integration decisions

## Diagnostic path in this release

`xonarctl` selects either `Linux` or `Mock` through the read-only `Backend` trait in `xonar-discovery`. The collection API has four queries for the running kernel, cards, controls for one identified card, and the audio graph. Both backends feed the same renderers. The crate has no Qt dependency. Device identifiers, PCM substreams, element types, domains, access and dB data remain available to future frontends.

**Kernel and ALSA.** Walk numbered card entries in sysfs. Match both PCI IDs for the original STX. Read module metadata via the bound driver and currently configured PCM parameters from procfs. Open libasound’s hardware control plugin with the read-only flag, then verify the kernel card ID *on the open handle*. This avoids a second open from ALSA config expansion and catches a changed card index. The FFI module owns all ALSA allocations and closes handles on errors. It visits the full element list, including inactive entries. It preserves each TLV and uses ALSA to convert recognized gain metadata. For a mutable device, a report is a series of observations with no global lock. [ALSA control API](https://www.alsa-project.org/alsa-doc/alsa-lib/group___control.html) · [libasound hardware open](https://github.com/alsa-project/alsa-lib/blob/v1.2.15.3/src/control/control_hw.c) · [Rust ALSA bindings](https://github.com/diwic/alsa-sys)

**PipeWire and WirePlumber.** A bounded, one-shot `pw-dump -N` inspects the user’s existing graph. Join ALSA device index/bus path to PipeWire devices, then resolve node, port and link IDs within that snapshot. Keep supported and active profiles/routes distinct, including their availability and hardware/soft volumes. The graph records negotiated format, default metadata, clock values and WirePlumber client version when visible. Other clients’ environment and media titles are omitted. Ordinary ALSA-only subcommands work without a running session manager. [PipeWire](https://docs.pipewire.org/) · [WirePlumber](https://pipewire.pages.freedesktop.org/wireplumber/)

**Failure handling.** A missing graph, per-card control access failure, or failed element read remains explicit in the JSON, which the CLI emits before exiting nonzero. A missing sysfs sound class yields an empty card list. Card/PCM discovery failures are currently inventory-level errors and can require a fresh query after hot-unplug. Consumers should pair controls with card identity and the ALSA element tuple (interface, device, subdevice, name, index). Treat numeric ALSA and PipeWire IDs as runtime-local. A diagnostic report cannot be imported as a writable profile.

## Native observer

The xonar-panel crate projects the existing Rust backend into card and session status. A small C++ QObject owns Qt event notifications, a persistent PipeWire monitor and asynchronous snapshot workers. Live reads use short-lived workers. Each mock panel has a private Rust child that owns its fixture copy, transaction and revision. Its replies use the same snapshot projection. [Mock transaction and tests](mock-controls.md) The Qt Quick/Kirigami view and KStatusNotifierItem consume the same observer. A Qt D-Bus adaptor on a dedicated object exports only its cached status properties. Each backend owns one session bus name for the panel’s lifetime. The desktop build is feature-gated so the discovery CLI can build on a machine without Qt headers. [Panel implementation and verification](status-panel.md)

## Choices for subsequent implementation

| Component | Candidate and intended boundary | Validation before adoption |
|---|---|---|
| Native desktop | The status panel uses Qt Quick, Kirigami, and a C++ QObject adapter built with Cargo. Reassess typed CXX-Qt models if the control surface outgrows the snapshot boundary | The status view and mock device removal passed rendered-window tests. Extend keyboard and assistive-technology coverage as interactive controls arrive. Qt 6.10.2 and Kirigami 6.24 runtimes are installed here; Qt base development headers were absent at inspection. [CXX-Qt](https://kdab.github.io/cxx-qt/book/) · [Kirigami](https://develop.kde.org/frameworks/kirigami/) |
| Session service | The running panel owns the read-only Status1 API. A future service for guarded write requests could use Rust and zbus | Keep the read-only API compatible. Test conflicting requests, stale revisions and service restart before introducing a write interface. [Current API](desktop-integration.md) · [zbus](https://z-galaxy.github.io/zbus/) |
| Hardware and desktop synchronization | ALSA element subscriptions plus PipeWire registry/parameter listeners. WirePlumber manages ordinary desktop routes and remembered volumes. Use observed state and readback across both interfaces | Renumber, suspend, remove devices, change profiles externally and recover. Reconcile each request once without echo loops. [ALSA Rust wrapper](https://docs.rs/alsa/latest/alsa/ctl/struct.Ctl.html) · [pipewire-rs](https://pipewire.pages.freedesktop.org/pipewire-rs/pipewire/index.html) |
| DSP and visualization | Evaluate existing PipeWire filter-chain/LV2 processors for EQ, normalization, crossover and convolution. EasyEffects is a Linux integration reference. Evaluate RustFFT for planned analyzers | Record plugin license, impulse response, latency, allocation and CPU budget per processor. Create FFT plans and buffers before processing. [Filter chain](https://docs.pipewire.org/page_module_filter_chain.html) · [EasyEffects](https://github.com/wwmm/easyeffects) · [RustFFT](https://github.com/ejmahler/RustFFT) |
| Gaming | Test legal, game-specific DirectSound translation and OpenAL Soft facilities in an isolated Wine/Proton prefix | Verify positional cues and effects per title and API version. An audio session graph receives rendered samples and typically lacks the original geometry or EAX calls. [OpenAL Soft](https://openal-soft.org/) |
| Profiles | Versioned, validated documents store stable hardware/route and app identities, requested values, calibration units and provenance. Resolve capability constraints at import. Keep gain increases explicit | Round-trip old/new schemas, reject incompatible devices, preview changes, and test rollback on partial application. Windows UNi/XonarSwitch behavior informs workflow research. [UNi Xonar](https://maxedtech.com/asus-xonar-unified-drivers/) · [XonarSwitch](https://maxedtech.com/xonarswitch-beta-testing/) |

## Control and real-time boundaries

For future physical route changes, serialize requests per card, capture a state revision, check the destination profile’s level ceiling, ramp down, change route through the desktop owner, wait for hardware and graph readback, then ramp to the bounded destination level. The experimental kernel gate can coexist with this sequence. If readback fails, another client changes state, or the device disappears, abort promotion of gain and report the observed outcome. A device return requires new identification. Hardware sleeps, D-Bus, discovery, logging, allocation and file I/O belong on control threads. The audio callback should use prepared graphs, fixed buffers and a bounded queue; visual consumers may drop old frames.

For SPL estimates, store sensitivity with its reference unit (dB SPL at 1 V RMS or at 1 mW), calibration frequency, measured loaded output voltage for each route/gain and uncertainty. Convert voltage to power with the appropriate load before using a power-referenced sensitivity. A scalar impedance rating does not determine output level, the headphone impedance curve, or the transfer function required for source-impedance compensation. A missing calibration produces an unknown estimate.

## Reference headphones

| Headphone | Supplied nominal impedance | Session evidence |
|---|---|---|
| Sennheiser HD 598, open | 50 Ω | Owner’s reference; sensitivity and route calibration pending |
| Sennheiser HD 598 Cs, closed | 23 Ω | Owner’s reference; keep distinct from the open model |
| California Headphones Company Silverado | Unknown | Model identified; impedance and sensitivity require a traceable source or measurement |
| Early Icemat / SteelSeries Siberia | 40 Ω provisional | Confirm exact revision before calculating level or suggesting a band |

## Distribution

The new project files use GPL-3.0-or-later. The historical trial, distro kernel code, ASUS documents, vendor Windows installers, Dolby algorithms, names and vendor presets retain their respective terms. No original panel binaries, extracted algorithms or manual PDFs are bundled in the repository. Evaluate license compatibility for each additional DSP library, plugin, IR and SDK before distribution. Request actual licensing terms for DDL, Dolby Headphone, Virtual Speaker and Pro Logic IIx, including how a separately supplied module could be distributed. [Dolby licensing](https://professional.dolby.com/licensing)
