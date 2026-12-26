"""Date shortcuts in both windows. Run on an isolated 1920x1080 Xvfb."""
import sqlite3
import time
from batch import X, d, key, run
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
            UPDATE clips SET created=unixepoch('now','localtime','start of day',
                CASE id WHEN 1 THEN '-2 days' WHEN 2 THEN '-1 day' ELSE '+0 days' END,
                '+12 hours','utc');
            UPDATE clips SET body='today' WHERE id=3;
        """)
    time.sleep(1.5)
    for width in (1920, 1200):
        w = windows[width]
        w.configure(stack_mode=X.Above)
        w.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.35)
        key("Return")
        expect("today")
        key("Control_L", "Shift_L", "d")
        expect("today")
        key("Return")
        expect("two")
        key("Control_L", "d")
        key("Return")
        expect("today")
        key("Control_L", "d")
        key("End")
        key("Return")
        expect("one")
        key("slash")
        key("Control_L", "a")
        key("w")
        key("Escape")
        key("Control_L", "d")
        key("Return")
        time.sleep(0.4)
        expect("one")  # no matches today
        key("Control_L", "Shift_L", "d")
        key("Return")
        expect("two")
        key("Control_L", "Shift_L", "d")
        key("Home")
        key("Return")
        expect("two")  # removing the date keeps the original phrase
        print(f"{width}px: day switches, toggle, retained keyword and empty result OK")


if __name__ == "__main__":
    run(check)
