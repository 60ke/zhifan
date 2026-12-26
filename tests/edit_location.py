"""Post-edit selection on batch.py's private Xvfb, using only synthetic data."""
import sqlite3
import time

from batch import X, click, d, key, run, xtest
from wheel import wheel
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history = windows[1200]
    history.configure(width=900, height=306)
    focus(history)
    click(history, 691, 170)  # edit second row without selecting it first
    replace("revised")
    key("Control_L", "s")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=2").fetchone() == ("revised",)
    key("Return")
    expect("revised")
    key("e")
    replace("copy")
    key("Control_L", "Shift_L", "s")
    key("Return")
    expect("copy")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=2").fetchone() == ("revised",)
        db.execute("UPDATE clips SET tags='other' WHERE body='copy'")
    print("Clicked edit and save-as select the written row")

    for width in (1200, 1920):
        focus(windows[width])
        key("slash")
        replace("test")
        key("Escape")
        time.sleep(0.5)
        key("Home")
        key("t")
        replace("other")
        key("Control_L", "s")
        time.sleep(0.45)
        # Scrolling over the remaining matches must not implicitly select one.
        g = windows[width].get_geometry()
        xtest.fake_input(d, X.MotionNotify, x=g.x + 145, y=g.y + 135)
        d.sync()
        time.sleep(0.15)
        wheel(4, 1, 0.3)
        key("Return")
        key("Control_L", "c")
        expect("copy" if width == 1200 else "revised")
        key("l")
        time.sleep(0.45)
        key("Return")
        expect("three" if width == 1200 else "revised")
        key("Escape")
        time.sleep(0.45)
        key("Home")
        key("Return")
        expect("revised" if width == 1200 else "one")
        print(f"{windows[width].get_geometry().width}: filtered-out save, locate and return OK")

    # Remove the last match, leaving no card to click for location.
    key("e")
    replace("last")
    key("Control_L", "s")
    time.sleep(0.5)
    key("t")
    replace("other")
    key("Control_L", "s")
    time.sleep(0.5)
    key("Return")
    expect("one")
    key("l")
    time.sleep(0.45)
    key("Return")
    expect("last")
    print("Saved item remains reachable from an empty filter")
    key("Escape")
    time.sleep(0.5)
    key("Control_L", "Shift_L", "v")
    time.sleep(0.5)
    key("l")
    time.sleep(0.45)
    key("f")
    time.sleep(0.45)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,tags,favorite FROM clips ORDER BY id DESC LIMIT 1").fetchone() == ("last", "", 1)
    print("Manual save locates the newly written duplicate by ID")


if __name__ == "__main__":
    run(check)
