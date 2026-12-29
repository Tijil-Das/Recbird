use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HALFTONE, HDC, HMONITOR, MONITORINFOEXW, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindowDisplayAffinity, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    SetWindowDisplayAffinity, SetWindowLongW, WindowFromPoint, GA_ROOT, GWL_EXSTYLE,
    WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowRectInfo {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WindowRectInfo {
    pub fn width(&self) -> u32 {
        (self.right - self.left).max(0) as u32
    }
    pub fn height(&self) -> u32 {
        (self.bottom - self.top).max(0) as u32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class_name: String,
    pub process_name: String,
    pub exe_path: String,
    pub window_rect: WindowRectInfo,
    pub extended_bounds: WindowRectInfo,
    pub dpi: u32,
    pub is_visible: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_cloaked: bool,
    pub is_tool_window: bool,
    pub is_chromium: bool,
    pub occlusion_disabled: bool,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub hmonitor: isize,
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

pub fn enumerate_windows(include_all: bool, own_pid: u32) -> Vec<WindowInfo> {
    struct EnumCtx {
        include_all: bool,
        own_pid: u32,
        results: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx) };
        if let Some(info) = inspect_window(hwnd) {
            if info.pid == ctx.own_pid {
                return BOOL(1);
            }
            if !ctx.include_all {
                if !info.is_visible || info.is_cloaked || info.is_tool_window || info.title.is_empty()
                {
                    return BOOL(1);
                }
                if info.extended_bounds.width() < 16 || info.extended_bounds.height() < 16 {
                    return BOOL(1);
                }
            }
            ctx.results.push(info);
        }
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        include_all,
        own_pid,
        results: Vec::new(),
    };

    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    ctx.results
}

pub fn inspect_window(hwnd: HWND) -> Option<WindowInfo> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }

        let is_visible = IsWindowVisible(hwnd).as_bool();
        let is_minimized = IsIconic(hwnd).as_bool();
        let is_maximized = IsZoomed(hwnd).as_bool();

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;

        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        let is_cloaked = cloaked != 0;

        let title_len = GetWindowTextLengthW(hwnd);
        let title = if title_len > 0 {
            let mut buf = vec![0u16; (title_len + 1) as usize];
            let n = GetWindowTextW(hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        };

        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));

        let exe_path = query_process_exe_path(pid).unwrap_or_default();
        let process_name = PathBuf::from(&exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();

        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let mut ext = wr;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );

        let dpi = GetDpiForWindow(hwnd);
        let mut affinity = 0u32;
        let _ = GetWindowDisplayAffinity(hwnd, &mut affinity);
        let is_protected =
            affinity == WDA_EXCLUDEFROMCAPTURE.0 || affinity == WDA_MONITOR.0;

        let is_chromium = is_chromium_target(&process_name, &class_name);
        let occlusion_disabled = if is_chromium {
            read_process_command_line(pid)
                .map(|cmd| has_occlusion_disabled_flag(&cmd))
                .unwrap_or(false)
        } else {
            false
        };

        Some(WindowInfo {
            hwnd: hwnd.0 as isize,
            pid,
            title,
            class_name,
            process_name,
            exe_path,
            window_rect: WindowRectInfo {
                left: wr.left,
                top: wr.top,
                right: wr.right,
                bottom: wr.bottom,
            },
            extended_bounds: WindowRectInfo {
                left: ext.left,
                top: ext.top,
                right: ext.right,
                bottom: ext.bottom,
            },
            dpi: if dpi == 0 { 96 } else { dpi },
            is_visible,
            is_minimized,
            is_maximized,
            is_cloaked,
            is_tool_window,
            is_chromium,
            occlusion_disabled,
            is_protected,
        })
    }
}

pub fn get_foreground_window_info() -> Option<WindowInfo> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        None
    } else {
        inspect_window(hwnd)
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn mon_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hmonitor, &mut info as *mut _ as *mut _).as_bool() } {
            let r = info.monitorInfo.rcMonitor;
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..end]);
            out.push(MonitorInfo {
                hmonitor: hmonitor.0 as isize,
                name,
                left: r.left,
                top: r.top,
                width: (r.right - r.left).max(0) as u32,
                height: (r.bottom - r.top).max(0) as u32,
                is_primary: (info.monitorInfo.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(mon_proc),
            LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
        );
    }
    monitors
}

