"""A replacement with the same local ID must never inherit a selection."""
import sqlite3
import time

from batch import d, key, run
from edit import focus


def check(path):
    time.sleep(1.8)
    focus(next(w for w in d.screen().root.query_tree().children
               if w.get_geometry().width == 1200))
    key("Control_L", "a")
    with sqlite3.connect(path) as db:
        db.executescript("""
            DELETE FROM clips WHERE id=3;
            INSERT INTO clips(id,body,tags) VALUES(3,'three','test');
        """)
    time.sleep(1.5)
    key("f")
    time.sleep(0.6)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT sum(favorite) FROM clips").fetchone() == (0,)
    key("Control_L", "a")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('new head')")
    time.sleep(1.5)
    key("f")
    time.sleep(0.6)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT favorite FROM clips ORDER BY id").fetchall() == [
            (1,), (1,), (1,), (0,)
        ]
    print("Replacement clears stale selection, new head preserves explicit selection")


if __name__ == "__main__":
    run(check)
