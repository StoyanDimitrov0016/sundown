# Sundown

Your monitor's own buttons can't go darker than brightness 0, and changing it every evening by hand gets old. Sundown is a tiny Windows tray app that does both for you. It sets an external monitor's light over DDC/CI, the same channel the monitor's buttons use, and fades it down after sunset.

<p align="center">
  <img src="docs/main-dark.png" width="360" alt="The panel: the sun's path between sunrise and sunset, the Light slider with presets, and the automatic switch">
  &nbsp;
  <img src="docs/settings-dark.png" width="360" alt="Settings: the day and night light levels, when each fade starts and how long it takes">
</p>

It's a small native Rust program: no browser engine, runtime or background service. At idle it uses about 5 MB of memory and checks the schedule every 15 seconds. The executable is about 1.5 MB.

## What it does

- **Darker than 0.** Dimming lowers brightness first. Once brightness is at 0, it lowers contrast too, so one Light scale goes below the monitor's own minimum.
- **Smooth fades, both ways.** After sunset the light glides down to night light; at sunrise it glides back up to day light. The steps are too small to notice. In Settings, Day and Night each have their own light level, start time and fade length.
- **Manual wins.** Change the light by hand and the schedule pauses until its next change. The panel says "Paused until 07:51 · Resume now".
- **Sunset where you are.** It gets the location from Windows, the same service Night light uses. No network calls.
- **Shortcuts.** `Ctrl+Alt+Win` with `↑` / `↓` changes the light by 5%, and `A` turns automatic on or off.
- **Light or dark.** The panel follows Windows' app mode (*Settings → Personalization → Colors*), and switches when you do.

<p align="center">
  <img src="docs/main-light.png" width="360" alt="The panel in the light theme">
  &nbsp;
  <img src="docs/settings-light.png" width="360" alt="Settings in the light theme">
</p>

Left-click the tray icon, or open **Sundown** from the Start menu or search, for the panel. Right-click the tray icon for:
- **Open when Windows starts**
- **Diagnostic report**
- **Exit**

## Requirements

- Windows 10 or 11.
- A monitor with **DDC/CI** turned on in its on-screen menu. Most external monitors have it. Laptop panels don't support it.
- For automatic dimming: location turned on in Windows (*Settings → Privacy & security → Location*). Or set `latitude` and `longitude` in `settings.json` yourself.

## Install

You need [Rust](https://rustup.rs) with the default MSVC toolchain on Windows (its Visual Studio Build Tools include the resource compiler that embeds the icon).

```powershell
cargo build --release
target\release\sundown.exe install
```

`install` copies the app to `%LOCALAPPDATA%\Programs\Sundown`, adds **Sundown** to the Start menu, turns on **Open when Windows starts** (so the fade keeps working after a restart) and starts it. Running it again from a newer build replaces the running copy and keeps your settings, including start-up if you turned it off.

The same exe also works from a terminal:

```powershell
sundown.exe status     # light, sunrise/sunset, today's plan
sundown.exe light 30   # set the light to 30%
sundown.exe set b=0 c=35  # raw brightness / contrast
sundown.exe locate     # ask Windows for the location now
sundown.exe report     # print the diagnostic report
```

## Files

Everything lives next to the exe:

| File | What |
|---|---|
| `settings.json` | Your settings. The app writes it, so you never have to edit it. |
| `location.cache` | The last location from Windows, so start-up doesn't wait for it. |
| `sundown.log` | One line per problem, with time. It stays under 64 KB. |
| `sundown-report.txt` | Written by **Diagnostic report**. |

## When something goes wrong

Problems the app knows about show as a highlighted card at the bottom of the panel, in plain words. Click it for the diagnostic report. They are:
- no monitor answered over DDC/CI
- `settings.json` can't be read or saved
- the start-up entry can't be changed
- a shortcut is taken by another app

For anything else, right-click the tray icon and choose **Diagnostic report**. It opens a text file with what's needed to understand the problem:
- the app and Windows versions
- what each monitor answered
- your settings
- the current problems
- the recent log

It leaves out your location and your Windows user name, so it's safe to paste into an issue, or to give to a coding agent.

## Code layout

The core is plain Rust that never calls Windows and is covered by `cargo test`. Everything that talks to Windows sits behind `platform/`.

| Module | Job |
|---|---|
| `app` | State and behaviour: takes `Action`s, produces the `View` the windows draw. |
| `schedule` | Today's day / fade / night plan, and the `Autopilot` that follows it and pauses after manual changes. |
| `light` | The single 0–100% light scale ↔ monitor brightness and contrast. |
| `sun` | Sunrise and sunset in local time (the astronomy is the `sunrise` crate's). |
| `config` | `settings.json`: load, check and save. |
| `problems`, `report` | The closed list of things that can go wrong, the log, and the diagnostic report. |
| `platform/` | Windows: `monitor` (DDC/CI worker thread), `startup` (Run key), `location`, `hotkeys`, `theme` (light or dark), `shell`, `clock`. |
| `tray`, `panel`, `osd` | The windows: tray icon and menu, the panel (`layout`, `paint`, input), the shortcut popup. |
| `draw`, `icon`, `assets/icons/` | Shapes drawn with tiny-skia, icons (SVG files, Lucide plus a sun and a moon) drawn with resvg, text with GDI. |
| `build.rs`, `assets/`, `app_icon` | The app icon and version details: `app_icon` draws the sunset tile into `assets/sundown.ico` (rendered from `assets/sundown.svg`; a test keeps them in sync) and `build.rs` embeds `assets/sundown.rc` with embed-resource. |

`docs/screenshots.ps1` regenerates the four screenshots from the installed app, in both themes (it starts the app with `SUNDOWN_THEME=dark` or `light`, which overrides the Windows setting).

## Licence

MIT. See [LICENSE](LICENSE). The outline icons are from [Lucide](https://lucide.dev) (ISC).
