//! Reusable building blocks: theme, amount display, status pills, data tables, charts.

use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use crate::money::{usd, usd_acct, Minor};
use crate::reports::{Cell, Drill, Report, RowKind};

pub const INK: Color32 = Color32::from_rgb(0x17, 0x16, 0x1d);
pub const INK_2: Color32 = Color32::from_rgb(0x24, 0x22, 0x2e);
pub const PAPER: Color32 = Color32::from_rgb(0xf6, 0xf4, 0xf0);
pub const CARD: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const LINE: Color32 = Color32::from_rgb(0xe4, 0xe0, 0xd8);
pub const MUTED: Color32 = Color32::from_rgb(0x74, 0x70, 0x7e);
pub const TEXT: Color32 = Color32::from_rgb(0x22, 0x20, 0x2a);
pub const PLUM: Color32 = Color32::from_rgb(0x6e, 0x35, 0x8f);
pub const PLUM_SOFT: Color32 = Color32::from_rgb(0xf1, 0xe8, 0xf6);
pub const TEAL: Color32 = Color32::from_rgb(0x0f, 0x7f, 0x69);
pub const TEAL_SOFT: Color32 = Color32::from_rgb(0xe2, 0xf3, 0xee);
pub const RED: Color32 = Color32::from_rgb(0xb8, 0x3a, 0x33);
pub const RED_SOFT: Color32 = Color32::from_rgb(0xfa, 0xe6, 0xe3);
pub const AMBER: Color32 = Color32::from_rgb(0xa8, 0x6a, 0x12);
pub const AMBER_SOFT: Color32 = Color32::from_rgb(0xfb, 0xf0, 0xdc);
pub const BLUE: Color32 = Color32::from_rgb(0x2f, 0x5d, 0xa8);
pub const BLUE_SOFT: Color32 = Color32::from_rgb(0xe5, 0xed, 0xf8);
pub const GREY_SOFT: Color32 = Color32::from_rgb(0xee, 0xec, 0xe8);
pub const CORAL: Color32 = Color32::from_rgb(0xd9, 0x6c, 0x4f);
pub const SERIES: [Color32; 7] = [PLUM, TEAL, CORAL, BLUE, AMBER, Color32::from_rgb(0x8a, 0x86, 0x96), Color32::from_rgb(0x4d, 0x9a, 0xb5)];

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.panel_fill = PAPER;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(0xfb, 0xfa, 0xf8);
    v.faint_bg_color = Color32::from_rgb(0xf8, 0xf6, 0xf2);
    v.selection.bg_fill = PLUM_SOFT;
    v.selection.stroke = Stroke::new(1.0, PLUM);
    v.hyperlink_color = PLUM;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0xef, 0xec, 0xe6);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xef, 0xec, 0xe6);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xe6, 0xdf, 0xec);
    v.widgets.active.weak_bg_fill = PLUM_SOFT;
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, LINE);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(22.0));
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(12.5));
    });
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
        .show(ui, add)
        .inner
}

pub fn section_title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(15.0).strong().color(TEXT));
}

pub fn muted(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s.into()).color(MUTED).size(12.0));
}

pub fn amount_text(v: Minor) -> RichText {
    let t = RichText::new(usd_acct(v)).monospace();
    if v < 0 { t.color(RED) } else { t.color(TEXT) }
}

pub fn amount(ui: &mut Ui, v: Minor) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(amount_text(v));
    });
}

pub fn amount_opt(ui: &mut Ui, v: Minor) {
    if v == 0 {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new("—").color(MUTED));
        });
    } else {
        amount(ui, v);
    }
}

