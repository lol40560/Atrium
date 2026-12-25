(() => {
  if (
    self !== top ||
    location.origin !== "https://www.youtube.com" ||
    !navigator.getGamepads
  )
    return;
  const keys = [
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Enter",
    "Escape",
  ];
  let held = -1,
    next = 0;
  function frame(time) {
    requestAnimationFrame(frame);
    if (document.hidden || !document.hasFocus()) {
      held = -1;
      return;
    }
    const p = Array.from(navigator.getGamepads()).find(Boolean);
    const x = p?.axes[0] || 0,
      y = p?.axes[1] || 0;
    let i = p
      ? [12, 13, 14, 15, 0, 1].findIndex((b) => p.buttons[b]?.pressed)
      : -1;
    if (i < 0 && Math.max(Math.abs(x), Math.abs(y)) > 0.6)
      i = Math.abs(x) > Math.abs(y) ? (x < 0 ? 2 : 3) : y < 0 ? 0 : 1;
    if (held === i && (i < 0 || i > 3 || time < next)) return;
    const repeat = held === i;
    held = i;
    if (i < 0) return;
    next = time + (repeat ? 115 : 390);
    const key = keys[i],
      keyCode = [38, 40, 37, 39, 13, 27][i];
    const target = document.activeElement || document;
    for (const type of ["keydown", "keyup"]) {
      const event = new KeyboardEvent(type, {
        key,
        code: key,
        bubbles: true,
        cancelable: true,
        repeat: repeat && type === "keydown",
      });
      Object.defineProperties(event, {
        keyCode: { value: keyCode },
        which: { value: keyCode },
      });
      target.dispatchEvent(event);
    }
  }
  requestAnimationFrame(frame);

  // Atrium Pause Pill overlay (guarded for headless test environments)
  if (typeof document === "undefined" || !document.createElement) return;
  let pauseTimer = 0;
  let pill = null;
  function ensurePill() {
    if (pill || !document.body) return pill;
    pill = document.createElement("div");
    pill.id = "atrium-yt-pause-pill";
    pill.style.cssText =
      "position:fixed;top:28px;left:28px;z-index:2147483647;display:none;align-items:center;gap:12px;padding:12px 16px;border-radius:16px;background:rgba(12,15,22,0.88);backdrop-filter:blur(24px);box-shadow:inset 0 0 0 1px rgba(255,255,255,0.14),0 18px 42px rgba(0,0,0,0.5);color:#f5f7fa;font-family:-apple-system,BlinkMacSystemFont,sans-serif;font-size:13px;";
    const titleEl = document.createElement("span");
    titleEl.id = "atrium-yt-title";
    titleEl.style.cssText =
      "max-width:260px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:600;";
    const resumeBtn = document.createElement("button");
    resumeBtn.textContent = "Resume";
    resumeBtn.style.cssText =
      "border:none;border-radius:20px;padding:7px 14px;background:#f5f7fa;color:#08090c;font-weight:600;cursor:pointer;font-size:12px;";
    resumeBtn.onclick = () => {
      const v = document.querySelector("video");
      if (v) v.play();
      hidePill();
    };
    const backBtn = document.createElement("button");
    backBtn.textContent = "Back to Atrium";
    backBtn.style.cssText =
      "border:none;border-radius:20px;padding:7px 14px;background:rgba(255,255,255,0.1);color:#f5f7fa;font-weight:500;cursor:pointer;font-size:12px;";
    backBtn.onclick = () => window.close();
    pill.append(titleEl, resumeBtn, backBtn);
    document.body.appendChild(pill);
    return pill;
  }
  function hidePill() {
    clearTimeout(pauseTimer);
    if (pill) pill.style.display = "none";
  }
  function bindVideo(v) {
    if (!v || v.__atriumBound) return;
    v.__atriumBound = true;
    v.addEventListener("pause", () => {
      clearTimeout(pauseTimer);
      pauseTimer = setTimeout(() => {
        if (!v.paused || v.ended) return;
        const el = ensurePill();
        if (!el) return;
        const titleEl = el.querySelector("#atrium-yt-title");
        if (titleEl) {
          titleEl.textContent =
            document.title.replace(/\s*-\s*YouTube$/i, "") || "YouTube TV";
        }
        el.style.display = "flex";
      }, 1200);
    });
    v.addEventListener("play", hidePill);
    v.addEventListener("ended", hidePill);
  }
  if (typeof MutationObserver !== "undefined" && document.addEventListener) {
    document.addEventListener("DOMContentLoaded", () => {
      const check = () => {
        const v = document.querySelector && document.querySelector("video");
        if (v) bindVideo(v);
      };
      check();
      if (document.body) {
        new MutationObserver(check).observe(document.body, {
          childList: true,
          subtree: true,
        });
      }
    });
  }
})();
