//! The tag list, its row and its form dialog (FR-TAG-001…015, FR-TAG-022…027; web-api.md W3, W7).
//!
//! The structs borrow the business outputs as the services return them (LA28). Tag controls follow
//! `ProjectContext::can_write` (FR-TAG-011, LA29). The colour swatch is a Tabler status dot
//! whose `style` attribute takes `Color`'s `Display` (`#RRGGBB`, FR-TAG-015), a typed value
//! (security.md SE7, `style` attribute values).
//!
//! Every tag occurrence renders through the `tag` macro of `macros.html` as a GitLab-style
//! scoped-label pill (architecture.md A17, Tag pills); [`tag_colors`] gives it the pill colour
//! (the tag colour, or [`NO_COLOR`]), the text colour on it ([`text_color`]) and the text
//! colour of a scoped tag's value part ([`value_color`]), without allocating.

use askama::Template;
use planner_business_contracts::dto::{EmptyPlanningList, ProjectContext, TagListView};
use planner_domain::entities::Tag;
use planner_domain::enums::TagType;
use planner_domain::values::Color;

use super::filter_bar::{BarField, FieldBar, FieldListUrl, StateLink};
use super::layout::PageCaller;
use super::pagination::{ListAt, PageBlock};
use super::urls::project_url;
use crate::filter::{ListField, ListQuery};

/// The pill colour of a tag without a colour: `#737373`, Tabler's `--tblr-secondary`
/// (gray-500), substituted before rendering (architecture.md A17, Tag without colour).
pub const NO_COLOR: Color = match Color::from_rgb(0x0073_7373) {
    Ok(color) => color,
    Err(_) => panic!("#737373 is a 24-bit colour"),
};

/// The relative luminance above which black text has the higher contrast ratio on a colour:
/// √0.0525 − 0.05, where 1.05 / (L + 0.05) = (L + 0.05) / 0.05 (architecture.md A17, Text
/// colour on the tag colour; WCAG 2.2 "relative luminance", "contrast ratio").
pub const LUMINANCE_THRESHOLD: f64 = 0.1791;

/// The relative luminance from which a tag colour, as text on the value background `#262626`,
/// reaches 4.5:1 (WCAG 2.2 SC 1.4.3): 4.5 × (0.019382 + 0.05) − 0.05, with 0.019382 the
/// relative luminance of `#262626` (architecture.md A17, Value text colour).
pub const VALUE_LUMINANCE_THRESHOLD: f64 = 0.26222;

/// The value text colour of a scoped tag whose colour is too dark on the value background:
/// `#e5e5e5`, Tabler's dark-mode body text colour (architecture.md A17, Value text colour).
pub const VALUE_FALLBACK: &str = "#e5e5e5";

/// The text colour of a scoped tag's value part, a typed value of the `style` attribute
/// (security.md SE7): the tag colour, or [`VALUE_FALLBACK`]. Its `Display` writes `#RRGGBB`
/// without allocating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueColor {
    /// The tag colour, which reaches 4.5:1 on `#262626`.
    Tag(Color),
    /// [`VALUE_FALLBACK`].
    Fallback,
}

impl std::fmt::Display for ValueColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tag(color) => std::fmt::Display::fmt(color, f),
            Self::Fallback => f.write_str(VALUE_FALLBACK),
        }
    }
}

/// The colours of a tag pill: `bg` the tag colour (or [`NO_COLOR`]), the pill's background
/// and border; `fg` the text colour on it, `#000000` or `#ffffff`; `value` the text colour of
/// a scoped tag's value part. All are typed `#RRGGBB` values of the `style` attribute
/// (security.md SE7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagColors {
    /// The tag colour, or [`NO_COLOR`] for a tag without one.
    pub bg: Color,
    /// The text colour on `bg` ([`text_color`]).
    pub fg: &'static str,
    /// The text colour of the value part on `#262626` ([`value_color`]).
    pub value: ValueColor,
}

/// The pill colours of a tag whose colour is `color` (architecture.md A17).
/// Takes `&Option` because askama passes a field argument by reference (`&(t.color)`).
#[must_use]
pub fn tag_colors(color: &Option<Color>) -> TagColors {
    let bg = color.unwrap_or(NO_COLOR);
    TagColors {
        bg,
        fg: text_color(bg),
        value: value_color(bg),
    }
}