pub fn status_colors(s: &str) -> (Color32, Color32) {
    let l = s.to_lowercase();
    if l.contains("overdue") || l.contains("reject") || l.contains("dead") || l.contains("fail") || l.contains("locked") || l.contains("fail") {
        (RED, RED_SOFT)
    } else if l.contains("pending") || l.contains("partial") || l.contains("closing") || l.contains("unreviewed") || l.contains("draft") || l.contains("scheduled") {
        (AMBER, AMBER_SOFT)
    } else if l.contains("paid") || l.contains("posted") || l.contains("processed") || l.contains("matched") || l.contains("open") || l.contains("approved") || l.contains("reimbursed") || l.contains("pass") || l.contains("in service") || l.contains("categorized") {
        (TEAL, TEAL_SOFT)
    } else if l.contains("sent") || l.contains("closed") || l.contains("transfer") {
        (BLUE, BLUE_SOFT)
    } else {
        (MUTED, GREY_SOFT)
    }
}

pub fn pill(ui: &mut Ui, s: &str) {
    let (fg, bg) = status_colors(s);
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(s).color(fg).size(11.5).strong());
        });
}

pub fn primary_button(ui: &mut Ui, s: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(s).color(Color32::WHITE).strong()).fill(PLUM).corner_radius(CornerRadius::same(6)))
}

pub fn danger_button(ui: &mut Ui, s: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(s).color(RED)).fill(RED_SOFT).corner_radius(CornerRadius::same(6)))
}

/// A summary card with a label, big amount and caption.
pub fn stat_card(ui: &mut Ui, width: f32, label: &str, value: Minor, caption: &str, accent: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 84.0), Sense::click());
    let p = ui.painter_at(rect);
    let hovered = resp.hovered();
    p.rect_filled(rect, CornerRadius::same(10), CARD);
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, if hovered { accent } else { LINE }), StrokeKind::Inside);
    p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, 14.0), Vec2::new(3.0, 22.0)), CornerRadius::same(2), accent);
    p.text(rect.min + Vec2::new(14.0, 12.0), Align2::LEFT_TOP, label, FontId::proportional(12.0), MUTED);
    let s = usd(value);
    let size = if s.len() > 13 { 18.0 } else { 21.0 };
    p.text(rect.min + Vec2::new(14.0, 32.0), Align2::LEFT_TOP, s, FontId::proportional(size), if value < 0 { RED } else { TEXT });
    p.text(rect.min + Vec2::new(14.0, 62.0), Align2::LEFT_TOP, caption, FontId::proportional(11.0), MUTED);
    resp
}

/// Generic financial report table. Returns a drill-down the user clicked, if any.
pub fn report_table(ui: &mut Ui, r: &Report, id: &str, max_height: f32) -> Option<Drill> {
    let mut clicked = None;
    let ncols = r.columns.len();
    if ncols == 0 {
        muted(ui, "Nothing to show.");
        return None;
    }
    let money_cols: Vec<bool> = (0..ncols).map(|c| r.rows.iter().any(|row| matches!(row.cells.get(c), Some(Cell::Money(_))))).collect();
    // Share the width between the columns so wide reports stay on screen.
    let spacing = ui.spacing().item_spacing.x;
    let avail = ui.available_width() - spacing * ncols as f32 - 4.0;
    let each = if ncols > 1 { ((avail - 220.0) / (ncols - 1) as f32).clamp(74.0, 125.0) } else { 120.0 };
    let mut tb = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(max_height)
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::remainder().at_least(220.0).clip(true));
    for c in 1..ncols {
        tb = tb.column(if money_cols[c] { Column::initial(each).at_least(70.0) } else { Column::initial(each + 5.0).at_least(60.0).clip(true) });
    }
    tb.header(24.0, |mut h| {
        for (i, c) in r.columns.iter().enumerate() {
            h.col(|ui| {
                if money_cols[i] && i > 0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(c).strong().color(MUTED).size(12.0)));
                } else {
                    ui.label(RichText::new(c).strong().color(MUTED).size(12.0));
                }
            });
        }
    })
    .body(|body| {
        body.rows(22.0, r.rows.len(), |mut row| {
            let rr = &r.rows[row.index()];
            let strong = matches!(rr.kind, RowKind::Section | RowKind::Subtotal | RowKind::Total);
            for (i, cell) in rr.cells.iter().enumerate() {
                row.col(|ui| {
                    if rr.kind == RowKind::Total {
                        ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().top(), Stroke::new(1.0, MUTED));
                    }
                    match cell {
                        Cell::Money(m) => {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut t = amount_text(*m);
                                if strong {
                                    t = t.strong();
                                }
                                let resp = ui.add(egui::Label::new(t).sense(if rr.drill != Drill::None { Sense::click() } else { Sense::hover() }));
                                if resp.clicked() {
                                    clicked = Some(rr.drill);
                                }
                            });
                        }
                        Cell::Text(t) => {
                            if i == 0 {
                                ui.add_space(rr.indent as f32 * 14.0);
                            }
                            let mut txt = RichText::new(t);
                            if strong {
                                txt = txt.strong();
                            }
                            if rr.kind == RowKind::Section {
                                txt = txt.color(PLUM);
                            }
                            if i == 0 && rr.drill != Drill::None {
                                if ui.link(txt).on_hover_text("Open the transactions behind this line").clicked() {
                                    clicked = Some(rr.drill);
                                }
                            } else if i == 1 && matches!(rr.drill, Drill::Entry(_)) && t.starts_with("JE-") {
                                if ui.link(txt).clicked() {
                                    clicked = Some(rr.drill);
                                }
                            } else {
                                ui.label(txt);
                            }
                        }
                        Cell::Empty => {}
                    }
                });
            }
        });
    });
    clicked
}

