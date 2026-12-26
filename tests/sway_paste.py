"""Explicitly isolated Sway test with real GTK entries and virtual keyboard input."""

import json
import os
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path

if not os.getenv("WAYLAND_DISPLAY") or os.getenv("ZHIFAN_TEST_WAYLAND") != os.getenv(
    "WAYLAND_DISPLAY"
):
    sys.exit("Set ZHIFAN_TEST_WAYLAND to an isolated headless Sway display")


def focused():
    def visit(node):
        if node.get("focused"):
            return node.get("pid")
        for child in node["nodes"] + node["floating_nodes"]:
            pid = visit(child)
            if pid:
                return pid

    return visit(
        json.loads(subprocess.check_output(["swaymsg", "-t", "get_tree", "-r"]))
    )


def wait_for(check, name):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(0.01)
    raise AssertionError(f"{name} failed, focused pid {focused()}")


@contextmanager
def child(*args, env):
    proc = subprocess.Popen(args, env=env)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=3)


def test(binary):
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        env = dict(
            os.environ, XDG_DATA_HOME=tmp, GDK_BACKEND="wayland", NO_AT_BRIDGE="1"
        )
        path = Path(tmp) / "zhifan/history.db"
        path.parent.mkdir()
        with sqlite3.connect(path) as db:
            db.executescript("""
                CREATE TABLE clips(id INTEGER PRIMARY KEY,body,tags,favorite,shared,created);
                INSERT INTO clips VALUES(1,'Sway 知返','',0,0,unixepoch());
            """)
        stack.enter_context(child("wtype", "-s", "60000", env=env))
        app = stack.enter_context(child(binary, env=env))
        wait_for(lambda: focused() == app.pid, "panel startup")
        time.sleep(0.6)

        def editor(name):
            text = Path(tmp) / name
            text.write_text("")
            proc = stack.enter_context(
                child(sys.executable, __file__, "--entry", str(text), env=env)
            )
            wait_for(lambda: focused() == proc.pid, "GTK focus")
            time.sleep(0.25)
            return proc, text

        def summon():
            subprocess.run([binary, "--summon"], env=env, check=True, timeout=3)
            wait_for(lambda: focused() == app.pid, "summon")
            time.sleep(0.3)

        def key(name):
            subprocess.run(["wtype", "-k", name], check=True, timeout=3)
            time.sleep(0.45)

        first, out = editor("first")
        summon()
        key("Return")
        assert focused() == first.pid and out.read_text() == "", (
            "default must only copy"
        )
        with sqlite3.connect(path) as db:
            db.execute("INSERT OR REPLACE INTO settings VALUES('sway_paste','on')")
        summon()
        key("Escape")
        assert focused() == first.pid and not out.read_text(), (
            "cancel",
            focused(),
            app.pid,
            first.pid,
            out.read_text(),
        )
        subprocess.run(
            ["wl-copy"],
            input=b"old",
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
        summon()
        subprocess.run(["wtype", "-M", "ctrl", "-k", "c", "-m", "ctrl"], check=True, timeout=3)
        time.sleep(0.45)
        assert focused() == app.pid and not out.read_text(), "Ctrl+C must not send Ctrl+V"
        assert subprocess.check_output(["wl-paste", "-n"], timeout=3).decode() == "Sway 知返"
        key("Return")
        assert out.read_text() == "Sway 知返", (out.read_text(), focused(), first.pid)
        # Suspend just this isolated test client after it gives focus back.
        # A late timer must not deliver a paste after the deadline.
        summon()
        subprocess.run(["wtype", "-k", "Return"], check=True, timeout=3)
        wait_for(lambda: focused() == first.pid, "return before delay")
        app.send_signal(signal.SIGSTOP)
        try:
            time.sleep(.95)
        finally:
            app.send_signal(signal.SIGCONT)
        time.sleep(.55)
        assert out.read_text() == "Sway 知返", "expired paste was sent"
        assert focused() == first.pid, "late cancellation stole focus"

        # Reopen before the paste timer, then dismiss again to the same editor.
        summon()
        subprocess.run(["wtype", "-k", "Return"], check=True, timeout=3)
        wait_for(lambda: focused() == first.pid, "return before re-summon")
        subprocess.run([binary, "--summon"], env=env, check=True, timeout=3)
        wait_for(lambda: focused() == app.pid, "re-summon")
        key("Escape")
        assert focused() == first.pid and out.read_text() == "Sway 知返", "stale paste"
        print("Expired and superseded paste requests canceled")
        # Replace the selected payload while the original window regains focus.
        summon()
        subprocess.run(["wtype", "-k", "Return"], check=True, timeout=3)
        wait_for(lambda: focused() == first.pid, "return focus")
        subprocess.run(
            ["wl-copy"],
            input=b"unrelated",
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
        )
        time.sleep(0.5)
        assert out.read_text() == "Sway 知返", (
            "clipboard substitution must cancel paste"
        )
        assert focused() == first.pid, "clipboard substitution stole focus"
        second, other = editor("second")
        summon()
        second.terminate()
        second.wait(timeout=3)
        time.sleep(0.25)
        key("Return")
        assert out.read_text() == "Sway 知返" and not other.read_text(), "closed target"
        assert app.poll() is None
        print(
            "Sway summon, copy-only default, cancellation, real GTK paste and closed target OK"
        )


if sys.argv[1] == "--entry":
    import gi

    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk

    win = Gtk.Window(title="Zhifan test input")
    entry = Gtk.Entry()
    entry.connect("changed", lambda e: Path(sys.argv[2]).write_text(e.get_text()))
    win.add(entry)
    win.show_all()
    entry.grab_focus()
    Gtk.main()
else:
    test(sys.argv[1])
