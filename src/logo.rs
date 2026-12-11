//! The Another Commander logo (assets/logo.png) at the sizes the window, the tray and
//! the About box need.

use eframe::egui;

const PNG: &[u8] = include_bytes!("../assets/logo.png");

/// Straight (not premultiplied) RGBA of the logo scaled to `size`×`size`.
fn rgba(size: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?.to_rgba8();
    let img = image::imageops::resize(&img, size, size, image::imageops::FilterType::Lanczos3);
    Some(img.into_raw())
}

pub fn icon_data(size: u32) -> egui::IconData {
    let rgba = rgba(size).unwrap_or_else(|| vec![0; (size * size * 4) as usize]);
    egui::IconData { rgba, width: size, height: size }
}

pub fn texture(ctx: &egui::Context, size: u32) -> Option<egui::TextureHandle> {
    let px = rgba(size)?;
    let img = egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &px);
    Some(ctx.load_texture("ac-logo", img, egui::TextureOptions::LINEAR))
}
