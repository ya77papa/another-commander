//! Windows: turn assets/logo.png into a multi-size .ico and embed it as the
//! executable's icon (shown in Explorer, the taskbar and shortcuts).

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("another-commander.ico");
    write_ico(&ico);

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico.to_str().unwrap());
    res.set("FileDescription", "Another Commander");
    res.set("ProductName", "Another Commander");
    res.compile().expect("failed to embed Windows resources");
}

fn write_ico(path: &std::path::Path) {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    use image::imageops::FilterType;

    let logo = image::open("assets/logo.png").unwrap().to_rgba8();
    let frames: Vec<IcoFrame> = [16u32, 20, 24, 32, 40, 48, 64, 128, 256]
        .iter()
        .map(|&size| {
            let img = image::imageops::resize(&logo, size, size, FilterType::Lanczos3);
            IcoFrame::as_png(img.as_raw(), size, size, image::ExtendedColorType::Rgba8).unwrap()
        })
        .collect();
    let file = std::fs::File::create(path).unwrap();
    IcoEncoder::new(file).encode_images(&frames).unwrap();
}
