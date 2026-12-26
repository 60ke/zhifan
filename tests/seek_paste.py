"""Paste ordinals and IDs without copying or navigating on invalid input."""
import sqlite3
import subprocess
import time

from batch import d, key, run
from edit import focus
from fast_search import expect


def paste(text):
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=text, check=True)
    key("Control_L", "v")
    key("Return")
    expect(text)


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(id,body) VALUES(1234567890123456789,'long id')")
    time.sleep(1.4)
    windows[1200].configure(width=360, height=320)
    d.sync()
    for width in (1920, 1200):
        focus(windows[width])
        key("Control_L", "j")
        key("1")
        paste(b"  3\n")
        key("Control_L", "c")
        expect(b"two")

        key("Control_L", "j")
        key("i")
        key("1")
        paste(b"2\n3")
        # A failed paste must leave the field open and discard the stale 1.
        paste(b"1234567890123456789")
        key("Control_L", "c")
        expect(b"long id")

        key("Control_L", "j")
        paste(b"999")
        key("Delete")
        key("4")
        key("Return")
        key("Control_L", "c")
        expect(b"one")
        print(f"{windows[width].get_geometry().width}px: pasted ordinal, invalid input, long ID and retry OK")


run(check)
