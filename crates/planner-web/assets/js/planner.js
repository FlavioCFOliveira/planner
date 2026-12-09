// planner WEBSITE script (W7). SE7: every URL is read from data-*; text is set with
// textContent and only classes and attributes are changed.
(function () {
 "use strict";
 var d = document, nx = null, seq = 0, marks = new WeakMap(), last = null;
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
  var c = e.detail && e.detail.ctx, t, src;
  if (!c || !c.response || c.response.status < 400) return;
  t = typeof c.target === "string" ? d.querySelector(c.target) : c.target;
  if (!t || t !== errs()) return;
  src = c.sourceElement;
  place(formOf(src), src, c.sourceEvent && c.sourceEvent.submitter);
 });
 d.addEventListener("htmx:before:request", function (e) {
  var c = e.detail && e.detail.ctx, m = c && c.request && c.request.method;
  if (m && m.toUpperCase() !== "GET") clear(formOf(c.sourceElement));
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

 function back(e) { e.from.insertBefore(e.item, nx); }
 function end(e) {
  var f = e.from, t = e.to, b = new URLSearchParams(), u, m = "POST", w, l, i;
  if (f === t) {
   if (e.oldIndex === e.newIndex) return;
   t.querySelectorAll("[data-wiid]").forEach(function (c) { b.append("wiid", c.dataset.wiid); });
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
   i = l.indexOf(e.item);
   if (l[i + 1]) { b.append("anchor", l[i + 1].dataset.wiid); b.append("place", "before"); }
   else if (i > 0) { b.append("anchor", l[i - 1].dataset.wiid); b.append("place", "after"); }
   u = t.dataset.moveUrl;
  }
  clear(null);
  fetch(u, { method: m, body: b, headers: hdr(), credentials: "same-origin" }).then(function (r) {
   if (r.status === 204) {
    // FR-KBN-026: the dropped card stays; a copy already in t was moved (position) or kept
    if (f !== t) [].forEach.call(t.querySelectorAll('[data-wiid="' + w + '"]'), function (c) {
     if (c !== e.item) (b.has("anchor") ? c : e.item).remove();
    });
    return;
   }
   back(e);
   return r.text().then(function (h) {
    var x = errs(); // W7 Refusals; every entry stays in the alert (no form)
    if (x) { x.innerHTML = h; place(null, null, null); }
   });
  }, function () { back(e); });
 }
 // data-move-url only when can_move (LA29)
 function bind(r) {
  if (!r.querySelectorAll || !window.Sortable) return;
  r.querySelectorAll("[data-move-url]").forEach(function (c) {
   if (!Sortable.get(c)) Sortable.create(c, { group: c.dataset.moveUrl, draggable: "[data-wiid]",
    onStart: function (e) { nx = e.item.nextElementSibling; }, onEnd: end });
  });
 }
 d.addEventListener("DOMContentLoaded", function () { bind(d); });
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
