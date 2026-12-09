use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use sling_core::{SlingError, SlingResult};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::HSTRING;

use crate::start_menu::ComApartmentGuard;

const DEFAULT_ICON_SIZE: i32 = 64;
const MAX_ICON_DIMENSION: u32 = 1024;

pub(crate) fn checked_rgba_buffer_len(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || width > MAX_ICON_DIMENSION || height > MAX_ICON_DIMENSION {
        return None;
    }
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
}

struct HBitmapGuard(HBITMAP);
impl Drop for HBitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Owns the HBITMAP returned by IShellItemImageFactory::GetImage.
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct HdcGuard(HDC);
impl Drop for HdcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Owns the memory DC created by CreateCompatibleDC.
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct HIconGuard(HICON);
impl Drop for HIconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Owns the HICON returned by ExtractIconExW.
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

/// Extracts a crisp 64x64 RGBA PNG original software icon for any Windows `.exe`, `.lnk`,
/// `.ico`, or UWP (`shell:AppsFolder\<AUMID>`), with sidecar `.ico` and `ExtractIconExW` fallback.
pub fn extract_icon_png(target: &Path) -> SlingResult<Option<Vec<u8>>> {
    let raw = target.to_string_lossy();
    if raw.is_empty() {
        return Ok(None);
    }

    let _com = ComApartmentGuard::enter();

    // PortableApps packages declare an explicit high-res `AppInfo/appicon.ico`; prefer it
    // before Shell fallback so iconless wrappers never settle for Windows' generic white exe icon.
    if let Some(appinfo_ico) = find_portable_appinfo_ico(target)
        && let Some(png) = extract_via_shell_factory(&appinfo_ico)?
    {
        return Ok(Some(png));
    }

    if let Some(png) = extract_via_shell_factory(target)? {
        return Ok(Some(png));
    }

    if let Some(stem_ico) = find_stem_sidecar_ico(target)
        && let Some(png) = extract_via_shell_factory(&stem_ico)?
    {
        return Ok(Some(png));
    }

    extract_via_pe_icon_fallback(target)
}

fn find_portable_appinfo_ico(target: &Path) -> Option<PathBuf> {
    let parent = target.parent()?;
    [
        parent.join("App").join("AppInfo").join("appicon.ico"),
        parent.join("AppInfo").join("appicon.ico"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn find_stem_sidecar_ico(target: &Path) -> Option<PathBuf> {
    let parent = target.parent()?;
    let stem = target.file_stem()?.to_str()?;
    let cand = parent.join(format!("{stem}.ico"));
    cand.is_file().then_some(cand)
}

fn extract_via_shell_factory(target: &Path) -> SlingResult<Option<Vec<u8>>> {
    let wide = HSTRING::from(target.as_os_str());

    // SAFETY: Valid COM apartment and HSTRING; GDI resources are released via RAII guards.
    unsafe {
        let Ok(factory): windows::core::Result<IShellItemImageFactory> =
            SHCreateItemFromParsingName(&wide, None)
        else {
            return Ok(None);
        };

        let req_size = SIZE {
            cx: DEFAULT_ICON_SIZE,
            cy: DEFAULT_ICON_SIZE,
        };
        let hbm = match factory.GetImage(req_size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) {
            Ok(bm) => bm,
            Err(_) => match factory.GetImage(req_size, SIIGBF_BIGGERSIZEOK) {
                Ok(bm) => bm,
                Err(_) => return Ok(None),
            },
        };
        let hbm_guard = HBitmapGuard(hbm);
        hbitmap_to_png(hbm_guard.0)
    }
}

fn extract_via_pe_icon_fallback(target: &Path) -> SlingResult<Option<Vec<u8>>> {
    if !target.is_file() {
        return Ok(None);
    }
    let wide = HSTRING::from(target.as_os_str());
    let mut large = [HICON::default(); 1];

    // SAFETY: Valid HSTRING path and 1-element output slice; HICON and HBITMAPs are RAII-guarded.
    unsafe {
        let extracted = ExtractIconExW(&wide, 0, Some(large.as_mut_ptr()), None, 1);
        if extracted == 0 || extracted == u32::MAX || large[0].is_invalid() {
            return Ok(None);
        }
        let icon_guard = HIconGuard(large[0]);
        let mut info = ICONINFO::default();
        if GetIconInfo(icon_guard.0, &mut info).is_err() {
            return Ok(None);
        }
        let color_guard = HBitmapGuard(info.hbmColor);
        let _mask_guard = HBitmapGuard(info.hbmMask);
        if color_guard.0.is_invalid() {
            return Ok(None);
        }
        hbitmap_to_png(color_guard.0)
    }
}

unsafe fn hbitmap_to_png(hbm: HBITMAP) -> SlingResult<Option<Vec<u8>>> {
    // SAFETY: Caller provides a valid HBITMAP owned by an RAII guard.
    unsafe {
        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(hbm.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bmp as *mut BITMAP).cast::<c_void>()),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            return Ok(None);
        }

        let width = bmp.bmWidth as u32;
        let height = bmp.bmHeight as u32;
        let Some(buf_len) = checked_rgba_buffer_len(width, height) else {
            return Ok(None);
        };
        let dc = HdcGuard(CreateCompatibleDC(None));
        if dc.0.is_invalid() {
            return Ok(None);
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; buf_len];
        let lines = GetDIBits(
            dc.0,
            hbm,
            0,
            height,
            Some(pixels.as_mut_ptr().cast::<c_void>()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            return Ok(None);
        }

        // Convert BGRA -> RGBA and handle legacy icons that leave alpha = 0 across all pixels.
        let any_alpha = pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
        for px in pixels.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            if !any_alpha {
                px[3] = 255;
            }
        }

        let png_bytes = encode_rgba_png(width, height, &pixels)?;
        Ok(Some(png_bytes))
    }
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> SlingResult<Vec<u8>> {
    let mut out = Vec::with_capacity(4096);
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| SlingError::Platform(format!("png header failed: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| SlingError::Platform(format!("png encode failed: {e}")))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn extracts_valid_png_icon_from_windows_notepad() {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let notepad = PathBuf::from(sys_root).join("System32").join("notepad.exe");
        if !notepad.is_file() {
            return;
        }
        let png_bytes = extract_icon_png(&notepad)
            .expect("extract call succeeds")
            .expect("notepad has a shell icon");
        assert!(png_bytes.len() > 64);
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn rejects_zero_oversized_and_overflowing_icon_dimensions() {
        assert_eq!(checked_rgba_buffer_len(64, 64), Some(64 * 64 * 4));
        assert_eq!(checked_rgba_buffer_len(0, 64), None);
        assert_eq!(checked_rgba_buffer_len(2048, 2048), None);
        assert_eq!(checked_rgba_buffer_len(u32::MAX, u32::MAX), None);
    }
}
