"""Stress X11 panel mapping and focus handoff on a private Xvfb."""
import asyncio
import sqlite3
import time

from Xlib import X, XK, display
from Xlib.ext import xtest

import background


async def exercise(bus, watcher, app, path):
    await asyncio.wait_for(watcher.service, 8)
    await asyncio.sleep(1.5)
    d = display.Display()
    root = d.screen().root
    panel = next(w for w in root.query_tree().children if w.get_geometry().width > 600)
    targets = [root.create_window(10 + i*240, 10, 200, 100, 0, X.CopyFromParent,
                                  event_mask=X.KeyPressMask) for i in range(2)]
    for target in targets:
        target.map()

    def keys(*names):
        codes = [d.keysym_to_keycode(XK.string_to_keysym(name)) for name in names]
        for code in codes:
            xtest.fake_input(d, X.KeyPress, code)
        for code in reversed(codes):
            xtest.fake_input(d, X.KeyRelease, code)
        d.sync()

    def activate(window):
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()

    async def wait_for(window, mapped):
        until = time.monotonic() + 2
        while True:
            focus = d.get_input_focus().focus
            state = panel.get_attributes().map_state
            if focus == window and state == mapped:
                return
            assert time.monotonic() < until, (i, window, focus, state, app.returncode)
            await asyncio.sleep(.005)

    with sqlite3.connect(path) as db:
        db.execute("INSERT OR REPLACE INTO settings VALUES('paste','on')")
    activate(panel)
    await asyncio.sleep(.35)
    keys("Escape")
    await asyncio.sleep(.3)
    assert panel.get_attributes().map_state == X.IsUnmapped
    shortcut = ("Control_L", "Alt_L", "v")
    for i in range(60):
        target = targets[i % 2]
        activate(target)
        keys(*shortcut)
        await wait_for(panel, X.IsViewable)
        keys(*(shortcut if i % 3 == 0 else ("Escape",)))
        await wait_for(target, X.IsUnmapped)
    print("60 alternating summons, toggles and Escape handoffs OK")

    # Losing focus must invalidate direct paste, even if the panel later
    # regains focus without a fresh summon.
    activate(targets[0])
    keys(*shortcut)
    await wait_for(panel, X.IsViewable)
    activate(targets[1])
    await asyncio.sleep(.25)
    activate(panel)
    await asyncio.sleep(.25)
    keys("Return")
    await asyncio.sleep(.4)
    assert d.get_input_focus().focus == panel
    assert panel.get_attributes().map_state == X.IsViewable
    while d.pending_events():
        event = d.next_event()
        if event.type == X.KeyPress:
            assert event.detail != d.keysym_to_keycode(XK.XK_v), "unexpected paste"
    print("Focus change disarmed paste to both targets")

    # A new explicit summon may paste only into its own target.
    activate(targets[1])
    await asyncio.sleep(.2)
    keys(*shortcut)
    await wait_for(panel, X.IsViewable)
    keys("Return")
    await wait_for(targets[1], X.IsUnmapped)
    pasted = []
    while d.pending_events():
        event = d.next_event()
        if event.type == X.KeyPress and event.detail == d.keysym_to_keycode(XK.XK_v):
            pasted.append(event.window)
    assert pasted == [targets[1]], pasted
    activate(targets[0])
    keys(*shortcut)
    await wait_for(panel, X.IsViewable)
    targets[0].destroy()
    d.sync()
    keys(*shortcut)
    await asyncio.sleep(.4)
    assert panel.get_attributes().map_state == X.IsUnmapped
    assert app.returncode is None
    print("Fresh summon pasted once, closed-target toggle hid panel")
    d.close()


if __name__ == "__main__":
    asyncio.run(background.main(exercise))
