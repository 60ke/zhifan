"""Opt-in automatic deduplication on a private 1920x1080 Xvfb desktop."""
import sqlite3
import subprocess
import time

from batch import X, click, d, key, run, wait_for, wait_selected
from x11_capture import png


def check(path):
    def policy():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT value FROM settings WHERE key='repeat'").fetchone()

    def sequence():
        with sqlite3.connect(path) as db:
            return [r[0] for r in db.execute(
                "SELECT id FROM clips ORDER BY created DESC,ordinal DESC,id DESC"
            )]

    def send(data, expected, mime="UTF8_STRING"):
        subprocess.run(["xclip", "-selection", "clipboard", "-in", "-t", mime],
                       input=data, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        wait_for(sequence, expected)

    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.4)
    click(history, 1138, 24)
    wait_selected(history, 725, 227)
    # Hold the writer beyond the click helper's delay, then wait for the commit.
    with sqlite3.connect(path) as lock:
        lock.execute("BEGIN IMMEDIATE")
        click(history, 820, 227)
        assert policy() is None
    wait_for(policy, ("recent",))
    wait_selected(history, 798, 227)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET favorite=1 WHERE id=1")
    key("Escape")
    click(history, 1080, 24)
    time.sleep(0.6)
    send(b"one", [1, 3, 2])
    send(b"two", [2, 1, 3])
    send(b"one", [1, 2, 3])
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT favorite,tags,shared FROM clips WHERE id=1").fetchone() == (1, "test", 1)
    image = png(512, 28)
    send(image, [4, 1, 2, 3], "image/png")
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET body='caption', tags='image' WHERE id=4")
    send(b"caption", [5, 4, 1, 2, 3])
    send(image, [4, 5, 1, 2, 3], "image/png")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,tags,png FROM clips JOIN images USING(id)").fetchall() == [
            ("caption", "image", image)]
    key("Control_L", "Shift_L", "v")
    wait_for(sequence, [6, 4, 5, 1, 2, 3])
    print("Settings, text and PNG promotion, metadata, explicit new copy OK")
    key("Control_L", "comma")
    wait_selected(history, 798, 227)
    click(history, 898, 227)
    wait_for(policy, ("keep",))
    wait_selected(history, 869, 227)
    key("Escape")
    with sqlite3.connect(path) as db:
        query = "SELECT id,created,ordinal,shared FROM clips WHERE id<=6 ORDER BY id"
        before = db.execute(query).fetchall()
    send(b"one", [6, 4, 5, 1, 2, 3])
    time.sleep(0.4)
    send(image, [6, 4, 5, 1, 2, 3], "image/png")
    time.sleep(0.4)
    send(b"fresh", [7, 6, 4, 5, 1, 2, 3])
    with sqlite3.connect(path) as db:
        assert db.execute(query).fetchall() == before
    print("Keep policy preserves existing text and PNG timestamps, order and grants")


run(check)
