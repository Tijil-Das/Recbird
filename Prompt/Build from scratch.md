# Build prompt: professional Windows window recorder (Rust + Tauri 2)

## 0. Your role and how to work

You are a senior Windows systems engineer and product designer. Build a production-quality, installable Windows screen recorder that specializes in recording ONE chosen window, even when it is unfocused or covered. Take your time. Correctness and long-session stability matter more than speed.

Working rules:
1. Before coding, write `docs/ARCHITECTURE.md` (modules, threading model, data flow, state machine, risks) and a milestone plan.
2. Verify every crate and Windows API against current official docs and use the latest stable versions. Never invent an API. Treat the technical notes below as strong guidance to verify, not as proven fact.
3. Build in the milestone order in section 12. Each milestone must compile, run and pass its checks before the next begins.
4. No stubs, fake data or toggles that do nothing. If something cannot be done on a given Windows version or app, disable the control and say why in the UI.
5. Test on real hardware behavior, and report honestly what you could not test.
6. Ask me only when a decision is irreversible or changes the product. Otherwise choose sensibly and log it in `docs/DECISIONS.md`.

## 1. Stack

- Windows 10 version 2004 (build 19041) or later, and Windows 11. x64.
- Tauri 2, Rust stable, frontend in React + TypeScript + Vite + Tailwind.
- `windows` crate for Win32/WinRT.
- Capture: Windows.Graphics.Capture (WGC). Evaluate the `windows-capture` crate (2.x); use the API directly where the crate limits control.
- Audio: WASAPI (for example the `wasapi` crate), including application (process tree) loopback.
- Encoding: FFmpeg libraries, shared LGPL build, fed with D3D11 textures to NVENC, AMF or Quick Sync with no CPU readback. Fall back to Media Foundation H.264. Put this behind an `Encoder` trait. Document licensing and ship the required notices. Do not use GPL components without asking.
- Tauri plugins as needed: global-shortcut, single-instance, dialog, notification, autostart, store (or your own versioned settings file).
- The capture, audio and encode engine is a separate Rust crate with no Tauri dependency, so it can be tested headless. Frames never cross into the webview.

## 2. Window selection (when "Follow a window" is ON)

Provide all of these:
- A searchable list with live thumbnail, icon, title, process name, PID, size and state.
- "Click to pick": crosshair overlay that highlights the window under the cursor.
- "Pick the last focused window" hotkey.
- Saved rules: match by executable path, window class and title (exact, contains or regex), with priority.
- Auto-rebind: if the window closes and a matching one reopens (new HWND or PID), continue according to the pause/file setting. If several match, ask; never silently record the wrong window.
- Filter out tool, cloaked and invisible windows, with a "show all" switch.
- Optional inclusion of the app's popups and dialogs (IncludeSecondaryWindows where the OS supports it).

When "Follow a window" is OFF: record a full monitor or a user-drawn region.

## 3. Follow modes

Implement exactly two:
1. **Follow window dimensions.** Track size changes live and recreate the capture frame pool when the content size changes. A video stream should not change resolution mid-file, so offer a resize policy: (a) fixed canvas, scale to fit with padding (default; canvas = size at start or a chosen preset), (b) fixed canvas, no upscaling, (c) start a new file after the size has been stable for a short time.
2. **Fixed recording dimension.** Follow the window wherever it goes, but record only a fixed W x H area of it. The user draws the area or types values, and picks an anchor (top-left, center, custom offset relative to the client area). Pad if the window becomes smaller than the area.

Handle per-monitor DPI (Per-Monitor V2), moves between monitors with different scaling, maximize, fullscreen, even-pixel encoder constraints, and crop out invisible DWM frame borders.

## 4. "Extra protection" (anti-minimize), a toggle

Available only when following a window.
- Use `SetWinEventHook` (EVENT_SYSTEM_MINIMIZESTART / END) on a dedicated thread with a message loop.
- Continuously remember the window's placement, maximized state and z-order neighbor (the window directly above it).
- On minimize: restore WITHOUT activating (`SW_SHOWNOACTIVATE` or `SetWindowPlacement`), then put it back below the remembered neighbor with `SWP_NOACTIVATE`. Fall back to `HWND_BOTTOM`. It must not steal focus.
- Restore maximized windows as maximized, testing that this does not activate them.
- During the gap, hold the last good frame and keep audio and timestamps continuous.
- A short flicker is expected. Do NOT inject DLLs or hook the target process.
- Handle Win+D, Win+M, "show desktop", rapid repeated minimizes (back off and notify after repeated fights), elevated targets (explain that this app needs admin rights for them), and windows on other virtual desktops.
- Turning the toggle off, stopping or exiting must stop all interference immediately.

## 5. Covered-window behavior (important)

WGC can capture a covered window, but some apps stop drawing when fully covered. Chrome and other Chromium browsers do this through native window occlusion detection, so video can freeze.
- Detect Chromium-based targets and show a clear warning with fixes: launch with `--disable-features=CalculateNativeWinOcclusion`, or keep part of the window visible. Verify the current flag behavior.
- Offer "Relaunch with this flag" only after explicit confirmation. Never kill a user's app silently.
- Do not report a static window as frozen: a still image is normal.

## 6. Recording modes and controls

