# Mixer for TOPPING E2x2 OTG

[한국어](README.md) | **English** | [日本語](README.ja.md)

A Windows mixer for the **TOPPING E2x2 OTG** audio interface. Mix A to D, inputs, outputs, loopbacks and level meters are on one screen. No Stream Deck is needed.

This is not an official TOPPING program.

## What you need

- Windows 11 (not tested on Windows 10)
- A TOPPING E2x2 OTG with the **official TOPPING driver** (the driver is not changed)
- **One workspace saved in the TOPPING app.** The device does not report its current values, so the first ones come from a workspace.

## Install

1. Run `Mixer for TOPPING E2x2 OTG_<version>_x64-setup.exe`. No administrator rights are needed.
2. The installer is not signed, so "Windows protected your PC" may appear. If you got the file from a source you trust, click **More info** → **Run anyway**.

## First use

1. Open the TOPPING app, save a workspace and close the app. Skip this if you already have one.
2. Start **Mixer for TOPPING E2x2 OTG** from the Start menu. It reads the workspace and **sends its values to the device.**
3. To use another workspace, pick it at the top and press **Load**.

While the TOPPING app is running, its values and the mixer's can differ. It is best to keep the app closed.

## How to use it

- Double-click a fader for 0 dB. Click the dB number to type a value or to change Pan, LINK, solo and phase.
- **48V** asks first: press it again within 4 seconds to turn it on.
- Changes are saved on this computer after one second. When the interface is turned off and on, it gets the last values again. Starting the TOPPING app, or changing something in it, brings the app's values.
- **Save** writes the current values to a workspace file and stores them on the interface.
- **Edit names** changes names and hides what you do not use. Hiding does not change the sound. Except for the Mix names, the names are shared with the TOPPING app.

### Tray

After its window closes, the program stays in the tray at the right of the taskbar. **Left-click** the icon to open the window; **right-click** it for **Quit**. A first install turns on **Start with Windows**, so the program starts in the tray without a window each time Windows starts. Turn it off in **Settings** if you do not want that; installing a newer version over it keeps your choice.

### In OBS

1. In the mixer's **Settings**, press **Copy** beside **Address for OBS docks**. The default is `http://127.0.0.1:8757/`.
2. In OBS, open **Docks** → **Custom Browser Docks** and paste the address.

The mixer program must be running. The address works on this computer only. If another program uses it, change the port number in the settings and update the address in OBS.

### Block the TOPPING app

When on, the TOPPING app is closed whenever it starts and does not start with Windows. Off by default.

> ⚠ **Before a firmware update, always press Allow for now.** If the app is closed during an update, the interface can be damaged.

## Together with the Stream Deck plugin

While the [Controller for TOPPING E2x2 OTG](https://github.com/KimTaehan0822/streamdeck-TOPPING-E2x2-OTG-Controller) plugin runs, the mixer leaves the device to it and **works together with it.** "Working with the Stream Deck plugin" shows at the top of the window. Changes made in the mixer window or the OBS dock go through the plugin to the device and show on the Stream Deck keys at once, and changes made on Stream Deck show in the mixer window at once. Five seconds after the plugin stops, the mixer goes on with the plugin's last values.

- Working together needs plugin **2.0.0 or later.** With an older one, a notice asks you to update it, and the mixer window cannot change anything until the plugin stops.
- If another program uses the port of the plugin's mixer screen, a notice says the two cannot work together. Change the port in the plugin's settings in Stream Deck.
- The mixer's own settings (language, OBS dock port, start with Windows) are changed by the mixer itself, also while it works with the plugin.
- When the plugin starts, both may have the device open for about a second.
- If the plugin ran while the mixer was closed and nothing was changed in it, the mixer cannot know. It then uses the values saved last.

## Uninstall

1. **If you turned on blocking, turn it off first.** Otherwise the TOPPING app's autostart does not come back.
2. Remove **Mixer for TOPPING E2x2 OTG** in Windows **Settings** → **Apps** → **Installed apps**.

The mixer's settings and last values stay in the `com.haeunga0822.e2x2-mixer` folders in `%APPDATA%` and `%LOCALAPPDATA%`, unless you choose to delete the app data while uninstalling. Workspaces of the TOPPING app are never deleted.

If something goes wrong, the log is `%LOCALAPPDATA%\com.haeunga0822.e2x2-mixer\mixer.log`.

## Build

Needs Rust and Node.

```
cargo test
node --test "ui-tests/*.mjs"
cargo run -p e2x2-core --features fake --example demo
.\build.ps1
```

`demo` shows the screen with a made-up device. For tests on a real device, build with `--features no-48v`, which never sends 48V. After a dependency changes, make the notices again with `cargo about generate about.hbs -o THIRD-PARTY-NOTICES.txt`.

## License

[MIT](LICENSE). The open source used is listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). TOPPING is a trademark of its owner; this program is not affiliated with TOPPING.
