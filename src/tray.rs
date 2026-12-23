use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HANDLE, HWND, LPARAM, POINT,
    SetLastError, WPARAM,
};
use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, HMENU, IDI_APPLICATION, IDYES, LoadIconW, MB_DEFBUTTON2,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO, MF_GRAYED, MF_STRING, MSG, MessageBoxW, PM_REMOVE, PeekMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_HIDE, SW_SHOW, SetForegroundWindow,
    ShowWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage,
    WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WM_QUIT, WM_RBUTTONUP, WNDCLASSW,
};

use crate::config::Config;
use crate::monitor::{MemorySnapshot, Monitor};
use crate::safety::{AlertLevel, AlertTracker, evaluate_threshold, is_protected};

const ICON_ID: u32 = 1;
const TRAY_CALLBACK_MESSAGE: u32 = WM_APP + 1;
const COMMAND_PAUSE_RESUME: usize = 1001;
const COMMAND_EXIT: usize = 1002;
const COMMAND_TRIM_SAFE: usize = 1003;

#[derive(Clone)]
struct SafeProcessCandidate {
    pid: u32,
    name: String,
    start_time: u64,
    memory_mb: f64,
}

static PAUSED: AtomicBool = AtomicBool::new(false);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static MENU_ERROR: AtomicBool = AtomicBool::new(false);
static RAM_USAGE_BITS: AtomicU32 = AtomicU32::new(0);
static USED_RAM_MB: AtomicU64 = AtomicU64::new(0);
static TOTAL_RAM_MB: AtomicU64 = AtomicU64::new(0);
static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);
static CURRENT_TOOLTIP: Mutex<String> = Mutex::new(String::new());
static LATEST_SAFE_PROCESS: Mutex<Option<SafeProcessCandidate>> = Mutex::new(None);
static LATEST_WARNING_PROCESS: Mutex<Option<SafeProcessCandidate>> = Mutex::new(None);

pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    let name = wide_string("Local\\CrashGuardian.SingleInstance");
    unsafe { SetLastError(ERROR_SUCCESS) };
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(format!(
            "Could not create the single-instance mutex: {}",
            std::io::Error::last_os_error()
        ));
    }

    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if unsafe { CloseHandle(handle) } == 0 {
            return Err(format!(
                "Could not close the duplicate-instance mutex handle: {}",
                std::io::Error::last_os_error()
            ));
        }
        return Ok(None);
    }

    Ok(Some(SingleInstanceGuard(handle)))
}

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn run(config: Config, monitor: &mut Monitor, keep_console: bool) -> Result<(), String> {
    PAUSED.store(false, Ordering::Relaxed);
    EXIT_REQUESTED.store(false, Ordering::Relaxed);
    MENU_ERROR.store(false, Ordering::Relaxed);
    let mut tray = Tray::new()?;
    let console_hidden = !keep_console && tray.hide_console_if_owned();
    let console_visible = keep_console;

    if console_visible {
        println!("CrashGuardian v1.0 - System Tray Monitor");
        println!(
            "Polling every {} ms | WARNING: {:.1}% | CRITICAL: {:.1}% | {}",
            config.poll_interval_ms,
            config.warning_threshold_percent,
            config.critical_threshold_percent,
            crate::actions::status()
        );
    }

    let mut alert_tracker = AlertTracker::default();
    let mut last_poll_started = None;
    let mut next_poll = Instant::now();
    let mut latest_usage = 0.0;
    let mut previous_pause_state = false;
    let poll_interval = Duration::from_millis(config.poll_interval_ms);

    let loop_result = (|| {
        loop {
            if !tray.pump_messages() || EXIT_REQUESTED.load(Ordering::Relaxed) {
                break;
            }
            if MENU_ERROR.swap(false, Ordering::Relaxed) {
                return Err("A Win32 tray-menu operation failed.".to_owned());
            }

            let paused = PAUSED.load(Ordering::Relaxed);
            if paused != previous_pause_state {
                tray.update_tooltip(latest_usage, paused)?;
                alert_tracker.reset_poll_streak();
                last_poll_started = None;
                if console_visible {
                    println!("Monitoring {}.", if paused { "paused" } else { "resumed" });
                }
                previous_pause_state = paused;
                if !paused {
                    next_poll = Instant::now();
                }
            }

            if !paused && Instant::now() >= next_poll {
                let started = Instant::now();
                let poll_stalled = last_poll_started
                    .map(|last: Instant| {
                        started.saturating_duration_since(last) > Duration::from_secs(4)
                    })
                    .unwrap_or(false);
                last_poll_started = Some(started);
                let snapshot = monitor.snapshot();
                latest_usage = snapshot.usage_percent;
                update_shared_ram_summary(&snapshot);
                let alert = alert_tracker.observe(
                    snapshot.usage_percent,
                    config.warning_threshold_percent,
                    config.critical_threshold_percent,
                    poll_stalled,
                    Instant::now(),
                );
                let candidate = snapshot
                    .top_processes
                    .iter()
                    .find(|process| !is_protected(&process.name, &config.protected_processes))
                    .map(|process| SafeProcessCandidate {
                        pid: process.pid,
                        name: process.name.clone(),
                        start_time: process.start_time,
                        memory_mb: process.memory_mb,
                    });
                set_latest_safe_process(candidate.clone())?;

                tray.update_tooltip(snapshot.usage_percent, false)?;
                if console_visible {
                    print_snapshot(&snapshot, &config);
                }

                if let Some(alert) = alert {
                    let body = notification_body(candidate.as_ref());
                    tray.show_alert(alert, snapshot.usage_percent, &body)?;
                    set_latest_warning_process(candidate)?;
                    if console_visible {
                        let level = match alert {
                            AlertLevel::Warning => "WARNING",
                            AlertLevel::Critical => "CRITICAL",
                            AlertLevel::Normal => unreachable!(),
                        };
                        eprintln!("[ALERT][{level}] {body}");
                    }
                }

                next_poll = started + poll_interval;
            }

            thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    })();

    if let Err(error) = loop_result {
        if console_hidden {
            tray.show_console();
        }
        return Err(error);
    }

    let shutdown_result = tray.shutdown();
    if shutdown_result.is_err() && console_hidden {
        tray.show_console();
    }
    shutdown_result
}

fn print_snapshot(snapshot: &MemorySnapshot, config: &Config) {
    print!("\x1b[2J\x1b[H");
    println!("CrashGuardian v1.0 - System Tray Monitor");
    println!(
        "Total RAM: {:.0} MB | Used RAM: {:.0} MB | Usage: {:.1}%",
        snapshot.total_mb, snapshot.used_mb, snapshot.usage_percent
    );

    match evaluate_threshold(
        snapshot.usage_percent,
        config.warning_threshold_percent,
        config.critical_threshold_percent,
    ) {
        AlertLevel::Critical => println!(
            "[CRITICAL] RAM usage is {:.1}% (threshold {:.1}%)",
            snapshot.usage_percent, config.critical_threshold_percent
        ),
        AlertLevel::Warning => println!(
            "[WARNING] RAM usage is {:.1}% (threshold {:.1}%)",
            snapshot.usage_percent, config.warning_threshold_percent
        ),
        AlertLevel::Normal => println!("Status: Normal"),
    }

    println!("\nTop 5 memory-consuming processes:");
    for process in &snapshot.top_processes {
        let state = if is_protected(&process.name, &config.protected_processes) {
            "[PROTECTED]"
        } else {
            "[SAFE]"
        };
        println!(
            "{:>7} | {:<32} | {:>9.1} MB | {}",
            process.pid, process.name, process.memory_mb, state
        );
    }
}

fn update_shared_ram_summary(snapshot: &MemorySnapshot) {
    RAM_USAGE_BITS.store(snapshot.usage_percent.to_bits(), Ordering::Relaxed);
    USED_RAM_MB.store(snapshot.used_mb.round() as u64, Ordering::Relaxed);
    TOTAL_RAM_MB.store(snapshot.total_mb.round() as u64, Ordering::Relaxed);
}

fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn fill_wide_buffer<const N: usize>(buffer: &mut [u16; N], value: &str) {
    buffer.fill(0);
    for (slot, unit) in buffer
        .iter_mut()
        .take(N.saturating_sub(1))
        .zip(value.encode_utf16())
    {
        *slot = unit;
    }
}

fn notification_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW::default();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = ICON_ID;
    data
}