pub fn checks(ui: &mut Ui, r: &Report) {
    for (c, ok) in &r.checks {
        ui.horizontal(|ui| {
            pill(ui, if *ok { "PASS" } else { "FAIL" });
            ui.label(RichText::new(c).size(12.0).color(if *ok { MUTED } else { RED }));
        });
    }
    for n in &r.notes {
        muted(ui, n.clone());
    }
}

// ───────────── charts (f32 is used for drawing only) ─────────────

fn nice_max(v: f32) -> f32 {
    if v <= 0.0 {
        return 1.0;
    }
    let mag = 10f32.powf(v.log10().floor());
    let n = v / mag;
    let step = if n <= 1.0 { 1.0 } else if n <= 2.0 { 2.0 } else if n <= 5.0 { 5.0 } else { 10.0 };
    step * mag
}

pub fn short_money(v: f32) -> String {
    let a = v.abs();
    let s = if a >= 1_000_000.0 { format!("${:.1}M", a / 1_000_000.0) } else if a >= 1_000.0 { format!("${:.0}k", a / 1_000.0) } else { format!("${a:.0}") };
    if v < 0.0 { format!("-{s}") } else { s }
}

fn legend(ui: &mut Ui, series: &[(&str, Color32)]) {
    ui.horizontal(|ui| {
        for (name, c) in series {
            let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(2), *c);
            ui.label(RichText::new(*name).size(11.0).color(MUTED));
            ui.add_space(6.0);
        }
    });
}

