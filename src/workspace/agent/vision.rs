//! A screenshot is an explicit read. Retain geometry for input, never pixels.
mod geometry;
mod gesture;
use super::*;
use crate::workspace::seat::Seat;
use base64::{Engine, engine::general_purpose::STANDARD};
use geometry::Geometry;
use std::time::Instant;
const BAD: (&str, &str) = ("refused", "invalid_image_scope");
const STALE: (&str, &str) = ("refused", "observe_again");
const LOST: (&str, &str) = ("unavailable", "image_unavailable");

pub(super) struct View {
    reference: String,
    scope: String,
    geometry: Geometry,
}

fn encode(frame: &[u8], width: u32, geometry: Geometry) -> Result<Vec<u8>> {
    let [w, h] = geometry.size;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let [px, py] = geometry.pixel(x, y);
            let i = ((py * width + px) * 4) as usize;
            let pixel = frame.get(i..i + 3).ok_or(LOST)?;
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    let mut bytes = vec![];
    let mut png = png::Encoder::new(&mut bytes, w, h);
    png.set_depth(png::BitDepth::Eight);
    png.set_color(png::ColorType::Rgb);
    png.write_header()
        .map_err(|_| LOST)?
        .write_image_data(&rgb)
        .map_err(|_| LOST)?;
    Ok(bytes)
}

impl DesktopState {
    fn image_geometry(&self, who: &Session, scope: &str) -> Result<(Geometry, u32)> {
        let (width, height) = match &self.backend {
            Backend::Private(_) => (1920, 1080),
            Backend::Personal { seat, .. } => seat.monitor().map_err(|e| ("refused", e))?.size,
        };
        let native = scope.ends_with(":full");
        let name = scope.strip_suffix(":full").unwrap_or(scope);
        let rect = if name == "desktop" {
            [0, 0, width as u32, height as u32]
        } else if let Some(id) = name.strip_prefix("window:") {
            let [x, y, w, h] = match &self.backend {
                Backend::Private(ws) => {
                    let client = apps::window::active(ws, self.app_pid(who, id)?)?;
                    client.bounds().into()
                }
                Backend::Personal { seat, .. } => seat.region(id).map_err(|e| ("refused", e))?,
            };
            if x < 0 || y < 0 || w <= 0 || h <= 0 {
                return Err(BAD);
            }
            [x as u32, y as u32, w as u32, h as u32]
        } else {
            name.strip_prefix("region:")
                .ok_or(BAD)?
                .split(',')
                .map(str::parse)
                .collect::<std::result::Result<Vec<u32>, _>>()
                .map_err(|_| BAD)?
                .try_into()
                .map_err(|_| BAD)?
        };
        let geometry = Geometry::new(rect, native || name.starts_with("region:")).ok_or(BAD)?;
        if rect[0] + rect[2] > width as u32 || rect[1] + rect[3] > height as u32 {
            return Err(BAD);
        }
        Ok((geometry, width as u32))
    }
    pub(super) fn screenshot(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        scope: &str,
        file: bool,
    ) -> Result<Value> {
        self.image = None;
        let (geometry, width) = self.image_geometry(who, scope)?;
        let _flight = seat.begin(who, proof, "screenshot")?;
        let authorize = || {
            seat.get()
                .map_err(|e| e.1)?
                .control
                .validate(who, proof, Instant::now())
        };
        let frame = match &self.backend {
            Backend::Private(ws) => ws.frame()?,
            Backend::Personal { seat, .. } => {
                let monitor = seat.monitor().map_err(|e| ("refused", e))?;
                let screen = monitor
                    .connect(|| {}, &authorize)
                    .map_err(|e| ("unavailable", e))?;
                screen.frame(&authorize).map_err(|e| ("unavailable", e))?
            }
        };
        if self.image_geometry(who, scope)?.0.rect != geometry.rect {
            return Err(STALE);
        }
        let png = encode(&frame, width, geometry)?;
        authorize().map_err(|e| ("refused", e))?;
        let reference = nonce().map_err(|e| ("unavailable", e))?;
        let [x, y, w, h] = geometry.rect;
        let [a, b] = geometry.size;
        let mut data = json!({"ref":reference,"origin":[x,y],"original_size":[w,h],"image_size":[a,b],
            "scale":[a as f64/w as f64,b as f64/h as f64],"model_images":1});
        if file {
            use std::io::Write;
            let target = match self.backend {
                Backend::Private(_) => Target::Private,
                Backend::Personal { .. } => Target::Personal,
            };
            let mut tmp = tempfile::Builder::new()
                .prefix("bdesk-shot-")
                .suffix(".png")
                .tempfile_in(crate::workspace::service::directory(target)?)
                .map_err(|_| LOST)?;
            tmp.write_all(&png).map_err(|_| LOST)?;
            data["path"] = json!(tmp.path());
            data["expires_seconds"] = json!(120);
            let path = tmp.into_temp_path();
            std::thread::Builder::new()
                .spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(120));
                    drop(path);
                })
                .map_err(|_| LOST)?;
        } else {
            data["png"] = json!(STANDARD.encode(png));
        }
        authorize().map_err(|e| ("refused", e))?;
        self.image = Some(View {
            reference,
            geometry,
            scope: scope.to_string(),
        });
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_encodes_only_requested_pixels() {
        let data = encode(
            &[1, 2, 3, 0, 4, 5, 6, 0],
            2,
            Geometry::new([1, 0, 1, 1], true).unwrap(),
        )
        .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .unwrap();
        let mut pixel = [0; 3];
        reader.next_frame(&mut pixel).unwrap();
        assert_eq!(pixel, [6, 5, 4]);
    }
}
