// planner WEBSITE script (W7). SE7: every URL is read from data-*.
(function () {
 "use strict";
 var d = document, nx = null;
 function hdr() {
  var m = d.querySelector('meta[name="csrf-token"]');
  return { "X-CSRF-Token": m ? m.content : "" };
 }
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
    var x = d.getElementById("errors"); // W7 Refusals
    if (x) x.innerHTML = h;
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
 // Blocking link (W7): typed id -> {id} if shown item is blocked, else {blocked_id}
 d.addEventListener("submit", function (e) {
  var f = e.target, u = f.dataset && f.dataset.blockUrl;
  if (!u) return;
  e.preventDefault();
  u = u.replace(f.dataset.blockRole === "blocked" ? "{id}" : "{blocked_id}",
   encodeURIComponent(f.elements.wiid.value.trim()));
  htmx.ajax("PUT", u, { source: f, headers: hdr() });
 });
})();
