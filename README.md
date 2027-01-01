# Vanta Voice

A Windows soundboard. Your microphone and your sounds go into a virtual microphone that any app can use. It can also change your voice on the way, save the last 30 seconds you heard, and record.

## Download

Get `VantaVoice-Setup` from [Releases](https://github.com/szvre/vanta-voice/releases/latest). It needs 64-bit Windows 10 or 11.

1. The installer is not code-signed, so Windows may say "Windows protected your PC". Click **More info**, then **Run anyway**.
2. On first start Vanta Voice offers to install its virtual microphone, VB-CABLE by VB-Audio. That needs administrator permission and sometimes a restart.
3. In Discord or your game, choose **CABLE Output** as the microphone.

Versions up to 1.4.0 were also a voice changer with preset and AI voices. That was taken out in 1.5.0.

## Parts

| Folder | What it does |
| --- | --- |
| `crates/dsp` | Sound processing: pitch (`chain.rs`), noise and echo removal, clearer voice, levels. No Windows code. |
| `crates/engine` | WASAPI microphone and outputs, soundboard mixing, instant replay, recording, file formats. |
| `app` | The program: window, tray, shortcuts, pop-ups over games (`overlay.rs`), saved data, driver setup, updates. |
| `app/starter` | The 12 recordings a new soundboard starts with, all CC0 (`SOURCES.md`). `tools/sounds.mjs` trims and levels them, `crates/engine/examples/pack.rs` turns them into MP3. |
| `ui` | The interface (Preact, TypeScript). Embedded in the program. |
| `installer`, `tools` | Icon, NSIS installer, build and test scripts. |

Threads: the microphone clock drives one real-time audio thread. Each output has its own thread and corrects clock drift. The interface only sends messages and reads atomics, so it can never hold up audio. With the window closed, the browser processes are gone and only the engine stays.

Instant replay listens to every program except this one (WASAPI process loopback, exclude mode), so "Hear myself" never ends up in it; soundboard sounds are added separately. Windows versions before 2004 fall back to the output device. Recordings over 15 minutes are played in parts (`Listen` in `app/src/ipc.rs`).

**Add from Medal** reads the clip list Medal keeps on the same PC (`app/src/medal.rs`, a temporary copy of its database) and saves the chosen part as sound only. Nothing is uploaded, and links to medal.tv are not supported.

If voice chat cuts sounds out, turn off its own noise suppression and automatic sensitivity. Vanta Voice itself asks Windows not to turn it down during calls.

Shortcuts use Raw Input. When another program has reserved a combination (NVIDIA Overlay takes Ctrl+Alt+R and Ctrl+Alt+M), Windows only delivers its release, so `hotkeys.rs` acts on that and the interface shows a warning.

Checks: `crates/engine/examples/heard.rs` (what is captured) and `files.rs` (what is saved).

## Build

Needs Rust (`x86_64-pc-windows-gnu`), MinGW-w64, Node and NSIS.

    tools/build.sh          # installer and zip in dist/, ready to share
    cargo test -p vv-dsp -p vv-engine -p vanta-voice

`tools/build.sh` also runs the interface build and writes `app/src/bundle.rs`, which `cargo` needs.

To test without touching your own settings, set `VANTA_VOICE_DATA` to an empty folder. A build with `--features uitest` opens a debugging port given in `VANTA_VOICE_DEBUG`, which `tools/drive.mjs` uses to click through the window. Release builds do not contain it.

The `testmic` and `uitest` features never let a test reach the virtual microphone.

## Testing the installer

Its uninstaller deletes the real desktop and Start menu shortcuts. If Vanta Voice is installed on the PC, test a copy of `installer.nsi` with other shortcut and registry names.

## Updates

Set `VANTA_VOICE_UPDATE_URL` while building to an https address with
`{"version":"1.2.0","url":"https://…/setup.exe","sha256":"…","notes":"…"}`. Without it the update button is hidden.

## Limits

- Windows only lets a kernel driver create a microphone. Vanta Voice uses VB-CABLE by VB-Audio (donationware), which it downloads from VB-Audio when asked.
- Shortcuts do not arrive while a program running as administrator is in front, unless Vanta Voice runs as administrator too.
- The noise gate also listens to the treble (`Gate::soft`), so that a soft first "h" opens it. Test with `crates/dsp/examples/onset.rs`.

## Sharing

Give people `dist/VantaVoice-Setup-<version>.zip` (or the `.exe`). It installs without administrator rights, fetches Microsoft's WebView2 Runtime if the PC lacks it, and upgrades an existing copy. The build stops if the program contains this PC's user name. The installer is not code-signed, so SmartScreen shows a warning until it is.
