// Read-along bridge for the book page (QWebChannel object "bridge").
//
// Python sends the chapter's paragraphs and segments (same extraction as
// sarphat.epub.zip_book). We walk the DOM's block elements in document order,
// match each Python paragraph to the next block whose normalized text equals
// it, then wrap each segment's character range in <span data-seg="n">.
//
// JS → Python: segmentClicked(n), contextMenu(n, x, y), visibleRangeChanged(first, last),
//              scrolled(fraction), userScrolled(), ready(), alignment(matched, total)
// Python → JS: setSegments(json), setCurrent(n), scrollTo(n, smooth), applyTheme(json),
//              setScroll(fraction), turnPage(delta)
(function () {
  "use strict";
  var BLOCK = /^(P|DIV|H[1-6]|LI|TR|BLOCKQUOTE|SECTION|ARTICLE|HEADER|FOOTER|ASIDE|FIGURE|FIGCAPTION|PRE|DD|DT|TABLE|UL|OL|HR|TITLE|MAIN|BODY|TD|TH)$/;
  var SPACE = /[\s ​]/;
  var bridge = null;
  var current = -1;
  var programmaticScroll = 0;
  var layout = "scroll";

  function isBlock(el) { return el.nodeType === 1 && BLOCK.test(el.tagName.toUpperCase()); }

  // Collect "lines" the way the Python extractor does: block boundaries and <br>
  // split text; runs of whitespace collapse to one space; lines are trimmed.
  function collectLines(root) {
    var lines = [];
    var cur = { text: "", map: [], pendingSpace: false };
    function flush() {
      if (cur.text.length) lines.push({ text: cur.text, map: cur.map });
      cur = { text: "", map: [], pendingSpace: false };
    }
    function walk(node) {
      if (node.nodeType === 3) {
        var s = node.nodeValue;
        for (var i = 0; i < s.length; i++) {
          var ch = s[i];
          if (ch === "\u00ad") continue; // &shy; decodes to nothing in Python
          if (SPACE.test(ch)) {
            if (cur.text.length) cur.pendingSpace = true;
            continue;
          }
          if (cur.pendingSpace) {
            cur.text += " ";
            cur.map.push({ node: node, offset: i, space: true });
            cur.pendingSpace = false;
          }
          cur.text += ch;
          cur.map.push({ node: node, offset: i });
        }
        return;
      }
      if (node.nodeType !== 1) return;
      var tag = node.tagName.toUpperCase();
      if (tag === "SCRIPT" || tag === "STYLE" || tag === "SVG" || tag === "HEAD") return;
      if (tag === "BR") { flush(); return; }
      var block = isBlock(node);
      if (block) flush();
      for (var c = node.firstChild; c; c = c.nextSibling) walk(c);
      if (block) flush();
    }
    walk(root);
    flush();
    return lines;
  }

  function wrapRange(line, start, end, seg) {
    // Wrap [start, end) of a line, one span per text-node piece.
    var pieces = [];
    var i = start;
    while (i < end) {
      var m = line.map[i];
      if (m.space && i === start) { i++; continue; }
      var node = m.node, from = m.offset, to = from + 1, j = i + 1;
      while (j < end && line.map[j].node === node) { to = line.map[j].offset + 1; j++; }
      pieces.push({ node: node, from: from, to: to });
      i = j;
    }
    // Wrap from last to first so earlier offsets stay valid.
    for (var k = pieces.length - 1; k >= 0; k--) {
      var p = pieces[k];
      var range = document.createRange();
      range.setStart(p.node, p.from);
      range.setEnd(p.node, Math.min(p.to, p.node.nodeValue.length));
      var span = document.createElement("span");
      span.className = "sp-seg";
      span.setAttribute("data-seg", seg);
      try { range.surroundContents(span); } catch (e) { /* crossing element boundary: skip */ }
    }
  }

  function setSegments(json) {
    var data = JSON.parse(json); // {paragraphs: [text], segments: [[paragraph, start, end]]}
    var root = document.getElementById("sp-page") || document.body;
    var lines = collectLines(root);
    var byPara = {};
    data.segments.forEach(function (s, n) { (byPara[s[0]] = byPara[s[0]] || []).push([n, s[1], s[2]]); });
    var li = 0, matched = 0;
    for (var p = 0; p < data.paragraphs.length; p++) {
      var want = data.paragraphs[p];
      var found = -1;
      for (var k = li; k < lines.length && k < li + 40; k++) {
        var t = lines[k].text;
        if (t === want || (t.length === want.length && t.normalize("NFC") === want)) { found = k; break; }
      }
      if (found < 0) continue;
      matched++;
      var line = lines[found];
      var segs = byPara[p] || [];
      // Wrap later segments first so offsets inside the line stay valid.
      for (var q = segs.length - 1; q >= 0; q--) wrapRange(line, segs[q][1], segs[q][2], segs[q][0]);
      li = found + 1;
    }
    if (bridge) bridge.alignment(matched, data.paragraphs.length);
  }

  function spans(n) { return document.querySelectorAll('[data-seg="' + n + '"]'); }

  function setCurrent(n) {
    if (current >= 0) spans(current).forEach(function (s) { s.classList.remove("sp-current"); s.classList.add("sp-was"); setTimeout(function () { s.classList.remove("sp-was"); }, 220); });
    current = n;
    if (n >= 0) spans(n).forEach(function (s) { s.classList.add("sp-current"); });
    document.body.classList.toggle("sp-reading", n >= 0);
  }

  function scrollTo(n, smooth) {
    var s = spans(n)[0];
    if (!s) return;
    if (layout !== "scroll") { pageTo(s); return; }
    var r = s.getBoundingClientRect();
    var target = window.scrollY + r.top - window.innerHeight / 3;
    programmaticScroll = Date.now();
    window.scrollTo({ top: Math.max(0, target), behavior: smooth ? "smooth" : "auto" });
  }

  // Paginated layouts use CSS columns on #sp-page and scroll horizontally.
  function pageWidth() { return document.documentElement.clientWidth; }
  function pageTo(el) {
    var page = document.scrollingElement;
    var x = el.getBoundingClientRect().left + page.scrollLeft;
    var w = pageWidth() / (layout === "two" ? 1 : 1);
    programmaticScroll = Date.now();
    page.scrollLeft = Math.floor(x / w) * w;
  }
  function turnPage(delta) {
    var page = document.scrollingElement;
    if (layout === "scroll") { window.scrollBy({ top: delta * window.innerHeight * 0.9, behavior: "smooth" }); return; }
    page.scrollLeft = Math.max(0, page.scrollLeft + delta * pageWidth());
  }

  function applyTheme(json) {
    var t = JSON.parse(json);
    var root = document.documentElement;
    Object.keys(t.vars || {}).forEach(function (k) { root.style.setProperty("--" + k, t.vars[k]); });
    layout = t.layout || "scroll";
    document.body.className = document.body.className.replace(/\bsp-layout-\S+/g, "") + " sp-layout-" + layout;
    document.body.classList.toggle("sp-dim", !!t.dim);
    document.body.classList.toggle("sp-justify", !!t.justify);
    document.body.classList.toggle("sp-publisher-font", !!t.publisherFont);
    document.body.classList.toggle("sp-reduce-motion", !!t.reduceMotion);
  }

  function setScroll(f) {
    programmaticScroll = Date.now();
    var max = document.documentElement.scrollHeight - window.innerHeight;
    window.scrollTo(0, Math.max(0, f * max));
  }

  function reportVisible() {
    if (!bridge) return;
    var all = document.querySelectorAll("[data-seg]");
    var first = -1, last = -1;
    for (var i = 0; i < all.length; i++) {
      var r = all[i].getBoundingClientRect();
      if (r.bottom > 0 && r.top < window.innerHeight && r.right > 0 && r.left < window.innerWidth) {
        var n = parseInt(all[i].getAttribute("data-seg"), 10);
        if (first < 0) first = n;
        last = n;
      }
    }
    bridge.visibleRangeChanged(first, last);
    var max = document.documentElement.scrollHeight - window.innerHeight;
    bridge.scrolled(max > 0 ? window.scrollY / max : 0);
  }

  var scrollTimer = null;
  window.addEventListener("scroll", function () {
    if (bridge && Date.now() - programmaticScroll > 800) bridge.userScrolled();
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(reportVisible, 150);
  }, { passive: true });

  document.addEventListener("click", function (e) {
    var s = e.target.closest && e.target.closest("[data-seg]");
    if (s && bridge && !window.getSelection().toString()) bridge.segmentClicked(parseInt(s.getAttribute("data-seg"), 10));
    var a = e.target.closest && e.target.closest("a[href]");
    if (a) e.preventDefault(); // links stay inside the app
  });
  document.addEventListener("contextmenu", function (e) {
    var s = e.target.closest && e.target.closest("[data-seg]");
    if (s && bridge) {
      e.preventDefault();
      bridge.contextMenu(parseInt(s.getAttribute("data-seg"), 10), e.screenX, e.screenY, window.getSelection().toString());
    }
  });
  // After a resize, tell Qt once a frame at the new size has been drawn, so
  // the cover hiding Chromium's stale/black frame can be lifted.
  window.addEventListener("resize", function () {
    requestAnimationFrame(function () {
      requestAnimationFrame(function () { if (bridge) bridge.painted(); });
    });
  });
  document.addEventListener("keydown", function (e) { if (bridge) bridge.key(e.key, e.shiftKey, e.ctrlKey || e.metaKey); });

  window.sarphat = { setSegments: setSegments, setCurrent: setCurrent, scrollTo: scrollTo, applyTheme: applyTheme, setScroll: setScroll, turnPage: turnPage };

  function connect() {
    if (typeof QWebChannel === "undefined" || typeof qt === "undefined") return;
    new QWebChannel(qt.webChannelTransport, function (channel) {
      bridge = channel.objects.bridge;
      bridge.ready();
    });
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", connect); else connect();
})();
