//! The reviewed lists of what the script, the templates and the code behind the templates compare,
//! choose, order or calculate (CLAUDE.md, Layers; layered-architecture.md LA28, LA29, LA36, Barrier
//! checks; #301).
//!
//! A machine cannot tell a rule from a harmless comparison, so this check does not try: it finds the
//! places where a rule could be, and each one must have been read by a person, who says in
//! [`reviewed`] why it is none. A new place, or one whose text changed, stops the tests.
//!
//! | File | Holds |
//! |------|-------|
//! | `scan.rs` | how the places are found, and the forms left out because they can hold no rule |
//! | `reviewed.rs` | the places read, by reason: **review a new one there** |

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use super::{between, production_sources, templates, workspace_root};

mod reviewed;
mod scan;

/// Places that hold no rule, for one reason.
struct Reviewed {
    why: &'static str,
    /// Each one as the test reports it.
    places: &'static [&'static str],
}

/// The places of `found` as the lists write them: the source, the function when there is one, and the
/// expression; how many times, when more than one is the same.
fn places(found: impl IntoIterator<Item = (String, scan::Finding)>) -> BTreeSet<String> {
    let mut times: BTreeMap<String, usize> = BTreeMap::new();
    for (source, finding) in found {
        let place = [source, finding.place]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        *times
            .entry(format!("{place}: {}", finding.text))
            .or_default() += 1;
    }
    times
        .into_iter()
        .map(|(place, times)| match times {
            1 => place,
            _ => format!("{place} [{times} times]"),
        })
        .collect()
}

/// What `found` has and `lists` has not, and the other way round.
fn problems(found: &BTreeSet<String>, lists: &[Reviewed]) -> Vec<String> {
    let mut known = BTreeSet::new();
    let mut problems = Vec::new();
    for list in lists {
        if list.why.trim().is_empty() {
            problems.push(format!("without a reason: {:?}", list.places));
        }
        for place in list.places {
            if !known.insert(*place) {
                problems.push(format!("listed twice: {place}"));
            }
        }
    }
    problems.extend(
        found
            .iter()
            .filter(|place| !known.contains(place.as_str()))
            .map(|place| format!("NEW: {place}")),
    );
    problems.extend(
        known
            .iter()
            .filter(|place| !found.contains(**place))
            .map(|place| format!("listed, and no longer there: {place}")),
    );
    problems
}

/// Fails with the places of `what` that nobody has reviewed, and with those of the list that are gone.
fn judge(what: &str, found: &BTreeSet<String>, lists: &[Reviewed]) {
    let problems = problems(found, lists);
    assert!(
        problems.is_empty(),
        "{what} compares, chooses, orders or calculates in a place that is not reviewed as it is now \
         (CLAUDE.md, Layers).\n\
         If it works out a result, a total, a right, a state or a search, it is a rule: the business \
         layer decides it, the application gives it, and this place only shows it.\n\
         If it is none, add it to crates/planner-server/tests/architecture/reviewed.rs, under the \
         reason that is true of it, for the review of the change; take out what is gone.\n  {}",
        problems.join("\n  ")
    );
}

/// The words of the tag `tag` of a template, without the marks of its spaces.
fn trimmed(tag: &str) -> &str {
    tag.trim_matches(|c: char| matches!(c, '-' | '+' | '~') || c.is_whitespace())
}

/// The condition of the tag `tag`: of an `if`, of another branch, or of a `match`.
fn condition(tag: &str) -> Option<&str> {
    ["if ", "else if ", "elif ", "match "]
        .iter()
        .find_map(|word| tag.strip_prefix(word))
        .map(str::trim)
}

/// Whether `condition` asks for a right: a word that starts with `can_` or `may_`, or `is_admin`.
fn asks_a_right(condition: &str) -> bool {
    condition
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| word.starts_with("can_") || word.starts_with("may_") || word == "is_admin")
}

/// Whether `condition` asks only where the fragment is, or whether it is a form: no fact of the data.
fn asks_the_page(condition: &str) -> bool {
    ["place.is_page()", "at.is_drawer()", "drawer", "edit"]
        .contains(&condition.trim_start_matches('!'))
}

