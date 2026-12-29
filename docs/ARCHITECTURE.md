# Recbird Architecture

## 1. Overview

Recbird is a Windows 10 (build 19041+) / Windows 11 x64 desktop screen recorder built with **Rust + Tauri 2 + React/TypeScript/Tailwind**. Its core specialization is recording a **single chosen window** reliably—even when unfocused, covered, moved across monitors with different DPI scaling, resized, or protected against accidental minimization—while keeping frames on the GPU and running stably for 8+ hours.

The project is split into a headless Rust engine crate (`recbird-engine`) with zero Tauri dependency and a Tauri 2 application shell (`src-tauri`) paired with a React UI (`src`).

```
+-------------------------------------------------------------------+
|                        Tauri 2 Shell (src-tauri)                  |
|  - Tray icon & menu          - Global shortcuts (ctrl+alt+...)    |
|  - Single instance           - Show-up floating bar window        |
|  - Settings store            - Click-to-pick overlay window       |
|  - 4 Hz UI state emitter     - Dialogs / Notifications / Autostart|
+---------------------------------+---------------------------------+
                                  | Commands / 4Hz Snapshots
                                  v
+-------------------------------------------------------------------+
|                   recbird-engine (Pure Rust Crate)                |
|                                                                   |
|  [State Machine]  Idle -> Starting -> Recording <-> Paused        |
|                          -> Stopping -> Finalizing -> Idle        |
|                                                                   |
|  [Window Ops]     EnumWindows, DWM bounds, DPI, Chromium detect,  |
|                   Rules matcher, Auto-rebind, Anti-minimize hook  |
|                                                                   |
|  [Video Pipeline] WGC (D3D11) -> GPU Crop/Scale/Pad -> CFR Pacer  |
|                   -> Encoder Trait (FFmpeg LGPL D3D11 / MF H.264) |
|                                                                   |
|  [Audio Pipeline] WASAPI (App Process Loopback / System / Mic)    |
|                   -> QPC Sync + Drift/Gap Silence -> AAC/Opus/PCM |
|                                                                   |
|  [Mux & Storage]  MKV (default) / fMP4 / WebM + Chapters/Sidecar  |
|                   + Auto-split + Crash recovery                   |
+-------------------------------------------------------------------+
```

## 2. Crate & Directory Layout

- `crates/recbird-engine/`: Pure Rust engine (no `tauri` dependency; testable headlessly via `cargo test` and CLI/integration harnesses).
  - `src/state.rs`: Unified recording state machine, command debouncing/idempotency, pause stitch/split logic.
  - `src/config.rs`: Versioned settings schema, quality presets, audio config, shortcut bindings, window rules.
  - `src/naming.rs`: Filename template expansion (`{app}`, `{title}`, `{date}`, `{time}`, `{part}`), Win32 path sanitization, collision-free path generation.
  - `src/clock.rs`: Monotonic QPC (`QueryPerformanceCounter`) clock, pause-offset accounting, A/V sync timestamp math.
  - `src/window_enum.rs`: Win32 window enumeration, DWM cloaking/extended frame bounds, Per-Monitor V2 DPI, icon/thumbnail extraction, Chromium & protected-window detection.
  - `src/window_rules.rs`: Rule matching (exe path, window class, title exact/contains/regex, priority) and auto-rebind resolver.
  - `src/anti_minimize.rs`: Dedicated `SetWinEventHook` thread (`EVENT_SYSTEM_MINIMIZESTART`/`END`), z-order & placement restoration without activation, Win+D/Win+M/rapid-fight backoff, elevated target & virtual desktop checks.
  - `src/capture.rs`: Direct `Windows.Graphics.Capture` (WGC) session management, `Direct3D11CaptureFramePool`, `IncludeSecondaryWindows`, cursor toggle, display/monitor/region capture.
  - `src/gpu.rs`: D3D11 device/context, `ID3D11VideoProcessor` / shader crop-scale-pad, even-pixel alignment, BT.709 color conversion, CFR frame pacer, bounded texture queue.
  - `src/audio.rs`: WASAPI capture (process-tree loopback, system loopback, mic), hot-unplug/default-device recovery, QPC timestamping, drift/silence compensation, PCM/AAC/Opus encoding.
  - `src/encoder/mod.rs`: `Encoder` trait (`capabilities`, `init`, `encode_d3d11_texture`, `flush`), capability probing.
  - `src/encoder/ffmpeg_lgpl.rs`: Dynamic loader for LGPL shared FFmpeg libraries (`avcodec`, `avutil`, `avformat`, `swresample`) with `AV_HWDEVICE_TYPE_D3D11VA` zero-copy frames (`h264_nvenc`, `hevc_nvenc`, `av1_nvenc`, `h264_amf`, `hevc_amf`, `av1_amf`, `h264_qsv`, `hevc_qsv`, `av1_qsv`).
  - `src/encoder/mf_h264.rs`: Windows Media Foundation H.264 hardware/software MFT fallback using `IMFDXGIDeviceManager`.
  - `src/muxer.rs`: MKV/MP4/WebM muxing, periodic cluster flush for crash resilience, chapter markers + sidecar JSON, auto-split by duration/size, crash recovery scanner.
  - `src/diagnostics.rs`: Rotating structured logs (`tracing-appender`) without screen content, diagnostics bundle export.
