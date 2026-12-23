# CrashGuardian

CrashGuardian is an open-source, ultra-lightweight Windows utility intended to
prevent freezes and RAM exhaustion crashes.

## CrashGuardian v1.0

The current prototype:

- Polls physical memory every 2 seconds
- Reports total RAM, used RAM, and usage percentage
- Lists the five processes using the most RAM
- Marks protected process names based on a case-insensitive whitelist
- Always protects critical Windows processes, even if a custom list omits them
- Adds a tray icon with a RAM tooltip, disabled current-RAM summary, Pause/
  Resume, and Exit menu
- Shows native Windows balloon alerts at configured thresholds, limited to one
  per minute
- Lets you click an alert or choose **Trim Top Safe Process...** from the tray
  menu, then confirm the working-set trim in a native Yes/No dialog
- Hides a private console in tray mode; shared CMD/PowerShell consoles remain
  visible
- Offers a manually confirmed working-set trim for one explicitly selected PID
- Never terminates a process

## Philosophy

- **Ultra-low footprint:** The Rust implementation is intended to stay below
  15 MB of RAM and avoids heavy runtimes.
- **Safety first:** Future process actions will follow
  Verify -> Approve -> Execute.
- **Soft recovery before kills:** Working-set trimming and process suspension
  will be considered before termination.
- **Protected by default:** Windows and user processes in the whitelist must
  remain protected.

## Building and running

Download `crash_guardian.exe` from the project's GitHub Releases page and place
it in a folder of your choice. To customize thresholds or the protected-process
list, optionally place a `config.toml` beside the executable; otherwise,
CrashGuardian uses the bundled example configuration or safe built-in defaults.

The release executable is unsigned, so Windows SmartScreen may show a warning
when you first run it. Only run binaries obtained from the project's official
GitHub Releases.

```powershell
cargo check
cargo build
cargo run
```

Run `crash_guardian.exe --console` to keep monitor output visible while the tray
icon remains available. Click a RAM alert or select **Trim Top Safe Process...**
from the tray menu, then choose **Yes** to request a working-set trim or **No**
to cancel. CrashGuardian verifies the process again before acting and never
closes it. Run `crash_guardian.exe --test-trim <PID>` to use the interactive
CLI test path.

CrashGuardian first loads `config.toml`, then `config.example.toml`, and finally
uses safe built-in defaults if neither file is present.

The CLI test displays the target name, rejects protected processes, and asks
you to type `TRIM` before requesting a working-set trim. The PID remains bound
to the inspected process handle while awaiting approval. No process-killing
operation is implemented.

To trigger a native alert during testing, copy `config.example.toml` to
`config.toml` and temporarily set the warning threshold below current RAM usage.
Restore the threshold afterward. Native alerts are rate-limited to one per
minute.

## Architecture

- `main.rs`: entry point and CLI mode selection
- `config.rs`: configuration loading and validation
- `monitor.rs`: system memory and process sampling
- `safety.rs`: whitelist matching and threshold evaluation
- `actions.rs`: protected, explicitly approved working-set trim only
- `tray.rs`: Windows tray icon, menu, and native balloon alerts

## Roadmap

1. CLI monitor, tray icon, and native alerts (current)
2. `EmptyWorkingSet` prototype and testing
3. Human-approved process recommendations
4. Optional suspend/kill actions with strict protections
