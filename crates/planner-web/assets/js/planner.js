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
 // (FR-KBN-067), else #errors
 function box(n) {
  var p = n && n.closest && n.closest("[data-dialog-step]");
  return (p && p.querySelector("[data-error-box]")) || errs();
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
  var s = scopeOf(f);
  [errs(), box(f || src)].forEach(function (x) { if (x) x.replaceChildren(); });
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
  var x = box(f || src), a = x && x.querySelector(".alert"), s = scopeOf(f || src), l, t;
  if (!x) return;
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
  t = x.firstElementChild || x.textContent.trim() ? x : s && s.querySelector(".is-invalid");
  go(t || x);
 }
 // A refusal of a form dialog goes to the error area of the dialog, which stays open with what
 // was entered in it (FR-KBN-067)
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx, x = c && box(c.sourceElement), k;
  if (!x || x === errs() || !c.response || c.response.status < 400) return;
  k = main(e);
  if (k) k.target = x;
 });
 // So does a request of a form dialog that got no answer: htmx then swaps nothing
 d.addEventListener("htmx:error", function (e) {
  var c = e.detail && e.detail.ctx, src = c && c.sourceElement, x = src && box(src), t;
  if (!x || x === errs() || c.response) return;
  t = src.closest(".modal").querySelector("[data-no-answer]");
  if (!t) return;
  x.replaceChildren(t.content.cloneNode(true));
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
 });
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, t, src, m, x;
  if (!c || !c.response || c.response.status < 400) return;
  t = typeof c.target === "string" ? d.querySelector(c.target) : c.target;
  if (!t || t !== errs()) return;
  src = c.sourceElement;
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
  // FR-PLT-018: a field message stays in the open confirm dialog; an alert the dialog would
  // cover closes it, then takes the focus. A form dialog holds its own alert and stays
  m = modalOf(src); x = errs();
  if (m && box(src) === x && m.classList.contains("show") && (x.firstElementChild || x.textContent.trim())) {
   m.addEventListener("hidden.bs.modal", function () { go(errs()); }, { once: true });
   hide(m);
  }
 });
 d.addEventListener("htmx:before:request", function (e) {
  var c = e.detail && e.detail.ctx, m = c && c.request && c.request.method;
  if (!m || m.toUpperCase() === "GET") return;
  clear(formOf(c.sourceElement), c.sourceElement);
  // a write of the drawer can change the columns that hold its Work Item
  if (act && panel().contains(c.sourceElement)) unsure(act.dataset.wiid);
  lock(c);
 });
 // The confirm control of a dialog is disabled while its write runs, so a double click or Enter
 // sends one request, and enabled again when the write is refused or gets no answer; it stays
 // disabled while the page of an HX-Redirect loads. hx-disable would need a selector per form,
 // since the button can sit outside its form (form="..."), which form.elements covers
 var busy = new Map();
 function lock(c) {
  var s = c.sourceElement, l;
  if (!modalOf(s)) return;
  l = s.matches("form") ? [].filter.call(s.elements, function (b) { return b.type === "submit" && !b.disabled; }) : [s];
  busy.set(c, l);
  l.forEach(function (b) {
   // Bootstrap closes the dialog later in this same click, and not for a disabled button
   if (b.hasAttribute("data-bs-dismiss")) setTimeout(function () { b.disabled = busy.has(c); });
   else b.disabled = true;
  });
 }
 function unlock(c) {
  (busy.get(c) || []).forEach(function (b) { b.disabled = false; });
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
  if (k && val(c) !== k.v && c.validity.valid) unmark(c);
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
 var CARD = ".board-cards > [data-wiid]", FOCUS = "planner.board.focus", drag = null, dropAt = 0,
  mem = {}, act = null, closing = false;
 // Storage failures: localStorage may throw (SecurityError) or refuse a write
 // (QuotaExceededError); the state is then kept for the page only (FR-KBN-045, FR-KBN-046)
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
  return fetch(u, { method: m, body: b, headers: h, credentials: "same-origin" });
 }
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
  return x;
 }
 function moved() { return !(drag && drag.x); }
 function back(s) { s.from.insertBefore(s.item, s.next && s.next.parentNode === s.from ? s.next : null); }
 // FR-KBN-035, FR-KBN-037: the header count after a move, when the template gives data-count
 function count(l, n) {
  var c = l.closest(".board-column"), e = c && c.querySelector("[data-column-count]"), v, w, o, h;
  if (!e || !e.hasAttribute("data-count")) return;
  v = Math.max(0, Number(e.dataset.count) + n); w = e.dataset.wipLimit; o = !!w && v > Number(w);
  e.dataset.count = v;
  h = e.querySelector("[data-count-value]");
  if (h) h.textContent = w ? v + "/" + w : String(v);
  e.classList.toggle("text-danger", o);
  h = e.querySelector("[data-wip-exceeded]");
  if (h) h.hidden = !o;
  c.classList.toggle("is-wip-exceeded", o);
 }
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
 // with every tag shown, and are completed here before their swap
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
 // The Work Item w moved from the list f to the list t: every card of it on the board loses the
 // tag of f and gains the tag of t (FR-KBN-008 to FR-KBN-012), a copy of the link the server
 // rendered in t's column, at its place in the order of the tag ids
 function retag(w, f, t) {
  var x = tagOf(f), y = tagOf(t), p = y && t.closest(".board-column").querySelector(":scope > template[data-tag-link]");
  d.querySelectorAll(CARD + '[data-wiid="' + CSS.escape(w) + '"]').forEach(function (c) {
   var g = c.querySelector(".board-card-tags"), l;
   if (!g) return;
   l = [].slice.call(g.querySelectorAll("[data-card-tag]")).filter(function (a) {
    if (a.dataset.cardTag !== x) return true;
    a.remove();
    return false;
   });
   if (p && !l.some(function (a) { return a.dataset.cardTag === y; }))
    g.insertBefore(p.content.cloneNode(true), l.find(function (a) { return Number(a.dataset.cardTag) > Number(y); }) || null);
   showTags(c, tagOf(home(c)));
  });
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
  var s = drag, f = e.from, t = e.to, b = new URLSearchParams(), u, m = "POST", w, l, i, had;
  // Not moved: the card is back in f, with the tags of f if a drawer write changed it meanwhile
  function undo() { back(s); showTags(s.item, tagOf(s.item)); }
  if (dragDone() || !s) return; // FR-KBN-051: a drag cancelled by Esc sends nothing
  if (f === t) {
   if (e.oldIndex === e.newIndex) return;
   t.querySelectorAll(":scope > [data-wiid]").forEach(function (c) { b.append("wiid", c.dataset.wiid); });
   u = t.dataset.orderUrl; m = "PUT";
  } else {
   w = e.item.dataset.wiid;
   b.append("wiid", w);
   b.append("from", f.dataset.columnId);
   b.append("to", t.dataset.columnId);
   // FR-KBN-026: the neighbour among t's cards, skipping other copies of this wiid
   l = [].filter.call(t.children, function (c) {
    return c === e.item || (c.matches("[data-wiid]") && c.dataset.wiid !== w);
   });
   had = [].some.call(t.children, function (c) {
    return c !== e.item && c.matches("[data-wiid]") && c.dataset.wiid === w;
   });
   i = l.indexOf(e.item);
   if (l[i + 1]) { b.append("anchor", l[i + 1].dataset.wiid); b.append("place", "before"); }
   else if (i > 0) { b.append("anchor", l[i - 1].dataset.wiid); b.append("place", "after"); }
   u = t.dataset.moveUrl;
   unsure(w);
  }
  send(u, m, b).then(function (r) {
   if (r.status === 204) {
    if (f === t) return;
    // FR-KBN-026: the dropped card stays; a copy already in t was moved (position) or kept
    [].forEach.call(t.querySelectorAll(':scope > [data-wiid="' + CSS.escape(w) + '"]'), function (c) {
     if (c !== e.item) (b.has("anchor") ? c : e.item).remove();
    });
    count(f, -1);
    if (!had) count(t, 1);
    retag(w, f, t);
    return;
   }
   undo();
   return refused(r, s.item);
  }, undo);
 }
 // Column drag (FR-KBN-047, FR-KBN-070): the owner's PUT of the place of the dragged column alone,
 // immediately before the tag column on its right, else after the one on its left
 function colEnd(e) {
  var s = drag, c = e.item, n = c.nextElementSibling, p = c.previousElementSibling, f = new URLSearchParams();
  if (dragDone() || !s || e.oldIndex === e.newIndex) return;
  if (n && n.matches("[data-place-url]")) { f.append("anchor", n.dataset.columnId); f.append("place", "before"); }
  else if (p && p.matches("[data-place-url]")) { f.append("anchor", p.dataset.columnId); f.append("place", "after"); }
  else return back(s);
  send(c.dataset.placeUrl, "PUT", f).then(function (r) {
   if (r.status === 204) return;
   back(s);
   return refused(r, c.querySelector('.board-column-header [data-bs-toggle="dropdown"]'));
  }, function () { back(s); });
 }
 // data-move-url only when can_move (LA29); data-place-url only for the owner (FR-KBN-047)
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
 // The board fills the window below its top: --board-top is its distance from the page top
 function fit() {
  var b = d.querySelector(".board"), v;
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
 // goes to Configure, or to the menu of the new column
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
  var k = rkey(b), v = null, l, x, t;
  if (!k) return;
  try { v = sessionStorage.getItem(k); sessionStorage.removeItem(k); } catch (y) { /* as above */ }
  if (v === null) return;
  l = v === "end" ? [].slice.call(b.querySelectorAll(":scope > [data-tag-id]")).pop() : null;
  if (l) {
   x = l.getBoundingClientRect().right - b.getBoundingClientRect().right;
   if (x > 0) b.scrollLeft += Math.ceil(x);
  } else if (Number(v) > 0) b.scrollLeft = Number(v);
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
  var b = d.querySelector(".board");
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

 // Move to start / Move to end (FR-KBN-043): on 204 the card goes to the top of the loaded list,
 // after its last loaded card when the column has no next page, else out of the loaded cards
 function moveTo(b) {
  var c = b.closest(CARD), l = c && c.parentElement, p = b.dataset.cardMove, f = new URLSearchParams(),
   D = window.tabler && window.tabler.Dropdown, t = c && c.querySelector('[data-bs-toggle="dropdown"]');
  if (!l || !l.dataset.orderUrl || (p !== "start" && p !== "end")) return;
  if (t && D && D.getInstance(t)) D.getInstance(t).hide();
  f.append("wiid", c.dataset.wiid);
  f.append("place", p);
  send(l.dataset.orderUrl, "PUT", f).then(function (r) {
   var a;
   if (r.status !== 204) return refused(r, c);
   if (p === "start") l.insertBefore(c, l.querySelector(":scope > [data-wiid]"));
   else if (l.querySelector(":scope > .pager")) c.remove();
   else { a = l.querySelectorAll(":scope > [data-wiid]"); if (a[a.length - 1] !== c) a[a.length - 1].after(c); }
   if (c.isConnected) c.focus({ preventScroll: true });
  }, function () { /* nothing changed on the page */ });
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

 // Drawer (FR-KBN-044): #wi-panel, Bootstrap offcanvas without backdrop or focus trap; the card's
 // data-panel-url is loaded into [data-panel-body]. act is the card shown, until the end of the
 // closing transition; the card shown, chosen again, closes the drawer, and one chosen while it
 // closes opens it again
 function panel() { return d.getElementById("wi-panel"); }
 function togglePanel(c) {
  var p = panel(), O = window.tabler && window.tabler.Offcanvas, u = c.dataset.panelUrl, b, t, h, s;
  if (!p || !O || !u || !window.htmx) return;
  if (c === act && !closing) { O.getOrCreateInstance(p).hide(); return; }
  closing = false;
  b = p.querySelector("[data-panel-body]"); t = p.querySelector("[data-panel-title]");
  h = c.querySelector("[data-card-title]");
  if (act) act.classList.remove("is-active");
  act = c;
  c.classList.add("is-active");
  if (t) t.textContent = "#" + c.dataset.wiid + (h ? " " + h.textContent.trim() : "");
  // Each request replaces its own element: htmx neither queues it behind the previous one nor swaps
  // its response once another card or the closing has removed that element
  s = d.createElement("div");
  b.replaceChildren(s);
  htmx.ajax("GET", u, { source: s, target: s, swap: "outerHTML" });
  O.getOrCreateInstance(p).show();
 }
 // A click on the card outside its links, buttons, forms and menus opens or closes the drawer
 d.addEventListener("click", function (e) {
  var c = e.target.closest ? e.target.closest(CARD) : null, x;
  if (!c || Date.now() - dropAt < 250) return;
  x = e.target.closest("a, button, input, select, textarea, label, summary, form, .dropdown-menu, [data-no-panel]");
  if (x && c.contains(x)) return;
  togglePanel(c);
 });
 d.addEventListener("shown.bs.offcanvas", function (e) {
  if (e.target === panel()) d.body.classList.add("wi-panel-open");
 });
 d.addEventListener("hidden.bs.offcanvas", function (e) {
  var p = panel(), a = d.activeElement, c = act, b;
  // Bootstrap fires it at the end of the transition even when the drawer was opened again meanwhile
  if (e.target !== p || !closing) return;
  d.body.classList.remove("wi-panel-open");
  act = null;
  if (c) c.classList.remove("is-active");
  if (c && c.isConnected && (!a || a === d.body || p.contains(a))) c.focus({ preventScroll: true });
  b = p.querySelector("[data-panel-body]");
  if (b) b.replaceChildren();
 });
 // The drawer stays while a dialog is shown (without aria-hidden, until the end of its fade): the
 // Escape or the swipe that reaches the drawer from the dialog belongs to the dialog
 d.addEventListener("hide.bs.offcanvas", function (e) {
  if (e.target !== panel()) return;
  if (d.querySelector(".modal:not([aria-hidden])")) e.preventDefault();
  else closing = true;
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
 // Keyboard (FR-KBN-052): Up/Down in the column; Left/Right to the nearest column showing cards,
 // same index or its last card; Enter does what a click on the card does. Only while a card itself
 // has the focus
 function shownCards(c) { return c.classList.contains("is-collapsed") ? [] : [].slice.call(c.querySelectorAll(CARD)); }
 d.addEventListener("keydown", function (e) {
  var c = e.target, k = e.key, l, i, cs, j, s, n, t;
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !c.matches || !c.matches(CARD)) return;
  if (k === "Enter") { e.preventDefault(); togglePanel(c); return; }
  l = shownCards(c.closest(".board-column")); i = l.indexOf(c);
  if (k === "ArrowUp") t = l[i - 1];
  else if (k === "ArrowDown") t = l[i + 1];
  else if (k === "ArrowLeft" || k === "ArrowRight") {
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

 // Board switcher (FR-KBN-053, FR-KBN-054): the search hides the board items whose name does not
 // contain the typed text, ignoring letter case; with more than 200 boards the input carries
 // hx-get and the server searches instead
 function vis(n) { return !n.closest("[hidden]"); }
 function boardSearch(i) {
  var m = i.closest(".dropdown-menu"), q = i.value.toLowerCase(), any = false, z;
  if (!m || i.hasAttribute("hx-get")) return;
  m.querySelectorAll("[data-board-group]").forEach(function (g) {
   var n = 0;
   g.querySelectorAll(".dropdown-item").forEach(function (a) {
    var h = (a.dataset.boardName || a.textContent).toLowerCase().indexOf(q) < 0;
    a.hidden = h;
    if (!h) n++;
   });
   g.hidden = !n;
   if (n) any = true;
  });
  z = m.querySelector("[data-board-empty]");
  if (z) z.hidden = any;
 }
 d.addEventListener("input", function (e) {
  if (e.target.matches && e.target.matches("[data-board-search]")) boardSearch(e.target);
 });
 d.addEventListener("shown.bs.dropdown", function (e) {
  var w = e.target.closest && e.target.closest("[data-board-switcher]"), i = w && w.querySelector("[data-board-search]");
  if (i) i.focus();
 });
 d.addEventListener("hidden.bs.dropdown", function (e) {
  var w = e.target.closest && e.target.closest("[data-board-switcher]"), i = w && w.querySelector("[data-board-search]");
  if (i && i.value && !i.hasAttribute("hx-get")) { i.value = ""; boardSearch(i); }
 });
 // Bootstrap's dropdown keys ignore an input: Down goes to the first shown item, Enter opens the
 // first shown board
 d.addEventListener("keydown", function (e) {
  var i = e.target, m, l;
  if (!i.matches || !i.matches("[data-board-search]") || (e.key !== "ArrowDown" && e.key !== "Enter")) return;
  m = i.closest(".dropdown-menu");
  l = [].filter.call(m.querySelectorAll(e.key === "Enter" ? "[data-board-group] .dropdown-item" : ".dropdown-item"), vis);
  if (!l.length) return;
  e.preventDefault();
  if (e.key === "Enter") l[0].click(); else l[0].focus();
 });

 // Filter bar (FR-VIEW-035…048, FR-VIEW-047): form[data-filter-bar] with token pills in
 // [data-filter-tokens], each holding its hidden input; [data-filter-input] (name="search") is a
 // combobox over [data-filter-menu], filled from data-filter-values-url: the fields, then the
 // operators of the chosen field, then its values (q = the typed text). A chosen value adds the
 // token its suggestion carries in template[data-filter-token], rendered by the server. Text
 // typed while the fields are listed is the free text: it is put aside while a token is built
 // and comes back once the token is chosen or abandoned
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
 function fload(f) {
  var s = fs(f), m = fel(f, "menu"), i = fel(f, "input"), u = new URL(f.dataset.filterValuesUrl, location.href), n = ++s.n;
  if (s.field) u.searchParams.set("field", s.field);
  if (s.op) { u.searchParams.set("op", s.op); u.searchParams.set("q", i.value); }
  fetch(u, { headers: { "HX-Request": "true" }, credentials: "same-origin" }).then(function (r) {
   return r.ok ? r.text() : null;
  }).then(function (h) {
   if (n !== s.n || h === null) return;
   m.innerHTML = h;
   [].forEach.call(m.querySelectorAll("[data-filter-field], [data-filter-op], [data-filter-value]"), function (o, k) {
    o.id = m.id + "-opt-" + k;
    o.setAttribute("role", "option");
    o.tabIndex = -1;
   });
   s.hi = -1;
   fnarrow(f);
   fopen(f, d.activeElement === i);
  }, function () { /* no suggestions */ });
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
  fpend(f);
 }
 function fpick(f, o) {
  var s = fs(f), i = fel(f, "input"), t = o.querySelector("template[data-filter-token]"), l = fel(f, "tokens"),
   k = o.dataset.filterKey, v = o.dataset.filterValue, same;
  if (o.hasAttribute("data-filter-field")) {
   s.saved = i.value; i.value = "";
   s.field = o.dataset.filterField; s.fieldLabel = o.dataset.filterLabel || o.textContent.trim(); s.op = null;
  } else if (o.hasAttribute("data-filter-op")) {
   if (!s.field) return;
   s.op = o.dataset.filterOp; s.opLabel = o.dataset.filterLabel || o.textContent.trim(); i.value = "";
  } else {
   if (!t || !k) return;
   same = function (n) { return n.type === "hidden" && n.name === k; };
   [].forEach.call(l.querySelectorAll("input"), function (n) {
    if (same(n) && o.hasAttribute("data-filter-single")) n.closest("[data-filter-token]").remove();
   });
   if (![].some.call(l.querySelectorAll("input"), function (n) { return same(n) && n.value === v; }))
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
 d.addEventListener("mousedown", function (e) {
  if (fbar(e.target) && e.target.closest("[data-filter-menu]")) e.preventDefault();
 });
 d.addEventListener("click", function (e) {
  var f = fbar(e.target), o, t;
  if (!f) return;
  o = e.target.closest("[data-filter-field], [data-filter-op], [data-filter-value]");
  if (o && o.closest("[data-filter-menu]")) { fpick(f, o); return; }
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
 // progress is dropped and the free text typed before it comes back
 d.addEventListener("submit", function (e) {
  var f = e.target;
  if (!f.matches || !f.matches("[data-filter-bar]")) return;
  fdone(f);
  fopen(f, false);
 });
 // FR-PLT-017: Cancel (type reset) restores the pills and hidden inputs the page was rendered with
 d.addEventListener("reset", function (e) {
  var f = e.target, s, t;
  if (!f.matches || !f.matches("[data-filter-bar]")) return;
  s = fs(f);
  s.field = s.op = s.saved = null;
  fpend(f);
  fopen(f, false);
  t = d.createElement("template");
  t.innerHTML = s.snap;
  fel(f, "tokens").replaceChildren(t.content);
 });
 d.addEventListener("DOMContentLoaded", function () { bind(d); boardInit(); });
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
 // Blocking link (W7): typed id -> {id} if shown item is blocked, else {blocked_id}; an id
 // that is not a positive whole number is marked on the box and sends nothing
 d.addEventListener("submit", function (e) {
  var f = e.target, u = f.dataset && f.dataset.blockUrl, w, v;
  if (!u) return;
  e.preventDefault();
  w = f.elements.wiid; v = w.value.trim();
  if (!/^[0-9]+$/.test(v) || !/[1-9]/.test(v)) {
   clear(f);
   mark(w, f.dataset.wiidMessage, "MALFORMED");
   last = { s: scopeOf(f), b: e.submitter };
   go(w);
   return;
  }
  u = u.replace(f.dataset.blockRole === "blocked" ? "{id}" : "{blocked_id}", encodeURIComponent(v));
  htmx.ajax("PUT", u, { source: f, headers: hdr() });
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
  by = opener(c.sourceElement);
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
 // cs: the swap replaces the comments section, asked for from inside it (a page link of the
 // drawer, a creation, a deletion)
 // ds: the section of the drawer that the confirmed operation of one of its dialogs replaces
 var stash = new WeakMap(), pend = null, cs = false, ds = null;
 d.addEventListener("htmx:before:swap", function (e) {
  var c = e.detail && e.detail.ctx, s = c && c.response && c.response.status, k, t, src;
  pend = null; cs = false; ds = null;
  if (!s || s >= 400) return;
  src = c.sourceElement;
  hide(modalOf(src)); // a confirm dialog closes as the response replaces its content
  k = main(e);
  t = k && (typeof k.target === "string" ? d.querySelector(k.target) : k.target);
  cs = !!t && t.id === "comments" && src !== t;
  if (t && modalOf(src) && panel() && panel().contains(src))
   ds = [".wi-summary", ".wi-tags"].find(function (q) { return t.matches(q); }) || null;
  if (t && k.swapSpec && k.swapSpec.style === "outerHTML" && c.request &&
   String(c.request.method).toUpperCase() === "GET")
   pend = { h: t.outerHTML, g: src && src.getAttribute && src.getAttribute("hx-get") };
 });
 // The new comments section: the page links of the children follow the page of the comments that
 // the address now states (HX-Replace-Url, FR-PLT-030), and a focus lost with the old section
 // goes to the current page link, else to "New comment", else to the section
 d.addEventListener("htmx:after:swap", function () {
  var x = d.getElementById("comments"), a = d.activeElement, p, t;
  if (!cs || !x) return;
  cs = false;
  p = new URLSearchParams(location.search).get("comments_page");
  d.querySelectorAll("#children .page-link[href]").forEach(function (l) {
   var u = new URL(l.href);
   if (p) u.searchParams.set("comments_page", p); else u.searchParams.delete("comments_page");
   l.setAttribute("href", u.pathname + u.search + u.hash);
  });
  if (a && a !== d.body) return;
  t = x.querySelector('.page-link[aria-current="page"]') || x.querySelector(".card-actions button");
  if (!t) { t = x; t.tabIndex = -1; }
  t.focus({ preventScroll: true });
  t.scrollIntoView({ block: "nearest", inline: "nearest" });
 });
 // A focus lost with the dialog and the section of the drawer it was in goes to the first control
 // of the new section, else (a deleted Work Item) to the close button of the drawer
 d.addEventListener("htmx:after:swap", function () {
  var p = panel(), a = d.activeElement, t;
  if (!ds || !p) return;
  t = p.querySelector(ds + " .card-actions button") || p.querySelector('[data-bs-dismiss="offcanvas"]');
  ds = null;
  if (t && (!a || a === d.body)) t.focus({ preventScroll: true });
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
  if (a === "slot") {
   // FR-PLT-015: the create form closes and its slot is left empty; the focus goes back to
   // the "New ..." control of the slot
   s = b.closest("[data-form-slot]");
   if (!s) return;
   clear(b.form);
   s.replaceChildren();
   t = s.id && d.querySelector('[hx-target="#' + CSS.escape(s.id) + '"]');
   if (t) t.focus();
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
   t = k.g && n.querySelector('[hx-get="' + CSS.escape(k.g) + '"]');
   if (t) t.focus();
  }
 });
 // FR-PLT-016, FR-PLT-020, FR-PLT-021: a Cancel of type reset gives back the rendered values;
 // the messages of the form go, and so do the inputs of its scope marked data-clear (the user
 // search of the member form and its results)
 d.addEventListener("reset", function (e) {
  var f = e.target;
  if (!f.querySelector || !f.querySelector('[data-cancel="clear"]')) return;
  clear(f);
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
