# Sundown

A tiny native Windows tray app (Rust, Win32 through `windows-sys`) that sets external monitors' light over DDC/CI and fades it after sunset.

- **Panel** (left-click the tray icon): a day/night arc showing where the sun or moon is now, one **Light** slider with Min/25%/50%/75%/Max presets, and the switch for automatic changes. **Settings** inside the panel: day light, night light, when the fade starts, how long it takes, Start with Windows, Exit.
- **One light scale:** dimming lowers brightness first, then contrast once brightness is at 0, so it can go darker than the monitor's own minimum.
- **Smooth evening fade:** day light from sunrise; from sunset + 30 min it glides down to the night light over 90 minutes, one step at a time, so you never see a jump.
- **Manual wins, visibly:** move the light by hand and the schedule pauses until its next event; the panel says "Paused until 07:51 · Resume now".
- **Location from Windows,** the same service Night light uses. Cached in `location.cache` and checked again daily.
- **Shortcuts** (default `Ctrl+Alt+Win`): `Up`/`Down` change the light by 5% and show a small popup, `A` turns automatic on/off.

Settings live in `settings.json` next to the exe. The app writes it; you never need to edit it. To pin a location by hand, set `latitude` and `longitude`.

## Use

```powershell
cargo build --release
target\release\sundown.exe install  # copies to %LOCALAPPDATA%\Programs\Sundown and starts it
sundown.exe status                  # light, sunrise/sunset, today's schedule
sundown.exe light 30                # set the light to 30 %
sundown.exe set b=0 c=35            # raw brightness/contrast
sundown.exe locate                  # ask Windows for the location now
```

Running `install` again from a new build replaces the running copy and keeps your settings.

Idle footprint: about 3 MB private memory, a 15-second schedule check, and a ~420 KB executable.

## Code layout

Each module has one job and a small interface. Run `cargo test` for the unit tests.

| Module | Job |
|---|---|
| `app` | The app's state and behaviour: takes `Action`s, produces the `View` the windows draw. No window code. |
| `schedule` | Today's day/fade/night plan, and the `Autopilot` that follows it and pauses after manual changes. |
| `light` | The single 0–100% light scale ↔ monitor brightness and contrast. |
| `config` | `settings.json`: load, check and save. |
| `ddc` | DDC/CI monitor access on one worker thread. |
| `sun`, `location` | Sunrise/sunset math; the Windows location service with a cache. |
| `tray` | Hidden window: tray icon, right-click menu, timers, message routing. |
| `panel` | The left-click panel: `layout` (geometry, hit-testing), `paint` (drawing), window and input. |
| `osd` | The shortcut popup. |
| `hotkeys`, `autostart`, `theme`, `win` | Shortcuts, the Run registry value, dark menus, small Win32 helpers. |
| `draw`, `icon`, `svg` | Software drawing, the icons, and the SVG path flattening the Lucide icons use. |

## Licence

MIT. See [LICENSE](LICENSE). The outline icons are from [Lucide](https://lucide.dev) (ISC).
