"""Saved result positions must not transfer to a reused local record number."""
import sqlite3
import time

from batch import d, key, run
from edit import focus, replace
from fast_search import burst, expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    for width in (1920, 1200):
        focus(windows[width])
        key("slash")
        replace("test")
        key("Escape")
        time.sleep(0.5)
        key("Home")
        key("l")
        time.sleep(0.5)
        key("End")
        key("Control_L", "c")
        expect(b"one")
        body = f"replacement {width}"
        with sqlite3.connect(path) as db:
            db.execute("DELETE FROM clips WHERE id=3")
            db.execute("INSERT INTO clips(id,body,tags) VALUES(3,?,'test')", (body,))
        time.sleep(1.6)
        burst("Escape", "Return")
        expect(b"one")
        key("Control_L", "c")
        expect(b"one")
        key("Home")
        key("Control_L", "c")
        expect(body.encode())
        print(f"{width}px: return rejects reused ID, explicit selection works")


if __name__ == "__main__":
    run(check)
