//! Crisp vector geometric brand emblems for Seltrans and AI provider presets.
//!
//! Drawn directly with Cairo so logos stay razor-sharp at any HiDPI scale
//! factor without external image assets or SVG loader dependencies.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use adw::prelude::*;
use adw::{glib, gtk};

pub fn provider_logo_widget(preset_id: &str, size: i32) -> gtk::DrawingArea {
    let id = preset_id.to_owned();
    let area = gtk::DrawingArea::builder()
        .content_width(size)
        .content_height(size)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .build();
    area.set_draw_func(move |_, cr, width, height| {
        let s = f64::from(width.min(height));
        draw_logo(cr, &id, s);
    });
    area
}

pub fn set_logo_provider(area: &gtk::DrawingArea, preset_id: &str) {
    let id = preset_id.to_owned();
    area.set_draw_func(move |_, cr, width, height| {
        let s = f64::from(width.min(height));
        draw_logo(cr, &id, s);
    });
    area.queue_draw();
}

fn rounded_squircle(cr: &gtk::cairo::Context, s: f64, radius: f64) {
    let pad = 1.0;
    let w = s - pad * 2.0;
    let r = radius.min(w * 0.5);
    cr.new_sub_path();
    cr.arc(pad + w - r, pad + r, r, -FRAC_PI_2, 0.0);
    cr.arc(pad + w - r, pad + w - r, r, 0.0, FRAC_PI_2);
    cr.arc(pad + r, pad + w - r, r, FRAC_PI_2, PI);
    cr.arc(pad + r, pad + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

fn fill_tile(cr: &gtk::cairo::Context, s: f64, (r, g, b): (f64, f64, f64)) {
    rounded_squircle(cr, s, s * 0.26);
    cr.set_source_rgb(r, g, b);
    let _ = cr.fill();
}

fn draw_logo(cr: &gtk::cairo::Context, preset_id: &str, s: f64) {
    let cx = s * 0.5;
    let cy = s * 0.5;

    match preset_id {
        "deepseek" => {
            // DeepSeek ocean-blue tile + sweeping whale arc & eye dot
            fill_tile(cr, s, (0.302, 0.420, 0.996));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.095);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.arc(cx - s * 0.03, cy + s * 0.02, s * 0.24, PI * 0.85, PI * 2.05);
            let _ = cr.stroke();

            // Tail fin split
            cr.set_line_width(s * 0.075);
            cr.move_to(cx + s * 0.20, cy + s * 0.04);
            cr.line_to(cx + s * 0.30, cy - s * 0.09);
            cr.move_to(cx + s * 0.20, cy + s * 0.04);
            cr.line_to(cx + s * 0.30, cy + s * 0.15);
            let _ = cr.stroke();

            // Belly curve
            cr.set_line_width(s * 0.065);
            cr.arc(cx - s * 0.04, cy + s * 0.03, s * 0.14, PI * 0.12, PI * 0.88);
            let _ = cr.stroke();

            // Eye dot
            cr.arc(cx - s * 0.12, cy - s * 0.04, s * 0.042, 0.0, TAU);
            let _ = cr.fill();
        }
        "openai" => {
            // OpenAI emerald tile + 6-fold rotational geometric hex knot
            fill_tile(cr, s, (0.063, 0.639, 0.498));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.068);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            for i in 0..6 {
                let angle = f64::from(i) * (TAU / 6.0);
                let ox = cx + angle.cos() * (s * 0.085);
                let oy = cy + angle.sin() * (s * 0.085);
                cr.new_sub_path();
                cr.arc(ox, oy, s * 0.155, angle - 0.55, angle + PI * 0.72);
                let _ = cr.stroke();
            }
        }
        "qwen" => {
            // Qwen royal-violet tile + 4-pointed geometric star aperture
            fill_tile(cr, s, (0.380, 0.361, 0.929));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let outer = s * 0.30;
            let inner = s * 0.11;
            cr.new_sub_path();
            for i in 0..8 {
                let angle = f64::from(i) * (PI / 4.0) - FRAC_PI_2;
                let rad = if i % 2 == 0 { outer } else { inner };
                let px = cx + angle.cos() * rad;
                let py = cy + angle.sin() * rad;
                if i == 0 {
                    cr.move_to(px, py);
                } else {
                    cr.line_to(px, py);
                }
            }
            cr.close_path();
            let _ = cr.fill();

            // Inner cutout diamond
            cr.set_source_rgb(0.380, 0.361, 0.929);
            let hole = s * 0.085;
            cr.move_to(cx, cy - hole);
            cr.line_to(cx + hole, cy);
            cr.line_to(cx, cy + hole);
            cr.line_to(cx - hole, cy);
            cr.close_path();
            let _ = cr.fill();
        }
        "siliconflow" => {
            // SiliconFlow purple tile + dual layered S-wave geometric ribbons
            fill_tile(cr, s, (0.486, 0.227, 0.929));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.085);
            cr.set_line_cap(gtk::cairo::LineCap::Round);

            cr.move_to(cx - s * 0.22, cy - s * 0.11);
            cr.curve_to(
                cx - s * 0.06,
                cy - s * 0.27,
                cx + s * 0.06,
                cy + s * 0.05,
                cx + s * 0.22,
                cy - s * 0.11,
            );
            let _ = cr.stroke();

            cr.set_source_rgba(1.0, 1.0, 1.0, 0.78);
            cr.move_to(cx - s * 0.22, cy + s * 0.12);
            cr.curve_to(
                cx - s * 0.06,
                cy - s * 0.04,
                cx + s * 0.06,
                cy + s * 0.28,
                cx + s * 0.22,
                cy + s * 0.12,
            );
            let _ = cr.stroke();
        }
        "kimi" => {
            // Kimi dark-slate tile + crisp crescent moon & accent spark
            fill_tile(cr, s, (0.118, 0.161, 0.231));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.arc(cx - s * 0.02, cy + s * 0.02, s * 0.24, 0.0, TAU);
            let _ = cr.fill();

            cr.set_source_rgb(0.118, 0.161, 0.231);
            cr.arc(cx + s * 0.08, cy - s * 0.06, s * 0.21, 0.0, TAU);
            let _ = cr.fill();

            // Bright sky-blue star dot
            cr.set_source_rgb(0.376, 0.647, 0.980);
            cr.arc(cx + s * 0.17, cy - s * 0.14, s * 0.055, 0.0, TAU);
            let _ = cr.fill();
        }
        "zhipu" => {
            // Zhipu GLM cobalt tile + geometric Z-matrix with corner nodes
            fill_tile(cr, s, (0.145, 0.388, 0.922));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.085);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.set_line_join(gtk::cairo::LineJoin::Round);

            let d = s * 0.20;
            cr.move_to(cx - d, cy - d);
            cr.line_to(cx + d, cy - d);
            cr.line_to(cx - d, cy + d);
            cr.line_to(cx + d, cy + d);
            let _ = cr.stroke();

            cr.set_source_rgb(0.576, 0.773, 0.992);
            cr.arc(cx - d, cy - d, s * 0.05, 0.0, TAU);
            let _ = cr.fill();
            cr.arc(cx + d, cy + d, s * 0.05, 0.0, TAU);
            let _ = cr.fill();
        }
        "ollama" => {
            // Ollama dark tile + minimalist geometric llama head & ears
            fill_tile(cr, s, (0.075, 0.110, 0.180));
            cr.set_source_rgb(1.0, 1.0, 1.0);

            // Left & right rounded ears
            cr.arc(cx - s * 0.12, cy - s * 0.19, s * 0.065, 0.0, TAU);
            let _ = cr.fill();
            cr.arc(cx + s * 0.12, cy - s * 0.19, s * 0.065, 0.0, TAU);
            let _ = cr.fill();

            // Rounded head dome
            cr.arc(cx, cy + s * 0.04, s * 0.22, 0.0, TAU);
            let _ = cr.fill();

            // Eyes
            cr.set_source_rgb(0.075, 0.110, 0.180);
            cr.arc(cx - s * 0.08, cy + s * 0.01, s * 0.036, 0.0, TAU);
            let _ = cr.fill();
            cr.arc(cx + s * 0.08, cy + s * 0.01, s * 0.036, 0.0, TAU);
            let _ = cr.fill();
        }
        "custom" => {
            // Teal tile + crisp `< / >` API brackets
            fill_tile(cr, s, (0.051, 0.580, 0.533));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.075);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.set_line_join(gtk::cairo::LineJoin::Round);

            // `<`
            cr.move_to(cx - s * 0.12, cy - s * 0.13);
            cr.line_to(cx - s * 0.25, cy);
            cr.line_to(cx - s * 0.12, cy + s * 0.13);
            let _ = cr.stroke();

            // `>`
            cr.move_to(cx + s * 0.12, cy - s * 0.13);
            cr.line_to(cx + s * 0.25, cy);
            cr.line_to(cx + s * 0.12, cy + s * 0.13);
            let _ = cr.stroke();

            // `/`
            cr.move_to(cx + s * 0.04, cy - s * 0.17);
            cr.line_to(cx - s * 0.04, cy + s * 0.17);
            let _ = cr.stroke();
        }
        "seltrans" => {
            draw_seltrans_logo(cr, s);
        }
        _ => {
            // Unconfigured neutral badge + spark ring
            fill_tile(cr, s, (0.45, 0.48, 0.54));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(s * 0.075);
            cr.arc(cx, cy, s * 0.20, 0.0, TAU);
            let _ = cr.stroke();
            cr.arc(cx, cy, s * 0.055, 0.0, TAU);
            let _ = cr.fill();
        }
    }
}

