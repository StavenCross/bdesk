pub(super) fn palette(label: &str) -> usize {
    let label = label.replace('·', "/");
    label
        .bytes()
        .fold(0usize, |a, b| a.wrapping_mul(31) + b as usize)
        % 3
}
pub fn color(label: &str) -> [u8; 4] {
    [
        [216, 197, 59, 255],
        [95, 182, 248, 255],
        [245, 141, 203, 255],
    ][palette(label)]
}
/// Keep the session suffix visible even for agents sharing a long profile name.
pub fn session_label(label: &str, limit: usize) -> String {
    let label = label.replace('·', "/");
    if label.len() > limit
        && let Some((name, id)) = label.rsplit_once(" / ")
    {
        let keep = limit.saturating_sub(id.len() + 4);
        return format!("{}~ / {id}", name.chars().take(keep).collect::<String>());
    }
    label
}

#[test]
fn preserve_session_and_color_across_surfaces() {
    let full = "VeryLongProfileName · 01234567";
    assert_eq!(session_label(full, 19), "VeryLon~ / 01234567");
    assert_eq!(session_label(full, 30), "VeryLongProfileName / 01234567");
    assert_eq!(color(full), color(&session_label(full, 30)));
}

#[test]
fn rounded_badge_is_transparent_outside_and_uses_smooth_type() {
    let pixels = super::pixels("Fixture", "save");
    assert_eq!(&pixels[0..4], &[0; 4]);
    let shades = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] == 255)
        .map(|p| p[0])
        .collect::<std::collections::HashSet<_>>();
    assert!(shades.len() > 20);
}
