"""Time real MCP pagination over a sparse, disposable history on Linux."""
import json
import os
from pathlib import Path
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time


def exercise(binary):
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, XDG_DATA_HOME=tmp)
        # Exercise a pre-existing database. Only the normal application path
        # migrates it. The MCP service itself must remain read-only.
        root = Path(tmp) / "zhifan"
        root.mkdir()
        db = sqlite3.connect(root / "history.db")
        db.executescript("""
        CREATE TABLE clips(id INTEGER PRIMARY KEY, body TEXT NOT NULL, tags TEXT,
            created INTEGER, favorite INTEGER DEFAULT 0, shared INTEGER, share_until INTEGER);
        CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT);
        INSERT INTO settings VALUES('mcp','on');
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
        INSERT INTO clips(id,body,tags,created,shared,share_until)
          SELECT i,'item '||i,'project',unixepoch()-100000+i,
                 i%5000=0,CASE WHEN i%5000=2500 THEN unixepoch()+3600 ELSE 0 END FROM n;
        """)
        subprocess.run([binary, "--export", str(Path(tmp) / "fixture.json")],
                       env=env, check=True, stdout=subprocess.DEVNULL)
        with subprocess.Popen([binary, "--mcp"], env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as proc:
            def call(method, params, seq=None):
                req = dict(jsonrpc="2.0", method=method, params=params)
                if seq is not None:
                    req["id"] = seq
                print(json.dumps(req), file=proc.stdin, flush=True)
                if seq is not None:
                    return json.loads(proc.stdout.readline())["result"]

            call("initialize", dict(protocolVersion="2025-06-18", capabilities={},
                                    clientInfo=dict(name="test", version="1")), 1)
            call("notifications/initialized", {})

            def tool(name, **args):
                result = call("tools/call", dict(name=name, arguments=args), 2)
                assert not result.get("isError"), result
                return json.loads(result["content"][0]["text"])

            def page(cursor=""):
                return tool("search_history", query="#project item", limit=10,
                            preview_chars=16, cursor=cursor)

            samples = []
            for _ in range(11):
                start = time.monotonic()
                ids = []
                cursor = ""
                while cursor is not None:
                    result = page(cursor)
                    assert len(result["items"]) == 10
                    ids.extend(row["id"] for row in result["items"])
                    cursor = result["next_cursor"]
                    assert len(ids) <= 40
                samples.append((time.monotonic() - start) * 1000)
                assert ids == list(range(100000, 0, -2500))
            print(f"{binary} 100k clips, 40 grants, 4 pages, median {statistics.median(samples[1:]):.2f} ms")
            cursor = page()["next_cursor"]
            with db:
                db.execute("UPDATE clips SET shared=0 WHERE id=75000")
                db.execute("UPDATE clips SET share_until=unixepoch()-1 WHERE id=72500")
                db.execute("UPDATE clips SET body='edited' WHERE id=70000")
            assert [c["id"] for c in page(cursor)["items"]] == ids[13:23]
            for clip in (75000, 72500, 70000):
                assert tool("read_shared_clip", id=clip) is None
            with db:
                db.execute("UPDATE settings SET value='off' WHERE key='mcp'")
            assert page(cursor) == {"items": [], "next_cursor": None}
            proc.stdin.close()
            assert proc.wait(timeout=5) == 0
        db.close()


if __name__ == "__main__":
    if not sys.platform.startswith("linux"):
        sys.exit("Linux only: requires XDG_DATA_HOME isolation")
    if len(sys.argv) < 2:
        sys.exit("Pass the path to the zhifan executable")
    for binary in sys.argv[1:]:
        exercise(binary)
