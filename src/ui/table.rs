use super::*;
use crate::cache::Kind;

const HEIGHT: f32 = 57.;

struct Columns {
    name: f32,
    provider: f32,
    files: f32,
    bytes: f32,
    status: f32,
    actions: f32,
}
impl Columns {
    fn new(rect: Rect) -> Self {
        let right = rect.right();
        let space = (rect.width() - 767.).max(0.);
        let actions = right - 149.;
        let status = actions - 106. - space * 0.10;
        let bytes = status - 108. - space * 0.09;
        let files = bytes - 70. - space * 0.10;
        let provider = files - 92. - space * 0.11;
        Self {
            name: rect.left() + 52.,
            provider,
            files,
            bytes,
            status,
            actions,
        }
    }
}

fn icon_button(ui: &mut Ui, x: f32, y: f32, symbol: &str, tip: &str, c: Colors) -> bool {
    let rect = Rect::from_center_size(pos2(x, y), vec2(28., 29.));
    let response = ui.interact(rect, ui.id().with(symbol), Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 5, c.line);
    }
    let color = if response.hovered() {
        c.accent
    } else {
        c.muted
    };
    if symbol == "\u{e8b7}" {
        let points = [
            (-8., -6.),
            (-2., -6.),
            (0., -4.),
            (8., -4.),
            (8., 6.),
            (-8., 6.),
            (-8., -6.),
        ];
        ui.painter().add(Shape::line(
            points.map(|(a, b)| pos2(x + a, y + b)).to_vec(),
            Stroke::new(1.4_f32, color),
        ));
        ui.painter()
            .hline(x - 8. ..=x + 8., y - 1., Stroke::new(1.3_f32, color));
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            symbol,
            icons(15.),
            color,
        );
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

fn line(ui: &mut Ui, rect: Rect, label: &str, font: FontId, color: Color32, tooltip: &str) {
    let mut job = text::LayoutJob::simple_singleline(label.to_owned(), font, color);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - galley.size().y / 2.),
        galley,
        color,
    );
    ui.interact(rect, ui.next_auto_id(), Sense::hover())
        .on_hover_text(tooltip);
    ui.skip_ahead_auto_ids(1);
}

fn row(app: &mut App, ui: &mut Ui, c: Colors, i: usize, rect: Rect) -> bool {
    let row = &app.scan.rows[i];
    let col = Columns::new(rect);
    let y = rect.center().y;
    let mut checked = row.ready() && app.selected.contains(&row.spec.path);
    if ui.rect_contains_pointer(rect) || checked {
        ui.painter().rect_filled(
            rect,
            0,
            if checked {
                c.accent.gamma_multiply(0.08)
            } else {
                c.hover
            },
        );
    }
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, c.line));
    let mut changed = false;
    let check = Rect::from_center_size(pos2(rect.left() + 25., y), vec2(24., 28.));
    let response = ui.interact(
        check,
        ui.id().with("select"),
        if row.ready() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let square = Rect::from_center_size(check.center(), vec2(16., 16.));
    let border = if row.ready() {
        if response.hovered() || response.has_focus() {
            c.accent
        } else {
            c.muted
        }
    } else {
        c.line
    };
    let fill = if checked {
        c.primary
    } else if row.ready() && response.hovered() {
        c.hover
    } else {
        c.panel
    };
    ui.painter().rect(
        square,
        4,
        fill,
        Stroke::new(1_f32, if checked { c.primary } else { border }),
        StrokeKind::Inside,
    );
    if checked {
        let mid = square.center();
        ui.painter().add(Shape::line(
            vec![
                mid + vec2(-4., 0.),
                mid + vec2(-1., 3.),
                mid + vec2(4., -3.),
            ],
            Stroke::new(1.5_f32, Color32::WHITE),
        ));
    }
    if row.ready() && response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        checked = !checked;
        changed = true;
        if checked {
            app.selected.insert(row.spec.path.clone());
        } else {
            app.selected.remove(&row.spec.path);
        }
    }
    let w = col.provider - col.name - 14.;
    let path = row.spec.path.to_string_lossy();
    let name = Rect::from_min_size(pos2(col.name, y - 21.), vec2(w, 22.));
    line(ui, name, &row.spec.name, bold(14.), c.text, &row.spec.name);
    let mut path_string = path.to_string();
    if let Some(home) = std::env::var_os("USERPROFILE")
        && let Ok(relative) = row.spec.path.strip_prefix(home)
    {
        path_string = format!(r"~\{}", relative.display());
    }
    line(
        ui,
        name.translate(vec2(0., 19.)),
        &path_string,
        FontId::proportional(12.),
        c.muted,
        path.as_ref(),
    );
    let paint = ui.painter();
    paint.text(
        pos2(col.provider, y),
        Align2::LEFT_CENTER,
        row.spec.provider(),
        FontId::proportional(14.),
        c.text,
    );
    let data = row.id.is_some() && row.status != "Not scanned";
    let files = if data {
        number(row.files)
    } else {
        "—".into()
    };
    let bytes = if data { size(row.bytes) } else { "—".into() };
    paint.text(
        pos2(col.files, y),
        Align2::LEFT_CENTER,
        files,
        FontId::proportional(14.),
        c.text,
    );
    paint.text(
        pos2(col.bytes, y),
        Align2::LEFT_CENTER,
        bytes,
        bold(14.),
        c.text,
    );
    if data {
        ui.interact(
            Rect::from_min_size(pos2(col.bytes, y - 12.), vec2(col.status - col.bytes, 24.)),
            ui.id().with("bytes"),
            Sense::hover(),
        )
        .on_hover_text(format!(
            "{} on disk • {} logical",
            size(row.bytes),
            size(row.logical)
        ));
    }
    let tint = match row.status {
        "Ready" => c.good,
        "Empty" | "Not scanned" | "Scan only" => c.muted,
        _ => c.warn,
    };
    let galley = paint.layout_no_wrap(
        row.status.into(),
        FontId::proportional(12.5),
        if row.status == "Ready" { c.text } else { tint },
    );
    let badge = Rect::from_min_size(pos2(col.status, y - 12.), vec2(galley.size().x + 28., 24.));
    paint.circle_filled(pos2(col.status + 4., y), 2.75, tint);
    paint.galley(
        pos2(col.status + 14., y - galley.size().y / 2.),
        galley,
        tint,
    );
    if !row.note.is_empty() {
        ui.interact(badge, ui.id().with("note"), Sense::hover())
            .on_hover_text(&row.note);
    }
    let custom = if let Kind::Custom(n) = row.spec.kind {
        Some(n)
    } else {
        None
    };
    let edit = custom.is_some()
        && icon_button(
            ui,
            col.actions + 14.,
            y,
            "\u{e70f}",
            "Edit or remove custom cache",
            c,
        );
    let open = row.id.is_some()
        && icon_button(ui, col.actions + 47., y, "\u{e8b7}", "Open Cache Folder", c);
    let clean = ui
        .add_enabled_ui(row.ready(), |ui| {
            ui.put(
                Rect::from_min_size(pos2(col.actions + 68., y - 15.), vec2(63., 30.)),
                Button::new(RichText::new("Clean").font(bold(13.))).min_size(vec2(63., 30.)),
            )
        })
        .inner
        .clicked();
    if clean {
        app.confirm(vec![row.clone()]);
    } else if open {
        app.open(i);
    } else if edit {
        app.edit(custom);
    }
    changed
}

