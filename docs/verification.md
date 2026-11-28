# Build and test record

This record covers the initial CLI release. The [native panel test record](status-panel.md) covers the subsequent GUI release. Both were validated locally on chupacabra on 28 November 2026. The release executable is an x86-64 GNU/Linux PIE dynamically linked to the system libasound. Rebuilding from source is the portable entry point for other distributions.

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
