use base64::Engine;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::ffi::c_void;
use std::io::Write;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

#[link(name = "shell32")]
extern "system" {
    fn ExtractIconExW(
        lpsz_file: PCWSTR,
        n_icon_index: i32,
        phicon_large: *mut HICON,
        phicon_small: *mut HICON,
        n_icons: u32,
    ) -> u32;
}

/// Extracts the primary 32x32 icon from a Windows `.exe` completely offline and encodes it as PNG data URL.
pub fn extract_exe_icon_data_url(exe_path: &str) -> Option<String> {
    let p = Path::new(exe_path);
    if !p.is_file() {
        return None;
    }
    let wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut large_icon = HICON::default();
    let count = unsafe {
        ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            &mut large_icon,
            std::ptr::null_mut(),
            1,
        )
    };
    if count == 0 || large_icon.0.is_null() {
        return None;
    }

    let result = unsafe { icon_to_png_data_url(large_icon) };
    unsafe {
        let _ = DestroyIcon(large_icon);
    }
    result
}

unsafe fn icon_to_png_data_url(hicon: HICON) -> Option<String> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let w: i32 = 32;
    let h: i32 = 32;
    let hdc = CreateCompatibleDC(None);
    if hdc.0.is_null() {
        cleanup_icon_bitmaps(&info);
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let target_bmp: HBITMAP = if !info.hbmColor.0.is_null() {
        info.hbmColor
    } else {
        info.hbmMask
    };

    let lines = GetDIBits(
        hdc,
        target_bmp,
        0,
        h as u32,
        Some(bgra.as_mut_ptr().cast::<c_void>()),
        &mut bmi,
        DIB_RGB_COLORS,
    );

    let _ = DeleteDC(hdc);
    cleanup_icon_bitmaps(&info);

    if lines == 0 {
        return None;
    }

    // Check if alpha channel is entirely zero (legacy icon without alpha mask)
    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    let mut scanlines = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for y in 0..h as usize {
        scanlines.push(0u8); // PNG filter type 0
        for x in 0..w as usize {
            let idx = (y * w as usize + x) * 4;
            let b = bgra[idx];
            let g = bgra[idx + 1];
            let r = bgra[idx + 2];
            let a = if has_alpha {
                bgra[idx + 3]
            } else if r == 0 && g == 0 && b == 0 {
                0
            } else {
                255
            };
            scanlines.extend_from_slice(&[r, g, b, a]);
        }
    }

    let png = encode_png_rgba(w as u32, h as u32, &scanlines)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png);
    Some(format!("data:image/png;base64,{b64}"))
}

unsafe fn cleanup_icon_bitmaps(info: &ICONINFO) {
    if !info.hbmColor.0.is_null() {
        let _ = DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.0.is_null() {
        let _ = DeleteObject(info.hbmMask);
    }
}

fn encode_png_rgba(width: u32, height: u32, raw_scanlines: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw_scanlines).ok()?;
    let idat = encoder.finish().ok()?;

    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &idat);
    write_png_chunk(&mut out, b"IEND", &[]);
    Some(out)
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(tag, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
