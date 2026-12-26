"""Exercise real wheel detents and viewport shortcuts on an isolated Xvfb."""
import sqlite3
import subprocess
import time

from batch import X, d, key, run, xtest


def wheel(button, count, delay=0.8):
    for _ in range(count):
        xtest.fake_input(d, X.ButtonPress, button)
        xtest.fake_input(d, X.ButtonRelease, button)
    d.sync()
    time.sleep(delay)


def copy(*keys):
    key(*keys)
    return subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-out"], timeout=3
    ).decode()


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<99997)
        INSERT INTO clips(body,created) SELECT 'card '||i,3000000000-i FROM n;
        """)
    time.sleep(1.8)
    dock = windows[1920]
    dock.configure(stack_mode=X.Above)
    dock.set_input_focus(X.RevertToParent, X.CurrentTime)
    g = dock.get_geometry()
    xtest.fake_input(d, X.MotionNotify, x=g.x + 800, y=g.y + 165)
    d.sync()
    time.sleep(0.4)
    key("Home")
    assert (g.width, g.height) == (1920, 313)
    assert copy("Return") == "card 1"
    # At 3 lines per detent this leaves just 14 px of the first card.
    wheel(5, 2)
    assert copy("Return") == "card 2"
    assert copy("Alt_L", "1") == "card 2"
    assert copy("Alt_L", "2") == "card 3"
    assert copy("Alt_L", "7") == "card 8"
    assert copy("Alt_L", "1") == "card 2"
    # The last partial card has less than half visible here.
    wheel(4, 1)
    assert copy("Alt_L", "8") == "card 2"
    assert copy("Alt_L", "1") == "card 1"
    print("100k dock: edge slivers excluded from selection and Alt numbering")
    wheel(5, 19)
    assert copy("Return") == "card 10"
    assert copy("Alt_L", "1") == "card 10"
    wheel(4, 20)
    assert copy("Alt_L", "1") == "card 1"
    assert copy("Return") == "card 7"
    # Keyboard commands must stop any pending animation.
    wheel(5, 30, 0.025)
    key("Home")
    time.sleep(0.8)
    assert copy("Return") == "card 1"
    assert copy("Alt_L", "1") == "card 1"
    key("End")
    time.sleep(0.45)
    assert copy("Return") == "one"
    assert copy("Alt_L", "7") == "one"
    wheel(5, 12)
    assert copy("Return") == "one"
    wheel(4, 2)
    assert copy("Alt_L", "7") == "two"
    assert copy("Return") == "two"
    print("100k dock: wheel bursts, reversal, keyboard takeover and end clamp OK")

    history = windows[1200]
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    g = history.get_geometry()
    xtest.fake_input(d, X.MotionNotify, x=g.x + 400, y=g.y + 300)
    d.sync()
    time.sleep(0.5)
    key("Home")
    wheel(5, 5)
    assert copy("Return") == "card 12"
    assert copy("Alt_L", "1") == "card 12"
    print("History: partial leading row and Alt numbering OK")


if __name__ == "__main__":
    run(check)
