// The page's loading screen and tab icon. Classic script, no dependencies beyond the brand's mark scripts.
//
// The mark is the brand's animated icon in the visitor's light or dark variant; the bar below it is set by `Loading.set`
// from the loader's real progress, never a timer. `Loading.done` removes the screen. The tab icon is the brand's
// animated favicon: Safari keeps the static icons of the head, and everywhere else the theme-bound static icons are
// dropped, because the animation rewrites one icon link and a link bound to the other theme would hide it.
(function () {
  const root = document.getElementById("loading");
  const fill = document.getElementById("loading-fill");
  const label = document.getElementById("loading-label");
  const value = document.getElementById("loading-value");
  const dark = matchMedia("(prefers-color-scheme: dark)");
  let mounted = null;

  function mount() {
    if (!root || !window.PrincipiaMark) return;
    const holder = document.getElementById("loading-mark");
    if (mounted) mounted.destroy();
    holder.replaceChildren();
    const side = Math.min(320, Math.round(Math.min(innerWidth, innerHeight) * 0.5));
    mounted = PrincipiaMark[dark.matches ? "icon-dark" : "icon-light"].mount(holder, {
      size: side,
      transparent: true,
      backdrop: "transparent",
    });
  }
  mount();
  dark.addEventListener("change", mount);

  const safari = /^((?!chrome|android).)*safari/i.test(navigator.userAgent);
  if (!safari) {
    document.querySelectorAll('link[rel="icon"][media]').forEach((link) => link.remove());
  }

  window.Loading = {
    // `fraction` in 0..1 (clamped, and never backwards); `text` the short label.
    set(fraction, text) {
      if (!root) return;
      const clamped = Math.max(0, Math.min(1, fraction));
      const shown = Math.max(clamped, Number(root.dataset.fraction ?? 0));
      root.dataset.fraction = String(shown);
      fill.style.transform = `scaleX(${shown})`;
      root.setAttribute("aria-valuenow", String(Math.round(shown * 100)));
      value.textContent = `${Math.round(shown * 100)}%`;
      if (text !== undefined) label.textContent = text;
    },
    done() {
      if (!root) return;
      if (mounted) mounted.destroy();
      mounted = null;
      root.remove();
    },
  };
})();