fn set_menu_error() {
    MENU_ERROR.store(true, Ordering::Relaxed);
}

fn callback_event_matches(lparam: LPARAM, event: u32) -> bool {
    let callback = lparam as usize;
    callback == event as usize || (callback & 0xFFFF) as u32 == event
}

fn is_balloon_user_click(lparam: LPARAM) -> bool {
    callback_event_matches(lparam, NIN_BALLOONUSERCLICK)
}

fn latest_safe_process() -> Result<Option<SafeProcessCandidate>, String> {
    LATEST_SAFE_PROCESS
        .lock()
        .map(|candidate| candidate.clone())
        .map_err(|_| "Could not read the latest safe-process alert.".to_owned())
}

fn notification_body(candidate: Option<&SafeProcessCandidate>) -> String {
    let Some(process) = candidate else {
        return "System memory is very high. Click here to review safe recovery options."
            .to_owned();
    };

    let memory = if process.memory_mb >= 1024.0 {
        format!("{:.1} GB", process.memory_mb / 1024.0)
    } else {
        format!("{:.0} MB", process.memory_mb)
    };
    format!(
        "{} is using about {memory}. Click here if you want to safely trim its memory.",
        process.name
    )
}

fn set_latest_safe_process(candidate: Option<SafeProcessCandidate>) -> Result<(), String> {
    let mut latest = LATEST_SAFE_PROCESS
        .lock()
        .map_err(|_| "Could not update the latest safe process.".to_owned())?;
    *latest = candidate;
    Ok(())
}

fn latest_warning_process() -> Result<Option<SafeProcessCandidate>, String> {
    LATEST_WARNING_PROCESS
        .lock()
        .map(|candidate| candidate.clone())
        .map_err(|_| "Could not read the process associated with the latest warning.".to_owned())
}

fn set_latest_warning_process(candidate: Option<SafeProcessCandidate>) -> Result<(), String> {
    let mut latest = LATEST_WARNING_PROCESS.lock().map_err(|_| {
        "Could not update the process associated with the latest warning.".to_owned()
    })?;
    *latest = candidate;
    Ok(())
}

