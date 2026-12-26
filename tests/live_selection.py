"""A live refresh must not transfer an implicit clipboard action to another row."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}

    def change(sql):
        with sqlite3.connect(path) as db:
            db.execute(sql)
        time.sleep(1.6)

    def unchanged(text):
        key("Return")
        key("Control_L", "c")
        expect(text)

    focus(windows[1920])
    key("Home")
    key("Down")
    key("Control_L", "c")
    expect("two")
    change("DELETE FROM clips WHERE id=2")
    unchanged("two")
    key("Home")
    key("Control_L", "c")
    expect("three")
    change("INSERT INTO clips(body,tags) VALUES('new','test')")
    key("Control_L", "c")
    expect("new")
    change("DELETE FROM clips WHERE body='new'")
    unchanged("new")
    print("Dock follows new arrivals but never copies a deleted head or middle row's neighbor")

    focus(windows[1200])
    key("Control_L", "3")
    time.sleep(0.5)
    key("Home")
    key("Control_L", "c")
    expect("three")
    change("UPDATE clips SET tags='' WHERE id=3")
    unchanged("three")
    change("INSERT INTO clips(body,tags) VALUES('later','test')")
    unchanged("three")
    key("End")
    key("Return")
    expect("one")
    print("History keeps the missing selection across later updates until explicit navigation")

    # Expiry comes from the application's own timer, not a second connection.
    change("UPDATE clips SET share_until=unixepoch()+4 WHERE body='later'")
    key("Control_L", "4")
    time.sleep(0.5)
    key("Control_L", "c")
    expect("later")
    time.sleep(4)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT share_until FROM clips WHERE body='later'").fetchone() == (0,)
    unchanged("later")
    key("Home")
    key("Return")
    expect("one")
    print("Share expiry did not silently select another shared clip")


if __name__ == "__main__":
    run(check)
