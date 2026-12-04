//! Crisp vector geometric brand emblems for AI provider presets.
//!
//! Drawn directly with Cairo on `gtk::DrawingArea` so logos stay razor-sharp
//! at any HiDPI scale factor without external image assets or SVG loader deps.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use adw::gtk;
use adw::prelude::*;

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
