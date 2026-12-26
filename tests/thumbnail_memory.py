"""Compare Linux app memory with the same twelve PNGs in a private Xvfb."""
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from background import sample
from batch import X, d
from edit import focus


def peak(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1]) / 1024
    raise AssertionError("missing peak RSS")


def loaded(history):
    data = history.get_image(0, 80, 160, 720, X.ZPixmap, 0xffffffff).data
    return sum(r > 170 and g < 70 for r, g in zip(data[2::4], data[1::4])) > 6000


def exercise(binary, tmp):
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    app = subprocess.Popen([binary, "--history"], env=env)
    try:
        time.sleep(2)
        history = next(w for w in d.screen().root.query_tree().children
                       if w.get_geometry().width == 1200)
        focus(history)
        icon = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
        baseline = sample(app.pid)[2]
        before = peak(app.pid)
        with sqlite3.connect(Path(tmp) / "zhifan/history.db") as db:
            for i in range(12):
                row = db.execute("INSERT INTO clips(body) VALUES(?)", (f"row {i}",))
                db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, icon))
        time.sleep(7)
        end = sample(app.pid)[2]
        print(f"{binary} PSS {baseline['Pss']:.1f} -> {end['Pss']:.1f} MiB, "
              f"delta {end['Pss']-baseline['Pss']:.1f} MiB, "
              f"peak RSS increase {peak(app.pid)-before:.1f} MiB")
        assert loaded(history), "thumbnail list did not appear"
    finally:
        app.terminate()
        app.wait(timeout=5)
        time.sleep(.35)


if __name__ == "__main__":
    for executable in sys.argv[1:]:
        with tempfile.TemporaryDirectory() as folder:
            exercise(executable, folder)
    d.close()
