"""Detect unnecessary search connections on a private Linux Xvfb desktop."""
import ctypes
import os
import select
import sqlite3
import subprocess
import time

from batch import click, d, run
from edit import focus


def check(path):
    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO settings VALUES('repeat','keep')")
    click(history, 1080, 24)
    time.sleep(1.8)

    # Each list search opens a new read-only connection. Keep the observer
    # outside SQLite so it cannot create any opens of its own.
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.inotify_init1(os.O_CLOEXEC | os.O_NONBLOCK)
    assert fd >= 0, ctypes.get_errno()
    try:
        assert libc.inotify_add_watch(fd, os.fsencode(path), 0x20) >= 0  # IN_OPEN

        def copy_and_check(text):
            subprocess.run(["xclip", "-selection", "clipboard", "-in"],
                           input=text, check=True, timeout=3,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(0.65)
            if select.select([fd], [], [], 0)[0]:
                os.read(fd, 65536)
                return True
            return False

        # Establish recording before measuring and verify that fresh clips
        # still trigger searches on either side of the duplicate sequence.
        assert copy_and_check(b"first fresh")
        opened = [copy_and_check(text) for text in (b"one", b"two", b"one", b"three")]
        assert copy_and_check(b"last fresh")
    finally:
        os.close(fd)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips ORDER BY id").fetchall() == [
            ("one",), ("two",), ("three",), ("first fresh",), ("last fresh",)]
    print(f"History reopened on {sum(opened)}/4 keep hits and 2/2 new captures")
    assert not any(opened), opened


run(check)
