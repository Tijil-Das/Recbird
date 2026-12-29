use crate::gpu::D3D11Context;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{Interface, IInspectable};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
    GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

#[derive(Clone)]
pub struct CapturedFrame {
    pub texture: ID3D11Texture2D,
    pub content_size: SizeInt32,
}

unsafe impl Send for CapturedFrame {}

pub struct WgcCapture {
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    latest: Arc<Mutex<Option<CapturedFrame>>>,
    closed: Arc<AtomicBool>,
    token: i64,
    last_pool_size: SizeInt32,
    d3d: Arc<D3D11Context>,
}

impl WgcCapture {
    pub fn start_window(
        d3d: Arc<D3D11Context>,
        hwnd: HWND,
        capture_cursor: bool,
        include_secondary: bool,
    ) -> Result<Self> {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .context("IGraphicsCaptureItemInterop factory")?;
        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForWindow(hwnd)
                .context("CreateForWindow failed (invalid or protected HWND)")?
        };
        Self::start_item(d3d, item, capture_cursor, include_secondary)
    }

    pub fn start_monitor(
        d3d: Arc<D3D11Context>,
        hmonitor: HMONITOR,
        capture_cursor: bool,
    ) -> Result<Self> {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .context("IGraphicsCaptureItemInterop factory")?;
        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForMonitor(hmonitor)
                .context("CreateForMonitor failed")?
        };
        Self::start_item(d3d, item, capture_cursor, false)
    }

    fn start_item(
        d3d: Arc<D3D11Context>,
        item: GraphicsCaptureItem,
        capture_cursor: bool,
        include_secondary: bool,
    ) -> Result<Self> {
        let item_size = item.Size().context("GraphicsCaptureItem::Size")?;
        let pool_size = SizeInt32 {
            Width: item_size.Width.max(2),
            Height: item_size.Height.max(2),
        };

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            pool_size,
        )
        .context("Direct3D11CaptureFramePool::CreateFreeThreaded")?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .context("CreateCaptureSession")?;

        // Best-effort OS feature toggles (cursor, borderless, secondary windows)
        let _ = session.SetIsCursorCaptureEnabled(capture_cursor);
        let _ = session.SetIsBorderRequired(false);
        if include_secondary {
            let _ = session.SetIncludeSecondaryWindows(true);
        }

        let latest = Arc::new(Mutex::new(None));
        let latest_cb = Arc::clone(&latest);
        let closed = Arc::new(AtomicBool::new(false));
        let closed_cb = Arc::clone(&closed);
        let d3d_cb = Arc::clone(&d3d);

        let token = frame_pool
            .FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                move |pool, _| {
                    if closed_cb.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if let Some(pool) = pool.as_ref() {
                        if let Ok(frame) = pool.TryGetNextFrame() {
                            if let Ok(tex) = extract_texture(&frame) {
                                if let Ok(sz) = frame.ContentSize() {
                                    // Copy into an owned GPU texture before `frame` drops and returns its buffer to WGC's pool
                                    let mut desc = windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC::default();
                                    unsafe { tex.GetDesc(&mut desc); }
                                    if let Ok(owned) = d3d_cb.create_texture_2d(
                                        desc.Width.max(2),
                                        desc.Height.max(2),
                                        desc.Format,
                                        (windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET
                                            | windows::Win32::Graphics::Direct3D11::D3D11_BIND_SHADER_RESOURCE)
                                            .0 as u32,
                                    ) {
                                        unsafe { d3d_cb.context.CopyResource(&owned, &tex); }
                                        *latest_cb.lock() = Some(CapturedFrame {
                                            texture: owned,
                                            content_size: sz,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    Ok(())
                },
            ))
            .context("FrameArrived subscribe")?;

        session.StartCapture().context("StartCapture")?;

        Ok(Self {
            frame_pool,
            session,
            latest,
            closed,
            token,
            last_pool_size: pool_size,
            d3d,
        })
    }

    /// Takes the latest captured frame and recreates the frame pool if content size changed.
    pub fn take_or_peek_latest(&mut self) -> Option<CapturedFrame> {
        self.latest.lock().take()
    }

    pub fn stop(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.frame_pool.RemoveFrameArrived(self.token);
        *self.latest.lock() = None;
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
        // Allow in-flight WinRT GraphicsCapture.dll threadpool callbacks to unwind before DLL unload
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

impl Drop for WgcCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn extract_texture(frame: &Direct3D11CaptureFrame) -> Result<ID3D11Texture2D> {
    let surface = frame.Surface()?;
    let access: IDirect3DDxgiInterfaceAccess = surface.cast()?;
    let tex: ID3D11Texture2D = unsafe { access.GetInterface()? };
    Ok(tex)
}
