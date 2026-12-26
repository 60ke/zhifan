//! Exercise the packaged executable without a display or the user's database.
use anyhow::{Context, Result, ensure};
use gpui::AppContext;
use rusqlite::Connection;
use zhifan::{History, archive, sharing::Term};

pub enum State {
    Idle,
    Running,
    Passed,
    Failed(String),
}

pub struct Changed;
impl gpui::EventEmitter<Changed> for super::Model {}

pub fn start(model: &mut super::Model, cx: &mut gpui::Context<super::Model>) {
    if matches!(model.check, State::Running) {
        return;
    }
    model.check = State::Running;
    cx.emit(Changed);
    cx.spawn(async move |weak, cx| {
        let result = cx.background_spawn(async { run() }).await;
        let _ = weak.update(cx, |model, cx| {
            model.check = match result {
                Ok(()) => State::Passed,
                Err(error) => State::Failed(format!("自检失败 · {error}")),
            };
            cx.emit(Changed);
        });
    })
    .detach();
}

pub fn run() -> Result<()> {
    let dir = tempfile::Builder::new()
        .prefix("zhifan-check-")
        .tempdir()
        .context("无法创建自检临时目录")?;
    let backup = dir.path().join("知返 backup.json");
    let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
    const TEXT: &str = "知返 clipboard 📝";
    {
        let source = History::open(Connection::open(dir.path().join("source.db"))?)?;
        let id = source.save(None, TEXT, "文稿")?;
        source.set_favorite(id, true)?;
        source.set("mcp", "on")?;
        source.grant(&source.review(id)?, Term::UntilRevoked)?;
        source.save_png(png, "B0", "图标")?;
        ensure!(source.export_archive(&backup)? == 2, "导出记录数量不符");
    }
    let report = archive::verify(&backup).context("校验测试备份失败")?;
    ensure!(report.added == 2 && report.images == 1, "备份内容不完整");
    let path = dir.path().join("恢复 history.db");
    {
        let restored = History::open(Connection::open(&path)?)?;
        restored.set("mcp", "off")?;
        ensure!(
            restored.import_archive(&backup)?.added == 2,
            "恢复记录数量不符"
        );
        ensure!(
            restored.import_archive(&backup)?.duplicates == 2,
            "重复导入检查失败"
        );
    }
    {
        let db = History::reader(&path)?;
        let notes = db.list("#文稿 clipboard", true)?;
        ensure!(
            notes.len() == 1 && db.body(notes[0].id)? == TEXT,
            "收藏和标签搜索失败"
        );
        ensure!(
            db.setting("mcp").as_deref() == Some("off") && !notes[0].shared,
            "备份恢复了共享设置或授权"
        );
        let images = db.list("#图标", false)?;
        ensure!(
            images.len() == 1 && images[0].image && db.png(images[0].id)? == png,
            "恢复的图片与原图不符"
        );
    }
    dir.close().context("清理自检临时目录失败")?;
    Ok(())
}

#[test]
fn synthetic_round_trip() -> Result<()> {
    run()
}
