"""An open tag menu belongs to the original record, not a row number."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}

    def change(sql):
        with sqlite3.connect(path) as db:
            db.executescript(sql)
        time.sleep(1.5)

    for width in (1920, 1200):
        focus(windows[width])
        change("""
        DELETE FROM clips WHERE id>=3;
        INSERT INTO clips(id,body,tags) VALUES(3,'original','blue');
        """)
        key("End")
        key("Control_L", "c")
        expect("one")
        key("Home")
        key("g")
        change("""
        DELETE FROM clips WHERE id=3;
        INSERT INTO clips(id,body,tags) VALUES(3,'replacement','blue');
        """)
        key("t")
        key("x")
        key("Control_L", "s")
        time.sleep(0.55)
        with sqlite3.connect(path) as db:
            tags = db.execute("SELECT tags FROM clips WHERE id=3").fetchone()
            assert tags == ("blue",), tags
        key("Return")
        expect("one")
        print(f"{width}px: reused ID cannot receive a stale tag edit or copy")

        key("Home")
        key("g")
        change("INSERT INTO clips(body,tags) VALUES('new head','fresh');")
        key("Return")
        time.sleep(0.45)
        expect("one")
        key("Control_L", "c")
        expect("replacement")
        key("Escape")
        time.sleep(0.45)
        key("Control_L", "c")
        expect("replacement")
        print(f"{width}px: new head preserves original menu target and return location")

        key("g")
        change("UPDATE clips SET tags='green' WHERE id=3;")
        key("Return")
        time.sleep(0.4)
        key("Home")
        key("Control_L", "c")
        expect("new head")
        print(f"{width}px: changed labels cannot open stale search")


if __name__ == "__main__":
    run(check)
