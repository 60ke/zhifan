"""Check settings against the running executable on a private Xvfb desktop."""
import os
import sqlite3
import subprocess
import sys
import tempfile
import time

from batch import X, click, d, key, run
from edit import focus
from fast_search import expect


def check(path):
    def status_color():
        # The light theme uses blue for success, grey for idle and red for errors.
        pixels = history.get_image(110, 757, 332, 21, X.ZPixmap, 0xffffffff).data
        if sum(b > r + 100 for b, r in zip(pixels[::4], pixels[2::4])) > 120:
            return "blue"
        if sum(r > b + 80 for b, r in zip(pixels[::4], pixels[2::4])) > 80:
            return "red"
        return "grey"

    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)
    click(history, 1138, 24)
    version = subprocess.check_output([sys.argv[1], "--build-info"], timeout=5).strip()
    click(history, 152, 797)
    expect(version)
    assert status_color() == "grey"
    # Start with a missing temporary directory and retry once it exists.
    click(history, 240, 797)
    expect(version)
    assert status_color() == "red"
    os.mkdir(os.environ["TMPDIR"])
    click(history, 240, 797)
    expect(version)
    assert status_color() == "blue", "Self-test did not pass"
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,shared FROM clips ORDER BY id").fetchall() == [
            ("one", 1), ("two", 1), ("three", 0)]
    assert not any(name.startswith("zhifan-check-") for name in os.listdir(os.environ["TMPDIR"]))
    print("Running build matches CLI, self-test passed and preserved history and clipboard")

    history.configure(width=360, height=300)
    d.sync()
    time.sleep(0.5)
    key("Control_L", "Tab")
    key("Control_L", "Tab")
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"marker", check=True)
    key("Shift_L", "Tab")
    key("Return")
    expect(b"marker")
    key("Shift_L", "Tab")
    key("Shift_L", "Tab")
    key("Return")
    expect(version)
    print("360px keyboard self-test and version copy OK")


with tempfile.TemporaryDirectory() as tmp:
    os.environ["TMPDIR"] = os.path.join(tmp, "self-test")
    run(check)