- `src-tauri/`: Tauri 2 shell, tray, global shortcuts, single-instance, IPC commands, multi-window management (Main, Show-up Bar, Click-to-Pick Overlay).
- `src/`: React + TypeScript + Vite + Tailwind CSS v4 frontend.

## 3. Threading Model

Every real-time stage runs on a dedicated OS thread with bounded channels (`crossbeam-channel`) to guarantee backpressure without unbounded memory growth:

1. **Tauri Main / UI Thread**: Event loop, tray, global hotkeys, IPC handlers. Never blocks on capture/encode/disk I/O.
2. **UI Metrics Emitter Thread**: Polls engine snapshot at ~4 Hz (250 ms) and emits `recording-status` events to the frontend/Show-up bar.
3. **WGC Capture Callback (WinRT MTA thread)**: Receives `FrameArrived` events, copies/updates the latest `ID3D11Texture2D` slot (depth-1/2 swap slot; never queues unboundedly).
4. **Video Pacer + GPU Process Thread**: Wakes on a high-resolution waitable timer (`CreateWaitableTimerExW` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) at target FPS (e.g., 30/60/120 Hz). Crops DWM borders, applies follow-mode scaling/padding on GPU, increments dropped-frame counter if encoder queue is full, and pushes `GpuFrame` into bounded channel (capacity 4).
5. **Video Encode Thread**: Consumes `GpuFrame` from bounded channel, feeds D3D11 texture directly to `Encoder` (`FFmpeg D3D11VA` or `MF H.264`), sends encoded `EncodedPacket` to Muxer channel (bounded, capacity 64).
6. **Audio Capture Thread(s)** (one per active source: app loopback, system loopback, mic): Event-driven WASAPI capture (`WaitForSingleObject` on audio event handle), QPC-stamped PCM chunks, gap silence fill, device-change/unplug recovery, pushed to Audio Mixer/Encode thread.
7. **Audio Mixer / Encode Thread**: Aligns audio chunks to QPC recording timeline, applies per-source volume/mute, corrects clock drift, encodes to AAC/Opus (or passes multi-track), sends `EncodedPacket` to Muxer.
8. **Muxer / Disk I/O Thread**: Writes video/audio packets in monotonic DTS/PTS order, flushes MKV clusters periodically, monitors free disk space (clean stop before disk full), handles auto-split and chapter markers.
9. **Anti-Minimize Hook Thread**: Dedicated STA/Win32 message loop running `SetWinEventHook` when "Extra protection" is enabled.

## 4. State Machine

All triggers (Main UI, Show-up Bar, Tray Menu, Global Shortcuts, Auto-Stop, Disk-Low) route through `EngineController::dispatch(Command)` with debouncing and idempotency:

```
           Start
  Idle -------------> Starting
   ^                     |
   | (Start failed)      | (Pipeline ready)
   +<--------------------+
   |                     v
   |                  Recording <------> Paused
   |                     |                 |
   |                     +--------+--------+
   |                              | Stop / Auto-stop / Disk-low
   |                              v
   |                          Stopping
   |                              | (Flush encoders & audio)
   |                              v
   +<------------------------ Finalizing
      (Close container, remux if MP4, write markers)

  Any state --(Unrecoverable error)--> Error --(Acknowledge/Reset)--> Idle
```

- **Idempotency**: Duplicate `Start` while `Starting`/`Recording` is ignored; `TogglePause` while `Paused` resumes; `Stop` while `Idle`/`Stopping`/`Finalizing` is a no-op.
- **Debouncing**: Rapid hotkey/button triggers within 150 ms are coalesced safely without corrupting state transitions.

## 5. Data Flow & A/V Synchronization

- **Single Monotonic Clock**: `QueryPerformanceCounter` (QPC) converted to nanoseconds (`i64`).
- **Pause Behavior**:
  - **Stitch mode**: On `Pause`, `paused_at_qpc` is recorded; capture/audio packets during `Paused` are discarded. On `Resume`, `total_paused_ns += now_qpc - paused_at_qpc`, and the video encoder is signaled to emit an IDR keyframe. All subsequent PTS/DTS subtract `total_paused_ns`, keeping the output timeline continuous.
  - **Separate files mode**: On `Pause`, the current file is cleanly finalized (`part001`). On `Resume`, a new file (`part002`, etc.) is opened with timestamps reset to 0.
