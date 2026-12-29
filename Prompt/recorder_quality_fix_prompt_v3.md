# Fix brief v2: creator-grade quality at small size

The last attempt changed nothing visible. Do not add settings or raise bitrates. Find the broken stage and prove the fix with files.

## 0. Prove the running app contains your changes
- Show build version and commit hash in the app. Rebuild cleanly, reinstall, and check for a stale installed copy or old saved settings overriding new presets.
- Write a per-recording log: GPU, driver, encoder actually opened, full applied options, rejected or ignored options, capture size, encode size, pixel format, color tags, fps, dropped frames, average bitrate. Include `ffprobe` output.
- If the software or Media Foundation fallback is in use, show that in the UI and tell me why.

## 1. References to study
- **OBS Studio:** the baseline for hardware constant-quality recording. Record the same window and test content in OBS and in our app. Ours must match it.
- **Cap** (github.com/CapSoftware/Cap): Rust recorder with a separate record ("Studio") and export flow. Much of it is AGPLv3; only some capture crates are MIT. Study the design, and copy no AGPL code without asking me.
- **github.com/DilshanRanabahu/screen-recorder:** MIT-labelled Rust + Tauri 2 window recorder with GPU H.264/HEVC. Check the license and judge its output yourself before reusing anything.
- **Screen Studio** (macOS, closed source): uses hardware capture and encoding, then a separate export with its own H.264 encoder built for screen content, plus ProRes export for editors.

## 2. Architecture: two stages
1. **Master (while recording):** hardware encoder, constant quality, high quality, never scaled. Optimized for reliability and fidelity; size is secondary.
2. **Export (after stop):** slower encode that shrinks the file. Presets: Creator upload, Small share, Editing master. Runs in the background with progress and cancel. Never delete the master without asking.

## 3. Fix the picture first
Dump the same frame at capture, before encode, and decoded from the file, and find where it degrades.
- Per-Monitor V2 DPI awareness; capture and encode physical pixels 1:1. No resampling in Best. Pad odd dimensions.
- Correct row stride and capture content size.
- BGRA to YUV using BT.709, limited range, with matching tags (matrix, primaries, transfer, range).
- Sharp text: offer 4:4:4 where the hardware supports it (verify per GPU). 4:2:0 blurs colored text at any bitrate.
- Handle HDR displays by proper tone mapping.
- Check the preview and the built-in player too: a scaled preview must not be mistaken for a bad file.

## 4. Encoder starting points (verify option names for the FFmpeg version used; fail loudly on unknown options)
- NVIDIA master: `hevc_nvenc -preset p6 -tune hq -rc vbr -cq 19 -b:v 0 -multipass qres -spatial-aq 1`
- Intel: `hevc_qsv` in ICQ mode, `-global_quality 20`
- AMD: `hevc_amf -rc cqp -qp_i 20 -qp_p 22 -quality quality`
- No HEVC: the H.264 equivalent of each.
- Keyframe every 4 to 5 s. No low-latency tuning. No leftover `maxrate` or default bitrate.
- Export "Creator upload": H.264 or HEVC at the source resolution, for compatibility.
- Export "Small share": SVT-AV1, preset 6, CRF about 26, screen content mode `scm=1` for text-only and `scm=2` for mixed content. It is 4:2:0 only, so label it. Tune CRF by measurement.
- "Editing master": keep the hardware master, or true lossless with a size warning.
- Do not add x264 or x265 (GPL) without asking me.

## 5. Presets in the UI
Low, Medium, Best, plus an advanced Lossless option. Remove "Max". Show the real codec, resolution, fps and measured MB per minute after each recording.

## 6. Acceptance test (all must pass, with evidence)
Use a 60 s clip: small text, colored text on colored backgrounds, scrolling, and a playing video.
- At 100% zoom, Best is visually indistinguishable from the live window (300% crops side by side).
- Output resolution equals the window's physical pixels.
- Colors match: sample 5 known patches after decoding.
- Best is no worse than OBS at CQ 19 in quality and no more than 1.2x its size.
- Report VMAF, SSIM, PSNR per plane, MB per minute, dropped frames and CPU/GPU load for each preset and export.
- Stop, pause and resume still work, and every file plays.

Deliver the logs, `ffprobe` output, crops and table. Without them the task is not done.

## 7. "Pixel-exact" mode: crisp text, no colored fringes

Symptom: white text in the video looks fuzzy with red/blue edges, unlike the live window.

**Required behavior:** every decoded pixel equals the captured pixel (RGB, 8-bit).
- Capture BGRA8 and never convert to 4:2:0 anywhere in this path (check preview, filters and hardware upload too).
- Encode true RGB lossless. Evaluate FFV1 (bgr0, MKV) and NVENC HEVC lossless with RGB/GBR input where the GPU and FFmpeg build support it. YUV "lossless" after an 8-bit RGB to YUV conversion is not bit-exact: label it accurately.
- If real time cannot be sustained, say so in the UI and offer a near-lossless 4:4:4 mode. Never silently drop to 4:2:0.
- Proof: compare frame hashes of captured and decoded frames. 100% must match.
- Exports: offer a 4:4:4 export. Warn that 4:2:0 exports (needed by many players and upload sites) will soften colored edges.

**Fringes that are already on screen (ClearType):** Windows may draw text with colored subpixel edges. Lossless keeps them, and any resizing makes them visible.
- Add an opt-in "Clean text for recording" toggle: switch font smoothing to grayscale while recording and restore the user's exact previous setting on stop, exit and after a crash.
- Tell the user it affects the whole system, and that some apps (including browsers) use their own text rendering or need a restart to pick it up. Verify per app.
