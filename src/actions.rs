use crate::config::Config;
use crate::safety::is_protected;

#[cfg(windows)]
use std::ffi::OsString;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;
#[cfg(windows)]
use std::path::Path;

#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, QueryFullProcessImageNameW,
    SetProcessWorkingSetSize,
};

pub fn status() -> &'static str {
    "Trim available only by explicit approval; termination disabled"
}

pub fn trim_process_memory(pid: u32) -> Result<(), String> {
    let config = Config::load();
    trim_process_memory_with_whitelist(pid, &config.protected_processes, None, true)
}

pub fn trim_process_memory_if_matches(pid: u32, expected_name: &str) -> Result<(), String> {
    let config = Config::load();
    trim_process_memory_with_whitelist(pid, &config.protected_processes, Some(expected_name), false)
}

fn trim_process_memory_with_whitelist(
    pid: u32,
    whitelist: &[String],
    expected_name: Option<&str>,
    require_console_approval: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let access = PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION;
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return Err(format!(
                "Could not open PID {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let handle = ProcessHandle(handle);
        let name = process_name_from_handle(handle.0)?;

        if let Some(expected_name) = expected_name {
            if !name.eq_ignore_ascii_case(expected_name) {
                return Err(format!(
                    "Refusing to trim PID {pid}: expected {expected_name}, but it now belongs to {name}"
                ));
            }
        }

        if is_protected(&name, whitelist) {
            return Err(format!(
                "Refusing to trim protected process {name} (PID {pid})"
            ));
        }

        if require_console_approval {
            println!("Target: {name} (PID {pid}) [SAFE]");
            println!("This will request a working-set trim. Type TRIM to approve:");
            let mut approval = String::new();
            std::io::stdin()
                .read_line(&mut approval)
                .map_err(|error| format!("Could not read approval: {error}"))?;
            if approval.trim() != "TRIM" {
                return Err("Trim cancelled by user".to_owned());
            }
        }

        let succeeded = unsafe { SetProcessWorkingSetSize(handle.0, usize::MAX, usize::MAX) } != 0;
        if !succeeded {
            return Err(format!(
                "Could not trim {name} (PID {pid}): {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = (pid, whitelist, expected_name, require_console_approval);
        Err("Process memory trimming is only supported on Windows".to_owned())
    }
}

#[cfg(windows)]
fn process_name_from_handle(handle: HANDLE) -> Result<String, String> {
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    let succeeded =
        unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) } != 0;
    if !succeeded {
        return Err(format!(
            "Could not query process image name: {}",
            std::io::Error::last_os_error()
        ));
    }

    let image_path = OsString::from_wide(&buffer[..length as usize]);
    let image_path = Path::new(&image_path);
    Ok(image_path
        .file_name()
        .unwrap_or(image_path.as_os_str())
        .to_string_lossy()
        .into_owned())
}

#[cfg(windows)]
struct ProcessHandle(HANDLE);

#[cfg(windows)]
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
