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
        key("Escape")
        key("Control_L", "comma")
        key("Control_L", "Tab")  # sharing -> appearance
        key("Control_L", "Shift_L", "Tab")
        key("Shift_L", "Tab")  # revoke
        key("Shift_L", "Tab")  # TOML
        key("Shift_L", "Tab")  # JSON
        key("Shift_L", "Tab")  # enable
        key("Return")
        assert db.execute("SELECT value FROM settings WHERE key='mcp'").fetchone() == ("on",)
        key("Shift_L", "Tab")
        key("space")
        key("Return")  # No implicit confirmation
        assert rows() == [(1, 1), (2, 1), (3, 0)]
        key("Tab")
        key("Return")  # cancel
        key("Escape")
        print("Keyboard settings, compact tabs and explicit confirmation OK")
        focus(history)
        click(history, 1138, 24)
        click(history, 668, 662)
        click(history, 445, 464)
        assert rows() == [(1, 0), (2, 0), (3, 0)]
        key("Escape")
        click(history, 1138, 24)
        db.execute("UPDATE clips SET favorite=1 WHERE id=1")
        time.sleep(0.35)
        click(history, 154, 638)
        key("Escape")
        assert len(rows()) == 3
        time.sleep(0.35)
        click(history, 154, 638)
        db.execute("INSERT INTO clips(body) VALUES('new')")
        click(history, 445, 464)
        assert len(rows()) == 4
        key("Escape")
        click(history, 1138, 24)
        time.sleep(0.35)
        click(history, 154, 638)
        click(history, 445, 464)
        assert rows() == [(1, 0)], rows()
        key("Escape")
        history.configure(width=360, height=300)
        d.sync()
        time.sleep(0.5)
        key("Control_L", "comma")
        key("Shift_L", "Tab")
        key("Return")
        assert db.execute("SELECT value FROM settings WHERE key='wheel_step'").fetchone() == ("fast",)
        for _ in range(4):  # new action resets keyboard focus
            key("Shift_L", "Tab")
        key("Return")
        assert db.execute("SELECT value FROM settings WHERE key='length'").fetchone() == ("0.6",)
        key("Control_L", "Tab")
        key("Control_L", "Tab")
        key("Shift_L", "Tab")
        key("Shift_L", "Tab")  # copy version
        key("Shift_L", "Tab")
        key("Return")  # clear unfavorited
        key("Tab")
        key("Return")  # cancel
        key("Control_L", "Tab")
        for _ in range(5):  # revoke, TOML, JSON, enable, disable
            key("Shift_L", "Tab")
        key("Return")
        assert db.execute("SELECT value FROM settings WHERE key='mcp'").fetchone() == ("off",)
        assert rows() == [(1, 0)]
        print("360x300 tab traversal across appearance, storage and MCP OK")
        key("Escape")
        history.configure(width=1024, height=510)
        d.sync()
        time.sleep(0.5)
        db.execute("UPDATE clips SET shared=1 WHERE id=1")
        key("Control_L", "comma")
        key("Shift_L", "Tab")  # last action starts below the fold
        key("Return")
        key("Shift_L", "Tab")
        key("Return")
        assert rows() == [(1, 0)], rows()
        print("Keyboard scroll to offscreen revoke and explicit confirmation OK")
    print("Compact MCP settings, revoke, cancel, stale cleanup and favorites OK")


run(check)
