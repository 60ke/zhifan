"""An MCP confirmation belongs to the reviewed record, even for identical text."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus


def check(path):
    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)

    def access():
        with sqlite3.connect(path) as db:
            return db.execute(
                "SELECT shared, max(0,share_until-unixepoch()) FROM clips WHERE id=3"
            ).fetchone()

    click(history, 1134, 109)
    with sqlite3.connect(path) as db:
        db.executescript("""
            DELETE FROM clips WHERE id=3;
            INSERT INTO clips(id,body,tags) VALUES(3,'three','test');
        """)
    time.sleep(1.5)
    click(history, 110, 829)
    assert access() == (0, 0), access()
    key("Escape")
    key("Home")
    click(history, 1134, 109)
    click(history, 110, 829)
    shared, seconds = access()
    assert shared == 0 and 895 <= seconds <= 900, access()
    click(history, 1134, 109)
    assert access() == (0, 0), access()
    print("Stale MCP confirmation rejected; fresh timed grant and revocation OK")


if __name__ == "__main__":
    run(check)
