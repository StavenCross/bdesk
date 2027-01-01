use super::*;
#[derive(serde::Deserialize)]
pub(super) struct Query(
    pub(super) String,
    pub(super) String,
    pub(super) Option<String>,
    #[serde(default)] pub(super) Option<String>,
    #[serde(default)] pub(super) Option<String>,
    #[serde(default)] pub(super) bool,
    #[serde(default)] pub(super) Option<String>,
);

pub(super) fn matches_search(name: &str, term: Option<&str>) -> bool {
    term.is_none_or(|s| name.to_lowercase().contains(s))
}
impl Query {
    pub(super) fn offset(&self) -> Option<(i32, usize)> {
        page_offset(self.3.as_deref().unwrap_or("0"))
    }
}

// Nonempty matches already carry the truncation flag into publish_controls.
pub(super) fn filter_rows<T>(
    rows: &mut Vec<T>,
    incomplete: bool,
    offset: usize,
    keep: impl FnMut(&T) -> bool,
) -> bool {
    rows.retain(keep);
    rows.drain(..offset.min(rows.len()));
    incomplete && rows.is_empty()
}

// The first number in a compound offset selects a slice of large containers.
// The second skips matches in that slice, after applying the original filters.
pub(super) fn page_offset(value: &str) -> Option<(i32, usize)> {
    let (start, skip) = value.split_once(':').unwrap_or(("0", value));
    let start = start.parse::<i32>().ok()?;
    (start >= 0).then_some((start, skip.parse().ok()?))
}

pub(super) fn parse_path(path: &str) -> Result<Vec<i32>> {
    let bad = ("refused", "invalid_path");
    if path.split('/').count() > 64 {
        return Err(bad);
    }
    path.split('/')
        .map(|v| v.parse::<i32>().ok().filter(|n| *n >= 0).ok_or(bad))
        .collect()
}