/// Grouped bars (supports negatives). values[s][i].
pub fn bar_chart(ui: &mut Ui, labels: &[String], series: &[(&str, Color32, Vec<f32>)], height: f32) {
    legend(ui, &series.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + Vec2::new(48.0, 6.0), rect.max - Vec2::new(4.0, 18.0));
    let maxv = nice_max(series.iter().flat_map(|s| s.2.iter()).fold(0f32, |a, b| a.max(*b)));
    let minv = -nice_max(-series.iter().flat_map(|s| s.2.iter()).fold(0f32, |a, b| a.min(*b))).min(0.0).max(0.0) ;
    let minv = if series.iter().flat_map(|s| s.2.iter()).any(|v| *v < 0.0) { -nice_max(-series.iter().flat_map(|s| s.2.iter()).fold(0f32, |a, b| a.min(*b))) } else { minv };
    let y = |v: f32| plot.bottom() - (v - minv) / (maxv - minv) * plot.height();
    for k in 0..=4 {
        let v = minv + (maxv - minv) * k as f32 / 4.0;
        p.hline(plot.x_range(), y(v), Stroke::new(1.0, if v == 0.0 { MUTED } else { LINE }));
        p.text(Pos2::new(plot.left() - 6.0, y(v)), Align2::RIGHT_CENTER, short_money(v), FontId::proportional(10.0), MUTED);
    }
    let n = labels.len().max(1);
    let group = plot.width() / n as f32;
    let bw = (group * 0.7 / series.len().max(1) as f32).min(18.0);
    let mut hover_i = None;
    if let Some(pos) = resp.hover_pos() {
        if plot.contains(pos) {
            hover_i = Some(((pos.x - plot.left()) / group) as usize);
        }
    }
    for (i, l) in labels.iter().enumerate() {
        let gx = plot.left() + group * i as f32 + group / 2.0;
        if hover_i == Some(i) {
            p.rect_filled(Rect::from_x_y_ranges(gx - group / 2.0..=gx + group / 2.0, plot.y_range()), CornerRadius::ZERO, Color32::from_black_alpha(8));
        }
        let total_w = bw * series.len() as f32;
        for (s, (_, c, vals)) in series.iter().enumerate() {
            let v = *vals.get(i).unwrap_or(&0.0);
            let x0 = gx - total_w / 2.0 + bw * s as f32;
            let (a, b) = (y(v.max(0.0)), y(v.min(0.0)));
            p.rect_filled(Rect::from_x_y_ranges(x0..=x0 + bw - 2.0, a.min(b)..=a.max(b).max(a.min(b) + 1.0)), CornerRadius::same(2), *c);
        }
        p.text(Pos2::new(gx, plot.bottom() + 3.0), Align2::CENTER_TOP, l, FontId::proportional(10.0), MUTED);
    }
    if let Some(i) = hover_i.filter(|i| *i < labels.len()) {
        let txt: Vec<String> = series.iter().map(|(n, _, v)| format!("{n}: {}", short_money(*v.get(i).unwrap_or(&0.0)))).collect();
        resp.on_hover_text(format!("{}\n{}", labels[i], txt.join("\n")));
    }
}

pub fn line_chart(ui: &mut Ui, labels: &[String], series: &[(&str, Color32, Vec<f32>)], height: f32, dashed_from: Option<usize>) {
    legend(ui, &series.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + Vec2::new(48.0, 6.0), rect.max - Vec2::new(8.0, 18.0));
    let all: Vec<f32> = series.iter().flat_map(|s| s.2.iter().copied()).collect();
    let maxv = nice_max(all.iter().fold(0f32, |a, b| a.max(*b)));
    let minv = if all.iter().any(|v| *v < 0.0) { -nice_max(-all.iter().fold(0f32, |a, b| a.min(*b))) } else { 0.0 };
    let y = |v: f32| plot.bottom() - (v - minv) / (maxv - minv) * plot.height();
    for k in 0..=4 {
        let v = minv + (maxv - minv) * k as f32 / 4.0;
        p.hline(plot.x_range(), y(v), Stroke::new(1.0, if v == 0.0 { MUTED } else { LINE }));
        p.text(Pos2::new(plot.left() - 6.0, y(v)), Align2::RIGHT_CENTER, short_money(v), FontId::proportional(10.0), MUTED);
    }
    let n = labels.len().max(2);
    let x = |i: usize| plot.left() + plot.width() * i as f32 / (n - 1) as f32;
    for (i, l) in labels.iter().enumerate() {
        if labels.len() <= 14 || i % 2 == 0 {
            p.text(Pos2::new(x(i), plot.bottom() + 3.0), Align2::CENTER_TOP, l, FontId::proportional(10.0), MUTED);
        }
    }
    if let Some(df) = dashed_from {
        if df < labels.len() {
            p.rect_filled(Rect::from_x_y_ranges(x(df)..=plot.right(), plot.y_range()), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(110, 53, 143, 12));
            p.text(Pos2::new(x(df) + 4.0, plot.top() + 2.0), Align2::LEFT_TOP, "PROJECTED", FontId::proportional(10.0), PLUM);
        }
    }
    for (_, c, vals) in series {
        let pts: Vec<Pos2> = vals.iter().enumerate().map(|(i, v)| Pos2::new(x(i), y(*v))).collect();
        for (i, w) in pts.windows(2).enumerate() {
            let dashed = dashed_from.is_some_and(|d| i + 1 > d);
            if dashed {
                let segs = 6;
                for k in (0..segs).step_by(2) {
                    let a = w[0] + (w[1] - w[0]) * (k as f32 / segs as f32);
                    let b = w[0] + (w[1] - w[0]) * ((k + 1) as f32 / segs as f32);
                    p.line_segment([a, b], Stroke::new(2.0, *c));
                }
            } else {
                p.line_segment([w[0], w[1]], Stroke::new(2.0, *c));
            }
        }
        for pt in &pts {
            p.circle_filled(*pt, 2.5, *c);
        }
    }
    if let Some(pos) = resp.hover_pos() {
        if plot.contains(pos) && !labels.is_empty() {
            let i = (((pos.x - plot.left()) / plot.width()) * (n - 1) as f32).round() as usize;
            if i < labels.len() {
                p.vline(x(i), plot.y_range(), Stroke::new(1.0, MUTED));
                let txt: Vec<String> = series.iter().map(|(nm, _, v)| format!("{nm}: {}", short_money(*v.get(i).unwrap_or(&0.0)))).collect();
                resp.on_hover_text(format!("{}\n{}", labels[i], txt.join("\n")));
            }
        }
    }
}

