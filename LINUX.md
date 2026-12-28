# Plan: Arrodes on Linux

Written 2026-12-28, from commit `240bb4a`. Main target: Ubuntu 26.04 with GNOME 50. Second: Ubuntu 24.04 with GNOME 46.

## Goal

The same work as on Windows: press Ctrl+Shift+1, pick a region, move it, draw, type, copy or save. Then video.
Where GNOME forbids something, the app says so or leaves the control out. It never fails silently.

## What is there already

- `arrodes-core`, `arrodes-common` and the interface build on Linux; their tests pass on Ubuntu 24.04 (340).
- Ready to reuse from `arrodes-common`: drawing on pictures (`easel`), sound mixing (`mixer`), cutting (`cutter`), folders,
  settings file, the page for browser tabs (`tab`).
- Missing: a backend. `main.rs` prints a line and exits. The Windows backend is about 5,800 lines, more than half of it for
  recording and films.

## What GNOME allows

GNOME 50 has only Wayland sessions. An app sees the screen only through the system's "portals".

| Need | On GNOME | Source |
|---|---|---|
| Picture of the screen | Screenshot portal. Returns a picture file; the system may ask for permission | [1] |
| Video of a screen or window | ScreenCast portal and PipeWire. The system shows its own chooser; the choice can be remembered | [2] |
| Global hotkeys | GlobalShortcuts portal, in GNOME since 48, so not on Ubuntu 24.04. The app proposes a key, the person can change it | [3][4] |
| Name of the app for the portals | An installed `.desktop` file with the same name as the app id | [5] |
| Bar that stays on top, at a place we choose | No layer-shell on GNOME; an ordinary Wayland window has no request for it | [6] |
| List of other windows, place of the pointer | No portal for it found | |
| Keys and clicks in other apps | No portal for merely listening found | |
| Keeping our windows out of a video | No way found | |

## What will differ from Windows

| Feature | Linux |
|---|---|
| Region: pick, move, resize, draw, type, copy, save | Same |
| Whole screen, several monitors | Same goal; depends on test 3 below |
| Hover a window to pick it | Not possible. The system's own window picker instead, where the portal has it |
| Hotkeys | 26.04: from the app. 24.04: the person adds one in GNOME Settings that runs `arrodes --region` |
| Recording a screen, a region, a window | Yes. The region is cut out of the screen's stream |
| Recording bar | Would be in the video. It hides; stopping goes by hotkey, tray or starting the app again. Better if test 4 succeeds |
| Editor, Join pictures, library, settings | Same |
| Keys and clicks in the video, zoom that follows clicks | Left out |
| Drawing on the screen while recording, floating face | Left out at first; the face can still be put into the video itself |
| Browser tab | Later; the browser does the capture, so it can probably be reused |

## Stage 0: small tests first (thrown away afterwards)

These answers can change the plan, so no backend code before them. They need a real GNOME desktop: WSL shows windows, but has no
GNOME and no portals. Use a virtual machine with 26.04 and one with 24.04, and a real Ubuntu PC for speed and several monitors.

1. **Screenshot**: time from the call to the picture; is permission asked once or every time; does one picture hold all
   monitors, and in which size with 125% scaling?
2. **Hotkey**: does Ctrl+Shift+1 arrive while another app is in front, and does our window then come to the front?
3. **Full screen on every monitor**: GPUI asks for full screen without naming a monitor (`toplevel.set_fullscreen(None)`), so the
   system chooses. Can each monitor get its own pick window? If not: only the current monitor at first, and a request to GPUI.
4. **X11 mode**: run the app's windows through XWayland, which GNOME 50 keeps. X11 windows may be able to choose their place and
   stay on top. Check also sharpness at 125%, typing Vietnamese, and speed.
5. **Encoder**: record 1080p at 60 for 5 minutes with each available H.264 encoder; count lost frames, look at sharpness.
6. **Tray**: does the icon show on a fresh Ubuntu? If not, starting the app again must be enough to reach everything.

**Done when** each test has a written answer. **Stop and talk** if a screenshot asks for permission every time, or takes longer
than about half a second.

## Stage 1: pictures (the first version to use)

New crate `crates/arrodes-linux`, built like `arrodes-windows`: one adapter for each port, empty on other systems.

1. **The start**: `main.rs` starts the shared part on both systems; the backend gives `system()`, the shell, folders and
   `FirstCopy` (a D-Bus name). New arguments such as `--region`, sent to the running copy.
2. **Screen**: Screenshot portal; monitors with place and scale. The picture is matched to the monitors.
   `windows`, `programs` and `front_title` answer nothing.
