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
        assert [t["name"] for t in call("tools/list", {}, 2)["tools"]] == ["search_history"]
        def read(i, query=""):
            result = call("tools/call",dict(name="search_history",arguments={"query":query}),i)
            return [row["body"] for row in json.loads(result["content"][0]["text"])]
        assert read(3) == []
        db.execute("INSERT INTO settings VALUES ('mcp','on')")
        db.commit()
        assert read(4) == ["public"]
        db.execute("UPDATE clips SET shared=0")
        db.commit()
        assert read(5) == []
        db.executescript("""
        ALTER TABLE clips ADD COLUMN share_until INTEGER NOT NULL DEFAULT 0;
        UPDATE clips SET share_until=unixepoch()+CASE id WHEN 2 THEN 900 ELSE -1 END;
        """)
        assert read(6) == ["public"]
        db.execute("UPDATE clips SET share_until=unixepoch()")
        db.commit()
        assert read(7) == []
        db.execute("UPDATE clips SET share_until=unixepoch()+900")
        db.execute("INSERT INTO images VALUES(1, X'00')")
        db.commit()
        assert read(8) == ["public"]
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
        proc.stdin.close()
        assert proc.wait(timeout=5) == 0
        print("MCP stdio permissions OK")
