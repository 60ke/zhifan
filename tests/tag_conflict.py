"""Switch between untagged and exact-tag searches on batch.py's isolated Xvfb."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        INSERT INTO clips(body,tags) VALUES('plan tagged','ux'),('plan empty',''),('other','ux');
        """)
    time.sleep(1.4)
    for width in (1920, 1200):
        w = windows[width]
        focus(w)
        key("slash")
        replace("plan")
        key("Escape")
        key("Control_L", "5")
        key("Return")
        expect("plan empty")
        key("Control_L", "g")
        time.sleep(0.35)
        key("u")
        key("x")
        key("Return")
        time.sleep(0.5)
        expect("plan empty")
        key("Return")
        expect("plan tagged")
        print(f"{width}px: tag picker replaces untagged while keeping the phrase")
        y = 181 if width == 1920 else 466
        key("Control_L", "5")
        time.sleep(0.4)
        click(w, width // 2 + 54, y)
        expect("plan tagged")
        key("Return")
        expect("plan empty")
        # A cancelled picker must leave the untagged filter intact.
        key("Control_L", "g")
        time.sleep(0.3)
        key("Escape")
        key("End")
        key("Return")
        expect("plan empty")
        key("Control_L", "g")
        time.sleep(0.3)
        key("u")
        key("x")
        key("Return")
        time.sleep(0.5)
        key("Control_L", "5")
        time.sleep(0.4)
        click(w, width // 2 - 50, y)
        expect("plan empty")
        key("Return")
        expect("plan tagged")
        print(f"{width}px: cancellation and both conflict actions keep the phrase")


if __name__ == "__main__":
    run(check)