pub(super) fn show(app: &mut App, ui: &mut Ui, c: Colors) {
    let mut changed = false;
    let height = (ui.available_height() - 66.).max(140.);
    card(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal(|ui| {
            ui.set_height(61.);
            ui.add_space(17.);
            ui.label(RichText::new("Caches").font(bold(18.)));
            ui.label(RichText::new(app.scan.rows.len().to_string()).color(c.muted));
            ui.add_space(12.);
            if ui
                .link("Select All")
                .on_hover_text("Select all verified, eligible caches")
                .clicked()
            {
                for r in &app.scan.rows {
                    if r.ready() {
                        app.selected.insert(r.spec.path.clone());
                    }
                }
                changed = true;
            }
            if ui.link("Deselect All").clicked() {
                app.selected.clear();
                changed = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.);
                if secondary(ui, "Add Custom Cache", "\u{e710}").clicked() {
                    app.edit(None);
                }
            });
        });
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
        let col = Columns::new(head);
        let painter = ui.painter();
        painter.rect_filled(head, 0, c.bg);
        for y in [head.top(), head.bottom()] {
            painter.hline(head.x_range(), y, Stroke::new(1_f32, c.line));
        }
        for (x, name) in [
            (col.name, "Cache name"),
            (col.provider, "Provider"),
            (col.files, "Files"),
            (col.bytes, "Cache size"),
            (col.status, "Status"),
            (col.actions + 48., "Actions"),
        ] {
            painter.text(
                pos2(x, head.center().y),
                Align2::LEFT_CENTER,
                name,
                bold(13.),
                c.muted,
            );
        }
        let free = (height - 96.).max(HEIGHT);
        // Use whole visible rows at the two scroll limits.
        let visible = (free / HEIGHT).round().max(1.);
        let row_height = (free / visible).clamp(50., 64.);
        if app.scan.rows.is_empty() {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), free),
                Layout::centered_and_justified(Direction::TopDown),
                |ui| {
                    ui.label(
                        RichText::new(if app.busy() {
                            "Looking for shader caches…"
                        } else {
                            "No shader caches detected. Scan again or add a custom folder."
                        })
                        .color(c.muted),
                    );
                },
            );
        } else {
            ScrollArea::vertical()
                .max_height(free)
                .auto_shrink([false, false])
                .show_rows(ui, row_height, app.scan.rows.len(), |ui, range| {
                    for i in range {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), row_height),
                            Sense::hover(),
                        );
                        ui.push_id(i, |ui| {
                            changed |= row(app, ui, c, i, rect);
                        });
                    }
                });
        }
    });
    if changed && app.settings.remember {
        app.persist(app.portable);
    }
}
