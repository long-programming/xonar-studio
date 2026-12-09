# ASUS Xonar Essence STX: reversible live-delay anti-pop experiment

## Scope and caveats

**Status:** The source patch passes a 76-case userspace transition model, but **has not been built for or tested on your Kubuntu 26.04 kernel or your physical STX**. The patch is not an official ASUS, UNi or Ubuntu driver. The Windows disassembly suggests an optional analog-output GPIO gating path; the exact runtime Windows timer/callback sequence is not established.

This experiment:
- Changes ONLY the original STX, PCI subsystem `1043:835c`.
- Gates the analog output for SPEAKERS <-> EITHER HEADPHONE route changes.
- Leaves rear <-> front headphone switching unchanged.
- Does nothing unless you explicitly enable `stx_relay_antipop`.
- Offers two independent live-tunable delays, 0 to 2000 ms each.
- Does NOT overwrite `/lib/modules`, install into `updates`, use DKMS, change the BIOS, edit PipeWire, or make changes that persist after reboot.

## Step 0. Inspect before changing anything

```bash
./inspect-system.sh
```

Before compiling or loading a modified driver, confirm you have an original STX, not an STX II, and that the kernel is appropriate. Ensure backups of critical data. Secure Boot must allow loading a locally built module signed with an enrolled Machine Owner Key; the loader refuses to attempt an unsigned module when Secure Boot is reported enabled.

## Step 1. Install the build prerequisites

```bash
sudo apt update
sudo apt install build-essential dpkg-dev linux-headers-$(uname -r)
```

**Obtain the source tree for the kernel you are RUNNING**, not an arbitrary GitHub master snapshot. Canonical's documented route is to enable `deb-src` if necessary and use:

```bash
mkdir -p ~/src/xonar-kernel && cd ~/src/xonar-kernel
apt source linux-image-unsigned-$(uname -r)
```

This should unpack a directory such as `linux-7.0.0`. If the package is unavailable, use the matching Ubuntu kernel release tag/source package rather than silently substituting another release. The build script checks the major/minor kernel series and **requires** an exact Ubuntu source-package revision match with the installed kernel package. Ubuntu may report an upstream Makefile version such as `7.0.14` in a source tree for the ABI-named `7.0.0-44-generic`; this is expected when the Ubuntu package revision matches (for example `7.0.0-44.44`). If metadata are missing, verify the matching Ubuntu release tag/source version manually. [Ubuntu kernel module guide](https://ubuntu.com/kernel/docs/how-to/develop-customise/build-kernel-module/).

## Step 2. Make a scratch copy and build only the sound module

From this package's directory:

```bash
./build-module.sh ~/src/xonar-kernel/linux-7.0.0
```

Adjust the example path to your actual unpacked source directory. This copies the existing Linux driver source into the package's `build/$(uname -r)/` directory, applies the patch *there*, and builds only `snd-virtuoso.ko` against the running kernel headers. It does not change your Ubuntu source tree or installed module.

To inspect the patched scratch source without compiling, use `./build-module.sh --prepare-only KERNEL_SOURCE_DIR` instead. Remove/rename the scratch build directory explicitly if you want to rebuild.

## Step 3. Load a temporary replacement (optional, after reviewing the patch)

Close audio applications before unloading ALSA. A PipeWire/WirePlumber process may hold the device busy. With the speakers' physical volume at minimum:

```bash
./load-trial.sh
```

The loader checks module vermagic, whether the stock driver is loaded, whether the trial is already active, and Secure Boot status. If it cannot load the trial module, it attempts to restore the original distro module. It also loads the stock `snd-oxygen-lib` dependency before using `insmod`. **No persistent files under `/lib/modules` are modified.** The modified driver starts with anti-pop disabled.

## Step 4. Experiment with delays LIVE

Turn the M-Audio AV40 physical volume down before each initial test. Then:

```bash
./stxctl.sh status
./stxctl.sh on 300 300       # pre=300 ms, post=300 ms
./stxctl.sh on 100 300       # narrower pre delay
./stxctl.sh on 0 300         # isolate effect of pre delay
./stxctl.sh on 300 0         # isolate effect of post delay
./stxctl.sh off              # instantly restores original switching code path
```

**Meaning of delays:** `pre_ms`: after analog output is disabled, before the relay route changes. `post_ms`: after the route and DAC attenuation update, before analog output is re-enabled. Initial 300/300 values are experimental and not an established Windows prescription.

Choose safe listening levels for all tests. Do not disconnect/reconnect cables or drive your speakers at maximum during switching. Keep a small log, e.g. `TRIAL_RESULTS.tsv`.

You can inspect or change parameters manually if preferred:

```bash
cat /sys/module/snd_virtuoso/parameters/stx_antipop_pre_ms
cat /sys/module/snd_virtuoso/parameters/stx_antipop_post_ms
cat /sys/module/snd_virtuoso/parameters/stx_relay_antipop
```

## Step 5. Undo completely

At any point:

```bash
./stxctl.sh off              # turn the feature off without unloading
./restore-stock.sh           # unload trial, reload distro module
```

Or just **reboot**: the trial module was loaded with `insmod` and never installed on disk. If the module is busy and cannot be unloaded, the script leaves it loaded but disables experimental protection; close audio applications and retry. On the next reboot, the installed stock module will load normally.

## Tests

```bash
python3 build_logic_test.py
bash -n build-module.sh load-trial.sh restore-stock.sh stxctl.sh inspect-system.sh
```

The `logic_test.c` model is mock-only and cannot validate that actual relay clicks or speaker transients have been eliminated. Compile the kernel module against your exact Ubuntu source before trying the hardware.

## After successful physical tests

Only then consider a minimal upstream Linux ALSA patch, with reproducible A/B evidence and focused original-STX subsystem coverage. No Windows proprietary code is included here; the proposed C code is independent.