/// WCAG 2.2 sRGB relative luminance of `color`: each 8-bit channel / 255, linearised as
/// c / 12.92 when c ≤ 0.04045, else ((c + 0.055) / 1.055)^2.4;
/// L = 0.2126 R + 0.7152 G + 0.0722 B.
#[must_use]
pub fn relative_luminance(color: Color) -> f64 {
    let linear = |shift: u32| {
        let c = f64::from((color.rgb() >> shift) & 0xFF) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

/// The text colour on a pill of `color`: `#000000` when its relative luminance exceeds
/// [`LUMINANCE_THRESHOLD`], otherwise `#ffffff`; the one with the higher contrast ratio
/// (architecture.md A17, Text colour on the tag colour).
#[must_use]
pub fn text_color(color: Color) -> &'static str {
    if relative_luminance(color) > LUMINANCE_THRESHOLD {
        "#000000"
    } else {
        "#ffffff"
    }
}

/// The text colour of a scoped tag's value part on the value background `#262626`: the tag
/// colour when its relative luminance is at least [`VALUE_LUMINANCE_THRESHOLD`] (contrast
/// ratio ≥ 4.5:1), otherwise [`VALUE_FALLBACK`] (architecture.md A17, Value text colour).
#[must_use]
pub fn value_color(color: Color) -> ValueColor {
    if relative_luminance(color) >= VALUE_LUMINANCE_THRESHOLD {
        ValueColor::Tag(color)
    } else {
        ValueColor::Fallback
    }
}

/// The canonical query of the filter applied to the tag list (FR-TAG-023).
#[must_use]
pub fn tag_query(list: &TagListView) -> ListQuery<'_> {
    ListQuery::of(
        ListField::Type,
        list.tag_type.map(TagType::as_str),
        list.search.as_deref(),
    )
}

/// `tags.html`: the tag list of `/projects/{p}/tags`, as the Sprint list
/// ([`super::planning::SprintsPage`]); "New tag" loads the dialog of `…/tags/new` when `can_write`
/// (FR-TAG-022…026; LA29).
#[derive(Debug, Template)]
#[template(path = "tags.html")]
pub struct TagsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The page of tags, the filter as applied and the counts of the selector.
    pub list: &'a TagListView,
    /// The page shown, its order and its size.
    pub at: ListAt,
}

impl TagsPage<'_> {
    /// The filter bar, whose links keep the order and the page size (FR-TAG-023).
    #[must_use]
    pub fn bar(&self) -> FieldBar<'_> {
        FieldBar::new(
            project_url(&self.project.name, "/tags"),
            const { &[BarField::literals(ListField::Type, TagType::LITERALS)] },
            tag_query(self.list),
            self.at,
        )
    }

    /// The selector: `Simple`, `Scoped` and `All` (FR-TAG-023).
    #[must_use]
    pub fn states(&self) -> [StateLink<FieldListUrl<'_>>; 3] {
        let bar = self.bar();
        [
            bar.link(Some(TagType::Simple.as_str()), self.list.simple),
            bar.link(Some(TagType::Scoped.as_str()), self.list.scoped),
            bar.link(None, self.list.all),
        ]
    }

    /// The list in the other order (FR-TAG-023).
    #[must_use]
    pub fn other_order(&self) -> FieldListUrl<'_> {
        self.bar().other_order()
    }

    /// Why the page has no row, as the business layer says; `None` when it has rows (FR-TAG-023).
    #[must_use]
    pub const fn empty(&self) -> Option<EmptyPlanningList> {
        self.list.empty
    }

    /// The pagination block of the list, whose links keep the filter and the order (FR-PLT-027).
    #[must_use]
    pub fn block(&self) -> PageBlock<FieldListUrl<'_>> {
        self.bar().block(&self.list.page)
    }
}

/// `fragments/tag_row.html`: one row of the tag list, which `tags.html` includes, and the response to
/// `GET /projects/{p}/tags/{id}`; edit and delete when `can_write` (FR-TAG-009, FR-TAG-010,
/// FR-TAG-011, FR-TAG-024). The confirm dialog of the deletion is in the page.
#[derive(Debug, Template)]
#[template(path = "fragments/tag_row.html")]
pub struct TagRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag.
    pub tag: &'a Tag,
}