/// The conditions of `template` one inside the other, with a right in one of them: together they are
/// one condition, as with `&&`. Left out: a question about the page itself, and a part of the
/// condition around it, asked again.
fn conditions_joined(template: &str) -> Vec<String> {
    let mut open: Vec<&str> = Vec::new();
    let mut found = Vec::new();
    let tags = between(template, "{%", "%}").0;
    for tag in tags.iter().map(|tag| trimmed(tag)) {
        if tag.starts_with("endif") || tag.starts_with("endmatch") {
            open.pop();
        }
        let Some(inner) = condition(tag) else {
            continue;
        };
        if tag.starts_with("el") {
            open.pop();
        }
        for outer in &open {
            let is_part = outer.split("||").any(|part| part.trim() == inner);
            if (asks_a_right(inner) || asks_a_right(outer))
                && !asks_the_page(inner)
                && !asks_the_page(outer)
                && !is_part
            {
                found.push(format!("{inner} INSIDE {outer}"));
            }
        }
        open.push(inner);
    }
    found
}

/// What the template at `path` compares, chooses, orders or calculates, in its tags and in the values
/// that it writes, and its conditions one inside the other with a right.
fn template(path: &str, text: &str) -> Vec<scan::Finding> {
    let mut found = Vec::new();
    for (open, close) in [("{%", "%}"), ("{{", "}}")] {
        for tag in between(text, open, close).0 {
            found.extend(
                scan::rust(trimmed(&tag))
                    .into_iter()
                    .filter(|finding| !is_drawing(path, &finding.text)),
            );
        }
    }
    found.extend(
        conditions_joined(text)
            .into_iter()
            .map(|text| scan::Finding {
                place: String::new(),
                text,
            }),
    );
    found
}

/// Whether `text` is of one of the two forms that draw a page and can hold no rule: the entry of the
/// navigation that is the page shown, and a place on the Gantt chart some pixels beside another one.
fn is_drawing(path: &str, text: &str) -> bool {
    match path {
        "nav_project.html" => text
            .strip_prefix("section == \"")
            .and_then(|rest| rest.strip_suffix('"'))
            .is_some_and(|name| !name.contains('"')),
        "gantt.html" => text
            .rsplit_once(' ')
            .and_then(|(rest, pixels)| pixels.parse::<u32>().ok().and(rest.rsplit_once(' ')))
            .is_some_and(|(place, sign)| {
                let is_place = ["y", "height", "label_width"].contains(&place)
                    || (place.starts_with("crate::templates::gantt::")
                        && place.matches('(').count() == 1
                        && place.ends_with(')'));
                is_place && ["+", "-"].contains(&sign)
            }),
        _ => false,
    }
}

/// CLAUDE.md, Layers; layered-architecture.md LA36: the script takes every result from the server.
#[test]
fn every_choice_and_calculation_of_the_script_is_reviewed() {
    let path = workspace_root().join("crates/planner-web/assets/js/planner.js");
    let text = fs::read_to_string(path).expect("read planner.js");
    let found = places(
        scan::script(&text)
            .into_iter()
            .map(|finding| (String::new(), finding)),
    );
    judge("planner.js", &found, reviewed::SCRIPT);
}

/// CLAUDE.md, Layers; layered-architecture.md LA28, LA29: a template shows what the business layer
/// gives, and works out no right, state or total.
#[test]
fn every_choice_and_calculation_of_the_templates_is_reviewed() {
    let found = places(templates().into_iter().flat_map(|(path, text)| {
        template(&path, &text)
            .into_iter()
            .map(move |finding| (path.clone(), finding))
            .collect::<Vec<_>>()
    }));
    judge("a template", &found, reviewed::TEMPLATES);
}

/// The same of the code behind the templates, where a total for a page is as easily worked out.
#[test]
fn every_choice_and_calculation_behind_the_templates_is_reviewed() {
    let found = places(
        production_sources("planner-web")
            .into_iter()
            .filter(|(path, _)| path.starts_with("templates/"))
            .flat_map(|(path, text)| {
                scan::rust(&text)
                    .into_iter()
                    .map(move |finding| (path.clone(), finding))
                    .collect::<Vec<_>>()
            }),
    );
    judge(
        "planner-web/src/templates",
        &found,
        reviewed::BEHIND_THE_TEMPLATES,
    );
}

