# Build and test record

This record covers the 0.1.0 package and earlier CLI measurements on chupacabra. The panel and CLI are dynamically linked x86-64 GNU/Linux executables. The earlier live observation results are in the [native panel test record](status-panel.md).

## Version 0.1.0 release acceptance

On 28 November 2026, two offline builds using independent Cargo target directories produced byte-identical Kubuntu 26.04 amd64 packages. The package was extracted into a scratch directory for testing. Its runtime dependency declarations were checked against the test host. Both programs reported version 0.1.0. Desktop entry validation passed.

| Artifact | SHA-256 |
|---|---|
| xonar-studio_0.1.0_amd64.deb | `b388c8698951277abd2c029f50dba4e4421d17ad7db7d541185829e019e0c0c1` |
| Packaged xonar-studio | `dc1d4a1ea05a54f3dbf50f91a4cfbabbee392cdc22f9050f85efc59569b5967e` |
| Packaged xonarctl | `a58295f92203ee38f534774abd9f447e054d2a00612491f262d84e002a095648` |

- Workspace formatting and warnings-as-errors Clippy passed with default and desktop builds. The 28 Rust tests covered discovery, the CLI, the panel model and guarded controls. Profile cases exercised all combinations of three starting routes, two headphone destinations and four gain bands. They checked asymmetric stereo levels, the built-in ceiling, the user ceiling and readback failure immediately before commit.
- Worker tests injected cancel, emergency mute, external replacement and process death in each of the five profile transition phases. They verified persistence without startup application, stale edit and delete conflicts, preservation of a damaged library, version/range/type rejection, export overwrite handling and round trips.
- The extracted Kirigami panel imported a sample via the file chooser, edited all three limits, saved and exported it, applied the profile, cancelled another application, applied limits independently and deleted the saved entry. D-Bus readback confirmed headphone routing, final mute and a −50.5 dB DAC level on both channels. An externally replaced source invalidated the open editor. The editor was also rendered at 890 × 620 and 400 × 420.
- Existing offline tests passed for output, gain, mute, both DAC settings, both input monitors, status refresh, tray recovery and read-only D-Bus. All four CLI diagnostic commands ran from the extracted package. A file-backed replay applied the packaged profile to the previously captured physical STX report and preserved its input bytes.
- A syscall trace of the packaged profile window and its worker covered native file operations and guarded changes. It recorded zero sound-device opens, ALSA control/PCM ioctls, audio-server connections, live mixer/graph utility launches and kernel-module operations. All release control tests used offline fixtures.

Build the package with `scripts/package-deb.sh ./dist` after fetching the locked dependencies. The release workflow uses the same build and tests in CI. Local package validation used the system Qt and KDE libraries. Physical gain, relay transients, listening levels and calibrated SPL require separate testing. [Release and profile guide](first-release.md)

## Build recipe

```sh
cargo fetch --locked
scripts/build-release.sh --offline
cargo fmt --all --check
cargo clippy --workspace --all-targets --frozen -- -D warnings
cargo test --workspace --frozen
cargo bench --frozen -p xonar-discovery --bench fixture
target/release/xonarctl --mock report --json
scripts/verify-live.py target/release/xonarctl --card STX
```

The last command requires a physical original STX and compares control metadata to `amixer -i`. It performs queries only. Its default target is the ALSA ID STX; supply the current ID or index for a renamed card. The comparison checks all element identities and selectors, read/write/inactive flags, counts, integer domains, enum labels, dB bounds and steps, and channel gain conversions. It makes no assumption that an externally controlled volume stays fixed between reads.

**Recorded build inputs.** rustc 1.100.1 (`20ddd0171`, LLVM 23.1.5), Cargo 1.100.1 (`3acc79c0c`), x86_64-unknown-linux-gnu, Ubuntu 26.04.1, GCC 15.2.0, GNU binutils 2.46, glibc 2.43 and libasound2-dev 1.2.15.3-1ubuntu1.2. Cargo.lock pins the Rust dependencies and their checksums. The release script disables incremental compilation, normalizes source and registry paths, and fixes SOURCE_DATE_EPOCH. To reproduce this specific binary use the recorded toolchain, system inputs, and a clean build environment.

Two clean offline release builds in independent Cargo target directories yielded SHA-256 `2d1bbfcfc96c6fc933edccee5ab18cc686a16b9e456f694b6440825a42134a53`. A byte comparison passed. This demonstrates same-host reproducibility for the recorded inputs. Hosted CI is configured for formatting, linting, offline tests, a release build, and mock smoke testing. The recorded results below are local.

## Results

| Verification | Result |
|---|---|
| Formatting and Clippy | Workspace formatted, all-target Clippy with warnings denied passed |
| Library tests (5) | Physical identity vs a related subsystem, absent drivers/parameters and empty sysfs, reordered graph objects and mixed string/numeric IDs, missing graph/core, partial backend failures and schema replay |
| CLI integration tests (3) | All public read commands against mocks, nonzero card index and stable ID, dB/IEC958/inactive cases, unknown card, unsupported command and bad arguments |
| Physical STX | All 25 elements matched alsa-utils, including the inactive stream element, all five dB scales and all enum options |
| Second device | All 28 NVIDIA HDMI elements enumerated with independent card/element identities |
| Release smoke | Live combined report exited 0 with empty errors and matched the archived idle report. Mock report also exited 0 |
| Existing trial C model | 76 transition/state invariants passed when compiled and run from scratch space |
| Discovery benchmark | 2,000 in-memory mock report collections, 105.4 µs/report in one optimized run. Measures cloning/assembling a 25-control snapshot. Hardware, subprocess startup, formatting, audio latency and DSP are outside this benchmark |

## Device access trace

A `strace -f -yy -e trace=openat,ioctl` of the delivered release's combined report recorded exactly two sound-device opens: controlC0 and controlC1, both `O_RDONLY|O_CLOEXEC`. Both descriptors were used only for protocol/version, card information, listing controls, per-handle event subscriptions, control metadata, values and readable TLVs.

| ALSA control ioctl | Count |
|---|---:|
| PVERSION | 2 |
| CARD_INFO | 2 |
| ELEM_LIST | 4 |
| SUBSCRIBE_EVENTS | 2 |
| ELEM_INFO | 80 |
| ELEM_READ | 53 |
| TLV_READ | 25 |

The process made zero PCM-device opens and zero element writes, TLV writes or TLV commands. The running trial remained identifiable with the same build and 100/100 settings at the final check. Listening during development was the owner’s independent session. Controlled relay switching, analog transient capture, volume calibration, digital loopback, branded effects and GUI interaction are future verification cases.

## Downloaded ASUS references

| Local reference kept outside the repository | Use in this audit | SHA-256 |
|---|---|---|
| E11126, revised V3, 49 PDF pages | Original STX feature baseline, printed pp. 15–39. [ASUS manual](https://dlcdnet.asus.com/pub/ASUS/Audio_Card/Xonar_Essence_STX/E11126_Xonar_Essence_STX_UM_V3_WEB.pdf) | `fd2151b394ce69fdbe5d052566115af2fa669dd8986151ab22bfc4ace466e57d` |
| U8462 quick-start guide, 32 PDF pages | Card layout, jack roles, front-panel and Aux wiring. [ASUS quick-start guide](https://dlcdnet.asus.com/pub/ASUS/Audio_Card/Xonar_Essence_STX/U8462_Xonar_Essence_STX_QSG.pdf) | `d0164dca67ec6b08dc95a71cb4b46be87778b21efc536c1c2cc8969b9a7e5977` |
