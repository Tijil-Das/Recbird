<div align="center">
  <img src="public/recbird-icon.png" alt="Recbird" width="96" height="96" />
  <h1>Recbird</h1>
  <p><strong>Ultra-lightweight, blazing-fast, crash-safe Windows window &amp; screen recorder.</strong></p>
  <p><em>Native Rust + Tauri v2 · Zero Electron bloat · GPU-resident D3D11 capture</em></p>

  <p>
    <a href="https://github.com/Tijil-Das/Recbird/releases/latest/download/Recbird-setup.exe"><strong>Download Windows Installer (.exe)</strong></a>
    &nbsp;·&nbsp;
    <a href="https://recbird.pages.dev/"><strong>Website</strong></a>
    &nbsp;·&nbsp;
    <a href="https://github.com/Tijil-Das/Recbird/releases"><strong>Releases</strong></a>
  </p>
</div>

---

## Cover It. It Keeps Recording.

Most screen recorders capture whatever is on top of your screen. **Recbird locks onto the window you choose** using Windows Graphics Capture (WGC) — so you can drag other apps, browsers, or notes right over it while your recording stays 100% clean.

```mermaid
flowchart LR
    subgraph Desktop["Your Desktop (Covered)"]
        direction TB
        Top["🗂️ Other App / Browser<br/><i>Sitting on top, blocking your view</i>"]
        Target["🎬 Target Window<br/><i>Covered underneath</i>"]
        Top -.->|"covers"| Target
    end

    Target -->|"WGC + D3D11<br/>Direct GPU Capture"| Output["✅ Recbird Output<br/><b>Clean, unobstructed video</b>"]
```

## Lightweight & Fast

- **Tiny Footprint, Native Speed**: Built with **Rust** and **Tauri v2** — no heavy Electron runtime, instant launch, and minimal RAM/CPU usage.
- **Zero-Copy GPU Pipeline**: Frames stay on the GPU from Windows Graphics Capture (D3D11) straight into hardware encoding (`H.264`, `HEVC`, `AV1`) via Intel Quick Sync / Media Foundation.
- **Stay in Flow**: Work freely on top of your recorded window without Alt-Tabbing or ruining takes.

## Features

- **GPU-Resident Window & Screen Capture**: Uses Windows Graphics Capture (WGC) on D3D11 with Intel Quick Sync / Media Foundation hardware encoding (`H.264`, `HEVC`, `AV1`) and constant-quality presets (`Low`, `Medium`, `Best`) or custom bitrate.
- **Per-App Audio Isolation**: Captures only the target application's audio via WASAPI process-tree loopback, alongside independent System Audio and Microphone toggles, live level meters, and volume sliders.
- **Crash-Safe Recording**: Records to Matroska (`.mkv`) so unexpected power loss or process termination never corrupts your footage, with optional automatic remux to `.mp4`.
- **Sequential Equation Naming**: Automatically name output files using `<prefix> <equation> <suffix>` (e.g. `x=x+1`, `x=x+5`) or standard date/time/app templates.
- **Smart Window Handling**: Automatic DPI-aware sizing, anti-minimize protection, and Chromium occlusion detection with graceful relaunch.
- **Global Shortcuts & Floating Bar**: Start/stop, pause/resume, add markers, or toggle the minimal floating recording bar from anywhere.
- **Built-in Twin Updater**: Check for and install new releases directly from **Settings → About**, powered by GitHub Actions CI builds.

## Requirements

- Windows 10 (1903+) or Windows 11 (64-bit)
- Hardware video encoder (Intel Quick Sync, NVIDIA NVENC, or AMD VCE) recommended

## Development

```powershell
# Install frontend dependencies
npm install

# Run in development mode
cargo tauri dev

# Run workspace tests
cargo test --workspace -- --test-threads=1
```

## Publishing a Release (Maintainers)

Releases are compiled in GitHub Actions (`.github/workflows/release.yml`) and published automatically when a version tag is pushed:

```powershell
.\scripts\publish-release.ps1 -Version 0.1.0
```
