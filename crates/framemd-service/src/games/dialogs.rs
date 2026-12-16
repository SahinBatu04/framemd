use std::ffi::c_void;

#[repr(C)]
#[allow(non_snake_case)]
struct OpenFileNameW {
    lStructSize: u32,
    hwndOwner: isize,
    hInstance: isize,
    lpstrFilter: *const u16,
    lpstrCustomFilter: *mut u16,
    nMaxCustFilter: u32,
    nFilterIndex: u32,
    lpstrFile: *mut u16,
    nMaxFile: u32,
    lpstrFileTitle: *mut u16,
    nMaxFileTitle: u32,
    lpstrInitialDir: *const u16,
    lpstrTitle: *const u16,
    Flags: u32,
    nFileOffset: u16,
    nFileExtension: u16,
    lpstrDefExt: *const u16,
    lCustData: isize,
    lpfnHook: *const c_void,
    lpTemplateName: *const u16,
    pvReserved: *mut c_void,
    dwReserved: u32,
    FlagsEx: u32,
}

#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(lpbi: *mut BrowseInfoW) -> *mut c_void;
    fn SHGetPathFromIDListW(pidl: *const c_void, psz_path: *mut u16) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(pv: *mut c_void);
}

#[repr(C)]
#[allow(non_snake_case)]
struct BrowseInfoW {
    hwndOwner: isize,
    pidlRoot: *const c_void,
    pszDisplayName: *mut u16,
    lpszTitle: *const u16,
    ulFlags: u32,
    lpfn: *const c_void,
    lParam: isize,
    iImage: i32,
}

/// Opens a native Windows Folder Picker dialog (`SHBrowseForFolderW`).
pub fn pick_folder_dialog() -> Option<String> {
    let mut display_buf = [0u16; 260];
    let title: Vec<u16> = "Oyun Klasörü Seç (Örn: Oyunlar / SteamLibrary)\0"
        .encode_utf16()
        .collect();
    let mut bi = BrowseInfoW {
        hwndOwner: 0,
        pidlRoot: std::ptr::null(),
        pszDisplayName: display_buf.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: 0x0000_0041, // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
        lpfn: std::ptr::null(),
        lParam: 0,
        iImage: 0,
    };
    let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = vec![0u16; 1024];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl) };
    if ok == 0 {
        return None;
    }
    let end = path_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(path_buf.len());
    let path = String::from_utf16_lossy(&path_buf[..end])
        .trim()
        .to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

/// Opens a native Windows File Dialog filtered for `*.exe` files.
pub fn pick_exe_dialog() -> Option<String> {
    let mut file_buf = vec![0u16; 1024];
    let filter: Vec<u16> = "Game Executable (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Select Game Executable (.exe)\0".encode_utf16().collect();

    let mut ofn = OpenFileNameW {
        lStructSize: std::mem::size_of::<OpenFileNameW>() as u32,
        hwndOwner: 0,
        hInstance: 0,
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: std::ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: std::ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: std::ptr::null(),
        lpstrTitle: title.as_ptr(),
        Flags: 0x0000_1808, // OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: std::ptr::null(),
        lCustData: 0,
        lpfnHook: std::ptr::null(),
        lpTemplateName: std::ptr::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let end = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let path = String::from_utf16_lossy(&file_buf[..end])
        .trim()
        .to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

/// Opens a native Windows Save File dialog (`GetSaveFileNameW`) pre-filled with `default_name`.
pub fn pick_save_file_dialog(
    default_name: &str,
    filter_label: &str,
    ext_pattern: &str,
    default_ext: &str,
) -> Option<String> {
    let mut file_buf = [0u16; 1024];
    for (i, ch) in default_name
        .encode_utf16()
        .take(file_buf.len() - 1)
        .enumerate()
    {
        file_buf[i] = ch;
    }

    let filter_str = format!("{filter_label}\0{ext_pattern}\0All Files (*.*)\0*.*\0\0");
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let title: Vec<u16> = "FrameMD Raporunu Kaydet\0".encode_utf16().collect();
    let def_ext: Vec<u16> = format!("{default_ext}\0").encode_utf16().collect();

    let mut ofn = OpenFileNameW {
        lStructSize: std::mem::size_of::<OpenFileNameW>() as u32,
        hwndOwner: 0,
        hInstance: 0,
        lpstrFilter: filter.as_ptr(),
        lpstrCustomFilter: std::ptr::null_mut(),
        nMaxCustFilter: 0,
        nFilterIndex: 1,
        lpstrFile: file_buf.as_mut_ptr(),
        nMaxFile: file_buf.len() as u32,
        lpstrFileTitle: std::ptr::null_mut(),
        nMaxFileTitle: 0,
        lpstrInitialDir: std::ptr::null(),
        lpstrTitle: title.as_ptr(),
        // OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
        Flags: 0x0000_0002 | 0x0000_0800 | 0x0000_0008,
        nFileOffset: 0,
        nFileExtension: 0,
        lpstrDefExt: def_ext.as_ptr(),
        lCustData: 0,
        lpfnHook: std::ptr::null(),
        lpTemplateName: std::ptr::null(),
        pvReserved: std::ptr::null_mut(),
        dwReserved: 0,
        FlagsEx: 0,
    };

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let end = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let path = String::from_utf16_lossy(&file_buf[..end])
        .trim()
        .to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}
