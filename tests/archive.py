"""Linux CLI backup tests. Optional second argument points to the legacy Linux store.py."""

import base64
import importlib.util
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

if sys.platform != "linux":
    sys.exit("This test isolates data using XDG_DATA_HOME")
png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    archive = root / "archive.json"
    source = root / "pasto.json"
    data = root / "data"

    def run(action, path, success=True):
        proc = subprocess.run(
            [sys.argv[1], action, path],
            env=dict(os.environ, XDG_DATA_HOME=str(data)),
            capture_output=True,
            text=True,
            timeout=10,
        )
        assert (proc.returncode == 0) == success, (proc.stdout, proc.stderr)
        return proc.stdout

    if len(sys.argv) > 2:
        spec = importlib.util.spec_from_file_location("legacy", sys.argv[2])
        legacy = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(legacy)
        old = legacy.Store(root / "pasto")
        ident = old.capture({"text/plain": "知返".encode()})
        old.pin(ident, old.add_board("项目 A"))
        old.capture({"image/png": png})
        old.export_archive(source)
        old.db.close()
    else:
        source.write_text(
            json.dumps(
                {
                    "format": "pasto-linux-1",
                    "pinboards": [{"id": "b", "name": "项目 A"}],
                    "items": [
                        {
                            "id": "a",
                            "createdAt": 500,
                            "plainText": "知返",
                            "pinboardIDs": ["b"],
                        },
                        {
                            "id": "c",
                            "createdAt": 600,
                            "payloads": {"image/png": base64.b64encode(png).decode()},
                        },
                    ],
                }
            )
        )
    assert "新增 2" in run("--import", source)
    assert "重复 2" in run("--import", source)
    mac = root / "mac.json"
    mac.write_text(
        json.dumps(
            {
                "schemaVersion": 1,
                "pinboards": [],
                "items": [
                    {
                        "id": "mac",
                        "createdAt": 700,
                        "payloads": {"public.utf8-plain-text": "SGVsbG8="},
                    },
                    {"id": "deleted", "isDeleted": True, "plainText": "deleted"},
                    {"id": "hidden", "isInHistory": False, "plainText": "hidden"},
                ],
            }
        )
    )
    assert "跳过 2" in run("--import", mac)
    with sqlite3.connect(data / "zhifan/history.db") as db:
        assert db.execute(
            "select tags,favorite from clips where body='知返'"
        ).fetchone() == ("项目_A", 1)
        assert db.execute(
            "select created from clips where body='Hello'"
        ).fetchone() == (978307900,)
        db.execute("update clips set body='edited',shared=1 where body='Hello'")
        db.execute("insert into settings values('mcp','on')")
    run("--import", mac)
    run("--export", archive)
    assert archive.stat().st_mode & 0o077 == 0
    contents = archive.read_bytes()
    assert b"shared" not in contents and b"mcp" not in contents
    run("--export", archive, False)
    assert archive.read_bytes() == contents
    data = root / "restored"
    assert "新增 3" in run("--import", archive)
    assert "重复 3" in run("--import", archive)
    bad = root / "corrupt.json"
    bad.write_text(
        json.dumps(
            {
                "format": "zhifan-1",
                "items": [
                    {"id": "valid", "createdAt": 3, "plainText": "must roll back"},
                    {"id": "bad", "createdAt": 4, "payloads": {"image/png": "QUJD"}},
                ],
            }
        )
    )
    run("--import", bad, False)
    with sqlite3.connect(data / "zhifan/history.db") as db:
        assert db.execute("select count(*),sum(shared) from clips").fetchone() == (3, 0)
        assert db.execute("select count(*) from settings").fetchone() == (0,)
        assert db.execute(
            "select count(*) from clips where body='edited'"
        ).fetchone() == (1,)
        assert db.execute("select png from images").fetchone() == (png,)
    print(
        "Archive migration, round trip, no overwrite, deduplication, rollback and permissions OK"
    )
