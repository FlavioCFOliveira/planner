//! The places of the script, of the templates and of the code behind them that compare, choose, order
//! or calculate and hold no rule, by the reason why ([`super`]).
//!
//! Before a place is added here, somebody has read it and the reason above it is true of it. A result,
//! a total, a right, a state or a search does not belong here: the business layer gives it.

use super::Reviewed;

/// `planner.js`: the function, or the event that an unnamed one handles, and the expression.
pub const SCRIPT: &[Reviewed] = &[
    Reviewed {
        why: "The entries that can take the focus or a key now: what is hidden, disabled or in a closed dialog \
     cannot. No entry is chosen by what it says.",
        places: &[
            r#"controls: [].filter.call(r.querySelectorAll("a[href], button, input:not([type=hidden]), select, textarea, summary"), function(n) { return !n.disabled && !n.closest(".modal, [hidden]"); })"#,
            "fopen: [].some.call(m.children, function(c) { return !c.hidden; })",
            r#"fopts: [].filter.call(fel(f, "menu").querySelectorAll("[data-filter-field], [data-filter-op], [data-filter-value]"), function(o) { return !o.hidden; })"#,
            r#"on keydown: [].find.call(p.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex]"), function(n) { return !n.disabled && n.tabIndex >= 0 && n.getClientRects().length && !n.closest(".modal"); })"#,
            "popts: [].filter.call(plist(b).children, function(o) { return !o.hidden; })",
            "seat: cardsOf(o.w).filter(function(c) { return !inStrip(c); })",
        ],
    },
    Reviewed {
        why: "The place of an entry in the list as it stands on the page, to go to the next one with a key or to \
     give the focus back there. The order is the one the page has.",
        places: &[
            "fhi: k >= l.length",
            "nth: Math.min(i, l.length - 1)",
            r#"on keydown: Math.max(0, Math.min(l.length - 1, i + (k === "ArrowDown" ? 1: -1)))"#,
            r#"on keydown: Math.max(0, Math.min(l.length - 1, s.hi + (e.key === "ArrowDown" ? 1: -1)))"#,
            "on keydown: Math.min(i, n.length - 1)",
            r#"on keydown: cs.indexOf(c.closest(".board-column")) + s"#,
            "on keydown: j += s",
            "on keydown: j < cs.length",
            "on keydown: l.indexOf(c)",
            "on keydown: l.indexOf(pk.hi)",
            "on pagehide: shownCards(b).indexOf(c)",
            "ptype: l.indexOf(pk.hi)",
            r#"renew: [].indexOf.call(h.querySelectorAll("button"), f) [2 times]"#,
            "renewList: links(s).indexOf(f)",
            "trace: controls(r).indexOf(a)",
            "where: [].indexOf.call(l.querySelectorAll(CARD), c)",
        ],
    },
    Reviewed {
        why: "The same element looked for again, by its own id or name, once the server's markup replaced it: \
     for the focus, the drawer or the title of a row.",
        places: &[
            "deleted/bye: act.dataset.wiid === w",
            "deleted: act.dataset.wiid === w",
            "does: n.textContent.trim()",
            "follow: k.find(function(c) { return where(c).col === at.col; })",
            "landed: act.dataset.wiid === w",
            "landed: f.dataset.wiid === w",
            "on htmx:after:swap: picks().find(function(x) { return x.value === n.dataset.bulkUntitled; })",
            "placeBack: l.find(function(c) { return rowName(c) === v.row; })",
            "renewList/name: (n.labels && n.labels[0] || n).textContent.trim()",
            "renewList: links(b).find(function(n) { return !n.closest(CARD) && name(n) === k; })",
            "renewPage: l.find(function(i) { return i[0].contains(f); })",
            "seat: l.find(function(x) { return where(x).col === o.col; })",
            "track: l.find(function(n) { return does(n) === o.k; })",
        ],
    },
    Reviewed {
        why: "The row of what a dialog has just created, looked for by the user or by the texts that the form \
     sent, to give it the focus. When the page has no such row, the control that creates has it: \
     nothing is shown or stored because of it.",
        places: &[
            r#"created: l.find(function(c) { return x.u ? rowName(c) === "member-row-" + x.u + "-title": titled(c) === x.t; })"#,
            r#"on htmx:after:request: [l.name, l.value].map(function(i) { return i ? i.value.trim(): ""; }).filter(Boolean).join("\n")"#,
            "titled: n.textContent.trim()",
        ],
    },
    Reviewed {
        why: "The columns and the cards of the page put where the answer of the server says (FR-KBN-043, \
     FR-KBN-070): each one is found by its id, and the order is that of the answer.",
        places: &[
            "arrange: columns(b).find(function(x) { return x.dataset.columnId === id; })",
            "arrange: ids.indexOf(c.dataset.columnId) < 0",
            r#"put: [].filter.call(l.children, function(c) { return c.matches("[data-wiid]") && c.dataset.wiid === w; })"#,
            "put: own.indexOf(act) < 0",
        ],
    },
    Reviewed {
        why: "The card beside the place of the drop, which the request names (FR-KBN-026); the server decides \
     the place, and its answer is shown.",
        places: &[
            r#"end: [].filter.call(t.children, function(c) { return c === e.item || (c.matches("[data-wiid]") && c.dataset.wiid !== w); })"#,
            "end: l.indexOf(e.item)",
        ],
    },
    Reviewed {
        why: "The offset of a column load, the number of cards that the server is known to have on top \
     (FR-PLT-033, FR-KBN-050; architecture.md, Board page).",
        places: &[
            r#"counted: [].filter.call(l.children, function(c) { return c.matches("[data-wiid]:not([data-unsure], .sortable-fallback)") && !(drag && drag.item === c); }).length"#,
        ],
    },
    Reviewed {
        why: "Whether what the page shows differs from the same page read again (architecture.md, Board refresh): \
     when it does, the markup of the server takes its place, whatever the difference.",
        places: &[
            "renew/alike: Math.min(a.length, z.length)",
            "renew/alike: a.length <= z.length",
            "renew/alike: a.length >= z.length",
            "renew/alike: a.slice(0, n).join() === z.slice(0, n).join()",
            "renew/kept: Array.from(ids).every(function(w) { return gone.has(w); })",
            "renew/kept: a.length > z.length",
            "renew/kept: z.every(function(w, i) { return w === a[i]; })",
            "renew: ns.every(function(c) { return cs.map(name).indexOf(name(c)) >= 0; })",
        ],
    },
    Reviewed {
        why: "What of the page stays when the markup of the server replaces the rest of a part: the open form, \
     by the elements themselves.",
        places: &[
            "around: l.indexOf(z)",
            "around: l.slice(0, i)",
            "around: l.slice(i + 1)",
            r#"renewPage: [].some.call(r.querySelectorAll("[data-restore], [data-form-slot] > *, .wi-panel-tags-list:not([hidden]), [data-error-box] > *"), function(n) { return !l.some(function(i) { return i[0].contains(n); }); })"#,
        ],
    },
    Reviewed {
        why: "Pixels, and the place of the scroll kept in the browser across a reload: `<offset> <Work Item>` or \
     `end`; that of a list is for a page loaded again, not for one that a link opens.",
        places: &[
            r#"on htmx:after:request: w === "end""#,
            r#"placeBack: n.type === "navigate""#,
            "pplace: Math.min(room, 320)",
            "pplace: h > room",
            "pplace: r.top - 12 > room",
            "pplace: r.top - 4 - Math.min(h, room)",
            r#"renew: Math.round(b.scrollLeft) + (at ? " " + at.w: "")"#,
            "rescroll: Number(v)",
            "rescroll: Number(v) > 0",
            r#"rescroll: [].slice.call(b.querySelectorAll(":scope > [data-tag-id]")).pop()"#,
            "rescroll: b.scrollLeft += Math.ceil(x)",
            r#"rescroll: v === "end""#,
            r#"rescroll: v.split(" ")[0]"#,
            r#"rescroll: v.split(" ")[1]"#,
            "rescroll: x > 0",
        ],
    },
    Reviewed {
        why: "Whether the header shows the photo whose version the server gave last to this user in this browser \
     (FR-IDN-034): a page that the browser kept from before a change shows that one. No version is \
     newer than another here: it is the same or not, and it must have its form to go into an address.",
        places: &[
            "faceKeep: h.dataset.version === face",
            "faceShow: !/^([0-9a-f]{16})?$/.test(v)",
            "faceShow: v === h.dataset.version",
        ],
    },
    Reviewed {
        why: "Milliseconds between two gestures of the user: the click that ends a drag, and the pause between \
     two keys.",
        places: &[
            "dragDone: Date.now()",
            "on click: Date.now() - dropAt < 250",
            "ptype: Date.now()",
            "ptype: n - pk.t > 500",
        ],
    },
    Reviewed {
        why: "The lists that the script may narrow (layered-architecture.md, Client layer, Lists narrowed): the \
     operators of the filter bar, the tags on the rows selected, and the tags without a column.",
        places: &[
            "bulkSync: !tags.has(i.value)",
            r#"bulkSync: g.dataset.bulkTags === "remove_tags""#,
            "fnarrow: (o.dataset.filterLabel || o.textContent.trim()).toLowerCase().indexOf(q) !== 0",
            r#"fnarrow: fel(f, "input").value.toLowerCase()"#,
            "offer: used.has(o.dataset.tagOption)",
        ],
    },
    Reviewed {
        why: "The type-ahead of the tag picker, which only moves the highlight (layered-architecture.md, Client \
     layer, Lists narrowed).",
        places: &[
            "on keydown: k.length === 1",
            "on keydown: k.toLowerCase()",
            "ptype/from: l.slice(k).concat(l.slice(0, k)).find(function(x) { return pname(x).toLowerCase().indexOf(q) === 0; })",
            "ptype: pk.q + c",
            "ptype: pk.q.length > 1",
        ],
    },
    Reviewed {
        why: "The tags that the server named, shown by their id: those its search found, and that of the column, \
     which its cards leave out (FR-KBN-040).",
        places: &[
            "showTags: a.dataset.cardTag === own",
            "tagsShow: !ids.has(i.value)",
        ],
    },
    Reviewed {
        why: "The boxes that the user ticked, and how many: the selection exists only on the page (FR-VIEW-092).",
        places: &[
            r#"bulkSync: [].some.call(w.querySelectorAll("select, [data-bulk-tags] input[type=checkbox]"), function(c) { return !c.disabled && (c.options ? c.value && c.value !== "find": c.checked); })"#,
            r#"bulkSync: d.querySelector("[data-bulk-count]").textContent = n"#,
            "bulkSync: n < l.length",
            "kindsPicked: Array.from(new Set(picked().map(function(i) { return i.dataset.bulkItem; }))).sort()",
            "pick: l.indexOf(i.value) >= 0",
            "picked: picks().filter(function(i) { return i.checked; })",
        ],
    },
    Reviewed {
        why: "The parent of a bulk edit: `find` is the entry that opens the search, and a parent found for other \
     kinds goes when the kinds that the server gave for it no longer have it.",
        places: &[
            r#"bulkSync: a.value !== "find""#,
            r#"bulkSync: x.firstElementChild.dataset.parents.split(" ").indexOf(k) < 0"#,
            r#"on change: t.value === "find""#,
            r#"on htmx:config:request: b.get("parent") === "find""#,
        ],
    },
    Reviewed {
        why: "The keys of the drafts in the browser and their parts (architecture.md, Drafts): whose, of which \
     project, Work Item and form, and on which page of the comments, of which size: 50 for a draft kept \
     before the size could be chosen.",
        places: &[
            "commentDrafts: k.slice(p.length)",
            "dkey: mine() + f.dataset.draft",
            "dkeys: i < localStorage.length",
            "dkeys: l.filter(function(k) { return k.indexOf(p) === 0; })",
            r#"draftPlace: commentDrafts().reduce(function(n, c) { var o = dread(c.k) || { }, p = Number(o.page) || 1; return n.page && n.page <= p ? n: { page: p, limit: o.limit || (p > 1 ? "50": null) }; }, { })"#,
            r"keep: /\.comment-\d+$/.test(k)",
            "keep: Number(l.textContent)",
            "keep: Number(o.page)",
            "on htmx:config:request: n.page > 1",
            r#"on storage: e.newValue.split(".")[0] === d.body.dataset.user"#,
            r#"on submit: d.body.dataset.user + "." + Date.now()"#,
            r#"prefix: page().dataset.panelUrl.split("/")[2]"#,
            "reopen: prefix(cur().w) + form",
            r"settle: /\.comment$/.test(k.f)",
            r"settle: /\.main$/.test(k.f)",
            r"settle: /comment-\d+$/.exec(k.f)[0]",
            r#"settle: Object.keys(o).some(function(n) { return n !== "page" && n !== "limit"; })"#,
            r#"settle: [].find.call(p.querySelectorAll("form[data-draft]"), function(g) { return dkey(g) === k.f; })"#,
            "settle: k.f.indexOf(prefix(u.w)) !== 0",
        ],
    },
    Reviewed {
        why: "Whether a field still has the text it was rendered with, so that only what the user changed is kept \
     as a draft and sent (FR-KBN-077, FR-KBN-078). The end of a line is written as the browser sends it.",
        places: &[
            "fill: i.selectedIndex < 0",
            r#"norm: t.replace(/\r\n?/g, "\n")"#,
            "on htmx:config:request: norm(i.value) === stored(i)",
            "settle: norm(i.value) === k.t[i.name]",
            "stored: [].find.call(o, function(x) { return x.defaultSelected; })",
            r#"texts: [].filter.call(f.elements, function(c) { return c.name && c.matches("textarea, select, input:not([type=hidden])"); })"#,
        ],
    },
    Reviewed {
        why: "The address of the page or of a section, taken from an address that the server wrote.",
        places: &[
            "here: location.pathname + location.search",
            r"itemOf: /^(.*\/workitems\/(\d+))(?:\/(?!comments)|\?|$)/.exec(u)",
            "on htmx:after:swap: u.pathname + u.search + u.hash",
            r#"openEdits: cur().u.replace(/\/workitems\/.*$/, "/comments/" + c.id)"#,
            r#"vanished: page().dataset.panelUrl.replace(/\/\d+\/panel$/, "")"#,
        ],
    },
    Reviewed {
        why: "The request and the swap of htmx: its method, its status and which part of the answer is the main \
     one.",
        places: &[
            r#"main: [].find.call((e.detail && e.detail.tasks) || [], function(i) { return i.type === "main"; })"#,
            r#"on htmx:after:request: c.request.method.toUpperCase() !== "POST""#,
            r#"on htmx:before:request: m.toUpperCase() === "GET""#,
            r#"on htmx:before:swap: k.swapSpec.style === "none""#,
            r#"on htmx:before:swap: String(c.request.method).toUpperCase() === "GET""#,
            r#"on htmx:before:swap: k.swapSpec.style === "outerHTML""#,
            "on htmx:before:swap: s >= 400",
        ],
    },
    Reviewed {
        why: "The controls that wait for the answer to a write, and what waits for the end of a drag: all of \
     them, each one once.",
        places: &[
            "dragDone: late.splice(0)",
            r#"lock: [].filter.call(s.elements, function(b) { return b.type === "submit" && !b.disabled; })"#,
            "lock: busy.get(c).slice(l.length)",
            "lock: texts(s).filter(function(i) { return !i.options && !i.readOnly; })",
            "tagsWait: tagBoxes().some(function(i) { return newest.has(i); })",
        ],
    },
    Reviewed {
        why: "A text of the server, or one that the page already shows, put in another place, with the id of the \
     Work Item or the place of a row beside it; and the day that the user gave, in its token.",
        places: &[
            r#"bulkSync: id(y + "-why").textContent = why ? why.textContent: """#,
            r#"failed: n.querySelector("[data-panel-failed-text]").textContent = m ? m.textContent: "The server could not show it. Try again.""#,
            "fput: m.innerHTML = h",
            r#"fdayadd: t.querySelector("input").value = t.querySelector(".filter-token-value").textContent = b.value"#,
            r#"fpend: a.textContent = s.field ? s.fieldLabel: """#,
            r#"fpend: b.textContent = s.op ? s.opLabel: """#,
            r#"loadPanel: " " + t.textContent.trim()"#,
            r##"loadPanel: h.textContent = "#" + c.dataset.wiid"##,
            "mark: m.textContent = text",
            "on click: t.innerHTML = k.h",
            r##"on htmx:after:swap: "#" + act.dataset.wiid + " " + t.textContent.trim()"##,
            r#"on htmx:after:swap: n.textContent += " " + i.getAttribute("aria-label")"#,
            r#"on keydown: h.form.querySelector("[data-col-status]").textContent = i.dataset.tagName + ", position " + ([].indexOf.call(l.children, i) + 1) + " of " + l.children.length"#,
            r#"on change: s.textContent = r.textContent.trim() + " " + (i.checked ? s.dataset.added: s.dataset.removed)"#,
            "on reset: t.innerHTML = s.snap",
            "refused: x.innerHTML = h",
            "say: s.textContent = t",
        ],
    },
    Reviewed {
        why: "The control that a message of the server belongs to, and whether there is a message to go to \
     (architecture.md, Error display).",
        places: &[
            r#"on submit: '[data-error-for="wiid"]'"#,
            "place: x.textContent.trim()",
            r#"resolve: [].filter.call(f.elements, function(c) { return c.name === n && c.type !== "hidden" && !c.disabled; })"#,
            "resolve: l.length === 1",
            "uncover: x.textContent.trim()",
            r#"unmark: (c.getAttribute("aria-describedby") || "").split(/\s+/).filter(function(i) { return i && i !== k.m.id; })"#,
        ],
    },
    Reviewed {
        why: "What a button does, by the name in its own attribute, and the name of a section or of a setting kept \
     in the browser. None is a value of the domain.",
        places: &[
            r#"bind: '[data-col="del"]'"#,
            r#"boardInit: sget(FOCUS) === "1""#,
            r#"boardInit: sget(k) === "1""#,
            r#"moveTo: p !== "end""#,
            r#"moveTo: p !== "start""#,
            r#"on click: '[data-col="del"]'"#,
            r#"on click: a === "add""#,
            r#"on click: a === "del""#,
            r#"on click: a === "restore""#,
            r#"on click: a === "slot""#,
            "on click: s.dataset.dialogStep !== b.dataset.dialogShow",
            r#"on reset: '[data-cancel="clear"]'"#,
            r#"reread: n === "tags" [3 times]"#,
        ],
    },
    Reviewed {
        why: "The choice that the user made, by its value: the option of the picker, the pill that is already in \
     the filter bar, the result that is ticked.",
        places: &[
            r#"fpick: ![].some.call(l.querySelectorAll("input"), function(n) { return n.name === k && n.value === v; })"#,
            "fpick: o.textContent.trim() [2 times]",
            r#"on keydown: i.value === """#,
            "on submit: [].find.call(f.elements, function(n) { return n.dataset.blockUrl && n.checked; })",
            "popen: l.find(function(x) { return x.dataset.tagOption === b.value; })",
            "ppick: v === b.value",
            "pset: l.find(function(x) { return x.dataset.tagOption === v; })",
        ],
    },
    Reviewed {
        why: "Whether the boards listed are those of the text now typed: Enter waits for the answer of the server \
     (FR-KBN-054).",
        places: &[
            "on htmx:after:swap: c.sourceElement.value !== c.sought",
            r#"on keydown: (sought.get(i) || "") === i.value"#,
        ],
    },
    Reviewed {
        why: "The owners that the user chose for a new project (FR-PRJ-029): a user found who is already among \
     them is not offered twice, and the search is asked again when it has a text. The choice exists only on \
     the page, as the boxes ticked of a bulk edit: the server gives the users found and judges the owners.",
        places: &[
            "on change: q.value.trim()",
            "owners: l.indexOf(i.value) >= 0",
        ],
    },
];

