"""Cross local midnight on private Xvfb without changing the host clock."""
import asyncio
import os
import sqlite3
import subprocess
import time

from batch import X, d, key, run
import background
from edit import focus
from reader import expect


def put(text):
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=text.encode(),
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    expect(text)


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    dock, history = windows[1920], windows[1200]
    with sqlite3.connect(path) as db:
        db.executemany("UPDATE clips SET created=? WHERE id=?",
                       [(midnight - 86401, 1), (midnight - 1, 2), (midnight, 3)])
    time.sleep(1.5)
    focus(dock)
    key("Control_L", "d")
    key("Return")
    expect("two")
    focus(history)
    key("slash")
    put("@today")
    key("Control_L", "v")
    key("Escape")
    key("Return")
    expect("two")
    put("sentinel")
    assert time.time() < midnight
    time.sleep(midnight - time.time() + 1.8)
    key("Return")
    expect("sentinel")  # don't silently substitute a row from the new day
    key("Home")
    key("Return")
    expect("three")
    focus(dock)
    key("Return")
    expect("two")  # fixed date survives the same midnight
    print("Rolling date changed, stale selection blocked, Ctrl+D date stayed fixed")


async def hidden_check(bus, watcher, app, path):
    choose, _, _ = await background.clipboard_helpers(bus, watcher, path)
    await asyncio.sleep(1.5)
    dock = next(w for w in d.screen().root.query_tree().children if w.get_geometry().width == 1920)
    with sqlite3.connect(path) as db:
        db.executemany("UPDATE clips SET created=? WHERE id=?",
                       [(midnight - 1, 1), (midnight, 2)])
    await asyncio.sleep(1.5)
    focus(dock)
    key("slash")
    put("@今天")
    key("Control_L", "v")
    key("Escape")
    key("Control_L", "c")
    expect("record 1")
    key("Escape")
    await asyncio.sleep(.35)
    assert dock.get_attributes().map_state == X.IsUnmapped
    put("sentinel")
    assert time.time() < midnight
    await asyncio.sleep(midnight - time.time() + .5)
    await choose("打开知返")
    focus(dock)
    key("Return")
    expect("sentinel")
    key("Home")
    key("Control_L", "c")
    expect("record 2")
    print("Hidden rolling filter updated at tray wake without a database write")


def set_midnight():
    midnight = int(time.time()) + 14
    # POSIX TZ uses seconds west of UTC. Keep the offset within +/-12h.
    offset = (midnight + 43200) % 86400 - 43200
    hours, rest = divmod(abs(offset), 3600)
    os.environ["TZ"] = f"ZFT{'-' if offset < 0 else '+'}{hours:02}:{rest//60:02}:{rest%60:02}"
    time.tzset()
    assert time.localtime(midnight).tm_hour == 0
    return midnight


if __name__ == "__main__":
    midnight = set_midnight()
    asyncio.run(background.main(hidden_check))
    midnight = set_midnight()
    run(check)
