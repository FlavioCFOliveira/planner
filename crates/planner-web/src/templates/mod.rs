//! askama templates and their view models (A4).

pub mod admin;
pub mod audit;
pub mod boards;
pub mod comments;
pub mod filters;
pub mod gantt;
pub mod identity;
pub mod layout;
pub mod messages;
pub mod overview;
pub mod planning;
pub mod projects;
pub mod tags;
pub mod tokens;
pub mod urls;
pub mod work_items;

/// The path below `assets/` of the Tabler Icons sprite (`@tabler/icons-sprite` 3.55.0,
/// architecture.md A15).
pub const SPRITE_ASSET: &str = "vendor/tabler-sprite-3.55.0.svg";

/// The content-hashed URL of the Tabler Icons sprite, which every template icon references as
/// `{sprite}#tabler-{name}` (architecture.md, WEBSITE presentation, Icons). The sprite is an
/// embedded asset, so the URL is always known; the empty string is unreachable.
#[must_use]
pub fn sprite() -> &'static str {
    crate::assets::asset_url(SPRITE_ASSET).unwrap_or_default()
}
