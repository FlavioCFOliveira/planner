//! HTML checks of the WEBSITE render tests (testing.md T9).
//!
//! Every output is parsed with `html5ever` into a `markup5ever_rcdom` tree. A full page
//! (`<!DOCTYPE html>`) is parsed as a document; a fragment in the context htmx swaps it into
//! (`<tbody>` for table rows, `<ul>` for list items, `<body>` otherwise). [`validate`] then
//! fails on a parse error, on a `POST`, `PUT` or `PATCH` `<form>` without exactly one
//! `csrf_token` field carrying the session token, on an `hx-delete` form that carries one
//! (security.md CSRF step 2: `DELETE` is checked by the `X-CSRF-Token` header only, since htmx
//! sends the values of a `DELETE` in the URL), on markup that escaped from a text
//! field, on a date-time without the `UTC` marker (FR-PLT-007, FR-PLT-008, LA31), and on a
//! construct the SE7 policy forbids (security.md, Templates and scripts), a `style` attribute
//! with a value that is not typed included, on a `<form>` without its confirm control and its
//! Cancel action (FR-PLT-011 to FR-PLT-013), and on a confirmation dialog without the Cancel
//! that dismisses it (FR-PLT-018, FR-PLT-019).

use std::fmt::Write as _;

use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{LocalName, ParseOpts, QualName, ns, parse_document, parse_fragment};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

/// A parsed output.
pub struct Dom {
    dom: RcDom,
}

impl Dom {
    /// The root of the tree.
    #[must_use]
    pub fn root(&self) -> &Handle {
        &self.dom.document
    }
}

