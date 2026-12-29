use anyhow::{Context, Result};
use windows::core::Interface;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoContext1, ID3D11VideoDevice, ID3D11VideoProcessor,
    ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET, D3D11_BIND_VIDEO_ENCODER,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;

pub struct D3D11Context {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub winrt_device: IDirect3DDevice,
}

unsafe impl Send for D3D11Context {}
unsafe impl Sync for D3D11Context {}

impl D3D11Context {
    pub fn new() -> Result<Self> {
        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;

        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .context("D3D11CreateDevice failed")?;
        }

        let device = device.context("missing ID3D11Device")?;
        let context = context.context("missing ID3D11DeviceContext")?;

        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = mt.SetMultithreadProtected(true);
            }
        }

        let dxgi_device: IDXGIDevice = device.cast().context("cast IDXGIDevice")?;
        let inspectable = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
                .context("CreateDirect3D11DeviceFromDXGIDevice")?
        };
        let winrt_device: IDirect3DDevice = inspectable.cast().context("cast IDirect3DDevice")?;

        Ok(Self {
            device,
            context,
            winrt_device,
        })
    }

    pub fn create_texture_2d(
        &self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
        bind_flags: u32,
    ) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind_flags,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .context("CreateTexture2D failed")?;
        }
        tex.context("CreateTexture2D returned null")
    }
}

/// GPU-only crop, scale, pad, and BGRA -> NV12 BT.709 color converter using `ID3D11VideoProcessor`.
pub struct GpuVideoProcessor {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    input_w: u32,
    input_h: u32,
    output_w: u32,
    output_h: u32,
    output_tex: ID3D11Texture2D,
    output_view: ID3D11VideoProcessorOutputView,
}

