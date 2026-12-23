#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod config;
mod monitor;
mod safety;

#[cfg(windows)]
mod tray;

#[cfg(not(windows))]
use std::thread;
#[cfg(not(windows))]
use std::time::{Duration, Instant};

use config::Config;
use monitor::Monitor;

#[cfg(windows)]
use std::ptr::null_mut;
#[cfg(windows)]
use windows_sys::Win32::System::Console::{AllocConsole, GetConsoleWindow};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
};

#[cfg(not(windows))]
use safety::{AlertLevel, evaluate_threshold, is_protected};

fn main() {
    match run_test_trim_if_requested() {
        Ok(true) => return,
        Ok(false) => {}
        Err(error) => {
            report_error(&error);
            std::process::exit(1);
        }
    }

    let keep_console = match parse_console_flag() {
        Ok(keep_console) => keep_console,
        Err(error) => {
            report_error(&error);
            std::process::exit(1);
        }
    };

    #[cfg(windows)]
    if keep_console {
        if let Err(error) = ensure_console() {
            report_error(&error);
            std::process::exit(1);
        }
    }

    #[cfg(windows)]
    let _instance_guard = match tray::acquire_single_instance() {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(error) => {
            report_error(&error);
            std::process::exit(1);
        }
    };

    let config = Config::load_with_logging(keep_console);

    #[cfg(windows)]
    {
        let mut monitor = Monitor::new();
        if let Err(error) = tray::run(config, &mut monitor, keep_console) {
            show_tray_error(&error, keep_console);
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    run_console_monitor(config, Monitor::new());
}

fn run_test_trim_if_requested() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    let Some(option) = args.next() else {
        return Ok(false);
    };
    if option == "--console" {
        if args.next().is_some() {
            return Err(
                "Usage: crash_guardian [--console] or crash_guardian --test-trim <PID>".to_owned(),
            );
        }
        return Ok(false);
    }
    if option != "--test-trim" {
        return Err(
            "Usage: crash_guardian [--console] or crash_guardian --test-trim <PID>".to_owned(),
        );
    }

    let pid = args
        .next()
        .ok_or_else(|| "Usage: crash_guardian --test-trim <PID>".to_owned())?
        .parse::<u32>()
        .map_err(|_| "PID must be a positive integer".to_owned())?;
    if pid == 0 || args.next().is_some() {
        return Err("Usage: crash_guardian --test-trim <PID>".to_owned());
    }

    #[cfg(windows)]
    ensure_console()?;

    match actions::trim_process_memory(pid) {
        Ok(()) => println!("[SUCCESS] Working-set trim request completed."),
        Err(error) => return Err(error),
    }
    Ok(true)
}

#[cfg(windows)]
fn ensure_console() -> Result<(), String> {
    if !unsafe { GetConsoleWindow() }.is_null() {
        return Ok(());
    }
    if unsafe { AllocConsole() } == 0 {
        return Err(format!(
            "Could not open a console: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn report_error(error: &str) {
    #[cfg(windows)]
    {
        if !unsafe { GetConsoleWindow() }.is_null() {
            eprintln!("[FAILED] {error}");
        } else {
            show_error_dialog("CrashGuardian error", error);
        }
    }
    #[cfg(not(windows))]
    eprintln!("[FAILED] {error}");
}

#[cfg(windows)]
fn show_tray_error(error: &str, keep_console: bool) {
    show_error_dialog("CrashGuardian could not start", error);
    if keep_console {
        eprintln!("[FAILED] {error}");
    }
}

#[cfg(windows)]
fn show_error_dialog(title: &str, message: &str) {
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let message: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    if result == 0 && !unsafe { GetConsoleWindow() }.is_null() {
        eprintln!(
            "[FAILED] {message}",
            message = String::from_utf16_lossy(&message[..message.len().saturating_sub(1)])
        );
    }
}

fn parse_console_flag() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    match args.next() {
        None => Ok(false),
        Some(option) if option == "--console" && args.next().is_none() => Ok(true),
        _ => {
            Err("Usage: crash_guardian [--console] or crash_guardian --test-trim <PID>".to_owned())
        }
    }
}

#[cfg(not(windows))]
fn run_console_monitor(config: Config, mut monitor: Monitor) {
    let mut last_notification = None;

    println!("CrashGuardian v1.0 - RAM Monitor");
    println!(
        "Polling every {} ms | WARNING: {:.1}% | CRITICAL: {:.1}% | {}",
        config.poll_interval_ms,
        config.warning_threshold_percent,
        config.critical_threshold_percent,
        actions::status()
    );

    loop {
        let started = Instant::now();
        let snapshot = monitor.snapshot();

        print!("\x1b[2J\x1b[H");
        println!("CrashGuardian v1.0 - RAM Monitor");
        println!(
            "Total RAM: {:.0} MB | Used RAM: {:.0} MB | Usage: {:.1}%",
            snapshot.total_mb, snapshot.used_mb, snapshot.usage_percent
        );

        let alert = evaluate_threshold(
            snapshot.usage_percent,
            config.warning_threshold_percent,
            config.critical_threshold_percent,
        );
        match alert {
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

        if alert != AlertLevel::Normal
            && last_notification
                .map(|last: Instant| last.elapsed() >= Duration::from_secs(60))
                .unwrap_or(true)
        {
            let level = match alert {
                AlertLevel::Critical => "CRITICAL",
                AlertLevel::Warning => "WARNING",
                AlertLevel::Normal => unreachable!(),
            };
            eprintln!(
                "[ALERT][{level}] RAM usage: {:.1}%. Native Windows tray notifications are available in tray mode.",
                snapshot.usage_percent
            );
            last_notification = Some(Instant::now());
        }

        let elapsed = started.elapsed();
        let interval = Duration::from_millis(config.poll_interval_ms);
        if elapsed < interval {
            thread::sleep(interval - elapsed);
        }
    }
}
