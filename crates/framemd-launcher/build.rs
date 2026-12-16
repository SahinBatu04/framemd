use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    let release_dir = root.join("target").join("release");

    let app_bin = release_dir.join("framemd-app.exe");
    let svc_bin = release_dir.join("framemd-service.exe");
    let tray_bin = release_dir.join("framemd-tray.exe");
    assert!(
        app_bin.is_file(),
        "framemd-app.exe missing at {}",
        app_bin.display()
    );
    assert!(
        svc_bin.is_file(),
        "framemd-service.exe missing at {}",
        svc_bin.display()
    );
    assert!(
        tray_bin.is_file(),
        "framemd-tray.exe missing at {}",
        tray_bin.display()
    );

    let presentmon_bin = root.join("sidecar").join("PresentMon-2.6.0-x64.exe");
    assert!(
        presentmon_bin.is_file(),
        "PresentMon-2.6.0-x64.exe missing at {}",
        presentmon_bin.display()
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    // On MinGW GNU, webview2-com-sys ships a dynamic x64 WebView2Loader.dll.
    // On MSVC (e.g. GitHub Actions windows-latest), Tauri v2 statically links WebView2LoaderStatic.lib,
    // so if no DLL is emitted, embed an empty 0-byte marker that main.rs skips at runtime.
    let wv2_dll = match find_webview2_dll(&release_dir.join("build")) {
        Some(p) => p,
        None => {
            let empty_marker = out_dir.join("WebView2Loader.static.empty");
            fs::write(&empty_marker, []).unwrap();
            empty_marker
        }
    };

    let icon_path = root
        .join("app")
        .join("src-tauri")
        .join("icons")
        .join("icon.ico");
    assert!(
        icon_path.is_file(),
        "icon.ico missing at {}",
        icon_path.display()
    );

    println!("cargo:rustc-env=FRAMEMD_APP_BIN={}", app_bin.display());
    println!("cargo:rustc-env=FRAMEMD_SVC_BIN={}", svc_bin.display());
    println!("cargo:rustc-env=FRAMEMD_TRAY_BIN={}", tray_bin.display());
    println!("cargo:rustc-env=FRAMEMD_WV2_DLL={}", wv2_dll.display());
    println!(
        "cargo:rustc-env=FRAMEMD_PRESENTMON_BIN={}",
        presentmon_bin.display()
    );
    println!("cargo:rerun-if-changed={}", app_bin.display());
    println!("cargo:rerun-if-changed={}", svc_bin.display());
    println!("cargo:rerun-if-changed={}", tray_bin.display());
    println!("cargo:rerun-if-changed={}", wv2_dll.display());
    println!("cargo:rerun-if-changed={}", presentmon_bin.display());
    println!("cargo:rerun-if-changed={}", icon_path.display());

    embed_windows_icon(&out_dir, &icon_path);
}

fn embed_windows_icon(out_dir: &Path, icon_path: &Path) {
    let rc_path = out_dir.join("icon.rc");
    let icon_fwd = icon_path.to_string_lossy().replace('\\', "/");
    fs::write(&rc_path, format!("1 ICON \"{icon_fwd}\"\n")).unwrap();

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let res_path = out_dir.join("icon.res");
        let rc_exe = find_msvc_rc_exe().unwrap_or_else(|| PathBuf::from("rc.exe"));
        match Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .status()
        {
            Ok(st) if st.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
            _ => {
                println!(
                    "cargo:warning=rc.exe unavailable ({}); skipping launcher icon embedding",
                    rc_exe.display()
                );
            }
        }
    } else {
        let obj_path = out_dir.join("icon.o");
        let windres = if Path::new("C:/msys64/ucrt64/bin/windres.exe").is_file() {
            "C:/msys64/ucrt64/bin/windres.exe"
        } else {
            "windres"
        };
        match Command::new(windres)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&obj_path)
            .status()
        {
            Ok(st) if st.success() => {
                println!("cargo:rustc-link-arg-bins={}", obj_path.display());
            }
            _ => {
                println!("cargo:warning=windres unavailable; skipping launcher icon embedding");
            }
        }
    }
}

fn find_msvc_rc_exe() -> Option<PathBuf> {
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    versions.sort();
    versions.pop()
}

fn find_webview2_dll(build_dir: &Path) -> Option<PathBuf> {
    let nested = build_dir.join("webview2-com-sys");
    if let Ok(entries) = fs::read_dir(&nested) {
        for entry in entries.flatten() {
            let candidate = entry
                .path()
                .join("out")
                .join("x64")
                .join("WebView2Loader.dll");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let entries = fs::read_dir(build_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("webview2-com-sys-") {
            let candidate = entry
                .path()
                .join("out")
                .join("x64")
                .join("WebView2Loader.dll");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
