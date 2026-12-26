// GPUI 0.2.2 takes different channel orders for SVG and PNG. Embed a raster
// generated from the same path-only B0 artwork on every target.
fn main() {
    println!("cargo:rerun-if-changed=assets/zhifan.svg");
    let tree =
        resvg::usvg::Tree::from_data(include_bytes!("assets/zhifan.svg"), &Default::default())
            .unwrap();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(112, 112).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(112. / 512., 112. / 512.),
        &mut pixmap.as_mut(),
    );
    pixmap
        .save_png(std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.png"))
        .unwrap();
}
