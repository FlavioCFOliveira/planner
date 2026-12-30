//! What an accepted read shows: the records, their order, their total, and the value of each field
//! that both applications show.
//!
//! [`Shown::on_website`] reads the page as rendered and [`Shown::on_web_api`] the JSON body, and
//! both write the same text. Only the format is made equal: an instant to the second, an entity as
//! its character, `closeddt` as the state it stands for, a code as its label. No value is worked
//! out here. A field that a page no longer has where it is read is `None`, which differs from the
//! WEB API, so a change of the markup fails the test.

use std::fmt::Write as _;

use planner_web::templates::gantt::{LABEL_WIDTH, PX_PER_DAY};
use serde_json::Value;

use super::cases::Shown;

/// A field and its value; `None` when it has none.
type Field = (&'static str, Option<String>);

/// A record shown: its id, or its name where the page has no id, and its other fields.
struct Record {
    id: String,
    fields: Vec<Field>,
}

/// The records in one line, by id, then each with its fields.
fn told(records: &[Record], total: Option<&str>) -> String {
    let ids: Vec<&str> = records.iter().map(|record| record.id.as_str()).collect();
    let mut text = format!("{ids:?}");
    if let Some(total) = total {
        let _ = write!(text, " of {total}");
    }
    for record in records {
        let _ = write!(text, "\n             {}", line(&record.id, &record.fields));
    }
    text
}

/// `name` and its fields in one line.
fn line(name: &str, fields: &[Field]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(field, value)| match value {
            Some(value) => format!("{field}={value:?}"),
            None => format!("{field}=none"),
        })
        .collect();
    format!("{name}: {}", fields.join(", "))
}

// ---------------------------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------------------------

/// What stands between the first `before` and the next `after`.
fn between<'h>(html: &'h str, before: &str, after: &str) -> Option<&'h str> {
    let (_, rest) = html.split_once(before)?;
    rest.split_once(after).map(|(found, _)| found)
}

/// The pieces of `html` that start after each `mark`, each up to the next `end`.
fn pieces<'h>(html: &'h str, mark: &'h str, end: &'h str) -> impl Iterator<Item = &'h str> {
    html.split(mark)
        .skip(1)
        .map(move |piece| piece.split(end).next().unwrap_or(piece))
}

/// The digits that start `html`, when a `"` follows them.
fn number(html: &str) -> Option<String> {
    let (value, _) = html.split_once('"')?;
    let is_number = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| value.to_owned())
}

/// The numbers after each `before`.
fn numbers(html: &str, before: &str) -> Vec<String> {
    html.split(before).skip(1).filter_map(number).collect()
}

/// The first of [`numbers`].
fn first_number(html: &str, before: &str) -> Option<String> {
    numbers(html, before).into_iter().next()
}

/// The character of an entity.
fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        _ => char::from_u32(name.strip_prefix('#')?.parse().ok()?),
    }
}

/// The text of `html`, without its tags and with its entities as characters.
fn text(html: &str) -> String {
    let mut parts = html.split('<');
    let mut escaped = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if let Some((_, after)) = part.split_once('>') {
            escaped.push_str(after);
        }
    }
    let mut found = String::new();
    let mut rest = escaped.as_str();
    while let Some((before, after)) = rest.split_once('&') {
        found.push_str(before);
        let read = after
            .split_once(';')
            .and_then(|(name, after)| Some((entity(name)?, after)));
        let (character, after) = read.unwrap_or(('&', after));
        found.push(character);
        rest = after;
    }
    found + rest
}