impl GpuVideoProcessor {
    pub fn new(
        d3d: &D3D11Context,
        input_w: u32,
        input_h: u32,
        output_w: u32,
        output_h: u32,
    ) -> Result<Self> {
        let video_device: ID3D11VideoDevice = d3d.device.cast().context("cast ID3D11VideoDevice")?;
        let video_context: ID3D11VideoContext = d3d.context.cast().context("cast ID3D11VideoContext")?;

        let out_w = (output_w & !1).max(2);
        let out_h = (output_h & !1).max(2);

        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            InputWidth: input_w.max(2),
            InputHeight: input_h.max(2),
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: 60,
                Denominator: 1,
            },
            OutputWidth: out_w,
            OutputHeight: out_h,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };

        let enumerator = unsafe {
            video_device
                .CreateVideoProcessorEnumerator(&content_desc)
                .context("CreateVideoProcessorEnumerator")?
        };
        let processor = unsafe {
            video_device
                .CreateVideoProcessor(&enumerator, 0)
                .context("CreateVideoProcessor")?
        };

        // Configure explicit BT.709 color spaces (Full-range sRGB -> Studio/Limited BT.709 NV12)
        unsafe {
            if let Ok(vc1) = video_context.cast::<ID3D11VideoContext1>() {
                vc1.VideoProcessorSetStreamColorSpace1(
                    &processor,
                    0,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                );
                vc1.VideoProcessorSetOutputColorSpace1(
                    &processor,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                );
            } else {
                let mut in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE::default();
                in_cs._bitfield = 0; // Full range RGB
                video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &in_cs);

                let mut out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE::default();
                out_cs._bitfield = (1 << 1) | (1 << 2) | (1 << 4); // Studio range, BT.709
                video_context.VideoProcessorSetOutputColorSpace(&processor, &out_cs);
            }

            let bg_color = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 {
                    RGBA: D3D11_VIDEO_COLOR_RGBA {
                        R: 0.0,
                        G: 0.0,
                        B: 0.0,
                        A: 1.0,
                    },
                },
            };
            video_context.VideoProcessorSetOutputBackgroundColor(&processor, false, &bg_color);
        }

        // Create NV12 output texture usable by hardware encoders
        let output_tex = d3d.create_texture_2d(
            out_w,
            out_h,
            DXGI_FORMAT_NV12,
            (D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER).0 as u32,
        )?;

        let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let mut output_view = None;
        unsafe {
            video_device
                .CreateVideoProcessorOutputView(
                    &output_tex,
                    &enumerator,
                    &out_view_desc,
                    Some(&mut output_view),
                )
                .context("CreateVideoProcessorOutputView")?;
        }
        let output_view = output_view.context("output_view null")?;

        Ok(Self {
            video_device,
            video_context,
            enumerator,
            processor,
            input_w: input_w.max(2),
            input_h: input_h.max(2),
            output_w: out_w,
            output_h: out_h,
            output_tex,
            output_view,
        })
    }

    pub fn output_size(&self) -> (u32, u32) {
        (self.output_w, self.output_h)
    }

    /// Processes `src_bgra` from `src_rect` into `dst_rect` on the NV12 output texture, returning a cloneable handle to it.
    pub fn process_frame(
        &mut self,
        d3d: &D3D11Context,
        src_bgra: &ID3D11Texture2D,
        src_rect: RECT,
        dst_rect: RECT,
    ) -> Result<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            src_bgra.GetDesc(&mut desc);
        }

        // Ensure input dimensions match enumerator; recreate if needed
        if desc.Width != self.input_w || desc.Height != self.input_h {
            *self = Self::new(d3d, desc.Width, desc.Height, self.output_w, self.output_h)?;
        }

        let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0::default(),
        };

        let mut input_view: Option<ID3D11VideoProcessorInputView> = None;
        unsafe {
            self.video_device
                .CreateVideoProcessorInputView(
                    src_bgra,
                    &self.enumerator,
                    &in_view_desc,
                    Some(&mut input_view),
                )
                .context("CreateVideoProcessorInputView")?;
        }
        let input_view = input_view.context("input_view null")?;

        let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            OutputIndex: 0,
            InputFrameOrField: 0,
            PastFrames: 0,
            FutureFrames: 0,
            ppPastSurfaces: std::ptr::null_mut(),
            pInputSurface: std::mem::ManuallyDrop::new(Some(input_view)),
            ppFutureSurfaces: std::ptr::null_mut(),
            ppPastSurfacesRight: std::ptr::null_mut(),
            pInputSurfaceRight: std::mem::ManuallyDrop::new(None),
            ppFutureSurfacesRight: std::ptr::null_mut(),
        }];

        // Clamp source and destination rects to texture bounds so VideoProcessorBlt never gets E_INVALIDARG
        let src_rect = RECT {
            left: src_rect.left.clamp(0, desc.Width as i32 - 1),
            top: src_rect.top.clamp(0, desc.Height as i32 - 1),
            right: src_rect.right.clamp(1, desc.Width as i32),
            bottom: src_rect.bottom.clamp(1, desc.Height as i32),
        };
        let dst_rect = RECT {
            left: dst_rect.left.clamp(0, self.output_w as i32 - 1),
            top: dst_rect.top.clamp(0, self.output_h as i32 - 1),
            right: dst_rect.right.clamp(1, self.output_w as i32),
            bottom: dst_rect.bottom.clamp(1, self.output_h as i32),
        };

        unsafe {
            self.video_context
                .VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&src_rect));
            self.video_context
                .VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&dst_rect));
            self.video_context
                .VideoProcessorSetOutputTargetRect(
                    &self.processor,
                    true,
                    Some(&RECT {
                        left: 0,
                        top: 0,
                        right: self.output_w as i32,
                        bottom: self.output_h as i32,
                    }),
                );

            let res = self.video_context.VideoProcessorBlt(
                &self.processor,
                &self.output_view,
                0,
                &streams,
            );
            // Drop input view manually
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            res.context("VideoProcessorBlt")?;
        }

        // Copy to a fresh texture or return a copy so encoder holds an immutable snapshot
        let out_copy = d3d.create_texture_2d(
            self.output_w,
            self.output_h,
            DXGI_FORMAT_NV12,
            (D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER).0 as u32,
        )?;
        unsafe {
            d3d.context.CopyResource(&out_copy, &self.output_tex);
            d3d.context.Flush();
        }

        Ok(out_copy)
    }
}

/// Computes source and destination rectangles for scaling/padding while preserving aspect ratio.
pub fn compute_fit_rects(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    allow_upscale: bool,
) -> (RECT, RECT) {
    let src_rect = RECT {
        left: 0,
        top: 0,
        right: src_w as i32,
        bottom: src_h as i32,
    };

    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (src_rect, src_rect);
    }

    let scale_x = dst_w as f64 / src_w as f64;
    let scale_y = dst_h as f64 / src_h as f64;
    let mut scale = scale_x.min(scale_y);
    if !allow_upscale && scale > 1.0 {
        scale = 1.0;
    }

    let fit_w = ((src_w as f64 * scale).round() as i32).max(2);
    let fit_h = ((src_h as f64 * scale).round() as i32).max(2);
    let left = ((dst_w as i32 - fit_w) / 2).max(0);
    let top = ((dst_h as i32 - fit_h) / 2).max(0);

    let dst_rect = RECT {
        left,
        top,
        right: left + fit_w,
        bottom: top + fit_h,
    };

    (src_rect, dst_rect)
}

