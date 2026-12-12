// A phone's on-screen keyboard for the app's text fields (issue #545).
//
// A browser shows its keyboard for an element it knows text goes into, and the app draws its
// fields on a canvas. So the page keeps inputs nobody sees (the app says where its fields are,
// `cadrs_app::soft_keyboard`), and what is typed in them is given to the canvas as key presses,
// which the app reads as a keyboard's.
//
// On a touch screen each field has an input lying over it (a pad), so a finger's or a stylus's
// tap lands on a real input and the browser itself focuses it and shows its keyboard: an Android
// WebView (DuckDuckGo's browser, an app's pages) shows none for a focus taken by a script, even
// in the tap's own handler. The pad hands each of its pointer events on to the canvas, so the
// app sees the tap as its own. Where a tap still lands on the canvas (the field moved), the page
// takes the focus for a hidden input of its own in the tap's handler, which Chrome and iOS
// answer with their keyboards (iOS shows none for a focus taken later).
//
// A number's field gets the keypad of digits. Tapped again while it has the focus it gets the
// letters, for a variable's name or a unit, and tapped once more the digits again.
//
// A stylus's tip counts as a finger; it fires no touch events, so its lifting is its `pointerup`.
// Nothing here runs for a mouse: a page with a keyboard keeps its keys on the canvas.

// What an input holds between keys, so Backspace always has something to delete.
const REST = "................";
// A finger this near a field (CSS px) is on it.
const NEAR = 8;
// How long (ms) the app has to give a tapped field the focus before the keyboard goes again.
const PATIENCE = 800;

const CODES = { Backspace: "Backspace", Enter: "Enter", " ": "Space" };

function codeOf(key) {
  if (CODES[key]) return CODES[key];
  if (/^[a-z]$/i.test(key)) return `Key${key.toUpperCase()}`;
  if (/^[0-9]$/.test(key)) return `Digit${key}`;
  return "";
}

/** What changed between two values of the input: how many characters went from the end of
 *  `before`, and what came in their place. */
export function typed(before, after) {
  let same = 0;
  while (same < before.length && same < after.length && before[same] === after[same]) same++;
  return { erased: [...before.slice(same)].length, text: after.slice(same) };
}

/** Starts the keyboard for `canvas`. Returns what the app calls with its fields: six numbers
 *  each (left, top, width, height in CSS px, 1 for a number's field, 1 for the one with the
 *  focus). */