3. **Pointer unknown**: the pick screen waits for its first mouse event instead of asking the system.
4. **Clipboard**: picture, files, text. It must still hold the picture after the window closes.
5. **Files**: save, load, open, show in folder, bin. Dragging files out comes later.
6. **Shell**: GlobalShortcuts portal, tray icon. The settings page shows the key the system gave.
7. **Capabilities**: true answers for each. Some screens don't ask yet: the bar, picking a window, and hotkeys in the settings.
   Fix these with use cases in which the pretend `Machine` lacks the ability.
8. **Window frame**: the 20 px shadow round windows on Linux moved the region screen against the mouse in the trial.
   Correct it, with a test.
9. **Package**: `.deb` with program, `.desktop` file and icon. The portals need the `.desktop` file.

**Done when**, on both Ubuntu versions: hotkey, pick, move, resize, draw, type, copy into another app, save; the saved picture has
exactly the picked pixels at 100% and 125%; picking keeps about 60 frames a second.

## Stage 2: videos and the editor

1. **Films** first, because the editor needs it and it can be tested without a desktop: length, frames, export at 24/30/60,
   GIF, sound, joining. The even-steps and sharpness tests of the Windows backend are written again for this one.
2. **Recorder**: ScreenCast portal, PipeWire, region cut out, pointer in the picture, pause, changing the frame rate.
3. **Sound**: microphone and the sound of the system through PipeWire, mixed with `mixer`.
4. **Bar while recording**, as test 4 allows.
5. **Webcam** in the video.

**Done when** a 5-minute 1080p recording at 24, 30 and 60 has the right count of frames, sound within 50 ms of the picture, and
opens in the editor and exports.

## Stage 3: the rest

Last moments, dragging files out, browser tabs, KDE. Each only if someone needs it.

## Libraries

| For | Choice | Why |
|---|---|---|
| Portals | `ashpd` (MIT) | GPUI brings it in already; use its version, 0.13, not a second one |
| Video and sound | GStreamer (`gstreamer` 0.25, MIT/Apache) | One library for PipeWire, encoding, reading and sound; replaces what Media Foundation does on Windows |
| Tray | `ksni` | Its licence, Unlicense, is not in `deny.toml` yet: a decision |

**H.264.** On 26.04 the plugins with OpenH264 (`plugins-bad`) and x264 (`plugins-ugly`) are in Ubuntu's `universe`; the PipeWire
plugin is in `main` [7]. The `.deb` names what it needs and we ship no encoder. OpenH264 writes only the simple "Constrained
Baseline" form [8], so files are larger at the same sharpness. Cisco pays the patent fees only for its own ready-made file, not
for a build of the source [9]. Proposed order: encoder of the graphics card, then x264, then OpenH264; test 5 decides. x264 is
GPL: whether the package may ask for it needs a look before release.

## Tests

- The gate stays as it is and gets the new crate: clippy and tests on Linux. `flake.nix` gets GStreamer and PipeWire.
- `cargo run -p arrodes-linux --example check` tries the real backend on a desktop, as on Windows.
- By hand on the two virtual machines and one real PC with two monitors, before each stage counts as done.
- Windows: all tests again after `main.rs` and the capability questions change.

## Risks

| Risk | Answer |
|---|---|
| GNOME asks for permission each time | Test 1, before anything is built |
| No own window on every monitor | Current monitor first; ask GPUI for the rest |
| The recording bar is in the video | Hide it; test 4 may give something better |
| A virtual machine says little about speed | Speed only counts on a real PC |
| GNOME changes the portals | Only `arrodes-linux` knows them |

## Decisions

1. Ubuntu 26.04 as the main target, 24.04 with a hotkey set by hand. *Proposed: yes.*
2. Pictures first, videos second. *Proposed: yes; it is useful early and much smaller.*
3. Changed screens (hotkeys in the settings, permission missing, picking without windows) are drawn and approved after stage 0.
4. A `.deb` first; Flatpak or others only on demand.

## Sources

1. https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html
2. https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
3. https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
4. https://raw.githubusercontent.com/GNOME/xdg-desktop-portal-gnome/main/NEWS
5. https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html
6. https://github.com/wmww/gtk4-layer-shell and https://wayland.app/protocols/wlr-layer-shell-unstable-v1
7. https://packages.ubuntu.com/resolute/gstreamer1.0-plugins-bad, `-ugly`, and `gstreamer1.0-pipewire`
8. https://github.com/cisco/openh264
9. https://www.openh264.org/faq.html
