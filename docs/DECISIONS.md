# Architectural Decisions Log

## ADR-001: Direct `windows` crate for WGC instead of wrapping `windows-capture` alone
- **Context**: The prompt asks to evaluate `windows-capture` (2.x) and use the Windows API directly where the crate limits control.
- **Decision**: Use the `windows` crate (`0.101.x`) directly for `Windows.Graphics.Capture`, `Direct3D11CaptureFramePool`, `ID3D11Device`, `ID3D11VideoProcessor`, and Win32 windowing.
- **Rationale**: We need fine-grained control over `CreateFreeThreaded`, `Recreate` on dynamic window resize, `IncludeSecondaryWindows` (OS-gated), `IsCursorCaptureEnabled`, `D3D11Texture2D` zero-copy sharing with FFmpeg/Media Foundation, and `DXGI_ERROR_DEVICE_REMOVED` recovery. Calling WinRT/Win32 directly via `windows` avoids fighting crate abstractions while keeping the dependency graph clean.

## ADR-002: LGPL Shared FFmpeg via Dynamic Loading + Media Foundation H.264 Fallback
- **Context**: The prompt requires an LGPL shared build of FFmpeg (no GPL components without asking), hardware encoding (NVENC, AMF, QSV) with zero CPU readback, and Media Foundation H.264 fallback behind an `Encoder` trait. Note that the machine's `C:\ffmpeg` is a GPL build (`--enable-gpl`), so it must NOT be bundled or linked as a GPL dependency.
- **Decision**: Define a clean `Encoder` trait in `recbird-engine`. Implement `FfmpegD3d11Encoder` using runtime dynamic loading (`libloading`) against an LGPL-only shared FFmpeg build (e.g., BtbN `win64-lgpl-shared`), and implement `MfH264Encoder` using Windows Media Foundation (`windows` crate) as a built-in zero-external-DLL hardware/software fallback.
- **Rationale**: Dynamic loading avoids requiring `libclang`/C headers at build time, guarantees clean LGPL compliance (users/packagers can also swap the LGPL DLLs), and ensures Recbird still encodes H.264 via Media Foundation even if FFmpeg DLLs are absent or a GPU vendor backend fails.

## ADR-003: MKV Default Container & Crash-Resilient MP4 Strategy
- **Context**: Killing the process mid-recording must leave a playable file up to the last few seconds.
- **Decision**: Default to Matroska (`.mkv`) with periodic cluster flushing. For `.mp4`, default to fragmented MP4 (`frag_keyframe+empty_moov+default_base_moof`) or record `.mkv` and remux to `.mp4` on clean stop, plus provide a startup crash-recovery scanner.
- **Rationale**: Standard MP4 writes its `moov` atom at the end, making killed recordings unplayable. MKV and fMP4 are playable incrementally.

## ADR-004: Separate `recbird-engine` Crate
- **Context**: The capture, audio, and encode engine must have no Tauri dependency so it can be tested headlessly.
- **Decision**: Structure the repository as a Cargo workspace with `crates/recbird-engine` (library + headless test binaries) and `src-tauri` (Tauri 2 desktop shell).
- **Rationale**: Enables unit tests and long soak tests without spawning WebView2, and keeps real-time threads isolated from UI lifecycle.

## ADR-005: `npm.cmd` in PowerShell on Windows
- **Context**: PowerShell script execution policy on this system blocks `npm.ps1`.
- **Decision**: Invoke `npm.cmd` / `npx.cmd` in build scripts and documentation notes for Windows PowerShell environments with Restricted/AllSigned policies.
