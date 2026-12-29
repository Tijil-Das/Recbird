# Third-Party Notices

Recbird is licensed under the MIT License.

## Runtime & Bundled Dependencies
- **Windows Media Foundation & Windows.Graphics.Capture**: Provided by the host Windows operating system.
- **FFmpeg (optional LGPL shared build)**: Recbird does **not** bundle any GPL-licensed FFmpeg binaries. If you bundle FFmpeg shared libraries alongside Recbird, use an LGPL-only build (`--enable-shared` without `--enable-gpl`) and include the corresponding LGPL v2.1+ license text.
- **Rust Crates**: `tauri` (Apache-2.0 OR MIT), `windows` (MIT OR Apache-2.0), `wasapi` (MIT), `serde` / `serde_json` (MIT OR Apache-2.0), `crossbeam-channel` (MIT OR Apache-2.0), `parking_lot` (MIT OR Apache-2.0), `tracing` / `tracing-subscriber` / `tracing-appender` (MIT), `trash` (MIT), `png` (MIT OR Apache-2.0), `base64` (MIT OR Apache-2.0), `regex` (MIT OR Apache-2.0), `chrono` (MIT OR Apache-2.0).
- **Frontend Packages**: `react` / `react-dom` (MIT), `tailwindcss` (MIT), `lucide-react` (ISC), `@tauri-apps/*` (Apache-2.0 OR MIT).
