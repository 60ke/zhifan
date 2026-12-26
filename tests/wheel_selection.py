"""A wheel burst must not move the keyboard cursor past a picked row."""
import sqlite3
import time

from batch import X, click, d, key, run, xtest
from wheel import wheel


def check(path):
    time.sleep(1.7)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    with sqlite3.connect(path) as db:
        db.executescript("""
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500)
        INSERT INTO clips(body,created) SELECT 'row '||i,3000000000-i FROM n;
        """)
    time.sleep(1.6)
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)
    click(history, 30, 61)
    g = history.get_geometry()
    xtest.fake_input(d, X.MotionNotify, x=g.x + 240, y=g.y + 220)
    d.sync()
    time.sleep(0.2)
    wheel(5, 40, 0.02)
    xtest.fake_input(d, X.ButtonPress, 1)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(0.8)
    # Without cursor movement the inclusive range is exactly the clicked row.
    key("Shift_L", "space")
    key("f")
    time.sleep(0.7)
    with sqlite3.connect(path) as db:
        count = db.execute("SELECT count(*) FROM clips WHERE favorite=1").fetchone()[0]
        assert count == 1, f"wheel drift selected {count} rows"
    print("Mid-scroll click keeps Shift+Space on the single picked row")

    key("Home")
    click(history, 30, 61)
    key("space")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body,created) VALUES('arrival',3000000001)")
    time.sleep(1.6)
    key("Shift_L", "space")
    key("f")
    time.sleep(0.8)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT favorite FROM clips WHERE body='row 1'").fetchone() == (1,)
        assert db.execute("SELECT favorite FROM clips WHERE body='arrival'").fetchone() == (0,)
    print("New arrivals do not extend an active range")

    key("Home")
    click(history, 30, 61)
    key("space")
    key("Down")
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE body='row 1'")
        db.execute("UPDATE clips SET favorite=0")
    time.sleep(1.6)
    key("space")
    key("f")
    time.sleep(0.8)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE favorite=1").fetchall() == [("arrival",)]
    print("Missing cursor cannot toggle the neighboring row")


if __name__ == "__main__":
    run(check)