/// 1:1 physical pixel mapping (no resampling!). If the encoder surface is padded
/// (e.g. 1366 -> 1376 for 16px macroblock alignment), places the image at (0, 0)
/// with exact 1:1 pixels and pads the right/bottom edge with black.
pub fn compute_1to1_pad_rects(crop_rect: RECT, out_w: u32, out_h: u32) -> (RECT, RECT) {
    let cw = (crop_rect.right - crop_rect.left).max(1).min(out_w as i32);
    let ch = (crop_rect.bottom - crop_rect.top).max(1).min(out_h as i32);
    (
        RECT {
            left: crop_rect.left,
            top: crop_rect.top,
            right: crop_rect.left + cw,
            bottom: crop_rect.top + ch,
        },
        RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        },
    )
}

/// Computes source and destination rectangles for `FixedRecordingDimension` mode:
/// crops a fixed `region_w x region_h` area from `crop_rect` using the chosen anchor/offset,
/// and pads with black if the window is smaller than the target region.
pub fn compute_fixed_region_rects(
    crop_rect: RECT,
    region_w: u32,
    region_h: u32,
    anchor: crate::config::AnchorMode,
    offset_x: i32,
    offset_y: i32,
) -> (RECT, RECT) {
    let win_w = (crop_rect.right - crop_rect.left).max(1);
    let win_h = (crop_rect.bottom - crop_rect.top).max(1);
    let rw = (region_w & !1).max(2) as i32;
    let rh = (region_h & !1).max(2) as i32;

    let (rel_x, rel_y) = match anchor {
        crate::config::AnchorMode::TopLeft => (0, 0),
        crate::config::AnchorMode::Center => ((win_w - rw) / 2, (win_h - rh) / 2),
        crate::config::AnchorMode::CustomOffset => (offset_x, offset_y),
    };

    let src_l = (crop_rect.left + rel_x).clamp(crop_rect.left, crop_rect.right);
    let src_t = (crop_rect.top + rel_y).clamp(crop_rect.top, crop_rect.bottom);
    let src_r = (crop_rect.left + rel_x + rw).clamp(src_l, crop_rect.right);
    let src_b = (crop_rect.top + rel_y + rh).clamp(src_t, crop_rect.bottom);

    let copy_w = (src_r - src_l).max(0);
    let copy_h = (src_b - src_t).max(0);

    let dst_l = if rel_x < 0 { (-rel_x).min(rw - copy_w) } else { 0 };
    let dst_t = if rel_y < 0 { (-rel_y).min(rh - copy_h) } else { 0 };

    (
        RECT {
            left: src_l,
            top: src_t,
            right: src_r,
            bottom: src_b,
        },
        RECT {
            left: dst_l,
            top: dst_t,
            right: dst_l + copy_w,
            bottom: dst_t + copy_h,
        },
    )
}

