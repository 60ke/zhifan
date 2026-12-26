"""Reviewed tag changes on the private desktop from batch.py."""
import sqlite3
import time

from batch import X, click, d, key, run
from reader import expect


def check(path):
    def rows():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT tags,shared FROM clips ORDER BY id").fetchall()

    time.sleep(1.8)
    window = next(w for w in d.screen().root.query_tree().children
                  if w.get_geometry().width == 1200)
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET tags='ux' WHERE id=1")
        db.execute("UPDATE clips SET tags='test ux' WHERE id=2")
        db.execute("UPDATE clips SET shared=1")
    time.sleep(1.4)
    # Start from an active filter, which must follow the rename.
    key("Control_L", "g")
    time.sleep(0.4)
    for k in ("u", "x", "Return"):
        key(k)
    time.sleep(0.65)
    key("Return")
    expect("two")
    before = rows()
    key("Control_L", "g")
    time.sleep(0.55)
    click(window, 536, 409)
    for k in ("t", "e", "s", "t", "Return"):
        key(k)
    time.sleep(0.5)
    key("Return")
    assert rows() == before
    key("Escape")
    key("Return")
    time.sleep(0.5)
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body,tags) VALUES('four','ux')")
    click(window, 300, 481)
    time.sleep(0.65)
    assert rows() == before + [("ux", 0)]
    expect("two")
    key("Return")
    time.sleep(0.6)
    click(window, 300, 481)
    time.sleep(1.2)
    assert rows() == [("test", 0), ("test", 0), ("test", 1), ("test", 0)], rows()
    expect("two")
    key("Home")
    key("Return")
    expect("four")
    print("Reviewed merge, stale membership retry, active filter and exact grants OK")

    key("Control_L", "g")
    time.sleep(0.6)
    key("F2")
    for k in ("n", "e", "w", "Return"):
        key(k)
    time.sleep(0.6)
    click(window, 300, 481)
    time.sleep(0.8)
    assert rows() == [("new", 0)] * 4, rows()
    key("End")
    key("Return")
    expect("one")
    print("F2 rename and active filter OK")


if __name__ == "__main__":
    run(check)
