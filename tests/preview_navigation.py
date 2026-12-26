"""Preview and live refresh on batch.py's private 1920x1080 desktop."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import click, d, key, run
from edit import focus
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history = windows[1200]
    history.configure(width=900, height=306)
    focus(history)
    click(history, 634, 170)  # open second row directly
    key("Escape")
    key("Return")
    expect("two")
    key("space")
    click(history, 175, 24)  # next
    key("Control_L", "Shift_L", "c")
    expect("one")
    click(history, 90, 24)  # previous
    key("Escape")
    key("Return")
    expect("two")
    print("Mouse preview, previous/next and selection handoff OK")
    key("Home")
    key("space")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('new')")
    time.sleep(1.5)
    key("Escape")
    key("Return")
    expect("three")
    print("Preview anchors the newest row across a live insertion")

    key("space")
    key("Alt_L", "Left")
    key("Alt_L", "Left")  # no wrap
    expect("three")
    key("Control_L", "Shift_L", "c")
    expect("new")
    key("Alt_L", "Right")
    key("Escape")
    key("Control_L", "c")
    expect("three")
    key("space")
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE body='three'")
    time.sleep(1.5)
    key("Return")
    key("Control_L", "c")
    expect("three")  # no implicit replacement with another record
    key("Home")
    key("Return")
    expect("new")
    print("Navigation, boundary, return and removed-preview guard OK")

    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO images(id,png) VALUES(2,?)", (png,))
        db.execute("UPDATE clips SET tags='ux' WHERE id IN (1,2)")
    time.sleep(1.6)
    focus(windows[1920])
    key("slash")
    key("u")
    key("x")
    key("Escape")
    time.sleep(0.5)
    key("space")
    key("Alt_L", "Right")
    key("Alt_L", "Right")
    expect("new")
    key("Control_L", "Shift_L", "c")
    expect("one")
    key("Alt_L", "Left")
    key("Alt_L", "Left")
    key("Control_L", "c")
    time.sleep(0.4)
    data = subprocess.check_output(["xclip", "-selection", "clipboard", "-out",
                                    "-t", "image/png"], timeout=3)
    assert data == png
    key("Alt_L", "Right")
    key("Escape")
    key("Return")
    expect("one")
    print("Filtered dock, image and text traversal without accidental copy OK")


if __name__ == "__main__":
    run(check)
