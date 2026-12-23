// Sarphat site — progressive enhancement only. The page works without this file.
(function () {
  "use strict";

  // Footer year
  var yearEl = document.querySelector("[data-year]");
  if (yearEl) yearEl.textContent = String(new Date().getFullYear());

  // Mobile nav toggle
  var toggle = document.querySelector(".nav-toggle");
  var nav = document.getElementById("site-nav");
  if (toggle && nav) {
    toggle.addEventListener("click", function () {
      var open = nav.classList.toggle("open");
      toggle.setAttribute("aria-expanded", String(open));
      toggle.setAttribute("aria-label", open ? "Close menu" : "Open menu");
    });
    nav.addEventListener("click", function (e) {
      if (e.target.closest("a")) {
        nav.classList.remove("open");
        toggle.setAttribute("aria-expanded", "false");
      }
    });
  }

  // Highlight the download card for the visitor's OS (all link to releases/latest)
  var ua = (navigator.userAgent || "") + " " + (navigator.platform || "");
  var os = /Win/i.test(ua) ? "win" : /Linux/i.test(ua) ? "linux" : /Mac/i.test(ua) ? "mac" : null;
  if (os) {
    var card = document.querySelector('[data-os="' + os + '"]');
    if (card && card.closest(".card")) {
      var c = card.closest(".card");
      c.style.borderColor = "var(--accent)";
      c.style.borderWidth = "2px";
      var badge = document.createElement("p");
      badge.textContent = "● Recommended for your system";
      badge.style.cssText = "color:var(--accent-ink);background:var(--accent);display:inline-block;padding:2px 12px;border-radius:999px;font-weight:700;font-size:.82rem;margin:0 0 10px";
      c.insertBefore(badge, c.firstChild);
    }
    var heroBadge = document.querySelector("[data-os-badge]");
    if (heroBadge) {
      heroBadge.hidden = false;
      heroBadge.textContent = "· " + (os === "win" ? "Windows" : os === "linux" ? "Linux" : "macOS") + " detected";
    }
  }
})();
