"""Crash and restart only a private test instance on a dedicated Xvfb desktop."""

import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from contextlib import contextmanager

from batch import X, click, d, key


@contextmanager
def launch(tmp):
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    app = subprocess.Popen([sys.argv[1], "--history"], env=env)
    try:
        time.sleep(1.8)
        assert app.poll() is None
        history = next(w for w in d.screen().root.query_tree().children
                       if w.get_geometry().width == 1200)
        history.configure(stack_mode=X.Above)
        history.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.35)
        yield history
        assert app.poll() is None
    finally:
        app.kill()
        app.wait(timeout=5)


def run(tmp):
    path = Path(tmp) / "zhifan" / "history.db"
    path.parent.mkdir()
    with sqlite3.connect(path) as db:
        db.executescript("""
        CREATE TABLE clips(id INTEGER PRIMARY KEY AUTOINCREMENT,body TEXT,tags TEXT DEFAULT '',favorite INTEGER DEFAULT 0,shared INTEGER DEFAULT 0,created INTEGER DEFAULT (unixepoch()));
        INSERT INTO clips(body,shared) VALUES('original',1);
        """)

    def drafts():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT history, body FROM drafts").fetchall()

    with launch(tmp) as history:
        key("e")
        key("Control_L", "a")
        key("a")
        time.sleep(0.6)
        assert drafts() == []
        click(history, 265, 20)
        assert drafts() == []
        click(history, 85, 20)
        assert drafts() == [(1, "a")], drafts()
        key("b")
        key("c")
        time.sleep(0.8)
        assert drafts() == [(1, "abc")], drafts()

    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,shared FROM clips").fetchall() == [("original", 1)]
        db.execute("UPDATE clips SET body='concurrent'")

    with launch(tmp) as history:
        key("r")
        key("Control_L", "s")
        assert drafts() == [(1, "abc")]
        key("Control_L", "Shift_L", "s")
        assert drafts() == []
        with sqlite3.connect(path) as db:
            assert db.execute("SELECT body FROM clips ORDER BY id").fetchall() == [
                ("concurrent",), ("abc",)]
        key("e")
        key("x")
        click(history, 265, 20)
        click(history, 85, 20)
        assert len(drafts()) == 1
        key("y")
        click(history, 265, 20)
        key("z")
        time.sleep(0.7)
        assert drafts() == []
        click(history, 265, 20)
        click(history, 85, 20)
        assert len(drafts()) == 1
        key("Escape")
        click(history, 165, 20)
        assert drafts() == []
    print("Opt-in draft, delayed save, forced exit, recovery, conflict and cleanup OK")


with tempfile.TemporaryDirectory() as tmp:
    run(tmp)
