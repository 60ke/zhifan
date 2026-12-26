"""Time visible thumbnails on a private 1920x1080 Xvfb. No PIL dependency."""
import sqlite3
import time
from pathlib import Path

from batch import X, d, key, run
from edit import focus


def check(path):
    time.sleep(1.8)
    dock = next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == 1920)
    focus(dock)
    icon = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)", [(f"row {i}",) for i in range(40)])
        for i in range(3):
            row = db.execute("INSERT INTO clips(body) VALUES(?)", (f"sample {i}",))
            db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, icon))
    wait_for_images(dock)
    key("End")
    time.sleep(.3)
    assert not any(red(dock, i) for i in range(3))
    for _ in range(60):
        key("Home")
        key("End")
    key("Home")
    wait_for_images(dock)


def red(dock, card):
    # Count saturated red pixels inside each card, away from controls.
    data = dock.get_image(80 + 276 * card, 102, 120, 120, X.ZPixmap, 0xffffffff).data
    return sum(r > 170 and g < 70 for r, g in zip(data[2::4], data[1::4])) > 3000


def wait_for_images(dock):
    start = time.monotonic()
    pending = set(range(3))
    while pending and time.monotonic() - start < 40:
        for card in list(pending):
            if red(dock, card):
                pending.remove(card)
                print(f"card {card+1} after {time.monotonic()-start:.2f}s", flush=True)
        time.sleep(.08)
    assert not pending, pending


if __name__ == "__main__":
    run(check)
