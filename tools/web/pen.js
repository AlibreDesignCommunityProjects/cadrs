// A pen on a touch screen is a finger to the app, so it gets what fingers do: held still and
// lifted, a right-click; held and dragged, the left button (`cadrs_ui::gesture`).
//
// winit gives the app a pen as a mouse whose left button is down while the tip touches, so a
// held pen was only a held left button. While a pen's tip is down, each of its events is
// stopped before winit sees it and given to the canvas again as a touch's. A pen in the air
// stays a mouse pointer, and its barrel button stays the right button.

/** Turns the pen's tip on `canvas` into a finger. */
export function penAsFinger(canvas) {
  const down = new Set();

  const pass = (e) => {
    const copy = new PointerEvent(e.type, {
      bubbles: true,
      cancelable: true,
      composed: true,
      pointerId: e.pointerId,
      pointerType: "touch",
      isPrimary: e.isPrimary,
      clientX: e.clientX,
      clientY: e.clientY,
      screenX: e.screenX,
      screenY: e.screenY,
      button: e.button,
      buttons: e.buttons,
      pressure: e.pressure,
      width: e.width,
      height: e.height,
      ctrlKey: e.ctrlKey,
      shiftKey: e.shiftKey,
      altKey: e.altKey,
      metaKey: e.metaKey,
    });
    // winit reads positions from `offsetX`/`offsetY` and a move's from its coalesced events,
    // which a constructed event doesn't carry over: the pen's own are given.
    const coalesced = e.getCoalescedEvents?.() ?? [];
    Object.defineProperties(copy, {
      offsetX: { value: e.offsetX },
      offsetY: { value: e.offsetY },
      getCoalescedEvents: { value: () => (coalesced.length ? coalesced : [e]) },
    });
    e.stopImmediatePropagation();
    e.preventDefault();
    canvas.dispatchEvent(copy);
  };

  addEventListener("pointerdown", (e) => {
    if (e.pointerType !== "pen" || e.button !== 0 || e.target !== canvas) return;
    down.add(e.pointerId);
    pass(e);
  }, true);
  addEventListener("pointermove", (e) => {
    if (e.pointerType === "pen" && down.has(e.pointerId)) pass(e);
  }, true);
  for (const type of ["pointerup", "pointercancel"]) {
    addEventListener(type, (e) => {
      if (e.pointerType !== "pen" || !down.delete(e.pointerId)) return;
      pass(e);
    }, true);
  }
}
