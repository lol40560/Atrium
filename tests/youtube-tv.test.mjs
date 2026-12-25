import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const bridge = readFileSync(
  new URL("../src-tauri/src/youtube_tv.js", import.meta.url),
  "utf8",
);
function simulate(origin = "https://www.youtube.com") {
  const events = [],
    pad = { axes: [0, 0], buttons: [] };
  let frame;
  const document = {
    hasFocus: () => true,
    dispatchEvent: (e) => events.push(e),
  };
  runInNewContext(bridge, {
    self: document,
    top: document,
    document,
    location: { origin },
    navigator: { getGamepads: () => [null, pad] },
    requestAnimationFrame: (f) => {
      frame = f;
    },
    KeyboardEvent: class {
      constructor(type, init) {
        Object.assign(this, init, { type });
      }
    },
  });
  return { events, pad, document, frame };
}

test("TV D-pad, A/B and key release", () => {
  const { pad, events, frame } = simulate();
  for (const [i, key, code] of [
    [12, "ArrowUp", 38],
    [13, "ArrowDown", 40],
    [14, "ArrowLeft", 37],
    [15, "ArrowRight", 39],
    [0, "Enter", 13],
    [1, "Escape", 27],
  ]) {
    pad.buttons[i] = { pressed: true };
    frame(0);
    frame(50);
    assert.deepEqual(
      events.splice(0).map((e) => [e.type, e.key, e.keyCode, e.which]),
      [
        ["keydown", key, code, code],
        ["keyup", key, code, code],
      ],
    );
    pad.buttons[i].pressed = false;
    frame(60);
  }
});
test("TV stick dead zone, hold repeat and background guard", () => {
  const { pad, frame, document, events } = simulate();
  pad.axes = [0.35, -0.1];
  frame(0);
  assert.equal(events.length, 0);
  pad.axes = [-0.8, 0.6];
  frame(30);
  frame(440);
  assert.equal(events[0].key, "ArrowLeft");
  assert.equal(events[2].repeat, true);
  document.hidden = true;
  frame(1000);
  assert.equal(events.length, 4);
  assert.equal(simulate("https://accounts.google.com").frame, undefined);
});
