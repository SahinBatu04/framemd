use super::discovery::lookup_gpu_preference_for_path;
use super::icons::extract_exe_icon_data_url;
use chrono::Utc;
use framemd_core::TrackedGame;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Builds a `TrackedGame` from a user-selected `.exe` path (or bare executable name).
pub fn build_tracked_game(
    exe_or_path: &str,
    display_name: Option<String>,
    source: &str,
) -> TrackedGame {
    let p = Path::new(exe_or_path);
    let exe_name = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| exe_or_path.to_string());
    let exe_path = if p.is_file() {
        Some(exe_or_path.to_string())
    } else {
        None
    };
    let clean_name = display_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| prettify_game_name(p, &exe_name));

    let gpu_pref = exe_path
        .as_deref()
        .and_then(lookup_gpu_preference_for_path)
        .unwrap_or_else(|| "default".to_string());
    let icon_data_url = exe_path.as_deref().and_then(extract_exe_icon_data_url);

    TrackedGame {
        id: Uuid::now_v7().to_string(),
        exe_name,
        display_name: clean_name,
        exe_path,
        source: source.to_string(),
        icon_data_url,
        gpu_preference: gpu_pref,
        added_at: Utc::now().timestamp_millis(),
    }
}

/// Validates whether a `.exe` path represents a real installed PC game binary
/// (rejects AppData/cache stubs, helpers, installers, and non-game background tools).
pub fn is_valid_installed_game_exe(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let ext_ok = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !ext_ok {
        return false;
    }

    let size_bytes = path.metadata().map(|m| m.len()).unwrap_or(0);
    if size_bytes < 512 * 1024 {
        return false;
    }

    let full_lower = path.to_string_lossy().replace('/', "\\").to_lowercase();
    const REJECTED_PATH_FRAGMENTS: &[&str] = &[
        "\\appdata\\",
        "\\programdata\\",
        "\\windows\\",
        "\\temp\\",
        "\\tmp\\",
        "\\$recycle.bin\\",
        "\\system volume information\\",
        "\\curseforge\\",
        "\\steamworks shared\\",
        "\\wallpaper_engine\\",
        "\\lossless scaling\\",
        "\\common files\\",
        "\\dotnet\\",
        "\\msbuild\\",
        "\\microsoft\\edge",
        "\\google\\chrome",
        "\\mozilla firefox",
        "\\nvidia corporation\\",
        "\\amd\\",
        "\\intel\\",
        "\\windowsapps\\microsoft.",
        "\\riot client\\",
    ];
    if REJECTED_PATH_FRAGMENTS
        .iter()
        .any(|frag| full_lower.contains(frag))
    {
        return false;
    }

    let exe_lower = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if exe_lower.is_empty() || is_ignored_helper_exe(&exe_lower) {
        return false;
    }

    let root = infer_game_root_dir(path);
    has_real_game_payload(&root, path)
}

/// Checks whether a TrackedGame entry stored in SQLite points to a still-valid installed game.
pub fn is_tracked_game_valid(game: &TrackedGame) -> bool {
    if let Some(ref ep) = game.exe_path {
        is_valid_installed_game_exe(Path::new(ep))
    } else {
        false
    }
}

fn infer_game_root_dir(exe_path: &Path) -> PathBuf {
    let mut cur = exe_path.parent().unwrap_or(exe_path).to_path_buf();
    for _ in 0..4 {
        let seg = cur
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if is_technical_subfolder(&seg) {
            if let Some(p) = cur.parent() {
                cur = p.to_path_buf();
                continue;
            }
        }
        break;
    }
    cur
}

fn has_real_game_payload(game_root: &Path, exe_path: &Path) -> bool {
    const ENGINE_MARKERS: &[&str] = &[
        "unityplayer.dll",
        "steam_api64.dll",
        "steam_api.dll",
        "eossdk-win64-shipping.dll",
        "nvngx_dlss.dll",
        "amd_ags_x64.dll",
        "d3dcompiler_47.dll",
        "bink2w64.dll",
        "engine_x64_rwdi.dll",
        "gamedll_ph_x64_rwdi.dll",
        "riotgamesapi.dll",
        "vstdlib_s64.dll",
    ];
    const ASSET_EXTS: &[&str] = &["pak", "rpack", "pck", "utoc", "ucas", "vpk", "client"];

    // Fast path: exe parent or game_root contains known engine DLL
    for dir in [exe_path.parent(), Some(game_root)].into_iter().flatten() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if ENGINE_MARKERS.contains(&name.as_str()) || name.starts_with("oo2core_") {
                    return true;
                }
            }
        }
    }

    // Bounded depth-3 payload check (>= 80 MB assets or known game archive files)
    let mut total_bytes: u64 = 0;
    let mut stack: Vec<(PathBuf, usize)> = vec![(game_root.to_path_buf(), 0)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        visited += 1;
        if visited > 180 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if depth < 3 {
                    let dname = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if !is_noise_dir(&dname) {
                        stack.push((p, depth + 1));
                    }
                }
            } else if p.is_file() {
                if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                    let ext_l = ext.to_lowercase();
                    if ASSET_EXTS.contains(&ext_l.as_str()) {
                        return true;
                    }
                }
                total_bytes =
                    total_bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
                if total_bytes >= 80 * 1024 * 1024 {
                    return true;
                }
            }
        }
    }
    false
}