- **Zero CPU Readback**: WGC `Direct3D11CaptureFrame` -> `IDirect3DDxgiInterfaceAccess` -> `ID3D11Texture2D` -> `ID3D11VideoContext::VideoProcessorBlt` (crop/scale/pad/BT.709) -> `AVFrame` (`AV_PIX_FMT_D3D11`) or `IMFSample` (`MFCreateDXGISurfaceBuffer`).

## 6. Key Risks & Mitigations

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| **GPL vs LGPL FFmpeg** | Prompt forbids GPL components without asking. | Use LGPL-only shared FFmpeg build (`--enable-shared` without `--enable-gpl`) loaded dynamically, plus Media Foundation H.264 fallback. Document licenses and ship notices. |
| **WGC Occlusion in Chromium** | Covered Chrome/Electron windows stop presenting frames. | Detect Chromium window classes/processes; warn user and offer explicit-confirmation relaunch with `--disable-features=CalculateNativeWinOcclusion`. Do not flag static screens as frozen. |
| **D3D11 Device Lost / Display Change** | Driver reset or monitor unplug breaks capture/encode. | Enable `D3D11_CREATE_DEVICE_BGRA_SUPPORT` + multithread protection; catch `DXGI_ERROR_DEVICE_REMOVED`/`RESET`, tear down & recreate D3D11/WGC/Encoder cleanly or fall back to MF. |
| **Anti-Minimize Focus Stealing / Loops** | `Restore` can activate window or fight Win+D infinitely. | Use `SW_SHOWNOACTIVATE` / `SetWindowPlacement` + `SetWindowPos(..., SWP_NOACTIVATE)`. Track rapid minimize frequency and back off + notify user. Detect elevated targets and inform user. |
| **8-Hour Memory/Handle Leaks** | Long soak crashes or OOMs. | Zero unbounded queues; RAII wrappers for all Win32/COM/FFmpeg handles; soak test with handle & private-bytes telemetry. |
| **Crash Mid-Recording** | Corrupt unplayable MP4/MKV. | Default to MKV with periodic cluster flush; for MP4, either write fragmented MP4 (`-movflags frag_keyframe+empty_moov`) or record MKV and remux on stop; include startup crash-recovery tool. |

## 7. Milestone Plan

1. **Milestone 1 — Skeleton**: Cargo workspace (`recbird-engine` + `src-tauri`), React/TS/Tailwind UI shell, tray icon & menu, single-instance, versioned settings, unified state machine + unit tests.
2. **Milestone 2 — Core Engine**: Window enumeration, WGC single-window D3D11 capture, GPU border crop & CFR pacer, `Encoder` trait + FFmpeg LGPL D3D11 / Media Foundation H.264 hardware encoding to MKV. Verify covered window records.
3. **Milestone 3 — Picker UI, Follow Modes & DPI**: Searchable window picker with live thumbnails/icons, Click-to-pick overlay, Last-focused hotkey, Saved rules + auto-rebind, Follow-window-dimensions (3 resize policies) & Fixed-recording-dimension modes, Per-Monitor V2 DPI handling.
4. **Milestone 4 — Audio, Sync & Pause**: WASAPI process-tree loopback, system loopback, mic picker, QPC A/V sync, drift/gap silence, hot-unplug survival, Pause Stitch vs Split, 50-press stress test.
5. **Milestone 5 — Extra Protection & Covered-Window UX**: `SetWinEventHook` anti-minimize thread (restore without focus, z-order neighbor, Win+D/Win+M, elevated/virtual desktop handling), Chromium occlusion warning & explicit-confirmation relaunch.
6. **Milestone 6 — Show-up Bar, Global Shortcuts & Silent Mode**: Always-on-top `WDA_EXCLUDEFROMCAPTURE` floating bar, rebindable global shortcuts with conflict reporting, silent mode tray indicators.
7. **Milestone 7 — Quality Presets, Formats, Crash Recovery & Library**: Low/Medium/Best/Lossless presets, MKV/fMP4/WebM, markers (chapters + sidecar), auto-split, crash recovery, Library page with thumbnails, Recycle Bin delete, lossless trim.
8. **Milestone 8 — Hardening, Installer & Docs**: 4h/8h soak tests, diagnostics export, NSIS installer (`tauri build`) with WebView2 bootstrapper & bundled LGPL FFmpeg + notices, README, code-signing docs.
