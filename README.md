# Recbird

Production-grade Windows 10 (2004 / build 19041+) and Windows 11 x64 window recorder built with **Rust + Tauri 2 + React + TypeScript + Tailwind CSS**.

## Features

- **Single-window specialization**: Records one chosen window via `Windows.Graphics.Capture` (WGC) even when unfocused or covered, with DWM border cropping and Per-Monitor V2 DPI handling.
- **Zero-copy GPU pipeline**: `ID3D11VideoProcessor` (crop/scale/pad + BT.709 NV12 conversion) feeding Media Foundation Hardware H.264 (Intel Quick Sync, NVIDIA, AMD) with software MFT fallback.
- **Follow modes**:
  1. *Follow window dimensions* (fixed canvas scale-to-fit, no-upscale, or split on stable size).
  2. *Fixed recording dimension* (`W x H` with Top-Left, Center, or Custom Offset anchor).
- **Extra protection (anti-minimize)**: Dedicated `SetWinEventHook` thread restores minimized target windows behind their remembered z-order neighbor without stealing focus, with rapid-fight backoff.
- **Chromium occlusion warning**: Detects Chromium-based targets and offers explicit-confirmation relaunch with `--disable-features=CalculateNativeWinOcclusion`.
- **WASAPI Audio**: Target app process-tree loopback, system loopback, and microphone with QPC synchronization.
- **Show-up floating bar & Silent mode**: Always-on-top, focus-free (`WS_EX_NOACTIVATE`), capture-excluded (`WDA_EXCLUDEFROMCAPTURE`) bar, plus tray controls and rebindable global shortcuts.
- **Crash-resilient MKV & Library**: Periodic cluster flushing, in-place unfinalized MKV repair, sidecar `.markers.json`, Recycle Bin deletion, and diagnostics export.

## Building

Prerequisites:
- Windows 10 (build 19041+) or Windows 11 x64
- Rust stable (`1.85+`) + MSVC Build Tools
- Node.js 20+ (use `npm.cmd` in PowerShell if script execution policy restricts `npm.ps1`)

```powershell
npm.cmd install
cargo test --workspace
cargo tauri build
```

`cargo tauri build` produces the NSIS installer in `src-tauri/target/release/bundle/nsis/` with the WebView2 bootstrapper.

## Code Signing & Windows SmartScreen

An unsigned NSIS installer triggers Windows Defender SmartScreen warnings on other machines. To sign releases:
1. Obtain an EV or OV Authenticode code-signing certificate (`.pfx` or hardware token/Azure Trusted Signing).
2. Configure `bundle.windows.certificateThumbprint` and `bundle.windows.timestampUrl` in `src-tauri/tauri.conf.json`, or sign the built installer with `signtool.exe sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 Recbird_0.1.0_x64-setup.exe`.

## Known Limitations

- **Elevated targets**: If the target window runs as Administrator, Recbird must also be run as Administrator for anti-minimize restoration (`SetWindowPlacement` / `SetWindowPos`) to succeed.
- **Protected windows**: Windows marked with `WDA_EXCLUDEFROMCAPTURE` / DRM will appear black or unavailable per OS security boundaries.
- **WebM / FFmpeg LGPL**: WebM output is disabled in the UI until an LGPL-only shared FFmpeg build is bundled; built-in Media Foundation H.264 + native Matroska muxer works out of the box with zero GPL dependencies.
- **4-hour / 8-hour soak & multi-monitor**: Automated unit and short live-capture tests ran on Intel HD Graphics 520; long-duration 4h/8h soak tests and multi-GPU (NVENC/AMF) hardware paths require dedicated soak runs on target hardware.
