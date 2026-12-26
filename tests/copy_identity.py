"""Selected and previewed records cannot transfer to reused local IDs."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    for width in (1920, 1200):
        focus(windows[width])
        for preview in (False, True):
            key("End")
            key("Control_L", "c")
            expect("one")
            key("Home")
            if preview:
                key("space")
            value = f"replacement {width} {preview}"
            with sqlite3.connect(path) as db:
                db.execute("DELETE FROM clips WHERE id=3")
                db.execute("INSERT INTO clips(id,body) VALUES(3,?)", (value,))
            time.sleep(1.5)
            key("Control_L", "c")
            expect("one")
            key("End")
            key("Home")
            key("Control_L", "c")
            expect(value)
            print(f"{width}px preview={preview}: replacement requires explicit selection")


if __name__ == "__main__":
    run(check)
