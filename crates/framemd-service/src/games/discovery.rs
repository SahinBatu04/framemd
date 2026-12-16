use super::icons::extract_exe_icon_data_url;
use super::validation::{
    is_launcher_container_dir, is_noise_dir, is_system_process, is_valid_installed_game_exe,
    pick_main_exe_in_dir, prettify_game_name,
};
use crate::{pdh_sys, win_sys};
use chrono::Utc;
use framemd_core::{RunningAppCandidate, TrackedGame};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

/// Scans a user-chosen folder (either a single game folder or a multi-game library root).
pub fn scan_custom_game_folder(folder: &Path) -> Vec<TrackedGame> {
    let mut seen_exes = HashSet::new();
    let gpu_prefs = read_directx_gpu_prefs_map();
    let mut out = Vec::new();
    scan_library_root_dir(
        folder,
        "custom_folder",
        &gpu_prefs,
        &mut seen_exes,
        &mut out,
    );
    if out.is_empty() {
        if let Some(exe_path) = pick_main_exe_in_dir(folder) {
            if let Some(g) =
                make_discovered_game(&exe_path, None, "custom_folder", &gpu_prefs, &mut seen_exes)
            {
                out.push(g);
            }
        }
    }
    out
}

/// Dynamically scans all Steam libraries (`libraryfolders.vdf`), Epic manifests, Riot installs,
/// standard game library directories across all fixed drives (`Oyunlar`, `Games`, `XboxGames`, etc.),
/// and validated DirectX GPU preference entries with zero hardcoded personal paths.
pub fn discover_installed_games() -> Vec<TrackedGame> {
    let mut seen_exes: HashSet<String> = HashSet::new();
    let mut discovered = Vec::new();
    let gpu_prefs = read_directx_gpu_prefs_map();

    // 1. All Steam libraries (reads libraryfolders.vdf across all drives)
    for (title, install_dir) in scan_steam_manifests() {
        if let Some(exe_path) = pick_main_exe_in_dir(&install_dir) {
            if let Some(g) =
                make_discovered_game(&exe_path, Some(title), "steam", &gpu_prefs, &mut seen_exes)
            {
                discovered.push(g);
            }
        }
    }

    // 2. Epic Games manifests (%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item)
    for (title, exe_path) in scan_epic_manifests() {
        if let Some(g) =
            make_discovered_game(&exe_path, Some(title), "epic", &gpu_prefs, &mut seen_exes)
        {
            discovered.push(g);
        }
    }

    // 3. Riot Client installs (%ProgramData%\Riot Games\RiotClientInstalls.json)
    for dir in scan_riot_install_dirs() {
        if let Some(exe_path) = pick_main_exe_in_dir(&dir) {
            if let Some(g) =
                make_discovered_game(&exe_path, None, "riot", &gpu_prefs, &mut seen_exes)
            {
                discovered.push(g);
            }
        }
    }

    // 4. Game library folders across all fixed drives (C:\, D:\, E:\, G:\, etc.)
    for disk in pdh_sys::read_fixed_disks() {
        let drive_root = PathBuf::from(&disk.mount);
        const LIBRARY_REL_PATHS: &[&str] = &[
            "Oyunlar",
            "Games",
            "PC Games",
            "GOG Games",
            "XboxGames",
            "Riot Games",
            "Epic Games",
            r"SteamLibrary\steamapps\common",
            r"Program Files (x86)\Steam\steamapps\common",
            r"Program Files\Epic Games",
            r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
            r"Program Files\EA Games",
        ];
        for rel in LIBRARY_REL_PATHS {
            let candidate_root = drive_root.join(rel);
            if candidate_root.is_dir() {
                scan_library_root_dir(
                    &candidate_root,
                    "library_scan",
                    &gpu_prefs,
                    &mut seen_exes,
                    &mut discovered,
                );
            }
        }
    }

    // 5. Validated DirectX UserGpuPreferences (only real installed games, never cache stubs)
    for (orig_path, _) in gpu_prefs.values() {
        let p = Path::new(orig_path);
        if let Some(g) = make_discovered_game(p, None, "directx_prefs", &gpu_prefs, &mut seen_exes)
        {
            discovered.push(g);
        }
    }

    discovered
}

