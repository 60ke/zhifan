"""Change the live panel from the history window on a private Xvfb desktop."""
import os
import sqlite3
import subprocess
import sys
import tempfile
import time

from Xlib import X, XK, Xatom, display
from Xlib.ext import xtest

if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
    sys.exit("Requires a private Xvfb display")
d = display.Display()
assert (d.screen().width_in_pixels, d.screen().height_in_pixels) == (1920, 1080)


def geometry(window):
    g = window.get_geometry()
    return g.x, g.y, g.width, g.height


def windows():
    return [w for w in d.screen().root.query_tree().children
            if w.get_attributes().map_state == X.IsViewable and geometry(w)[2] >= 360]


def wait_for(condition):
    for _ in range(80):
        if condition():
            return
        time.sleep(0.05)
    raise AssertionError([geometry(w) for w in windows()])


def click(window, x, y):
    left, top, _, _ = geometry(window)
    xtest.fake_input(d, X.MotionNotify, x=left+x, y=top+y)
    d.sync()
    time.sleep(0.12)
    xtest.fake_input(d, X.ButtonPress, 1)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(0.3)


with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    for restart in (False, True):
        path = os.path.join(tmp, "zhifan", "history.db")
        if restart:
            with sqlite3.connect(path) as db:
                db.execute("INSERT OR REPLACE INTO settings VALUES('retention','7')")
                db.execute("INSERT INTO clips(body,created) VALUES('expired',1)")
                db.execute("INSERT INTO clips(body,created,favorite) VALUES('starred',1,1)")
                db.execute("INSERT INTO clips(body,share_until) VALUES('recent',1)")
        app = subprocess.Popen([sys.argv[1]], env=env)
        try:
            wait_for(lambda: len(windows()) == 1)
            panel, = windows()
            time.sleep(1)
            final = (384, 32, 1152, 238)
            if restart:
                wait_for(lambda: geometry(panel) == final)
                with sqlite3.connect(path) as db:
                    assert db.execute(
                        "SELECT body,share_until FROM clips ORDER BY id"
                    ).fetchall() == [("starred", 0), ("recent", 0)]
                print("Restart removed expired history, kept favorites and cleared stale grants")
                break
            panel.set_input_focus(X.RevertToParent, X.CurrentTime)
            d.sync()
            time.sleep(0.3)
            keys = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in ("Control_L", "h")]
            for code in keys:
                xtest.fake_input(d, X.KeyPress, code)
            for code in reversed(keys):
                xtest.fake_input(d, X.KeyRelease, code)
            d.sync()
            wait_for(lambda: len(windows()) == 2)
            print("Ctrl+H opened history OK")
            subprocess.run([sys.argv[1], "--history"], env=env, timeout=5, check=True)
            wait_for(lambda: len(windows()) == 2)
            history = next(w for w in windows() if w.id != panel.id)
            history.configure(stack_mode=X.Above)
            history.set_input_focus(X.RevertToParent, X.CurrentTime)
            d.sync()
            time.sleep(0.7)
            original = geometry(history)
            click(history, 1138, 24)
            click(history, 330, 351)  # 60% length
            click(history, 276, 310)  # 22% thickness
            for x, expected in [
                (368, (1498, 240, 422, 624)),
                (322, (0, 240, 422, 624)),
                (230, (384, 842, 1152, 238)),
                (276, final),
            ]:
                click(history, x, 270)
                wait_for(lambda: geometry(panel) == expected)
                assert geometry(history) == original
                assert d.get_input_focus().focus.id == history.id
            area = d.intern_atom("_NET_WORKAREA")
            d.screen().root.change_property(area, Xatom.CARDINAL, 32, [40, 36, 1800, 960])
            d.sync()
            try:
                for x, expected in [
                    (368, (1444, 226, 396, 571)),
                    (322, (40, 226, 396, 571)),
                    (230, (400, 781, 1080, 215)),
                    (276, (400, 36, 1080, 215)),
                ]:
                    click(history, x, 270)
                    wait_for(lambda: geometry(panel) == expected)
                    assert geometry(history) == original
                    assert d.get_input_focus().focus.id == history.id
                print("All four edges respect the reported work area")
            finally:
                d.screen().root.delete_property(area)
                d.sync()
        finally:
            app.terminate()
            app.wait(timeout=5)
            time.sleep(0.25)
d.close()
print("Live docking on four edges, independent dimensions, history focus and restart OK")
