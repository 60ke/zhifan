"""Exercise both settings layouts and destructive confirmations in private Xvfb."""
import sqlite3
import time

from batch import X, click, d, key, run


def check(path):
    def focus(window):
        window.configure(stack_mode=X.Above)
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.35)

    def rows():
        return db.execute("SELECT id,shared FROM clips ORDER BY id").fetchall()

    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history, panel = windows[1200], windows[1920]
    with sqlite3.connect(path, isolation_level=None) as db:
        focus(panel)
        click(panel, 1858, 24)
        click(panel, 656, 24)
        click(panel, 552, 60)
        assert db.execute("SELECT value FROM settings WHERE key='mcp'").fetchone() == ("off",)
        assert rows() == [(1, 1), (2, 1), (3, 0)]
        focus(history)
        click(history, 1138, 24)
        click(history, 668, 557)
        click(history, 445, 464)
        assert rows() == [(1, 0), (2, 0), (3, 0)]
        key("Escape")
        click(history, 1138, 24)
        db.execute("UPDATE clips SET favorite=1 WHERE id=1")
        click(history, 154, 629)
        key("Escape")
        assert len(rows()) == 3
        click(history, 154, 629)
        db.execute("INSERT INTO clips(body) VALUES('new')")
        click(history, 445, 464)
        assert len(rows()) == 4
        key("Escape")
        click(history, 1138, 24)
        click(history, 154, 629)
        click(history, 445, 464)
        assert rows() == [(1, 0)], rows()
    print("Compact MCP settings, revoke, cancel, stale cleanup and favorites OK")


run(check)
