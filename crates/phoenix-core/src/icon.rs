//! Program icons as raw BGRA pixels.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLPROPERTY_PRODUCTICON, MsiGetProductInfoW,
};
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::inventory::IconSource;

/// A decoded icon: `width * height` pixels in BGRA order, straight alpha.
#[derive(Clone, Debug)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The icon Windows Installer cached for an installed MSI product.
pub(crate) fn msi_product_icon(product_code: &str) -> Option<IconSource> {
    let code = HSTRING::from(product_code);
    let mut length = 0;
    // SAFETY: The product code and length outlive the call. A null buffer queries the size.
    let result =
        unsafe { MsiGetProductInfoW(&code, INSTALLPROPERTY_PRODUCTICON, None, Some(&mut length)) };
    if (result != ERROR_SUCCESS.0 && result != ERROR_MORE_DATA.0) || length == 0 {
        return None;
    }

    length += 1; // The returned length excludes the terminating null.
    let mut buffer = vec![0; length as usize];
    // SAFETY: The buffer is writable for `length` UTF-16 code units.
    let result = unsafe {
        MsiGetProductInfoW(
            &code,
            INSTALLPROPERTY_PRODUCTICON,
            Some(PWSTR(buffer.as_mut_ptr())),
            Some(&mut length),
        )
    };
    (result == ERROR_SUCCESS.0 && length > 0).then(|| IconSource {
        path: OsString::from_wide(&buffer[..length as usize]).into(),
        index: 0,
    })
}

/// Extracts the icon at `source.index` scaled to `size` pixels, or `None` when
/// the file has no such icon.
pub fn load_icon(source: &IconSource, size: u32) -> Option<IconImage> {
    let path = HSTRING::from(source.path.as_os_str());
    let mut icon = HICON::default();
    // SAFETY: `path` outlives the call; the icon handle is destroyed below.
    unsafe {
        SHDefExtractIconW(
            PCWSTR(path.as_ptr()),
            source.index,
            0,
            Some(&mut icon),
            None,
            size,
        )
        .ok()
        .ok()?;
        if icon.is_invalid() {
            return None;
        }
        let image = icon_pixels(icon);
        let _ = DestroyIcon(icon);
        image
    }
}

/// SAFETY: `icon` must be a valid icon handle.
unsafe fn icon_pixels(icon: HICON) -> Option<IconImage> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info).ok()? };
    let dc = unsafe { CreateCompatibleDC(None) };
    let image = unsafe { read_bitmaps(dc, info.hbmColor, info.hbmMask) };
    unsafe {
        let _ = DeleteDC(dc);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
    }
    image
}

/// SAFETY: `dc` must be a memory DC; the bitmaps must be valid or null.
unsafe fn read_bitmaps(dc: HDC, color: HBITMAP, mask: HBITMAP) -> Option<IconImage> {
    if color.is_invalid() {
        return None;
    }
    let mut bitmap = BITMAP::default();
    let read = unsafe {
        GetObjectW(
            color.into(),
            size_of::<BITMAP>() as i32,
            Some(std::ptr::from_mut(&mut bitmap).cast()),
        )
    };
    if read == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
        return None;
    }
    let (width, height) = (bitmap.bmWidth as u32, bitmap.bmHeight as u32);
    let mut bgra = unsafe { bits_32(dc, color, width, height)? };
    if bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        // Icon without an alpha channel: opaque wherever the AND mask is black.
        let mask = unsafe { bits_32(dc, mask, width, height)? };
        for (pixel, mask) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0)
        {
            pixel[3] = if mask[0] == 0 { 255 } else { 0 };
        }
    }
    Some(IconImage {
        width,
        height,
        bgra,
    })
}

/// SAFETY: `dc` must be a memory DC and `bitmap` a valid bitmap.
unsafe fn bits_32(dc: HDC, bitmap: HBITMAP, width: u32, height: u32) -> Option<Vec<u8>> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative height: top-down rows.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    (lines == height as i32).then_some(pixels)
}
