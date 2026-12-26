"""Exercise history selection on an isolated 1920x1080 Xvfb, using only synthetic rows."""

import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from Xlib import XK, X, display
from Xlib.ext import xtest

if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
    sys.exit("Requires a private Xvfb display")
d = display.Display()


def wait_for(probe, expected):
    deadline = time.monotonic() + 5
    while True:
        actual = probe()
        if actual == expected:
            return
        if time.monotonic() >= deadline:
            raise AssertionError((probe.__name__, expected, actual))
        time.sleep(0.05)


def wait_selected(window, x, y):
    # In the default light theme, the selected label uses the blue accent.
    def selected():
        pixels = window.get_image(x, y - 11, 60, 22, X.ZPixmap, 0xffffffff).data
        return sum(b > r + 100 for b, r in zip(pixels[::4], pixels[2::4])) > 30

    wait_for(selected, True)


def key(*names):
    codes = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in names]
    for c in codes:
        xtest.fake_input(d, X.KeyPress, c)
    for c in reversed(codes):
        xtest.fake_input(d, X.KeyRelease, c)
    d.sync()
    time.sleep(0.15)


def click(window, x, y):
    g = window.get_geometry()
    xtest.fake_input(d, X.MotionNotify, x=g.x + x, y=g.y + y)
    d.sync()
    time.sleep(0.1)
    xtest.fake_input(d, X.ButtonPress, 1)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(0.25)


def check(path):
    def rows():
        with sqlite3.connect(path) as db:
            return db.execute(
                "SELECT id,tags,favorite,shared FROM clips ORDER BY id"
            ).fetchall()

    time.sleep(1.7)
    history = next(
        w
        for w in d.screen().root.query_tree().children
        if w.get_geometry().width == 1200
    )
    assert history.get_geometry().height == 864
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)

    def remaining():
        with sqlite3.connect(path) as db:
            return db.execute(
                "SELECT shared,max(0,share_until-unixepoch()) FROM clips WHERE id=3"
            ).fetchone()

    click(history, 1134, 109)
    assert remaining() == (0, 0)
    key("Escape")
    assert remaining() == (0, 0)
    click(history, 1134, 109)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET body='changed during review' WHERE id=3")
    click(history, 110, 829)
    assert remaining() == (0, 0)
    key("Escape")
    click(history, 1134, 109)
    click(history, 110, 829)
    shared, seconds = remaining()
    assert shared == 0 and 895 <= seconds <= 900, remaining()
    click(history, 1134, 109)
    assert remaining() == (0, 0)
    print("MCP review, cancel, concurrent edit, timed grant and revoke OK")
    click(history, 30, 61)
    click(history, 200, 110)
    key("Down")
    key("Shift_L", "space")
    key("t")
    key("u")
    key("x")
    key("Return")
    time.sleep(0.45)
    assert rows() == [(1, "test", 0, 1), (2, "test ux", 0, 0), (3, "test ux", 0, 0)], (
        rows()
    )
    key("Control_L", "a")
    key("f")
    time.sleep(0.45)
    assert all(row[2] for row in rows())
    key("Control_L", "a")
    key("Delete")
    key("Escape")
    assert len(rows()) == 3
    key("Escape")
    key("slash")
    key("u")
    key("x")
    key("Escape")
    time.sleep(0.45)
    # Locate the second result while favorites, tag presence and text filters
    # are all active. Returning must scope Select All to the original results.
    click(history, 910, 24)
    click(history, 244, 61)
    click(history, 886, 170)
    key("Return")
    assert subprocess.check_output(["xclip", "-selection", "clipboard", "-out"],
                                   timeout=3) == b"two"
    key("Down")
    key("Return")
    assert subprocess.check_output(["xclip", "-selection", "clipboard", "-out"],
                                   timeout=3) == b"one"
    click(history, 892, 24)
    key("Return")
    assert subprocess.check_output(["xclip", "-selection", "clipboard", "-out"],
                                   timeout=3) == b"two"
    print("Mouse locate and return from filtered history OK")
    key("Control_L", "a")
    key("Delete")
    time.sleep(0.45)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET body='revised' WHERE id=2")
    click(history, 795, 466)
    time.sleep(0.55)
    assert len(rows()) == 3
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=2").fetchone() == ("revised",)
    print("Concurrent content edit stopped the entire deletion")
    key("Delete")
    time.sleep(0.45)
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body,tags) VALUES('new','ux')")
    time.sleep(1.3)
    click(history, 795, 466)
    time.sleep(0.4)
    assert rows() == [(1, "test", 1, 1), (4, "ux", 0, 0)], rows()
    print(
        "Batch: range, tags, share revocation, favorites, cancel, filtered deletion with concurrent insertion OK"
    )


def run(test):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "zhifan" / "history.db"
        path.parent.mkdir()
        with sqlite3.connect(path) as db:
            db.executescript("""
            CREATE TABLE clips(id INTEGER PRIMARY KEY AUTOINCREMENT,body TEXT,tags TEXT DEFAULT '',favorite INTEGER DEFAULT 0,shared INTEGER DEFAULT 0,created INTEGER DEFAULT (unixepoch()));
            INSERT INTO clips(body,tags,shared) VALUES('one','test',1),('two','test',1),('three','test',0);
            CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO settings VALUES('mcp','on');
            """)
        env = dict(os.environ, XDG_DATA_HOME=tmp)
        env.pop("WAYLAND_DISPLAY", None)
        app = subprocess.Popen([sys.argv[1], "--history"], env=env)
        try:
            test(path)
            assert app.poll() is None
        finally:
            app.terminate()
            app.wait(timeout=5)
            d.close()


if __name__ == "__main__":
    run(check)
