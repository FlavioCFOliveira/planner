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
  var f = e.from, t = e.to, b = new URLSearchParams(), u, m = "POST";
  if (f === t) {
   if (e.oldIndex === e.newIndex) return;
   t.querySelectorAll("[data-wiid]").forEach(function (c) { b.append("wiid", c.dataset.wiid); });
   u = t.dataset.orderUrl; m = "PUT";
  } else {
   b.append("wiid", e.item.dataset.wiid);
   b.append("from", f.dataset.columnId);
   b.append("to", t.dataset.columnId);
   u = t.dataset.moveUrl;
  }
  fetch(u, { method: m, body: b, headers: hdr(), credentials: "same-origin" }).then(function (r) {
   if (r.status === 204) { if (f !== t) t.appendChild(e.item); return; } // FR-KBN-021
   back(e);
   return r.text().then(function (h) {
    var x = d.querySelector("[data-error-box]");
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
