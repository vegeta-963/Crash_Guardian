# Contributing to CrashGuardian

Thanks for your interest in improving CrashGuardian. Contributions should preserve its focus on dependable, understandable memory monitoring for everyday Windows users.

## Product vision

CrashGuardian is an ultra-lightweight, native Rust Windows utility for non-technical users. Prefer plain language over jargon, keep the application unobtrusive, and preserve the **Verify -> Approve -> Execute** flow for every memory action. Users should understand what will happen and explicitly approve it before it does.

## Non-negotiable guardrails

- Do not add Electron or WebView dependencies.
- Do not silently auto-kill processes or perform bulk automatic memory trims.
- Do not add kernel drivers or always-elevated background services.
- Critical Windows processes must remain permanently protected, including when users customize their whitelist.

## Open v2.0 / Contributor Wishlist

The ideas below are upcoming work, not promises about the current release. Please discuss significant design changes before implementing them.

1. **Modern minimal UI and icon overhaul:** Replace the dated `MessageBoxW` dialogs without using bright red/yellow/green traffic-light styling. Aim for a subtle Windows 11-aligned dark/light interface and a custom vector-based `.ico`.
2. **Commit Charge and post-freeze flight recorder:** Add Commit Charge/pagefile monitoring and a tiny, bounded local log with a clean-exit marker. After reboot, explain freezes in plain language and offer actionable tips.
3. **Plain-language high-RAM launch warnings:** Use private, local application memory history to explain the pros and cons of possible lag or freezes and suggest closing heavy tabs or apps.
4. **Explicit-consent two-step closer:** For lingering background apps, request `WM_CLOSE` first. Offer Force Close only after a separate, explicit user click; protected processes must remain permanently blocked.
5. **Reliability and delivery improvements:** Replace the 25 ms polling loop with an event-driven Win32 timer, use non-blocking dialogs, add diagnostic logging, and set up Windows GitHub Actions CI/CD.

## Local verification

Before submitting a change, run:

```powershell
cargo fmt --check
cargo test
cargo build --release
```

6. **Hybrid Available-RAM Thresholds (MB/GB + %):** Combine percentage checks with remaining free memory (e.g., `< 1 GB` warning / `< 500 MB` critical) so alerts behave accurately across 8 GB, 16 GB, and 32 GB machines alike.
7. **Disk Thrashing & Runaway CPU Signals:** Detect sustained 100% CPU runaway apps and heavy paging/disk saturation alongside RAM pressure for more accurate freeze warnings and post-freeze explanations (explicitly excluding internet checks and kernel-level temperature drivers).

Keep changes focused, add tests for behavior changes, and describe user-visible effects and verification results in your pull request.
