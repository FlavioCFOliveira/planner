// planner WEBSITE script (W7). SE7: every URL is read from data-*; text is set with
// textContent and only classes and attributes are changed.
(function () {
 "use strict";
 var d = document, seq = 0, marks = new WeakMap(), last = null;
 function hdr() {
  var m = d.querySelector('meta[name="csrf-token"]');
  return { "X-CSRF-Token": m ? m.content : "" };
 }

 // Error display (architecture.md A18): field messages move next to their controls
 function errs() { return d.getElementById("errors"); }
 // The error area of a request: that of the step of the form dialog that holds its source
 // (FR-KBN-067), that of the bulk edit (FR-VIEW-102), that of the open drawer that holds it, that of its section of the item page
 // (FR-VIEW-075), else #errors
 function box(n) {
  var p = n && n.closest && n.closest("[data-dialog-step], [data-wi-bulk]"), w = panel();
  p = p && p.querySelector("[data-error-box]");
  if (p) return p;
  if (page() && n && page().contains(n)) return near(n);
  return (w && n && !closing && w.contains(n) && w.querySelector(":scope > [data-error-box]")) || errs();
 }
 // The error area of the section, the comment or the form of the item page that holds n, made when it is
 // first needed; that of the header is #errors, right above it
 function near(n) {
  var m = modalOf(n), b,
   s = (m ? m.parentElement : n).closest("[data-form-slot], [data-panel-section], .wi-activity-new, .wi-activity-list > li, [data-item-part]");
  if (!s || s.id === "wi-page-header") return errs();
  b = s.querySelector(":scope > [data-error-box]");
  if (!b) {
   b = d.createElement("div");
   b.setAttribute("data-error-box", "");
   b.tabIndex = -1;
   if (s.matches(".wi-panel-field")) s.append(b); else s.prepend(b);
  }
  return b;
 }
 function main(e) { return [].find.call((e.detail && e.detail.tasks) || [], function (i) { return i.type === "main"; }); }
 function formOf(s) { return s ? (s.tagName === "FORM" ? s : s.form || null) : null; }
 function scopeOf(e) { return e ? e.closest("[data-error-scope]") || e : null; }
 function val(c) { return c.type === "checkbox" || c.type === "radio" ? c.checked : c.value; }
 function go(t) { t.focus({ preventScroll: true }); t.scrollIntoView({ block: "center" }); }
 function unmark(c) {
  var k = marks.get(c), ids, g;
  if (!k) return;
  marks.delete(c);
  c.classList.remove("is-invalid");
  c.removeAttribute("aria-invalid");
  k.m.remove();
  ids = (c.getAttribute("aria-describedby") || "").split(/\s+/).filter(function (i) { return i && i !== k.m.id; });
  if (ids.length) c.setAttribute("aria-describedby", ids.join(" "));
  else c.removeAttribute("aria-describedby");
  g = c.closest(".input-group");
  if (g && !g.querySelector(".is-invalid")) g.classList.remove("has-validation");
 }
 function mark(c, text, code) {
  var m = d.createElement("div"), g = c.closest(".input-group"), p = c.parentElement,
   b = c.id || "planner-field-" + (++seq), id = b + "-error", ids;
  unmark(c);
  while (d.getElementById(id)) id = b + "-error-" + (++seq);
  m.className = "invalid-feedback d-block";
  m.id = id;
  m.textContent = text;
  if (code) m.setAttribute("data-code", code);
  c.classList.add("is-invalid");
  c.setAttribute("aria-invalid", "true");
  ids = c.getAttribute("aria-describedby");
  c.setAttribute("aria-describedby", ids ? ids + " " + id : id);
  if (g) { g.classList.add("has-validation"); g.appendChild(m); }
  else if (p && p.classList.contains("d-flex")) p.after(m);
  else c.after(m);
  marks.set(c, { m: m, v: val(c) });
 }
 function clear(f, src) {
  var s = scopeOf(f), l = page() ? [].slice.call(page().querySelectorAll("[data-error-box]")) : [box(f || src)];
  [errs()].concat(l).forEach(function (x) { if (x) x.replaceChildren(); });
  if (s) [].forEach.call(s.querySelectorAll(".is-invalid"), unmark);
  if (f) [].forEach.call(f.elements, unmark);
 }
 // Field to control: anchor in the scope, else the single named control, else the source
 function resolve(n, f, src, s) {
  var a = s && s.querySelector('[data-error-for~="' + CSS.escape(n) + '"]'), l;
  if (a) return a;
  if (f) {
   l = [].filter.call(f.elements, function (c) { return c.name === n && c.type !== "hidden" && !c.disabled; });
   return l.length === 1 ? l[0] : null;
  }
  return src && src.name === n && src.matches("input, select, textarea") ? src : null;
 }
 function place(f, src, back) {
  var x = box(f || src), a = x && x.querySelector(".alert"), s, l, t;
  if (!x) return;
  // The drawer closes: its controls go with it, so every entry stays in #errors
  if (x === errs() && panel() && panel().contains(f || src)) f = src = back = null;
  s = scopeOf(f || src);
  if (a && s) {
   l = a.querySelectorAll("li[data-field]");
   [].forEach.call(l, function (i) {
    var c = resolve(i.dataset.field, f, src, s), m = i.querySelector(".message");
    if (!c) return;
    mark(c, (m || i).textContent, i.dataset.code);
    i.remove();
   });
   if (l.length && !a.querySelector("li[data-field]")) a.remove();
  }
  last = { s: s, b: back || src };
  // Without a form the scope is the control itself, as with the selects of the drawer
  t = x.firstElementChild || x.textContent.trim() ? x : s && (s.matches(".is-invalid") ? s : s.querySelector(".is-invalid"));
  go(t || x);
 }
 // A refusal of a form dialog goes to the error area of the dialog, which stays open with what
 // was entered in it (FR-KBN-067), and one of the drawer to that of the drawer (FR-KBN-076)
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx, x, k;
  if (!c || !c.response || c.response.status < 400) return;
  x = box(c.sourceElement);
  if (!x || x === errs()) return;
  k = main(e);
  if (k) k.target = x;
 });
 // An alert outside the dialog m would be covered by it: the dialog closes, then the alert x takes
 // the focus
 function uncover(m, x) {
  if (!m || m.contains(x) || !m.classList.contains("show") || !(x.firstElementChild || x.textContent.trim())) return;
  m.addEventListener("hidden.bs.modal", function () { go(x); }, { once: true });
  hide(m);
 }
 // So does a request of a form dialog, of the drawer or of the item page that got no answer: htmx then
 // swaps nothing
 d.addEventListener("htmx:error", function (e) {
  var c = e.detail && e.detail.ctx, src = c && c.sourceElement, x = src && box(src), m, t;
  if (!x || c.card || c.text !== undefined || (x === errs() && !sent.has(c) && !(page() && page().contains(src)))) return;
  m = modalOf(src);
  t = ((m || src.closest("[data-wi-bulk]") || src).querySelector("[data-no-answer]")) || (area() && area().querySelector(":scope > [data-no-answer]"));
  if (!t) return;
  t = t.content.cloneNode(true);
  if (c.request.method === "GET") t.querySelector(".alert-description").textContent = "Check your connection and try again.";
  x.replaceChildren(t);
  if (c.quiet) return;
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
  uncover(m, x);
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, t, src;
  if (!c || !c.response || c.response.status < 400) return;
  t = typeof c.target === "string" ? d.querySelector(c.target) : c.target;
  if (!t || t !== errs() || c.quiet) return;
  src = c.sourceElement;
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
  // FR-PLT-018: a field message stays in the open confirm dialog; an alert the dialog would
  // cover closes it, then takes the focus. A form dialog holds its own alert and stays
  uncover(modalOf(src), box(src));
 });
 d.addEventListener("htmx:before:request", function (e) {
  var c = e.detail && e.detail.ctx, m = c && c.request && c.request.method, k;
  if (!m || m.toUpperCase() === "GET") return;
  rev++;
  clear(formOf(c.sourceElement), c.sourceElement);
  // a write of the drawer can change the columns that hold its Work Item
  k = sent.get(c);
  if (k) live.add(c);
  if (k && page()) say("");
  if (k && k.w) unsure(k.w);
  lock(c);
 });
 // The confirm control of a form or a dialog is disabled while its write runs, so a double click or
 // Enter sends one request, and enabled again when the write is refused or gets no answer; it stays
 // disabled while the page of an HX-Redirect loads. hx-disable would need a selector per form,
 // since the button can sit outside its form (form="..."), which form.elements covers. The text of
 // a form with a draft is read-only meanwhile: nothing is typed that the answer would replace
 // (FR-KBN-078), and unlike a disabled field it keeps the focus and stays readable
 var busy = new Map();
 function lock(c) {
  var s = c.sourceElement, l;
  if (!modalOf(s) && !s.matches("form")) return;
  l = s.matches("form") ? [].filter.call(s.elements, function (b) { return b.type === "submit" && !b.disabled; }) : [s];
  busy.set(c, dkey(s) ? l.concat(texts(s).filter(function (i) { return !i.options && !i.readOnly; })) : l);
  l.forEach(function (b) {
   // Bootstrap closes the dialog later in this same click, and not for a disabled button
   if (b.hasAttribute("data-bs-dismiss")) setTimeout(function () { b.disabled = busy.has(c); });
   else b.disabled = true;
  });
  busy.get(c).slice(l.length).forEach(function (i) { i.readOnly = true; });
 }
 function unlock(c) {
  (busy.get(c) || []).forEach(function (b) { if (b.readOnly) b.readOnly = false; else b.disabled = false; });
  busy.delete(c);
 }
 d.addEventListener("htmx:finally:request", function (e) {
  var c = e.detail && e.detail.ctx;
  if (c && !c.keepIndicators) unlock(c);
 });
 // A page that the browser keeps to come back to does not keep the button disabled
 window.addEventListener("pagehide", function () { Array.from(busy.keys()).forEach(unlock); });
 function edited(e) {
  var c = e.target, k = marks.get(c);
  if (k && val(c) !== k.v) unmark(c);
 }
 d.addEventListener("input", edited);
 d.addEventListener("change", edited);
 // Closing the alert: back to the first invalid control, else the sender, else its error area
 d.addEventListener("close.bs.alert", function (e) {
  var x = e.target.closest("#errors, [data-error-box]"), t = last && last.s && last.s.isConnected && last.s.querySelector(".is-invalid"),
   b = last && last.b;
  if (!x) return;
  if (t) return go(t);
  if (b && b.isConnected && !b.disabled) { b.focus(); if (d.activeElement === b) return; }
  x.focus();
 });

 // ---- Board page (architecture.md, Board page; FR-KBN-040…058). DOM contract:
 // board-dom-contract.md. div.board[data-project][data-board-id];
 // section.board-column[data-column-id] (data-tag-id on tag columns, data-place-url: owner) holding
 // header.board-column-header and ul.board-cards; a card is a direct child li[data-wiid] of
 // ul.board-cards (its inner .planner-card-body also carries data-wiid, the out-of-band target
 // of drawer edits, so every card query below is ":scope >" or CARD).
 // The Work Item list (FR-VIEW-058 to FR-VIEW-061) has the same drawer: its rows, li[data-wiid] of ul.wi-rows in
 // section[data-wi-list][data-project], are cards here, in the one group that the list is; "board"
 // and "card" below stand for the list and its rows too, unless a comment says otherwise. host():
 // the board or the list of the page; groupOf(): the column of a card, or the list.
 // Every other list (FR-SPR-047, FR-REL-032, FR-TAG-025, FR-ACC-031, FR-PRJ-028, FR-PRJ-034, FR-IDN-038,
 // FR-AUD-027, FR-KBN-088, FR-AUTH-073), section[data-plan-list], has the same rows without a drawer:
 // PLAN, li[data-plan-row], each opening its item page, or what its button [data-row-edit] opens when it
 // has no page, or nothing without either. LISTS: all the lists
 var PLAN = "[data-plan-list] > .wi-rows > [data-plan-row]", LISTS = "[data-wi-list], [data-plan-list]";
 var CARD = ":is(.board-cards, .wi-rows) > [data-wiid]", FOCUS = "planner.board.focus", drag = null, dropAt = 0,
  mem = {}, act = null, closing = false;
 // Card moves. moves: the last one sent of each Work Item, a number of rev; late: what to do once no
 // drag is in progress; gone: the Work Items deleted in the drawer
 var moves = new Map(), late = [], gone = new Set();
 // Writes of the drawer (FR-KBN-079). sent: the Work Item w of each, by its htmx context; live:
 // those running; dirty: the Work Items changed since the board was last brought up to date; rev:
 // counts the writes of the page; moving: the board's own requests that run
 var sent = new WeakMap(), live = new Set(), dirty = new Set(), rev = 0, moving = 0;
 // Storage failures: localStorage may throw (SecurityError) or refuse a write
 // (QuotaExceededError); the state is then kept for the page only (FR-KBN-045, FR-KBN-046)
 function host() { return d.querySelector(".board, " + LISTS); }
 function groupOf(c) { return c.closest(".board-column, " + LISTS); }
 function sget(k) {
  if (k in mem) return mem[k];
  try { return localStorage.getItem(k); } catch (x) { return null; }
 }
 function sset(k, on) {
  mem[k] = on ? "1" : null;
  try {
   if (on) localStorage.setItem(k, "1"); else localStorage.removeItem(k);
   delete mem[k];
  } catch (x) { /* kept in mem */ }
 }
 // The headers htmx sends: a refusal is then the error fragment, not a page, and a session that
 // ended is answered with HX-Redirect to the address shown (web-api.md W7)
 function send(u, m, b) {
  var h = hdr();
  h["HX-Request"] = "true";
  h["HX-Current-URL"] = location.href;
  clear(null);
  rev++;
  moving++;
  return fetch(u, { method: m, body: b, headers: h, credentials: "same-origin" }).finally(function () {
   moving--;
   setTimeout(refresh);
  });
 }
 // A read for the script itself, answered as to htmx; good: neither refused nor sent to the login
 function get(u) {
  return fetch(u, { headers: { "HX-Request": "true", "HX-Current-URL": location.href }, credentials: "same-origin", cache: "no-store" });
 }
 function good(r) { return r.ok && !r.headers.get("HX-Redirect"); }
 function parse(h) { return new DOMParser().parseFromString(h, "text/html"); }
 // W7 Refusals; every entry stays in the alert (no form). b: the control that takes the focus when
 // the alert is closed
 function refused(r, b) {
  var u = r.headers.get("HX-Redirect");
  if (u) { location.href = u; return; }
  return r.text().then(function (h) {
   var x = errs();
   if (x) { x.innerHTML = h; place(null, null, b); }
  });
 }
 // One drag at a time, card, column or row of a board form: {item, from, next, x: cancelled by Esc}
 function dragStart(e) {
  drag = { item: e.item, from: e.from, next: e.item.nextElementSibling, x: false };
  d.body.classList.add("is-dragging");
 }
 function dragDone() {
  var x = !!(drag && drag.x);
  drag = null;
  dropAt = Date.now();
  d.body.classList.remove("is-dragging", "is-drag-cancelled");
  // What waited for the end of the drag, once its own request, if any, is sent
  setTimeout(function () { if (!drag) late.splice(0).forEach(function (g) { g(); }); refresh(); });
  return x;
 }
 function moved() { return !(drag && drag.x); }
 function back(s) { s.from.insertBefore(s.item, s.next && s.next.parentNode === s.from ? s.next : null); }
 // Offset of a column load (architecture.md, Board page; FR-KBN-050, FR-PLT-033): the cards of a
 // list change after its pager item was rendered, so the offset sent is the number of cards the
 // server is known to have at the top of the column. A card marked data-unsure is not counted:
 // the page cannot know that the server still has it at that place. Too low an offset only
 // repeats cards, which merge() drops; too high a one would skip some
 function unsure(w) {
  d.querySelectorAll(CARD + '[data-wiid="' + CSS.escape(w) + '"]').forEach(function (c) { c.setAttribute("data-unsure", ""); });
 }
 function pagerOf(s) { return s && s.closest ? s.closest(".board-cards > .pager") : null; }
 function counted(l) {
  return [].filter.call(l.children, function (c) {
   return c.matches("[data-wiid]:not([data-unsure], .sortable-fallback)") && !(drag && drag.item === c);
  }).length;
 }
 // Tags of a card (FR-KBN-040; architecture.md, Board page, Card tags): a card in a tag column
 // hides the tag of that column. A column load and the out-of-band body of a drawer write come
 // with every tag shown, and are completed here before their swap; the answer to a move does not
 function tagOf(n) {
  var c = n && n.closest(".board-column");
  return (c && c.dataset.tagId) || "";
 }
 // The list a card belongs to: the one it came from while it is held in a drag
 function home(c) { return drag && drag.item === c ? drag.from : c; }
 function showTags(r, own) {
  r.querySelectorAll(".board-card-tags").forEach(function (g) {
   var any = false;
   g.querySelectorAll("[data-card-tag]").forEach(function (a) {
    a.hidden = a.dataset.cardTag === own;
    if (!a.hidden) any = true;
   });
   g.hidden = !any;
  });
 }
 // The answer l to a move or a reorder of the card of w (FR-KBN-007, FR-KBN-015, FR-KBN-043). The card
 // stays where the user put it until then; undo: puts it back, refused; by: takes the focus when the
 // alert is closed. 204: the change is stored, and only the board itself can tell the order. Without
 // an answer it may be stored too
 function told(w, l, undo, by) {
  var n = rev;
  moves.set(w, n);
  l.then(function (r) {
   if (!good(r)) { undo(); return refused(r, by); }
   return (r.status === 204 ? Promise.reject() : r.text()).then(function (h) { landed(w, parse(h), n); }, function () { dirty.add(w); refresh(); });
  }, function () { undo(); dirty.add(w); });
 }
 // The card of the Work Item w is where the user dropped it until the server answers with where its
 // cards are now (FR-KBN-004 to FR-KBN-006, FR-KBN-019, BR-KBN-003) and with the counts and WIP state
 // of the columns (FR-KBN-035, FR-KBN-037), under the filter of the page; the board then shows
 // that, and nothing is worked out here. y: the answer; n: the number of the move. The board is
 // read again too, once every write has ended: the answer tells of this card alone, and someone else
 // may have changed the others
 function landed(w, y, n) {
  var b = d.querySelector(".board"), f = d.activeElement && d.activeElement.closest(CARD);
  if (drag) { late.push(function () { landed(w, y, n); }); return; }
  dirty.add(w);
  if (moves.get(w) !== n) { refresh(); return; } // the answer to its last move tells
  moves.delete(w);
  f = f && f.dataset.wiid === w ? where(f) : null;
  if (act && act.dataset.wiid === w && act.isConnected) at = where(act);
  y.querySelectorAll("[data-card-places] > [data-column-id]").forEach(function (p) {
   var c = b.querySelector(':scope > [data-column-id="' + CSS.escape(p.dataset.columnId) + '"]');
   if (!c) return;
   c.querySelector("[data-column-count]").replaceWith(p.querySelector("[data-column-count]"));
   c.classList.toggle("is-wip-exceeded", p.classList.contains("is-wip-exceeded"));
   put(w, c.querySelector(":scope > .board-cards"), p.querySelector(":scope > [data-after]"));
   ends(c.querySelector(":scope > .board-cards"), p.querySelector(":scope > [data-column-end]"));
  });
  follow();
  if (f && (!d.activeElement || d.activeElement === d.body)) seat(f).focus({ preventScroll: true });
  refresh();
 }
 // The card of w in the list l as the server gives it in p: none, or right after the card
 // data-after, else first. After a card that is not loaded, it is not either: the next load brings
 // it. The element on the board stays, with the focus and the drawer that belong to it
 function put(w, l, p) {
  var own = [].filter.call(l.children, function (c) { return c.matches("[data-wiid]") && c.dataset.wiid === w; }),
   n = p && p.querySelector(":scope > [data-wiid]"), k = own.indexOf(act) < 0 ? own[0] : act, a = null, rest = l.querySelector(":scope > .pager");
  if (n && p.dataset.after) a = l.querySelector(':scope > [data-wiid="' + CSS.escape(p.dataset.after) + '"]');
  if (n && p.dataset.after && !a && rest) n = null;
  own.forEach(function (c) { if (!n || c !== k) c.remove(); });
  if (!n) return;
  if (k) {
   k.querySelector(":scope > .planner-card-body").replaceWith(n.querySelector(":scope > .planner-card-body"));
   k.setAttribute("aria-labelledby", n.getAttribute("aria-labelledby"));
  } else k = n;
  if (a) { if (a.nextElementSibling !== k) a.after(k); }
  else if (!p.dataset.after) { if (l.firstElementChild !== k) l.prepend(k); }
  else l.insertBefore(k, l.querySelector(":scope > .board-cards-end"));
  // The server has it right after a card it is known to have there
  if (!p.dataset.after || (a && !a.hasAttribute("data-unsure"))) k.removeAttribute("data-unsure");
 }
 // The line that ends the list l when no more cards follow, as in the list p of the server
 function ends(l, p) {
  var e = l.querySelector(":scope > .board-cards-end"), n = p.querySelector(":scope > .board-cards-end");
  if (l.querySelector(":scope > .pager") || !e === !n) return;
  if (e) e.remove(); else l.append(n);
 }
 d.addEventListener("htmx:before:swap", function (e) {
  (e.detail && e.detail.tasks || []).forEach(function (k) {
   var c = k.type === "oob" && k.target.closest ? k.target.closest(CARD) : null;
   if (c) showTags(k.fragment, tagOf(home(c)));
  });
 });
 // Leaves out of the loaded fragment r the cards that the list l already holds, which the server
 // thereby confirms. A load that neither adds nor confirms a card marks its new pager item
 // data-static: that one keeps the offset the server gave, so a column always advances
 function merge(l, r) {
  var has = new Map(), news = false, i = drag && drag.item, p;
  [].forEach.call(l.children, function (c) {
   if (c !== i && c.matches("[data-wiid]:not(.sortable-fallback)")) has.set(c.dataset.wiid, c);
  });
  // a card held in a drag belongs to the list it came from until it is dropped
  if (i && drag.from === l) has.set(i.dataset.wiid, i);
  [].slice.call(r.children).forEach(function (n) {
   var c;
   if (!n.matches("[data-wiid]")) return;
   c = has.get(n.dataset.wiid);
   if (!c) { news = true; return; }
   n.remove();
   if (c.hasAttribute("data-unsure")) { c.removeAttribute("data-unsure"); news = true; }
  });
  p = r.querySelector(".pager");
  if (!news && p) p.setAttribute("data-static", "");
 }
 d.addEventListener("htmx:config:request", function (e) {
  var c = e.detail && e.detail.ctx, p = pagerOf(c && c.sourceElement);
  if (p && !p.hasAttribute("data-static")) c.request.body.set("offset", String(counted(p.parentElement)));
 });
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx, p = pagerOf(c && c.sourceElement), k;
  if (!p || !c.response || c.response.status >= 400) return;
  k = main(e);
  if (!k) return;
  merge(p.parentElement, k.fragment);
  showTags(k.fragment, tagOf(p));
 });
 function end(e) {
  var s = drag, f = e.from, t = e.to, b = new URLSearchParams(), u, m = "POST", w = e.item.dataset.wiid, l, i;
  // Not moved: the card is back in f, with the tags of f if a drawer write changed it meanwhile
  function undo() { back(s); showTags(s.item, tagOf(s.item)); }
  if (dragDone() || !s) return; // FR-KBN-051: a drag cancelled by Esc sends nothing
  if (f === t) {
   if (e.oldIndex === e.newIndex) return;
   t.querySelectorAll(":scope > [data-wiid]").forEach(function (c) { b.append("wiid", c.dataset.wiid); });
   u = t.dataset.orderUrl; m = "PUT";
  } else {
   b.append("wiid", w);
   b.append("from", f.dataset.columnId);
   b.append("to", t.dataset.columnId);
   // FR-KBN-026: the neighbour among t's cards, skipping other copies of this wiid
   l = [].filter.call(t.children, function (c) {
    return c === e.item || (c.matches("[data-wiid]") && c.dataset.wiid !== w);
   });
   i = l.indexOf(e.item);
   if (l[i + 1]) { b.append("anchor", l[i + 1].dataset.wiid); b.append("place", "before"); }
   else if (i > 0) { b.append("anchor", l[i - 1].dataset.wiid); b.append("place", "after"); }
   u = t.dataset.moveUrl;
   unsure(w);
  }
  told(w, send(u, m, b), undo, s.item);
 }
 function columns(b) { return [].slice.call(b.querySelectorAll(":scope > .board-column")); }
 // Gives the board the columns ids of the server, in that order: a column it no longer has goes, and
 // each of the others keeps its element, its scroll and the focus in it. False when the page has not
 // exactly these columns, so that the rest of the board has to be read again
 function arrange(ids) {
  var b = d.querySelector(".board"), f = d.activeElement, all = true, next;
  columns(b).forEach(function (c) { if (ids.indexOf(c.dataset.columnId) < 0) { c.remove(); all = false; } });
  next = columns(b)[0] || null;
  ids.forEach(function (id) {
   var c = columns(b).find(function (x) { return x.dataset.columnId === id; }), l, top;
   if (!c) { all = false; return; }
   if (c === next) { next = c.nextElementSibling; return; }
   l = c.querySelector(":scope > .board-cards"); top = l.scrollTop;
   b.insertBefore(c, next);
   l.scrollTop = top;
  });
  if (f && f !== d.activeElement && f.isConnected) f.focus({ preventScroll: true });
  return all;
 }
 // Column drag (FR-KBN-047, FR-KBN-070): the owner's PUT of the place of the dragged column alone,
 // immediately before the tag column on its right, else after the one on its left. The column stays where it was
 // dropped until the server answers with the columns of the board in their order, which the page then
 // takes; a later drag has the last word. When the columns are not those of the page, the
 // cards of the others changed too, and the board is read again
 var colMove = 0;
 function colEnd(e) {
  var s = drag, c = e.item, n = c.nextElementSibling, p = c.previousElementSibling, f = new URLSearchParams(), k, m;
  if (dragDone() || !s || e.oldIndex === e.newIndex) return;
  if (n && n.matches("[data-place-url]")) { f.append("anchor", n.dataset.columnId); f.append("place", "before"); }
  else if (p && p.matches("[data-place-url]")) { f.append("anchor", p.dataset.columnId); f.append("place", "after"); }
  else return back(s);
  k = send(c.dataset.placeUrl, "PUT", f);
  m = colMove = rev;
  k.then(function (r) {
   if (good(r)) return r.text().then(function (h) { ordered(parse(h), m); }, function () { dirty.add(""); refresh(); });
   back(s);
   return refused(r, c.querySelector('.board-column-header [data-bs-toggle="dropdown"]'));
  }, function () { back(s); dirty.add(""); });
 }
 function ordered(y, n) {
  if (drag) { late.push(function () { ordered(y, n); }); return; }
  if (colMove === n && !arrange([].map.call(y.querySelectorAll("[data-column-order] > [data-column-id]"), function (c) { return c.dataset.columnId; }))) dirty.add("");
  if (rev !== n) dirty.add("");
  refresh();
 }
 // data-move-url only when can_move (LA29); data-place-url only with can_configure (FR-KBN-047)
 function bind(r) {
  var l, b;
  if (!r.querySelectorAll || !window.Sortable) return;
  l = [].slice.call(r.querySelectorAll("[data-move-url]"));
  if (r.matches && r.matches("[data-move-url]")) l.push(r);
  l.forEach(function (c) {
   if (!Sortable.get(c)) Sortable.create(c, { group: c.dataset.moveUrl, draggable: ">[data-wiid]",
    filter: "a, button, input, .no-drag", preventOnFilter: false, forceFallback: true,
    fallbackTolerance: 3, delay: 100, delayOnTouchOnly: true, animation: 200, ghostClass: "is-ghost",
    onStart: dragStart, onMove: moved, onEnd: end });
  });
  b = r.matches && r.matches(".board") ? r : r.querySelector(".board");
  if (b && b.querySelector(":scope > [data-place-url]") && !Sortable.get(b)) Sortable.create(b, { draggable: ".board-column[data-place-url]",
   handle: ".board-column-header", filter: "button, a, input", preventOnFilter: false,
   forceFallback: true, delay: 100, delayOnTouchOnly: true, animation: 200, ghostClass: "is-ghost",
   onStart: dragStart,
   // open and closed never move, and nothing is placed before open or after closed
   onMove: function (e) {
    return moved() && (!e.related || e.related === e.to || e.related.matches(".board-column[data-place-url]"));
   },
   onEnd: colEnd });
  // The column list of a board form: it changes the order of the fields and sends nothing. The
  // whole row is the handle, but for Remove; Sortable scrolls the dialog near its edges
  r.querySelectorAll("[data-tag-cols]").forEach(function (l) {
   if (!Sortable.get(l)) Sortable.create(l, { draggable: "li", filter: '[data-col="del"]',
    preventOnFilter: false, forceFallback: true, fallbackTolerance: 3, delay: 100,
    delayOnTouchOnly: true, animation: 200, ghostClass: "is-ghost",
    onStart: rowStart, onMove: moved, onEnd: rowEnd });
  });
 }
 // The drag image is a copy of the row inside the list: its field is not one of the form
 function rowStart(e) {
  var i = e.from.querySelector(":scope > .sortable-fallback input");
  if (i) i.disabled = true;
  dragStart(e);
 }
 // A row that moves loses the focus, and without it in the dialog Esc would not close it
 function rowEnd(e) {
  dragDone();
  e.item.querySelector("[data-col-handle]").focus({ preventScroll: true });
 }
 // The same order with the keyboard: Up and Down on the handle of a row, its new place announced
 d.addEventListener("keydown", function (e) {
  var h = e.target.closest && e.target.closest("[data-col-handle]"), up = e.key === "ArrowUp", i, l, n;
  if (!h || (!up && e.key !== "ArrowDown") || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
  e.preventDefault();
  i = h.closest("li"); l = i.parentElement; n = up ? i.previousElementSibling : i.nextElementSibling;
  if (drag || !n) return;
  if (up) n.before(i); else n.after(i);
  h.focus({ preventScroll: true });
  i.scrollIntoView({ block: "nearest" });
  h.form.querySelector("[data-col-status]").textContent =
   i.dataset.tagName + ", position " + ([].indexOf.call(l.children, i) + 1) + " of " + l.children.length;
 });
 // Esc during a drag (FR-KBN-051): forceFallback drags with pointer events, so keydown reaches
 // the page; the element goes back, the drag image hides, onMove refuses every place until the
 // drag ends, and onEnd sends nothing. Taken on its way down, so that neither the drawer nor the
 // dialog that holds the list closes, also when Esc is pressed again before the button is released
 d.addEventListener("keydown", function (e) {
  if (e.key !== "Escape" || !drag) return;
  e.preventDefault();
  e.stopPropagation();
  if (drag.x) return;
  drag.x = true;
  back(drag);
  d.body.classList.add("is-drag-cancelled");
 }, true);

 // Icons and labels of the board toggles: the .ti span swaps its icon class
 function swap(b, on, a, z) {
  var i = b.querySelector(".ti");
  if (i) { i.classList.toggle(a, on); i.classList.toggle(z, !on); }
  if (b.dataset.labelOn && b.dataset.labelOff) b.setAttribute("aria-label", on ? b.dataset.labelOn : b.dataset.labelOff);
 }
 // The board, or the list (FR-VIEW-051), fills the window below its top: --board-top is its distance
 // from the page top
 function fit() {
  var b = host(), v;
  if (!b) return;
  v = Math.max(0, Math.round(b.getBoundingClientRect().top + window.scrollY)) + "px";
  if (b.style.getPropertyValue("--board-top") !== v) b.style.setProperty("--board-top", v);
 }
 // That distance follows every element above the board: an alert that opens or closes, the filter
 // bar that wraps, the navigation that focus mode hides. Only the elements before the board and
 // before its ancestors are observed: their size does not depend on the board's, so no loop
 function watchTop(b) {
  var o = new ResizeObserver(fit), n, p;
  for (n = b; n && n !== d.body; n = n.parentElement)
   for (p = n.previousElementSibling; p; p = p.previousElementSibling) o.observe(p);
 }
 // The horizontal place of the board across the reload that follows a change of its columns, in
 // sessionStorage, read once: planner.board.<project>.<board id>.scroll = the offset, or "end"
 // for the last tag column, which Create list has just added. The focus, lost with the page,
 // goes to Configure, or to the menu of the new column; an offset followed by a Work Item (a board
 // refresh, FR-KBN-079) gives it to the card of that Work Item
 function rkey(b) {
  return b && b.dataset.project && b.dataset.boardId ?
   "planner.board." + b.dataset.project + "." + b.dataset.boardId + ".scroll" : null;
 }
 d.addEventListener("htmx:after:request", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.sourceElement, w = s && s.dataset && s.dataset.boardReload,
   b = d.querySelector(".board"), k = rkey(b);
  if (!w || !k || !c.hx || !c.hx.redirect) return;
  try { sessionStorage.setItem(k, w === "end" ? w : String(Math.round(b.scrollLeft))); } catch (x) { /* the board starts at its first column */ }
 });
 function rescroll(b) {
  var k = rkey(b), v = null, l, x, t, w;
  if (!k) return;
  try { v = sessionStorage.getItem(k); sessionStorage.removeItem(k); } catch (y) { /* as above */ }
  if (v === null) return;
  w = v.split(" ")[1];
  v = v.split(" ")[0];
  l = v === "end" ? [].slice.call(b.querySelectorAll(":scope > [data-tag-id]")).pop() : null;
  if (l) {
   x = l.getBoundingClientRect().right - b.getBoundingClientRect().right;
   if (x > 0) b.scrollLeft += Math.ceil(x);
  } else if (Number(v) > 0) b.scrollLeft = Number(v);
  if (w) { sit(seat({ w: w, col: "", i: 0 })); return; }
  t = l ? l.querySelector('.board-column-header [data-bs-toggle="dropdown"]') : d.querySelector("[data-board-configure]");
  if (t) t.focus({ preventScroll: true });
 }
 // Collapse (FR-KBN-045): planner.board.<project>.<board id>.<column id>.collapsed = "1"
 function ckey(c) {
  var b = c.closest(".board");
  return b && b.dataset.project && b.dataset.boardId ?
   "planner.board." + b.dataset.project + "." + b.dataset.boardId + "." + c.dataset.columnId + ".collapsed" : null;
 }
 function collapse(c, on) {
  var t = c.querySelector("[data-column-collapse]");
  c.classList.toggle("is-collapsed", on);
  if (t) { t.setAttribute("aria-expanded", on ? "false" : "true"); swap(t, on, "ti-chevron-right", "ti-chevron-down"); }
 }
 // Focus mode (FR-KBN-046): body.board-focus, planner.board.focus = "1"
 function focusMode(on) {
  d.body.classList.toggle("board-focus", on);
  d.querySelectorAll("[data-board-focus]").forEach(function (b) {
   b.setAttribute("aria-pressed", on ? "true" : "false");
   swap(b, on, "ti-minimize", "ti-maximize");
  });
  fit();
 }
 function boardInit() {
  var b = host();
  d.querySelectorAll(".board > .board-column[data-column-id]").forEach(function (c) {
   var k = ckey(c);
   if (k && sget(k) === "1") collapse(c, true);
  });
  if (d.querySelector("[data-board-focus]")) focusMode(sget(FOCUS) === "1");
  d.querySelectorAll("[data-filter-bar]").forEach(fs);
  fit();
  if (b) { watchTop(b); rescroll(b); }
 }
 window.addEventListener("resize", fit);
 // FR-KBN-037: the colour of the column follows the header that a WIP limit change swaps in
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.sourceElement, l = s && s.closest && s.closest(".board-column");
  if (!l || !c.response || c.response.status >= 400) return;
  l.classList.toggle("is-wip-exceeded", !!l.querySelector("[data-column-count].text-danger"));
  // The form stays in its dialog: the value just saved is the one its Cancel gives back
  if (s.matches("form")) l.querySelectorAll('[name="wip_limit"]').forEach(function (i) { i.defaultValue = i.value; });
 });

 // Move to start / Move to end (FR-KBN-043): the card goes where the answer says it is, as after a
 // drag to another column
 function moveTo(b) {
  var c = b.closest(CARD), l = c && c.parentElement, p = b.dataset.cardMove, f = new URLSearchParams(),
   D = window.tabler && window.tabler.Dropdown, t = c && c.querySelector('[data-bs-toggle="dropdown"]');
  if (!l || !l.dataset.orderUrl || (p !== "start" && p !== "end")) return;
  if (t && D && D.getInstance(t)) D.getInstance(t).hide();
  c.focus({ preventScroll: true });
  f.append("wiid", c.dataset.wiid);
  f.append("place", p);
  unsure(c.dataset.wiid);
  told(c.dataset.wiid, send(l.dataset.orderUrl, "PUT", f), function () { /* the card did not move */ }, c);
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-column-collapse], [data-board-focus], [data-card-move]") : null, c, k, on;
  if (!b) return;
  if (b.hasAttribute("data-column-collapse")) {
   c = b.closest(".board-column");
   on = !c.classList.contains("is-collapsed");
   collapse(c, on);
   k = ckey(c);
   if (k) sset(k, on);
  } else if (b.hasAttribute("data-board-focus")) {
   on = !d.body.classList.contains("board-focus");
   focusMode(on);
   sset(FOCUS, on);
  } else moveTo(b);
 });

 // Drawer (FR-KBN-044, FR-KBN-073 to FR-KBN-082): #wi-panel, Bootstrap offcanvas without backdrop
 // or focus trap; the card's data-panel-url is loaded into [data-panel-body], and the address of
 // one section is that one followed by its name. act is the card shown, until the end of the
 // closing transition; the card shown, chosen again, closes the drawer, and one chosen while it
 // closes opens it again. at: the place of act, for the focus once the card is gone. held: what
 // had the focus when the drawer began to close
 var at = null, held = null, narrow = window.matchMedia("(max-width: 575.98px)");
 function panel() { return d.getElementById("wi-panel"); }
 function drawer() { var O = window.tabler && window.tabler.Offcanvas; return O && panel() ? O.getOrCreateInstance(panel()) : null; }
 // The sections of a Work Item (its fields, title and description) are the same in the drawer and on
 // the item page (FR-VIEW-073). page(): that page; area(): what holds the sections; cur(): the Work
 // Item shown, w, the address u of its sections and their holder p, or null with no drawer open
 function page() { return d.querySelector("[data-item-page]"); }
 function area() { return page() || panel(); }
 function cur() {
  var p = page();
  if (p) return { w: p.dataset.wiid, u: p.dataset.panelUrl, p: p };
  return act && !closing ? { w: act.dataset.wiid, u: act.dataset.panelUrl, p: panel() } : null;
 }
 function dialogOpen() { return !!d.querySelector(".modal:not([aria-hidden])"); }
 function cardsOf(w) { return [].slice.call(d.querySelectorAll(CARD + '[data-wiid="' + CSS.escape(w) + '"]')); }
 function inStrip(c) { return !!c.closest(".board-column.is-collapsed"); }
 function where(c) {
  var l = groupOf(c);
  return { w: c.dataset.wiid, col: l.dataset.columnId || "", i: [].indexOf.call(l.querySelectorAll(CARD), c) };
 }
 // Where the focus goes for the place o of a card (FR-KBN-082): a card of the Work Item, first in
 // the same column; else the card at that place of the column; else the board
 function seat(o) {
  var b = host(), l = cardsOf(o.w).filter(function (c) { return !inStrip(c); }), c, k;
  c = l.find(function (x) { return where(x).col === o.col; }) || l[0];
  if (c) return c;
  k = b.matches("[data-wi-list]") ? b : b.querySelector(':scope > [data-column-id="' + CSS.escape(o.col) + '"]');
  return nth(k ? shownCards(k) : [], o.i);
 }
 // The entry of l at the place i, else the last one; without any, the board or the list
 function nth(l, i) {
  if (l.length) return l[Math.min(i, l.length - 1)];
  host().tabIndex = -1;
  return host();
 }
 function sit(t) { t.focus({ preventScroll: true }); t.scrollIntoView({ block: "nearest", inline: "nearest" }); }
 // Below 576 px the drawer covers the page, which then takes no focus. A dialog of the page itself,
 // open while the window becomes narrow, stays usable
 function wall() {
  var p = panel(), on = !!act && narrow.matches && !d.querySelector(".page .modal:not([aria-hidden])");
  if (on && !p.contains(d.activeElement) && !dialogOpen()) p.focus({ preventScroll: true });
  d.querySelectorAll(".page, .skip-link").forEach(function (n) { n.inert = on; });
 }
 narrow.addEventListener("change", function () { if (act) wall(); });
 function togglePanel(c) {
  var p = panel(), o = drawer();
  if (!o || !c.dataset.panelUrl || !window.htmx) return;
  if (c === act && !closing) { o.hide(); return; }
  if (ask(function () { togglePanel(c); })) return;
  closing = false;
  if (act) act.classList.remove("is-active");
  act = c;
  at = where(c);
  c.classList.add("is-active");
  loadPanel(c);
  o.show();
  p.removeAttribute("aria-modal"); // set by show(), but the drawer is not modal
  p.focus({ preventScroll: true });
  wall();
 }
 function loadPanel(c) {
  var p = panel(), t = c.querySelector("[data-card-title] a") || c.querySelector("[data-card-title]"), h = d.createElement("h2"), s = d.createElement("div"),
   l = p.querySelector("template[data-panel-loading]"), b = p.querySelector("[data-panel-body]");
  p.setAttribute("aria-label", "#" + c.dataset.wiid + (t ? " " + t.textContent.trim() : ""));
  h.className = "offcanvas-title";
  h.textContent = "#" + c.dataset.wiid;
  p.querySelector("[data-panel-head]").replaceChildren(h);
  p.querySelector(":scope > [data-error-box]").replaceChildren();
  if (l) s.appendChild(l.content.cloneNode(true));
  asked.clear();
  // Each request replaces its own element: htmx neither queues it behind the previous one nor swaps
  // its response once another card or the closing has removed that element
  b.replaceChildren(s);
  b.scrollTop = 0;
  htmx.ajax("GET", c.dataset.panelUrl, { source: s, target: s, swap: "outerHTML", card: c });
 }
 // FR-KBN-081: the load failed. h: the answer, if any, whose message is shown
 function failed(s, h) {
  var t = panel().querySelector("template[data-panel-failed]"), n, m;
  if (!t || !s.isConnected) return;
  n = t.content.cloneNode(true);
  if (h !== undefined) {
   m = parse(h).querySelector(".alert-description > p");
   n.querySelector("[data-panel-failed-text]").textContent = m ? m.textContent : "The server could not show it. Try again.";
  }
  s.replaceChildren(n);
 }
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx;
  if (!c || !c.card || !c.response || c.response.status < 400) return;
  e.preventDefault();
  failed(c.sourceElement, c.text);
  if (c.response.status === 404) vanished(c.card.dataset.wiid);
 });
 d.addEventListener("htmx:error", function (e) {
  var c = e.detail && e.detail.ctx;
  if (c && c.card && c.text === undefined) failed(c.sourceElement);
 });
 // The comments of the drawer could not be loaded: their "Try again" shows
 function comments(on) {
  var x = panel().querySelector("#comments[hx-get]"), b = x && x.querySelector("[data-comments-retry]");
  if (!b) return;
  b.hidden = !on;
  b.previousSibling.textContent = on ? "The comments could not be loaded. " : "Loading comments… ";
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-panel-retry], [data-comments-retry]") : null, x;
  if (!b || !act) return;
  if (b.hasAttribute("data-panel-retry")) {
   loadPanel(act);
   panel().focus({ preventScroll: true });
   return;
  }
  x = b.closest("#comments");
  comments(false);
  x.tabIndex = -1;
  x.focus({ preventScroll: true });
  htmx.ajax("GET", x.getAttribute("hx-get"), { source: x, target: x, swap: "outerHTML", again: true });
 });
 // The drawer narrows the list as it opens and widens it as it closes, so the rows and the bar above
 // them wrap again: the row c stays in view. The cards of a board keep their width
 function inView(c) {
  if (!c || !c.isConnected || !c.closest("[data-wi-list]")) return;
  fit();
  c.scrollIntoView({ block: "nearest" });
 }
 // The end of a selection of text in a row of the list, which unlike a card is not dragged
 function selecting(c) {
  var s = window.getSelection();
  return !!c.closest(LISTS) && !!s && !s.isCollapsed && s.containsNode(c, true);
 }
 // The card or the row that the pointer event e chooses: none on its links, buttons, forms and menus
 function chosenBy(e) {
  var c = e.target.closest ? e.target.closest(CARD + ", " + PLAN) : null, x;
  if (!c) return null;
  x = e.target.closest("a, button, input, select, textarea, label, summary, form, .dropdown-menu, [data-no-panel]");
  return x && c.contains(x) ? null : c;
 }
 // The row of the list that e chooses with Ctrl, Cmd, Shift or the middle button: its item page opens
 // in a new tab and the drawer stays as it is (FR-VIEW-058). A card of a board has no such gesture
 function apart(e) {
  var c = e.button === 1 || (e.button === 0 && (e.ctrlKey || e.metaKey || e.shiftKey)) ? chosenBy(e) : null;
  return c && c.closest(LISTS) ? c : null;
 }
 function titleOf(c) { return c.querySelector("[data-card-title] a[href]"); }
 function openTab(c) {
  var a = titleOf(c);
  if (a) window.open(a.href, "_blank", "noopener");
 }
 // A click on the card outside its links, buttons, forms and menus, or Enter: it opens or closes the
 // drawer; a row without a drawer opens its item page, else the dialog that edits it. For who may not
 // edit, a row without an item page has nothing to open
 function choose(c) {
  var b = c.querySelector("[data-row-edit]");
  if (!c.matches(PLAN)) { if (!bulk()) togglePanel(c); }
  else if (titleOf(c)) location.href = titleOf(c).href;
  else if (b) b.click();
 }
 d.addEventListener("click", function (e) {
  var c = chosenBy(e);
  if (!c || Date.now() - dropAt < 250) return;
  if (apart(e)) openTab(c);
  else if (!selecting(c)) choose(c);
 });
 // The middle button gives no click
 d.addEventListener("auxclick", function (e) {
  var c = e.button === 1 && apart(e);
  if (c) { e.preventDefault(); openTab(c); }
 });
 // Shift would extend a selection of text to the row, and the middle button scroll the page
 d.addEventListener("mousedown", function (e) { if (apart(e)) e.preventDefault(); });
 d.addEventListener("shown.bs.offcanvas", function (e) {
  if (e.target !== panel()) return;
  d.body.classList.add("wi-panel-open");
  // The end of a hide that show() interrupted takes the role away
  e.target.setAttribute("role", "dialog");
  e.target.removeAttribute("aria-modal");
  inView(act);
 });
 d.addEventListener("hidden.bs.offcanvas", function (e) {
  var p = panel(), a = d.activeElement, c = act;
  // Bootstrap fires it at the end of the transition even when the drawer was opened again meanwhile
  if (e.target !== p || !closing) return;
  d.body.classList.remove("wi-panel-open");
  act = null;
  wall();
  if (c) c.classList.remove("is-active");
  // Not when the user moved the focus while the drawer was closing
  if (c && (!a || a === d.body || a === held || p.contains(a))) {
   if (c.isConnected && !inStrip(c)) c.focus({ preventScroll: true });
   else sit(seat(c.isConnected ? where(c) : at));
   inView(c);
  }
  held = null;
  p.querySelector("[data-panel-body]").replaceChildren();
  p.querySelector("[data-panel-head]").replaceChildren();
  p.querySelector(":scope > [data-error-box]").replaceChildren();
  refresh();
  if (bulkNext) { bulkNext = false; bulkOn(true); }
 });
 // The drawer stays while a dialog is shown (without aria-hidden, until the end of its fade): the
 // Escape or the swipe that reaches the drawer from the dialog belongs to the dialog
 d.addEventListener("hide.bs.offcanvas", function (e) {
  if (e.target !== panel()) return;
  if (dialogOpen() || ask(function () { drawer().hide(); })) { e.preventDefault(); return; }
  closing = true;
  held = d.activeElement;
 });
 // Bootstrap's own Escape handler listens on the drawer only: Esc anywhere closes it, unless a
 // drag is in progress, a dialog is open (above) or another handler (a dropdown, the filter bar)
 // took it
 d.addEventListener("keydown", function (e) {
  var p = panel(), O = window.tabler && window.tabler.Offcanvas, i;
  if (e.key !== "Escape" || e.defaultPrevented || drag || !p || !p.classList.contains("show")) return;
  i = O && O.getInstance(p);
  if (i) i.hide();
 });
 // FR-KBN-082: Shift+Tab from the start of the drawer goes to the card shown; the drawer stays open
 d.addEventListener("keydown", function (e) {
  var p = panel(), f;
  if (e.key !== "Tab" || !e.shiftKey || e.altKey || e.ctrlKey || e.metaKey || !act || closing || narrow.matches || !p.contains(e.target)) return;
  f = [].find.call(p.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex]"), function (n) {
   return !n.disabled && n.tabIndex >= 0 && n.getClientRects().length && !n.closest(".modal");
  });
  if (e.target !== p && e.target !== f) return;
  e.preventDefault();
  sit(act.isConnected && !inStrip(act) ? act : seat(act.isConnected ? where(act) : at));
 });

 // Requests of the drawer and of the item page. Marks on the htmx context: card, a load of the drawer; quiet, a request
 // the user did not ask for, which leaves the focus alone; tag, on: the checkbox of a tag and its
 // new state. newest: the last request of each control saved on its choice (FR-KBN-076)
 var auto = new WeakSet(), newest = new WeakMap();
 // The Work Item whose cards a write to the address u can change, else null
 function itemOf(u) {
  var m = /^(.*\/workitems\/(\d+))(?:\/(?!comments)|\?|$)/.exec(u);
  return m ? { w: m[2], u: m[1] + "/panel" } : { w: null };
 }
 d.addEventListener("htmx:config:request", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.sourceElement, p = area(), b, n, k;
  if (!s || !p || !p.contains(s)) return;
  b = c.request.body;
  if (auto.delete(s)) c.quiet = true;
  if (c.request.method === "GET") {
   if (s.id !== "comments") return;
   c.quiet = true;
   n = draftPlace();
   if (n.limit) b.set("limit", n.limit);
   if (n.page > 1) b.set("page", String(n.page));
   return;
  }
  k = itemOf(c.request.action);
  sent.set(c, k);
  // The text sent, by field, and the key of its draft
  if (dkey(s)) { k.f = dkey(s); k.t = {}; texts(s).forEach(function (i) { k.t[i.name] = norm(i.value); }); }
  // FR-KBN-077: only the fields changed are sent, so a save does not undo another user's change
  if (s.matches("form[data-changed-only]")) texts(s).forEach(function (i) {
   if (norm(i.value) === stored(i)) { b.delete(i.name); if (k.t) delete k.t[i.name]; }
  });
  if (c.tag || s.matches("[data-autosave]")) newest.set(c.tag || s, c);
 });
 d.addEventListener("htmx:after:request", function (e) {
  var c = e.detail && e.detail.ctx, k = c && sent.get(c), s, ok;
  if (!k || (c.hx && c.hx.redirect)) return;
  s = c.sourceElement;
  ok = c.response.status < 400;
  if (ok) {
   if (k.w) dirty.add(k.w);
   if (k.f) settle(c, k);
   if (s.matches("[data-panel-delete]")) deleted(k.w, s);
   // The section has gone (the drawer closed, or shows another card): htmx would drop the whole
   // response, and with it the bodies of the cards
   if (c.target && c.target.nodeType && !c.target.isConnected) { c.target = area(); c.swap = "none"; }
   if (page()) {
    say("Saved");
    stale = true;
    // Close and Reopen, in the header, leave the open form of the title and the description as it is
    if (c.target && c.target.matches && c.target.matches("[data-restore]") && !c.target.contains(s)) { c.target = page(); c.swap = "none"; }
   }
  } else {
   // Refused because of what someone else changed meanwhile (closed, deleted): the page shows it
   if (page() && (c.response.status === 404 || c.response.status === 409)) stale = true;
   if (c.response.status === 404 && k.w) get(k.u).then(function (r) { if (r.status === 404) vanished(k.w); }, function () { /* the next load of the drawer tells */ });
  }
  chosen(c, ok);
 });
 // No answer: the server may have saved the change, so the board is read again on closing
 d.addEventListener("htmx:error", function (e) {
  var c = e.detail && e.detail.ctx, k = c && sent.get(c);
  if (c && c.quiet && c.text === undefined && c.sourceElement.id === "comments") comments(true);
  if (!k || c.text !== undefined) return;
  if (k.w) dirty.add(k.w);
  stale = true;
  chosen(c, false);
 });
 d.addEventListener("htmx:finally:request", function (e) {
  // htmx sends the next request of a queue right after this event
  if (e.detail && live.delete(e.detail.ctx)) setTimeout(page() ? update : refresh);
 });
 // FR-KBN-076: the outcome of a choice. A later choice of the same control has the last word; a
 // choice refused gives way to the last value known to be stored, then to the one read again
 function chosen(c, ok) {
  var s = c.tag || c.sourceElement;
  if (!s.isConnected || !(c.tag || s.matches("[data-autosave]"))) return;
  if (ok && !c.tag) s.dataset.saved = c.request.body.get(s.name) || "";
  if (newest.get(s) !== c) return;
  newest.delete(s);
  if (!c.tag) s.value = s.dataset.saved;
  else if (!ok) { s.checked = !c.on; tagsStored(); }
  if (!ok) reread(c.tag ? "tags" : s.name);
 }
 // The list of tags follows the tags shown, which the last answer of the server gave (FR-KBN-076):
 // a tag applied replaces the others of its name. While a choice waits for its answer the list
 // stays as the user left it: that answer, the last of the queue, holds every choice before it
 var tagTurn = 0;
 function tagBoxes() { return [].slice.call(d.querySelectorAll("#wi-panel-tags [data-tag-url]")); }
 function tagsWait() { return tagBoxes().some(function (i) { return newest.has(i); }); }
 function tagsStored() {
  var s = d.getElementById("wi-panel-tags-shown");
  if (!s || tagsWait()) return;
  tagBoxes().forEach(function (i) { i.checked = !!s.querySelector('[data-panel-tag="' + CSS.escape(i.value) + '"]'); });
 }
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx;
  if (c && c.tag && c.response && c.response.status < 400) tagsStored();
 });
 function reread(n) {
  var r = d.getElementById("wi-panel-" + n), q = "[data-autosave], [data-tags-toggle]", u = cur(), turn = tagTurn;
  if (!r || !u) return;
  // A choice made before or during the read has a later answer, which this one must not undo
  if (n === "tags" && tagsWait()) return;
  get(u.u + "/" + n + (page() ? "?place=page" : "")).then(function (a) { return good(a) ? a.text() : null; }).then(function (h) {
   var x = h && parse(h).getElementById(r.id), o = r.querySelector(q), z = x && x.querySelector(q);
   if (!x || !r.isConnected || (n === "tags" && turn !== tagTurn)) return;
   if (!o || !z) { r.replaceWith(x); htmx.process(x); return; } // the user may no longer write
   if (n === "tags") {
    r.querySelector("#wi-panel-tags-shown").replaceChildren.apply(r.querySelector("#wi-panel-tags-shown"),
     [].slice.call(x.querySelector("#wi-panel-tags-shown").childNodes));
    r.querySelectorAll("[data-tag-url]").forEach(function (i) {
     var y = x.querySelector('[data-tag-url][value="' + CSS.escape(i.value) + '"]');
     if (!newest.has(i)) i.checked = !!y && y.checked;
    });
   } else if (!newest.has(o)) {
    o.replaceChildren.apply(o, [].slice.call(z.children));
    o.dataset.saved = z.dataset.saved;
    o.value = z.dataset.saved;
   }
  }).catch(function () { /* the last value known stays */ });
 }
 // The list of tags: one request per tag chosen or cleared, in the order of the choices (the
 // section carries hx-sync)
 d.addEventListener("change", function (e) {
  var i = e.target, r = i.matches && i.matches("[data-tag-url]") ? i.closest("[data-panel-section]") : null;
  if (!r) return;
  tagTurn++;
  htmx.ajax(i.checked ? "PUT" : "DELETE", i.dataset.tagUrl, { source: r, target: r.querySelector("#wi-panel-tags-shown"),
   swap: "innerHTML", values: page() ? { place: "page" } : { drawer: "1" }, tag: i, on: i.checked });
 });
 // The search of a list of tags l: the server compares the text, and the script shows the entries that
 // its answer names (LA36). tagsFound: by list, n: the number of the last search, whose answer alone
 // counts; t: its timer; ids: the tags of the answer, null for all, without a text or an answer
 var tagsFound = new WeakMap();
 function tagSearch(l) {
  var i = l.querySelector("[data-tags-search]"), s = tagsFound.get(l) || { n: 0, ids: null }, n = ++s.n, u;
  tagsFound.set(l, s);
  clearTimeout(s.t);
  function show(ids) { s.ids = ids; tagsShow(l); }
  if (!i.value) { show(null); return; }
  u = new URL(i.dataset.url, location.href);
  u.searchParams.set("q", i.value);
  s.t = setTimeout(function () {
   get(u).then(function (r) { return good(r) ? r.text() : null; }).catch(function () { return null; }).then(function (h) {
    if (n !== s.n) return;
    show(h === null ? null : new Set([].map.call(parse(h).querySelectorAll("[data-tags-found] > [data-tag-id]"), function (t) { return t.dataset.tagId; })));
   });
  }, 250);
 }
 // data-tag-off: a tag that the bulk edit does not offer for the rows selected (bulkSync)
 function tagsShow(l) {
  var ids = (tagsFound.get(l) || { ids: null }).ids, any = false;
  l.querySelectorAll(".form-check").forEach(function (t) {
   var i = t.querySelector("input"), off = t.hasAttribute("data-tag-off") || (!!ids && !ids.has(i.value));
   // The answer came with the focus already on an entry that it hides
   if (off && i === d.activeElement) l.querySelector("[data-tags-search]").focus({ preventScroll: true });
   t.hidden = off;
   if (!off) any = true;
  });
  l.querySelector("[data-tags-empty]").hidden = any;
 }
 function tagList(l, on) {
  var b = d.querySelector('[data-tags-toggle][aria-controls="' + l.id + '"]'), i = l.querySelector("[data-tags-search]"), a = l.contains(d.activeElement);
  l.hidden = !on;
  b.setAttribute("aria-expanded", on ? "true" : "false");
  if (on) i.focus();
  else {
   i.value = "";
   tagSearch(l);
   if (a) b.focus();
  }
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-tags-toggle]") : null, l = b && d.getElementById(b.getAttribute("aria-controls"));
  if (l) tagList(l, l.hidden);
 });
 d.addEventListener("input", function (e) {
  if (e.target.matches && e.target.matches("[data-tags-search]")) tagSearch(e.target.closest(".wi-panel-tags-list"));
 });
 // Esc closes the list first, wherever the focus is; taken on its way down, before Bootstrap's
 // handler on the drawer. A dialog or a menu that is open comes before the list
 d.addEventListener("keydown", function (e) {
  var p = cur() ? cur().p : bulk(), l = e.key === "Escape" && !e.isComposing && !drag && p && p.querySelector(".wi-panel-tags-list:not([hidden])");
  if (!l || dialogOpen() || d.querySelector(".dropdown-menu.show")) return;
  e.preventDefault();
  e.stopPropagation();
  tagList(l, false);
 }, true);

 // After a swap in the drawer or on the item page: the name of the drawer follows the title, the forms
 // that arrive get their draft, and a form the user opened gets the focus on its first field
 // (FR-KBN-082, FR-VIEW-073)
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, u = cur(), p = u && u.p, x, r, t;
  if (!u || !c || !c.response) return;
  if (c.response.status >= 400) {
   if (c.quiet && c.sourceElement.id === "comments") comments(true);
   return;
  }
  t = act && p.querySelector("#wi-panel-name");
  if (t) p.setAttribute("aria-label", "#" + act.dataset.wiid + " " + t.textContent.trim());
  fillAll(p);
  if (c.card) reopen(p.querySelector('#wi-panel-main [hx-get*="/panel/main?"]'), "main");
  x = p.querySelector("#comments:not([hx-get]), #activity");
  if (x && !filled.has(x)) { filled.add(x); openComments(x); }
  if (c.again && x) { x.tabIndex = -1; x.focus({ preventScroll: true }); }
  if (c.quiet || c.card || c.request.method !== "GET") return;
  r = c.target && c.target.isConnected ? c.target : c.sourceElement;
  // On the page the control that opens the form can be outside what it replaces
  if (page()) r = c.target && c.target.id && d.getElementById(c.target.id);
  if (page() && r && !r.matches("[data-restore], [data-form-slot]")) r = null;
  t = r && p.contains(r) && r.querySelector("[data-edit-focus]");
  if (t) t.focus();
 });

 // Drafts (FR-KBN-078; architecture.md, Drafts): planner.draft.<user>.<project>.<wiid>.<form> in
 // localStorage = {"<field>": [value, stored text when the edit began]}, with page for a comment
 // being edited, and limit, the page size that it counts by. lost: the drafts the browser refused to store, {j: JSON, c: the control}, kept
 // for the page. mute: the user signed out, here or in another tab. filled: the forms and comments
 // sections already seen; asked: the comments looked for since the drawer loaded
 var lost = new Map(), mute = false, filled = new WeakSet(), asked = new Set(), SIGNOUT = "planner.signout";
 function mine() { return "planner.draft." + (d.body.dataset.user || "") + "."; }
 function dkey(f) { return f && f.dataset && f.dataset.draft && d.body.dataset.user ? mine() + f.dataset.draft : null; }
 function prefix(w) { return mine() + (page() ? page().dataset.panelUrl.split("/")[2] : host().dataset.project) + "." + w + "."; }
 function dkeys(p) {
  var l = Array.from(lost.keys()), i;
  try { for (i = 0; i < localStorage.length; i++) l.push(localStorage.key(i)); } catch (x) { /* those of the page */ }
  return l.filter(function (k) { return k.indexOf(p) === 0; });
 }
 function dread(k) {
  var o = null;
  try { o = JSON.parse(lost.has(k) ? lost.get(k).j : localStorage.getItem(k)); } catch (x) { /* no draft */ }
  return o && typeof o === "object" ? o : null;
 }
 function ddrop(k) {
  lost.delete(k);
  try { localStorage.removeItem(k); } catch (x) { /* nothing stored */ }
  guard();
 }
 // The browser asks before the page is left only while it holds text it could not store
 function leave(e) { e.preventDefault(); e.returnValue = ""; }
 function guard() {
  if (lost.size) window.addEventListener("beforeunload", leave);
  else window.removeEventListener("beforeunload", leave);
 }
 function norm(t) { return t.replace(/\r\n?/g, "\n"); }
 function texts(f) {
  return [].filter.call(f.elements, function (c) { return c.name && c.matches("textarea, select, input:not([type=hidden])"); });
 }
 // The value a control was rendered with
 function stored(c) {
  var o = c.options;
  if (!o) return norm(c.defaultValue);
  o = [].find.call(o, function (x) { return x.defaultSelected; }) || o[0];
  return o ? o.value : "";
 }
 // o: the draft; c: its control, for the focus when the browser refuses to store it
 function dwrite(k, o, c) {
  var j = JSON.stringify(o);
  try { localStorage.setItem(k, j); lost.delete(k); } catch (x) { lost.set(k, { j: j, c: c }); }
  guard();
 }
 function keep(f, c) {
  var k = dkey(f), o, n = {}, any = false, l, y;
  if (!k || mute) return;
  // A save of this text that runs, from a form since closed: the text it replaces is a change too
  live.forEach(function (x) { if (sent.get(x).f === k) y = sent.get(x).t; });
  o = dread(k) || {};
  texts(f).forEach(function (i) {
   var v = norm(i.value), s = stored(i);
   if (v === s && !(y && i.name in y && y[i.name] !== v)) return;
   n[i.name] = [v, Array.isArray(o[i.name]) ? o[i.name][1] : s];
   if (!i.options) any = true; // the type of a comment without text is no draft
  });
  if (!any) { ddrop(k); return; }
  if (/\.comment-\d+$/.test(k)) {
   l = d.querySelector('#comments .page-link[aria-current="page"]');
   // The page of the comments in the drawer: the item page counts other items too, and keeps the one known
   n.page = (l && Number(l.textContent)) || (page() && Number(o.page)) || 1;
   y = l ? l.closest("#comments").dataset.limit : page() && o.limit;
   if (y) n.limit = String(y);
  }
  dwrite(k, n, c);
 }
 // FR-KBN-078: the text k.t was saved. What the draft holds beyond it was typed after the submit, in
 // the same Work Item opened again, and stays a draft whose base is the text now stored, which the
 // answer c.text gives (data-stored)
 function settle(c, k) {
  var fresh = /\.comment$/.test(k.f), o = dread(k.f), u = cur(), p = u && u.p, rest, x, f, y, h, z = null;
  function now(n) {
   var e;
   z = z || parse(c.text);
   e = z.querySelector('[data-stored="' + n + '"]');
   return e ? norm(e.textContent) : ""; // an empty description is not shown as one
  }
  if (o && fresh) rest = !!o.text && o.text[0] !== k.t.text;
  else if (o) {
   Object.keys(k.t).forEach(function (n) {
    if (!o[n]) return;
    if (o[n][0] === k.t[n]) delete o[n]; else o[n][1] = now(n);
   });
   rest = Object.keys(o).some(function (n) { return n !== "page" && n !== "limit"; });
  }
  if (rest) dwrite(k.f, o, (lost.get(k.f) || {}).c); else ddrop(k.f);
  // The drawer opened again shows the text from before the save: the answer goes to what stands
  // there now, or, under text typed since, to what that form was rendered with
  if (c.sourceElement.isConnected || !u || k.f.indexOf(prefix(u.w)) !== 0) return;
  x = d.getElementById(fresh ? (page() ? "activity" : "comments") : /\.main$/.test(k.f) ? "wi-panel-main" : /comment-\d+$/.exec(k.f)[0]);
  if (!x || !p.contains(x) || x.matches("[hx-get]")) return;
  f = rest && [].find.call(p.querySelectorAll("form[data-draft]"), function (g) { return dkey(g) === k.f; });
  if (!f) { c.target = x; return; }
  c.target = p; c.swap = "none";
  if (fresh && page()) return; // update() brings the comment, around the form
  y = (z || parse(c.text)).getElementById(x.id);
  if (!y) return;
  if (fresh) {
   [x, y].forEach(function (z, i) {
    [].slice.call(z.children).forEach(function (n) {
     if (!n.matches(".card-header, [data-form-slot]")) { if (i) x.appendChild(n); else n.remove(); }
    });
   });
   htmx.process(x);
   openEdits();
   return;
  }
  texts(f).forEach(function (i) {
   if (!(i.name in k.t)) return;
   h = norm(i.value) === k.t[i.name];
   i.defaultValue = now(i.name);
   if (h) i.value = i.defaultValue;
  });
  f.querySelector("[data-draft-changed]").hidden = true;
  h = stash.get(f.closest("[data-restore]"));
  if (h) h.h = y.outerHTML; // what Cancel brings back
 }
 function edit(e) { if (e.target.form && dkey(e.target.form)) keep(e.target.form, e.target); }
 d.addEventListener("input", edit);
 d.addEventListener("change", edit);
 function fillAll(p) { p.querySelectorAll("form[data-draft]").forEach(function (f) { if (!filled.has(f)) fill(f); }); }
 function fill(f) {
  var k = dkey(f), o = k && dread(k), any = null, changed = false, n;
  filled.add(f);
  if (!o) return;
  texts(f).forEach(function (i) {
   var v = o[i.name], s = stored(i);
   if (!Array.isArray(v) || v[0] === s) return;
   i.value = v[0];
   if (i.options && i.selectedIndex < 0) { i.value = s; return; }
   if (!any || any.options) any = i;
   if (v[1] !== s) changed = true;
  });
  if (!any) { ddrop(k); return; }
  if (lost.has(k)) lost.get(k).c = any;
  n = f.querySelector("[data-draft-note]");
  if (!n) return;
  n.hidden = false;
  n.querySelector("[data-draft-changed]").hidden = !changed;
 }
 // Opens the form of a draft through its own button b, which the server renders only for a user who
 // may make the change
 function reopen(b, form) {
  if (!b || !dread(prefix(cur().w) + form)) return;
  auto.add(b);
  b.click();
 }
 function commentDrafts() {
  var p = prefix(cur().w) + "comment-";
  return dkeys(p).map(function (k) { return { k: k, id: k.slice(p.length) }; });
 }
 // The place in the comments of the draft on the lowest page: its page and the page size it counts by,
 // both of the same draft. A draft without a size is from before the size could be chosen, when
 // every page held 50 comments
 function draftPlace() {
  return commentDrafts().reduce(function (n, c) {
   var o = dread(c.k) || {}, p = Number(o.page) || 1;
   return n.page && n.page <= p ? n : { page: p, limit: o.limit || (p > 1 ? "50" : null) };
  }, {});
 }
 function openComments(x) {
  reopen(x.querySelector("[data-comment-new]"), "comment");
  openEdits();
 }
 function openEdits() {
  commentDrafts().forEach(function (c) {
   var l = d.getElementById("comment-" + c.id);
   if (l) { reopen(l.querySelector('[hx-get*="/comments/' + CSS.escape(c.id) + '/edit"]'), "comment-" + c.id); return; }
   if (asked.has(c.id)) return;
   asked.add(c.id);
   // On another page, or deleted: what holds the comments has just loaded, so 404 means the comment is gone
   get(cur().u.replace(/\/workitems\/.*$/, "/comments/" + c.id)).then(function (r) {
    if (r.status === 404) ddrop(c.k);
   }, function () { /* the draft stays */ });
  });
 }
 // The Work Item w was answered 404. So is a project that is no longer active: the drafts go only
 // when the board, or for the item page the list, of the same project, still answers. Its cards go
 // with the next refresh
 function vanished(w) {
  dirty.add(w);
  if (dkeys(prefix(w)).length) get(page() ? page().dataset.panelUrl.replace(/\/\d+\/panel$/, "") : location.href).then(function (r) {
   if (good(r)) dkeys(prefix(w)).forEach(ddrop);
  }, function () { /* the drafts stay */ });
  refresh();
 }
 // Sign-out removes every draft of the user in this browser. The other tabs, told by the storage
 // event, stop writing too
 function silence() {
  mute = true;
  lost.clear();
  dkeys(mine()).forEach(ddrop);
  guard();
 }
 d.addEventListener("submit", function (e) {
  if (e.target.id !== "confirm-signout-session-form" || !d.body.dataset.user) return;
  try {
   localStorage.setItem(SIGNOUT, d.body.dataset.user + "." + Date.now());
   localStorage.removeItem(SIGNOUT);
  } catch (x) { /* no draft was stored either */ }
  silence();
 });
 window.addEventListener("storage", function (e) {
  if (e.key === SIGNOUT && e.newValue && e.newValue.split(".")[0] === d.body.dataset.user) silence();
 });
 // The one confirmation: closing the drawer or showing another card would lose text that the
 // browser could not store. next: what the user asked for; sure: the same, once confirmed
 var next = null, sure = null;
 function ask(f) {
  var m = d.querySelector("[data-panel-discard]"), M = window.tabler && window.tabler.Modal;
  if (!lost.size || !act || closing || !m || !M) return false;
  next = f;
  M.getOrCreateInstance(m).show();
  return true;
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-panel-discard-confirm]") : null;
  if (!b) return;
  sure = next;
  hide(modalOf(b));
 });
 d.addEventListener("hidden.bs.modal", function (e) {
  var f = sure, l;
  if (!e.target.matches("[data-panel-discard]")) return;
  next = sure = null;
  l = Array.from(lost.values()).pop();
  if (f) { Array.from(lost.keys()).forEach(ddrop); f(); }
  else if (l && l.c.isConnected) l.c.focus();
 });

 // The Work Item w was deleted in the drawer (FR-KBN-079): its cards and drafts go at once, and the
 // drawer closes once the dialog, which keeps it open, is hidden; the counts follow with the refresh
 function deleted(w, s) {
  var m = modalOf(s);
  function bye() { if (act && act.dataset.wiid === w) drawer().hide(); }
  gone.add(w);
  dkeys(prefix(w)).forEach(ddrop);
  if (act && act.dataset.wiid === w && act.isConnected) at = where(act);
  cardsOf(w).forEach(function (c) {
   if (drag && drag.item === c) return;
   c.remove();
  });
  if (m && m.isConnected && !m.hasAttribute("aria-hidden")) {
   m.addEventListener("hidden.bs.modal", bye, { once: true });
   hide(m);
  } else bye();
 }
 // The avatar of the header (FR-IDN-034). The version of the photo that the server gave last, empty
 // without one, is kept per user in localStorage, planner.photo.<user>. A page that the browser kept
 // from before a change, made on another page or in another tab, shows that version when it comes back
 var face = null;
 function avatar() { return d.getElementById("header-avatar"); }
 function faceKey() { return "planner.photo." + d.body.dataset.user; }
 function faceKeep() {
  var h = avatar();
  if (!h || h.dataset.version === face) return;
  face = h.dataset.version;
  // Removed first: when the browser refuses the new version, no old one stays
  try { localStorage.removeItem(faceKey()); localStorage.setItem(faceKey(), face); } catch (x) { /* a page kept shows the photo it had */ }
 }
 function faceShow() {
  var h = avatar(), v = h && sget(faceKey());
  if (!h || v === null || v === h.dataset.version || !/^([0-9a-f]{16})?$/.test(v)) return;
  face = h.dataset.version = v;
  h.style.backgroundImage = v ? 'url("' + h.dataset.photo + v + '")' : "";
  h.querySelector(".icon").hidden = !!v;
 }
 d.addEventListener("htmx:after:swap", faceKeep);
 // Back or Forward can show the list as the browser kept it, from before a change made on the item
 // page: it is read again, at once or when its drawer closes, and so is the drawer, unless that
 // would lose text the browser could not store
 window.addEventListener("pageshow", function (e) {
  var b = e.persisted && host();
  if (e.persisted) faceShow();
  if (e.persisted && page()) { stale = true; update(); }
  // The rows of the other lists, and their counts, are those of now (FR-SPR-050)
  if (b && b.matches("[data-plan-list]")) { location.reload(); return; }
  if (!b || !b.matches("[data-wi-list]")) return;
  if (bulk()) bulkOff(); // FR-VIEW-094: nothing is selected
  dirty.add(""); // no Work Item in particular: the list is taken whole
  if (act && !closing && !lost.size) loadPanel(act);
  refresh();
 });
 // These lists are loaded again after a change, and by Back and Forward: the place in the rows and in
 // the window, and the row that had the focus, are kept across it, as renewList() does for the Work
 // Items. sessionStorage, by address: planner.list.<address> = {top, page, row, i}, row the name of
 // the row in the page and i its place, which another row has when that one is gone
 function placeKey() { return "planner.list." + location.pathname + location.search; }
 // The row with the focus, or the one whose button opened the dialog m, which has it meanwhile
 function rowNow() {
  var m = d.querySelector(".modal.show"), a = m ? (slotOf(m) ? by : d.querySelector('[data-bs-target="#' + CSS.escape(m.id) + '"]')) : d.activeElement;
  return a && a.closest(PLAN);
 }
 function rowName(c) { return c.getAttribute("aria-labelledby"); }
 // The control that creates or adds, of who may do it
 function adder() { return d.querySelector('.wi-list-topbar [hx-get][hx-target$="-dialog-slot"]'); }
 // The row at the place i of l; without any, that control, else the list
 function rowAt(l, i) { return (!l.length && adder()) || nth(l, i); }
 // A write answered with HX-Refresh leaves planner.list.changed for the page that follows, which reads
 // it once: {at, path} is the address of the list, which changes when its last page is gone; u or t
 // is what a dialog created, the user added or the texts of the title of the row, one on each line
 var CHANGED = "planner.list.changed", change = null;
 d.addEventListener("htmx:after:request", function (e) {
  var c = e.detail && e.detail.ctx, f = c && c.sourceElement, l;
  if (!c || !c.hx || !c.hx.refresh || !d.querySelector("[data-plan-list]")) return;
  change = { at: placeKey(), path: location.pathname };
  if (c.request.method.toUpperCase() !== "POST" || !slotOf(modalOf(f))) return;
  l = f.elements;
  if (l.user) change.u = l.user.value;
  else change.t = [l.name, l.value].map(function (i) { return i ? i.value.trim() : ""; }).filter(Boolean).join("\n");
 });
 // The title of the row c; that of a tag has its name and its value apart
 function titled(c) {
  var t = c.querySelector("[data-card-title]"), p = t.querySelectorAll(".planner-tag-name, .planner-tag-value");
  return [].map.call(p.length ? p : [t], function (n) { return n.textContent.trim(); }).join("\n");
 }
 function created(l, x) {
  return l.find(function (c) {
   return x.u ? rowName(c) === "member-row-" + x.u + "-title" : titled(c) === x.t;
  });
 }
 window.addEventListener("pagehide", function () {
  var b = d.querySelector("[data-plan-list]"), c = b && rowNow(), x = b && b.querySelector(".wi-rows");
  if (!b) return;
  try {
   sessionStorage.setItem(placeKey(), JSON.stringify({ top: x.scrollTop, page: window.scrollY, row: c && rowName(c), i: c ? shownCards(b).indexOf(c) : null }));
   if (change) sessionStorage.setItem(CHANGED, JSON.stringify(change));
  } catch (y) { /* the list starts at its first row */ }
 });
 // A link to the list opens it at its first row. The focus goes to what was created, when the page has
 // it, else to the control that creates; after another write to the same row, else to the one at its
 // place, or to the last one of the page that took the place of the last page
 function placeBack() {
  var b = d.querySelector("[data-plan-list]"), n = performance.getEntriesByType("navigation")[0], v = null, x = null, l;
  try {
   x = JSON.parse(sessionStorage.getItem(CHANGED));
   sessionStorage.removeItem(CHANGED);
   v = JSON.parse(sessionStorage.getItem(placeKey()));
  } catch (y) { /* as above */ }
  if (!b) return;
  l = shownCards(b);
  if (x && x.path === location.pathname && x.at !== placeKey()) { sit(rowAt(l, l.length)); return; }
  if (!v || !n || n.type === "navigate") return;
  b.querySelector(".wi-rows").scrollTop = v.top;
  window.scrollTo({ top: v.page, behavior: "instant" });
  if (x && (x.u || x.t)) { sit(created(l, x) || adder() || rowAt(l, 0)); return; }
  if (v.row) sit(l.find(function (c) { return rowName(c) === v.row; }) || rowAt(l, v.i));
 }
 // Board refresh (FR-KBN-079; architecture.md, Board refresh): with the drawer closed and no write
 // or drag in progress, the page's own address, filter included, is read again, and the columns
 // that the Work Items of dirty entered or left, or whose cards are others or in another order, take
 // the server's markup; the list takes it whole
 // (FR-VIEW-060)
 var reading = false;
 function refresh() {
  var ids, n, to = null;
  if (act || reading || !dirty.size || live.size || moving || drag || !host()) return;
  ids = dirty; dirty = new Set(); n = rev; reading = true;
  function again() { ids.forEach(function (w) { dirty.add(w); }); }
  get(location.href).then(function (r) {
   var u = r.headers.get("HX-Redirect");
   if (u) location.href = u;
   if (r.redirected) to = r.url;
   return good(r) ? r.text() : null;
  }).then(function (h) {
   var y = h === null ? null : parse(h);
   reading = false;
   if (h === null) again();
   else if (rev !== n || drag) { again(); refresh(); }
   else if (!(host().matches(".board") ? renew(ids, y.querySelector(".board")) : renewList(y, to))) again();
   else refresh();
   if (!reading) bulkShow();
  }, function () { reading = false; again(); bulkShow(); });
 }
 // False when the columns themselves changed and the page cannot be loaded again now, with the
 // drawer or a dialog open: the next closing tries again
 function renew(ids, y) {
  var b = d.querySelector(".board"), f = d.activeElement, spot = null, key = null, cs, ns, k;
  function cols(x) { return x ? columns(x) : []; }
  function name(c) { return c.dataset.columnId; }
  function total(c) { return c.querySelector("[data-column-count]").dataset.count; }
  function has(l, w) { return !!l.querySelector(':scope > [data-wiid="' + CSS.escape(w) + '"]'); }
  function wiids(x) { return [].map.call(x.querySelectorAll(":scope > [data-wiid]"), function (c) { return c.dataset.wiid; }); }
  // The list l shows the cards of m, the first ones of the server, in their order, as far as both go:
  // l can hold more, loaded since, and m one that l only loads next
  function alike(l, m) {
   var a = wiids(l), z = wiids(m), n = Math.min(a.length, z.length);
   return a.slice(0, n).join() === z.slice(0, n).join() && (a.length >= z.length || !!pagerIn(l)) && (a.length <= z.length || !!pagerIn(m));
  }
  function pagerIn(x) { return x.querySelector(":scope > .pager"); }
  // The Work Items of ids are all deleted, and the cards of l begin with those of m: only the count
  // changed, and the cards loaded after the first page stay
  function kept(l, m) {
   var a = wiids(l), z = wiids(m);
   return Array.from(ids).every(function (w) { return gone.has(w); }) && (a.length === z.length || (a.length > z.length && !!m.querySelector(":scope > .pager"))) &&
    z.every(function (w, i) { return w === a[i]; });
  }
  cs = cols(b); ns = cols(y);
  if (cs.map(name).join() !== ns.map(name).join()) {
   if (act || dialogOpen()) return false;
   if (ns.every(function (c) { return cs.map(name).indexOf(name(c)) >= 0; })) {
    // The columns left are all on the page: it takes their order and loses the others
    arrange(ns.map(name));
    cs = cols(b);
   }
  }
  if (cs.map(name).join() !== ns.map(name).join()) {
   try { sessionStorage.setItem(rkey(b), Math.round(b.scrollLeft) + (at ? " " + at.w : "")); } catch (x) { /* the board starts at its first column */ }
   location.reload();
   return true;
  }
  cs.forEach(function (c, i) {
   var n = ns[i], q = ":scope > .board-cards", g = ":scope > .board-column-header", l = c.querySelector(q), m = n.querySelector(q),
    h = c.querySelector(g), j = n.querySelector(g), same = total(c) === total(n), more = !!m.querySelector(":scope > .pager"), top = l.scrollTop, t = !same;
   // Gone from a response that has more cards, with the same count: it is beyond the cards read
   ids.forEach(function (w) { if (has(l, w) !== has(m, w) && !(has(l, w) && same && more)) t = true; });
   if (!alike(l, m)) t = true;
   if (!t) {
    l.querySelectorAll(":scope > [data-unsure]").forEach(function (x) { if (has(m, x.dataset.wiid)) x.removeAttribute("data-unsure"); });
    return;
   }
   if (kept(l, m)) {
    if (h.contains(f)) key = [j, [].indexOf.call(h.querySelectorAll("button"), f)];
    h.replaceWith(j);
    ends(l, m);
    c.classList.toggle("is-wip-exceeded", n.classList.contains("is-wip-exceeded"));
    collapse(c, c.classList.contains("is-collapsed"));
    htmx.process(j);
    return;
   }
   if (l.contains(f)) spot = f.closest(CARD) ? where(f.closest(CARD)) : { w: "", col: name(c), i: Infinity };
   if (h.contains(f)) key = [j, [].indexOf.call(h.querySelectorAll("button"), f)];
   if (window.Sortable && Sortable.get(l)) Sortable.get(l).destroy();
   h.replaceWith(j);
   l.replaceWith(m);
   c.classList.toggle("is-wip-exceeded", n.classList.contains("is-wip-exceeded"));
   collapse(c, c.classList.contains("is-collapsed"));
   m.scrollTop = top;
   htmx.process(j);
   htmx.process(m); // bind() follows
  });
  follow();
  k = key && key[0].querySelectorAll("button")[key[1]];
  if (spot) sit(seat(spot)); else if (k) k.focus({ preventScroll: true });
  return true;
 }
 // Opened again during the refresh: the card shown is now another element
 function follow() {
  var k;
  if (!act || act.isConnected) return;
  k = cardsOf(act.dataset.wiid);
  k = k.find(function (c) { return where(c).col === at.col; }) || k[0];
  if (k) { act = k; at = where(k); k.classList.add("is-active"); }
 }
 // The list of the page y, read again, with the counts of its state selector (FR-VIEW-060). to: the
 // address the server gave instead, when the page of the list shown no longer exists. The place in
 // the rows and in the window stays, and a focus lost with the old markup goes to the same row, else
 // to the one now at its place, else to the list; that of a link outside the rows, to the same link
 function renewList(y, to) {
  var b = host(), s = d.querySelector("[data-wi-states]"), z = y.querySelector("[data-wi-list]"), t = y.querySelector("[data-wi-states]"),
   f = d.activeElement, r = f && f.closest(CARD), i = -1, spot = null, x = b.querySelector(".wi-rows"), top = x ? x.scrollTop : 0, page = window.scrollY, sel = picked().map(function (i) { return i.value; }), g, k;
  function links(n) { return [].slice.call(n.querySelectorAll("a[href], button, input")); }
  // By its name, since the pages listed can change
  function name(n) { return n.getAttribute("aria-label") || (n.labels && n.labels[0] || n).textContent.trim(); }
  if (!z || !s || !t) return false;
  if (r) spot = where(r);
  else if (f === b) spot = at; // its last row was deleted, and the page now has others
  else if (s.contains(f)) { g = s; i = links(s).indexOf(f); }
  else if (b !== f && b.contains(f)) { g = b; k = name(f); }
  b.replaceChildren.apply(b, [].slice.call(z.childNodes));
  s.replaceChildren.apply(s, [].slice.call(t.childNodes));
  if (to) history.replaceState(history.state, "", to);
  htmx.process(b);
  htmx.process(s);
  pick(sel);
  x = b.querySelector(".wi-rows");
  if (x) x.scrollTop = top;
  window.scrollTo({ top: page, behavior: "instant" });
  follow();
  if (spot) {
   k = seat(spot);
   sit(f.matches("[data-bulk-item]") && k.querySelector("[data-bulk-item]") || k);
  } else if (g) {
   k = i < 0 ? links(b).find(function (n) { return !n.closest(CARD) && name(n) === k; }) : links(s)[i];
   if (!k) { k = b; b.tabIndex = -1; }
   k.focus({ preventScroll: true });
  }
  return true;
 }
 // Bulk edit of the list (FR-VIEW-090 to FR-VIEW-103; architecture.md, Bulk edit). DOM contract: the
 // button [data-bulk-open]; the panel form[data-wi-bulk][data-fields-url], shown WHILE the bulk edit is
 // on, with its fields [data-bulk-fields] in [data-bulk-body]; in the list, [data-bulk-all],
 // [data-bulk-count] and in each row the checkbox [data-bulk-item="<kind>"], a control of that form.
 // The checkboxes are the selection. bulkNext: it begins once the drawer is closed; bulkRun: it is
 // being applied; bulkEnd: its outcome, shown once the list is read again. bulkKinds: the kinds for
 // which the server was last asked what the bulk edit admits; its answer is in [data-bulk-admitted];
 // bulkAsks: that answer is awaited
 var BULK = "planner.list.bulk", bulkNext = false, bulkRun = false, bulkEnd = null, bulkKinds = "", bulkAsks = false;
 function bulkForm() { return d.querySelector("[data-wi-bulk]"); }
 function bulk() { var f = bulkForm(); return f && !f.hidden ? f : null; }
 function picks() { return [].slice.call(d.querySelectorAll("[data-bulk-item]")); }
 function picked() { return picks().filter(function (i) { return i.checked; }); }
 function pick(l) {
  picks().forEach(function (i) { i.checked = l.indexOf(i.value) >= 0; });
  bulkSync();
 }
 function bulkStart() {
  if (ask(bulkStart)) return;
  if (!act) { bulkOn(true); return; }
  bulkNext = true;
  if (!closing) drawer().hide();
 }
 // focus: the user chose "Bulk edit"; not on a page of the list opened with the bulk edit on
 function bulkOn(focus) {
  var f = bulkForm(), s = d.createElement("div");
  f.hidden = false;
  host().classList.add("is-bulk");
  // Its own element, as in loadPanel()
  s.className = "text-secondary";
  s.textContent = "Loading…";
  f.querySelector("[data-bulk-body]").replaceChildren(s);
  bulkKinds = "";
  htmx.ajax("GET", f.dataset.fieldsUrl, { source: s, target: s, swap: "outerHTML", fields: true });
  pick([]);
  if (focus) host().querySelector("[data-bulk-all]").focus();
 }
 function bulkOff() {
  var f = bulkForm();
  clear(f);
  f.hidden = true;
  host().classList.remove("is-bulk");
  f.querySelectorAll("[data-bulk-body], #wi-bulk-result").forEach(function (n) { n.replaceChildren(); });
  pick([]);
 }
 // The kinds of the selected Work Items
 function kindsPicked() { return Array.from(new Set(picked().map(function (i) { return i.dataset.bulkItem; }))).sort(); }
 // The controls follow the selection and the choices. Without a selection every field is disabled; a
 // field that the server does not admit for the kinds selected is too, and says why (FR-VIEW-096).
 // Until its answer comes the fields stay as they are and nothing can be sent
 function bulkSync() {
  var f = bulkForm(), l = picks(), p = picked(), n = p.length, a, w, k, x, tags, any;
  if (!f) return;
  d.querySelector("[data-bulk-open]").hidden = !f.hidden || !l.length;
  a = d.querySelector("[data-bulk-all]");
  a.checked = !!n && n === l.length;
  a.indeterminate = !!n && n < l.length;
  a.disabled = !l.length;
  d.querySelector("[data-bulk-count]").textContent = n;
  w = f.querySelector("[data-bulk-fields]");
  function id(x) { return d.getElementById("wi-bulk-" + x); }
  if (w) {
   w.disabled = !n;
   w.querySelector("[data-bulk-hint]").hidden = !!n;
   x = w.querySelector("[data-bulk-admitted]");
   k = kindsPicked().join(" ");
   if (k !== bulkKinds) {
    bulkKinds = k;
    bulkAsks = !!n;
    if (n) htmx.ajax("GET", x.dataset.url, { source: x, target: x, swap: "innerHTML", kinds: k });
   }
   ["sprint", "release", "parent"].forEach(function (y) {
    var why = n ? x.querySelector('[data-bulk-why="' + y + '"]') : null;
    id(y).disabled = !x.firstElementChild || !!why;
    id(y + "-why").textContent = why ? why.textContent : "";
    id(y + "-why").hidden = !why;
   });
   a = id("parent");
   // A parent found for other kinds is no choice for these
   k = a.selectedOptions[0].dataset.kind;
   if (n && !a.disabled && k && x.firstElementChild.dataset.parents.split(" ").indexOf(k) < 0) a.value = "";
   w.querySelector("[data-bulk-find]").hidden = a.disabled || a.value !== "find";
   tags = new Set();
   p.forEach(function (i) {
    i.closest(CARD).querySelectorAll("[data-card-tag]").forEach(function (t) { tags.add(t.dataset.cardTag); });
   });
   w.querySelectorAll("[data-bulk-tags]").forEach(function (g) {
    var b = id(g.dataset.bulkTags), c = [];
    g.querySelectorAll(".form-check").forEach(function (t) {
     var i = t.querySelector("input");
     i.disabled = g.dataset.bulkTags === "remove_tags" && !tags.has(i.value);
     t.toggleAttribute("data-tag-off", i.disabled);
     if (i.checked && !i.disabled) c.push(t.querySelector(".form-check-label").firstElementChild.cloneNode(true));
    });
    tagsShow(g);
    if (c.length) b.replaceChildren.apply(b, c); else b.textContent = "No change";
   });
   any = [].some.call(w.querySelectorAll("select, [data-bulk-tags] input[type=checkbox]"), function (c) {
    return !c.disabled && (c.options ? c.value && c.value !== "find" : c.checked);
   });
  }
  f.querySelector("[type=submit]").disabled = bulkRun || bulkAsks || !n || !any;
  f.querySelector("[data-bulk-cancel]").disabled = bulkRun;
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-bulk-open], [data-bulk-cancel], [data-bulk-parent]") : null, s, o;
  if (!b) return;
  if (b.hasAttribute("data-bulk-open")) bulkStart();
  else if (b.hasAttribute("data-bulk-cancel")) {
   bulkOff();
   bulkFocus();
  } else {
   s = d.getElementById("wi-bulk-parent");
   o = new Option("#" + b.dataset.bulkParent + " " + b.dataset.title, b.dataset.bulkParent);
   o.dataset.kind = b.dataset.kind;
   s.querySelectorAll("[data-kind]").forEach(function (x) { x.remove(); });
   s.add(o);
   s.value = o.value;
   // The change is the user's: it also takes away the error of the field
   s.dispatchEvent(new Event("change", { bubbles: true }));
   s.focus();
  }
 });
 // The focus after the bulk edit: its button, or the list when no row is left (FR-VIEW-103)
 function bulkFocus() {
  var b = d.querySelector("[data-bulk-open]");
  if (b.hidden) { b = host(); b.tabIndex = -1; }
  b.focus({ preventScroll: true });
 }
 d.addEventListener("change", function (e) {
  var t = e.target, f = bulk(), s;
  if (!f || t.form !== f && !t.matches("[data-bulk-all]")) return;
  if (t.matches("[data-bulk-all]")) picks().forEach(function (i) { i.checked = t.checked; });
  if (t.id === "wi-bulk-parent" && t.value === "find") {
   s = f.querySelector("[data-bulk-search]");
   s.value = "";
   d.getElementById("wi-bulk-parents").replaceChildren();
  }
  bulkSync();
  if (s) s.focus();
 });
 // Enter in a field, or on the checkbox of a row, would submit the form: only its button does
 d.addEventListener("keydown", function (e) {
  if (e.key === "Enter" && bulk() && e.target.matches("input") && e.target.form === bulk()) e.preventDefault();
 });
 d.addEventListener("htmx:config:request", function (e) {
  var c = e.detail && e.detail.ctx, f = bulk(), s = c && c.sourceElement, b = c && c.request.body, q;
  if (!f || !s) return;
  if (s === f && b.get("parent") === "find") b.delete("parent"); // nothing was found yet
  if (!s.matches("[data-bulk-search], [data-bulk-admitted]")) return;
  // They ask for the kinds selected, and the search for its text, not for the rest of the form
  q = s.value;
  Array.from(b.keys()).forEach(function (n) { b.delete(n); });
  if (q !== undefined) b.set("q", q);
  kindsPicked().forEach(function (n) { b.append("kind", n); });
 });
 function bulkBusy(on) {
  bulkRun = on;
  bulkForm().querySelector("[data-bulk-busy]").textContent = on ? "Updating…" : "";
  bulkSync();
 }
 d.addEventListener("htmx:before:request", function (e) {
  var c = e.detail && e.detail.ctx;
  if (!c || !bulkForm() || c.sourceElement !== bulkForm()) return;
  d.getElementById("wi-bulk-result").replaceChildren();
  bulkBusy(true);
 });
 d.addEventListener("htmx:finally:request", function (e) {
  var c = e.detail && e.detail.ctx;
  if (!c || !bulkForm()) return;
  // The fields could not be loaded: the error says so, not "Loading…"
  if (c.fields && !bulkForm().querySelector("[data-bulk-fields]")) bulkForm().querySelector("[data-bulk-body]").replaceChildren();
  if (c.kinds !== undefined && c.kinds === bulkKinds) {
   // Without an answer the server decides on each Work Item: only the fields in doubt stay disabled
   if (!c.response || c.response.status >= 400) c.sourceElement.replaceChildren();
   bulkAsks = false;
   bulkSync();
  }
  if (c.sourceElement !== bulkForm()) return;
  // Without an answer, or with a failure, the server may have made changes: the list is no longer sure
  if (!c.response || c.response.status >= 500) dirty.add("");
  bulkBusy(false);
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, f = bulk(), r, l, t;
  if (!f || !c || !c.response || c.response.status >= 400) return;
  if (c.sourceElement !== f) { bulkSync(); return; } // its fields, or a search
  r = d.getElementById("wi-bulk-result");
  // A Work Item deleted meanwhile: only its row still knows the title
  r.querySelectorAll("[data-bulk-untitled]").forEach(function (n) {
   var i = picks().find(function (x) { return x.value === n.dataset.bulkUntitled; });
   if (i) n.textContent += " " + i.getAttribute("aria-label");
  });
  l = [].map.call(r.querySelectorAll("[data-bulk-left]"), function (n) { return n.dataset.bulkLeft; });
  t = r.querySelector("[data-bulk-done]");
  pick(l);
  bulkEnd = function () {
   if (!t) {
    r.focus({ preventScroll: true });
    r.parentElement.scrollTop = 0;
    return;
   }
   bulkOff();
   say(t.textContent);
   bulkFocus();
  };
  dirty.add("");
  refresh();
 });
 // The list was read again, or could not be: the outcome is shown either way
 function bulkShow() {
  var f = bulkEnd;
  bulkEnd = null;
  if (f && bulk()) f();
 }
 // The bulk edit stays on from one page, state, order or filter of the list to another, all of them
 // links to its own path in the page, or its filter bar; a link of the navigation opens the list
 // without it (FR-VIEW-094)
 function bulkKeep() {
  if (!bulk()) return;
  try { sessionStorage.setItem(BULK, location.pathname); } catch (x) { /* the next page opens without it */ }
 }
 d.addEventListener("click", function (e) {
  var a = e.target.closest ? e.target.closest("#content a[href]") : null;
  if (a && a.pathname === location.pathname && !e.ctrlKey && !e.metaKey && !e.shiftKey) bulkKeep();
 });
 d.addEventListener("submit", function (e) { if (e.target.matches("[data-filter-bar]")) bulkKeep(); });
 function bulkInit() {
  var k = null;
  try { k = sessionStorage.getItem(BULK); sessionStorage.removeItem(BULK); } catch (x) { /* as above */ }
  if (k === location.pathname && bulkForm()) bulkOn(false); else bulkSync();
 }
 // Item page of a Work Item (FR-VIEW-065 to FR-VIEW-088). DOM contract: div[data-item-page][data-wiid]
 // [data-panel-url] holding the fixed bar [data-item-bar], the parts [data-item-part], which only the
 // server renders, the sections [data-panel-section] of the drawer and the status [data-item-status].
 // stale: something was saved since the page was read; behind: a part kept its markup because of an
 // open form; at0: the address whose content is shown; eye: the observer of the title
 var stale = false, behind = false, pulling = false, soon = 0, hush = 0, at0 = "", eye = null;
 function here() { return location.pathname + location.search; }
 function itemInit() {
  var p = page();
  if (!p) return;
  at0 = here();
  watchTitle();
  fillAll(p);
  // htmx may process the page only after this event, and the forms of the drafts open through it
  htmx.process(p);
  reopen(p.querySelector('[hx-get*="/panel/main?"]'), "main");
  if (d.getElementById("activity")) openComments(d.getElementById("activity"));
 }
 // FR-VIEW-069: the bar shows while the title is above the window
 function watchTitle() {
  var b = page().querySelector("[data-item-bar]"), t = d.getElementById("wi-page-title");
  if (eye) eye.disconnect();
  if (!b || !t) return;
  eye = new IntersectionObserver(function (l) {
   var i = l[l.length - 1];
   b.hidden = i.isIntersecting || i.boundingClientRect.top > 0;
  });
  eye.observe(t);
 }
 // FR-VIEW-075, FR-VIEW-103: "Saved", or what a bulk edit did, seen for some seconds and announced; ""
 // takes it away
 function say(t) {
  var s = d.querySelector("[data-item-status]");
  clearTimeout(hush);
  if (!s) return;
  s.textContent = t;
  s.classList.toggle("visually-hidden", !t);
  s.classList.toggle("wi-page-saved", !!t);
  if (t) hush = setTimeout(function () { say(""); }, 4000);
 }
 // Back and Forward between two states of the activity: the page of the address is loaded, instead of
 // htmx's own restoration, which would leave the script without its page; the drafts keep the text
 window.addEventListener("popstate", function () { if (page() && here() !== at0) location.reload(); });
 d.addEventListener("htmx:before:history:restore", function (e) { if (page()) e.preventDefault(); });
 // A refusal has none of the elements that hx-select looks for in the page asked for
 d.addEventListener("htmx:after:request", function (e) {
  var c = e.detail && e.detail.ctx;
  if (c && c.select && c.response.status >= 400) c.select = null;
 });
 // "Edit" while its form is open would replace what is typed: it leads to the form instead
 d.addEventListener("htmx:config:request", function (e) {
  var c = e.detail && e.detail.ctx, t = c && c.target;
  if (!page() || c.request.method !== "GET" || !t || !t.matches || !t.matches("form[data-restore]") || t.contains(c.sourceElement)) return;
  e.preventDefault();
  t = t.querySelector("[data-edit-focus]");
  if (t) go(t);
 });
 // A control in markup that another replaces: found again by what it does, else by its place
 function controls(r) {
  return [].filter.call(r.querySelectorAll("a[href], button, input:not([type=hidden]), select, textarea, summary"), function (n) {
   return !n.disabled && !n.closest(".modal, [hidden]");
  });
 }
 // The order link asks for what the current filter asks for once it was used, so it has a name of its own
 function does(n) { return n.id || (n.dataset.activityOrder && "order") || n.getAttribute("hx-get") || n.getAttribute("data-bs-target") || n.getAttribute("aria-label") || n.textContent.trim(); }
 function trace(a, r) { return a && a !== r && r.contains(a) ? { k: does(a), i: controls(r).indexOf(a) } : null; }
 function track(o, r) {
  var l = controls(r);
  return l.find(function (n) { return does(n) === o.k; }) || l[o.i] || null;
 }
 // FR-VIEW-075: after a write the page's own address is read again and every part that depends on it
 // takes the server's markup. The reading waits for the writes that run and for an open dialog or
 // menu, and starts again when a write or another address overtakes it; one that fails is silent
 function waits() {
  return live.size || d.body.classList.contains("modal-open") || page().querySelector(".dropdown-menu.show, .htmx-request");
 }
 function update() {
  var n = rev, a = here(), to = null;
  clearTimeout(soon);
  if (!stale || pulling || !page()) return;
  if (waits()) { soon = setTimeout(update, 200); return; }
  stale = false; pulling = true;
  get(location.href).then(function (r) {
   if (r.redirected) to = r.url;
   return good(r) ? r.text() : null;
  }).then(function (h) {
   pulling = false;
   if (h === null) return;
   if (stale || rev !== n || here() !== a || waits()) { stale = true; update(); }
   else renewPage(parse(h), to);
  }, function () { pulling = false; });
 }
 // An open form closed without a save: what it kept from being brought up to date can be now
 function freed() { if (page() && behind) { stale = true; update(); } }
 // All that surrounds the element o of r becomes what surrounds its counterpart z in x; o itself
 // stays in place, with its focus, its text and its selection
 function around(r, o, x, z) {
  var l, i;
  for (; o !== r && z !== x; o = o.parentElement, z = z.parentElement) {
   [].slice.call(o.parentElement.childNodes).forEach(function (n) { if (n !== o) n.remove(); });
   l = [].slice.call(z.parentElement.childNodes);
   i = l.indexOf(z);
   o.before.apply(o, l.slice(0, i));
   o.after.apply(o, l.slice(i + 1));
   l.forEach(function (n) { if (n !== z && n.nodeType === 1) htmx.process(n); });
  }
 }
 // y: the page read again; to: the address the server gave instead, when a page of a list shown no
 // longer exists. The form of a new comment, the comments being edited and a select that has the focus
 // stay as they are, with the rest of their part renewed around them; a part with another open form, the
 // open list of tags or an error is left alone, and so is an activity whose page read again no longer
 // holds a comment being edited
 function renewPage(y, to) {
  var p = page(), q = y.querySelector("[data-item-page]"), f = d.activeElement, b = p.querySelector("[data-item-bar]"), t = null;
  if (!q) return;
  behind = false;
  if (to) history.replaceState(history.state, "", to);
  at0 = here();
  p.querySelectorAll("[data-item-part], [data-panel-section]").forEach(function (r) {
   var x = r.id && q.querySelector("#" + CSS.escape(r.id)), s = ".wi-activity-new:has(form)", o, z, k, l;
   if (!x) return;
   o = r.querySelector(s); z = x.querySelector(s);
   if (!o && f.matches("[data-autosave]") && r.contains(f)) { o = f; z = x.querySelector("[data-autosave]"); }
   l = o && z ? [[o, z]] : [];
   r.querySelectorAll(".wi-activity-list > [data-restore]").forEach(function (n) {
    var y = x.querySelector("#" + CSS.escape(n.id));
    if (y) l.push([n, y]);
   });
   if (r.matches("[data-restore]") || [].some.call(r.querySelectorAll("[data-restore], [data-form-slot] > *, .wi-panel-tags-list:not([hidden]), [data-error-box] > *"),
    function (n) { return !l.some(function (i) { return i[0].contains(n); }); })) { behind = true; return; }
   // Only the one with the focus must not leave its place; the others go to theirs in the new markup
   k = l.find(function (i) { return i[0].contains(f); }) || l[0];
   l.forEach(function (i) { if (i !== k) i[1].replaceWith(i[0]); });
   o = k && k[0]; z = k && k[1];
   k = o && o.contains(f) ? null : trace(f, r);
   if (o) { around(r, o, x, z); x = r; } else {
    r.replaceWith(x);
    htmx.process(x);
    if (f === r) { x.tabIndex = -1; t = x; }
   }
   if (k) { t = track(k, x); if (!t) { t = x; x.tabIndex = -1; } }
  });
  if (b && q.querySelector("[data-item-bar]")) b.replaceChildren.apply(b, [].slice.call(q.querySelector("[data-item-bar]").childNodes));
  d.title = y.title;
  watchTitle();
  fillAll(p);
  if (t) t.focus({ preventScroll: true });
 }
 // Keyboard (FR-KBN-052): Up/Down in the column; Left/Right to the nearest column showing cards,
 // same index or its last card; Enter does what a click on the card does. Only while a card itself
 // has the focus. In the lists Left and Right do nothing (FR-VIEW-061, FR-SPR-047)
 function shownCards(c) { return c.classList.contains("is-collapsed") ? [] : [].slice.call(c.querySelectorAll(CARD + ", " + PLAN)); }
 d.addEventListener("keydown", function (e) {
  var c = e.target, k = e.key, l, i, cs, j, s, n, t;
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !c.matches || !c.matches(CARD + ", " + PLAN)) return;
  if (k === "Enter") { e.preventDefault(); choose(c); return; }
  l = shownCards(groupOf(c)); i = l.indexOf(c);
  if (k === "ArrowUp") t = l[i - 1];
  else if (k === "ArrowDown") t = l[i + 1];
  else if ((k === "ArrowLeft" || k === "ArrowRight") && c.closest(".board")) {
   cs = [].slice.call(c.closest(".board").querySelectorAll(":scope > .board-column"));
   s = k === "ArrowLeft" ? -1 : 1;
   for (j = cs.indexOf(c.closest(".board-column")) + s; j >= 0 && j < cs.length && !t; j += s) {
    n = shownCards(cs[j]);
    if (n.length) t = n[Math.min(i, n.length - 1)];
   }
  } else return;
  e.preventDefault();
  if (t) { t.focus({ preventScroll: true }); t.scrollIntoView({ block: "nearest", inline: "nearest" }); }
 });

 // Board switcher (FR-KBN-053, FR-KBN-054): the server searches, and the script chooses nothing of the
 // list. sought: the text whose boards the list shows, by input; chose: Enter or Down pressed before
 // the boards of the text typed came
 var sought = new WeakMap(), chose = null;
 // Down goes to the first item, Enter opens the first board
 function boardKey(i, k) {
  var t = i.closest(".dropdown-menu").querySelector(k === "Enter" ? "[data-board-group] .dropdown-item" : ".dropdown-item");
  if (!t) return;
  if (k === "Enter") t.click(); else t.focus();
 }
 d.addEventListener("input", function (e) {
  if (e.target.matches && e.target.matches("[data-board-search]")) chose = null;
 });
 d.addEventListener("htmx:config:request", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.sourceElement;
  if (s && s.matches("[data-board-search]")) c.sought = s.value;
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, k = chose;
  if (!c || c.sought === undefined || !c.response || c.response.status >= 400) return;
  sought.set(c.sourceElement, c.sought);
  if (!k || c.sourceElement.value !== c.sought) return;
  chose = null;
  boardKey(c.sourceElement, k);
 });
 d.addEventListener("shown.bs.dropdown", function (e) {
  var w = e.target.closest && e.target.closest("[data-board-switcher]"), i = w && w.querySelector("[data-board-search]");
  if (i) i.focus();
 });
 d.addEventListener("hidden.bs.dropdown", function (e) {
  var w = e.target.closest && e.target.closest("[data-board-switcher]"), i = w && w.querySelector("[data-board-search]");
  chose = null;
  if (i && i.value) { i.value = ""; i.dispatchEvent(new Event("input", { bubbles: true })); }
 });
 // Bootstrap's dropdown keys ignore an input
 d.addEventListener("keydown", function (e) {
  var i = e.target;
  if (!i.matches || !i.matches("[data-board-search]") || (e.key !== "ArrowDown" && e.key !== "Enter")) return;
  e.preventDefault();
  if ((sought.get(i) || "") === i.value) boardKey(i, e.key); else chose = e.key;
 });

 // Filter bar (FR-VIEW-035…048, FR-VIEW-047): form[data-filter-bar] with token pills in
 // [data-filter-tokens], each holding its hidden input; [data-filter-input] (name="search") is a
 // combobox over [data-filter-menu], filled from data-filter-values-url: the fields, then the
 // operators of the chosen field, then its values (q = the typed text). A chosen value adds the
 // token its suggestion carries in template[data-filter-token], rendered by the server. Text
 // typed while the fields are listed is the free text: it is put aside while a token is built
 // and comes back once the token is chosen or abandoned.
 // The bar of the other lists has no address of suggestions: its three steps are in the page,
 // template[data-filter-step], the last two of the field data-filter-for (FR-SPR-043). A step with
 // data-filter-day has no value to choose: [data-filter-date], in the token in progress, takes the
 // day, and the step holds the token to complete with it (FR-AUD-030). A form with data-filter-ask is
 // asked for before the page is left, so that its refusal is shown there (FR-AUD-031)
 var fst = new WeakMap();
 function fel(f, a) { return f.querySelector("[data-filter-" + a + "]"); }
 function fs(f) {
  var s = fst.get(f), t;
  if (!s) {
   t = fel(f, "tokens");
   s = { n: 0, hi: -1, field: null, op: null, saved: null, timer: 0, snap: t ? t.innerHTML : "" };
   fst.set(f, s);
  }
  return s;
 }
 function fopts(f) {
  return [].filter.call(fel(f, "menu").querySelectorAll("[data-filter-field], [data-filter-op], [data-filter-value]"), function (o) { return !o.hidden; });
 }
 function fhi(f, k) {
  var s = fs(f), i = fel(f, "input"), l = fopts(f);
  if (k >= l.length) k = l.length - 1;
  l.forEach(function (o, j) { o.classList.toggle("active", j === k); o.setAttribute("aria-selected", j === k ? "true" : "false"); });
  s.hi = k;
  if (l[k]) { i.setAttribute("aria-activedescendant", l[k].id); l[k].scrollIntoView({ block: "nearest" }); }
  else i.removeAttribute("aria-activedescendant");
 }
 function fopen(f, on) {
  var m = fel(f, "menu"), i = fel(f, "input");
  on = on && [].some.call(m.children, function (c) { return !c.hidden; });
  m.classList.toggle("show", on);
  i.setAttribute("aria-expanded", on ? "true" : "false");
  if (!on) fhi(f, -1);
 }
 // Operators are narrowed here by the typed text (the start of their label: "=", "!=", "||");
 // values by the server (q); the fields are always all listed
 function fnarrow(f) {
  var s = fs(f), q = fel(f, "input").value.toLowerCase();
  if (!s.field || s.op) return;
  [].forEach.call(fel(f, "menu").querySelectorAll("[data-filter-op]"), function (o) {
   o.hidden = (o.dataset.filterLabel || o.textContent.trim()).toLowerCase().indexOf(q) !== 0;
  });
  fhi(f, q ? 0 : -1);
 }
 // The suggestions h, rendered by the server, take the place of those in the menu
 function fput(f, h) {
  var s = fs(f), m = fel(f, "menu");
  m.innerHTML = h;
  [].forEach.call(m.querySelectorAll("[data-filter-field], [data-filter-op], [data-filter-value]"), function (o, k) {
   o.id = m.id + "-opt-" + k;
   o.setAttribute("role", "option");
   o.tabIndex = -1;
  });
  s.hi = -1;
  fnarrow(f);
  fopen(f, d.activeElement === fel(f, "input"));
 }
 function fload(f) {
  var s = fs(f), i = fel(f, "input"), a = f.dataset.filterValuesUrl, n = ++s.n, u;
  if (!a) {
   u = fstep(s);
   if (u && u.hasAttribute("data-filter-day")) fday(f, true);
   else if (u) fput(f, u.innerHTML);
   return;
  }
  u = new URL(a, location.href);
  if (s.field) u.searchParams.set("field", s.field);
  if (s.op) { u.searchParams.set("op", s.op); u.searchParams.set("q", i.value); }
  fetch(u, { headers: { "HX-Request": "true" }, credentials: "same-origin" }).then(function (r) {
   return r.ok ? r.text() : null;
  }).then(function (h) {
   if (n === s.n && h !== null) fput(f, h);
  }, function () { /* no suggestions */ });
 }
 function fstep(s) {
  return d.querySelector('template[data-filter-step="' + (s.op ? "value" : s.field ? "op" : "field") + '"]' + (s.field ? '[data-filter-for="' + s.field + '"]' : ""));
 }
 // The input of a day takes the place of the text input, or gives it back
 function fday(f, on) {
  var p = fel(f, "date"), i = fel(f, "input"), b;
  if (!p || p.hidden !== on) return;
  p.hidden = !on; i.hidden = on;
  b = p.querySelector("input");
  b.value = "";
  if (!on) return;
  b.setAttribute("aria-label", fs(f).fieldLabel + ", day in UTC");
  fput(f, "");
  b.focus();
 }
 // The day given completes its token; for an empty or incomplete one the browser says why
 function fdayadd(f) {
  var s = fs(f), b = fel(f, "date").querySelector("input"), t, x;
  if (!b.reportValidity()) return false;
  t = fstep(s).content.firstElementChild.cloneNode(true);
  t.querySelector("input").value = t.querySelector(".filter-token-value").textContent = b.value;
  x = t.querySelector("[data-filter-remove]");
  x.setAttribute("aria-label", x.getAttribute("aria-label") + " " + b.value);
  fonly(f, s.field);
  fel(f, "tokens").appendChild(t);
  fdone(f);
  fel(f, "input").focus();
  return true;
 }
 // No token of the key k is left: the one that follows takes its place
 function fonly(f, k) {
  [].forEach.call(fel(f, "tokens").querySelectorAll("input"), function (n) {
   if (n.name === k) n.closest("[data-filter-token]").remove();
  });
 }
 function fpend(f) {
  var s = fs(f), p = fel(f, "pending"), a, b;
  if (!p) return;
  p.hidden = !s.field;
  a = p.querySelector("[data-filter-pending-field]"); b = p.querySelector("[data-filter-pending-op]");
  if (a) a.textContent = s.field ? s.fieldLabel : "";
  if (b) b.textContent = s.op ? s.opLabel : "";
 }
 // The token in progress ends (chosen or abandoned): the free text typed before comes back
 function fdone(f) {
  var s = fs(f), i = fel(f, "input");
  if (!s.field) return;
  s.field = s.op = null;
  i.value = s.saved || "";
  s.saved = null;
  fday(f, false);
  fpend(f);
 }
 function fpick(f, o) {
  var s = fs(f), i = fel(f, "input"), t = o.querySelector("template[data-filter-token]"), l = fel(f, "tokens"),
   k = o.dataset.filterKey, v = o.dataset.filterValue;
  if (o.hasAttribute("data-filter-field")) {
   s.saved = i.value; i.value = "";
   s.field = o.dataset.filterField; s.fieldLabel = o.dataset.filterLabel || o.textContent.trim(); s.op = null;
  } else if (o.hasAttribute("data-filter-op")) {
   if (!s.field) return;
   s.op = o.dataset.filterOp; s.opLabel = o.dataset.filterLabel || o.textContent.trim(); i.value = "";
  } else {
   if (!t || !k) return;
   if (o.hasAttribute("data-filter-single")) fonly(f, k);
   if (![].some.call(l.querySelectorAll("input"), function (n) { return n.name === k && n.value === v; }))
    l.appendChild(t.content.firstElementChild.cloneNode(true));
   fdone(f);
  }
  fpend(f);
  i.focus();
  fload(f);
 }
 function fbar(n) { return n && n.closest ? n.closest("[data-filter-bar]") : null; }
 d.addEventListener("focusin", function (e) {
  var f = fbar(e.target);
  if (f && e.target.matches("[data-filter-input]")) fload(f);
 });
 d.addEventListener("focusout", function (e) {
  var f = fbar(e.target);
  if (f && !(e.relatedTarget && f.contains(e.relatedTarget))) fopen(f, false);
 });
 d.addEventListener("input", function (e) {
  var f = fbar(e.target), s;
  if (!f || !e.target.matches("[data-filter-input]")) return;
  s = fs(f);
  if (s.op) { clearTimeout(s.timer); s.timer = setTimeout(function () { fload(f); }, 250); }
  else if (s.field) { fnarrow(f); fopen(f, true); }
 });
 d.addEventListener("keydown", function (e) {
  var i = e.target, f = fbar(i), s, m, l, t;
  if (!f || !i.matches("[data-filter-input]") || e.altKey || e.ctrlKey || e.metaKey) return;
  s = fs(f); m = fel(f, "menu"); l = fopts(f);
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
   e.preventDefault();
   if (!m.classList.contains("show")) { fopen(f, true); return; }
   fhi(f, Math.max(0, Math.min(l.length - 1, s.hi + (e.key === "ArrowDown" ? 1 : -1))));
  } else if (e.key === "Enter" && m.classList.contains("show") && l[s.hi]) {
   e.preventDefault();
   fpick(f, l[s.hi]);
  } else if (e.key === "Escape" && (m.classList.contains("show") || s.field)) {
   e.preventDefault();
   if (m.classList.contains("show")) fopen(f, false); else { fdone(f); fload(f); }
  } else if (e.key === "Backspace" && i.value === "") {
   // the operator, then the field of the token in progress, else the last token
   e.preventDefault();
   if (s.op) { s.op = null; fpend(f); fload(f); }
   else if (s.field) { fdone(f); fload(f); }
   else { t = f.querySelectorAll("[data-filter-tokens] [data-filter-token]"); if (t.length) t[t.length - 1].remove(); }
  }
 });
 d.addEventListener("keydown", function (e) {
  var f = fbar(e.target);
  if (!f || !e.target.closest("[data-filter-date]")) return;
  if (e.key === "Escape") { e.preventDefault(); fdone(f); fel(f, "input").focus(); }
  else if (e.key === "Enter" && e.target.matches("input")) { e.preventDefault(); fdayadd(f); }
 });
 d.addEventListener("mousedown", function (e) {
  if (fbar(e.target) && e.target.closest("[data-filter-menu]")) e.preventDefault();
 });
 d.addEventListener("click", function (e) {
  var f = fbar(e.target), o, t;
  if (!f) return;
  o = e.target.closest("[data-filter-field], [data-filter-op], [data-filter-value]");
  if (o && o.closest("[data-filter-menu]")) { fpick(f, o); return; }
  if (e.target.closest("[data-filter-add]")) { fdayadd(f); return; }
  o = e.target.closest("[data-filter-remove]");
  if (o) {
   // an applied token (rendered by the server) is removed and the filter applied again, as its
   // link does without script; a token added on this page is only removed
   e.preventDefault();
   fs(f);
   t = o.closest("[data-filter-token]");
   if (t) {
    o = t.hasAttribute("data-filter-applied");
    t.remove();
    if (o) { f.requestSubmit(); return; }
   }
   fel(f, "input").focus();
   return;
  }
  if (e.target.closest(".filter-bar-box") && !e.target.closest("a, button, input")) fel(f, "input").focus();
 });
 // Submission is a full-page GET (the server answers 303 to the canonical address); a token in
 // progress is dropped and the free text typed before it comes back, but a day given and not added
 // yet counts, and with an incomplete one nothing is sent (FR-AUD-030)
 d.addEventListener("submit", function (e) {
  var f = e.target, b;
  if (!f.matches || !f.matches("[data-filter-bar]")) return;
  b = fel(f, "date");
  b = b && !b.hidden && b.querySelector("input");
  if (b && (b.value || b.validity.badInput) && !fdayadd(f)) { e.preventDefault(); return; }
  fdone(f);
  fopen(f, false);
  if (!f.hasAttribute("data-filter-ask")) return;
  e.preventDefault();
  fask(f);
 });
 // The server answers with the address of the list to open, or with a refusal, which takes the focus.
 // Without an answer the browser sends the form, and says why it cannot. A field named "action" hides
 // the property of the form
 function fask(f) {
  var s = fs(f);
  if (s.asked) return;
  s.asked = true;
  clear(null);
  get(f.getAttribute("action") + "?" + new URLSearchParams(new FormData(f))).then(function (r) {
   return refused(r, fel(f, "input"));
  }, function () { f.submit(); }).finally(function () { s.asked = false; });
 }
 // FR-PLT-017: Cancel (type reset) restores the pills and hidden inputs the page was rendered with
 d.addEventListener("reset", function (e) {
  var f = e.target, s, t;
  if (!f.matches || !f.matches("[data-filter-bar]")) return;
  s = fs(f);
  s.field = s.op = s.saved = null;
  fday(f, false);
  fpend(f);
  fopen(f, false);
  t = d.createElement("template");
  t.innerHTML = s.snap;
  fel(f, "tokens").replaceChildren(t.content);
  // The values refused are gone, and their refusal with them (FR-AUD-031)
  if (f.hasAttribute("data-filter-ask")) clear(null);
 });
 d.addEventListener("DOMContentLoaded", function () { bind(d); faceKeep(); boardInit(); placeBack(); itemInit(); bulkInit(); });
 d.addEventListener("htmx:after:process", function (e) { bind(e.target); });
 // Tag picker (FR-KBN-072; architecture.md, Board page, Tag picker; macro tag_picker): a select-only
 // combobox (WAI-ARIA APG). The button [data-tag-picker] keeps the focus and holds the value; its
 // list is a popover, in the top layer, so the dialog does not clip it. pk: the open picker, with
 // hi the active option, q the text typed and t the time of its last key
 var pk = null;
 function plist(b) { return d.getElementById(b.getAttribute("aria-controls")); }
 function popts(b) { return [].filter.call(plist(b).children, function (o) { return !o.hidden; }); }
 function pname(o) { return o.getAttribute("aria-label"); }
 // Chooses the offered tag v, else none
 function pset(b, v) {
  var l = popts(b), o = l.find(function (x) { return x.dataset.tagOption === v; }), i = d.getElementById(b.id + "-value"),
   t = o ? pname(o) : l.length ? b.dataset.prompt : b.dataset.none;
  b.value = o ? v : "";
  if (i) i.value = b.value;
  [].forEach.call(plist(b).children, function (x) { x.setAttribute("aria-selected", x === o ? "true" : "false"); });
  // The pill of the option, as the server rendered it (A17)
  b.replaceChildren(o ? o.firstElementChild.cloneNode(true) : t);
  b.setAttribute("aria-label", b.dataset.label + ", " + t);
  b.setAttribute("aria-disabled", l.length ? "false" : "true");
 }
 // Below the button, or above it when there is more room there; no wider than the dialog
 function pplace() {
  var m = pk.m, r = pk.b.getBoundingClientRect(), x = pk.b.closest(".modal-content").getBoundingClientRect(), h, up, room;
  function set(k, v) { m.style.setProperty("--picker-" + k, v + "px"); }
  set("left", r.left);
  set("min-width", r.width);
  set("max-width", x.right - r.left - 8);
  h = Math.min(m.scrollHeight, 320);
  room = window.innerHeight - r.bottom - 12;
  up = h > room && r.top - 12 > room;
  if (up) room = r.top - 12;
  set("max-height", Math.min(room, 320));
  set("top", up ? r.top - 4 - Math.min(h, room) : r.bottom + 4);
 }
 function phi(o) {
  if (pk.hi) pk.hi.classList.remove("active");
  pk.hi = o;
  o.classList.add("active");
  pk.b.setAttribute("aria-activedescendant", o.id);
  o.scrollIntoView({ block: "nearest" });
 }
 function popen(b, o) {
  var l = popts(b);
  if (!l.length) return;
  pk = { b: b, m: plist(b), hi: null, q: "", t: 0 };
  pk.m.showPopover();
  pplace();
  b.setAttribute("aria-expanded", "true");
  phi(o || l.find(function (x) { return x.dataset.tagOption === b.value; }) || l[0]);
 }
 function pclose() {
  var p = pk;
  pk = null;
  p.hi.classList.remove("active");
  p.b.removeAttribute("aria-activedescendant");
  p.b.setAttribute("aria-expanded", "false");
  if (p.m.isConnected) p.m.hidePopover();
 }
 function ppick(o) {
  var b = pk.b, v = o.dataset.tagOption;
  pclose();
  if (v === b.value) return;
  pset(b, v);
  b.dispatchEvent(new Event("change", { bubbles: true }));
 }
 // Type-ahead on the written form: the text typed within half a second; one letter, also when
 // repeated, goes on to the next tag that starts with it
 function ptype(c) {
  var l = popts(pk.b), i = l.indexOf(pk.hi), n = Date.now(), o;
  function from(k, q) {
   return l.slice(k).concat(l.slice(0, k)).find(function (x) { return pname(x).toLowerCase().indexOf(q) === 0; });
  }
  pk.q = n - pk.t > 500 ? c : pk.q + c;
  pk.t = n;
  if (pk.q.length > 1) o = from(i, pk.q);
  if (!o && pk.q === c.repeat(pk.q.length)) o = from(i + 1, c);
  if (o) phi(o);
 }
 // Taken on its way down, so that Esc closes the list and not the dialog (FR-KBN-067)
 d.addEventListener("keydown", function (e) {
  var b = e.target.closest && e.target.closest("[data-tag-picker]"), k = e.key, on, l, i;
  if (!b || e.ctrlKey || e.metaKey) return;
  on = !!pk && pk.b === b;
  if (k === "Tab") { if (on) ppick(pk.hi); return; }
  if (k === "Escape") {
   if (!on) return;
   e.preventDefault();
   e.stopPropagation();
   pclose();
   return;
  }
  l = popts(b);
  i = on ? l.indexOf(pk.hi) : -1;
  if (k === "Enter" || k === " ") {
   e.preventDefault();
   if (e.repeat) return;
   if (on) ppick(pk.hi); else popen(b);
  } else if (k === "ArrowDown" || k === "ArrowUp") {
   e.preventDefault();
   if (!on) popen(b);
   else if (e.altKey) { if (k === "ArrowUp") ppick(pk.hi); }
   else phi(l[Math.max(0, Math.min(l.length - 1, i + (k === "ArrowDown" ? 1 : -1)))]);
  } else if (k === "Home" || k === "End") {
   e.preventDefault();
   i = k === "Home" ? 0 : l.length - 1;
   if (on) phi(l[i]); else popen(b, l[i]);
  } else if (k.length === 1 && !e.altKey) {
   e.preventDefault();
   if (!on) popen(b);
   if (pk) ptype(k.toLowerCase());
  }
 }, true);
 // The key that opened or chose is not also a click of the button
 d.addEventListener("keyup", function (e) {
  if (e.key === " " && e.target.closest && e.target.closest("[data-tag-picker]")) e.preventDefault();
 });
 // The focus stays on the button while the list is used, and the list closes when it leaves
 d.addEventListener("mousedown", function (e) { if (pk && pk.m.contains(e.target)) e.preventDefault(); });
 d.addEventListener("focusout", function (e) { if (pk && e.target === pk.b) pclose(); });
 d.addEventListener("click", function (e) {
  var b = e.target.closest && e.target.closest("[data-tag-picker]"), o = e.target.closest && e.target.closest("[data-tag-option]");
  if (b) {
   b.focus({ preventScroll: true }); // Safari does not focus a button that is clicked
   if (pk) pclose(); else popen(b);
  } else if (o && pk) ppick(o);
 });
 // The list follows its button, and closes when the button scrolls out of the dialog's view
 function pfollow(e) {
  var r, v;
  if (!pk || e.target === pk.m) return;
  r = pk.b.getBoundingClientRect();
  v = pk.b.closest(".modal-body").getBoundingClientRect();
  if (r.bottom < v.top || r.top > v.bottom) pclose(); else pplace();
 }
 window.addEventListener("resize", pfollow);
 d.addEventListener("scroll", pfollow, true);
 // Board tag columns (W7): add, remove; submitted as repeated "tag", in the order of the rows. The
 // picker offers the tags with no column in the list, in the order of the project (FR-KBN-066)
 function offer(f) {
  var s = f.querySelector("[data-tag-picker]"), used = new Set();
  f.querySelectorAll('[data-tag-cols] input[name="tag"]').forEach(function (i) { used.add(i.value); });
  [].forEach.call(plist(s).children, function (o) { o.hidden = used.has(o.dataset.tagOption); });
  pset(s, s.value);
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest && e.target.closest("[data-col]"), a, f, l, i, s, n;
  if (!b || !b.form) return;
  a = b.dataset.col; f = b.form; l = f.querySelector("[data-tag-cols]"); i = b.closest("li");
  s = f.querySelector("[data-tag-picker]");
  if (a === "del") {
   n = i.nextElementSibling || i.previousElementSibling;
   i.remove();
   offer(f);
   (n ? n.querySelector('[data-col="del"]') : s).focus();
  } else if (a === "add") {
   if (!s.value) { mark(s, b.dataset.addMessage, "REQUIRED"); s.focus(); return; }
   // The column item of the chosen tag, pill included, as the server rendered it (A17)
   n = f.querySelector('[data-tag-tpl="' + CSS.escape(s.value) + '"]');
   if (!n) return;
   l.appendChild(n.content.firstElementChild.cloneNode(true));
   unmark(s);
   offer(f);
   l.lastElementChild.scrollIntoView({ block: "nearest" });
  }
 });
 // Blocking link (FR-VIEW-078): the result chosen carries the address of its link; with none chosen the
 // search is marked and nothing is sent
 d.addEventListener("submit", function (e) {
  var f = e.target, i, q;
  if (!f.matches || !f.matches("[data-links-form]")) return;
  e.preventDefault();
  i = [].find.call(f.elements, function (n) { return n.dataset.blockUrl && n.checked; });
  if (i) { htmx.ajax("PUT", i.dataset.blockUrl, { source: f, headers: hdr() }); return; }
  q = scopeOf(f).querySelector('[data-error-for="wiid"]');
  clear(f);
  mark(q, f.dataset.wiidMessage, "MISSING");
  last = { s: scopeOf(f), b: e.submitter };
  go(q);
 });
 // WEBSITE forms (FR-PLT-013 to FR-PLT-018): no Cancel action sends a request.
 // The confirm dialog that holds the source of a request; hidden through Bootstrap (bundled by
 // Tabler as tabler.Modal), which removes its backdrop even once the dialog left the page
 function modalOf(e) { return e && e.closest ? e.closest(".modal") : null; }
 var own = new WeakSet();
 function hide(m) {
  var M = window.tabler && window.tabler.Modal, i = m && M && M.getInstance(m);
  if (i) { own.add(m); i.hide(); }
 }
 // FR-PLT-013: a confirm dialog dismissed by the user (its Cancel action, its close button,
 // Escape or the backdrop) discards what was entered in it: its forms get back their rendered
 // values (the empty release date) and its field messages go. Not when hide() closed it: the
 // response replaces its content, or the alert of a refusal takes over
 d.addEventListener("show.bs.modal", function (e) { own.delete(e.target); });
 // The control that opened a dialog, or the button of the menu that holds it: a menu item is
 // hidden again by the time the dialog closes
 function opener(n) {
  var g = n && n.closest(".dropdown-menu") && n.closest(".dropdown");
  return (g && g.querySelector('[data-bs-toggle="dropdown"]')) || n;
 }
 d.addEventListener("hidden.bs.modal", function (e) {
  var m = e.target, mine = own.delete(m), a = d.activeElement, b;
  if (!mine) {
   [].forEach.call(m.querySelectorAll("form"), function (f) { f.reset(); });
   [].forEach.call(m.querySelectorAll(".is-invalid"), unmark);
  }
  // A dialog opened from a menu (the user's, a column's, the tags of the drawer): Bootstrap
  // returns the focus to no hidden item, so the button of the menu takes it. For a column also
  // after the operation, unless the alert of a refusal has the focus
  if (mine && (!m.closest(".board-column") || (a && a !== d.body && !m.contains(a)))) return;
  b = d.querySelector('.dropdown-menu [data-bs-target="#' + CSS.escape(m.id) + '"]');
  if (b) opener(b).focus({ preventScroll: true });
 });
 // Form dialogs (FR-KBN-066 to FR-KBN-069; architecture.md, Board page): the response to the GET
 // of a [data-dialog-slot] is a dialog, shown once swapped in and taken out of the page when it
 // closes, so each opening starts from the server's state. by: the control that takes the focus
 var by = null;
 function slotOf(m) { return m && m.parentElement && m.parentElement.matches("[data-dialog-slot]") ? m.parentElement : null; }
 // A second answer (a double click) does not replace the dialog already open
 d.addEventListener("htmx:before:swap", function (e) {
  var k = main(e), t = k && (typeof k.target === "string" ? d.querySelector(k.target) : k.target);
  if (t && t.matches("[data-dialog-slot]") && t.firstElementChild) e.preventDefault();
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, M = window.tabler && window.tabler.Modal, t, m;
  if (!M || !c || !c.response || c.response.status >= 400) return;
  t = typeof c.target === "string" ? d.querySelector(c.target) : c.target;
  m = t && t.matches && t.matches("[data-dialog-slot]") && t.querySelector(":scope > .modal");
  if (!m) return;
  // A row chosen as a whole keeps the focus for itself (FR-TAG-025, FR-ACC-031)
  by = d.activeElement && d.activeElement.matches(PLAN) ? d.activeElement : opener(c.sourceElement);
  M.getOrCreateInstance(m).show();
 });
 d.addEventListener("shown.bs.modal", function (e) {
  var t = slotOf(e.target) && e.target.querySelector("[data-dialog-focus]");
  if (t) t.focus();
 });
 d.addEventListener("hidden.bs.modal", function (e) {
  var s = slotOf(e.target), b = by, l = s && window.Sortable && s.querySelector("[data-tag-cols]");
  if (!s) return;
  if (l && Sortable.get(l)) Sortable.get(l).destroy();
  window.tabler.Modal.getInstance(e.target).dispose();
  s.replaceChildren();
  by = null;
  if (b && b.isConnected) b.focus({ preventScroll: true });
 });
 // The owners of a new project (FR-PRJ-029), [data-owners]: a user checked in the result of the search,
 // [data-owners-found], moves to [data-owners-chosen], and one unchecked there leaves it. Each is a
 // checkbox of the form, so the form sends those chosen and no other
 function owners(b) {
  var c = b.querySelector("[data-owners-chosen]"), r = b.querySelector("[data-owners-found]"), l;
  c.hidden = !c.children.length;
  b.querySelector("[data-owners-none]").hidden = !c.hidden;
  l = [].map.call(c.querySelectorAll("input"), function (i) { return i.value; });
  r.querySelectorAll("input").forEach(function (i) { if (l.indexOf(i.value) >= 0) i.closest("label").remove(); });
  l = r.querySelector(".user-search-results");
  b.querySelector("[data-owners-all]").hidden = !l || !!l.children.length;
 }
 d.addEventListener("change", function (e) {
  var i = e.target, b = i.closest && i.type === "checkbox" && i.closest("[data-owners]"), r, n, q, s;
  if (!b) return;
  r = i.closest("label"); n = r.nextElementSibling;
  q = b.querySelector("[data-owners-search]"); s = b.querySelector("[data-owners-status]");
  if (i.checked) b.querySelector("[data-owners-chosen]").appendChild(r); else r.remove();
  owners(b);
  s.textContent = r.textContent.trim() + " " + (i.checked ? s.dataset.added : s.dataset.removed);
  if (i.checked) { q.focus(); return; }
  (n ? n.querySelector("input") : q).focus();
  // The user removed is again among those that the search finds
  if (q.value.trim()) q.dispatchEvent(new Event("input", { bubbles: true }));
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, b = c && c.sourceElement && c.sourceElement.closest && c.sourceElement.closest("[data-owners]");
  if (b) owners(b);
 });
 // The steps of a form dialog, one shown at a time (FR-KBN-069: the confirmation of a deletion,
 // whose Cancel comes back to the form as it was left); the focus goes to the control that leads
 // back, never to the one that deletes
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-dialog-show]") : null, m = modalOf(b);
  if (!m) return;
  m.querySelectorAll("[data-dialog-step]").forEach(function (s) {
   s.hidden = s.dataset.dialogStep !== b.dataset.dialogShow;
   if (s.hidden) return;
   m.setAttribute("aria-labelledby", s.querySelector("[data-dialog-title]").id);
   s.querySelector("[data-dialog-show]").focus();
  });
 });
 // FR-PLT-014: an inline edit form (data-restore on its root) keeps the markup of the
 // read-only view it replaced, taken before the swap of the GET that opened it
 // cs: the swap replaces the comments section of the drawer, asked for from inside it (a page or size link, a
 // creation, a deletion)
 // ret: what takes the focus once a write has replaced the section it came from (FR-KBN-082,
 // FR-VIEW-073): the control that opened the form saved, or, in the drawer, the section of a
 // confirmed operation
 // went: the part of the item page that the swap replaces, by id, and the control that has the focus
 var stash = new WeakMap(), pend = null, cs = false, ret = null, went = null;
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.response && c.response.status, k, t, src;
  pend = null; cs = false; ret = null; went = null;
  if (!s || s >= 400) return;
  src = c.sourceElement;
  k = main(e);
  t = k && (typeof k.target === "string" ? d.querySelector(k.target) : k.target);
  // A dialog closes as the response replaces what is around it; an answer into a part of the dialog, as
  // that of its user search (FR-ACC-032), leaves it open
  if (!t || (k.swapSpec && k.swapSpec.style === "none") || !modalOf(src) || !modalOf(src).contains(t)) hide(modalOf(src));
  cs = !!t && t.id === "comments" && src !== t;
  if (t && page() && page().contains(t)) went = { id: t.id, k: trace(d.activeElement, t), p: src.matches(".page-link, [data-page-size]") };
  if (t && sent.has(c) && t !== area() && area().contains(t)) {
   s = stash.get(src.closest("[data-restore]"));
   if (s && s.g) ret = '[hx-get="' + CSS.escape(s.g) + '"]';
   else if (panel() && modalOf(src) && t.id === "wi-panel-main") ret = "#wi-panel-main";
  }
  if (t && k.swapSpec && k.swapSpec.style === "outerHTML" && c.request &&
   String(c.request.method).toUpperCase() === "GET")
   pend = { h: t.outerHTML, g: src && src.getAttribute && src.getAttribute("hx-get") };
 });
 // The new comments section of the drawer: a focus lost with the old section goes to the current page
 // link, else to "New comment", else to the section
 d.addEventListener("htmx:after:swap", function (e) {
  var x = d.getElementById("comments"), a = d.activeElement, c = e.detail && e.detail.ctx,
   made = c && c.request && c.request.method === "POST", t;
  if (!cs || !x) return;
  cs = false;
  if (a && a !== d.body) return;
  t = x.querySelector('.page-link[aria-current="page"]') || x.querySelector(".card-actions button");
  // A comment created gives it back to "New comment" (FR-KBN-082)
  if (made) t = x.querySelector("[data-comment-new]") || t;
  if (!t) { t = x; t.tabIndex = -1; }
  t.focus({ preventScroll: true });
  t.scrollIntoView({ block: "nearest", inline: "nearest" });
 });
 d.addEventListener("htmx:after:swap", function () {
  var p = area(), a = d.activeElement, t = ret && p && p.querySelector(ret);
  ret = null;
  if (!t || (a && a !== d.body)) return;
  if (t.id) t.tabIndex = -1;
  sit(t);
 });
 // The item page after a swap: the page and size links of the children follow the choice, the order,
 // the page and the size of the activity that the address now states (FR-PLT-030), and a focus lost with the old markup
 // goes to the same control, else to where the work goes on: the text of a new comment, "Add" of the
 // links, or the section. Another page or size of the activity is read from its start
 d.addEventListener("htmx:after:swap", function (e) {
  var o = went, c = e.detail && e.detail.ctx, a = d.activeElement, q, x, t;
  went = null;
  if (!o || !page()) return;
  at0 = here();
  q = new URLSearchParams(location.search);
  if (o.id === "activity") page().querySelectorAll("#children .page-link[href], #children [data-page-size]").forEach(function (l) {
   var u = new URL(l.href);
   ["activity", "activity_order", "activity_limit", "activity_page"].forEach(function (n) {
    if (q.has(n)) u.searchParams.set(n, q.get(n)); else u.searchParams.delete(n);
   });
   l.setAttribute("href", u.pathname + u.search + u.hash);
  });
  x = o.id && d.getElementById(o.id);
  if (!x || c.quiet || (o.id !== "activity" && o.id !== "links") || (a && a !== d.body)) return;
  if (o.p) t = null;
  else if (c.request.method === "POST") t = x.querySelector(".wi-activity-new [name=text]");
  else if (c.request.method === "GET") t = o.k && track(o.k, x);
  else if (o.id === "links") t = x.querySelector('[hx-target="#links-form-slot"]');
  if (!t) { t = x; t.tabIndex = -1; }
  t.focus({ preventScroll: true });
  t.scrollIntoView({ block: o.p ? "start" : "nearest" });
 });
 d.addEventListener("htmx:after:settle", function (e) {
  var r = e.target;
  if (pend && r && r.matches && r.matches("[data-restore]")) stash.set(r, pend);
  pend = null;
 });
 // The state htmx left on the markup taken: the restored copy is processed afresh
 function fresh(n) {
  [n].concat([].slice.call(n.querySelectorAll("*"))).forEach(function (c) {
   c.removeAttribute("data-htmx-powered");
   c.classList.remove("htmx-request", "htmx-added", "htmx-settling", "htmx-swapping");
  });
  return n;
 }
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-cancel]") : null, a, s, r, k, n, t;
  if (!b) return;
  a = b.dataset.cancel;
  if (dkey(b.form)) ddrop(dkey(b.form)); // FR-KBN-078
  if (a === "slot") {
   // FR-PLT-015: the create form closes and its slot is left empty; the focus goes back to
   // the "New ..." control of the slot
   s = b.closest("[data-form-slot]");
   if (!s) return;
   clear(b.form);
   s.replaceChildren();
   t = s.id && d.querySelector('[hx-target="#' + CSS.escape(s.id) + '"]');
   if (t) t.focus();
   freed();
  } else if (a === "restore") {
   // FR-PLT-014: the read-only view comes back unchanged; with nothing kept (never expected:
   // every edit form arrives through such a GET) a reload shows it, a GET that changes nothing
   r = b.closest("[data-restore]"); k = r && stash.get(r);
   if (!k) { location.reload(); return; }
   clear(b.form);
   t = d.createElement("template");
   t.innerHTML = k.h;
   n = t.content.firstElementChild;
   if (!n) return;
   r.replaceWith(fresh(n));
   htmx.process(n);
   // On the item page the control of the title and the description is in the header
   t = '[hx-get="' + CSS.escape(k.g || "") + '"]';
   t = k.g && (n.querySelector(t) || (page() && page().querySelector(t)));
   if (t) t.focus();
   freed();
  }
 });
 // FR-PLT-016, FR-PLT-020, FR-PLT-021: a Cancel of type reset gives back the rendered values;
 // the messages of the form go, and so do the inputs of its scope marked data-clear (the user
 // search of the member form and its results)
 d.addEventListener("reset", function (e) {
  var f = e.target;
  if (!f.querySelector || !f.querySelector('[data-cancel="clear"]')) return;
  clear(f);
  if (f.querySelector("[data-draft-note]")) f.querySelector("[data-draft-note]").hidden = true;
  [].forEach.call(scopeOf(f).querySelectorAll("[data-clear]"), function (c) {
   if (c.matches("input")) c.value = "";
   else c.replaceChildren();
  });
 });
 // Copy button of the login code page (FR-AUTH-056): data-copy names the id of the element
 // whose text is copied; the button reports the outcome in its own text
 d.addEventListener("click", function (e) {
  var b = e.target.closest ? e.target.closest("[data-copy]") : null, t;
  if (!b) return;
  t = d.getElementById(b.dataset.copy);
  if (!t || !navigator.clipboard) return;
  navigator.clipboard.writeText(t.textContent).then(function () { b.textContent = "Copied"; },
   function () { b.textContent = "Copy failed: select the value and copy it"; });
 });
})();
