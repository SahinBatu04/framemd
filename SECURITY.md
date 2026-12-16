# Security Policy

## Security Architecture Summary

FrameMD is a local-only Windows diagnostic utility with a minimal attack surface:

- **Zero Inbound Network Ports:** Production builds embed frontend assets via Tauri `custom-protocol` and never bind local HTTP/WebSocket listeners.
- **Hardened Local IPC (`\\.\pipe\framemd-v1`):** Enforces `PIPE_REJECT_REMOTE_CLIENTS` and an explicit owner-only Win32 DACL scoped to the current user's SID.
- **Verified External Sidecar:** Intel PresentMon v2.6.0 (`sidecar/PresentMon-2.6.0-x64.exe`) is checked against its pinned SHA-256 digest before every launch; any mismatch aborts execution.
- **Zero Kernel Drivers / Zero Process Injection:** FrameMD ships zero `.sys` drivers and never reads/writes other processes' virtual memory or installs global input hooks (`SetWindowsHookEx`).
- **PII-Free Exports:** `export-diag`, HTML reports, and PNG cards intentionally strip OS usernames, hostnames, and local file paths.

---

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.2.x` | Yes |
| `< 0.2.0` | No (please upgrade to latest `0.2.x`) |

---

## Reporting a Vulnerability

If you discover a security vulnerability — such as Named Pipe privilege escalation, XSS/injection in HTML exports, sidecar hash-verification bypass, or unintended PII leakage — please **do not open a public issue with exploit details**.

Instead:
1. Use GitHub's **Private Vulnerability Reporting** ("Security" tab -> "Report a vulnerability") on this repository.
2. Include reproduction steps, affected Windows version/build, and any relevant non-sensitive logs.
3. We aim to acknowledge reports within **72 hours** and publish a coordinated fix with release checksums (`SHA256SUMS.txt`).
