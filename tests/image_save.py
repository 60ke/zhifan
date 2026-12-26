"""Save-as must keep the active draft when the source PNG fails validation."""
import sqlite3
import time
from pathlib import Path

from batch import d, key, run
from edit import focus, replace


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    with sqlite3.connect(path, isolation_level=None) as db:
        for width, field in [(1200, "e"), (1920, "t")]:
            source = db.execute("INSERT INTO clips(body,tags) VALUES('photo','original')").lastrowid
            db.execute("INSERT INTO images VALUES(?,?)", (source, png[:33]))
            time.sleep(1.6)
            focus(windows[width])
            key("Home")
            key(field)
            replace("draft")
            for _ in range(2):
                key("Control_L", "Shift_L", "s")
                time.sleep(0.6)
                assert db.execute("SELECT max(id) FROM clips").fetchone() == (source,)
                db.execute("UPDATE images SET png=zeroblob(8388609) WHERE id=?", (source,))
            db.execute("UPDATE images SET png=? WHERE id=?", (png, source))
            time.sleep(1.5)
            key("Control_L", "Shift_L", "s")
            for _ in range(60):
                if db.execute("SELECT max(id) FROM clips").fetchone() != (source,):
                    break
                time.sleep(0.05)
            rows = db.execute(
                "SELECT body,tags,shared,share_until,png FROM clips JOIN images USING(id) "
                "WHERE id>=? ORDER BY id", (source,)
            ).fetchall()
            assert len(rows) == 2 and rows[0] == ("photo", "original", 0, 0, png)
            expected = ("draft", "original") if field == "e" else ("photo", "draft")
            assert rows[1] == (*expected, 0, 0, png)
            print(f"{width}px: failed copies left no rows, retry retained draft and original PNG")


if __name__ == "__main__":
    run(check)