/// Renders the Seltrans brand emblem (continuous-curvature obsidian squircle,
/// crisp alabaster open reading page, and three ascending cyan-to-emerald
/// knowledge leaves) into an in-memory `gdk::MemoryTexture` as a
/// self-contained fallback when the desktop hicolor icon theme is not
/// installed.
pub fn seltrans_logo_texture(size: i32) -> Option<gtk::gdk::MemoryTexture> {
    let size = size.max(16);
    let mut surface =
        gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, size, size).ok()?;
    {
        let cr = gtk::cairo::Context::new(&surface).ok()?;
        draw_seltrans_logo(&cr, f64::from(size));
    }
    surface.flush();
    let stride = usize::try_from(surface.stride()).ok()?;
    let bytes = {
        let data = surface.data().ok()?;
        glib::Bytes::from(&data[..])
    };
    let format = if cfg!(target_endian = "little") {
        gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied
    } else {
        gtk::gdk::MemoryFormat::A8r8g8b8Premultiplied
    };
    Some(gtk::gdk::MemoryTexture::new(
        size, size, format, &bytes, stride,
    ))
}

fn superellipse_squircle(cr: &gtk::cairo::Context, cx: f64, cy: f64, r: f64) {
    let s = r * 0.56;
    let k = r * 0.803;
    let (x0, x1) = (cx - r, cx + r);
    let (y0, y1) = (cy - r, cy + r);
    cr.new_sub_path();
    cr.move_to(cx - s, y0);
    cr.line_to(cx + s, y0);
    cr.curve_to(cx + k, y0, x1, cy - k, x1, cy - s);
    cr.line_to(x1, cy + s);
    cr.curve_to(x1, cy + k, cx + k, y1, cx + s, y1);
    cr.line_to(cx - s, y1);
    cr.curve_to(cx - k, y1, x0, cy + k, x0, cy + s);
    cr.line_to(x0, cy - s);
    cr.curve_to(x0, cy - k, cx - k, y0, cx - s, y0);
    cr.close_path();
}

