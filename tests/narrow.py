"""Narrow history on batch.py's isolated 1920x1080 Xvfb display."""
import sqlite3
import time

from batch import X, click, d, key, run
from reader import expect


def check(path):
    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    history.configure(width=360, height=300, stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    with sqlite3.connect(path) as db:
        db.executescript("""
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<99997)
        INSERT INTO clips(body,tags,created) SELECT 'card '||i,'ux',3000000000-i FROM n;
        """)
    time.sleep(1.8)
    click(history, 238, 58)  # right endpoint of the short track
    key("Return")
    expect("one")
    click(history, 288, 58)  # six-digit counter
    key("2")
    key("Return")
    expect("one")
    key("Return")
    expect("card 2")
    click(history, 304, 93)  # tag library
    time.sleep(0.4)
    for char in ("t", "e", "s", "t", "Return"):
        key(char)
    time.sleep(0.6)
    key("Return")
    expect("three")
    key("End")
    time.sleep(0.5)
    click(history, 24, 93)  # enable multi-select, wrapping the toolbar
    click(history, 26, 225)  # top of last card, previously still the penultimate card
    key("f")
    time.sleep(0.5)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE favorite").fetchall() == [("one",)]
    print("360x300: 100k track, position jump, tag library and wrapped selection OK")


if __name__ == "__main__":
    run(check)
