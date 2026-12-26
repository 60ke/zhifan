"""Wake the tray panel between DB polls on an isolated Xvfb with 100k rows."""
import asyncio
import sqlite3
import subprocess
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
    target = root.create_window(10, 10, 200, 100, 0, X.CopyFromParent)
    target.map()

    def keys(*names):
        codes = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in names]
        for code in codes:
            xtest.fake_input(d, X.KeyPress, code)
        for code in reversed(codes):
            xtest.fake_input(d, X.KeyRelease, code)
        d.sync()

    async def wait_for(condition):
        until = time.monotonic() + 3
        while not condition():
            assert time.monotonic() < until, "window transition timed out"
            await asyncio.sleep(.005)

    def hidden():
        return panel.get_attributes().map_state == X.IsUnmapped

    async def wake(*actions):
        target.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        start = time.monotonic()
        keys("Control_L", "Alt_L", "v")
        await wait_for(lambda: d.get_input_focus().focus == panel)
        print(f"shortcut to focus {(time.monotonic()-start)*1000:.0f}ms")
        for action in actions:
            keys(*action.split("+"))
        await asyncio.sleep(.75)

    def expect(text):
        actual = subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=3)
        assert actual == text.encode(), (actual, text)

    def reset_clipboard():
        subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"sentinel",
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       check=True, timeout=3)
        expect("sentinel")

    def insert(text):
        with sqlite3.connect(path) as db:
            db.execute("INSERT INTO clips(body) VALUES(?)", (text,))

    panel.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    await asyncio.sleep(.3)
    keys("Escape")
    await wait_for(hidden)
    reset_clipboard()
    insert("alt test")
    await wake("Alt_L+2")
    expect("record 100000")
    await wait_for(hidden)
    reset_clipboard()
    insert("copy test")
    await wake("Right", "Control_L+c")
    expect("alt test")
    assert not hidden()
    keys("Home")
    await asyncio.sleep(.2)
    keys("Escape")
    await wait_for(hidden)
    reset_clipboard()
    insert("newest")
    await wake("Return")
    expect("newest")
    await wait_for(hidden)
    reset_clipboard()
    insert("next")
    await wake("Right", "Return")
    expect("newest")
    await wait_for(hidden)
    reset_clipboard()
    insert("another")
    await wake("Return")
    expect("newest")
    await wait_for(hidden)
    reset_clipboard()
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE body='newest'")
    await wake("Return")
    expect("sentinel")
    assert not hidden()
    keys("Escape")
    await wait_for(hidden)
    # A vanished first row must not be confused with a newer insertion.
    await wake("Home")
    keys("Escape")
    await wait_for(hidden)
    reset_clipboard()
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE body='another'")
    await wake("Return")
    expect("sentinel")
    assert not hidden()
    keys("Escape")
    await wait_for(hidden)
    print("Deleted head cancelled queued Enter on wake")
    # Execute before the first dock frame, then replace that exact row
    # between wakes. The restored position must not transfer to the new text.
    await wake("Home", "Right", "Return")
    expect("copy test")
    await wait_for(hidden)
    reset_clipboard()
    with sqlite3.connect(path) as db:
        clip = db.execute("SELECT id FROM clips WHERE body='copy test'").fetchone()[0]
        db.execute("DELETE FROM clips WHERE id=?", (clip,))
        db.execute("INSERT INTO clips(id,body) VALUES(?,'replacement')", (clip,))
    await wake("Return")
    expect("sentinel")
    assert not hidden()
    keys("Escape")
    await wait_for(hidden)
    print("Replacement between wakes cancelled queued Enter")
    # Suspended version polling must not suppress deadline cleanup.
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET share_until=unixepoch()+1 WHERE id=1")
    await asyncio.sleep(2.5)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT share_until FROM clips WHERE id=1").fetchone() == (0,)
    assert hidden() and app.returncode is None
    d.close()
    print("Fast wake, navigation, restored/deleted selection and hidden expiry OK")


if __name__ == "__main__":
    asyncio.run(background.main(exercise))