export function touchKeyboard(canvas) {
  const held = new WeakMap();
  const press = (key, more = {}) => {
    const init = { key, code: codeOf(key), bubbles: true, cancelable: true, ...more };
    canvas.dispatchEvent(new KeyboardEvent("keydown", init));
    canvas.dispatchEvent(new KeyboardEvent("keyup", init));
  };
  const rest = (input) => {
    held.set(input, REST);
    input.value = REST;
    input.setSelectionRange(REST.length, REST.length);
  };

  const input = () => {
    const el = document.createElement("input");
    el.type = "text";
    el.autocomplete = "off";
    el.autocapitalize = "off";
    el.spellcheck = false;
    el.setAttribute("autocorrect", "off");
    el.setAttribute("aria-hidden", "true");
    el.tabIndex = -1;
    // (16 px: iOS zooms the page in on a focused input with smaller text.)
    el.style.cssText =
      "position:fixed;left:0;top:0;width:1px;height:1px;padding:0;margin:0;border:0;outline:0;" +
      "opacity:0;font-size:16px;pointer-events:none;caret-color:transparent;color:transparent;" +
      "background:transparent;touch-action:none;box-sizing:border-box;";
    rest(el);
    el.addEventListener("focus", () => rest(el));
    el.addEventListener("input", (e) => {
      const { erased, text } = typed(held.get(el) ?? REST, el.value);
      for (let i = 0; i < erased; i++) press("Backspace");
      for (const ch of text) press(ch);
      held.set(el, el.value);
      // (Not in the middle of a word the keyboard is still composing.)
      if (!e.isComposing && (el.value.length < 4 || el.value.length > 64)) rest(el);
    });
    // The keys that type nothing: a keyboard's own (Enter, on a phone's too), and chords.
    el.addEventListener("keydown", (e) => {
      const named = e.key.length > 1 && !["Unidentified", "Process", "Dead", "Backspace"].includes(e.key);
      const chord = (e.ctrlKey || e.metaKey) && e.key.length === 1;
      if (e.isComposing || !(named || chord)) return;
      if (["Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
      e.preventDefault();
      press(e.key, {
        code: e.code || codeOf(e.key),
        ctrlKey: e.ctrlKey, shiftKey: e.shiftKey, altKey: e.altKey, metaKey: e.metaKey,
      });
    });
    document.body.append(el);
    return el;
  };

  // The input a script focuses.
  const keys = input();
  // The inputs over the fields, one each.
  const pads = [];

  let fields = [];
  let byTouch = false;
  // The last pointer was a finger or a stylus, so the pads take taps.
  let fingers = navigator.maxTouchPoints > 0;
  let asked = 0;
  // A number's field is shown the letters (it was tapped again).
  let letters = false;

  const focused = () => fields.find((f) => f.focused);
  const mine = (el) => el === keys || pads.includes(el);
  const active = () => (mine(document.activeElement) ? document.activeElement : null);
  const modeOf = (field) => (field.number && !letters ? "decimal" : "text");
  const show = (field) => {
    const mode = modeOf(field);
    const now = active();
    if (now && now.inputMode === mode) return;
    // (A keyboard that is up keeps its keys until the focus is taken again.)
    now?.blur();
    // Where the field is, so the browser scrolls it clear of the keyboard.
    keys.style.left = `${field.x}px`;
    keys.style.top = `${field.y}px`;
    keys.inputMode = mode;
    keys.focus();
  };
  const hide = () => {
    const now = active();
    if (!now) return;
    now.blur();
    canvas.focus();
  };

  const place = () => {
    fields.forEach((f, i) => {
      const pad = pads[i] ?? (pads[i] = padFor());
      Object.assign(pad.style, {
        left: `${f.x}px`, top: `${f.y}px`, width: `${f.w}px`, height: `${f.h}px`,
        display: "block", pointerEvents: fingers ? "auto" : "none",
      });
      if (pad !== active()) pad.inputMode = modeOf(f);
    });
    for (const pad of pads.slice(fields.length)) pad.style.display = "none";
  };

  // A pad hands its pointer's events on to the canvas, and takes only a finger's tap itself.
  const padFor = () => {
    const pad = input();
    const pass = (e) => {
      const rect = canvas.getBoundingClientRect();
      const copy = new PointerEvent(e.type, {
        bubbles: true, cancelable: true, composed: true,
        pointerId: e.pointerId,
        pointerType: e.pointerType === "mouse" ? "mouse" : "touch",
        isPrimary: e.isPrimary,
        clientX: e.clientX, clientY: e.clientY, screenX: e.screenX, screenY: e.screenY,
        button: e.button, buttons: e.buttons, pressure: e.pressure,
        width: e.width, height: e.height,
        ctrlKey: e.ctrlKey, shiftKey: e.shiftKey, altKey: e.altKey, metaKey: e.metaKey,
      });
      // winit reads positions from `offsetX`/`offsetY`, and a move's from its coalesced events,
      // whose offsets are the pad's: the copy is its own only one.
      Object.defineProperties(copy, {
        offsetX: { value: e.clientX - rect.left },
        offsetY: { value: e.clientY - rect.top },
        getCoalescedEvents: { value: () => [copy] },
      });
      canvas.dispatchEvent(copy);
    };
    pad.addEventListener("pointerdown", (e) => {
      // A mouse's press would focus the pad: the canvas has it instead, and the pads stand aside.
      if (e.pointerType === "mouse") {
        e.preventDefault();
        fingers = false;
        place();
      }
      pass(e);
    });
    for (const type of ["pointermove", "pointerup", "pointercancel"]) pad.addEventListener(type, pass);
    // A tap leaves the caret where it lands, and `typed` reads edits at the end.
    pad.addEventListener("click", () => rest(pad));
    // (A long press is the app's right-click, not the browser's menu for the input.)
    pad.addEventListener("contextmenu", (e) => e.preventDefault());
    return pad;
  };

  addEventListener("pointerdown", (e) => {
    byTouch = e.pointerType !== "mouse";
    if (e.isTrusted && fingers !== byTouch) {
      fingers = byTouch;
      place();
    }
  }, true);
  const lifted = (x, y, target) => {
    const field = fields.find((f) =>
      x >= f.x - NEAR && x <= f.x + f.w + NEAR && y >= f.y - NEAR && y <= f.y + f.h + NEAR);
    if (!field) return;
    const again = active() !== null && field.focused;
    letters = again && field.number && !letters;
    if (pads.includes(target)) {
      // The browser focuses the pad after this, with its keyboard: blurred, it comes back with
      // the other keys.
      if (again) active().blur();
      target.inputMode = modeOf(field);
    } else {
      show(field);
    }
    asked = performance.now();
    // (A field that didn't take the tap: one under a dialog, one that is off.)
    setTimeout(() => { if (!focused()) hide(); }, PATIENCE);
  };
  addEventListener("touchend", (e) => {
    const t = e.changedTouches[0];
    if (e.touches.length === 0 && t) lifted(t.clientX, t.clientY, e.target);
  }, true);
  // (Only the pen's own event: `pen.js` and the pads pass the app untrusted copies.)
  addEventListener("pointerup", (e) => {
    if (e.isTrusted && e.pointerType === "pen") lifted(e.clientX, e.clientY, e.target);
  }, true);

  return (numbers) => {
    fields = [];
    for (let i = 0; i + 5 < numbers.length; i += 6) {
      const [x, y, w, h, number, focus] = numbers.slice(i, i + 6);
      fields.push({ x, y, w, h, number: number > 0, focused: focus > 0 });
    }
    place();
    const field = focused();
    if (field && byTouch) {
      // (A field focused by something else than a tap on it, a dialog that opens with one:
      // browsers that allow it show the keyboard.)
      show(field);
    } else if (!field && performance.now() - asked > PATIENCE) {
      hide();
    }
  };
}
