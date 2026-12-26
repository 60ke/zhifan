"""Protect an opt-in dock draft while a history editor awaits deletion."""
import sqlite3
import time

from batch import X, click, d, key, run


def focus(window):
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history, dock = windows[1200], windows[1920]
    focus(history)
    key("e")
    click(history, 225, 22)
    focus(dock)
    key("e")
    key("Control_L", "a")
    key("x")
    click(dock, 265, 20)
    click(dock, 85, 20)
    with sqlite3.connect(path, isolation_level=None) as db:
        def drafts():
            return db.execute("SELECT clip,body FROM drafts").fetchall()

        assert drafts() == [(3, "x")], drafts()
        focus(history)
        click(history, 1138, 22)
        assert drafts() == [(3, "x")]
        assert db.execute("SELECT body FROM clips WHERE id=3").fetchone() == ("three",)
        # Reopen the confirmation, explicitly approving deletion of the new draft.
        click(history, 225, 22)
        click(history, 1138, 22)
        assert drafts() == []
        assert db.execute("SELECT id FROM clips ORDER BY id").fetchall() == [(1,), (2,)]
    print("Concurrent dock draft survives stale confirmation, fresh review deletes it OK")


run(check)
