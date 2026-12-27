//! A few pixels of the screen, as shown.
//!
//! Used to tell whether the game is drawing its own interface: the overlay
//! hides with it. This copies a small rectangle of the composed desktop,
//! the way a screenshot does; it asks nothing of the game's process or
//! window.

use crate::window::ScreenRect;

/// The pixels of `rect` as red, green, blue, row by row from the top, or
/// `None` when the screen could not be read.
#[cfg(windows)]
pub fn pixels(rect: ScreenRect) -> Option<Vec<[u8; 3]>> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, SRCCOPY,
    };

    let (width, height) = (rect.width as i32, rect.height as i32);
    if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
        return None;
    }
    let mut raw = vec![0u8; (width * height * 4) as usize];
    // SAFETY: every handle is checked before use and released on every
    // path; `raw` is as large as the 32-bit top-down bitmap described by
    // `info`, which is what GetDIBits writes.
    let copied = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let mut copied = false;
        if !memory.is_null() && !bitmap.is_null() {
            let before = SelectObject(memory, bitmap);
            let drawn = BitBlt(memory, 0, 0, width, height, screen, rect.x, rect.y, SRCCOPY);
            SelectObject(memory, before);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            // Negative: rows from the top.
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let rows = GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                raw.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            copied = drawn != 0 && rows == height;
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !memory.is_null() {
            DeleteDC(memory);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        copied
    };
    // Windows hands the bytes over as blue, green, red, unused.
    copied.then(|| {
        raw.chunks_exact(4)
            .map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect()
    })
}

/// Not available on this platform.
#[cfg(not(windows))]
pub fn pixels(_rect: ScreenRect) -> Option<Vec<[u8; 3]>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_or_absurd_rectangle_is_not_read() {
        let rect = |width, height| ScreenRect {
            x: 0,
            y: 0,
            width,
            height,
        };
        assert_eq!(pixels(rect(0, 10)), None);
        assert_eq!(pixels(rect(10, 0)), None);
        assert_eq!(pixels(rect(100_000, 10)), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_rectangle_of_the_screen_has_one_pixel_per_point() {
        // A machine without a desktop session may refuse: only the size is
        // checked, and only when there is an answer.
        if let Some(found) = pixels(ScreenRect {
            x: 0,
            y: 0,
            width: 8,
            height: 4,
        }) {
            assert_eq!(found.len(), 32);
        }
    }
}