pub fn pick_main_exe_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(i64, PathBuf)> = None;
    let mut stack: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 0)];

    while let Some((cur_dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if depth < 6 {
                    let name = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if !is_noise_dir(&name) {
                        stack.push((p, depth + 1));
                    }
                }
            } else if p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .map(|e| e.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false)
            {
                let name = p
                    .file_name()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if is_ignored_helper_exe(&name) {
                    continue;
                }
                let size_kb = (entry.metadata().map(|m| m.len()).unwrap_or(0) / 1024) as i64;
                if size_kb < 512 {
                    continue;
                }
                let path_l = p.to_string_lossy().to_lowercase();
                let mut score: i64 = size_kb.min(500_000);
                if name.contains("-win64-shipping")
                    || name.contains("_x64")
                    || name.contains("shipping")
                {
                    score += 120_000;
                }
                if path_l.contains("\\bin\\x64\\")
                    || path_l.contains("\\binaries\\win64\\")
                    || path_l.contains("\\game\\")
                {
                    score += 40_000;
                }
                if name.contains("launcher") && !name.contains("minecraft") {
                    score -= 90_000;
                }
                if name.contains("benchmark")
                    || name.contains("config")
                    || name.contains("settings")
                {
                    score -= 60_000;
                }
                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                    best = Some((score, p));
                }
            }
        }
    }

    best.map(|(_, p)| p)
}

/// Derives a clean, human-friendly game title from the installation directory tree or exe filename.
pub fn prettify_game_name(path: &Path, exe_name: &str) -> String {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        let raw_seg = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let seg_l = raw_seg.to_lowercase();
        if raw_seg.is_empty() || is_technical_subfolder(&seg_l) || is_library_root_name(&seg_l) {
            cur = dir.parent();
            continue;
        }
        let cleaned = clean_release_folder_title(&raw_seg);
        if cleaned.len() >= 3 {
            return cleaned;
        }
        cur = dir.parent();
    }

    let stem = Path::new(exe_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| exe_name.to_string());
    stem.replace("-Win64-Shipping", "")
        .replace("-win64-shipping", "")
        .replace("_x64_rwdi", "")
        .replace("_x64", "")
        .replace('_', " ")
        .trim()
        .to_string()
}

fn clean_release_folder_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for suffix in [
        "-InsaneRamZes",
        "-FLT",
        "-RUNE",
        "-TENOKE",
        "-CODEX",
        "-EMPRESS",
    ] {
        if let Some(pos) = s.to_lowercase().find(&suffix.to_lowercase()) {
            s.truncate(pos);
        }
    }
    // Strip trailing year tag like " (2025)"
    if let Some(open) = s.rfind('(') {
        if let Some(close) = s[open..].find(')') {
            let inside = s[open + 1..open + close].trim();
            if inside.len() == 4 && inside.chars().all(|c| c.is_ascii_digit()) {
                s = format!("{}{}", &s[..open], &s[open + close + 1..]);
            }
        }
    }
    if s.contains('.') && !s.contains(' ') {
        s = s.replace('.', " ");
    }
    s.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_technical_subfolder(seg_l: &str) -> bool {
    matches!(
        seg_l,
        "x64"
            | "x86"
            | "win64"
            | "win32"
            | "bin"
            | "binaries"
            | "work"
            | "ph_ft"
            | "game"
            | "build"
            | "retail"
            | "shipping"
            | "release"
            | "live"
            | "shootergame"
            | "engine"
            | "client"
            | "content"
            | "program"
            | "app"
    )
}