/// The texts of `found`.
fn texts(found: &[scan::Finding]) -> Vec<&str> {
    found.iter().map(|finding| finding.text.as_str()).collect()
}

/// The deviations that a reading found in #300, as they were written, are found.
#[test]
fn the_rules_taken_out_of_the_presentation_side_are_found() {
    // D2: the search of the board switcher.
    let boards = "function boardSearch(i) {
        var q = i.value.toLowerCase(), any = false;
        g.querySelectorAll('.dropdown-item').forEach(function (a) {
            var h = (a.dataset.boardName || a.textContent).toLowerCase().indexOf(q) < 0;
            a.hidden = h;
        });
    }";
    let found = scan::script(boards);
    assert_eq!(
        texts(&found),
        [
            "i.value.toLowerCase()",
            "(a.dataset.boardName || a.textContent).toLowerCase().indexOf(q) < 0",
        ]
    );
    assert!(found.iter().all(|finding| finding.place == "boardSearch"));
    // The search of the lists of tags.
    let tags = "t.hidden = t.hasAttribute('data-tag-off') || \
                t.dataset.tagName.toLowerCase().indexOf(q) < 0;";
    assert_eq!(
        texts(&scan::script(tags)),
        ["t.dataset.tagName.toLowerCase().indexOf(q) < 0"]
    );
    // D5: the total `All`, in the code and in a template.
    assert_eq!(
        texts(&scan::rust(
            "[(\"Closed\", closed), (\"All\", open + closed)]"
        )),
        ["open + closed"]
    );
    assert_eq!(
        texts(&template("x.html", "<b>{{ rows.open + rows.closed }}</b>")),
        ["rows.open + rows.closed"]
    );
    // D6: the fraction, from the lengths of the groups.
    assert_eq!(
        texts(&scan::rust(
            "fn open(&self) -> usize { self.items.unstarted.len() + self.items.ongoing.len() }"
        )),
        ["self.items.unstarted.len() + self.items.ongoing.len()"]
    );
    assert_eq!(
        texts(&template(
            "x.html",
            "{{ items.completed.len() }}/{{ n|length }}"
        )),
        ["items.completed.len()", "length"]
    );
    // D7: a right and the kind of the column, in one condition and in two.
    assert_eq!(
        texts(&template(
            "x.html",
            "{%- if project.can_manage_settings && column.tag.is_some() %}{% endif %}"
        )),
        ["project.can_manage_settings && column.tag.is_some()"]
    );
    assert_eq!(
        texts(&template(
            "x.html",
            "{% if project.can_write %}{%- if column.is_tag() %}{% endif %}{% endif %}"
        )),
        ["column.is_tag() INSIDE project.can_write"]
    );
}

#[test]
fn a_comment_a_string_and_the_layout_change_nothing() {
    let written = "function f(l) { return l.filter(function (x) { return x.open > 2; }).length; }";
    let laid_out = "function f(l) {\n  // l.sort() and a + b\n  return l\n    .filter( function(x){ \
                    /* a < b */\n      return x.open>2;\n } )\n    .length;\n}";
    let found = scan::script(written);
    assert_eq!(found, scan::script(laid_out));
    assert_eq!(
        texts(&found),
        ["l.filter(function(x) { return x.open > 2; }).length"]
    );
    for text in [
        "x('a.sort() - 1 < 2'); // b.reverse()",
        "x(\"it's /* no */ a > b\", `l.sort()`);",
        "var re = /[/'\"] < 1/; if (a) /x-1/;",
    ] {
        assert_eq!(texts(&scan::script(text)), [""; 0], "{text}");
    }
    assert_eq!(
        scan::rust("let x = a.len()\n    // b.len()\n    + 1;"),
        scan::rust("let x = a.len() + 1;")
    );
    for text in [
        "f(\"a + b\", r#\"x.len() \"y\" - 1\"#, 'a', b'-'); /* a /* b */ < c */",
        "fn f<'a, T: A + ?Sized>(x: &'a T) -> impl Display + 'a { Vec::<u32>::new() }",
        "x.map_or(-1, |v| *v)",
    ] {
        assert_eq!(texts(&scan::rust(text)), [""; 0], "{text}");
    }
}

