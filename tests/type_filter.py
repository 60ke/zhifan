"""Dock type chooser and list shortcuts on batch.py's private Xvfb."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    png = (Path(__file__).resolve().parents[1] / "design/runtime-preview-navigation.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('photo')")
        db.execute("INSERT INTO images(id,png) VALUES(4,?)", (png,))
    time.sleep(1.6)
    dock = windows[1920]
    focus(dock)
    click(dock, 820, 24)
    click(dock, 913, 64)  # Text
    key("Control_L", "c")
    expect("three")
    click(dock, 825, 24)
    key("Right")
    key("Escape")
    key("End")
    key("Control_L", "c")
    expect("one")
    click(dock, 825, 24)
    click(dock, 110, 160)  # Outside must not activate a card
    expect("one")
    print("Select text with mouse, Esc and outside cancel OK")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO settings VALUES('edge','右侧')")
        db.execute("INSERT INTO settings VALUES('ratio','0.22')")
    time.sleep(1.6)
    assert dock.get_geometry().width == 422
    click(dock, 38, 24)
    key("Right")
    key("Right")
    key("Return")
    expect("one")
    key("Control_L", "c")
    expect("three")
    click(dock, 38, 24)
    key("4")
    key("Control_L", "c")
    expect("two")
    print("Side dock: change filter with arrows or numbers without implicit copy")

    for width in (1920, 1200):
        focus(windows[width])
        key("Control_L", "2")
        key("Control_L", "c")
        time.sleep(0.45)
        assert subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-out", "-t", "image/png"], timeout=3
        ) == png
        key("Control_L", "4")
        key("Control_L", "c")
        expect("two")
        key("Control_L", "3")
        key("Control_L", "c")
        expect("three")
        key("slash")
        replace("tw")
        key("Escape")
        time.sleep(0.4)
        key("Control_L", "2")
        key("Return")
        time.sleep(0.4)
        expect("three")
        key("Control_L", "0")
        key("Return")
        expect("two")
        print(f"{width}px: images, shared, tagged, empty results and clear type keep the query")


if __name__ == "__main__":
    run(check)