/// `text` when it has any.
fn some(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// The text between `before` and `after`, when there is any.
fn text_between(html: &str, before: &str, after: &str) -> Option<String> {
    some(text(between(html, before, after)?))
}

/// The user that the macro `user` shows first in `html`.
fn user_in(html: &str) -> Option<String> {
    text_between(html, "<span class=\"user\">", "</span>")
}

/// The first `YYYY-MM-DD` in `html`.
fn date_in(html: &str) -> Option<String> {
    let is_date = |found: &[u8]| {
        found.iter().enumerate().all(|(at, byte)| match at {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    };
    let at = html.as_bytes().windows(10).position(is_date)?;
    html.get(at..at + 10).map(str::to_owned)
}

/// The first `YYYY-MM-DD HH:MM:SS UTC` in `html`, without the zone.
fn instant_in(html: &str) -> Option<String> {
    let end = html.find(" UTC")?;
    html.get(end.checked_sub(19)?..end).map(str::to_owned)
}

/// The cells of each row of the tables of `html`.
fn rows(html: &str) -> Vec<Vec<&str>> {
    pieces(html, "<tr>", "</tr>")
        .map(|row| {
            pieces(row, "<td", "</td>")
                .filter_map(|cell| cell.split_once('>'))
                .map(|(_, content)| content)
                .collect::<Vec<_>>()
        })
        .filter(|cells| !cells.is_empty())
        .collect()
}

/// The tags after each `mark`, which their id follows: `<id> <written form>`.
fn tags_in(html: &str, mark: &str, end: &str) -> Option<String> {
    let tags: Vec<String> = pieces(html, mark, end)
        .map(|tag| {
            let id = number(tag).unwrap_or_default();
            let (_, name) = tag.split_once('>').unwrap_or_default();
            format!("{id} {}", text(name))
        })
        .collect();
    some(tags.join(", "))
}

/// Every total that a list states: its pagination block (FR-PLT-029), the link of the state
/// shown where there is a state selector and, on the Work Item list, the bar of the bulk edit. One number when they agree.
fn total(html: &str) -> String {
    let mut found: Vec<String> = Vec::new();
    let mut add = |stated: Option<&str>| {
        if let Some(stated) = stated
            && !found.iter().any(|other| other == stated)
        {
            found.push(stated.to_owned());
        }
    };
    add(between(
        html,
        "<p class=\"m-0 me-auto text-secondary\">",
        " record",
    ));
    if let Some(states) = between(html, "data-wi-states>", "</nav>") {
        let shown = between(states, "aria-current=\"page\"", "</a>");
        add(Some(
            shown
                .and_then(|link| between(link, "<span class=\"badge\">", "<"))
                .unwrap_or("(no state shown)"),
        ));
    }
    if let Some(bar) = between(html, "<div class=\"wi-bulk-bar\">", "</div>") {
        add(between(bar, "role=\"status\">", " total"));
    }
    if found.is_empty() {
        // The comments section without comments has no block (FR-PLT-031).
        return "0".to_owned();
    }
    found.join(" and ")
}

/// A row of the Work Item list.
fn work_item_row(row: &str) -> Record {
    let title = between(row, "data-card-title>", "</h").unwrap_or_default();
    let state = if row.contains("<span class=\"badge bg-secondary-lt\">Closed</span>") {
        Some("closed")
    } else if row.contains("<span class=\"visually-hidden\">Open</span>") {
        Some("open")
    } else {
        None
    };
    Record {
        id: number(row).unwrap_or_default(),
        fields: vec![
            (
                "id",
                text_between(row, "<span class=\"wi-row-item\">#", "</span>"),
            ),
            (
                "title",
                between(title, "<a ", "</a>")
                    .and_then(|link| link.split_once('>'))
                    .map(|(_, title)| text(title)),
            ),
            (
                "kind",
                text_between(title, "<span class=\"visually-hidden\">", "</span>"),
            ),
            ("state", state.map(str::to_owned)),
            ("sprint", first_number(row, "/sprints/")),
            (
                "planend",
                row.split_once("Planned end ")
                    .and_then(|(_, rest)| date_in(rest)),
            ),
            ("assignee", user_in(row)),
        ],
    }
}

/// A card of a board.
fn card(card: &str) -> Record {
    let title = between(card, "data-card-title>", "</h3>").unwrap_or_default();
    let (_, meta) = card.split_once("board-card-meta\">").unwrap_or_default();
    Record {
        id: number(card).unwrap_or_default(),
        fields: vec![
            ("id", text_between(meta, "</span>#", "</span>")),
            ("title", some(text(title))),
            (
                "kind",
                text_between(meta, "<span class=\"visually-hidden\">", "</span>"),
            ),
            ("tags", tags_in(card, "data-card-tag=\"", "</a>")),
            ("sprint", first_number(meta, "/sprints/")),
            ("release", first_number(meta, "/releases/")),
            (
                "planend",
                meta.split_once("Planned end")
                    .and_then(|(_, rest)| date_in(rest)),
            ),
            ("assignee", user_in(meta)),
        ],
    }
}

/// The cards of `html`.
fn cards(html: &str) -> Vec<Record> {
    pieces(html, "board-card\" data-wiid=\"", "</li>")
        .map(card)
        .collect()
}

/// The board page.
fn board(html: &str) -> String {
    let mut summary = Vec::new();
    let mut details = vec![line(
        "board",
        &[(
            "name",
            text_between(html, "<h1 class=\"visually-hidden\">", "</h1>"),
        )],
    )];
    for column in pieces(html, "<section class=\"board-column", "</section>") {
        let id = first_number(column, "data-column-id=\"").unwrap_or_default();
        let count = first_number(column, "data-count=\"").unwrap_or_default();
        let stated = between(column, "<span data-count-value>", "</span>").unwrap_or_default();
        let (value, limit) = stated.split_once('/').unzip();
        let exceeded = between(column, "data-wip-exceeded", ">").map(|rest| rest != " hidden");
        let cards = cards(column);
        let ids: Vec<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        summary.push(format!("{id}: {ids:?} of {count}"));
        details.push(line(
            &format!("column {id}"),
            &[
                (
                    "title",
                    between(column, "<h2 class=\"board-column-title\"", "</h2>")
                        .and_then(|title| title.split_once('>'))
                        .map(|(_, title)| text(title).to_lowercase()),
                ),
                ("tag", first_number(column, "data-tag-id=\"")),
                ("total", Some(value.unwrap_or(stated).to_owned())),
                ("wip_limit", limit.map(str::to_owned)),
                (
                    "wip_exceeded",
                    exceeded.map(|exceeded| exceeded.to_string()),
                ),
            ],
        ));
        details.extend(cards.iter().map(|card| line(&card.id, &card.fields)));
    }
    with_details(&summary.join("; "), &details)
}

/// `summary`, then one line for each of `details`.
fn with_details(summary: &str, details: &[String]) -> String {
    let mut text = summary.to_owned();
    for detail in details {
        let _ = write!(text, "\n             {detail}");
    }
    text
}

/// The page of a Work Item, whose fields a writer has as selects and a viewer as text.
fn work_item(html: &str) -> String {
    let field = |name: &str| {
        between(
            html,
            &format!("id=\"wi-panel-{name}\""),
            "<div class=\"wi-panel-field\"",
        )
        .unwrap_or_default()
    };
    // The value saved of a select, else the id in the link.
    let chosen = |name: &str, path: &str| {
        let field = field(name);
        if field.contains("data-saved=\"") {
            first_number(field, "data-saved=\"")
        } else {
            first_number(field, path)
        }
    };
    let assignee = field("assignee");
    let assignee = if assignee.contains("data-saved=\"") {
        first_number(assignee, "data-saved=\"")
            .and_then(|_| text_between(assignee, "\" selected>", "</option>"))
    } else {
        user_in(assignee)
    };
    let info = between(html, "<div class=\"wi-page-info\">", "</div>").unwrap_or_default();
    let links = |from: &str, to: &str| {
        let (_, links) = html.split_once(from).unwrap_or_default();
        let links = links.split(to).next().unwrap_or(links);
        some(numbers(links, "<li class=\"wi-row\" data-wiid=\"").join(", "))
    };
    let title = text_between(html, "<h1 id=\"wi-page-title\">", "</h1>");
    let fields = [
        ("id", text_between(info, "<span>#", "</span>")),
        (
            "kind",
            text_between(info, "aria-hidden=\"true\"></span>", "</span>"),
        ),
        (
            "state",
            between(info, "<span class=\"badge", "</span>")
                .and_then(|badge| badge.split_once('>'))
                .map(|(_, state)| state.to_lowercase()),
        ),
        (
            "desc",
            text_between(html, "<div class=\"desc\" data-stored=\"desc\">", "</div>"),
        ),
        ("parent", first_number(field("parent"), "/workitems/")),
        ("planstart", date_in(field("planstart"))),
        ("planend", date_in(field("planend"))),
        ("starteddt", instant_in(field("starteddt"))),
        (
            "closeddt",
            between(
                html,
                "<div class=\"wi-panel-label\">Closed</div>",
                "<div class=\"wi-panel-field\"",
            )
            .and_then(instant_in),
        ),
        ("sprint", chosen("sprint", "/sprints/")),
        ("release", chosen("release", "/releases/")),
        ("assignee", assignee),
        (
            "tags",
            // The tags shown, without the list of those of the project that a writer has.
            between(html, "id=\"wi-panel-tags-shown\"", "</div>")
                .and_then(|shown| tags_in(shown, "data-panel-tag=\"", "</div>")),
        ),
        (
            "blocked_by",
            links("id=\"links-blocked_by\"", "id=\"links-blocks\""),
        ),
        ("blocks", links("id=\"links-blocks\"", "</section>")),
    ];
    with_details(&title.unwrap_or_default(), &[line("fields", &fields)])
}

/// The rows of the list of Sprints, Releases, tags, members, boards or projects (FR-SPR-045,
/// FR-REL-033, FR-TAG-024, FR-ACC-030, FR-KBN-087, FR-PRJ-034).
fn planning_rows(html: &str) -> impl Iterator<Item = &str> {
    pieces(html, "<li class=\"wi-row\" data-plan-row ", "</li>")
}

/// The name of the row `row` of a planning list.
fn planning_name(row: &str) -> Option<String> {
    let title = between(row, "data-card-title>", "</h2>")?;
    let (_, name) = between(title, "<a ", "</a>")?.split_once('>')?;
    some(text(name))
}

/// The parts of the second line of the row `row` of a planning list, before its text: `#id`, then the
/// dates.
fn planning_parts(row: &str) -> Vec<String> {
    let line = between(row, "<div class=\"wi-row-info\">", "</div>").unwrap_or_default();
    pieces(
        line,
        "<span class=\"wi-row-item\">",
        "<span class=\"plan-row-text\">",
    )
    .map(|part| text(part).trim().to_owned())
    .collect()
}

/// The goal or the description that the row `row` of a planning list shows.
fn planning_text(row: &str) -> Option<String> {
    text_between(row, "<span class=\"plan-row-text\">", "</span>")
}

/// The id that the second line of the row `row` states, `#<id>`.
fn planning_id(row: &str) -> String {
    text_between(row, "<span class=\"wi-row-item\">#", "</span>").unwrap_or_default()
}

/// The text of the badge at the right of the row `row` of a planning list.
fn planning_badge(row: &str) -> Option<String> {
    let (_, side) = row.split_once("<div class=\"wi-row-meta\">")?;
    let (_, badge) = between(side, "<span class=\"badge ", "</span>")?.split_once('>')?;
    some(text(badge))
}

/// The text that the row `row` of a tag or of a member shows whole: the description, the e-mail
/// address.
fn planning_whole(row: &str) -> Option<String> {
    text_between(row, "<span class=\"plan-row-whole\">", "</span>")
}

/// A row of the list of tags: the pill, `#id`, the description, the colour in text after its swatch.
/// The pill of a scoped tag has its name and its value apart.
fn listed_tag(row: &str) -> Record {
    let pill = between(row, "data-card-title>", "</h2>").unwrap_or_default();
    let part = |class: &str| {
        let (_, part) =
            between(pill, &format!("<span class=\"{class}\""), "</span>")?.split_once('>')?;
        some(text(part))
    };
    let label = some(text(pill));
    let color = between(row, "<div class=\"wi-row-meta\">", "<div class=\"btn-list")
        .and_then(|side| side.split_once("<span class=\"badge badge-dot\""))
        .and_then(|(_, after)| text_between(after, "</span>", "</span>"));
    Record {
        id: planning_id(row),
        fields: vec![
            ("name", part("planner-tag-name").or_else(|| label.clone())),
            ("value", part("planner-tag-value")),
            ("label", label),
            ("color", color),
            ("desc", planning_whole(row)),
        ],
    }
}

/// A row of the list of members: the name to display, `#id`, the e-mail address, the role.
fn listed_member(row: &str) -> Record {
    Record {
        id: planning_id(row),
        fields: vec![
            ("user", user_in(row)),
            ("email", planning_whole(row)),
            ("role", planning_badge(row)),
        ],
    }
}

/// A row of the list of Sprints: the name, `#id`, `<startdt> to <enddt>`, the goal, the state.
fn listed_sprint(row: &str) -> Record {
    let parts = planning_parts(row);
    let dates = parts.get(1).and_then(|dates| dates.split_once(" to "));
    Record {
        id: first_number(row, "/sprints/").unwrap_or_default(),
        fields: vec![
            ("name", planning_name(row)),
            ("state", planning_badge(row)),
            ("startdt", dates.map(|(start, _)| start.to_owned())),
            ("enddt", dates.map(|(_, end)| end.to_owned())),
            ("goal", planning_text(row)),
        ],
    }
}

/// A row of the list of Releases: the name, `#id`, `Planned <plandt>`, `Released <releaseddt>`, the
/// description.
fn listed_release(row: &str) -> Record {
    let parts = planning_parts(row);
    let date = |word: &str| {
        let mut dates = parts.iter().filter_map(|part| part.strip_prefix(word));
        dates.next().map(str::to_owned)
    };
    Record {
        id: first_number(row, "/releases/").unwrap_or_default(),
        fields: vec![
            ("name", planning_name(row)),
            ("desc", planning_text(row)),
            ("plandt", date("Planned ")),
            ("releaseddt", date("Released ")),
        ],
    }
}

/// The row of a Sprint on its item page: name, state, start, end, goal, actions.
fn sprint_row(cells: &[&str]) -> Record {
    let cell = |at: usize| cells.get(at).map(|cell| text(cell)).and_then(some);
    Record {
        id: cells
            .first()
            .and_then(|name| first_number(name, "/sprints/"))
            .unwrap_or_default(),
        fields: vec![
            ("name", cell(0)),
            ("state", cell(1)),
            ("startdt", cell(2)),
            ("enddt", cell(3)),
            ("goal", cell(4)),
        ],
    }
}

/// The row of a Release on its item page: name, description, planned, released, actions.
fn release_row(cells: &[&str]) -> Record {
    let cell = |at: usize| cells.get(at).map(|cell| text(cell)).and_then(some);
    Record {
        id: cells
            .first()
            .and_then(|name| first_number(name, "/releases/"))
            .unwrap_or_default(),
        fields: vec![
            ("name", cell(0)),
            ("desc", cell(1)),
            ("plandt", cell(2)),
            ("releaseddt", cell(3).filter(|date| date != "unreleased")),
        ],
    }
}

/// The comments of `html`: those of a section, or the one of a fragment.
fn comments(html: &str) -> Vec<Record> {
    pieces(html, "id=\"comment-", "</li>")
        .filter_map(|comment| {
            Some(Record {
                id: number(comment)?,
                fields: vec![
                    (
                        "kind",
                        text_between(comment, "<span class=\"badge bg-blue-lt\">", "</span>"),
                    ),
                    ("author", user_in(comment)),
                    ("createddt", instant_in(comment)),
                    (
                        "editeddt",
                        comment
                            .split_once("(edited ")
                            .and_then(|(_, rest)| instant_in(rest)),
                    ),
                    (
                        "text",
                        text_between(
                            comment,
                            "<div class=\"comment-text\" data-stored=\"text\">",
                            "</div>",
                        ),
                    ),
                ],
            })
        })
        .collect()
}

/// A row of the list of boards: the name, `#id`.
fn listed_board(row: &str) -> Record {
    Record {
        id: planning_id(row),
        fields: vec![("name", planning_name(row))],
    }
}

/// A row of the list of projects: the name, the role of the user.
fn listed_project(row: &str) -> Record {
    Record {
        id: planning_name(row).unwrap_or_default(),
        fields: vec![("role", planning_badge(row))],
    }
}

/// The rows of an audit log (FR-AUD-026), each up to the next one: the changes of an entry are a
/// list inside it.
fn audit_rows(html: &str) -> impl Iterator<Item = &str> {
    pieces(html, "<li class=\"wi-row\" data-plan-row ", "</section>")
}

/// A row of the audit log: the description, the date-time, the user, the device and the changes.
fn audit_row(row: &str) -> Record {
    let changes: Vec<String> = pieces(row, "<li>", "</li>")
        // The arrow of a change, in a word for a screen reader.
        .map(|change| change.replace(" <span class=\"visually-hidden\">to</span>", ""))
        .map(|change| one_line(&text(&change)))
        .collect();
    Record {
        id: instant_in(row).unwrap_or_default(),
        fields: vec![
            ("user", user_in(row)),
            (
                "device",
                text_between(row, "<span class=\"wi-row-item\">Device ", "</span>"),
            ),
            (
                "what",
                between(row, "data-card-title>", "</h2>")
                    .and_then(|title| some(text(title).trim().to_owned())),
            ),
            ("changes", some(changes.join("; "))),
        ],
    }
}

/// `text` with one space where it has any: that the parts of a change are apart is compared, not how
/// far; the dot of a colour has a space on each side.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The attribute `name` of the tag `tag`.
fn attribute<'h>(tag: &'h str, name: &str) -> &'h str {
    between(tag, &format!(" {name}=\""), "\"").unwrap_or_default()
}

/// The marks of the chart with the class `class`, each with what follows it.
fn drawn<'h>(chart: &'h str, class: &str) -> Vec<&'h str> {
    chart
        .split("class=\"")
        .filter_map(|mark| mark.strip_prefix(class)?.strip_prefix('"'))
        .collect()
}

