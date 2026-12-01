// The latest indev build, read from GitHub's releases API when the page opens (a public repository, no sign-in).
// Everything the API returns is put on the page as text or as a link to github.com, never as markup.
(function () {
  "use strict";
  var REPO = "Ma1achy/Principia";
  var API = "https://api.github.com/repos/" + REPO + "/releases?per_page=30";
  var PLATFORMS = [
    { key: "macos-arm64", name: "macOS", note: "Apple silicon" },
    { key: "linux-x86_64", name: "Linux", note: "x86_64" },
    { key: "windows-x86_64", name: "Windows", note: "x86_64" }
  ];

  var buildLine = document.getElementById("build-line");
  var downloads = document.getElementById("downloads");
  var changes = document.getElementById("changes");
  var feedback = document.getElementById("feedback");

  function el(tag, text, cls) {
    var e = document.createElement(tag);
    if (text != null) e.textContent = text;
    if (cls) e.className = cls;
    return e;
  }

  function yours() {
    var p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent || "";
    if (/mac|iphone|ipad/i.test(p)) return "macos-arm64";
    if (/win/i.test(p)) return "windows-x86_64";
    if (/linux|x11/i.test(p)) return "linux-x86_64";
    return "";
  }

  function size(bytes) {
    return bytes >= 1048576 ? (bytes / 1048576).toFixed(1) + " MB" : Math.round(bytes / 1024) + " kB";
  }

  function when(iso) {
    var d = new Date(iso);
    return isNaN(d) ? "" : d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  }

  // A release's notes: "## heading", "- item" and [text](https://github.com/…) links; anything else is a paragraph.
  function link(parent, text) {
    var re = /\[([^\]]+)\]\((https:\/\/github\.com\/[^)\s]+)\)/g;
    var last = 0, m;
    while ((m = re.exec(text))) {
      parent.appendChild(document.createTextNode(text.slice(last, m.index)));
      var a = el("a", m[1]);
      a.href = m[2];
      parent.appendChild(a);
      last = re.lastIndex;
    }
    parent.appendChild(document.createTextNode(text.slice(last)));
  }

  function notes(body) {
    changes.textContent = "";
    var list = null, any = false, inChanges = false;
    String(body || "").split(/\r?\n/).forEach(function (line) {
      var h = /^##\s+(.*)$/.exec(line);
      if (h) {
        list = null;
        inChanges = /what changed/i.test(h[1]);
        return;
      }
      if (!inChanges && /what changed/i.test(body || "")) return;
      var li = /^\s*[-*]\s+(.*)$/.exec(line);
      if (li) {
        if (!list) { list = el("ul"); changes.appendChild(list); }
        var item = el("li");
        link(item, li[1]);
        list.appendChild(item);
        any = true;
      } else if (line.trim()) {
        list = null;
        var p = el("p");
        link(p, line.trim());
        changes.appendChild(p);
        any = true;
      }
    });
    if (!any) changes.appendChild(el("p", "No notes were written for this build.", "muted"));
  }

  function show(release) {
    var tag = release.tag_name;
    buildLine.textContent = tag + (release.published_at ? ", published " + when(release.published_at) : "");
    feedback.href = "https://github.com/" + REPO + "/issues/new?template=feedback.yml&build=" + encodeURIComponent(tag);
    var mine = yours(), shown = 0;
    downloads.textContent = "";
    PLATFORMS.forEach(function (p) {
      var asset = (release.assets || []).filter(function (a) { return a.name.indexOf("-" + p.key + ".") > 0; })[0];
      if (!asset) return;
      var a = el("a", null, "dl" + (p.key === mine ? " yours" : ""));
      a.href = asset.browser_download_url;
      a.appendChild(el("span", p.name, "os"));
      a.appendChild(el("span", p.note + " · " + size(asset.size), "meta"));
      downloads.appendChild(a);
      shown++;
    });
    if (shown) downloads.hidden = false;
    else buildLine.textContent += ". It has no downloads for macOS, Linux or Windows.";
    notes(release.body);
  }

  function none(message) {
    buildLine.textContent = message;
    changes.textContent = "";
    changes.appendChild(el("p", "Nothing to show yet.", "muted"));
  }

  var wanted = new URLSearchParams(location.search).get("release");

  fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then(function (r) {
      if (r.status === 403 || r.status === 429) throw new Error("limit");
      if (!r.ok) throw new Error("http " + r.status);
      return r.json();
    })
    .then(function (list) {
      var releases = list.filter(function (r) { return !r.draft; });
      // `?release=<tag>` shows any one release, to see the page's layout before an indev build exists.
      var pick = wanted
        ? releases.filter(function (r) { return r.tag_name === wanted; })[0]
        : releases.filter(function (r) { return /^indev-/.test(r.tag_name); })[0];
      if (pick) show(pick);
      else none(wanted ? "No release is tagged " + wanted + "." : "No indev build has been published yet. The first one appears the morning after the build workflow lands on main.");
    })
    .catch(function (e) {
      none(e.message === "limit"
        ? "GitHub is limiting requests from your network for the moment. Try again in a little while, or use the releases page."
        : "The latest build could not be looked up.");
      var a = el("a", "Open the releases page");
      a.href = "https://github.com/" + REPO + "/releases";
      buildLine.appendChild(document.createTextNode(" "));
      buildLine.appendChild(a);
    });
})();
