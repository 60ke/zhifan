"""Single deletion on batch.py's private Xvfb, never the desktop history."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history, dock = windows[1200], windows[1920]
    dock.configure(width=840, height=255, x=0, y=0)
    with sqlite3.connect(path, isolation_level=None) as db:
        def record():
            return db.execute(
                "SELECT body,tags,favorite,shared,share_until FROM clips WHERE id=2"
            ).fetchone()

        db.execute("UPDATE clips SET favorite=1 WHERE id=2")
        time.sleep(1.4)
        for window in (history, dock):
            db.execute("UPDATE clips SET shared=1 WHERE id=2")
            focus(window)
            key("Home")
            key("Return")
            expect("three")
            key("Down")
            key("Delete")
            key("Return")
            assert record() == ("two", "test", 1, 1, 0)
            click(window, 126, 22)
            time.sleep(0.6)
            assert record() is None
            key("Return")
            expect("three")
            if window == dock:
                click(window, 290, 61)
            else:
                key("Control_L", "z")
            time.sleep(0.6)
            assert record() == ("two", "test", 1, 0, 0)
            key("Return")
            expect("two")
        print("Single review, dock click and history Ctrl+Z restore identity without sharing")

        focus(history)
        key("Home")
        key("Down")
        key("e")
        click(history, 225, 22)
        db.execute("UPDATE clips SET body='changed' WHERE id=2")
        click(history, 125, 22)
        time.sleep(0.5)
        assert record()[0] == "changed"
        key("Escape")
        key("Home")
        key("Down")
        key("e")
        replace("draft")
        click(history, 225, 22)
        click(history, 125, 22)  # no reversible action for unsaved edits
        assert record()[0] == "changed"
        key("Control_L", "s")
        assert record()[0] == "draft"
        print("Concurrent edit and dirty editor both block reversible deletion")


if __name__ == "__main__":
    run(check)