pub(super) fn is_library_root_name(seg_l: &str) -> bool {
    matches!(
        seg_l,
        "oyunlar"
            | "games"
            | "pc games"
            | "gog games"
            | "xboxgames"
            | "common"
            | "steamapps"
            | "steamlibrary"
            | "steam"
            | "riot games"
            | "epic games"
            | "ea games"
            | "program files"
            | "program files (x86)"
    )
}

pub(super) fn is_launcher_container_dir(dname: &str) -> bool {
    matches!(
        dname,
        "riot games"
            | "epic games"
            | "steam"
            | "steamlibrary"
            | "ubisoft"
            | "ea games"
            | "gog games"
            | "xboxgames"
    )
}

pub(super) fn is_noise_dir(dname: &str) -> bool {
    matches!(
        dname,
        "redist"
            | "_commonredist"
            | "directx"
            | "vcredist"
            | "monobleedingedge"
            | "crashreporter"
            | "battleye"
            | "easyanticheat"
            | "installer"
            | "__installer"
            | "launcher"
            | "portal"
            | "extras"
            | "eos"
            | "support"
            | "tools"
            | "sdk"
            | "bonus"
            | "soundtrack"
            | "artbook"
            | "appdata"
            | "$recycle.bin"
    ) || dname.starts_with('.')
}

pub(super) fn is_ignored_helper_exe(lower: &str) -> bool {
    matches!(
        lower,
        "javaw.exe"
            | "java.exe"
            | "leagueclient.exe"
            | "leagueclientux.exe"
            | "leagueclientuxrender.exe"
            | "riotclientservices.exe"
            | "riotclientux.exe"
            | "crashreportclient.exe"
            | "unins000.exe"
            | "uninstall.exe"
            | "vc_redist.x64.exe"
            | "vc_redist.x86.exe"
            | "dxsetup.exe"
            | "wallpaper32.exe"
            | "wallpaper64.exe"
            | "ui32.exe"
            | "unitycrashhandler64.exe"
            | "unitycrashhandler32.exe"
            | "ue4prereqsetup_x64.exe"
            | "ueprereqsetup_x64.exe"
            | "crs-handler.exe"
            | "crs-uploader.exe"
            | "bugsplat.exe"
            | "bsndrpt.exe"
            | "bsndrpt64.exe"
            | "easyanticheat_eos_setup.exe"
            | "easyanticheat_setup.exe"
            | "beservice.exe"
            | "beclient.exe"
            | "steamerrorreporter.exe"
            | "epicwebhelper.exe"
            | "epiconlineservicesinstaller.exe"
            | "ubisoftgamelauncher.exe"
            | "upc.exe"
            | "eadestiny.exe"
            | "eadesktop.exe"
            | "eabackgroundservice.exe"
            | "battle.net.exe"
            | "agent.exe"
            | "presentmon-2.6.0-x64.exe"
            | "framemd.exe"
            | "framemd-ui.exe"
            | "framemd-service.exe"
            | "framemd-tray.exe"
    ) || lower.contains("unins")
        || lower.contains("installer")
        || lower.contains("epiconlineservices")
        || lower.contains("crashreporter")
        || lower.contains("crashhandler")
        || lower.contains("redist")
        || lower.contains("prereq")
        || lower.starts_with("setup")
}

pub(super) fn is_system_process(lower: &str) -> bool {
    matches!(
        lower,
        "system"
            | "registry"
            | "memcompression"
            | "svchost.exe"
            | "explorer.exe"
            | "dwm.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "taskhostw.exe"
            | "sihost.exe"
            | "ctfmon.exe"
            | "conhost.exe"
            | "runtimebroker.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "msedgewebview2.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "code.exe"
            | "antigravity.exe"
            | "framemd.exe"
            | "framemd-ui.exe"
            | "framemd-service.exe"
            | "framemd-tray.exe"
            | "presentmon-2.6.0-x64.exe"
            | "vgc.exe"
            | "vgtray.exe"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prettify_cleans_deep_nested_game_titles() {
        let p = Path::new(
            r"C:\Games\Dying Light The Beast (2025)\Dying Light The Beast\ph_ft\work\bin\x64\DyingLightGame_TheBeast_x64_rwdi.exe",
        );
        assert_eq!(
            prettify_game_name(p, "DyingLightGame_TheBeast_x64_rwdi.exe"),
            "Dying Light The Beast"
        );
    }

    #[test]
    fn rejects_appdata_cache_stubs() {
        let stub = Path::new(r"C:\Users\example\AppData\Local\ubisoft\r6s\RainbowSix.exe");
        assert!(!is_valid_installed_game_exe(stub));
    }
}
