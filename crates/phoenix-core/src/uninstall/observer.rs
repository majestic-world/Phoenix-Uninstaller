//! Read-only UI Automation sampling, off both the UI and process-wait threads.

use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::JobObjects::IsProcessInJob;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Variant::VT_R8;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationCondition,
    IUIAutomationElement, TreeScope_Subtree, UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId, UIA_NativeWindowHandlePropertyId,
    UIA_ProcessIdPropertyId, UIA_ProgressBarControlTypeId, UIA_RangeValueMaximumPropertyId,
    UIA_RangeValueMinimumPropertyId, UIA_RangeValueValuePropertyId,
};
use windows::Win32::UI::Controls::{PBS_MARQUEE, PROGRESS_CLASSW};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_STYLE, GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible,
    RealGetWindowClassW,
};
use windows::core::{BOOL, Result};

use super::{Owned, POLL_INTERVAL};

const PROVIDER_TIMEOUT_MS: u32 = 750;
const MAX_READING_AGE: Duration = Duration::from_secs(2);

/// The external uninstaller's last fresh RangeValue reading, before any phase weighting.
#[derive(Clone, Default)]
pub struct UninstallProgress(Arc<Mutex<Option<(Instant, u8)>>>);

impl UninstallProgress {
    /// None when the uninstaller has no readable bar, including an unresponsive provider.
    pub fn percent(&self) -> Option<u8> {
        self.0
            .lock()
            .unwrap()
            .filter(|(at, _)| at.elapsed() <= MAX_READING_AGE)
            .map(|(_, percent)| percent)
    }
}

pub(super) struct Observer {
    stop: Option<Sender<()>>,
    progress: UninstallProgress,
}

impl Observer {
    /// SAFETY: when present, `job` must stay valid until its handle has been duplicated.
    pub(super) unsafe fn start(
        root: u32,
        job: Option<HANDLE>,
        progress: &UninstallProgress,
    ) -> Self {
        let job = job.and_then(|job| {
            unsafe { BorrowedHandle::borrow_raw(job.0) }
                .try_clone_to_owned()
                .ok()
        });
        let (stop, stopped) = mpsc::channel();
        let shared = progress.clone();
        // Observation is optional. Neither a failed spawn nor a slow provider can
        // prevent finish, waiting for children, or checking the registry outcome.
        let _ = std::thread::Builder::new()
            .name("uninstaller-uia".into())
            .spawn(move || {
                if running(&stopped)
                    && unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok()
                {
                    observe(root, job, &stopped, &shared);
                    // All UIA interfaces have already been dropped on this MTA thread.
                    unsafe { CoUninitialize() };
                }
            });
        Self {
            stop: Some(stop),
            progress: progress.clone(),
        }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // Disconnect under the publication lock: an in-flight sample cannot revive
        // a completed run. This wakes an idle observer without joining a COM call.
        let mut reading = self.progress.0.lock().unwrap();
        self.stop.take();
        *reading = None;
    }
}

fn running(stopped: &Receiver<()>) -> bool {
    matches!(stopped.try_recv(), Err(TryRecvError::Empty))
}