fn show_message_box(text: &str, title: &str, style: u32) -> Result<i32, String> {
    let text = wide_string(text);
    let title = wide_string(title);
    let result = unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            style | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    if result == 0 {
        return Err(format!(
            "Could not show a CrashGuardian confirmation dialog: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(result)
}

fn request_safe_process_trim(candidate: Option<SafeProcessCandidate>) -> Result<(), String> {
    let Some(candidate) = candidate else {
        show_message_box(
            "No safe process is currently available to trim.",
            "CrashGuardian",
            MB_OK | MB_ICONINFORMATION,
        )?;
        return Ok(());
    };

    let prompt = format!(
        "Trim the working set of {} (PID {}, {:.1} MB)?\n\nThis requests memory recovery only. The app will NOT be closed.\n\nContinue?",
        candidate.name, candidate.pid, candidate.memory_mb
    );
    if show_message_box(
        &prompt,
        "Confirm memory trim",
        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
    )? != IDYES
    {
        return Ok(());
    }

    match crate::actions::trim_process_memory_if_matches(
        candidate.pid,
        &candidate.name,
        candidate.start_time,
    ) {
        Ok(()) => {
            let result = format!(
                "Windows accepted the working-set trim request for {} (PID {}). The app was not closed.",
                candidate.name, candidate.pid
            );
            show_message_box(&result, "Memory trim requested", MB_OK | MB_ICONINFORMATION)?;
        }
        Err(error) => {
            let result = format!("Trim was not performed: {error}");
            show_message_box(&result, "Memory trim refused", MB_OK | MB_ICONERROR)?;
        }
    }

    Ok(())
}

fn show_context_menu(hwnd: HWND) -> Result<(), String> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return Err(format!(
            "Could not create tray menu: {}",
            std::io::Error::last_os_error()
        ));
    }
    let menu = MenuHandle(menu);
    let usage = f32::from_bits(RAM_USAGE_BITS.load(Ordering::Relaxed));
    let used = USED_RAM_MB.load(Ordering::Relaxed);
    let total = TOTAL_RAM_MB.load(Ordering::Relaxed);
    let paused = PAUSED.load(Ordering::Relaxed);
    let candidate = latest_safe_process()?;
    let summary = wide_string(&format!("RAM: {usage:.1}% ({used}/{total} MB)"));
    let trim = wide_string("Trim Top Safe Process...");
    let toggle = wide_string(if paused {
        "Resume monitoring"
    } else {
        "Pause monitoring"
    });
    let exit = wide_string("Exit");

    unsafe {
        if AppendMenuW(menu.0, MF_STRING | MF_GRAYED, 0, summary.as_ptr()) == 0
            || AppendMenuW(
                menu.0,
                MF_STRING | if candidate.is_none() { MF_GRAYED } else { 0 },
                COMMAND_TRIM_SAFE,
                trim.as_ptr(),
            ) == 0
            || AppendMenuW(menu.0, MF_STRING, COMMAND_PAUSE_RESUME, toggle.as_ptr()) == 0
            || AppendMenuW(menu.0, MF_STRING, COMMAND_EXIT, exit.as_ptr()) == 0
        {
            return Err(format!(
                "Could not populate tray menu: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) == 0 {
            return Err(format!(
                "Could not locate cursor for tray menu: {}",
                std::io::Error::last_os_error()
            ));
        }
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu.0,
            TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        if PostMessageW(hwnd, WM_NULL, 0, 0) == 0 {
            return Err(format!(
                "Could not complete tray menu interaction: {}",
                std::io::Error::last_os_error()
            ));
        }

        match command as usize {
            COMMAND_TRIM_SAFE => request_safe_process_trim(candidate)?,
            COMMAND_PAUSE_RESUME => {
                PAUSED.store(!paused, Ordering::Relaxed);
            }
            COMMAND_EXIT => EXIT_REQUESTED.store(true, Ordering::Relaxed),
            _ => {}
        }
    }

    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    _wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        if message == TASKBAR_CREATED_MESSAGE.load(Ordering::Relaxed) {
            if restore_tray_icon(hwnd).is_err() {
                set_menu_error();
            }
            return 0;
        } else if message == TRAY_CALLBACK_MESSAGE {
            if is_balloon_user_click(lparam) {
                let result = latest_warning_process().and_then(|candidate| {
                    let candidate = match candidate {
                        Some(candidate) => Some(candidate),
                        None => latest_safe_process()?,
                    };
                    request_safe_process_trim(candidate)
                });
                if result.is_err() {
                    set_menu_error();
                }
                return 0;
            } else if callback_event_matches(lparam, WM_RBUTTONUP)
                || callback_event_matches(lparam, WM_CONTEXTMENU)
            {
                if show_context_menu(hwnd).is_err() {
                    set_menu_error();
                }
                return 0;
            }
        } else if message == WM_CLOSE {
            EXIT_REQUESTED.store(true, Ordering::Relaxed);
            return 0;
        } else if message == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }

        DefWindowProcW(hwnd, message, _wparam, lparam)
    }));

    match result {
        Ok(value) => value,
        Err(_) => {
            set_menu_error();
            unsafe { DefWindowProcW(hwnd, message, _wparam, lparam) }
        }
    }
}

