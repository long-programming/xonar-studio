# Xonar Studio 0.2.0

Xonar Studio pairs live Essence STX hardware settings and status with an offline control simulator. Kubuntu 26.04 on x86-64 is the tested binary platform. The panel uses Plasma 6, Qt 6, Kirigami, the session bus and the system audio libraries. The package contains the panel, diagnostic CLI, desktop launcher, an example headphone profile, the panel verifier and the GPL license.

## Open the release

Download the amd64 Debian package and `SHA256SUMS` from the [0.2.0 release](https://github.com/long-programming/xonar-studio/releases/tag/v0.2.0). In the download directory, verify the checksum and extract the package to run it as your desktop user on a system with the runtime dependencies installed.

```sh
sha256sum --check --ignore-missing SHA256SUMS
dpkg-deb -x xonar-studio_0.2.0_amd64.deb xonar-0.2
./xonar-0.2/usr/bin/xonar-studio --mock
./xonar-0.2/usr/bin/xonarctl report --mock --json
```

Running `xonar-studio` with no arguments opens the live panel. Choose **Hardware settings…** for DAC and capture controls, driver defaults and per-jack headphone gain preferences. KDE selects the output and retains the volume for each route. The mock and live windows use separate D-Bus names. An installed desktop entry opens live status from the application menu and offers **Open offline mock** as a secondary action. Close the window or choose **Quit** in the tray to end a session. The package has no installer scripts, services or kernel modules.

## Verify the installed panel

The panel verifier checks the AT-SPI accessibility connection before opening a verification window. An unavailable bus or desktop reports a skip and exits with status 77. Exit status 0 means the requested check passed.

With the per-user installation, run the following from a graphical session. The first command tests a mock fixture. The second compares the visible live panel with a read-only hardware snapshot.

```sh
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
~/.local/share/xonar-studio/scripts/verify-panel.py ~/.local/bin/xonar-studio
~/.local/share/xonar-studio/scripts/verify-panel.py ~/.local/bin/xonar-studio --live
```

For a system package, use the corresponding paths under `/usr/share` and `/usr/bin`. Unattended runs can use a private Xvfb display, session bus and accessibility bus.

## Create and reuse a profile

1. Open **Mock controls… → Output → Profiles and limits…**. Enter a name, select the front or rear headphone socket and choose the gain band explicitly. Nominal impedance is optional metadata. The gain setting in the example is the lowest simulated band.
2. Set separate speaker, rear-headphone and front-headphone DAC ceilings, in 0.5 dB steps. **Apply limits only** enforces them on the current mock card without selecting a headphone socket. Raising a ceiling preserves each channel’s quieter starting level.
3. **Save profile** stores the draft in your user library. Select a saved name to edit it. Saving under a new name keeps the original. **Remove…** asks before deleting a saved entry.
4. **Apply profile** performs a muted route and gain change, checks both channels and commits the new ceilings. The master finishes muted. Close the editor and choose **Unmute master** when ready. The Output tab shows the current effective ceiling and the applied profile name.
5. **Export…** writes the current draft to JSON. You can replace an existing valid headphone profile after confirming the overwrite. **Import…** opens one file for review. Choose **Save profile** to keep it in the library or **Apply profile** to use it in the current simulation. The sample is at `usr/share/xonar-studio/examples/hd598-mock.json` in the extracted package.

The library lives at `$XDG_DATA_HOME/xonar-studio/headphone-profiles.json`, normally under `~/.local/share`. Only explicit library edits write it. Starting a session reads the original fixture values and uses the built-in ceilings. Saved profiles never apply themselves. The Linux observer has no profile writer.

## Levels and interruptions

The simulated DAC ranges from −60 to 0 dB. For every guarded restore, each channel is bounded by its initial level, the destination’s configured limit and its built-in ceiling. The built-in ceiling is −20 dB for speakers and −30, −35, −40 or −45 dB for the four ascending headphone gain bands. These are digital attenuation values. Acoustic SPL needs separate voltage and headphone sensitivity calibration.

**Cancel change**, **Mute master**, closing the editor or a failed readback discards the pending profile and leaves a locally interrupted transition muted. The simulator retains the last observed mixer values and previously committed limits. An externally replaced fixture supplies its own mute and level readings. Previously committed limits carry forward for the same verified card and constrain the next explicit operation. A new session, removal or identity change resets that policy. External replacement clears the applied-profile label. The editor must be reopened to apply a draft to the changed source.

## File format

One portable JSON document holds one schema-v1 profile. The required keys are `schema_version` (1), `device` (`xonar-essence-stx`), `name`, `output` (`Headphones` or `FP Headphones`), `gain` (one of the four driver labels) and `limits_cdb`. The three limit keys are `speakers`, `rear_headphones` and `front_headphones`. Each is an integer from −6000 through 0 divisible by 50. The optional `impedance_ohms` is a positive integer up to 10000. Names contain 1–80 UTF-8 bytes. The importer rejects unknown versions, unknown fields, incompatible cards and malformed values before changing the draft, library or mixer. Portable documents are limited to 16 KiB. The local library holds up to 128 entries.

## Release scope

Live status includes observed ALSA mixer and PCM information, PipeWire graph state, Plasma tray status and a read-only D-Bus interface. The live editor can apply DAC and capture settings and recall a saved gain band when KDE switches headphone jacks. Guarded output switching from within Xonar Studio, master mute, monitoring and portable profiles run in the offline backend. [Hardware settings and gain recall](hardware-settings.md)
