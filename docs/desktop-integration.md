# Plasma tray and session D-Bus

Start `xonar-studio` for live readings or `xonar-studio --mock` for the offline fixture. Each running panel registers a hardware item in the Plasma system tray. The tooltip shows the card ID, analog output, desktop volume when available, and any active hardware or desktop mute. Mock items include “(Mock)” in the title.

Choose **Hide panel** to keep the readings available with the window hidden. Click the item or choose **Show panel** to restore the window. **Quit** and the window’s close button end the process and release its bus name and tray item. A hidden panel reopens if the tray watcher disappears. When the watcher returns, the panel registers again. Plasma controls the placement of tray items.

## Read status on the session bus

The live service is `org.xonarstudio.Studio`. The bundled and file-backed mocks both use `org.xonarstudio.Studio.Mock`. One instance of each can run concurrently. A second instance of the same source exits with a diagnostic. The D-Bus endpoint exists while the panel runs, including when its window is hidden.

Both services expose `org.xonarstudio.Studio.Status1` at `/org/xonarstudio/Studio/Status`. All five properties are read-only. Use standard D-Bus introspection and `org.freedesktop.DBus.Properties.Get` or `GetAll`. Queries read a cached snapshot.

| Property | D-Bus type | Value |
|---|---|---|
| `Source` | `s` | `live` or `mock` |
| `Revision` | `t` | Unsigned 64-bit counter, initially zero. Increments once for each distinct snapshot published by this process. |
| `State` | `s` | `starting` before the first result, `ready` for cards without reported errors, `no-device` for an empty successful read, `partial` for cards with reported errors, or `unavailable` for errors without cards |
| `CardIds` | `as` | ALSA IDs of the STX cards in the snapshot |
| `SnapshotJson` | `s` | UTF-8 JSON string with the same schema as `xonar-studio --snapshot`. The mock endpoint includes in-memory control changes for its running panel. The one-shot command reads the original fixture. It starts as `{}`. The `cards` array includes PCI slots, hardware status, and session readings. The `errors` array carries diagnostics. |

Each card’s `filter` and `deemphasis` report its DAC settings. Under `inputMonitors`, the `analog` and `digital` objects each contain `enabled` and `levelCdb`. A level of −600 means −6 dB. The monitor values are independent of desktop sink mute and volume. [Mock DAC and monitor controls](mock-controls.md)

For example, read the current live state and monitor subsequent updates from a terminal in the same desktop session.

```sh
busctl --user get-property org.xonarstudio.Studio /org/xonarstudio/Studio/Status \
  org.xonarstudio.Studio.Status1 State
gdbus monitor --session --dest org.xonarstudio.Studio \
  --object-path /org/xonarstudio/Studio/Status
```

A `PropertiesChanged` signal carries `Revision` and `SnapshotJson` together, plus `State` and `CardIds` when they change. To follow continuously, subscribe first, read `GetAll`, and apply only newer revisions from the same owner. On `NameOwnerChanged`, discard the old revision and seed from the new owner. Tray activation and menu commands affect only the panel window and process. [Qt D-Bus adaptors](https://doc.qt.io/qt-6/qdbusabstractadaptor.html) · [KStatusNotifierItem](https://api.kde.org/kstatusnotifieritem.html) · [D-Bus Properties](https://dbus.freedesktop.org/doc/dbus-specification.html#standard-interfaces-properties)

## Verification on chupacabra

The release was exercised on an isolated X11 display using the running Plasma 6 session’s StatusNotifierWatcher. The mock and the physical STX registered at the same time. Each endpoint’s JSON matched its own independent snapshot read. All five property writes were rejected. Window visibility was checked after Hide, primary activation and Show. Quit removed each item and released its name. Closing the window also exited the process.

With the window hidden, the file-backed mock supplied output, mute and asymmetric volume changes. The test client received the standard tray icon and tooltip signals as well as the D-Bus snapshot revision. Both the status API and the tray followed the transition from speakers to rear headphones. Invalid input and card removal cleared the previous readings. Replaying the same report preserved its revision. On a private test bus, stopping the watcher while the panel was hidden restored its window. Restarting the watcher registered the item again. With the entire session bus unavailable at startup, the standalone mock window still opened and closed.

The physical STX at `0000:02:04.0` reported speakers, −41.5 dB per hardware channel, a 20% unmuted desktop sink and a 48 kHz graph. A separate live instance pointed at an absent test graph socket kept the card and reported partial status. The live process and its descendants opened only `/dev/snd/controlC0` among sound devices, always read-only. The sound ioctls queried card and control state and subscribed to events. The mock trace contained zero sound-device opens and zero PipeWire connections. The projected live snapshots before and after matched byte for byte. The loaded driver’s build ID was `549c5a38d769b767c9b47c6e9b851ae50d4152dc`, with its anti-pop delays at 100/100 ms.

Formatting, all-target Clippy and the workspace tests passed locally with the desktop feature enabled. Two release builds in separate target directories produced identical executables, SHA-256 `acd7996c3b02eb70a8140831565152e335881d959c871bce10f0452a1f4c2e28`.

## Run the integration checks

The test client uses Python 3, dbus-python, PyGObject and `xwininfo`. On a machine with Xvfb and the desktop runtime packages, the first command starts its own bus and tray watcher and requires only the mock. The second uses the current session's running Plasma watcher and the physical STX. Both use a temporary X display. Close any previously running panel of the source under test so the test can own its service name.

```sh
QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=software xvfb-run -a \
  scripts/verify-desktop.py target/release/xonar-studio --isolated
QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=software xvfb-run -a \
  scripts/verify-desktop.py target/release/xonar-studio --live
```
