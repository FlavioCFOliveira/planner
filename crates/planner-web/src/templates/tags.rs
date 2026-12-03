//! The tag management page, its row fragments, the tag row and the tag form (FR-TAG-001…015;
//! web-api.md W3, W7).
//!
//! The structs borrow the domain `Tag`s as the services return them (LA28); the tag list is
//! paged, `ResultPage<Tag, TagId>` with "Load more" (business-outputs.md `TagOptions`). Tag controls follow
//! `ProjectContext::can_write` (FR-TAG-011, LA29). The colour swatch is a Tabler status dot
//! whose `style` attribute takes `Color`'s `Display` (`#RRGGBB`, FR-TAG-015), a typed value
//! (security.md SE7, `style` attribute values).
//!
//! Every tag occurrence renders through the `tag` macro of `macros.html` as a GitLab-style
//! scoped-label pill (architecture.md A17, Tag pills); [`tag_colors`] gives it the pill colour
//! (the tag colour, or [`NO_COLOR`]) and the text colour on it ([`text_color`]), without
//! allocating.

use askama::Template;
use planner_business_contracts::dto::{CallerContext, ProjectContext, ResultPage};
use planner_domain::entities::Tag;
use planner_domain::ids::TagId;
use planner_domain::values::Color;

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

/// The colours of a tag pill: `bg` the tag colour (or [`NO_COLOR`]), the pill's background
/// and border; `fg` the text colour on it, `#000000` or `#ffffff`. Both are typed `#RRGGBB`
/// values of the `style` attribute (security.md SE7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagColors {
    /// The tag colour, or [`NO_COLOR`] for a tag without one.
    pub bg: Color,
    /// The text colour on `bg` ([`text_color`]).
    pub fg: &'static str,
}

/// The pill colours of a tag whose colour is `color` (architecture.md A17).
/// Takes `&Option` because askama passes a field argument by reference (`&(t.color)`).
#[must_use]
pub fn tag_colors(color: &Option<Color>) -> TagColors {
    let bg = color.unwrap_or(NO_COLOR);
    TagColors {
        bg,
        fg: text_color(bg),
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

/// `tags.html`: the tags of `/projects/{p}/tags` (name, value, the tag pill as its label,
/// swatch, desc); "New tag" loading `…/tags/new` when `can_write` (FR-TAG-001…011).
#[derive(Debug, Template)]
#[template(path = "tags.html")]
pub struct TagsPage<'a> {
    /// The session caller (layout).
    pub caller: &'a CallerContext,
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The first page of the project's tags.
    pub page: &'a ResultPage<Tag, TagId>,
}

/// The number of columns of the tag table: five, and the controls column with `can_write`;
/// the `colspan` of the pager row.
#[must_use]
pub const fn columns(project: &ProjectContext) -> u8 {
    if project.can_write { 6 } else { 5 }
}

/// `fragments/tag_rows.html`: the rows of a following page of tags, with the pager row
/// (web-api.md W7 Pages); `tags.html` includes it for the first page.
#[derive(Debug, Template)]
#[template(path = "fragments/tag_rows.html")]
pub struct TagRows<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// A page of tags.
    pub page: &'a ResultPage<Tag, TagId>,
}

/// `fragments/tag_row.html`: one tag, the response to `POST /projects/{p}/tags`,
/// `PATCH /projects/{p}/tags/{id}` and `GET /projects/{p}/tags/{id}`; edit and delete when
/// `can_write` (FR-TAG-009, FR-TAG-010, FR-TAG-011). The delete form is an `hx-delete` form,
/// covered by the `X-CSRF-Token` header alone (security.md CSRF step 2), so it takes no token.
#[derive(Debug, Template)]
#[template(path = "fragments/tag_row.html")]
pub struct TagRow<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag.
    pub tag: &'a Tag,
}

/// `fragments/tag_form.html`: the create form of `…/tags/new` (`tag` = `None`) and the edit
/// form of `…/tags/{id}/edit`, which takes the place of the tag's row: name, value, colour,
/// desc (FR-TAG-002, FR-TAG-009). The colour is a colour well with the "No colour" checkbox
/// `color_none` (web-api.md W7, Tag colour).
#[derive(Debug, Template)]
#[template(path = "fragments/tag_form.html")]
pub struct TagForm<'a> {
    /// The project and the caller's rights on it.
    pub project: &'a ProjectContext,
    /// The tag to edit; `None` for the create form.
    pub tag: Option<&'a Tag>,
    /// The session's synchronizer token.
    pub csrf_token: &'a str,
}

impl TagForm<'_> {
    /// True when the "No colour" checkbox starts checked: always on the create form, and on the
    /// edit form of a tag without a colour (web-api.md W7, Tag colour).
    #[must_use]
    pub fn color_none(&self) -> bool {
        self.tag.is_none_or(|t| t.color.is_none())
    }
}

crate::render_size!(TagsPage<'_>, TagRows<'_>, TagRow<'_>, TagForm<'_>);

#[cfg(test)]
mod tests {
    use planner_domain::values::Color;

    use super::{NO_COLOR, relative_luminance, tag_colors, text_color};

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
    }
}