pub fn draw_seltrans_logo(cr: &gtk::cairo::Context, s: f64) {
    let u = |v: f64| v * (s / 128.0);

    // Soft ambient drop shadow
    superellipse_squircle(cr, u(64.0), u(66.2), u(52.0));
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.28);
    let _ = cr.fill();

    // Deep obsidian-slate superellipse tile
    let bg_grad = gtk::cairo::LinearGradient::new(u(20.0), u(12.0), u(108.0), u(116.0));
    bg_grad.add_color_stop_rgb(0.0, 0.098, 0.114, 0.149);
    bg_grad.add_color_stop_rgb(0.52, 0.063, 0.075, 0.102);
    bg_grad.add_color_stop_rgb(1.0, 0.035, 0.043, 0.063);
    superellipse_squircle(cr, u(64.0), u(64.0), u(52.0));
    let _ = cr.set_source(&bg_grad);
    let _ = cr.fill();

    // Subtle aurora glow behind ascending knowledge leaves
    let aurora = gtk::cairo::RadialGradient::new(u(76.0), u(40.0), 0.0, u(76.0), u(40.0), u(62.0));
    aurora.add_color_stop_rgba(0.0, 0.176, 0.831, 0.749, 0.24);
    aurora.add_color_stop_rgba(0.52, 0.220, 0.741, 0.973, 0.09);
    aurora.add_color_stop_rgba(1.0, 0.035, 0.043, 0.063, 0.0);
    superellipse_squircle(cr, u(64.0), u(64.0), u(52.0));
    let _ = cr.set_source(&aurora);
    let _ = cr.fill();

    // Specular hairline glass rim
    let rim_grad = gtk::cairo::LinearGradient::new(u(64.0), u(12.0), u(64.0), u(116.0));
    rim_grad.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.26);
    rim_grad.add_color_stop_rgba(0.45, 1.0, 1.0, 1.0, 0.08);
    rim_grad.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.04);
    superellipse_squircle(cr, u(64.0), u(64.0), u(51.25));
    let _ = cr.set_source(&rim_grad);
    cr.set_line_width(u(1.5));
    let _ = cr.stroke();

    // Left open book page (English Reading)
    let page_left = gtk::cairo::LinearGradient::new(u(29.0), u(42.0), u(62.0), u(95.0));
    page_left.add_color_stop_rgb(0.0, 1.0, 1.0, 1.0);
    page_left.add_color_stop_rgb(0.65, 0.945, 0.961, 0.976);
    page_left.add_color_stop_rgb(1.0, 0.796, 0.835, 0.882);
    cr.new_sub_path();
    cr.move_to(u(29.0), u(46.8));
    cr.curve_to(u(29.0), u(44.8), u(30.6), u(43.4), u(32.6), u(43.6));
    cr.curve_to(u(45.2), u(44.8), u(55.4), u(50.5), u(62.2), u(60.5));
    cr.line_to(u(62.2), u(94.8));
    cr.curve_to(u(62.2), u(96.0), u(60.8), u(96.6), u(59.9), u(95.7));
    cr.curve_to(u(53.2), u(87.2), u(43.2), u(82.0), u(31.4), u(81.2));
    cr.curve_to(u(30.0), u(81.1), u(29.0), u(79.9), u(29.0), u(78.5));
    cr.close_path();
    let _ = cr.set_source(&page_left);
    let _ = cr.fill();

    // Right Leaf 1: Sky-Cyan base folio wing (Understand)
    let leaf1 = gtk::cairo::LinearGradient::new(u(66.0), u(54.0), u(99.0), u(93.0));
    leaf1.add_color_stop_rgba(0.0, 0.220, 0.741, 0.973, 0.90);
    leaf1.add_color_stop_rgba(1.0, 0.008, 0.518, 0.780, 0.90);
    cr.new_sub_path();
    cr.move_to(u(99.0), u(56.4));
    cr.curve_to(u(99.0), u(54.5), u(97.4), u(53.1), u(95.5), u(53.3));
    cr.curve_to(u(83.8), u(54.4), u(73.4), u(59.5), u(65.8), u(68.2));
    cr.line_to(u(65.8), u(94.8));
    cr.curve_to(u(65.8), u(96.0), u(67.2), u(96.6), u(68.1), u(95.7));
    cr.curve_to(u(74.8), u(87.2), u(84.8), u(82.0), u(96.6), u(81.2));
    cr.curve_to(u(98.0), u(81.1), u(99.0), u(79.9), u(99.0), u(78.5));
    cr.close_path();
    let _ = cr.set_source(&leaf1);
    let _ = cr.fill();

    // Layer shadow between Leaf 1 and Leaf 2
    cr.new_sub_path();
    cr.move_to(u(94.0), u(44.5));
    cr.curve_to(u(81.8), u(46.2), u(72.2), u(53.5), u(65.8), u(64.5));
    cr.line_to(u(65.8), u(91.5));
    cr.curve_to(u(72.5), u(82.0), u(82.2), u(75.8), u(94.0), u(74.5));
    cr.close_path();
    cr.set_source_rgba(0.016, 0.118, 0.169, 0.28);
    let _ = cr.fill();

    // Right Leaf 2: Jade-Teal contextual discovery leaf (Discover)
    let leaf2 = gtk::cairo::LinearGradient::new(u(66.0), u(40.0), u(94.0), u(85.0));
    leaf2.add_color_stop_rgb(0.0, 0.176, 0.831, 0.749);
    leaf2.add_color_stop_rgb(1.0, 0.051, 0.580, 0.533);
    cr.new_sub_path();
    cr.move_to(u(93.5), u(43.2));
    cr.curve_to(u(93.5), u(41.3), u(91.8), u(39.9), u(89.9), u(40.3));
    cr.curve_to(u(79.2), u(42.3), u(71.0), u(49.6), u(65.8), u(61.4));
    cr.line_to(u(65.8), u(89.5));
    cr.curve_to(u(65.8), u(90.7), u(67.2), u(91.2), u(68.0), u(90.3));
    cr.curve_to(u(73.8), u(81.4), u(82.0), u(75.6), u(91.3), u(74.1));
    cr.curve_to(u(92.6), u(73.9), u(93.5), u(72.8), u(93.5), u(71.5));
    cr.close_path();
    let _ = cr.set_source(&leaf2);
    let _ = cr.fill();

    // Layer shadow between Leaf 2 and Leaf 3
    cr.new_sub_path();
    cr.move_to(u(85.0), u(32.5));
    cr.curve_to(u(75.5), u(36.2), u(69.5), u(45.2), u(65.8), u(58.2));
    cr.line_to(u(65.8), u(84.5));
    cr.curve_to(u(70.6), u(74.2), u(76.8), u(67.2), u(85.0), u(63.5));
    cr.close_path();
    cr.set_source_rgba(0.008, 0.173, 0.133, 0.28);
    let _ = cr.fill();

    // Right Leaf 3: Mint-Emerald highest accumulated knowledge crest (Accumulate)
    let leaf3 = gtk::cairo::LinearGradient::new(u(75.0), u(28.0), u(72.0), u(82.0));
    leaf3.add_color_stop_rgb(0.0, 0.655, 0.953, 0.816);
    leaf3.add_color_stop_rgb(0.38, 0.204, 0.827, 0.600);
    leaf3.add_color_stop_rgb(1.0, 0.020, 0.588, 0.412);
    cr.new_sub_path();
    cr.move_to(u(84.5), u(31.2));
    cr.curve_to(u(84.5), u(29.2), u(82.6), u(27.9), u(80.8), u(28.6));
    cr.curve_to(u(72.8), u(32.0), u(68.2), u(41.2), u(65.8), u(54.8));
    cr.line_to(u(65.8), u(82.5));
    cr.curve_to(u(65.8), u(83.7), u(67.3), u(84.1), u(67.9), u(83.1));
    cr.curve_to(u(72.0), u(73.5), u(76.8), u(66.8), u(82.9), u(63.6));
    cr.curve_to(u(83.9), u(63.1), u(84.5), u(62.0), u(84.5), u(60.9));
    cr.close_path();
    let _ = cr.set_source(&leaf3);
    let _ = cr.fill();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_rgb(data: &[u8], stride: usize, x: usize, y: usize) -> (u8, u8, u8) {
        let idx = y * stride + x * 4;
        if cfg!(target_endian = "little") {
            (data[idx + 2], data[idx + 1], data[idx])
        } else {
            (data[idx + 1], data[idx + 2], data[idx + 3])
        }
    }

    #[test]
    fn seltrans_logo_renders_obsidian_tile_and_ascending_folio_leaves() {
        let mut surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 128, 128)
            .expect("create image surface");
        {
            let cr = gtk::cairo::Context::new(&surface).expect("cairo context");
            draw_seltrans_logo(&cr, 128.0);
        }
        surface.flush();
        let stride = usize::try_from(surface.stride()).expect("stride");
        let data = surface.data().expect("surface data");
        assert!(data.iter().any(|&b| b != 0));

        // Obsidian background inside upper-left of tile (28, 28) is dark slate.
        let bg = pixel_rgb(&data, stride, 28, 28);
        assert!(bg.0 < 45 && bg.1 < 55 && bg.2 < 65, "bg={bg:?}");

        // Left open book page (45, 65) is crisp alabaster white.
        let left_page = pixel_rgb(&data, stride, 45, 65);
        assert!(
            left_page.0 > 225 && left_page.1 > 230 && left_page.2 > 235,
            "left_page={left_page:?}"
        );

        // Highest right ascending leaf (78, 46) is luminous mint-emerald.
        let top_leaf = pixel_rgb(&data, stride, 78, 46);
        assert!(
            top_leaf.1 > 180 && top_leaf.1 > top_leaf.0 + 60,
            "top_leaf={top_leaf:?}"
        );

        // Outer right base folio wing (96, 68) is sky-cyan.
        let base_leaf = pixel_rgb(&data, stride, 96, 68);
        assert!(
            base_leaf.2 > 180 && base_leaf.2 > base_leaf.0 + 100,
            "base_leaf={base_leaf:?}"
        );
    }
}