/// Parses `html`, as a document when it starts with a doctype, else as a fragment; panics on a
/// parse error.
#[must_use]
pub fn parse(name: &str, html: &str) -> Dom {
    let opts = ParseOpts {
        tree_builder: TreeBuilderOpts {
            exact_errors: true,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let trimmed = html.trim_start();
    let dom = if trimmed.starts_with("<!DOCTYPE") {
        parse_document(RcDom::default(), opts).one(html)
    } else {
        let context = if trimmed.starts_with("<tr") {
            "tbody"
        } else if trimmed.starts_with("<li") {
            "ul"
        } else {
            "body"
        };
        parse_fragment(
            RcDom::default(),
            opts,
            QualName::new(None, ns!(html), LocalName::from(context)),
            Vec::new(),
            false,
        )
        .one(html)
    };
    let errors = dom.errors.borrow();
    assert!(errors.is_empty(), "{name}: parse errors {errors:?}\n{html}");
    drop(errors);
    Dom { dom }
}

// ---------------------------------------------------------------------------------------------
// Tree access
// ---------------------------------------------------------------------------------------------

/// Visits `node` and its descendants, template contents included, in document order.
pub fn walk(node: &Handle, visit: &mut impl FnMut(&Handle)) {
    visit(node);
    for child in node.children.borrow().iter() {
        walk(child, visit);
    }
    if let NodeData::Element {
        template_contents, ..
    } = &node.data
        && let Some(contents) = template_contents.borrow().as_ref()
    {
        walk(contents, visit);
    }
}

/// The local name of an element, `None` for any other node.
#[must_use]
pub fn tag(node: &Handle) -> Option<String> {
    match &node.data {
        NodeData::Element { name, .. } => Some(name.local.to_string()),
        _ => None,
    }
}

/// The value of the attribute `attr` of an element.
#[must_use]
pub fn attr(node: &Handle, attr: &str) -> Option<String> {
    match &node.data {
        NodeData::Element { attrs, .. } => attrs
            .borrow()
            .iter()
            .find(|a| &*a.name.local == attr)
            .map(|a| a.value.to_string()),
        _ => None,
    }
}

/// Every attribute `(name, value)` of an element.
#[must_use]
pub fn attrs(node: &Handle) -> Vec<(String, String)> {
    match &node.data {
        NodeData::Element { attrs, .. } => attrs
            .borrow()
            .iter()
            .map(|a| (a.name.local.to_string(), a.value.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

/// The concatenated text of `node` and its descendants.
#[must_use]
pub fn text(node: &Handle) -> String {
    let mut out = String::new();
    walk(node, &mut |n| {
        if let NodeData::Text { contents } = &n.data {
            out.push_str(&contents.borrow());
        }
    });
    out
}

/// Every element of `dom` named `name`.
#[must_use]
pub fn elements(dom: &Dom, name: &str) -> Vec<Handle> {
    let mut out = Vec::new();
    walk(dom.root(), &mut |n| {
        if tag(n).as_deref() == Some(name) {
            out.push(n.clone());
        }
    });
    out
}

/// Every element of `dom` whose attribute `name` equals `value`.
#[must_use]
pub fn with_attr(dom: &Dom, name: &str, value: &str) -> Vec<Handle> {
    let mut out = Vec::new();
    walk(dom.root(), &mut |n| {
        if attr(n, name).as_deref() == Some(value) {
            out.push(n.clone());
        }
    });
    out
}

/// Every element of `dom` whose `class` list holds `class`.
#[must_use]
pub fn with_class(dom: &Dom, class: &str) -> Vec<Handle> {
    let mut out = Vec::new();
    walk(dom.root(), &mut |n| {
        if attr(n, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == class)) {
            out.push(n.clone());
        }
    });
    out
}

/// The text of every node and the value of every attribute, in document order.
#[must_use]
pub fn strings(dom: &Dom) -> Vec<String> {
    let mut out = Vec::new();
    walk(dom.root(), &mut |n| match &n.data {
        NodeData::Text { contents } => out.push(contents.borrow().to_string()),
        NodeData::Element { attrs, .. } => {
            out.extend(attrs.borrow().iter().map(|a| a.value.to_string()));
        }
        _ => {}
    });
    out
}

// ---------------------------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------------------------

/// The htmx attributes that issue a `POST`, `PUT` or `PATCH` request, whose form carries the
/// `csrf_token` field.
const BODY_WRITE_ATTRS: [&str; 3] = ["hx-post", "hx-put", "hx-patch"];

/// The number of `csrf_token` fields a form must carry (security.md CSRF step 2): none for an
/// `hx-delete` form, whose values htmx 4 sends in the URL, so the `X-CSRF-Token` header alone
/// covers it; one for a `POST`, `PUT` or `PATCH` form (an htmx write attribute or
/// `method="post"`); `None` for a `GET` form (the filters), which changes nothing and which P4
/// does not check.
fn expected_tokens(form: &Handle) -> Option<usize> {
    if attr(form, "hx-delete").is_some() {
        Some(0)
    } else if BODY_WRITE_ATTRS.iter().any(|a| attr(form, a).is_some())
        || attr(form, "method").is_some_and(|m| m.eq_ignore_ascii_case("post"))
    {
        Some(1)
    } else {
        None
    }
}

/// Checks every rule; returns the violations.
#[must_use]
pub fn violations(dom: &Dom, csrf: &str) -> Vec<String> {
    let mut out = Vec::new();
    csrf_rule(dom, csrf, &mut out);
    se7_rule(dom, &mut out);
    utc_rule(dom, &mut out);
    form_actions_rule(dom, &mut out);
    dialog_rule(dom, &mut out);
    out
}

/// Panics with every violation of [`violations`].
pub fn validate(name: &str, dom: &Dom, csrf: &str, html: &str) {
    let found = violations(dom, csrf);
    assert!(found.is_empty(), "{name}: {found:#?}\n{html}");
}

/// Every `POST`, `PUT` or `PATCH` form carries exactly one `csrf_token` field with the session
/// token, and every `hx-delete` form none: a descendant input, or an input bound to the form
/// through its `form` attribute, counts.
fn csrf_rule(dom: &Dom, csrf: &str, out: &mut Vec<String>) {
    let tokens: Vec<Handle> = with_attr(dom, "name", "csrf_token");
    for form in elements(dom, "form") {
        let Some(expected) = expected_tokens(&form) else {
            continue;
        };
        let id = attr(&form, "id");
        let mut count = 0;
        walk(&form, &mut |n| {
            if attr(n, "name").as_deref() == Some("csrf_token") && attr(n, "form").is_none() {
                count += 1;
                check_token(n, csrf, out);
            }
        });
        for token in &tokens {
            if id.is_some() && attr(token, "form") == id {
                count += 1;
                check_token(token, csrf, out);
            }
        }
        if count != expected {
            out.push(format!(
                "form {:?} has {count} csrf_token fields, expected {expected}",
                attrs(&form)
            ));
        }
    }
}

fn check_token(input: &Handle, csrf: &str, out: &mut Vec<String>) {
    if tag(input).as_deref() != Some("input")
        || attr(input, "type").as_deref() != Some("hidden")
        || attr(input, "value").as_deref() != Some(csrf)
    {
        out.push(format!("csrf_token field {:?}", attrs(input)));
    }
}

/// True when `value` is a typed value of a `style` attribute (security.md SE7, `style`
/// attribute values): a number or percentage (`42`, `42%`, `1.5rem`), a `Color` (`#RRGGBB`,
/// FR-TAG-013), the server-built photo URL of a user id (`url(/users/<id>/photo)`,
/// with `?v=` and hexadecimal digits when it names the version, FR-IDN-034), or a
/// border of a length, `solid` and a `Color`.
fn typed_style_value(value: &str) -> bool {
    let number = |v: &str| {
        let digits = v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
        let unit = &v[digits.len()..];
        !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && matches!(unit, "" | "%" | "px" | "rem" | "em")
    };
    let color = |v: &str| {
        v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
    };
    let photo = |v: &str| {
        v.strip_prefix("url(/users/")
            .and_then(|rest| rest.strip_suffix(')'))
            .and_then(|rest| rest.split_once("/photo"))
            .is_some_and(|(id, query)| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_digit())
                    && (query.is_empty()
                        || query.strip_prefix("?v=").is_some_and(|version| {
                            !version.is_empty()
                                && version
                                    .bytes()
                                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                        }))
            })
    };
    // The tag-colour top border of a board column: `<length> solid #RRGGBB` (architecture.md,
    // Board page, Columns).
    let border = |v: &str| {
        let parts: Vec<&str> = v.split_ascii_whitespace().collect();
        matches!(parts.as_slice(), [width, "solid", c] if number(width) && color(c))
    };
    number(value) || color(value) || photo(value) || border(value)
}

/// The declarations of a `style` attribute that do not take a typed value, or whose property
/// is not a plain CSS property name (custom properties and vendor prefixes included).
fn untyped_declarations(style: &str) -> Vec<String> {
    style
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .filter(|declaration| {
            let Some((property, value)) = declaration.split_once(':') else {
                return true;
            };
            let property = property.trim();
            property.is_empty()
                || property.starts_with('-')
                || !property
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-')
                || !typed_style_value(value.trim())
        })
        .map(str::to_owned)
        .collect()
}

/// SE7: no inline script, no event handler, no `hx-on`, no `js:` or `javascript:` value, no
/// `hx-trigger` event filter, and a `style` attribute only with typed values (security.md SE7,
/// `style` attribute values); a script element is an empty one with `src`. Markup that escaped
/// from a text field fails here: the payload opens an inline `<script>`.
fn se7_rule(dom: &Dom, out: &mut Vec<String>) {
    walk(dom.root(), &mut |n| {
        let Some(name) = tag(n) else { return };
        if name == "style" {
            out.push("<style> element".to_owned());
        }
        if name == "script" && (attr(n, "src").is_none() || !n.children.borrow().is_empty()) {
            out.push(format!("inline <script>: {:?}", text(n)));
        }
        for (key, value) in attrs(n) {
            let lower = value.trim().to_ascii_lowercase();
            if key == "style" {
                for declaration in untyped_declarations(&value) {
                    out.push(format!("<{name}> style declaration {declaration:?}"));
                }
                continue;
            }
            if key.starts_with("on")
                || key.starts_with("hx-on")
                || lower.starts_with("js:")
                || lower.starts_with("javascript:")
                || (key == "hx-trigger" && value.contains('['))
            {
                out.push(format!("<{name}> attribute {key}={value:?}"));
            }
        }
    });
}

/// The htmx attributes that issue a request that may change state.
const WRITE_ATTRS: [&str; 4] = ["hx-post", "hx-put", "hx-patch", "hx-delete"];

/// True when `node` is a submit button: a `<button>` of type `submit` (the default type) or an
/// `<input type="submit">`.
fn is_submit(node: &Handle) -> bool {
    match tag(node).as_deref() {
        Some("button") => attr(node, "type").is_none_or(|t| t.eq_ignore_ascii_case("submit")),
        Some("input") => attr(node, "type").is_some_and(|t| t.eq_ignore_ascii_case("submit")),
        _ => false,
    }
}

/// True when `node` is a control labelled `Cancel` (FR-PLT-012): a `<button>` or an `<a>`.
fn is_cancel(node: &Handle) -> bool {
    matches!(tag(node).as_deref(), Some("button" | "a")) && text(node).trim() == "Cancel"
}

/// The controls of `form` matching `keep`: its descendants that no `form` attribute binds
/// elsewhere, and the elements of `dom` bound to it by `form="<its id>"`.
fn form_controls(dom: &Dom, form: &Handle, keep: impl Fn(&Handle) -> bool) -> Vec<Handle> {
    let id = attr(form, "id");
    let mut out = Vec::new();
    walk(form, &mut |n| {
        if keep(n) && attr(n, "form").is_none_or(|f| Some(&f) == id.as_ref()) {
            out.push(n.clone());
        }
    });
    if let Some(id) = &id {
        walk(dom.root(), &mut |n| {
            if keep(n)
                && attr(n, "form").as_ref() == Some(id)
                && !out.iter().any(|o| std::rc::Rc::ptr_eq(o, n))
            {
                out.push(n.clone());
            }
        });
    }
    out
}

/// The innermost `.modal` element holding `form`, found by walking down from the root.
fn enclosing_modal(dom: &Dom, form: &Handle) -> Option<Handle> {
    fn down(node: &Handle, form: &Handle, modal: Option<&Handle>, found: &mut Option<Handle>) {
        if std::rc::Rc::ptr_eq(node, form) {
            *found = modal.cloned();
            return;
        }
        let here =
            attr(node, "class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == "modal"));
        let modal = if here { Some(node) } else { modal };
        for child in node.children.borrow().iter() {
            down(child, form, modal, found);
        }
    }
    let mut found = None;
    down(dom.root(), form, None, &mut found);
    found
}

/// FR-PLT-011 to FR-PLT-013, FR-PLT-022: every form has a confirm control (a submit button,
/// inside it or bound to it by `form`) and a Cancel action: a control labelled `Cancel` inside
/// it or bound to it, or, for a form inside a confirm dialog (FR-PLT-018, FR-PLT-019), the
/// dialog's own `Cancel` that dismisses it. A Cancel sends no request that changes state: it
/// carries no htmx write attribute and is no submit button, except the consent page's, which
/// refuses the request with `decision=deny` (FR-PLT-022).
fn form_actions_rule(dom: &Dom, out: &mut Vec<String>) {
    for form in elements(dom, "form") {
        let label = || format!("{:?}", attrs(&form));
        let submits = form_controls(dom, &form, |n| is_submit(n) && !is_cancel(n));
        if submits.is_empty() {
            out.push(format!("form {} has no confirm control", label()));
        }
        let mut cancels = form_controls(dom, &form, is_cancel);
        if cancels.is_empty()
            && let Some(modal) = enclosing_modal(dom, &form)
        {
            walk(&modal, &mut |n| {
                if is_cancel(n) && attr(n, "data-bs-dismiss").as_deref() == Some("modal") {
                    cancels.push(n.clone());
                }
            });
        }
        if cancels.is_empty() {
            out.push(format!("form {} has no Cancel action", label()));
        }
        for cancel in &cancels {
            let consent_refusal = attr(cancel, "name").as_deref() == Some("decision")
                && attr(cancel, "value").as_deref() == Some("deny");
            let writes = WRITE_ATTRS.iter().any(|a| attr(cancel, a).is_some());
            if writes || (is_submit(cancel) && !consent_refusal) {
                out.push(format!(
                    "form {}: its Cancel {:?} would send a request",
                    label(),
                    attrs(cancel)
                ));
            }
        }
    }
}

/// FR-PLT-018, FR-PLT-019: every dialog (an element of class `modal`) holds a `Cancel` that
/// dismisses it (`data-bs-dismiss="modal"`) and sends no request. The question about unsaved text
/// of the drawer (FR-KBN-078, `data-panel-discard`) performs no operation of the server, and its
/// control that dismisses it is labelled `Keep editing`.
fn dialog_rule(dom: &Dom, out: &mut Vec<String>) {
    for modal in with_class(dom, "modal") {
        let mut dismissing = 0;
        let discard = attr(&modal, "data-panel-discard").is_some();
        walk(&modal, &mut |n| {
            let cancel = if discard {
                tag(n).as_deref() == Some("button") && text(n).trim() == "Keep editing"
            } else {
                is_cancel(n)
            };
            if cancel && attr(n, "data-bs-dismiss").as_deref() == Some("modal") {
                dismissing += 1;
                if is_submit(n) || WRITE_ATTRS.iter().any(|a| attr(n, a).is_some()) {
                    out.push(format!("dialog Cancel {:?} would send a request", attrs(n)));
                }
            }
        });
        if dismissing == 0 {
            out.push(format!(
                "dialog {:?} has no Cancel that dismisses it",
                attr(&modal, "id")
            ));
        }
    }
}

/// True when `bytes[at..]` starts with `pattern`, `d` matching an ASCII digit.
fn shape(bytes: &[u8], at: usize, pattern: &str) -> bool {
    let pattern = pattern.as_bytes();
    bytes.len() >= at + pattern.len()
        && pattern.iter().zip(&bytes[at..]).all(|(p, b)| match p {
            b'd' => b.is_ascii_digit(),
            p => p == b,
        })
}

/// The date-times of `text` (`YYYY-MM-DD HH:MM` or `YYYY-MM-DDTHH:MM`) not written
/// `YYYY-MM-DD HH:MM:SS UTC`.
#[must_use]
pub fn unmarked_datetimes(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for at in 0..bytes.len() {
        let starts = shape(bytes, at, "dddd-dd-dd dd:dd") || shape(bytes, at, "dddd-dd-ddTdd:dd");
        if starts && !shape(bytes, at, "dddd-dd-dd dd:dd:dd UTC") {
            let end = (at + 24).min(bytes.len());
            out.push(String::from_utf8_lossy(&bytes[at..end]).into_owned());
        }
    }
    out
}

/// FR-PLT-007, FR-PLT-008: every displayed date-time reads `YYYY-MM-DD HH:MM:SS UTC`; every
/// date-time input is a `datetime-local` with `step="1"`, a value with seconds, and a label
/// carrying `UTC` (web-api.md WEBSITE routes, Request bodies).
fn utc_rule(dom: &Dom, out: &mut Vec<String>) {
    walk(dom.root(), &mut |n| {
        if let NodeData::Text { contents } = &n.data {
            for found in unmarked_datetimes(&contents.borrow()) {
                out.push(format!("date-time without UTC: {found:?}"));
            }
        }
    });
    let labels = elements(dom, "label");
    for input in elements(dom, "input") {
        if attr(&input, "type").as_deref() != Some("datetime-local") {
            continue;
        }
        let value = attr(&input, "value").unwrap_or_default();
        let value_ok = value.is_empty()
            || (value.len() == 19 && shape(value.as_bytes(), 0, "dddd-dd-ddTdd:dd:dd"));
        let label_ok = attr(&input, "id").is_some_and(|id| {
            labels
                .iter()
                .any(|l| attr(l, "for").as_deref() == Some(&id) && text(l).contains("UTC"))
        });
        if attr(&input, "step").as_deref() != Some("1") || !value_ok || !label_ok {
            out.push(format!("datetime-local input {:?}", attrs(&input)));
        }
    }
}

/// The output with the content hash of every `/static/` URL replaced by `HASH`, so a changed
/// asset does not change every page snapshot (the URLs are tested in `assets.rs`).
#[must_use]
pub fn normalise(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("/static/") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let end = tail.find('"').unwrap_or(tail.len());
        let url = &tail[..end];
        let parts: Vec<&str> = url.rsplitn(3, '.').collect();
        if let [ext, hash, stem] = parts.as_slice()
            && hash.len() == 8
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let _ = write!(out, "{stem}.HASH.{ext}");
        } else {
            out.push_str(url);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}
