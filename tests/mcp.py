"""Linux smoke test. No display, network, or user database required."""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

if not sys.platform.startswith("linux"):
    sys.exit("Linux only: test isolation requires XDG_DATA_HOME")

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / "zhifan"
    root.mkdir()
    db = sqlite3.connect(root / "history.db")
    db.executescript("""
    CREATE TABLE clips(id INTEGER PRIMARY KEY,body,tags,favorite INTEGER,shared INTEGER,created INTEGER);
    CREATE TABLE images(id INTEGER PRIMARY KEY,png BLOB);
    CREATE TABLE settings(key,value);
    INSERT INTO clips VALUES(1,'private','',0,0,0),(2,'public','tag',0,1,0);
    """)
    with subprocess.Popen([sys.argv[1], "--mcp"], env={**os.environ, "XDG_DATA_HOME": tmp},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
        def call(method, params, req_id=None):
            req = dict(jsonrpc="2.0", method=method, params=params)
            if req_id is not None:
                req["id"] = req_id
            print(json.dumps(req), file=proc.stdin, flush=True)
            if req_id is not None:
                return json.loads(proc.stdout.readline())["result"]

        call("initialize", dict(protocolVersion="2025-06-18",capabilities={},
                                clientInfo=dict(name="test",version="1")), 1)
        call("notifications/initialized", {})
        tools = {t["name"]: t for t in call("tools/list", {}, 2)["tools"]}
        assert set(tools) == {"search_history", "read_shared_clip"}
        assert tools["search_history"]["inputSchema"]["required"] == ["query"]

        def tool(name, error=False, **args):
            result = call("tools/call", dict(name=name, arguments=args), 100)
            assert bool(result.get("isError")) == error, result
            if error:
                return result["content"][0]["text"]
            return json.loads(result["content"][0]["text"])

        def page(clip, **args):
            return tool("read_shared_clip", id=clip, **args)

        def read(i, query=""):
            result = call("tools/call",dict(name="search_history",arguments={"query":query}),i)
            return [row["body"] for row in json.loads(result["content"][0]["text"])]
        assert read(3) == []
        assert page(2) is None
        db.execute("INSERT INTO settings VALUES ('mcp','on')")
        db.commit()
        assert read(4) == ["public"]
        assert page(2)["body"] == "public"
        assert tool("search_history", query="", favorite=True) == []
        assert tool("search_history", query="", tagged=False) == []
        assert [c["id"] for c in tool("search_history", query="", favorite=False, tagged=True)] == [2]
        assert page(1) is None and page(99) is None
        # A database predating both timed grants and promotion order.
        db.execute("INSERT INTO clips VALUES(8,'legacy','tag',0,1,0)")
        db.commit()
        legacy = tool("search_history", query="", cursor="", limit=1)
        assert legacy["items"][0]["body"] == "legacy"
        rest = tool("search_history", query="", cursor=legacy["next_cursor"])
        assert [c["id"] for c in rest["items"]] == [2] and rest["next_cursor"] is None
        db.execute("DELETE FROM clips WHERE id=8")
        db.execute("UPDATE clips SET shared=0")
        db.commit()
        assert read(5) == []
        assert page(2) is None
        db.executescript("""
        ALTER TABLE clips ADD COLUMN share_until INTEGER NOT NULL DEFAULT 0;
        UPDATE clips SET share_until=unixepoch()+CASE id WHEN 2 THEN 900 ELSE -1 END;
        """)
        assert read(6) == ["public"]
        db.execute("UPDATE clips SET share_until=unixepoch()")
        db.commit()
        assert read(7) == []
        assert page(2) is None
        db.execute("UPDATE clips SET share_until=unixepoch()+900")
        db.execute("INSERT INTO images VALUES(1, X'00')")
        db.commit()
        assert read(8) == ["public"]
        assert page(1) is None
        db.execute("UPDATE settings SET value='off'")
        db.commit()
        assert read(9) == []
        db.executescript("""
        UPDATE settings SET value='on';
        INSERT INTO clips VALUES(3,'Résumé 100%_日程','客户 Été',0,1,0,0),
            (4,'Résumé 100%_日程 private','客户 Été',0,0,0,0),
            (5,'Résumé 100%_日程 expired','客户 Été',0,0,0,unixepoch()-1),
            (6,'Résumé 100%_日程 partial','客户 Été稿',0,1,0,0);
        """)
        assert read(10, "#ÉTÉ #客户 RÉSUMÉ 100%_") == ["Résumé 100%_日程"]
        assert read(11, "#ÉTÉ #客户 .*") == []
        assert read(12, "#ÉTÉ #供应商") == []
        db.execute("UPDATE clips SET created=unixepoch('2025-03-01 12:00','utc') WHERE id>=3")
        db.commit()
        assert read(13, "#客户 #Été @2025-03-01 résumé") == ["Résumé 100%_日程"]
        assert read(14, "#Été @2025-02-28..2025-03-01 résumé") == ["Résumé 100%_日程"]
        assert read(15, "@2025-03-02 résumé") == []
        db.execute("UPDATE clips SET created=unixepoch('now','localtime','start of day','-1 day','+12 hours','utc') WHERE id>=3")
        db.commit()
        assert read(16, "#Été @昨天 résumé") == ["Résumé 100%_日程"]
        assert read(17, "#Été @today résumé") == []
        assert read(18, "#Été @7d résumé") == ["Résumé 100%_日程"]
        body = "记录🌙\r\n" * 750 + "Résumé 知返" + "尾" * 90
        db.execute("INSERT INTO clips VALUES(7,?,'项目',0,1,unixepoch(),0)", (body,))
        db.commit()
        full = tool("search_history", query="", limit=1)
        assert len(full) == 1 and full[0]["body"] == body and "offset" not in full[0]
        short, = tool("search_history", query="#项目 résumé", preview_chars=32)
        start = short["offset"]
        assert start > 0 and short["body"] == body[start:start + 32]
        assert "Résumé" in short["body"] and short["next_offset"] == start + 32
        assert short["total_chars"] == len(body)
        exact, = tool("search_history", query="#项目 résumé", preview_chars=6)
        assert exact["body"] == "Résumé"
        first, = tool("search_history", query="#项目", preview_chars=3)
        assert first["offset"] == 0 and first["body"] == "记录🌙"
        version = first["version"]
        assert version and version == short["version"] == exact["version"]
        parts = []
        offset = 0
        while offset is not None:
            item = page(7, offset=offset, length=301, version=version)
            assert item["version"] == version
            assert item["offset"] == offset and item["total_chars"] == len(body)
            assert item["body"] == body[offset:offset + 301]
            parts.append(item["body"])
            offset = item["next_offset"]
        assert "".join(parts) == body
        assert page(7, offset=999999)["body"] == ""
        for bad in (0, 4097):
            tool("search_history", error=True, query="", preview_chars=bad)
            page(7, error=True, length=bad)
        for bad in (0, 21):
            tool("search_history", error=True, query="", limit=bad)
        db.execute("UPDATE clips SET shared=0 WHERE id=7")
        db.commit()
        assert page(7, offset=first["next_offset"]) is None
        assert page(7, offset=3, version=version) is None
        assert page(7, offset=3, version="unrelated") is None

        # Regrant an equal-length replacement. An old cursor must not expose
        # even the next few characters or silently mix two documents.
        replacement = body.replace("记录", "替换")
        db.execute("UPDATE clips SET body=?, shared=1 WHERE id=7", (replacement,))
        db.commit()
        error = page(7, offset=3, version=version, error=True)
        assert "Clip changed" in error and "替换" not in error
        current = page(7, length=10)
        assert current["version"] != version and current["body"] == replacement[:10]
        db.execute("UPDATE clips SET tags='new' WHERE id=7")
        db.commit()
        assert "Clip changed" in page(7, version=current["version"], error=True)
        db.execute("UPDATE clips SET body=?, tags='项目' WHERE id=7", (body,))
        db.commit()
        assert page(7, length=3, version=version)["body"] == "记录🌙"
        print("MCP version checks reject mixed pages and preserve legacy reads")
        db.executescript("""
        INSERT INTO settings VALUES('retention','7');
        UPDATE clips SET shared=1,created=unixepoch()-8*86400 WHERE id=7;
        """)
        assert page(7) is None
        db.execute("UPDATE clips SET favorite=1 WHERE id=7")
        db.commit()
        assert page(7, length=3)["body"] == "记录🌙"
        db.execute("UPDATE settings SET value='off' WHERE key='mcp'")
        db.commit()
        assert page(7, offset=3) is None
        print("MCP excerpts, Unicode paging, limits, revocation, retention and disable OK")
        db.executescript("""
        UPDATE settings SET value='on' WHERE key='mcp';
        ALTER TABLE clips ADD COLUMN ordinal INTEGER NOT NULL DEFAULT 0;
        """)
        now = db.execute("SELECT unixepoch()").fetchone()[0]
        db.executemany("INSERT INTO clips VALUES(?,?, '分页',0,1,?,0,?)",
                       [(i, f"记录 {i} 🌙", now, i % 3) for i in range(100, 146)])
        db.commit()
        order = sorted(range(100, 146), key=lambda i: (i % 3, i), reverse=True)

        def results(cursor="", **args):
            return tool("search_history", query="#分页 记录", cursor=cursor, **args)

        legacy_array = tool("search_history", query="#分页 记录")
        assert [c["id"] for c in legacy_array] == order[:20]
        first = results(preview_chars=2)
        assert [c["id"] for c in first["items"]] == order[:20]
        assert all(c["body"] == "记录" and c["next_offset"] == 2 for c in first["items"])
        cursor = first["next_cursor"]
        assert isinstance(cursor, str) and cursor
        # A new head and a deleted boundary must not shift the next page.
        db.execute("DELETE FROM clips WHERE id=?", (order[19],))
        db.execute("INSERT INTO clips VALUES(200,'记录 new','分页',0,1,?,0,0)", (now + 1,))
        db.execute("UPDATE clips SET shared=0 WHERE id=?", (order[20],))
        db.execute("UPDATE clips SET shared=0,share_until=unixepoch()-1 WHERE id=?", (order[21],))
        db.execute("INSERT INTO images VALUES(?, X'00')", (order[22],))
        db.execute("UPDATE clips SET created=unixepoch()-8*86400 WHERE id=?", (order[23],))
        db.commit()
        second = results(cursor, limit=11)
        assert [c["id"] for c in second["items"]] == order[24:35]
        last = results(second["next_cursor"], limit=11)
        assert [c["id"] for c in last["items"]] == order[35:]
        assert last["next_cursor"] is None
        assert results()["items"][0]["id"] == 200
        # The only favorites lie beyond the unfiltered first page. Revoked,
        # expired and image records also carry the flag and must stay hidden.
        db.executemany("UPDATE clips SET favorite=1 WHERE id=?",
                       [(i,) for i in order[20:23] + order[37:42]])
        db.executemany("INSERT INTO clips VALUES(?,?, '',?,1,?,0,0)",
                       [(201, "记录 A", 1, now), (202, "记录 B", 0, now)])
        db.commit()
        selected = results(favorite=True, tagged=True, limit=2, preview_chars=2)
        assert [c["id"] for c in selected["items"]] == order[37:39]
        assert all(c["body"] == "记录" for c in selected["items"])
        assert results(tagged=False)["items"] == []
        db.execute("UPDATE clips SET favorite=0 WHERE id=?", (order[39],))
        db.commit()
        remaining = results(selected["next_cursor"], favorite=True, tagged=True)
        assert [c["id"] for c in remaining["items"]] == order[40:42]
        assert remaining["next_cursor"] is None
        assert [c["id"] for c in tool("search_history", query="记录", tagged=False)] == [202, 201]
        for state, wanted in [(True, 201), (False, 202)]:
            found = tool("search_history", query="记录", favorite=state, tagged=False)
            assert [c["id"] for c in found] == [wanted]
        print("MCP favorites and tag presence filter before limits, respect grants and track edits")
        for invalid in ("bad", "[1,2]", "[1,2,3,4]", "[1,2,null]", " " * 81):
            assert "Invalid cursor" in tool("search_history", error=True, query="", cursor=invalid)
        db.execute("UPDATE settings SET value='off' WHERE key='mcp'")
        db.commit()
        assert results(cursor) == {"items": [], "next_cursor": None}
        print("MCP search pages: legacy schema, ties, insert, deletion, live grants and disable OK")
        proc.stdin.close()
        assert proc.wait(timeout=5) == 0
        print("MCP stdio permissions OK")
