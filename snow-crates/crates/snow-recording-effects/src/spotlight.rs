//! Mouse-following spotlight for recorded frames.
//!
//! The region around the pointer stays untouched while the surrounding pixels
//! are darkened, keeping attention on the demoed area without touching the
//! captured source. A soft feather avoids a hard circular seam.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);
static RADIUS: AtomicU32 = AtomicU32::new(180);
static STRENGTH: AtomicU8 = AtomicU8::new(90);

pub const MIN_SPOTLIGHT_RADIUS: u32 = 48;
pub const MAX_SPOTLIGHT_RADIUS: u32 = 720;

/// Configures the effect globally. Invalid values are clamped; callers can
/// invoke this while a recording is running.
pub fn configure(enabled: bool, radius: u32, strength: u8) {
    RADIUS.store(
        radius.clamp(MIN_SPOTLIGHT_RADIUS, MAX_SPOTLIGHT_RADIUS),
        Ordering::Release,
    );
    STRENGTH.store(strength.min(200), Ordering::Release);
    ENABLED.store(enabled, Ordering::Release);
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

fn dim(pixel: &mut [u8], strength: u32) {
    if strength == 0 || pixel.len() < 3 {
        return;
    }
    for channel in &mut pixel[..3] {
        *channel = ((u32::from(*channel) * (255 - strength) + 127) / 255) as u8;
    }
}

/// Applies the spotlight to a contiguous RGBA frame.
pub fn apply_to_rgba(pixels: &mut [u8], (width, height): (u32, u32), (cx, cy): (i32, i32)) {
    if !is_enabled() || width == 0 || height == 0 {
        return;
    }
    let strength = u32::from(STRENGTH.load(Ordering::Acquire));
    if strength == 0 {
        return;
    }
    let radius = RADIUS.load(Ordering::Acquire) as f32;
    let feather = (radius * 0.22).max(8.0);
    let inner2 = (radius - feather / 2.0).max(1.0).powi(2);
    let outer2 = (radius + feather / 2.0).powi(2);
    let stride = width as usize * 4;
    if pixels.len() < stride * height as usize {
        return;
    }

    for y in 0..height {
        let dy = f32::from(y as i32 - cy);
        let dy2 = dy * dy;
        let row_start = y as usize * stride;
        for x in 0..width {
            let dx = f32::from(x as i32 - cx);
            let distance2 = dx * dx + dy2;
            let local = if distance2 <= inner2 {
                0
            } else if distance2 >= outer2 {
                strength
            } else {
                let distance = distance2.sqrt();
                let t = (distance - (radius - feather / 2.0)) / feather;
                (strength as f32 * t.clamp(0.0, 1.0)).round() as u32
            };
            if local == 0 {
                continue;
            }
            let start = row_start + x as usize * 4;
            dim(&mut pixels[start..start + 4], local);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_leaves_focus_area_untouched_and_dims_outside() {
        configure(true, 100, 100);
        let mut pixels = vec![255u8; 32 * 32 * 4];
        apply_to_rgba(&mut pixels, (32, 32), (16, 16));
        let center = (16 * 32 + 16) * 4;
        assert_eq!(&pixels[center..center + 3], &[255, 255, 255]);
        let corner = 0;
        assert!(pixels[corner] < 255);
        configure(false, 100, 100);
    }

    #[test]
    fn disabled_spotlight_is_identity() {
        configure(false, 100, 100);
        let mut pixels = vec![123u8; 8 * 8 * 4];
        apply_to_rgba(&mut pixels, (8, 8), (4, 4));
        assert!(pixels.iter().all(|value| *value == 123));
    }
}
