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
 function clear(f) {
  var x = errs(), s = scopeOf(f);
  if (x) x.replaceChildren();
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
  var x = errs(), a = x && x.querySelector(".alert"), s = scopeOf(f || src), l, t;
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
 d.addEventListener("htmx:after:swap", function (e) {
  var c = e.detail && e.detail.ctx, t, src, m, x;
  if (!c || !c.response || c.response.status < 400) return;
  t = typeof c.target === "string" ? d.querySelector(c.target) : c.target;
  if (!t || t !== errs()) return;
  src = c.sourceElement;
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
  // FR-PLT-018: a field message stays in the open confirm dialog; an alert the dialog would
  // cover closes it, then takes the focus
  m = modalOf(src); x = errs();
  if (m && m.classList.contains("show") && (x.firstElementChild || x.textContent.trim())) {
   m.addEventListener("hidden.bs.modal", function () { go(errs()); }, { once: true });
   hide(m);
  }
 });
 d.addEventListener("htmx:before:request", function (e) {
  var c = e.detail && e.detail.ctx, m = c && c.request && c.request.method;
  if (!m || m.toUpperCase() === "GET") return;
  clear(formOf(c.sourceElement));
  // a write of the drawer can change the columns that hold its Work Item
  if (act && panel().contains(c.sourceElement)) unsure(act.dataset.wiid);
 });
 function edited(e) {
  var c = e.target, k = marks.get(c);
  if (k && val(c) !== k.v && c.validity.valid) unmark(c);
 }
 d.addEventListener("input", edited);
 d.addEventListener("change", edited);
 // Closing the alert: back to the first invalid control, else the sender, else #errors
 d.addEventListener("close.bs.alert", function (e) {
  var x = errs(), t = last && last.s && last.s.isConnected && last.s.querySelector(".is-invalid"),
   b = last && last.b;
  if (!x || !x.contains(e.target)) return;
  if (t) return go(t);
  if (b && b.isConnected && !b.disabled) { b.focus(); if (d.activeElement === b) return; }
  x.focus();
 });

 // ---- Board page (architecture.md, Board page; FR-KBN-040…058). DOM contract:
 // board-dom-contract.md. div.board[data-project][data-board-id] (data-columns-url: owner);
 // section.board-column[data-column-id] (data-tag-id on tag columns) holding
 // header.board-column-header and ul.board-cards; a card is a direct child li[data-wiid] of
 // ul.board-cards (its inner .planner-card-body also carries data-wiid, the out-of-band target
 // of drawer edits, so every card query below is ":scope >" or CARD).
 var CARD = ".board-cards > [data-wiid]", FOCUS = "planner.board.focus", drag = null, dropAt = 0,
  mem = {}, act = null;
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
 function send(u, m, b) {
  clear(null);
  return fetch(u, { method: m, body: b, headers: hdr(), credentials: "same-origin" });
 }
 // W7 Refusals; every entry stays in the alert (no form)
 function refused(r) {
  return r.text().then(function (h) {
   var x = errs();
   if (x) { x.innerHTML = h; place(null, null, null); }
  });
 }
 // One drag at a time, card or column: {item, from, next, x: cancelled by Esc}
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
  k = [].find.call(e.detail.tasks || [], function (i) { return i.type === "main"; });
  if (k) merge(p.parentElement, k.fragment);
 });
 function end(e) {
  var s = drag, f = e.from, t = e.to, b = new URLSearchParams(), u, m = "POST", w, l, i, had;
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
    return;
   }
   back(s);
   return refused(r);
  }, function () { back(s); });
 }
 // Column reorder (FR-KBN-047): the owner's PATCH of the tag ids in their new DOM order
 function colEnd(e) {
  var s = drag, b = e.to, f = new URLSearchParams(), ids;
  if (dragDone() || !s || e.oldIndex === e.newIndex) return;
  ids = [].map.call(b.querySelectorAll(":scope > .board-column[data-tag-id]"), function (c) { return c.dataset.tagId; });
  ids.forEach(function (i) { f.append("tag", i); });
  f.append("context", "board");
  send(b.dataset.columnsUrl, "PATCH", f).then(function (r) {
   if (r.status === 204) return tags(ids);
   back(s);
   return refused(r);
  }, function () { back(s); });
 }
 // The hidden tag fields of the forms that send the board's columns (Remove list, Create list)
 // follow the new order; data-exclude-tag leaves out the column the form removes
 function tags(ids) {
  d.querySelectorAll("[data-board-tags]").forEach(function (c) {
   var x = c.dataset.excludeTag;
   c.querySelectorAll('input[name="tag"]').forEach(function (i) { i.remove(); });
   ids.forEach(function (id) {
    var i;
    if (id === x) return;
    i = d.createElement("input");
    i.type = "hidden"; i.name = "tag"; i.value = id;
    c.appendChild(i);
   });
  });
 }
 // data-move-url only when can_move (LA29); data-columns-url only for the owner (FR-KBN-047)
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
  b = r.matches && r.matches(".board[data-columns-url]") ? r : r.querySelector(".board[data-columns-url]");
  if (b && !Sortable.get(b)) Sortable.create(b, { draggable: ".board-column[data-tag-id]",
   handle: ".board-column-header", filter: "button, a, input", preventOnFilter: false,
   forceFallback: true, delay: 100, delayOnTouchOnly: true, animation: 200, ghostClass: "is-ghost",
   onStart: dragStart,
   // open and closed never move, and nothing is placed before open or after closed
   onMove: function (e) {
    return moved() && (!e.related || e.related === e.to || e.related.matches(".board-column[data-tag-id]"));
   },
   onEnd: colEnd });
 }
 // Esc during a drag (FR-KBN-051): forceFallback drags with pointer events, so keydown reaches
 // the page; the element goes back, the drag image hides, onMove refuses every place until the
 // drag ends, and onEnd sends nothing
 d.addEventListener("keydown", function (e) {
  if (e.key !== "Escape" || !drag || drag.x) return;
  e.preventDefault();
  e.stopPropagation();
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
  var b = d.querySelector(".board");
  if (b) b.style.setProperty("--board-top", Math.max(0, Math.round(b.getBoundingClientRect().top + window.scrollY)) + "px");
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
  d.querySelectorAll(".board > .board-column[data-column-id]").forEach(function (c) {
   var k = ckey(c);
   if (k && sget(k) === "1") collapse(c, true);
  });
  if (d.querySelector("[data-board-focus]")) focusMode(sget(FOCUS) === "1");
  d.querySelectorAll("[data-filter-bar]").forEach(fs);
  fit();
 }
 window.addEventListener("resize", fit);
 d.addEventListener("htmx:after:settle", fit);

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
   if (r.status !== 204) return refused(r);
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
 // data-panel-url is loaded into [data-panel-body]
 function panel() { return d.getElementById("wi-panel"); }
 function openPanel(c) {
  var p = panel(), O = window.tabler && window.tabler.Offcanvas, u = c.dataset.panelUrl, b, t, h;
  if (!p || !O || !u || !window.htmx) return;
  b = p.querySelector("[data-panel-body]"); t = p.querySelector("[data-panel-title]");
  h = c.querySelector("[data-card-title]");
  if (act) act.classList.remove("is-active");
  act = c;
  c.classList.add("is-active");
  if (t) t.textContent = "#" + c.dataset.wiid + (h ? " " + h.textContent.trim() : "");
  b.replaceChildren();
  htmx.ajax("GET", u, { target: b, swap: "innerHTML" });
  O.getOrCreateInstance(p).show();
 }
 // A click on the card outside its links, buttons, forms and menus opens the drawer
 d.addEventListener("click", function (e) {
  var c = e.target.closest ? e.target.closest(CARD) : null, x;
  if (!c || Date.now() - dropAt < 250) return;
  x = e.target.closest("a, button, input, select, textarea, label, summary, form, .dropdown-menu, [data-no-panel]");
  if (x && c.contains(x)) return;
  openPanel(c);
 });
 d.addEventListener("shown.bs.offcanvas", function (e) {
  if (e.target === panel()) d.body.classList.add("wi-panel-open");
 });
 d.addEventListener("hidden.bs.offcanvas", function (e) {
  var p = panel(), a = d.activeElement, c = act, b;
  if (e.target !== p) return;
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
  if (e.target === panel() && d.querySelector(".modal:not([aria-hidden])")) e.preventDefault();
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
 // same index or its last card; Enter opens the drawer. Only while a card itself has the focus
 function shownCards(c) { return c.classList.contains("is-collapsed") ? [] : [].slice.call(c.querySelectorAll(CARD)); }
 d.addEventListener("keydown", function (e) {
  var c = e.target, k = e.key, l, i, cs, j, s, n, t;
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !c.matches || !c.matches(CARD)) return;
  if (k === "Enter") { e.preventDefault(); openPanel(c); return; }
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
 // Board tag columns (W7): reorder, add, remove; submitted as repeated "tag"
 d.addEventListener("click", function (e) {
  var b = e.target.closest && e.target.closest("[data-col]"), a, f, l, i, s, o, n;
  if (!b || !b.form) return;
  a = b.dataset.col; f = b.form; l = f.querySelector("[data-tag-cols]"); i = b.closest("li");
  if (a === "up" && i.previousElementSibling) l.insertBefore(i, i.previousElementSibling);
  else if (a === "down" && i.nextElementSibling) l.insertBefore(i.nextElementSibling, i);
  else if (a === "del") i.remove();
  else if (a === "add") {
   s = f.querySelector("[data-tag-add]"); o = s.options[s.selectedIndex];
   if (!o || !o.value) return;
   // The column item of the chosen tag, pill included, as the server rendered it (A17)
   n = f.querySelector('[data-tag-tpl="' + CSS.escape(o.value) + '"]');
   if (n) l.appendChild(n.content.firstElementChild.cloneNode(true));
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
 d.addEventListener("hidden.bs.modal", function (e) {
  var m = e.target, p, b;
  if (own.delete(m)) return;
  [].forEach.call(m.querySelectorAll("form"), function (f) { f.reset(); });
  [].forEach.call(m.querySelectorAll(".is-invalid"), unmark);
  // A dialog of the drawer opened from a menu (the tags): Bootstrap returns the focus to the menu
  // item, by then hidden, so the button of the menu takes it
  p = panel();
  b = p && p.contains(m) && p.querySelector('.dropdown-menu [data-bs-target="#' + CSS.escape(m.id) + '"]');
  b = b && b.closest(".dropdown").querySelector('[data-bs-toggle="dropdown"]');
  if (b) b.focus({ preventScroll: true });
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
  k = [].find.call(e.detail.tasks || [], function (i) { return i.type === "main"; });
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
