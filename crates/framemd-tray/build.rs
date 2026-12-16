use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    let icon_path = root
        .join("app")
        .join("src-tauri")
        .join("icons")
        .join("icon.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());

    if !icon_path.is_file() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("tray_icon.rc");
    let icon_fwd = icon_path.to_string_lossy().replace('\\', "/");
    fs::write(&rc_path, format!("1 ICON \"{icon_fwd}\"\n")).unwrap();

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let res_path = out_dir.join("tray_icon.res");
        let rc_exe = find_msvc_rc_exe().unwrap_or_else(|| PathBuf::from("rc.exe"));
        if let Ok(st) = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .status()
        {
            if st.success() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    } else {
        let obj_path = out_dir.join("tray_icon.o");
        let windres = if Path::new("C:/msys64/ucrt64/bin/windres.exe").is_file() {
            "C:/msys64/ucrt64/bin/windres.exe"
        } else {
            "windres"
        };
        if let Ok(st) = Command::new(windres)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&obj_path)
            .status()
        {
            if st.success() {
                println!("cargo:rustc-link-arg-bins={}", obj_path.display());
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