/// The templates: the file and the expression. `a INSIDE b`: the condition `a` in a part that `b` shows,
/// with a right in one of them.
pub const TEMPLATES: &[Reviewed] = &[
    Reviewed {
        why: "The place of a list, a row or a day in the page: the page shown among the others, every second row, \
     the height of the chart.",
        places: &[
            "gantt.html: loop.index0 % 2 == 1",
            "gantt.html: view.rows.len()",
            "macros.html: *n == block.page [2 times]",
        ],
    },
    Reviewed {
        why: "The entry of the navigation that is the page shown, as in `nav_project.html`: `section` is a name \
     that the page itself gives, no value of the domain.",
        places: &[
            r#"nav_account.html: section == "profile" [2 times]"#,
            r#"nav_account.html: section == "tokens" [2 times]"#,
            r#"nav_admin.html: section == "audit" [2 times]"#,
            r#"nav_admin.html: section == "projects" [2 times]"#,
            r#"nav_admin.html: section == "users" [2 times]"#,
        ],
    },
    Reviewed {
        why: "The option, the entry or the box that has the value given, so that it shows as chosen.",
        places: &[
            "fragments/board_switcher.html: current == Some(b.id.get())",
            "fragments/comment_form.html: kind == planner_domain::enums::CommentKind::Note",
            "fragments/member_add_dialog.html: role == planner_business_contracts::dto::NEW_MEMBER_FORM_ROLE",
            "fragments/member_dialog.html: role == member.role",
            "gantt.html: filters.release == Some(r.id.get())",
            "gantt.html: filters.sprint == Some(s.id.get())",
            "macros.html: size == block.limit [2 times]",
        ],
    },
    Reviewed {
        why: "Whether there is something to show: the count and the lists are those of the business layer, and \
     without any the page says so or leaves the part out.",
        places: &[
            "fragments/card_body.html: card.open_blockers > 0",
            "fragments/card_places.html: column.count > 0",
            "fragments/column_cards.html: following || !page.items.is_empty()",
            "fragments/comments.html: page.total == 0",
            "fragments/overview_my_work.html: work.overdue > 0",
            "fragments/overview_sprint.html: active.unstarted > 0",
            "fragments/wi_activity.html: lines.len() == 1",
            "fragments/wi_activity.html: lines.len() > 1",
            "fragments/wi_links.html: page.blocked_by.is_empty() && page.blocks.is_empty()",
            "fragments/wi_panel_main.html: view.open_blockers > 0",
            "fragments/wi_row_body.html: row.open_blockers > 0 [2 times]",
            "wi_detail.html: children.total == 0",
            "wi_detail.html: view.open_blockers > 0",
        ],
    },
    Reviewed {
        why: "The plural of a noun after its count.",
        places: &[
            "admin_projects.html: project.members == 1",
            "fragments/overview_sprint.html: *n != 1 [2 times]",
            "fragments/overview_totals.html: velocity.sprints != 1",
            "fragments/wi_bulk_result.html: n != 1 [2 times]",
            "fragments/wi_panel_main.html: view.open_blockers != 1",
            "fragments/wi_row_body.html: row.open_blockers != 1",
            "wi_detail.html: view.open_blockers != 1",
        ],
    },
    Reviewed {
        why: "The length of a list that the page shows whole, beside that list (FR-SPR-033, FR-VIEW-103; \
     business-outputs.md).",
        places: &[
            "fragments/planning_items.html: group.items.len()",
            "fragments/wi_bulk_result.html: result.refused.len()",
        ],
    },
    Reviewed {
        why: "How the button that edits the description opens its form, a dialog on the administration page and \
     the place of the block on the Overview page, and whether it takes the focus after a save: both are \
     given by the page or the answer that shows the block (FR-PRJ-038, FR-VIEW-115). The right to the \
     button is `can_manage_settings` of the business layer.",
        places: &[
            "fragments/project_desc.html: focus INSIDE project.can_manage_settings",
            "fragments/project_desc.html: place.in_dialog() INSIDE project.can_manage_settings",
        ],
    },
    Reviewed {
        why: "A part of the page that has a content or a button of its own: it is there when one of them is, and \
     each one inside it follows its own flag of the business layer.",
        places: &[
            "board.html: project.can_manage_settings || project.can_write",
            "fragments/comment.html: view.can_edit || view.can_delete [2 times]",
            "fragments/wi_links.html: !page.blocks.is_empty() || page.may_block",
            "fragments/wi_links.html: !page.blocks.is_empty() || page.may_block INSIDE page.blocked_by.is_empty() && page.blocks.is_empty()",
            "fragments/wi_links.html: page.blocks.is_empty() INSIDE !page.blocks.is_empty() || page.may_block",
            "wi_detail.html: page.admits_children || children.total > 0",
            "wi_detail.html: page.can_add_child INSIDE page.admits_children || children.total > 0",
            "wi_detail.html: project.can_write || detail.can_close || detail.can_reopen",
        ],
    },
    Reviewed {
        why: "The controls of one column: the flag is of the business layer (LA29), and the tag is only its name \
     and its colour.",
        places: &[
            "board.html: column.can_configure INSIDE let Some(t) = column.tag",
            "fragments/column_header.html: let Some(t) = column.tag INSIDE column.can_create",
            "fragments/column_header.html: let Some(value) = t.value INSIDE column.can_create",
        ],
    },
    Reviewed {
        why: "How a field of the drawer is edited, by a list or by a form: `section` is a part of the page, the \
     same for every Work Item, and `can_write` is the only right asked.",
        places: &[
            "fragments/wi_panel_field.html: project.can_write && section.has_form()",
            "fragments/wi_panel_field.html: project.can_write && section.has_form() && place.is_page()",
            "fragments/wi_panel_field.html: project.can_write && section.has_form() && place.is_page() INSIDE section.has_choices() && choices.is_some()",
            "fragments/wi_panel_field.html: project.can_write && section.has_form() INSIDE section.has_choices() && choices.is_some()",
            "fragments/wi_panel_field.html: section.has_choices() && choices.is_some()",
        ],
    },
    Reviewed {
        why: "A button that `can_write` or `can_manage_settings` alone gives, inside or around a part that says \
     that a list is empty or which list is shown.",
        places: &[
            "boards.html: project.can_manage_settings INSIDE let Some(why) = self.empty()",
            "boards.html: project.can_manage_settings INSIDE why",
            "fragments/wi_activity_new.html: activity.is_history() INSIDE project.can_write",
            "releases.html: project.can_write INSIDE let Some(why) = self.empty()",
            "releases.html: project.can_write INSIDE why",
            "sprints.html: project.can_write INSIDE let Some(why) = self.empty()",
            "sprints.html: project.can_write INSIDE why",
            "tags.html: project.can_write INSIDE let Some(why) = self.empty()",
            "tags.html: project.can_write INSIDE why",
            "wi_list.html: project.can_write INSIDE let Some(why) = self.empty()",
            "wi_list.html: project.can_write INSIDE why",
            "wi_list.html: rows.page.items.is_empty() INSIDE project.can_write",
        ],
    },
    Reviewed {
        why: "The colour of a badge, a heading, or which end of a link the text names; also in the list of states \
     tested by a template (`no_template_tests_a_state_or_a_kind`).",
        places: &[
            "fragments/wi_links_results.html: role == LinkRole::BlockedBy",
            r#"oauth_consent.html: view.kind.as_str() == "setup-token""#,
        ],
    },
    Reviewed {
        why: "The kinds that the business layer offers, each with its definition.",
        places: &["macros.html: kinds.contains(kind)"],
    },
    Reviewed {
        why: "The tags of a row, which only the layout of My work leaves out, whatever the Work Item (FR-VIEW-109; \
     architecture.md, Overview page): `mine` is the place of the row, not a value of the domain.",
        places: &["fragments/wi_row_body.html: !place.mine && !row.tags.is_empty()"],
    },
];

