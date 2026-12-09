# Version-check correction (v2; 2026-11-27)

In Ubuntu 26.04, a kernel with `uname -r` `7.0.0-44-generic` can have source Makefile version `7.0.14`. The former is the Ubuntu ABI name; the latter is the upstream kernel source patchlevel. They need not be literally equal.

The first build script rejected this mismatch *before* evaluating exact Debian/Ubuntu source package metadata, which was incorrect.

This version checks the upstream **major.minor** series for sanity and **requires** exact `debian.master/changelog` source version equality with the installed `linux-image-unsigned-$KREL`, `linux-image-$KREL`, or `linux-modules-$KREL` package version. Without verifiable matching metadata, it fails closed and reports the missing versions. It retains the original untouched-source, scratch-copy, vermagic, and temporary-load requirements.

After extracting v2 in your home directory, use:

```bash
cd ~/xonar_stx_live_antipop_trial
./build-module.sh ~/src/xonar-kernel/linux-7.0.0
```

For inspection without modification:

```bash
head -n 1 ~/src/xonar-kernel/linux-7.0.0/debian.master/changelog
dpkg-query -W -f='${Package} ${Version}\n' "linux-modules-$(uname -r)"
```

The source metadata for `7.0.0-44-generic` should be `7.0.0-44.44` when the installed kernel package revision is `7.0.0-44.44`. Do not override a genuine mismatch.
