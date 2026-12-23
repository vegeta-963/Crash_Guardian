# CrashGuardian

CrashGuardian is an open-source, ultra-lightweight (~709 KB) Windows RAM and process monitor written in Rust, designed to help prevent system freezes and memory exhaustion crashes without ever killing your apps.

## Features (v1.0.0)

- **Silent System Tray Launch:** Double-clicking `crash_guardian.exe` starts directly in the Windows system tray with no console window and a built-in single-instance guard.
- **Live RAM Monitoring:** Polls physical memory every 2 seconds, tracks the top 5 memory-consuming processes, and displays live usage in the tray tooltip and menu (`Pause` / `Resume` / `Exit`).
- **Quiet, Sustained Alerts:** By default, warnings require five consecutive high-memory polls (about 10 seconds); while pressure persists, they repeat no more than once every 10 minutes. A recovery to at least 5% below the warning threshold rearms warnings. Critical alerts are immediate, as are warnings when monitoring stalls for over 4 seconds. Warning alerts use a quiet icon and no sound. Default thresholds are 90% (warning) and 95% (critical).
- **One-Click Safe Trimming (`Verify -> Approve -> Execute`):** Click a RAM warning notification or choose **Trim Top Safe Process...** from the tray menu to open a native Yes/No dialog. Before acting, CrashGuardian revalidates the PID, process name, and protection status, then requests a safe working-set trim (`SetProcessWorkingSetSize`).
- **Protected by Default:** Uses a case-insensitive whitelist and always protects critical Windows system processes (such as `explorer.exe`, `System`, `svchost.exe`, `MsMpEng.exe`, and `Memory Compression`) even if omitted from custom config.
- **Zero Process-Kill APIs:** Never terminates or force-closes any process.

## Philosophy

- **Ultra-low footprint:** Native Rust binary with Win32 APIs (`windows-sys`)—no Electron, WebView, or heavy runtime.
- **Human-in-the-loop safety:** Every memory action follows **Verify -> Approve -> Execute**.
- **Soft recovery only:** Working-set trimming frees unused RAM safely without risking unsaved work.

## Download & Usage

### For Windows Users
1. Download `crash_guardian.exe` from the [GitHub Releases](https://github.com/vegeta-963/Crash_Guardian/releases) page and place it in any folder.
2. Double-click `crash_guardian.exe` to run it silently in the system tray.
3. When a RAM warning appears, click the notification (or right-click the tray icon -> **Trim Top Safe Process...**) and choose **Yes** to trim or **No** to cancel.

> **Note:** The release binary is currently unsigned, so Windows SmartScreen may show a warning on first launch. Verify the SHA-256 hash listed on the Release page or build directly from source.

### Configuration (Optional)
Place a `config.toml` file beside `crash_guardian.exe` to customize thresholds or add protected processes (see `config.example.toml`). If no config file is found, CrashGuardian automatically uses safe built-in defaults.

### CLI Modes & Building from Source
```bash
cargo check
cargo test
cargo build --release