/// `fragments/tag_matches.html`: the answer to the search of a list of tags, `GET
/// /projects/{p}/tag-search` (`q`): the ids of the tags found, whose entries `planner.js` shows
/// (FR-KBN-076, FR-VIEW-073, FR-VIEW-095, LA36).
#[derive(Debug, Template)]
#[template(path = "fragments/tag_matches.html")]
pub struct TagMatches<'a> {
    /// The tags that the search finds.
    pub tags: &'a [Tag],
}

/// `fragments/tag_dialog.html`: a dialog of the tag list, the create form of `…/tags/new` (`tag` =
/// `None`) and the edit form of `…/tags/{id}/edit`: name, value, colour, desc (FR-TAG-002,
/// FR-TAG-009, FR-TAG-026). The colour is a colour well with the "No colour" checkbox `color_none`
/// (web-api.md W7, Tag colour).
#[derive(Debug, Template)]
#[template(path = "fragments/tag_dialog.html")]
pub struct TagDialog<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag to edit; `None` for the create form.
    pub tag: Option<&'a Tag>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl TagDialog<'_> {
    /// True when the "No colour" checkbox starts checked: always on the create form, and on the
    /// edit form of a tag without a colour (web-api.md W7, Tag colour).
    #[must_use]
    pub fn color_none(&self) -> bool {
        self.tag.is_none_or(|t| t.color.is_none())
    }
}

crate::render_size!(TagsPage<'_>, TagRow<'_>, TagMatches<'_>, TagDialog<'_>);

#[cfg(test)]
mod tests {
    use planner_domain::values::Color;

    use super::{
        NO_COLOR, VALUE_FALLBACK, ValueColor, relative_luminance, tag_colors, text_color,
        value_color,
    };

    fn color(rgb: u32) -> Color {
        Color::from_rgb(rgb).expect("colour")
    }