/// Horizontal share bars.
pub fn breakdown(ui: &mut Ui, items: &[(String, Minor)]) {
    let total: Minor = items.iter().map(|x| x.1.max(0)).sum();
    for (i, (label, v)) in items.iter().enumerate() {
        let share = if total > 0 { (*v).max(0) as f32 / total as f32 } else { 0.0 };
        ui.horizontal(|ui| {
            ui.add_sized([150.0, 18.0], egui::Label::new(RichText::new(label).size(12.0)).truncate());
            let w = (ui.available_width() - 150.0).max(60.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 12.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(4), GREY_SOFT);
            let mut f = r;
            f.set_width(r.width() * share);
            ui.painter().rect_filled(f, CornerRadius::same(4), SERIES[i % SERIES.len()]);
            ui.label(RichText::new(format!("{} · {:.0}%", usd(*v), share * 100.0)).size(11.5).monospace().color(MUTED));
        });
    }
    if items.is_empty() {
        muted(ui, "No activity in this period.");
    }
}

/// Simple data table for lists. `cols`: (header, width, right-aligned). Rows drawn via callback.
pub fn list_table(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, cols: &[(&str, f32, bool)], nrows: usize, max_height: f32, mut row: impl FnMut(usize, usize, &mut Ui)) {
    // Fit the fixed columns into the space we have, so tables never run off the right edge.
    let spacing = ui.spacing().item_spacing.x;
    let has_rem = cols.last().is_some_and(|c| c.1 <= 0.0);
    let fixed: f32 = cols.iter().map(|c| c.1.max(0.0)).sum::<f32>() + if has_rem { 90.0 } else { 0.0 };
    let avail = ui.available_width() - spacing * cols.len() as f32 - 4.0;
    let scale = if fixed > avail && fixed > 0.0 { (avail / fixed).max(0.4) } else { 1.0 };
    let mut tb = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .max_scroll_height(max_height)
        .cell_layout(Layout::left_to_right(Align::Center));
    for (i, (_, w, _)) in cols.iter().enumerate() {
        tb = tb.column(if i + 1 == cols.len() && *w <= 0.0 { Column::remainder().at_least(60.0).clip(true) } else { Column::initial((w.abs() * scale).max(36.0)).at_least(30.0).clip(true) });
    }
    tb.header(24.0, |mut h| {
        for (name, _, right) in cols {
            h.col(|ui| {
                let t = RichText::new(*name).strong().color(MUTED).size(12.0);
                if *right {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(t));
                } else {
                    ui.label(t);
                }
            });
        }
    })
    .body(|body| {
        body.rows(24.0, nrows, |mut r| {
            let i = r.index();
            for c in 0..cols.len() {
                r.col(|ui| row(i, c, ui));
            }
        });
    });
    if nrows == 0 {
        muted(ui, "Nothing here yet.");
    }
}