fn scan_library_root_dir(
    root: &Path,
    source: &str,
    gpu_prefs: &std::collections::HashMap<String, (String, String)>,
    seen_exes: &mut HashSet<String>,
    out: &mut Vec<TrackedGame>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dname = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if is_noise_dir(&dname) || dname == "riot client" {
            continue;
        }
        // Launcher container directories inside e.g. X:\Games\Riot Games\...
        if is_launcher_container_dir(&dname) {
            scan_library_root_dir(&dir, source, gpu_prefs, seen_exes, out);
            continue;
        }
        if let Some(exe_path) = pick_main_exe_in_dir(&dir) {
            if let Some(g) = make_discovered_game(&exe_path, None, source, gpu_prefs, seen_exes) {
                out.push(g);
            }
        }
    }
}

fn make_discovered_game(
    exe_path: &Path,
    explicit_title: Option<String>,
    source: &str,
    gpu_prefs: &std::collections::HashMap<String, (String, String)>,
    seen_exes: &mut HashSet<String>,
) -> Option<TrackedGame> {
    if !is_valid_installed_game_exe(exe_path) {
        return None;
    }
    let exe_name = exe_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower = exe_name.to_lowercase();
    if lower.is_empty() || !seen_exes.insert(lower) {
        return None;
    }
    let path_str = exe_path.to_string_lossy().to_string();
    let title = explicit_title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| prettify_game_name(exe_path, &exe_name));
    let pref = gpu_prefs
        .get(&path_str.to_lowercase())
        .map(|(_, p)| p.clone())
        .unwrap_or_else(|| "default".to_string());
    let icon = extract_exe_icon_data_url(&path_str);
    Some(TrackedGame {
        id: Uuid::now_v7().to_string(),
        exe_name,
        display_name: title,
        exe_path: Some(path_str),
        source: source.to_string(),
        icon_data_url: icon,
        gpu_preference: pref,
        added_at: Utc::now().timestamp_millis(),
    })
}

/// Lists active non-system user processes using zero-VM_READ `NtQuerySystemInformation`
/// + `PROCESS_QUERY_LIMITED_INFORMATION` so the user can add any running game with 1 click.
pub fn list_running_app_candidates() -> Vec<RunningAppCandidate> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();

    for p in win_sys::enumerate_processes_nt() {
        let lower = p.name.to_lowercase();
        if !lower.ends_with(".exe") || is_system_process(&lower) {
            continue;
        }
        let ram_mb = (p.working_set_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
        if ram_mb < 35.0 {
            continue;
        }
        let exe_path = win_sys::query_process_exe_limited(p.pid);
        if let Some(ref ep) = exe_path {
            if ep.to_lowercase().starts_with(r"c:\windows\") {
                continue;
            }
        }
        if !seen.insert(lower) {
            continue;
        }
        list.push(RunningAppCandidate {
            pid: p.pid,
            exe_name: p.name,
            exe_path,
            cpu_pct: 0.0,
            ram_mb,
        });
    }

    list.sort_by(|a, b| b.ram_mb.total_cmp(&a.ram_mb));
    list.truncate(25);
    list
}

fn read_directx_gpu_prefs_map() -> std::collections::HashMap<String, (String, String)> {
    let mut out = std::collections::HashMap::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences") else {
        return out;
    };
    for (name, val) in key.enum_values().flatten() {
        let s = val.to_string();
        let pref = if s.contains("GpuPreference=2") {
            "high_performance"
        } else if s.contains("GpuPreference=1") {
            "power_saving"
        } else {
            "default"
        };
        out.insert(name.to_lowercase(), (name, pref.to_string()));
    }
    out
}