fn observe(
    root: u32,
    job: Option<OwnedHandle>,
    stopped: &Receiver<()>,
    progress: &UninstallProgress,
) {
    let mut reader = None;
    let job = job.as_ref().map(|job| HANDLE(job.as_raw_handle()));
    let mut windows = Vec::<HWND>::new();
    loop {
        // Enumerate HWNDs, not the desktop UIA tree. Connect to a provider only
        // after verifying its process is the launch target or in its actual job.
        windows.clear();
        let result = unsafe {
            EnumWindows(
                Some(visible_window),
                LPARAM(std::ptr::from_mut(&mut windows) as isize),
            )
        };
        let mut sample = None;
        if result.is_ok() {
            for &window in &windows {
                if !running(stopped) {
                    return;
                }
                let pid = window_pid(window);
                let Some(_owner) = member(pid, root, job) else {
                    continue;
                };
                let Ok(reader) = reader.get_or_insert_with(Reader::new) else {
                    return;
                };
                let at = Instant::now();
                if let Some(percent) = reader.window_percent(window, pid)
                    && window_pid(window) == pid
                {
                    sample = Some((at, percent));
                    break;
                }
            }
        }
        {
            let mut reading = progress.0.lock().unwrap();
            if !running(stopped) {
                return;
            }
            *reading = sample;
        }
        if stopped.recv_timeout(POLL_INTERVAL) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

unsafe extern "system" fn visible_window(window: HWND, data: LPARAM) -> BOOL {
    if unsafe { IsWindowVisible(window) }.as_bool() {
        // EnumWindows invokes this callback synchronously on the calling thread.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(window);
    }
    BOOL(1)
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// Pin the owning process (and thus its PID) while querying this HWND's tree.
fn member(pid: u32, root: u32, job: Option<HANDLE>) -> Option<Owned> {
    if pid != root && job.is_none() {
        return None;
    }
    let process =
        Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    if pid != root {
        let mut in_job = BOOL(0);
        unsafe { IsProcessInJob(process.0, job, &mut in_job) }.ok()?;
        if !in_job.as_bool() {
            return None;
        }
    }
    Some(process)
}

struct Reader {
    automation: IUIAutomation2,
    progress_bar: IUIAutomationCondition,
    scoped_bars: Option<(u32, IUIAutomationCondition)>,
    cache: IUIAutomationCacheRequest,
}

impl Reader {
    fn new() -> Result<Self> {
        // UIAutomationCore can fail to initialize its property metadata when
        // multiple clients create their first property condition concurrently.
        static INITIALIZE: Mutex<()> = Mutex::new(());
        let _initializing = INITIALIZE.lock().unwrap();
        // SAFETY: the caller initialized COM; all interfaces stay on this thread.
        unsafe {
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            automation.SetConnectionTimeout(PROVIDER_TIMEOUT_MS)?;
            automation.SetTransactionTimeout(PROVIDER_TIMEOUT_MS)?;
            let progress_bar = automation.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &UIA_ProgressBarControlTypeId.0.into(),
            )?;
            let has_range = automation.CreatePropertyCondition(
                UIA_IsRangeValuePatternAvailablePropertyId,
                &true.into(),
            )?;
            let progress_bar = automation.CreateAndCondition(&progress_bar, &has_range)?;
            // Fetch one snapshot instead of making separate cross-process calls for each field.
            let cache = automation.CreateCacheRequest()?;
            for property in [
                UIA_ProcessIdPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_NativeWindowHandlePropertyId,
                UIA_RangeValueMinimumPropertyId,
                UIA_RangeValueMaximumPropertyId,
                UIA_RangeValueValuePropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            Ok(Self {
                automation,
                progress_bar,
                scoped_bars: None,
                cache,
            })
        }
    }

    fn window_percent(&mut self, window: HWND, pid: u32) -> Option<u8> {
        unsafe {
            // A target window can host a different application's controls. Filter
            // by owner inside UIA, before it fetches any RangeValue properties.
            if self.scoped_bars.as_ref().is_none_or(|(id, _)| *id != pid) {
                let owner = self
                    .automation
                    .CreatePropertyCondition(UIA_ProcessIdPropertyId, &(pid as i32).into())
                    .ok()?;
                let condition = self
                    .automation
                    .CreateAndCondition(&self.progress_bar, &owner)
                    .ok()?;
                self.scoped_bars = Some((pid, condition));
            }
            let (_, condition) = self.scoped_bars.as_ref()?;
            let root = self.automation.ElementFromHandle(window).ok()?;
            let bars = root
                .FindAllBuildCache(TreeScope_Subtree, condition, &self.cache)
                .ok()?;
            (0..bars.Length().ok()?).find_map(|i| bar_percent(&bars.GetElement(i).ok()?, pid))
        }
    }
}

fn bar_percent(bar: &IUIAutomationElement, pid: u32) -> Option<u8> {
    unsafe {
        if bar.CachedProcessId().ok()? as u32 != pid || bar.CachedIsOffscreen().ok()?.as_bool() {
            return None;
        }
        let window = bar.CachedNativeWindowHandle().ok()?;
        if !window.is_invalid() {
            if window_pid(window) != pid || !IsWindowVisible(window).as_bool() {
                return None;
            }
            // Some native proxies report a numeric range even for an animated marquee.
            if GetWindowLongW(window, GWL_STYLE) as u32 & PBS_MARQUEE != 0 {
                let mut class = [0u16; 64];
                let len = RealGetWindowClassW(window, &mut class) as usize;
                if class[..len] == *PROGRESS_CLASSW.as_wide() {
                    return None;
                }
            }
        }
        // Do not let UIA substitute a property's numeric default for a missing
        // provider value: an actual zero is meaningful progress.
        let range_property = |id| {
            let value = bar.GetCachedPropertyValueEx(id, true).ok()?;
            if value.vt() != VT_R8 {
                return None;
            }
            f64::try_from(&value).ok()
        };
        normalize(
            range_property(UIA_RangeValueMinimumPropertyId)?,
            range_property(UIA_RangeValueMaximumPropertyId)?,
            range_property(UIA_RangeValueValuePropertyId)?,
        )
    }
}

fn normalize(min: f64, max: f64, value: f64) -> Option<u8> {
    let span = max - min;
    if !span.is_finite() || span <= 0.0 || !(min..=max).contains(&value) {
        return None;
    }
    Some(((value - min) / span * 100.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn unusable_ranges_do_not_report_a_percentage() {
        for (min, max, value) in [
            (1.0, 1.0, 1.0),
            (20.0, 10.0, 15.0),
            (0.0, 100.0, f64::NAN),
            (0.0, f64::INFINITY, 10.0),
            (10.0, 20.0, 5.0),
            (10.0, 20.0, 25.0),
        ] {
            assert_eq!(normalize(min, max, value), None);
        }
    }
}