fn query_process_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if ok {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

fn is_chromium_target(process_name: &str, class_name: &str) -> bool {
    let p = process_name.to_ascii_lowercase();
    class_name.starts_with("Chrome_WidgetWin_")
        || matches!(
            p.as_str(),
            "chrome.exe" | "msedge.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe" | "arc.exe"
        )
}

/// Enables Per-Monitor V2 DPI awareness for the current process.
pub fn enable_per_monitor_v2_dpi() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Excludes a floating overlay/bar window from screen capture (`WDA_EXCLUDEFROMCAPTURE`)
/// and prevents it from stealing focus (`WS_EX_NOACTIVATE`).
pub fn configure_showup_bar_hwnd(hwnd_raw: isize) {
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 as i32));
    }
}

/// Returns the root window currently under the mouse cursor (excluding `own_pid`).
pub fn window_under_cursor(own_pid: u32) -> Option<WindowInfo> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hit = WindowFromPoint(pt);
        if hit.0.is_null() {
            return None;
        }
        let root = GetAncestor(hit, GA_ROOT);
        let target = if root.0.is_null() { hit } else { root };
        let info = inspect_window(target)?;
        if info.pid == own_pid {
            return None;
        }
        Some(info)
    }
}

/// Captures a downscaled PNG thumbnail (`data:image/png;base64,...`) of a window for the picker UI.
pub fn capture_window_thumbnail_base64(hwnd_raw: isize, max_w: u32, max_h: u32) -> Option<String> {
    let hwnd = HWND(hwnd_raw as *mut _);
    let info = inspect_window(hwnd)?;
    let src_w = info.window_rect.width().max(1) as i32;
    let src_h = info.window_rect.height().max(1) as i32;
    if info.is_minimized || src_w < 8 || src_h < 8 {
        return None;
    }

    let scale = (max_w as f64 / src_w as f64).min(max_h as f64 / src_h as f64).min(1.0);
    let dst_w = ((src_w as f64 * scale).round() as i32).max(16);
    let dst_h = ((src_h as f64 * scale).round() as i32).max(16);

    unsafe {
        let screen_dc = GetDC(None);
        let src_dc = CreateCompatibleDC(Some(screen_dc));
        let src_bmp = CreateCompatibleBitmap(screen_dc, src_w, src_h);
        let old_src = SelectObject(src_dc, src_bmp.into());

        // PW_RENDERFULLCONTENT = 2
        let ok = PrintWindow(hwnd, src_dc, PRINT_WINDOW_FLAGS(2)).as_bool();
        if !ok {
            let win_dc = GetDC(Some(hwnd));
            let _ = BitBlt(src_dc, 0, 0, src_w, src_h, Some(win_dc), 0, 0, SRCCOPY);
            ReleaseDC(Some(hwnd), win_dc);
        }

        let dst_dc = CreateCompatibleDC(Some(screen_dc));
        let dst_bmp = CreateCompatibleBitmap(screen_dc, dst_w, dst_h);
        let old_dst = SelectObject(dst_dc, dst_bmp.into());
        SetStretchBltMode(dst_dc, HALFTONE);
        let _ = StretchBlt(dst_dc, 0, 0, dst_w, dst_h, Some(src_dc), 0, 0, src_w, src_h, SRCCOPY);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dst_w,
                biHeight: -dst_h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (dst_w * dst_h * 4) as usize];
        let lines = GetDIBits(
            dst_dc,
            dst_bmp,
            0,
            dst_h as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(dst_dc, old_dst);
        let _ = DeleteObject(dst_bmp.into());
        let _ = DeleteDC(dst_dc);

        SelectObject(src_dc, old_src);
        let _ = DeleteObject(src_bmp.into());
        let _ = DeleteDC(src_dc);
        ReleaseDC(None, screen_dc);

        if lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA in place
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, dst_w as u32, dst_h as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().ok()?;
            writer.write_image_data(&bgra).ok()?;
        }

        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        Some(format!("data:image/png;base64,{b64}"))
    }
}

/// Checks whether a Chromium command line already disables `CalculateNativeWinOcclusion`.
pub fn has_occlusion_disabled_flag(cmd_line: &str) -> bool {
    // Look for `--disable-features=...` containing `CalculateNativeWinOcclusion`
    let mut i = 0;
    let bytes = cmd_line.as_bytes();
    while i < bytes.len() {
        if let Some(rel) = cmd_line[i..].find("--disable-features=") {
            let start = i + rel + "--disable-features=".len();
            let rest = &cmd_line[start..];
            let end = rest.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(rest.len());
            let val = &rest[..end];
            if val.split(',').any(|f| f.trim() == "CalculateNativeWinOcclusion") {
                return true;
            }
            i = start + end;
        } else {
            break;
        }
    }
    false
}