pub(super) fn lookup_gpu_preference_for_path(path_str: &str) -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences")
        .ok()?;
    let val: String = key.get_value(path_str).ok()?;
    if val.contains("GpuPreference=2") {
        Some("high_performance".to_string())
    } else if val.contains("GpuPreference=1") {
        Some("power_saving".to_string())
    } else {
        Some("default".to_string())
    }
}

fn scan_steam_manifests() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut library_roots: Vec<PathBuf> = Vec::new();
    let mut seen_libs: HashSet<String> = HashSet::new();

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey(r"Software\Valve\Steam") {
        if let Ok(steam_path_str) = key.get_value::<String, _>("SteamPath") {
            let main_root = PathBuf::from(&steam_path_str);
            if main_root.is_dir() && seen_libs.insert(steam_path_str.to_lowercase()) {
                library_roots.push(main_root.clone());
            }
            let vdf_path = main_root.join("steamapps").join("libraryfolders.vdf");
            if let Ok(vdf) = std::fs::read_to_string(vdf_path) {
                for line in vdf.lines() {
                    if let Some(raw_p) = parse_acf_value(line, "path") {
                        let clean_p = raw_p.replace("\\\\", "\\");
                        let pb = PathBuf::from(&clean_p);
                        if pb.is_dir() && seen_libs.insert(clean_p.to_lowercase()) {
                            library_roots.push(pb);
                        }
                    }
                }
            }
        }
    }

    for lib_root in library_roots {
        let steamapps = lib_root.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let fname = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(&p) {
                let name = parse_acf_value(&content, "name");
                let installdir = parse_acf_value(&content, "installdir");
                if let (Some(title), Some(dir)) = (name, installdir) {
                    let tl = title.to_lowercase();
                    if tl.contains("redistributable")
                        || tl.contains("steamworks")
                        || tl.contains("wallpaper engine")
                    {
                        continue;
                    }
                    let full_dir = steamapps.join("common").join(dir);
                    if full_dir.is_dir() {
                        results.push((title, full_dir));
                    }
                }
            }
        }
    }
    results
}

fn parse_acf_value(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(&needle) {
            let rest = trimmed[needle.len()..].trim();
            if let Some(stripped) = rest.strip_prefix('"') {
                if let Some(end) = stripped.find('"') {
                    return Some(stripped[..end].to_string());
                }
            }
        }
    }
    None
}

fn scan_epic_manifests() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let Ok(prog_data) = std::env::var("ProgramData") else {
        return results;
    };
    let manifests = PathBuf::from(prog_data)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests");
    let Ok(entries) = std::fs::read_dir(manifests) else {
        return results;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("item") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let title = val.get("DisplayName").and_then(|v| v.as_str());
                let loc = val.get("InstallLocation").and_then(|v| v.as_str());
                let launch = val.get("LaunchExecutable").and_then(|v| v.as_str());
                if let (Some(t), Some(l), Some(exe)) = (title, loc, launch) {
                    let full = PathBuf::from(l).join(exe);
                    results.push((t.to_string(), full));
                }
            }
        }
    }
    results
}

fn scan_riot_install_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(prog_data) = std::env::var("ProgramData") else {
        return out;
    };
    let metadata_root = PathBuf::from(prog_data).join("Riot Games").join("Metadata");
    let Ok(entries) = std::fs::read_dir(metadata_root) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let dname = p
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if dname.contains("riotclient") {
            continue;
        }
        if let Ok(files) = std::fs::read_dir(&p) {
            for f in files.flatten() {
                let fp = f.path();
                if fp.extension().and_then(|e| e.to_str()) == Some("yaml") {
                    if let Ok(raw) = std::fs::read_to_string(&fp) {
                        for line in raw.lines() {
                            if let Some(idx) = line.find("product_install_full_path:") {
                                let val =
                                    line[idx + 26..].trim().trim_matches('"').trim_matches('\'');
                                let install = PathBuf::from(val);
                                if install.is_dir() {
                                    out.push(install);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}