/// `planner-web/src/templates`: the file, the function and the expression.
pub const BEHIND_THE_TEMPLATES: &[Reviewed] = &[
    Reviewed {
        why: "The name of a thing that a change of the history or of the audit log gives by its id: the business \
     layer gives the names, and one it does not give no longer exists (LA30, FR-AUD-008).",
        places: &[
            "templates/activity.rs moved_column: names.boards.iter().find(|b|b.id == board)",
            "templates/activity.rs moved_column: names.columns.iter().find(|c|c.id == id)",
            "templates/activity.rs new: view.names.with_photo.contains(&comment.author.id)",
            "templates/activity.rs release: names.releases.iter().find(|r|u32::from(r.id.get()) == id)",
            "templates/activity.rs sprint: names.sprints.iter().find(|s|u32::from(s.id.get()) == id)",
            "templates/activity.rs tag_set: names.tags.iter().find(|t|u32::from(t.id.get()) == *id)",
            "templates/activity.rs user: names.users.iter().find(|user|user.id.get() == id).map_or(Part::UnknownUser(user_name(None, id)), Part::User)",
            "templates/activity.rs work_item: names.work_items.iter().find(|item|item.id.get() == id).map_or(Part::DeletedWorkItem(id), |item|Part::WorkItem { id, title: item.title.as_str(), })",
        ],
    },
    Reviewed {
        why: "The sentence that describes a change (LA30): what it says of a field, in which order its parts come, \
     which tags came and went, the commas and the plural.",
        places: &[
            "templates/activity.rs difference: !added.is_empty() || !removed.is_empty()",
            "templates/activity.rs difference: a.iter().copied().filter(|id|!b.contains(id)).collect()",
            r#"templates/activity.rs history_line: field == "desc""#,
            r#"templates/activity.rs history_lines: changes.sort_by_key(|change|match change.field() { "closeddt" => 0, FIELD_BOARD_COLUMN => 1, _ => 2, })"#,
            "templates/activity.rs links_line: i > 0",
            "templates/activity.rs links_line: ids.len() * 2",
            "templates/activity.rs tag_set: i > 0",
            "templates/activity.rs tag_set: known.len() == 1",
            "templates/activity.rs value_line: *after == AuditValue::Absent",
            "templates/activity.rs via_cli: matches!(entry.deviceid(), DeviceId::Device(_))",
            "templates/names.rs joined: at > 0",
        ],
    },
    Reviewed {
        why: "Which list or order the address of the page asks for, and whether that list has something: the total \
     is that of the business layer.",
        places: &[
            "templates/activity.rs empty: self.total > 0",
            "templates/activity.rs is_history: matches!(self.at.show, ActivityShow::History)",
            "templates/activity.rs newest_first: matches!(self.order, Some(ListOrder::Desc))",
            "templates/activity.rs shows: self.at.show == show",
            "templates/filter_bar.rs link_as: self.filter.value == value",
            "templates/pagination.rs newest_first: matches!(self.order, Some(ListOrder::Desc))",
            "templates/work_items.rs filter_state: filter.tokens.iter().filter(|token|token.field == FilterField::State).flat_map(|token|&token.values).find_map(|value|match value { FilterValue::State(state) => Some(*state), _ => None, })",
            "templates/work_items.rs states: shown == state",
        ],
    },
    Reviewed {
        why: "The numbers of the pages of a list and the offset of a load, from the total and the limit that the \
     business layer gives, and the menu of the page sizes, those that it offers and the one that it \
     applied, in ascending order (FR-PLT-025, FR-PLT-030 to FR-PLT-032, FR-PLT-039; architecture.md, \
     Pagination block): the placement table gives them to the application.",
        places: &[
            "templates/boards.rs next_offset: page.items.len()",
            "templates/boards.rs next_offset: page.offset.checked_add(shown)?",
            "templates/boards.rs next_offset: shown > 0 && next < u64::from(page.total)",
            "templates/pagination.rs beyond: last == 0",
            "templates/pagination.rs beyond: page <= 1 || page <= last",
            "templates/pagination.rs entries: n - 1",
            "templates/pagination.rs entries: n - 2",
            "templates/pagination.rs entries: n - 3",
            "templates/pagination.rs entries: n - 4",
            "templates/pagination.rs entries: n <= ENTRIES",
            "templates/pagination.rs entries: number += 1",
            "templates/pagination.rs entries: number <= n",
            "templates/pagination.rs entries: p + 1",
            "templates/pagination.rs entries: p - 1",
            "templates/pagination.rs entries: p <= 4",
            "templates/pagination.rs entries: p >= n - 3",
            "templates/pagination.rs fmt: n == 1",
            "templates/pagination.rs next: self.page + 1",
            "templates/pagination.rs next: self.page < self.pages()",
            "templates/pagination.rs page_count: total.div_ceil(if limit == 0 { 1 } else { limit })",
            "templates/pagination.rs previous: self.page - 1",
            "templates/pagination.rs previous: self.page > 1 && self.total > 0",
            "templates/pagination.rs sizes: i == 0 || sizes[i] != sizes[i - 1]",
            "templates/pagination.rs sizes: sizes.sort_unstable()",
            "templates/pagination.rs write_place: page > 1",
            "templates/pagination.rs: PAGE_SIZES.len() + 1",
        ],
    },
    Reviewed {
        why: "Pixels of the Gantt chart, from the days that the business layer gives.",
        places: &[
            "templates/gantt.rs bar_width: span.to.saturating_sub(span.from).saturating_add(1).saturating_mul(PX_PER_DAY)",
            "templates/gantt.rs chart_height: &rows.max(1)",
            "templates/gantt.rs mid: x(day).saturating_add(PX_PER_DAY / 2)",
            "templates/gantt.rs row_y: HEADER_HEIGHT.saturating_add(index.saturating_mul(ROW_HEIGHT))",
            "templates/gantt.rs x: LABEL_WIDTH.saturating_add(day.saturating_mul(PX_PER_DAY))",
        ],
    },
    Reviewed {
        why: "The colour of the text over the colour of a tag, by its luminance (architecture.md A17, WCAG 2.2).",
        places: &[
            "templates/tags.rs relative_luminance: ((c + 0.055) / 1.055).powf(2.4)",
            "templates/tags.rs relative_luminance: 0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)",
            "templates/tags.rs relative_luminance: c / 12.92",
            "templates/tags.rs relative_luminance: c <= 0.040_45",
            "templates/tags.rs relative_luminance: f64::from((color.rgb() >> shift)&0xFF) / 255.0",
            "templates/tags.rs text_color: relative_luminance(color) > LUMINANCE_THRESHOLD",
            "templates/tags.rs value_color: relative_luminance(color) >= VALUE_LUMINANCE_THRESHOLD",
        ],
    },
    Reviewed {
        why: "The message of a refusal: the row of the catalogue with its code, and how a limit is written. The \
     limits come from the constants of the domain.",
        places: &[
            "templates/messages.rs error_message: ERROR_MESSAGES.iter().filter(|(c, _, _)|*c == code)",
            "templates/messages.rs error_message: rows().find(|(_, r, _)|*r == Some(req))",
            "templates/messages.rs error_message: status >= 500",
            "templates/messages.rs field_bound: FIELD_BOUND.iter().find(|(c, m, r, _, _)|*c == code && *m == method && *r == route).map(|(_, _, _, field, message)|Bound { field, message: message.unwrap_or_else( || error_message(code, requirement, 409)), })",
            "templates/messages.rs field_messages: ProjectName::MAX - 1",
            "templates/messages.rs grouped: i > 0 && (digits.len() - i).is_multiple_of(3)",
            "templates/messages.rs lookup: entries.iter().find(|e|e.code == code && e.field == field && e.requirement == requirement).map(|e|e.text.as_ref())",
        ],
    },
    Reviewed {
        why: "What a refusal names besides its message (FR-PLT-010): nothing for a blank value, or for a limit \
     that the message already says.",
        places: &[
            r#"templates/names.rs of_field: limit.filter(|limit|!message.contains(&limit.to_string())).map(|limit|("Limit", Values::Number(limit)))"#,
            r#"templates/names.rs of_field: value.as_deref().filter(|v|!v.trim().is_empty()).map(|v|("Value", Values::Given(v)))"#,
        ],
    },
    Reviewed {
        why: "How a number of the business layer is written or drawn on the Overview page: tenths with their \
     decimal, and the place of a slice of the donut in degrees (FR-VIEW-120, FR-VIEW-121).",
        places: &[
            "templates/overview.rs fmt: f64::from(self.0) * 360.0 / 1000.0",
            "templates/overview.rs fmt: self.0 % 10",
            "templates/overview.rs fmt: self.0 / 10",
        ],
    },
    Reviewed {
        why: "The tag of the column, which its cards leave out (FR-KBN-040), by its id, for the page as it \
     loads. `showTags` in the script says it again for a card that comes later: that is accepted for its cost, \
     as architecture.md, Card tags, explains. One answer serves every column, and the server would need a \
     statement per column to know its tag.",
        places: &[
            "templates/boards.rs hides_all: tags.iter().all(|tag|self.is(tag))",
            "templates/boards.rs is: self.0 == Some(tag.id)",
        ],
    },
    Reviewed {
        why: "Whether a part of the page has something to show: the tags of the columns of a board, which the \
     business layer gives, and the input of a day, for a filter bar with a field that takes one.",
        places: &[
            "templates/boards.rs has_tag_column: board.columns.iter().any(|column|column.tag.is_some())",
            "templates/filter_bar.rs has_day: self.fields.iter().any(|field|field.literals.is_none())",
        ],
    },
    Reviewed {
        why: "A name written with a capital letter.",
        places: &["templates/boards.rs fmt: first.to_uppercase()"],
    },
    Reviewed {
        why: "The option or the box that has the stored value, and the section of the page with a name.",
        places: &[
            "templates/tags.rs color_none: self.tag.is_none_or(|t|t.color.is_none())",
            "templates/work_items.rs from_name: std::iter::once(Self::Main).chain(Self::FIELDS).chain(Self::DETAILS).find(|section|section.as_str() == name)",
            "templates/work_items.rs is_applied: tags.iter().any(|tag|tag.id == *id)",
            "templates/work_items.rs is_saved: self.saved(view) == Some(id)",
        ],
    },
    Reviewed {
        why: "A flag or an outcome of the business layer (`assignee_assignable`, `BulkEditResult::outcome`), taken \
     as it is.",
        places: &[
            "templates/work_items.rs complete: matches!(self.result.outcome(), BulkOutcome::All)",
            "templates/work_items.rs not_assignable: view.detail.assignee.as_ref().filter(|_|!view.assignee_assignable)",
        ],
    },
];
