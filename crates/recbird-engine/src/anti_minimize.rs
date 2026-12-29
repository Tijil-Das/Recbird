use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetWindow, GetWindowPlacement, IsIconic, IsWindow,
    IsZoomed, PostThreadMessageW, SetWindowPlacement, SetWindowPos, ShowWindow,
    TranslateMessage, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GW_HWNDPREV,
    HWND_BOTTOM, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
    WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_QUIT, WPF_RESTORETOMAXIMIZED,
};

#[derive(Debug, Clone)]
pub enum ProtectionNotice {
    BackedOff,
    ElevatedTarget,
}

struct HookSharedState {
    target_hwnd: isize,
    last_neighbor: Mutex<isize>,
    was_maximized: AtomicBool,
    recent_minimizes: Mutex<VecDeque<Instant>>,
    backoff_until: Mutex<Option<Instant>>,
    on_notice: Mutex<Option<Box<dyn Fn(ProtectionNotice) + Send + Sync>>>,
}

static ACTIVE_HOOK: Mutex<Option<Arc<HookSharedState>>> = Mutex::new(None);

pub struct AntiMinimizeGuard {
    thread_id: Arc<AtomicU32>,
    stop_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl AntiMinimizeGuard {
    pub fn start<F>(target_hwnd: isize, on_notice: F) -> Self
    where
        F: Fn(ProtectionNotice) + Send + Sync + 'static,
    {
        let hwnd = HWND(target_hwnd as *mut _);
        let initial_neighbor = unsafe { GetWindow(hwnd, GW_HWNDPREV).map(|h| h.0 as isize).unwrap_or(0) };
        let initial_max = unsafe { IsZoomed(hwnd).as_bool() };

        let shared = Arc::new(HookSharedState {
            target_hwnd,
            last_neighbor: Mutex::new(initial_neighbor),
            was_maximized: AtomicBool::new(initial_max),
            recent_minimizes: Mutex::new(VecDeque::new()),
            backoff_until: Mutex::new(None),
            on_notice: Mutex::new(Some(Box::new(on_notice))),
        });
        *ACTIVE_HOOK.lock() = Some(Arc::clone(&shared));

        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = Arc::clone(&thread_id);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name("recbird-anti-minimize".into())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                tid_clone.store(tid, Ordering::Release);

                let hook = SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZEEND,
                    None,
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );

                // Also poll neighbor & maximized state gently while not minimized
                let mut msg = MSG::default();
                while !stop_clone.load(Ordering::Relaxed) {
                    // Use GetMessageW; WM_QUIT breaks loop cleanly
                    let ret = GetMessageW(&mut msg, None, 0, 0);
                    if ret.0 <= 0 {
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !hook.is_invalid() {
                    let _ = UnhookWinEvent(hook);
                }
                *ACTIVE_HOOK.lock() = None;
            })
            .expect("spawn anti-minimize hook thread");

        Self {
            thread_id,
            stop_flag,
            handle: Some(handle),
        }
    }

    /// Updates the remembered z-order neighbor and maximized state when the window is not minimized.
    pub fn snapshot_placement(target_hwnd: isize) {
        if let Some(ref shared) = *ACTIVE_HOOK.lock() {
            if shared.target_hwnd != target_hwnd {
                return;
            }
            let hwnd = HWND(target_hwnd as *mut _);
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() && !IsIconic(hwnd).as_bool() {
                    shared.was_maximized.store(IsZoomed(hwnd).as_bool(), Ordering::Relaxed);
                    if let Ok(prev) = GetWindow(hwnd, GW_HWNDPREV) {
                        if !prev.0.is_null() {
                            *shared.last_neighbor.lock() = prev.0 as isize;
                        }
                    }
                }
            }
        }
    }

    pub fn stop(mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AntiMinimizeGuard {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_SYSTEM_MINIMIZESTART {
        return;
    }
    let shared_opt = ACTIVE_HOOK.lock().clone();
    let Some(shared) = shared_opt else {
        return;
    };
    if hwnd.0 as isize != shared.target_hwnd {
        return;
    }

    // Rapid-fight backoff check (>= 4 minimizes within 3 seconds -> back off 5 seconds)
    let now = Instant::now();
    {
        let mut backoff = shared.backoff_until.lock();
        if let Some(until) = *backoff {
            if now < until {
                return;
            }
            *backoff = None;
        }
        let mut q = shared.recent_minimizes.lock();
        q.push_back(now);
        while let Some(&front) = q.front() {
            if now.duration_since(front) > Duration::from_secs(3) {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= 4 {
            *backoff = Some(now + Duration::from_secs(5));
            q.clear();
            if let Some(ref cb) = *shared.on_notice.lock() {
                cb(ProtectionNotice::BackedOff);
            }
            return;
        }
    }

    // Restore without activating
    unsafe {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let was_max = shared.was_maximized.load(Ordering::Relaxed);
        if GetWindowPlacement(hwnd, &mut wp).is_ok() {
            wp.showCmd = SW_SHOWNOACTIVATE.0 as u32;
            if was_max {
                wp.flags |= WPF_RESTORETOMAXIMIZED;
            }
            if SetWindowPlacement(hwnd, &wp).is_err() {
                // Likely elevated target when Recbird is not elevated
                if let Some(ref cb) = *shared.on_notice.lock() {
                    cb(ProtectionNotice::ElevatedTarget);
                }
                return;
            }
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        // Put back behind remembered neighbor (or HWND_BOTTOM), without activating
        let neighbor_raw = *shared.last_neighbor.lock();
        let insert_after = if neighbor_raw != 0 && IsWindow(Some(HWND(neighbor_raw as *mut _))).as_bool() {
            HWND(neighbor_raw as *mut _)
        } else {
            HWND_BOTTOM
        };
        let _ = SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
