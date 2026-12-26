"""Merged clipboard previews on the isolated Xvfb used by batch.py."""
import sqlite3
import time

from batch import X, click, d, key, run
from reader import expect


def check(path):
    time.sleep(1.8)
    window = next(w for w in d.screen().root.query_tree().children
                  if w.get_geometry().width == 1200)
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)
    key("Return")
    expect("three")
    key("Control_L", "a")
    key("Control_L", "c")
    key("r")
    key("2")
    time.sleep(0.6)
    expect("three")
    key("Escape")
    expect("three")
    # Escape should preserve selection. Reverse and choose a different separator
    # as soon as the preview is requested.
    key("Control_L", "c")
    key("r")
    key("4")
    time.sleep(0.65)
    key("Return")
    expect("one, two, three")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT id,shared FROM clips ORDER BY id").fetchall() == [(1, 1), (2, 1), (3, 0)]
        # Updating the body must revoke only the edited row.
        db.execute("UPDATE clips SET body='知返 📝' WHERE id=2")
    time.sleep(1.4)
    key("Control_L", "a")
    key("Control_L", "c")
    time.sleep(0.65)
    click(window, 113, 61)
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('not selected')")
        db.execute("UPDATE clips SET body='changed elsewhere' WHERE id=2")
    time.sleep(1.5)
    click(window, 1140, 24)
    expect("three\n\n知返 📝\n\none")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT id,shared FROM clips ORDER BY id").fetchall() == [
            (1, 1), (2, 0), (3, 0), (4, 0)
        ]
        db.execute("INSERT INTO images VALUES(4,?)", (b"invalid PNG",))
    time.sleep(1.5)
    key("Control_L", "a")
    key("Control_L", "c")
    time.sleep(0.65)
    expect("three\n\n知返 📝\n\none")
    key("Home")
    key("space")
    key("Control_L", "c")
    key("5")
    time.sleep(0.65)
    key("Return")
    expect("three\tchanged elsewhere\tone")
    print("Merged preview, cancel, reverse, exact snapshot, mixed images and tab separator OK")


if __name__ == "__main__":
    run(check)