struct MenuHandle(HMENU);

impl Drop for MenuHandle {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

struct Tray {
    hwnd: HWND,
    icon_added: bool,
}

impl Tray {
    fn new() -> Result<Self, String> {
        let taskbar_created_message =
            unsafe { RegisterWindowMessageW(wide_string("TaskbarCreated").as_ptr()) };
        if taskbar_created_message == 0 {
            return Err(format!(
                "Could not register the TaskbarCreated message: {}",
                std::io::Error::last_os_error()
            ));
        }
        TASKBAR_CREATED_MESSAGE.store(taskbar_created_message, Ordering::Relaxed);

        let instance = unsafe { GetModuleHandleW(null()) };
        if instance.is_null() {
            return Err(format!(
                "Could not get application module handle: {}",
                std::io::Error::last_os_error()
            ));
        }

        let icon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
        if icon.is_null() {
            return Err(format!(
                "Could not load the stock application icon: {}",
                std::io::Error::last_os_error()
            ));
        }

        let class_name = wide_string("CrashGuardianTrayWindow");
        let window_title = wide_string("CrashGuardian tray window");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon,
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&window_class) } == 0 {
            return Err(format!(
                "Could not register tray window class: {}",
                std::io::Error::last_os_error()
            ));
        }

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                window_title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(format!(
                "Could not create tray message window: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut tray = Self {
            hwnd,
            icon_added: false,
        };
        let mut data = notification_data(hwnd);
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
        data.uCallbackMessage = TRAY_CALLBACK_MESSAGE;
        data.hIcon = icon;
        fill_wide_buffer(&mut data.szTip, "CrashGuardian - Starting");
        *CURRENT_TOOLTIP
            .lock()
            .map_err(|_| "Could not save the tray tooltip.".to_owned())? =
            "CrashGuardian - Starting".to_owned();

        if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
            return Err(format!(
                "Could not add CrashGuardian to the system tray: {}",
                std::io::Error::last_os_error()
            ));
        }
        tray.icon_added = true;

        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) } == 0 {
            return Err(format!(
                "Could not set tray callback version: {}",
                std::io::Error::last_os_error()
            ));
        }

        Ok(tray)
    }

    fn pump_messages(&self) -> bool {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return false;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        true
    }

    fn hide_console_if_owned(&self) -> bool {
        let hwnd = unsafe { GetConsoleWindow() };
        if hwnd.is_null() {
            return false;
        }

        let mut process_ids = [0u32; 64];
        let count =
            unsafe { GetConsoleProcessList(process_ids.as_mut_ptr(), process_ids.len() as u32) };
        if count == 1 {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            true
        } else {
            false
        }
    }

    fn show_console(&self) {
        let hwnd = unsafe { GetConsoleWindow() };
        if !hwnd.is_null() {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
            }
        }
    }

    fn update_tooltip(&self, usage_percent: f32, paused: bool) -> Result<(), String> {
        let text = if paused {
            format!("CrashGuardian - Paused (RAM: {usage_percent:.1}%)")
        } else {
            format!("CrashGuardian - RAM: {usage_percent:.1}%")
        };
        let mut data = notification_data(self.hwnd);
        data.uFlags = NIF_TIP;
        fill_wide_buffer(&mut data.szTip, &text);

        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
            return Err(format!(
                "Could not update tray tooltip: {}",
                std::io::Error::last_os_error()
            ));
        }
        *CURRENT_TOOLTIP
            .lock()
            .map_err(|_| "Could not save the tray tooltip.".to_owned())? = text;
        Ok(())
    }

    fn show_alert(&self, alert: AlertLevel, usage_percent: f32, body: &str) -> Result<(), String> {
        let mut data = notification_data(self.hwnd);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = match alert {
            AlertLevel::Warning => NIIF_INFO | NIIF_NOSOUND,
            AlertLevel::Critical => NIIF_WARNING | NIIF_NOSOUND,
            AlertLevel::Normal => return Ok(()),
        };
        let title = match alert {
            AlertLevel::Warning => format!("System memory is very high ({usage_percent:.0}%)"),
            AlertLevel::Critical => format!("System may lag or freeze ({usage_percent:.0}%)"),
            AlertLevel::Normal => unreachable!(),
        };
        fill_wide_buffer(&mut data.szInfoTitle, &title);
        fill_wide_buffer(&mut data.szInfo, body);

        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
            return Err(format!(
                "Could not show native RAM alert: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    fn shutdown(&mut self) -> Result<(), String> {
        let mut first_error = None;
        if self.icon_added {
            let data = notification_data(self.hwnd);
            if unsafe { Shell_NotifyIconW(NIM_DELETE, &data) } == 0 {
                first_error = Some(format!(
                    "Could not remove tray icon: {}",
                    std::io::Error::last_os_error()
                ));
            } else {
                self.icon_added = false;
            }
        }

        if !self.hwnd.is_null() {
            if unsafe { DestroyWindow(self.hwnd) } == 0 {
                if first_error.is_none() {
                    first_error = Some(format!(
                        "Could not destroy tray window: {}",
                        std::io::Error::last_os_error()
                    ));
                }
            } else {
                self.hwnd = null_mut();
            }
        }

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn restore_tray_icon(hwnd: HWND) -> Result<(), String> {
    let tooltip = CURRENT_TOOLTIP
        .lock()
        .map_err(|_| "Could not read the tray tooltip for recovery.".to_owned())?
        .clone();
    let icon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
    if icon.is_null() {
        return Err(format!(
            "Could not reload the tray icon: {}",
            std::io::Error::last_os_error()
        ));
    }

    let mut data = notification_data(hwnd);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    data.uCallbackMessage = TRAY_CALLBACK_MESSAGE;
    data.hIcon = icon;
    fill_wide_buffer(&mut data.szTip, &tooltip);
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        return Err(format!(
            "Could not restore CrashGuardian to the system tray: {}",
            std::io::Error::last_os_error()
        ));
    }

    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) } == 0 {
        return Err(format!(
            "Could not restore the tray callback version: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_full_balloon_click_event() {
        assert!(is_balloon_user_click(NIN_BALLOONUSERCLICK as LPARAM));
    }

    #[test]
    fn recognizes_version_four_packed_balloon_click_event() {
        let packed = ((ICON_ID as usize) << 16) | NIN_BALLOONUSERCLICK as usize;
        assert!(is_balloon_user_click(packed as LPARAM));
    }

    #[test]
    fn rejects_other_tray_events() {
        assert!(!is_balloon_user_click((NIN_BALLOONUSERCLICK + 1) as LPARAM));
    }

    #[test]
    fn recognizes_version_four_packed_right_click_event() {
        let packed = ((ICON_ID as usize) << 16) | WM_RBUTTONUP as usize;
        assert!(callback_event_matches(packed as LPARAM, WM_RBUTTONUP));
    }

    #[test]
    fn notification_text_uses_plain_language_without_pid() {
        let candidate = SafeProcessCandidate {
            pid: 1234,
            name: "Browser.exe".to_owned(),
            start_time: 42,
            memory_mb: 1433.6,
        };
        let body = notification_body(Some(&candidate));

        assert!(body.contains("Browser.exe is using about 1.4 GB"));
        assert!(body.contains("safely trim its memory"));
        assert!(!body.contains("PID"));
        assert!(!body.contains("1234"));
    }
}