#[test]
fn every_form_of_a_choice_or_a_calculation_is_found() {
    for text in [
        "l.sort(byName);",
        "[].slice.call(l, 0, 5);",
        "l.reverse();",
        "n.dataset.a.localeCompare(b);",
        "if (n.dataset.state === 'done') x();",
        "if ('done' !== s) x();",
        "if (n.dataset.user === me) x();",
        "switch (s) { case 'done': x(); }",
        "x(a / b);",
        "x(open + closed);",
        "t += n.points;",
        "x(+n.value);",
        "x(parseInt(n.value, 10));",
        "x(new Date(s));",
        "if (l.length > 50) x();",
        "if (/^a/.test(s)) x();",
        "if (used.has(n.dataset.id)) x();",
        "n.textContent = open;",
        "n.textContent = 'open: ' + l.length;",
        "d.querySelectorAll('[data-state=\"done\"]');",
        "x(l => l.points > 3);",
    ] {
        assert_eq!(scan::script(text).len(), 1, "{text}");
    }
    // What can hold no rule, whatever it is used for.
    for text in [
        "if (c.response.status >= 400) x();",
        "if (e.key === 'Enter') x();",
        "if (typeof c.target === 'string') x();",
        "[].slice.call(d.querySelectorAll('li')).forEach(f);",
        "n++;",
        "x('#' + id);",
        "n.textContent = on ? 'Copied' : '';",
        "b.scrollTop = r.top - 12;",
        "if (h === null) x();",
        "if (a.isConnected && !b.hidden) x();",
    ] {
        assert_eq!(texts(&scan::script(text)), [""; 0], "{text}");
    }
    for text in [
        "x.iter().filter(|a| a.is_open()).collect()",
        "x.count()",
        "a && b",
        "a.kind == Kind::Task",
        "matches!(a.state, State::Closed)",
        "a < b",
        "a.saturating_sub(b)",
        "x.sort_by_key(f);",
        "a.name.to_lowercase()",
        "a * 100 / b",
    ] {
        assert_eq!(scan::rust(text).len(), 1, "{text}");
    }
    assert_eq!(
        template("nav_project.html", "{% if section == \"tags\" +%}").len(),
        0
    );
    assert_eq!(
        template("tags.html", "{% if section == \"tags\" %}").len(),
        1
    );
    assert_eq!(template("gantt.html", "{{ y + 13 }}").len(), 0);
    assert_eq!(template("gantt.html", "{{ open + 13 }}").len(), 1);
    // A question about the page, and a part of the condition around it.
    for text in [
        "{% if a.can_x %}{% if place.is_page() %}{% endif %}{% endif %}",
        "{% if a.can_x %}{% endif %}{% if a.tag.is_some() %}{% endif %}",
        "{% if a.tag.is_some() %}{% else if a.can_x %}{% endif %}",
    ] {
        assert_eq!(texts(&template("x.html", text)), [""; 0], "{text}");
    }
    assert_eq!(
        texts(&template(
            "x.html",
            "{% if a.can_x || a.can_y %}{% if a.can_x %}{% endif %}{% endif %}"
        )),
        ["a.can_x || a.can_y"]
    );
}

#[test]
fn a_place_must_be_listed_once_with_a_reason_and_be_there() {
    let found = places(
        scan::script("function f() { l.sort(); l.sort(); g(a - b); }")
            .into_iter()
            .map(|finding| (String::new(), finding)),
    );
    let list = |why, places| Reviewed { why, places };
    assert_eq!(
        problems(
            &found,
            &[
                list("true", &["f: l.sort() [2 times]"]),
                list("true", &["f: a - b"])
            ]
        ),
        [""; 0]
    );
    // A second place equal to a reviewed one is another place.
    assert_eq!(
        problems(
            &found,
            &[list(" ", &["f: l.sort()", "f: a - b", "f: a - b"])]
        ),
        [
            "without a reason: [\"f: l.sort()\", \"f: a - b\", \"f: a - b\"]",
            "listed twice: f: a - b",
            "NEW: f: l.sort() [2 times]",
            "listed, and no longer there: f: l.sort()",
        ]
    );
}