/// The day at `pixels` + `offset` from the left; the pixels themselves when no day starts there.
fn day(pixels: &str, offset: i64) -> String {
    let (left, scale) = (i64::from(LABEL_WIDTH), i64::from(PX_PER_DAY));
    match pixels.parse::<i64>() {
        Ok(x) if (x + offset - left) % scale == 0 => ((x + offset - left) / scale).to_string(),
        _ => format!("{pixels:?} px"),
    }
}

/// The days that the bar `bar` covers, and whether it is marked as inverted in `chart`.
fn span(bar: &str, chart: &str) -> String {
    let place = |mark: &str| ["x", "y", "width"].map(|name| attribute(mark, name).to_owned());
    let inverted = drawn(chart, "g-inverted")
        .into_iter()
        .any(|mark| place(mark) == place(bar));
    let [x, _, width] = place(bar);
    let end = x.parse::<i64>().unwrap_or(-1) + width.parse::<i64>().unwrap_or(-1);
    // The last day is that before the end.
    let last = day(&end.to_string(), -i64::from(PX_PER_DAY));
    let inverted = if inverted { " inverted" } else { "" };
    format!("{} to {last}{inverted}", day(&x, 0))
}

/// The Gantt chart, whose positions are read back as the days they stand for.
fn gantt(html: &str) -> String {
    let middle = -i64::from(PX_PER_DAY / 2);
    let Some((_, chart)) = html.split_once("<div class=\"gantt\">") else {
        return with_details("[]", &[line("axis", &[("days", None)])]);
    };
    let (head, body) = chart.split_once("<svg x=\"0\"").unwrap_or((chart, ""));
    let labels: Vec<String> = drawn(head, "g-label")
        .into_iter()
        .map(|label| {
            let date = between(label, ">", "<").unwrap_or_default();
            format!("{} {date}", day(attribute(label, "x"), -2))
        })
        .collect();
    let mut details = vec![line(
        "axis",
        &[
            (
                "days",
                between(chart, "<svg width=\"", "\"").map(|width| day(width, 0)),
            ),
            ("months", some(labels.join(", "))),
        ],
    )];
    for sprint in drawn(head, "g-sprint") {
        details.push(line(
            "sprint",
            &[
                ("name", text_between(sprint, "<title>", "</title>")),
                ("span", Some(span(sprint, head))),
            ],
        ));
    }
    let mut ids = Vec::new();
    for row in body.split("<svg x=\"0\"").filter(|row| !row.is_empty()) {
        let label = text_between(row, "y=\"16\">", "</text>").unwrap_or_default();
        let (id, title) = label.split_once(' ').unwrap_or((&label, ""));
        let id = id.trim_start_matches('#').to_owned();
        let bar = |class| drawn(row, class).first().map(|bar| span(bar, row));
        let history = drawn(row, "g-bar-history").first().map(|bar| {
            let open = drawn(row, "g-open")
                .iter()
                .any(|mark| attribute(mark, "x") == attribute(bar, "x"));
            format!("{}{}", span(bar, row), if open { " open" } else { "" })
        });
        let marker = |class, name, offset| {
            let marks = drawn(row, class);
            marks.first().map(|mark| day(attribute(mark, name), offset))
        };
        details.push(line(
            &id,
            &[
                ("title", Some(title.to_owned())),
                ("plan", bar("g-bar-plan")),
                ("plan_marker", marker("g-marker-plan", "cx", middle)),
                ("history", history),
                ("close_marker", marker("g-marker-close", "x", middle + 4)),
            ],
        ));
        ids.push(id);
    }
    for (class, what) in [
        ("g-release-planned", " planned"),
        ("g-release-released", " released"),
    ] {
        for release in drawn(chart, class) {
            let title = text_between(release, "<title>", "</title>").unwrap_or_default();
            let on = day(attribute(release, "x1"), middle);
            details.push(line(
                "release",
                &[
                    ("name", title.strip_suffix(what).map(str::to_owned)),
                    (what.trim_start(), Some(on)),
                ],
            ));
        }
    }
    with_details(&format!("{ids:?}"), &details)
}

