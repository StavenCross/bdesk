//! Install once on our Xvfb root. Never recolor an application's pixels.
use super::*;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, CreateGCAux};
pub(super) fn install(x: &RustConnection) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let screen = &x.setup().roots[0];
    let (w, h) = (screen.width_in_pixels, screen.height_in_pixels);
    let image = x.generate_id()?;
    let gc = x.generate_id()?;
    x.create_pixmap(24, image, screen.root, w, h)?.check()?;
    x.create_gc(gc, image, &CreateGCAux::new())?.check()?;
    // Short bands stay below the X11 request limit even on a wide display.
    let mut data = Vec::with_capacity(w as usize * 16 * 4);
    for top in (0..h).step_by(16) {
        data.clear();
        let rows = 16.min(h - top);
        for y in top..top + rows {
            let v = y as f32 / h as f32;
            for x in 0..w {
                let u = x as f32 / w as f32;
                let radius = ((u - 0.91).powi(2) * 3.16 + (v - 0.82).powi(2)).sqrt();
                let arc = ((radius * 17.).fract() - 0.5).abs();
                let wave = (1. - arc * 18.).max(0.) * (1. - radius).max(0.) * 44.;
                let glow = (1. - (u - 0.72).powi(2) * 2. - (v - 0.54).powi(2) * 2.).max(0.);
                let r = 15. + u * 39. + glow * 60. + wave;
                let g = 31. + (1. - u) * 22. + (1. - v) * 20. + wave;
                let b = 94. + (1. - v) * 42. + glow * 78. + wave;
                data.extend_from_slice(&[b as u8, g as u8, r as u8, 0]);
            }
        }
        x.put_image(
            ImageFormat::Z_PIXMAP,
            image,
            gc,
            w,
            rows,
            0,
            top as i16,
            0,
            24,
            &data,
        )?;
    }
    x.change_window_attributes(
        screen.root,
        &ChangeWindowAttributesAux::new().background_pixmap(image),
    )?
    .check()?;
    x.clear_area(false, screen.root, 0, 0, w, h)?;
    x.free_gc(gc)?;
    x.free_pixmap(image)?;
    x.flush()?;
    Ok(())
}
