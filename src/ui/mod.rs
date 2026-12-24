mod dialogs;
mod github;
mod table;
mod update_dialog;
use crate::{
    app::{App, Dialog},
    config::Theme as Setting,
    logging::{number, size},
};
use eframe::egui::*;
use std::sync::atomic::Ordering;

mod theme;
use theme::*;
pub use theme::{setup, theme};
fn header(app: &mut App, ui: &mut Ui, c: Colors) {
    ui.horizontal(|ui| {
        ui.image((app.logo.id(), vec2(39., 39.)));
        ui.add_space(1.);
        ui.label(RichText::new("Shader Cache Cleaner").font(bold(21.)));
        ui.label(
            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                .size(12.)
                .color(c.muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(!app.cleaning(), |ui| {
                if secondary(ui, "Settings", "\u{e713}").clicked() {
                    app.open_settings();
                }
            });
            ui.add_enabled_ui(!app.busy(), |ui| {
                if secondary(ui, "Scan", "\u{e72c}").clicked() {
                    app.start(ui.ctx(), vec![], true);
                }
            });
        });
    });
}

fn dashboard(app: &mut App, ui: &mut Ui, c: Colors) {
    let scanned = app.last_scan.is_some();
    let total = if scanned {
        size(app.scan.total())
    } else {
        "—".into()
    };
    let count = if scanned {
        number(app.scan.files())
    } else {
        "—".into()
    };
    let metrics = [
        ("Cache on disk", total, "\u{eda2}", c.accent),
        ("Cache files", count, "\u{e8a5}", c.muted),
        (
            "Recovered this session",
            size(app.recovered),
            "\u{e73e}",
            c.muted,
        ),
    ];
    card(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 91.), Sense::hover());
        ui.interact(r, ui.id().with("summary"), Sense::hover())
            .on_hover_text(format!(
                "Windows file allocation. Logical cache size: {}",
                size(app.scan.logical())
            ));
        let painter = ui.painter();
        for (i, (label, value, symbol, tint)) in metrics.iter().enumerate() {
            let x = r.left() + r.width() / 3. * i as f32;
            if i > 0 {
                painter.vline(
                    x,
                    r.top() + 20. ..=r.bottom() - 20.,
                    Stroke::new(1_f32, c.line),
                );
            }
            let center = pos2(x + 41., r.center().y);
            painter.rect_filled(
                Rect::from_center_size(center, vec2(42., 42.)),
                7,
                tint.gamma_multiply(0.08),
            );
            painter.text(center, Align2::CENTER_CENTER, *symbol, icons(20.), *tint);
            painter.text(
                pos2(x + 76., r.top() + 19.),
                Align2::LEFT_TOP,
                *label,
                FontId::proportional(14.),
                c.muted,
            );
            painter.text(
                pos2(x + 76., r.top() + 37.),
                Align2::LEFT_TOP,
                value,
                bold(25.),
                c.text,
            );
        }
    });
    ui.add_space(1.);
    ui.horizontal(|ui| {
        let gpu = match app.gpus.first() {
            Some(g) => format!("{}    ·    Driver {}", g.name, g.driver),
            None if app.busy() => "Detecting graphics adapters…".into(),
            None => "GPU information unavailable".into(),
        };
        let extra = app.gpus.len().saturating_sub(1);
        ui.label(RichText::new("\u{e7f4}").font(icons(16.)).color(c.muted));
        let label = if extra > 0 {
            format!("{gpu}    +{extra}")
        } else {
            gpu
        };
        let w = (ui.available_width() - 175.).max(140.);
        if ui
            .allocate_ui_with_layout(vec2(w, 24.), Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    Label::new(RichText::new(label).color(c.muted))
                        .truncate()
                        .sense(Sense::click()),
                )
            })
            .inner
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("View all graphics adapters")
            .clicked()
        {
            app.dialog = Some(Dialog::Adapters);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "Last scan   {}",
                    app.last_scan.as_deref().unwrap_or("Never")
                ))
                .color(c.muted)
                .size(13.),
            );
        });
    });
}

fn footer(app: &mut App, ui: &mut Ui, c: Colors) {
    ui.horizontal(|ui| {
        if let Some(p) = app.progress() {
            ui.spinner();
            ui.allocate_ui_with_layout(
                vec2((ui.available_width() - 115.).max(120.), 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        Label::new(format!(
                            "{}   ·   {} entries",
                            p.operation.lock().unwrap_or_else(|e| e.into_inner()),
                            number(p.count.load(Ordering::Relaxed))
                        ))
                        .truncate(),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!p.stopped(), Button::new("Cancel").min_size(vec2(90., 36.)))
                    .clicked()
                {
                    p.cancel();
                }
            });
            return;
        }
        let selected = || app.scan.eligible(Some(&app.selected));
        let count = selected().count();
        let bytes = selected().map(|r| r.bytes).fold(0, u64::saturating_add);
        ui.label(RichText::new(format!("{count} selected")).font(bold(14.)));
        ui.label(RichText::new(format!("·   {}", size(bytes))).color(c.muted));
        if app.report.is_some() && ui.link("Results").clicked() {
            app.dialog = Some(Dialog::Results);
        }
        if !app.scan.log.lines.is_empty() && ui.link("Scan log").clicked() {
            app.dialog = Some(Dialog::ScanLog);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary(ui, "Clean Selected", count > 0).clicked() {
                app.confirm(app.scan.eligible(Some(&app.selected)).cloned().collect());
            }
            let ready = app.scan.rows.iter().any(|r| r.ready());
            if ui
                .add_enabled(ready, Button::new("Clean All").min_size(vec2(95., 36.)))
                .on_hover_text("Review all eligible caches. Other locations are scan only.")
                .clicked()
            {
                app.confirm(app.scan.eligible(None).cloned().collect());
            }
        });
    });
}

pub fn draw(app: &mut App, ctx: &Context) {
    let c = Colors::new(ctx.style().visuals.dark_mode);
    app.chrome.draw(ctx, app.logo.id(), c.bg, c.text, c.hover);
    CentralPanel::default()
        .frame(
            Frame::new()
                .fill(app.chrome.backdrop(c.bg))
                .inner_margin(Margin::symmetric(24, 20)),
        )
        .show(ctx, |ui| {
            header(app, ui, c);
            ui.add_space(10.);
            dashboard(app, ui, c);
            ui.add_space(7.);
            if let Some(message) = app.message.clone() {
                ui.horizontal(|ui| {
                    if ui.small_button("Dismiss").clicked() {
                        app.message = None;
                    }
                    ui.add(Label::new(RichText::new(&message).color(c.warn)).truncate())
                        .on_hover_text(message);
                });
            }
            ui.add_enabled_ui(!app.cleaning(), |ui| table::show(app, ui, c));
            ui.add_space(8.);
            footer(app, ui, c);
        });
    update_dialog::show(app, ctx, c);
    dialogs::show(app, ctx, c);
}