impl Shown {
    /// What the page `html` shows.
    pub fn on_website(self, html: &str) -> String {
        let list = |records: Vec<Record>| told(&records, Some(&total(html)));
        let of_rows = |record: fn(&[&str]) -> Record| -> Vec<Record> {
            rows(html).iter().map(|cells| record(cells)).collect()
        };
        match self {
            Self::WorkItems => list(
                pieces(html, "<li class=\"wi-row\" data-wiid=\"", "</li>")
                    .map(work_item_row)
                    .collect(),
            ),
            Self::WorkItem => work_item(html),
            Self::Tags => list(planning_rows(html).map(listed_tag).collect()),
            Self::Tag => told(
                &planning_rows(html).map(listed_tag).collect::<Vec<_>>(),
                None,
            ),
            Self::Sprints => list(planning_rows(html).map(listed_sprint).collect()),
            Self::Sprint => told(&of_rows(sprint_row), None),
            Self::Releases => list(planning_rows(html).map(listed_release).collect()),
            Self::Release => told(&of_rows(release_row), None),
            Self::Boards => list(planning_rows(html).map(listed_board).collect()),
            Self::Members => list(planning_rows(html).map(listed_member).collect()),
            Self::Comments => list(comments(html)),
            Self::Comment => told(&comments(html), None),
            Self::Audit => list(audit_rows(html).map(audit_row).collect()),
            Self::Projects => list(planning_rows(html).map(listed_project).collect()),
            Self::Project => {
                // The goal of the current Sprint, before the description, is such a text too.
                let (_, block) = html.split_once("project-desc\">").unwrap_or_default();
                let desc = text_between(block, "<div class=\"desc\">", "</div>");
                let name = text_between(html, "<h1 class=\"visually-hidden\">", "</h1>");
                // The two projects have different names.
                let name = name.map(|name| (name == "p").to_string());
                with_details(
                    &desc.unwrap_or_default(),
                    &[line("project", &[("own name", name)])],
                )
            }
            Self::Users => {
                let users: Vec<Record> = pieces(html, "name=\"user\" value=\"", "</label>")
                    .map(|user| Record {
                        id: number(user).unwrap_or_default(),
                        fields: vec![("display", user_in(user))],
                    })
                    .collect();
                let more = html.contains("More users match").to_string();
                with_details(
                    &told(&users, None),
                    &[line("list", &[("more", Some(more))])],
                )
            }
            Self::User => user_in(html).unwrap_or_default(),
            Self::Photo => unreachable!("its bytes are compared"),
            Self::Gantt => gantt(html),
            Self::Cards => told(&cards(html), None),
            Self::Board => board(html),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------------------------

/// `json` as text without quotes.
pub fn plain(json: &Value) -> String {
    json.as_str()
        .map_or_else(|| json.to_string(), str::to_owned)
}

/// The value of a member; `None` for `null`.
fn value(json: &Value) -> Option<String> {
    (!json.is_null()).then(|| plain(json))
}

/// The items of a list.
fn items(json: &Value) -> &[Value] {
    json.as_array().expect("a list")
}

/// An instant to the second, as the WEBSITE shows it (FR-PLT-008).
fn instant(json: &Value) -> Option<String> {
    let instant = json.as_str()?;
    Some(instant.get(..19)?.replace('T', " "))
}

/// A user by the name to display, or by the id without one (FR-IDN-030).
fn user(json: &Value) -> Option<String> {
    if json.is_null() {
        return None;
    }
    Some(value(&json["display"]).unwrap_or_else(|| format!("User #{}", json["id"])))
}

/// The written form of a tag (BR-TAG-002).
fn label(tag: &Value) -> String {
    match value(&tag["value"]) {
        Some(value) => format!("{}::{value}", plain(&tag["name"])),
        None => plain(&tag["name"]),
    }
}

/// The tags of a Work Item.
fn tags(json: &Value) -> Option<String> {
    let tags: Vec<String> = items(json)
        .iter()
        .map(|tag| format!("{} {}", tag["id"], label(tag)))
        .collect();
    some(tags.join(", "))
}

/// The state that the WEB API gives as `closeddt`.
fn state(item: &Value) -> String {
    let state = if item["closeddt"].is_null() {
        "open"
    } else {
        "closed"
    };
    state.to_owned()
}

/// The members `names` of `json`, under the same names.
fn members<const N: usize>(json: &Value, names: [&'static str; N]) -> Vec<Field> {
    names.map(|name| (name, value(&json[name]))).to_vec()
}

/// A record with the members `names`.
fn record<const N: usize>(json: &Value, names: [&'static str; N]) -> Record {
    Record {
        id: plain(&json["id"]),
        fields: members(json, names),
    }
}

/// As [`card`], of the WEB API.
fn card_of(json: &Value) -> Record {
    let mut fields = members(json, ["id", "title", "kind"]);
    fields.push(("tags", tags(&json["tags"])));
    fields.extend(members(json, ["sprint", "release", "planend"]));
    fields.push(("assignee", user(&json["assignee"])));
    Record {
        id: plain(&json["id"]),
        fields,
    }
}

/// As [`board`], of the WEB API.
fn board_of(json: &Value) -> String {
    let mut summary = Vec::new();
    let mut details = vec![line("board", &members(json, ["name"]))];
    for column in items(&json["columns"]) {
        let id = &column["id"];
        let cards: Vec<Record> = items(&column["cards"]["items"])
            .iter()
            .map(card_of)
            .collect();
        let ids: Vec<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        summary.push(format!("{id}: {ids:?} of {}", column["count"]));
        // The title is the value of the tag, or its name, or the kind (FR-KBN-065).
        let tag = &column["tag"];
        let title = value(&tag["value"])
            .or_else(|| value(&tag["name"]))
            .unwrap_or_else(|| plain(&column["kind"]));
        details.push(line(
            &format!("column {id}"),
            &[
                ("title", Some(title.to_lowercase())),
                ("tag", value(&tag["id"])),
                ("total", value(&column["cards"]["total"])),
                ("wip_limit", value(&column["wip_limit"])),
                ("wip_exceeded", value(&column["wip_exceeded"])),
            ],
        ));
        details.extend(cards.iter().map(|card| line(&card.id, &card.fields)));
    }
    with_details(&summary.join("; "), &details)
}

/// As [`work_item`], of the WEB API.
fn work_item_of(json: &Value) -> String {
    let ids = |name: &str| {
        let ids: Vec<String> = items(&json[name]).iter().map(plain).collect();
        some(ids.join(", "))
    };
    let mut fields = members(json, ["id", "kind"]);
    fields.push(("state", Some(state(json))));
    fields.extend(members(json, ["desc", "parent", "planstart", "planend"]));
    fields.push(("starteddt", instant(&json["starteddt"])));
    fields.push(("closeddt", instant(&json["closeddt"])));
    fields.extend(members(json, ["sprint", "release"]));
    fields.push(("assignee", user(&json["assignee"])));
    fields.push(("tags", tags(&json["tags"])));
    fields.push(("blocked_by", ids("blocked_by")));
    fields.push(("blocks", ids("blocks")));
    with_details(&plain(&json["title"]), &[line("fields", &fields)])
}

/// As [`listed_tag`], of the WEB API.
fn tag_of(json: &Value) -> Record {
    let mut tag = record(json, ["name", "value"]);
    tag.fields.push(("label", Some(label(json))));
    tag.fields.extend(members(json, ["color", "desc"]));
    tag
}

/// As [`sprint_row`], of the WEB API.
fn sprint_of(json: &Value) -> Record {
    record(json, ["name", "state", "startdt", "enddt", "goal"])
}

/// As [`release_row`], of the WEB API.
fn release_of(json: &Value) -> Record {
    record(json, ["name", "desc", "plandt", "releaseddt"])
}

/// As [`listed_member`], of the WEB API.
fn member_of(json: &Value) -> Record {
    let mut fields = vec![("user", user(&json["user"]))];
    fields.extend(members(json, ["email", "role"]));
    Record {
        id: plain(&json["user"]["id"]),
        fields,
    }
}

/// As [`comments`], of one comment of the WEB API.
fn comment_of(json: &Value) -> Record {
    Record {
        id: plain(&json["id"]),
        fields: vec![
            ("kind", value(&json["kind"])),
            ("author", user(&json["author"])),
            ("createddt", instant(&json["createddt"])),
            ("editeddt", instant(&json["editeddt"])),
            ("text", value(&json["text"])),
        ],
    }
}

/// A value of an audit entry as the WEBSITE writes it: a number is an id.
fn audit_value(json: &Value) -> String {
    match json {
        Value::Null => "none".to_owned(),
        Value::Number(id) => format!("#{id}"),
        Value::Array(ids) if ids.is_empty() => "none".to_owned(),
        Value::Array(ids) => {
            let ids: Vec<String> = ids.iter().map(audit_value).collect();
            ids.join(", ")
        }
        Value::String(text) if text.ends_with('Z') && text.get(10..11) == Some("T") => {
            format!("{} UTC", instant(json).unwrap_or_default())
        }
        other => plain(other),
    }
}

/// A change of an audit entry, in the words of the WEBSITE (web-api.md, Audit entries).
fn audit_change(json: &Value) -> String {
    let limit = |json: &Value| value(json).unwrap_or_else(|| "none".to_owned());
    let (before, after) = (&json["before"], &json["after"]);
    let field = plain(&json["field"]);
    if json.get("board").is_some() {
        format!("column #{before} → #{after} on board #{}", json["board"])
    } else if json.get("tag").is_some() {
        let (before, after) = (limit(before), limit(after));
        format!(
            "WIP limit of the column of tag #{} {before} → {after}",
            json["tag"]
        )
    } else if json.get("column").is_some() {
        format!("card order of column #{}", json["column"])
    } else if json.get("before").is_some() {
        format!("{field} {} → {}", audit_value(before), audit_value(after))
    } else {
        format!("{field} changed")
    }
}

/// As [`audit_row`], of the WEB API.
fn audit_of(json: &Value) -> Record {
    let action = match plain(&json["action"]).as_str() {
        "create" => "created".to_owned(),
        "modify" => "modified".to_owned(),
        "delete" => "deleted".to_owned(),
        other => other.to_owned(),
    };
    let entity = match plain(&json["entity"]).as_str() {
        "workitem" => "work item".to_owned(),
        other => other.to_owned(),
    };
    let changes = json["changes"].as_array().map(Vec::as_slice);
    let changes: Vec<String> = changes
        .unwrap_or_default()
        .iter()
        .map(|change| one_line(&audit_change(change)))
        .collect();
    Record {
        id: instant(&json["createddt"]).unwrap_or_default(),
        fields: vec![
            ("user", user(&json["user"])),
            ("device", value(&json["deviceid"])),
            (
                "what",
                Some(format!("{action} {entity} #{}", json["entityid"])),
            ),
            ("changes", some(changes.join("; "))),
        ],
    }
}

/// As [`gantt`], of the WEB API.
fn gantt_of(json: &Value) -> String {
    let span = |span: &Value| {
        let inverted = if span["inverted"] == true {
            " inverted"
        } else {
            ""
        };
        format!("{} to {}{inverted}", span["from"], span["to"])
    };
    let axis = &json["axis"];
    if axis.is_null() {
        let ids: Vec<String> = items(&json["rows"])
            .iter()
            .map(|row| plain(&row["wiid"]))
            .collect();
        return with_details(&format!("{ids:?}"), &[line("axis", &[("days", None)])]);
    }
    let labels: Vec<String> = items(&axis["month_labels"])
        .iter()
        .map(|label| format!("{} {}", label["day"], plain(&label["date"])))
        .collect();
    let mut details = vec![line(
        "axis",
        &[
            ("days", value(&axis["days"])),
            ("months", some(labels.join(", "))),
        ],
    )];
    for sprint in items(&json["sprints"]) {
        details.push(line(
            "sprint",
            &[
                ("name", value(&sprint["name"])),
                ("span", Some(span(&sprint["span"]))),
            ],
        ));
    }
    let mut ids = Vec::new();
    for row in items(&json["rows"]) {
        let id = plain(&row["wiid"]);
        let (plan, history) = (&row["plan"], &row["history"]);
        let history = (!history.is_null()).then(|| {
            let open = if history["open"] == true { " open" } else { "" };
            format!("{}{open}", span(&history["span"]))
        });
        details.push(line(
            &id,
            &[
                ("title", value(&row["title"])),
                ("plan", (!plan.is_null()).then(|| span(plan))),
                ("plan_marker", value(&row["plan_marker"])),
                ("history", history),
                ("close_marker", value(&row["close_marker"])),
            ],
        ));
        ids.push(id);
    }
    for what in ["planned", "released"] {
        for release in items(&json["releases"]) {
            if let Some(on) = value(&release[what]) {
                details.push(line(
                    "release",
                    &[("name", value(&release["name"])), (what, Some(on))],
                ));
            }
        }
    }
    with_details(&format!("{ids:?}"), &details)
}

impl Shown {
    /// What the body `json` shows, written as [`Self::on_website`] does.
    pub fn on_web_api(self, json: &Value) -> String {
        let records = |record: fn(&Value) -> Record| -> Vec<Record> {
            items(&json["items"]).iter().map(record).collect()
        };
        let list = |record| told(&records(record), Some(&json["total"].to_string()));
        match self {
            Self::WorkItems => list(|item| {
                let mut fields = members(item, ["id", "title", "kind"]);
                fields.push(("state", Some(state(item))));
                fields.extend(members(item, ["sprint", "planend"]));
                fields.push(("assignee", user(&item["assignee"])));
                Record {
                    id: plain(&item["id"]),
                    fields,
                }
            }),
            Self::WorkItem => work_item_of(json),
            Self::Tags => list(tag_of),
            Self::Tag => told(&[tag_of(json)], None),
            Self::Sprints => list(sprint_of),
            Self::Sprint => told(&[sprint_of(json)], None),
            Self::Releases => list(release_of),
            Self::Release => told(&[release_of(json)], None),
            Self::Boards => list(|board| record(board, ["name"])),
            Self::Members => list(member_of),
            Self::Comments => list(comment_of),
            Self::Comment => told(&[comment_of(json)], None),
            Self::Audit => list(audit_of),
            Self::Projects => list(|project| Record {
                id: plain(&project["name"]),
                fields: members(project, ["role"]),
            }),
            Self::Project => {
                let name = (json["name"] == "q").to_string();
                with_details(
                    &value(&json["desc"]).unwrap_or_default(),
                    &[line("project", &[("own name", Some(name))])],
                )
            }
            Self::Users => with_details(
                &told(
                    &records(|found| Record {
                        id: plain(&found["id"]),
                        fields: vec![("display", user(found))],
                    }),
                    None,
                ),
                &[line("list", &members(json, ["more"]))],
            ),
            Self::User => user(json).unwrap_or_default(),
            Self::Photo => unreachable!("its bytes are compared"),
            Self::Gantt => gantt_of(json),
            Self::Cards => told(&records(card_of), None),
            Self::Board => board_of(json),
        }
    }
}
