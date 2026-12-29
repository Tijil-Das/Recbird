# Recbird v1.0.0

Initial public release of **Recbird**, a fast, crash-safe, hardware-accelerated Windows window and screen recorder.

## Highlights

- **GPU-Resident Window & Screen Capture**: Captures via Windows Graphics Capture (WGC) on D3D11 with hardware-accelerated `H.264`, `HEVC (H.265)`, and `AV1` encoding (Intel Quick Sync / Media Foundation).
- **Per-App Audio Isolation**: Captures only the target application's audio via WASAPI process-tree loopback, alongside independent **System** and **Microphone** toggles, live level meters, and volume sliders.
- **Crash-Safe Recording**: Records incrementally to **MKV** so unexpected power loss or process termination never corrupts your footage, with **MP4** and **WebM** format options.
- **Quality Presets & Custom Bitrate**: Choose `Low`, `Medium`, or `Best` constant-quality presets, or enter a custom bitrate (kbps) to override presets.
- **Sequential Equation Naming**: Automatically name recordings using `<prefix> <equation> <suffix>` (e.g., `x=x+1`, `x=x+5`) or standard `{date}`, `{time}`, `{app}`, `{part}` templates.
- **Smart Window Handling**: Automatic DPI-aware framing (`Follow size` or `Fixed area`), resize policies, anti-minimize protection, and Chromium occlusion detection with one-click **Relaunch with flag**.
- **Global Shortcuts & Floating Bar**: Customizable global shortcuts for Start/Stop, Pause/Resume (always stitched into one file), Add marker, and Toggle recording bar.
- **Built-In Twin Updater**: Check for and install new GitHub Actions-compiled releases directly from **Settings → About**.

## System Requirements

- Windows 10 (1903 or later) or Windows 11 (64-bit)
- Hardware video encoder (Intel Quick Sync, NVIDIA NVENC, or AMD VCE) recommended

## Installation

Download and run `Recbird-setup.exe` from the [GitHub Releases](https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe) or [recbird.pages.dev](https://recbird.pages.dev/).
