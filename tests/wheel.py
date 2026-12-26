"""Exercise real wheel detents and viewport shortcuts on an isolated Xvfb."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import X, d, key, run, xtest
from fast_search import burst
from reader import expect


def wheel(button, count, delay=0.8):
    for _ in range(count):
        xtest.fake_input(d, X.ButtonPress, button)
        xtest.fake_input(d, X.ButtonRelease, button)
    d.sync()
    time.sleep(delay)


def copy(*keys):
    key(*keys)
    return clipboard()


def clipboard():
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

    def stop_on_copy():
        key("Home")
        key("Control_L", "j")
        key("5")
        wheel(5, 15)
        key("Escape")
        assert copy("Return") == "card 1", "wheel moved the list behind numeric seek"
        wheel(5, 30, 0.025)
        key("Control_L", "c")
        time.sleep(0.7)
        chosen = clipboard()
        settled = copy("Return")
        assert settled == chosen, (chosen, settled)
        wheel(5, 30, 0.025)
        key("Return")
        time.sleep(0.7)
        chosen = clipboard()
        settled = copy("Control_L", "c")
        assert settled == chosen, (chosen, settled)
        wheel(4, 10, 0.025)
        key("Alt_L", "2")
        time.sleep(0.7)
        chosen = clipboard()
        settled = copy("Alt_L", "2")
        assert settled == chosen, (chosen, settled)
        print("Wheel motion stops on copy and Alt numbering stays stable")
        key("Home")
        time.sleep(0.45)
        wheel(5, 30)
        destination = int(copy("Return").split()[1])
        key("Home")
        time.sleep(0.45)
        wheel(5, 30, 0.01)
        burst("slash")
        time.sleep(0.75)
        stopped = int(copy("Return").split()[1])
        assert stopped < destination, (stopped, destination)
        assert copy("Control_L", "c") == f"card {stopped}"
        print("Search focus stops pending wheel motion and holds the selected record")

    stop_on_copy()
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
    stop_on_copy()

    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO images(id,png) VALUES(4,?)", (png,))
    time.sleep(1.6)
    for window in (history, dock):
        window.configure(stack_mode=X.Above)
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        g = window.get_geometry()
        xtest.fake_input(d, X.MotionNotify, x=g.x + 400, y=g.y + 160)
        d.sync()
        time.sleep(0.4)
        key("Home")
        key("Down")
        assert copy("Control_L", "c") == "card 2"
        key("Home")
        # A detent at the leading edge cannot scroll the list.
        burst("Return")
        wheel(4, 1, 1)
        assert subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-out", "-t", "image/png"], timeout=3
        ) == png
        key("Down")
        assert copy("Control_L", "c") == "card 2"
        key("Home")
        burst("Return")
        wheel(5, 15, 1)
        expect("card 2")
        assert copy("Control_L", "c") != "card 2"
        print(f"{g.width}px: wheel cancels pending image copy")


if __name__ == "__main__":
    run(check)