- **Silent mode:** no overlay; records in the background. The tray icon still clearly shows recording or paused state.
- **Show-up mode:** small always-on-top, draggable bar with state, elapsed time, file size, fps, dropped frames, audio meters, disk space left, and pause, stop and marker buttons. It never takes focus, is excluded from capture (`SetWindowDisplayAffinity` with `WDA_EXCLUDEFROMCAPTURE`), remembers its position and can collapse.
- Tray: minimize and close-to-tray (configurable), start, pause, resume, stop, open folder, show window, quit. Quitting while recording asks first and finalizes the file.
- Global shortcuts, all rebindable, with defaults: start/stop Ctrl+Alt+R, pause/resume Ctrl+Alt+P, add marker Ctrl+Alt+M, show/hide bar Ctrl+Alt+H, pick window Ctrl+Alt+W.
  - Route every trigger (UI, tray, bar, hotkey) through ONE state machine: Idle, Starting, Recording, Paused, Stopping, Finalizing, Error. Make commands idempotent and debounced.
  - Report a shortcut that failed to register. Give a sound or toast confirmation (optional).

## 7. Pause, files and output

- Toggle: **stitch** (one file; remove paused time and keep timestamps monotonic, audio and video in sync, keyframe on resume) or **separate files** per resume (part001, part002...).
- Output folder picker; filename template with {app}, {title}, {date}, {time}, {part}; sanitize names; never overwrite.
- Formats: MKV (default, safest), MP4 (write crash-resilient fragmented or MKV first, then remux on stop), WebM only when a suitable encoder exists. Codecs: H.264 (default), HEVC and AV1 only when the hardware supports them.
- Optional auto-split by duration or size. Markers saved as chapters and in a sidecar file.

## 8. Quality presets

Detect encoder capabilities and show the real codec, resolution, fps and estimated GB per hour.
- **Low:** 30 fps, scaled down to at most 720p, small files.
- **Medium:** 30 or 60 fps, up to 1080p, balanced.
- **Best:** native resolution with no scaling, up to 60 fps (higher optional), constant-quality rate control at visually lossless levels, highest quality encoder preset that still keeps real time, BT.709 with correct color range, sharp text.
- **Lossless / maximum** (advanced option inside Best): 4:4:4 lossless where the hardware supports it, with a large-file warning. Ordinary 4:2:0 blurs colored text, so never call it lossless.
- Advanced panel: fps, bitrate or quality, encoder, keyframe interval, cursor on/off.

## 9. Audio

Independent toggles and volume: target app only (process tree loopback), system sound, microphone with device picker. Option for separate tracks. Keep A/V in sync using one monotonic clock (QPC), correct drift, insert silence for gaps, survive device unplug or default device change. Check OS support at runtime.

## 10. Performance and reliability (hard requirements)

- Must run for 8+ hours: no memory, handle or GPU resource growth.
- Keep frames on the GPU. Use bounded queues; when overloaded, drop frames and count them, never grow without limit.
- WGC delivers frames only when content changes: produce a constant frame rate output by repeating the last frame on a paced clock.
- Separate threads for capture, encode, mux, audio and window events. UI updates at most about 4 times a second.
- Budget on a mid-range PC with hardware encoding at 1080p60: under about 10% CPU. Measure it.
- Survive: GPU device lost, driver reset, sleep/resume, lock screen, display changes, remote desktop, target hang or close, disk full (stop cleanly while space remains), output drive removed, encoder failure (fall back and say so).
- Prevent system sleep while recording. Recover and repair unfinished files after a crash.
- Structured rotating logs, no screen content in them. "Export diagnostics" button.
- Protected or capture-excluded windows will appear black or unavailable. Detect where possible and say so. Do not try to bypass.

## 11. UI/UX

A real, professional desktop app: clean sidebar layout (Record, Library, Shortcuts, Settings), dark and light themes following the system, consistent spacing and icons, keyboard accessible, clear empty and error states.
- Record page: source picker with live preview, "Follow window" toggle; when on, the two dimension modes and the Extra protection toggle; recording mode (Silent / Show-up); quality; audio; pause behavior; output folder and format; large Start button and live status.
- Dependent controls appear or disable logically, with a one-line reason.
- Lock settings that cannot change mid-recording.
- Library: recordings with thumbnail, duration, size, open, reveal, rename, delete (to Recycle Bin, with confirmation), trim without re-encoding.
- Extras: profiles per app, countdown, scheduled stop (after N minutes), auto-stop when target closes, cursor and click highlight, first-run walkthrough, test recording of 5 seconds, launch at startup (off by default).
- Privacy: fully offline, no telemetry, no accounts.

## 12. Milestones

1. Skeleton: Tauri app, tray, single instance, settings, state machine.
2. Engine: enumerate windows, capture one window, hardware encode to MKV. Prove a covered window records.
3. Picker UI, follow modes, resize and DPI handling.
4. Audio, sync, pause with stitch or split.
5. Extra protection, covered-window warnings.
6. Show-up bar, global shortcuts, silent mode.
7. Quality presets, formats, crash recovery, library.
8. Hardening, installer, docs.

## 13. Acceptance tests

- Covered, unfocused, moved across monitors, resized continuously: recording stays correct.
- Minimize with protection on (button, Win+D, app's own minimize): window returns behind other windows, focus unchanged, file continuous.
- 50 rapid pause/resume presses: no crash, valid file, A/V drift under 40 ms.
- 4-hour soak at 1080p60 with stable memory and handles; report CPU, GPU and dropped frames. Then an 8-hour run.
- Kill the process mid-recording: the file is playable up to the last few seconds.
- Output opens in VLC, Windows Media Player where the codec is installed, and a common video editor.
- Unit tests for the state machine, naming, timestamps and window rules.

## 14. Deliverables

Source, NSIS installer (`tauri build`) with WebView2 bootstrapper, bundled FFmpeg libraries and licenses, uninstaller, README (build and use), ARCHITECTURE, DECISIONS, known limitations, and test results. Note that an unsigned installer triggers SmartScreen; document how to add code signing.
