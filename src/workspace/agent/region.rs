use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use bdesk::directed::Window;

pub(super) fn crop(
    ws: &crate::workspace::Workspace,
    window: Window,
    bounds: (i32, i32, i32, i32),
    region: &str,
) -> Result<Value> {
    let image = window
        .crop(&ws.x, bounds, region)
        .map_err(|e| ("refused", e))?;
    Ok(json!({"png":STANDARD.encode(image),"model_images":1}))
}