/// Reads the command line of `pid` via `NtQueryInformationProcess(ProcessCommandLineInformation = 60)`.
pub fn read_process_command_line(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }
    type NtQueryFn = unsafe extern "system" fn(
        windows::Win32::Foundation::HANDLE,
        u32,
        *mut core::ffi::c_void,
        u32,
        *mut u32,
    ) -> i32;

    unsafe {
        let ntdll = libloading::Library::new("ntdll.dll").ok()?;
        let func: libloading::Symbol<NtQueryFn> = ntdll.get(b"NtQueryInformationProcess").ok()?;
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u8; 8192];
        let mut ret_len = 0u32;
        let status = func(
            handle,
            60, // ProcessCommandLineInformation
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut ret_len,
        );
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if status < 0 {
            return None;
        }
        let us = &*(buf.as_ptr() as *const UnicodeString);
        if us.buffer.is_null() || us.length == 0 {
            return None;
        }
        let slice = std::slice::from_raw_parts(us.buffer, (us.length / 2) as usize);
        Some(String::from_utf16_lossy(slice))
    }
}

fn find_pids_for_exe(exe_path: &str) -> Vec<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if let Some(p) = query_process_exe_path(entry.th32ProcessID) {
                    if p.eq_ignore_ascii_case(exe_path) {
                        pids.push(entry.th32ProcessID);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    pids
}

/// Gracefully closes all processes of `exe_path`, waits for every process to exit,
/// relaunches with `--disable-features=CalculateNativeWinOcclusion` (preserving args & session),
/// verifies the new process command line, and returns the new `WindowInfo`.
pub fn relaunch_chromium_gracefully(exe_path: &str, pid: u32) -> anyhow::Result<WindowInfo> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    let old_cmd = read_process_command_line(pid).unwrap_or_default();
    let pids = find_pids_for_exe(exe_path);

    // Gracefully close all top-level windows belonging to those PIDs
    let windows = enumerate_windows(true, std::process::id());
    for w in windows {
        if pids.contains(&w.pid) {
            unsafe {
                let _ = PostMessageW(Some(HWND(w.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    // Wait up to 15s for every process from that executable to exit (including background mode)
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if find_pids_for_exe(exe_path).is_empty() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!(
                "Browser still has background processes running. Please close it completely and try again."
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }

    // Preserve existing args (skipping argv[0] and merging --disable-features)
    let mut args = Vec::new();
    let mut merged_disable = false;
    let mut has_restore = false;
    for tok in split_windows_args(&old_cmd).into_iter().skip(1) {
        if tok.starts_with("--disable-features=") {
            let val = &tok["--disable-features=".len()..];
            if val.split(',').any(|f| f.trim() == "CalculateNativeWinOcclusion") {
                args.push(tok);
            } else {
                args.push(format!("{tok},CalculateNativeWinOcclusion"));
            }
            merged_disable = true;
        } else {
            if tok == "--restore-last-session" {
                has_restore = true;
            }
            args.push(tok);
        }
    }
    if !merged_disable {
        args.push("--disable-features=CalculateNativeWinOcclusion".to_string());
    }
    if !has_restore {
        args.push("--restore-last-session".to_string());
    }

    let child = std::process::Command::new(exe_path).args(&args).spawn()?;
    let new_pid = child.id();

    // Wait up to 10s for the new window to appear
    let win_deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let new_win = loop {
        let wins = enumerate_windows(false, std::process::id());
        if let Some(w) = wins
            .into_iter()
            .find(|w| w.exe_path.eq_ignore_ascii_case(exe_path))
        {
            break w;
        }
        if std::time::Instant::now() >= win_deadline {
            anyhow::bail!("Browser relaunched, but no window appeared within 10 seconds.");
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    };

    // Verify the command line on the new process
    let verified = read_process_command_line(new_win.pid)
        .or_else(|| read_process_command_line(new_pid))
        .map(|c| has_occlusion_disabled_flag(&c))
        .unwrap_or(false);

    if !verified {
        anyhow::bail!(
            "Browser relaunched, but --disable-features=CalculateNativeWinOcclusion was not detected on the new process."
        );
    }

    Ok(new_win)
}

fn split_windows_args(cmd: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in cmd.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}
