"""History range shortcuts arriving before the filtered IDs are ready."""
import sqlite3
import time

from batch import X, XK, d, key, run, xtest
from edit import focus
from reader import expect


def rapid(*chords):
    for chord in chords:
        codes = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in chord.split("+")]
        assert all(codes)
        for code in codes:
            xtest.fake_input(d, X.KeyPress, code)
        for code in reversed(codes):
            xtest.fake_input(d, X.KeyRelease, code)
    d.sync()
    time.sleep(0.85)


def check(path):
    time.sleep(1.7)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)
    key("Return")
    expect("three")
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"{prefix} {i}",) for i in reversed(range(6))
                        for prefix in ("row", "hidden")])
    time.sleep(1.5)

    def search(query, *actions):
        key("slash")
        key("Control_L", "a")
        rapid(*query, "Escape", *actions)

    key("slash")
    rapid("h", "i", "d", "Control_L+a", "r", "o", "w", "Escape", "Return")
    expect("row 0")
    print("Ctrl+A while typing replaces only the search text")

    search("ow", "Control_L+a", "Escape")
    key("End")
    key("Return")
    expect("row 5")
    print("Escape cancels an in-flight select-all")

    search("row", "Control_L+a", "Control_L+c", "Return")
    expect("row 5")
    key("Return")
    all_rows = "\n".join(f"row {i}" for i in range(6))
    expect(all_rows)
    print("Queued select-all merges only matching rows after confirmation")

    search("ow", "Control_L+a", "Control_L+a", "Down", "space",
           "Down", "space", "Control_L+c")
    expect(all_rows)
    key("Return")
    expect("row 1\nrow 2")
    print("Repeated select-all clears the selection and permits new picks")

    search("row", "Down", "Shift_L+End", "Shift_L+Up", "Control_L+c", "Return")
    expect("row 1\nrow 2")
    key("Return")
    expect("row 1\nrow 2\nrow 3\nrow 4")
    print("Queued range opens merge preview without copying a single row")

    search("ow", "Shift_L+Down", "End", "Shift_L+Up", "Return")
    expect("row 1\nrow 2\nrow 3\nrow 4")
    key("f")
    time.sleep(0.7)
    with sqlite3.connect(path) as db:
        found = {r[0] for r in db.execute("SELECT body FROM clips WHERE favorite=1")}
        assert found == {"row 0", "row 1", "row 5"}, found
    print("Queued Enter toggles only the final range endpoint")

    search("row", "Shift_L+End", "Escape")
    key("Return")
    expect("row 0")
    search("ow", "Shift_L+Down", "Control_L+c", "Escape")
    key("Control_L", "c")
    time.sleep(0.6)
    expect("row 0")
    key("Return")
    expect("row 0\nrow 1")
    print("Cancelling merge preserves pending selection")
    search("zzz", "Shift_L+End", "Control_L+c")
    key("Return")
    expect("row 0\nrow 1")
    print("Escape and empty results discard pending ranges safely")


if __name__ == "__main__":
    run(check)