    /// The WCAG 2.2 contrast ratio of two luminances.
    fn ratio(a: f64, b: f64) -> f64 {
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn luminance_of_pure_colours() {
        let near = |rgb: u32, expected: f64| {
            let l = relative_luminance(color(rgb));
            assert!((l - expected).abs() < 1e-9, "{rgb:06X}: {l}");
        };
        near(0x00_0000, 0.0);
        near(0xFF_FFFF, 1.0);
        near(0xFF_0000, 0.2126);
        near(0x00_FF00, 0.7152);
        near(0x00_00FF, 0.0722);
    }

    #[test]
    fn text_colour_of_pure_and_default_colours() {
        assert_eq!(text_color(color(0x00_0000)), "#ffffff");
        assert_eq!(text_color(color(0xFF_FFFF)), "#000000");
        assert_eq!(text_color(color(0xFF_0000)), "#000000"); // L 0.2126
        assert_eq!(text_color(color(0x00_FF00)), "#000000"); // L 0.7152
        assert_eq!(text_color(color(0x00_00FF)), "#ffffff"); // L 0.0722
        // #737373: L 0.171 < 0.1791, white text at 4.74:1 (architecture.md A17).
        let l = relative_luminance(NO_COLOR);
        assert!((l - 0.171).abs() < 1e-3, "{l}");
        assert_eq!(text_color(NO_COLOR), "#ffffff");
        assert!((ratio(1.0, l) - 4.74).abs() < 0.01);
    }

    #[test]
    fn threshold_boundary_between_grey_levels() {
        // Greys #757575 (L 0.1779) and #767676 (L 0.1812) straddle 0.1791.
        let below = color(0x75_7575);
        let above = color(0x76_7676);
        assert!(relative_luminance(below) < 0.1791);
        assert!(relative_luminance(above) > 0.1791);
        assert_eq!(text_color(below), "#ffffff");
        assert_eq!(text_color(above), "#000000");
    }

    #[test]
    fn the_chosen_text_colour_always_has_the_higher_ratio_and_meets_4_5() {
        // Every grey, and a sweep of every 17th value of each channel.
        let mut values: Vec<u32> = (0..=255_u32).map(|g| g * 0x01_0101).collect();
        for r in (0..=255_u32).step_by(17) {
            for g in (0..=255_u32).step_by(17) {
                for b in (0..=255_u32).step_by(17) {
                    values.push((r << 16) | (g << 8) | b);
                }
            }
        }
        for rgb in values {
            let l = relative_luminance(color(rgb));
            let (black, white) = (ratio(l, 0.0), ratio(l, 1.0));
            let chosen = if text_color(color(rgb)) == "#000000" {
                black
            } else {
                white
            };
            assert!(chosen >= black.max(white) - 1e-3, "{rgb:06X}");
            assert!(chosen >= 4.5, "{rgb:06X}: {chosen}");
        }
    }

    #[test]
    fn colourless_tags_take_the_default_colour() {
        let none = tag_colors(&None);
        assert_eq!(none.bg, NO_COLOR);
        assert_eq!(none.bg.to_string(), "#737373");
        assert_eq!(none.fg, "#ffffff");
        let yellow = tag_colors(&Some(color(0xFF_D700)));
        assert_eq!(yellow.bg.to_string(), "#FFD700");
        assert_eq!(yellow.fg, "#000000");
        assert_eq!(yellow.value, ValueColor::Tag(color(0xFF_D700)));
        assert_eq!(none.value, ValueColor::Fallback);
    }

    /// The luminance of the value background `#262626`.
    fn surface() -> f64 {
        relative_luminance(color(0x26_2626))
    }

    #[test]
    fn value_threshold_is_4_5_to_1_on_the_value_background() {
        let s = surface();
        assert!((s - 0.019_382).abs() < 1e-6, "{s}");
        assert!((4.5 * (s + 0.05) - 0.05 - super::VALUE_LUMINANCE_THRESHOLD).abs() < 1e-5);
    }

    #[test]
    fn value_colour_boundary_between_grey_levels() {
        // Greys #8B8B8B (L 0.25818, 4.44:1) and #8C8C8C (L 0.26225, 4.50:1) straddle 0.26222.
        let below = color(0x8B_8B8B);
        let above = color(0x8C_8C8C);
        assert!(relative_luminance(below) < 0.262_22);
        assert!(relative_luminance(above) >= 0.262_22);
        assert_eq!(value_color(below), ValueColor::Fallback);
        assert_eq!(value_color(above), ValueColor::Tag(above));
        assert!(ratio(relative_luminance(above), surface()) >= 4.5);
        assert!(ratio(relative_luminance(below), surface()) < 4.5);
    }

    #[test]
    fn value_colour_of_the_examples() {
        // architecture.md A17: #fc6d26 5.30:1 keeps its colour; #e24329 3.65:1 and #737373
        // 3.19:1 fall back to #e5e5e5.
        let orange = color(0xFC_6D26);
        assert_eq!(value_color(orange), ValueColor::Tag(orange));
        assert_eq!(value_color(orange).to_string(), "#FC6D26");
        assert!((ratio(relative_luminance(orange), surface()) - 5.30).abs() < 0.01);
        assert_eq!(value_color(color(0xE2_4329)), ValueColor::Fallback);
        assert_eq!(value_color(NO_COLOR), ValueColor::Fallback);
        assert_eq!(ValueColor::Fallback.to_string(), VALUE_FALLBACK);
        assert_eq!(VALUE_FALLBACK, "#e5e5e5");
        // The fallback itself: 12.0:1 on #262626.
        assert!((ratio(relative_luminance(color(0xE5_E5E5)), surface()) - 12.01).abs() < 0.01);
    }

    #[test]
    fn the_value_colour_always_meets_4_5_on_the_value_background() {
        for r in (0..=255_u32).step_by(15) {
            for g in (0..=255_u32).step_by(15) {
                for b in (0..=255_u32).step_by(15) {
                    let c = color((r << 16) | (g << 8) | b);
                    let l = match value_color(c) {
                        ValueColor::Tag(t) => relative_luminance(t),
                        ValueColor::Fallback => relative_luminance(color(0xE5_E5E5)),
                    };
                    assert!(ratio(l, surface()) >= 4.5, "{c}");
                }
            }
        }
    }
}
