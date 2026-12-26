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
    assert "文本 1 条，图片 1 张" in run("--verify", source)
    assert not data.exists(), "verification created application data"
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
    assert "跳过 2" in run("--verify", mac)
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
    before = (data / "zhifan/history.db").read_bytes()
    assert "文本 2 条，图片 1 张" in run("--verify", archive)
    copies = json.loads(contents)
    photo = next(item for item in copies["items"] if item["payloads"])
    copies["items"].append(dict(photo))
    duplicate = root / "duplicate.json"
    duplicate.write_text(json.dumps(copies))
    assert "文件内重复 1 条" in run("--verify", duplicate)
    copies["items"][-1]["payloads"] = {"image/png": base64.b64encode(png[:-10]).decode()}
    duplicate.write_text(json.dumps(copies))
    run("--verify", duplicate, False)
    assert (data / "zhifan/history.db").read_bytes() == before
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
    run("--verify", bad, False)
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
    # Invalid stored images must not produce a seemingly successful backup.
    with sqlite3.connect(data / "zhifan/history.db") as db:
        db.execute("UPDATE images SET png=?", (png[:-10],))
    invalid = root / "invalid-export.json"
    run("--export", invalid, False)
    assert not invalid.exists()

    # Explicit recovery is read-only, includes healthy PNG bytes and records
    # omissions without leaking their labels or inventing text-only copies.
    with sqlite3.connect(data / "zhifan/history.db") as db:
        damaged = db.execute("select id from images").fetchone()[0]
        db.execute("UPDATE clips SET body='private caption',favorite=1 WHERE id=?", (damaged,))
        broken = db.execute("INSERT INTO clips(body) VALUES('second broken')").lastrowid
        db.execute("INSERT INTO images VALUES(?,?)", (broken, b"bad"))
        healthy = db.execute("INSERT INTO clips(body) VALUES('healthy')").lastrowid
        db.execute("INSERT INTO images VALUES(?,?)", (healthy, png))
    db_path = data / "zhifan/history.db"
    before = db_path.read_bytes()
    partial = root / "partial.json"
    report = run("--export-recoverable", partial)
    assert "部分备份" in report and "已导出 3 条" in report and "跳过 2 张" in report, report
    saved = partial.read_bytes()
    assert not partial.stat().st_mode & 0o077
    assert set(json.loads(saved)["omittedPngIds"]) == {damaged, broken}
    assert b"private caption" not in saved and b"second broken" not in saved
    run("--export-recoverable", partial, False)
    assert saved == partial.read_bytes()
    assert before == db_path.read_bytes()
    assert "部分备份" in run("--verify", partial)
    data = root / "recovered"
    assert "原库遗漏 2 张" in run("--import", partial)
    assert "重复 3" in run("--import", partial)
    with sqlite3.connect(data / "zhifan/history.db") as db:
        assert db.execute("select count(*),sum(shared) from clips").fetchone() == (3, 0)
        assert db.execute("select png from images").fetchall() == [(png,)]
        db.execute("DELETE FROM clips WHERE id NOT IN (SELECT id FROM images)")
        db.execute("UPDATE images SET png=?", (png[:33],))
    run("--export-recoverable", invalid, False)
    assert not invalid.exists()
    print("Explicit partial backup, intact original, omission report and recovery OK")

    data = root / "long-id"
    source.write_text(json.dumps({"format": "pasto-linux-1", "items": [
        {"id": "x" * 128, "createdAt": 700, "plainText": "migrated"}
    ]}))
    assert "新增 1" in run("--import", source)
    migrated = root / "migrated.json"
    run("--export", migrated)
    assert "文本 1 条" in run("--verify", migrated)
    data = root / "long-id-restored"
    assert "新增 1" in run("--import", migrated)
    assert "重复 1" in run("--import", source)
    print("Read-only validation, nested duplicate corruption, failed export and long IDs OK")

    # Simulate the interval before the next hourly cleanup, with the UI closed.
    data = root / "retention"
    run("--import", archive)
    db_path = data / "zhifan/history.db"
    with sqlite3.connect(db_path) as db:
        db.execute("INSERT INTO settings VALUES('retention','7')")
        db.execute("UPDATE images SET png=?", (b"damaged",))
        db.execute("INSERT INTO clips(body) VALUES('recent')")
    before = db_path.read_bytes()
    for mode in ("--export", "--export-recoverable"):
        target = root / f"{mode}.json"
        result = run(mode, target)
        assert "已导出 2 条" in result and "已跳过过期记录 2 条" in result, result
        exported = json.loads(target.read_bytes())
        assert [i["plainText"] for i in exported["items"]] == ["知返", "recent"]
        assert "omittedPngIds" not in exported
    assert before == db_path.read_bytes()
    assert "文本 2 条，图片 1 张" in run("--verify", archive)
    with sqlite3.connect(db_path) as db:
        db.execute("DELETE FROM images")
        db.execute("DELETE FROM clips")
    result = run("--import", archive)
    assert "新增 1 条" in result and "已跳过过期记录 2 条" in result, result
    with sqlite3.connect(db_path) as db:
        assert db.execute("SELECT body,favorite FROM clips").fetchall() == [("知返", 1)]
        assert not db.execute("SELECT * FROM images").fetchall()
        db.execute("UPDATE settings SET value='forever' WHERE key='retention'")
    assert "新增 2 条" in run("--import", archive)
    assert archive.read_bytes() == contents
    with sqlite3.connect(db_path) as db:
        db.execute("UPDATE settings SET value='invalid' WHERE key='retention'")
    run("--export", invalid, False)
    run("--export-recoverable", invalid, False)
    run("--import", archive, False)
    assert not invalid.exists()
    print("Retention honored without cleanup, favorites kept, full verification and later restore OK")

    data = root / "oversized"
    run("--import", archive)
    db_path = data / "zhifan/history.db"
    with sqlite3.connect(db_path) as db:
        large = db.execute("SELECT id FROM images").fetchone()[0]
        db.execute("UPDATE images SET png=zeroblob(8388609)")
        db.execute("UPDATE clips SET body='large caption' WHERE id=?", (large,))
        malformed = db.execute("INSERT INTO clips(body) VALUES('bad caption')").lastrowid
        db.execute("INSERT INTO images VALUES(?, 'invalid storage')", (malformed,))
    run("--export", invalid, False)
    assert not invalid.exists()
    recovered = root / "without-invalid-images.json"
    result = run("--export-recoverable", recovered)
    assert "跳过 2 张" in result, result
    output = json.loads(recovered.read_bytes())
    assert set(output["omittedPngIds"]) == {large, malformed}
    assert len(output["items"]) == 2 and b"caption" not in recovered.read_bytes()
    with sqlite3.connect(db_path) as db:
        assert db.execute("SELECT length(png) FROM images WHERE id=?", (large,)).fetchone() == (8388609,)
    print("Oversized and non-blob PNGs omitted without exporting captions or modifying originals")
