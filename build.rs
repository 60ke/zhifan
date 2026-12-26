// GPUI 0.2.2 takes different channel orders for SVG and PNG. Embed a raster
// generated from the same path-only B0 artwork on every target.
fn main() {
    println!("cargo:rerun-if-changed=assets/zhifan.svg");
    let tree =
        resvg::usvg::Tree::from_data(include_bytes!("assets/zhifan.svg"), &Default::default())
            .unwrap();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_icon(
            &tree,
            &std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()),
        );
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(112, 112).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(112. / 512., 112. / 512.),
        &mut pixmap.as_mut(),
    );
    let mut argb = pixmap.data().to_vec();
    for color in argb.chunks_exact_mut(4) {
        color.rotate_right(1);
    }
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tray.argb"),
        argb,
    )
    .unwrap();
    pixmap
        .save_png(std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.png"))
        .unwrap();
}

// GPUI loads resource 1 from the executable. ICO supports embedded PNGs.
fn windows_icon(tree: &resvg::usvg::Tree, out: &std::path::Path) {
    let sizes = [16u32, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for size in sizes {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        let scale = size as f32 / 512.;
        resvg::render(
            tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let png = pixmap.encode_png().unwrap();
        let offset = 6 + 16 * sizes.len() + data.len();
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        data.extend(png);
    }
    ico.extend(data);
    std::fs::write(out.join("zhifan.ico"), ico).unwrap();
    std::fs::write(out.join("zhifan.rc"), "1 ICON \"zhifan.ico\"\n").unwrap();
    let mut cmd = if std::env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let mut cmd = std::process::Command::new("rc.exe");
        cmd.args(["/nologo", "/fo", "zhifan.res", "zhifan.rc"]);
        cmd
    } else {
        let tool = if cfg!(windows) {
            "windres".into()
        } else {
            format!(
                "{}-w64-mingw32-windres",
                std::env::var("CARGO_CFG_TARGET_ARCH").unwrap()
            )
        };
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["-O", "coff", "zhifan.rc", "zhifan.res"]);
        cmd
    };
    assert!(
        cmd.current_dir(out)
            .status()
            .expect("Windows SDK rc.exe or MinGW windres required")
            .success()
    );
    println!(
        "cargo:rustc-link-arg-bin=zhifan={}",
        out.join("zhifan.res").display()
    );
}
