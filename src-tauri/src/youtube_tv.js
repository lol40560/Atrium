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
})();
