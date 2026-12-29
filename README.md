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

```mermaid
flowchart LR
    subgraph Desktop["Your Desktop"]
        Top["Other App / Browser (on top)"]
        Target["Target Window (covered)"]
        Top -. "covers" .-> Target
    end

    Target -- "WGC + D3D11" --> Output["Recbird Output: Clean Video"]
```

## Lightweight & Fast

- **Native Rust + Tauri v2**: Zero Electron bloat, instant launch, minimal RAM/CPU.
- **Zero-Copy GPU Pipeline**: D3D11 + WGC straight to `H.264` / `HEVC` / `AV1` hardware encoding.
- **Covered-Window Capture**: Work on top of the recorded window without ruining takes.

## Features

- **Per-App Audio**: WASAPI process-tree loopback + independent System Audio & Mic controls.
- **Crash-Safe `.mkv`**: Never lose footage on power loss, with optional auto-remux to `.mp4`.
- **Smart Window Handling**: DPI-aware sizing, anti-minimize, and Chromium occlusion recovery.
- **Global Shortcuts & Floating Bar**: Start/stop, pause, and add markers from anywhere.
- **Built-in Updater**: Check and install GitHub Releases updates from **Settings -> About**.

## Requirements

- Windows 10 (1903+) or Windows 11 (64-bit)
- Hardware video encoder (Intel Quick Sync, NVIDIA NVENC, or AMD VCE) recommended

## Development

```powershell
npm install
cargo tauri dev
cargo test --workspace -- --test-threads=1
```

## Publishing a Release

```powershell
.\scripts\publish-release.ps1 -Version 1.0.0
```
