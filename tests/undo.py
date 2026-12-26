"""Window-level delete and restore tests. Requires batch.py's private Xvfb."""
import sqlite3
import time

from batch import X, click, d, key, run


def check(path):
    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)

    def rows():
        with sqlite3.connect(path) as db:
            return db.execute(
                "SELECT body,tags,favorite,shared,share_until FROM clips ORDER BY id"
            ).fetchall()

    def delete():
        key("Control_L", "a")
        key("Delete")
        time.sleep(0.5)
        key("Return")
        assert len(rows()) == 3
        click(history, 443, 466)
        time.sleep(0.6)
        assert not rows(), rows()

    original = rows()
    expected = [(*row[:3], 0, 0) for row in original]
    delete()
    key("Control_L", "z")
    time.sleep(0.6)
    assert rows() == expected, rows()
    delete()
    click(history, 54, 61)
    time.sleep(0.6)
    assert rows() == expected, rows()
    print("Keyboard and pointer restore from empty history; all permissions reset", flush=True)
    delete()
    time.sleep(61)
    key("Control_L", "z")
    time.sleep(0.6)
    assert not rows()
    print("60 second undo deadline enforced")


if __name__ == "__main__":
    run(check)