/// Saves a D3D11 `BGRA8` or `NV12` texture to a PNG file for Step 1 quality diagnostics.
pub fn debug_dump_texture_png(
    d3d: &D3D11Context,
    tex: &ID3D11Texture2D,
    out_path: &std::path::Path,
) -> Result<()> {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe {
        tex.GetDesc(&mut desc);
    }
    let stg_desc = D3D11_TEXTURE2D_DESC {
        Width: desc.Width,
        Height: desc.Height,
        MipLevels: 1,
        ArraySize: 1,
        Format: desc.Format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut stg: Option<ID3D11Texture2D> = None;
    unsafe {
        d3d.device
            .CreateTexture2D(&stg_desc, None, Some(&mut stg))
            .context("CreateTexture2D staging dump")?;
    }
    let stg = stg.context("staging null")?;
    unsafe {
        d3d.context.CopyResource(&stg, tex);
        d3d.context.Flush();
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        d3d.context
            .Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .context("Map staging dump")?;
    }

    let w = desc.Width as usize;
    let h = desc.Height as usize;
    let pitch = mapped.RowPitch as usize;
    let base = mapped.pData as *const u8;
    let mut rgba = vec![0u8; w * h * 4];

    if desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM {
        for y in 0..h {
            let row = unsafe { std::slice::from_raw_parts(base.add(y * pitch), w * 4) };
            for x in 0..w {
                let di = (y * w + x) * 4;
                let si = x * 4;
                rgba[di] = row[si + 2];
                rgba[di + 1] = row[si + 1];
                rgba[di + 2] = row[si];
                rgba[di + 3] = 255;
            }
        }
    } else if desc.Format == DXGI_FORMAT_NV12 {
        // BT.709 limited-range NV12 -> RGB for visual comparison
        for y in 0..h {
            let y_row = unsafe { std::slice::from_raw_parts(base.add(y * pitch), w) };
            let uv_row = unsafe {
                std::slice::from_raw_parts(base.add((h + y / 2) * pitch), w)
            };
            for x in 0..w {
                let yy = (y_row[x] as f64 - 16.0) * (255.0 / 219.0);
                let u = uv_row[x & !1] as f64 - 128.0;
                let v = uv_row[(x & !1) + 1] as f64 - 128.0;
                let r = (yy + 1.5748 * (v * 255.0 / 224.0)).round().clamp(0.0, 255.0) as u8;
                let g = (yy - 0.1873 * (u * 255.0 / 224.0) - 0.4681 * (v * 255.0 / 224.0))
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let b = (yy + 1.8556 * (u * 255.0 / 224.0)).round().clamp(0.0, 255.0) as u8;
                let di = (y * w + x) * 4;
                rgba[di] = r;
                rgba[di + 1] = g;
                rgba[di + 2] = b;
                rgba[di + 3] = 255;
            }
        }
    }

    unsafe {
        d3d.context.Unmap(&stg, 0);
    }

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::File::create(out_path)?;
    let mut enc = png::Encoder::new(file, desc.Width, desc.Height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&rgba)?;
    Ok(())
}

/// Reads a D3D11 `BGRA8` texture into a tightly-packed `width * height * 4` byte buffer
/// (cropping/padding to `out_w x out_h` with 1:1 physical pixels, no resampling).
pub fn read_bgra_frame_bytes(
    d3d: &D3D11Context,
    tex: &ID3D11Texture2D,
    out_w: u32,
    out_h: u32,
    staging: &mut Option<ID3D11Texture2D>,
) -> Result<Vec<u8>> {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_STAGING,
    };

    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe {
        tex.GetDesc(&mut desc);
    }

    let recreate = match staging {
        Some(s) => {
            let mut sd = D3D11_TEXTURE2D_DESC::default();
            unsafe { s.GetDesc(&mut sd) };
            sd.Width != desc.Width || sd.Height != desc.Height || sd.Format != desc.Format
        }
        None => true,
    };
    if recreate {
        let stg_desc = D3D11_TEXTURE2D_DESC {
            Width: desc.Width,
            Height: desc.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut stg = None;
        unsafe {
            d3d.device
                .CreateTexture2D(&stg_desc, None, Some(&mut stg))
                .context("CreateTexture2D staging bgra")?;
        }
        *staging = stg;
    }

    let stg = staging.as_ref().unwrap();
    unsafe {
        d3d.context.CopyResource(stg, tex);
    }
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        d3d.context
            .Map(stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .context("Map staging bgra")?;
    }

    let copy_w = desc.Width.min(out_w) as usize;
    let copy_h = desc.Height.min(out_h) as usize;
    let pitch = mapped.RowPitch as usize;
    let base = mapped.pData as *const u8;
    if base.is_null() || pitch < copy_w * 4 {
        unsafe {
            d3d.context.Unmap(stg, 0);
        }
        anyhow::bail!("Invalid mapped staging surface (null={})", base.is_null());
    }
    let mut out = vec![0u8; (out_w * out_h * 4) as usize];
    let dst_stride = (out_w * 4) as usize;

    for y in 0..copy_h {
        unsafe {
            std::ptr::copy_nonoverlapping(
                base.add(y * pitch),
                out.as_mut_ptr().add(y * dst_stride),
                copy_w * 4,
            );
        }
    }

    unsafe {
        d3d.context.Unmap(stg, 0);
    }
    Ok(out)
}
