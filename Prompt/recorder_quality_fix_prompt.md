# Fix brief: video quality and file size

## Goal
Screen recordings that look identical to the live window at 100% zoom (sharp text, exact colors) at a sensible size. "Max" currently looks the same as "Best" and is about 10x larger, and neither is good enough. Treat this as a pipeline bug, not a bitrate problem. Raising bitrate is not an acceptable fix until stages A to C pass.

## Step 1: diagnose before changing code
Log and show me: GPU and driver; encoder actually used (hardware or fallback); codec, profile, preset, rate control and values as actually applied (check that options were accepted, not silently ignored); window physical pixel size, capture size, encoded size; pixel format; color matrix, range and tags; fps and dropped or duplicated frames; `ffprobe` output of a current Best and Max file.

Add a debug "dump frame" that saves the same frame at (1) capture, (2) just before encoding and (3) decoded from the file. Compare them to find the stage that loses quality.

## Step 2: fix in this order
**A. Geometry.** Per-Monitor V2 DPI awareness. Encode at exactly the captured physical pixels: no scaling at Best. For odd sizes, pad by one pixel, never resample. Handle capture content size versus texture size correctly. Check frame row stride.

**B. Color.** Convert BGRA to YUV with the BT.709 matrix (not BT.601), limited range, and tag the stream and container: matrix, primaries, transfer and range. Data and tags must agree. If using the D3D11 VideoProcessor, set input and output color spaces explicitly. If the monitor is HDR, tone map to SDR properly (or offer a separate 10-bit HDR mode).

**C. Chroma.** 4:2:0 shares one color sample across 2x2 pixels, which smears colored text; bitrate cannot repair it. Offer a "Sharp text" option using 4:4:4 (HEVC 4:4:4 on NVENC or Quick Sync where supported; detect, do not assume). If the hardware cannot, say so. Warn that some players and editors cannot open 4:4:4. For 4:2:0, use correct chroma siting and a proper downsampling filter, not point sampling.

**D. Rate control** (starting points; verify against current docs, then tune by measurement):
- NVENC: `preset p5` to `p6`, `tune hq`, constant quality (`rc vbr`, `cq` about 19, `b:v 0`, no low maxrate), quarter-resolution multipass, spatial AQ tested on and off with text. For AV1, the CQ scale differs, so tune separately.
- Quick Sync: ICQ through `global_quality`, about 18 to 23.
- AMD AMF: constant QP (`qp_i`, `qp_p` about 18 to 22), quality preset.
- Media Foundation or software fallback: quality-based mode, and tell the user a fallback is in use.
Keyframe every 4 to 5 s. Allow B-frames. Do not use low-latency tunings. CQ, CRF, QP and ICQ numbers are not equivalent across encoders.

**E. Frame pacing.** Correct timestamps, no uneven duplicates. Offer 30 or 60 fps and optional variable frame rate for static content.

## Step 3: presets
- Low: up to 720p, 30 fps.
- Medium: up to 1080p, 30 fps.
- Best (default): native size, up to 60 fps, visually lossless, HEVC or AV1 where hardware supports it, H.264 otherwise.
- Remove the old "Max". Replace it with an advanced "Lossless master" (true lossless, RGB or 4:4:4, very large, for editing), with a clear warning.

## Step 4: optional "Optimize after recording"
Record a high-quality master with the hardware encoder, then re-encode in a low-priority background job with a slower encoder (for example SVT-AV1, which is permissively licensed) for a smaller file. Pause it while recording. Keep the master until the new file is verified (duration, decodes fully, quality threshold), and ask before deleting. Do not add GPL encoders (x264, x265) without asking me.

## Step 5: prove it
Build a repeatable benchmark with a lossless reference clip: small black text, colored text on colored backgrounds, scrolling, and video playback. For Low, Medium, Best and Best with 4:4:4, report PSNR (including the U and V planes), SSIM, VMAF, MB per minute, CPU and GPU load, and dropped frames, plus side-by-side 300% crops of the source and the output. Compare in the same color space. VMAF alone can miss color-text blur, so judge the crops too.

Do not report this as fixed until you have shown me those results.
