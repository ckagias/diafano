//! Draws the tray icon at runtime, so it is sharp at any DPI and needs no image file.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

/// A translucent rounded bar (a taskbar) holding three dots (its icons).
pub fn create() -> Option<HICON> {
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as usize;
    let size = n as f32;
    let (r, g, b) = (0x5a as f32, 0xb4 as f32, 0xff as f32);

    let bar = RoundRect { x0: 0.5, y0: size * 0.28, x1: size - 0.5, y1: size * 0.72, radius: size * 0.22 };
    let stroke = (size / 16.0).max(1.0);
    let dot = size * 0.09;
    let dots = [size * 0.3, size * 0.5, size * 0.7];
    let middle = size * 0.5;

    let mut pixels = vec![0u32; n * n];
    for y in 0..n {
        for x in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = bar.distance(px, py);
            let outer = coverage(d);
            let inner = coverage(d + stroke);
            let dots = dots
                .iter()
                .map(|&cx| coverage(((px - cx).powi(2) + (py - middle).powi(2)).sqrt() - dot))
                .fold(0.0f32, f32::max);
            let alpha = ((outer - inner) + inner * 0.4).max(dots).clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u32;
            // Icons take straight (not premultiplied) BGRA.
            pixels[y * n + x] = if a == 0 { 0 } else { a << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32 };
        }
    }

    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n as i32,
                biHeight: -(n as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = core::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        core::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.ok()
    }
}

struct RoundRect {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
}

impl RoundRect {
    /// Signed distance from the edge: negative inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let (cx, cy) = ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0);
        let (hx, hy) = ((self.x1 - self.x0) / 2.0 - self.radius, (self.y1 - self.y0) / 2.0 - self.radius);
        let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        outside + qx.max(qy).min(0.0) - self.radius
    }
}

fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}
