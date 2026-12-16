# Anti-Cheat & Security Model

FrameMD is engineered around **strictly passive, read-only Windows telemetry interfaces** to minimize interference with games and anti-cheat software. This document states precisely what FrameMD does, what it never does, what static verification proves (and cannot prove), and what risks remain.

---

## 1. What FrameMD Never Does
- **Zero Game Memory Access:** Never calls `OpenProcess(PROCESS_VM_READ | PROCESS_VM_WRITE)`, `ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, or `CreateRemoteThread`.
- **Zero DLL or Graphics API Injection:** Never injects DLLs into game processes, never hooks DirectX/Vulkan/OpenGL swapchains, and never installs RTSS-style in-game overlays.
- **Zero Global Input Hooks:** Global capture toggle (`Alt+F10`) and in-game stutter bookmark (`Alt+F11`) use standard Win32 `RegisterHotKey`, never `SetWindowsHookEx`.
- **Zero Custom or Vulnerable Kernel Drivers:** Never bundles or loads `WinRing0.sys`, `RTCore64.sys`, `inpoutx64.sys`, or any custom `.sys` kernel driver.

## 2. What FrameMD Uses Instead
- **Windows PDH (`pdh.dll`):** System-level CPU, DPC/ISR, PhysicalDisk I/O, and ACPI Thermal Zone temperatures (`PdhAddEnglishCounterA`).
- **`ntdll!NtQuerySystemInformation(SystemProcessInformation)`:** Read-only OS process table snapshot for process names, PIDs, and CPU time deltas without opening handles to game processes.
- **DXGI & `gdi32.dll` (`D3DKMTQueryAdapterInfo`):** Read-only GPU adapter topology, VRAM budgets, display refresh modes, and kernel HAGS status.
- **NVIDIA NVML (`nvml.dll`):** Dynamically loaded official driver library when installed on the host (never redistributed).
- **Intel PresentMon v2.6.0 (`sidecar/PresentMon-2.6.0-x64.exe`, MIT License):** Official ETW consumer verified via pinned SHA-256 before every launch.
- **Windows `iphlpapi.dll` (`GetBestRoute`, `IcmpSendEcho`):** Standard user-mode 32-byte ICMP echo probes at 1 Hz (zero elevation, zero raw sockets, zero packet capture) to separate local Wi-Fi/router lag from external ISP spikes.
- **Read-Only Windows Registry:** Game Mode, DirectX GPU preferences, and installed game manifests.

## 3. Privilege & ETW Requirements
- Real frame-time capture via Intel PresentMon consumes Windows ETW (`Microsoft-Windows-DXGI`, `DxgKrnl`, `DwmCore`).
- Windows permits ETW trace sessions when the user belongs to **`BUILTIN\Performance Log Users`** (non-elevated) or runs with **Administrator** privilege.
- Without ETW permission, FrameMD automatically runs in read-only sensor mode without attempting elevation bypasses.

## 4. Local IPC Security (`\\.\pipe\framemd-v1`)
- The background daemon exposes JSON-RPC 2.0 exclusively on a local Win32 Named Pipe (`framemd-ipc`).
- Pipe creation enforces **`PIPE_REJECT_REMOTE_CLIENTS`** and an explicit **owner-only Win32 DACL** (`SECURITY_ATTRIBUTES` bound to the current process user's SID) so neither network clients nor other local user accounts can read telemetry or issue `service.stop`.

## 5. Honest Risk Disclosure & Static Verification Limits

> [!IMPORTANT]
> **No Third-Party "Anti-Cheat Safe" Guarantee Exists.**
> Anti-cheat vendors (Riot Vanguard, Easy Anti-Cheat, BattlEye, FACEIT, Ricochet, etc.) do **not** publish official third-party whitelists and may change heuristic policies at any time.
>
> Static PE import inspection (`objdump -p`) proves only what FrameMD's own compiled binaries do **not** import. It **cannot prove** how an external kernel anti-cheat driver classifies ETW sessions (such as PresentMon) or background monitoring tools on a given game update. Users running competitive titles do so at their own discretion and can stop the watcher daemon at any time from the System Tray or Settings.

### Independent PE Import Table Audit Command
Anyone can audit every compiled FrameMD binary locally:

```powershell
objdump -p release\FrameMD.exe release\framemd-ui.exe release\framemd-service.exe release\framemd-tray.exe |
  Select-String -Pattern 'ReadProcessMemory|WriteProcessMemory|VirtualAllocEx|CreateRemoteThread|SetWindowsHookEx|WinRing0|RTCore64'
```

Expected output: **0 matches**.
