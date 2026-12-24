use super::*;
use crate::{
    cache::Kind,
    config::{RowKey, RowSource, SortOrder, TableOrder},
    scanner::Row,
};
use std::{cmp::Reverse, collections::HashMap, sync::Arc};

const HEIGHT: f32 = 57.;

impl SortOrder {
    const OPTIONS: [(Self, &'static str); 8] = [
        (Self::SizeLargest, "Size: largest first"),
        (Self::SizeSmallest, "Size: smallest first"),
        (Self::NameAscending, "Name: A–Z"),
        (Self::NameDescending, "Name: Z–A"),
        (Self::FilesMost, "Files: most first"),
        (Self::FilesFewest, "Files: fewest first"),
        (Self::Provider, "Provider: A–Z"),
        (Self::Discovery, "Discovery order"),
    ];

    fn label(self) -> &'static str {
        match self {
            Self::SizeLargest => "Size ↓",
            Self::SizeSmallest => "Size ↑",
            Self::NameAscending => "Name A–Z",
            Self::NameDescending => "Name Z–A",
            Self::FilesMost => "Files ↓",
            Self::FilesFewest => "Files ↑",
            Self::Provider => "Provider",
            Self::Discovery => "Discovery",
        }
    }
}

fn measured(row: &Row) -> bool {
    row.id.is_some() && row.status != "Not scanned"
}

fn source(row: &Row) -> RowSource {
    match row.spec.kind {
        Kind::Steam => RowSource::Steam,
        Kind::Custom(index) => RowSource::Custom(index),
        _ => RowSource::BuiltIn,
    }
}

fn matches_order(rows: &[Row], indices: &[usize], order: &[RowKey]) -> bool {
    indices.len() == order.len()
        && indices
            .iter()
            .zip(order)
            .all(|(&i, key)| rows[i].spec.path == key.path && source(&rows[i]) == key.source)
}

fn ordered_rows(rows: &[Row], order: SortOrder, previous: &[RowKey], hold: bool) -> Vec<usize> {
    // Sort only the visible index mapping. Row identities, scan snapshots and
    // cleanup order remain tied to the original inventory.
    if order == SortOrder::Discovery && !hold {
        return (0..rows.len()).collect();
    }
    let mut indices = Vec::with_capacity(rows.len());
    if previous.is_empty() {
        indices.extend(0..rows.len());
    } else {
        let positions: HashMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| ((row.spec.path.as_path(), source(row)), i))
            .collect();
        let mut included = vec![false; rows.len()];
        for key in previous {
            if let Some(&i) = positions.get(&(key.path.as_path(), key.source))
                && !included[i]
            {
                indices.push(i);
                included[i] = true;
            }
        }
        indices.extend((0..rows.len()).filter(|&i| !included[i]));
    }
    if hold {
        return indices;
    }
    let metric = |i: usize, value: fn(&Row) -> u64| {
        let row = &rows[i];
        let known = measured(row);
        (!known, if known { value(row) } else { 0 })
    };
    match order {
        SortOrder::SizeLargest => indices.sort_by_key(|&i| {
            let (unknown, size) = metric(i, |r| r.bytes);
            (unknown, Reverse(size))
        }),
        SortOrder::SizeSmallest => indices.sort_by_key(|&i| metric(i, |r| r.bytes)),
        SortOrder::NameAscending => {
            indices.sort_by_cached_key(|&i| rows[i].spec.name.to_lowercase())
        }
        SortOrder::NameDescending => {
            indices.sort_by_cached_key(|&i| Reverse(rows[i].spec.name.to_lowercase()))
        }
        SortOrder::FilesMost => indices.sort_by_key(|&i| {
            let (unknown, files) = metric(i, |r| r.files);
            (unknown, Reverse(files))
        }),
        SortOrder::FilesFewest => indices.sort_by_key(|&i| metric(i, |r| r.files)),
        SortOrder::Provider => indices.sort_by_key(|&i| rows[i].spec.provider()),
        SortOrder::Discovery => {}
    }
    indices
}

fn sort_menu(ui: &mut Ui, order: &mut SortOrder) -> Response {
    ComboBox::from_id_salt("cache-sort")
        .selected_text(format!("Sort: {}", order.label()))
        .width(118.)
        .show_ui(ui, |ui| {
            for (option, label) in SortOrder::OPTIONS {
                ui.selectable_value(order, option, label);
            }
        })
        .response
        .on_hover_text("Change the cache display order")
}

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

fn scan_progress(ui: &mut Ui, c: Colors, col: &Columns, y: f32, entries: u64) {
    let width = col.actions - col.status - 12.;
    let label = format!("{} entries", number(entries));
    let caption = Rect::from_min_size(pos2(col.status, y - 13.), vec2(width, 17.));
    line(
        ui,
        caption,
        &label,
        FontId::proportional(12.),
        c.text,
        "Directory entries visited so far",
    );
    let track = Rect::from_min_size(pos2(col.status, y + 7.), vec2(width, 5.));
    ui.painter().rect_filled(track, 2, c.line);
    // A recursive walk discovers its total as it goes. Show activity and an
    // actual entry count without walking the folder twice for a percentage.
    let phase = ui.input(|input| (input.time / 1.25).fract()) as f32;
    let segment = width * 0.32;
    let left = track.left() - segment + phase * (width + segment);
    let active = Rect::from_min_size(pos2(left, track.top()), vec2(segment, track.height()))
        .intersect(track);
    if active.is_positive() {
        ui.painter().rect_filled(active, 2, c.primary);
    }
}

fn row(app: &mut App, ui: &mut Ui, c: Colors, i: usize, rect: Rect, scanning: Option<u64>) {
    let row = &app.visible_rows()[i];
    let col = Columns::new(rect);
    let y = rect.center().y;
    let checked = row.ready() && app.selected.contains(&row.spec.path);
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
    let selection = (row.ready() && response.on_hover_cursor(CursorIcon::PointingHand).clicked())
        .then(|| row.spec.path.clone());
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
    let data = measured(row);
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
    if let Some(entries) = scanning {
        scan_progress(ui, c, &col, y, entries);
    } else {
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
        let badge =
            Rect::from_min_size(pos2(col.status, y - 12.), vec2(galley.size().x + 28., 24.));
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
    }
    let custom = if let Kind::Custom(n) = row.spec.kind {
        Some(n)
    } else {
        None
    };
    let edit = custom.is_some()
        && ui
            .add_enabled_ui(!app.busy(), |ui| {
                icon_button(
                    ui,
                    col.actions + 14.,
                    y,
                    "\u{e70f}",
                    "Edit or remove custom cache",
                    c,
                )
            })
            .inner;
    let open = row.id.is_some()
        && icon_button(ui, col.actions + 47., y, "\u{e8b7}", "Open Cache Folder", c);
    let clean = ui
        .add_enabled_ui(row.ready() && !app.busy(), |ui| {
            ui.put(
                Rect::from_min_size(pos2(col.actions + 68., y - 15.), vec2(63., 30.)),
                Button::new(RichText::new("Clean").font(bold(13.))).min_size(vec2(63., 30.)),
            )
        })
        .inner
        .clicked();
    if clean {
        let target = row.clone();
        app.confirm(vec![target]);
    } else if open {
        app.open(i);
    } else if edit {
        app.edit(custom);
    }
    if let Some(path) = selection {
        if checked {
            app.selected.remove(&path);
        } else {
            app.selected.insert(path);
        }
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui, c: Colors) {
    let sort_id = Id::new("cache-sort-order");
    let previous_order = ui
        .data(|data| data.get_temp::<SortOrder>(sort_id))
        .unwrap_or(app.settings.table_order.sort);
    let mut order = previous_order;
    let display_id = Id::new("cache-row-display-order");
    let previous = ui.data(|data| data.get_temp::<Arc<Vec<RowKey>>>(display_id));
    let scanning = app.progress().and_then(|p| p.scanning_cache());
    let height = (ui.available_height() - 66.).max(140.);
    card(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal(|ui| {
            ui.set_height(61.);
            ui.add_space(17.);
            ui.label(RichText::new("Caches").font(bold(18.)));
            ui.label(RichText::new(app.visible_rows().len().to_string()).color(c.muted));
            ui.add_space(12.);
            if ui
                .link("Select All")
                .on_hover_text("Select all verified, eligible caches")
                .clicked()
            {
                let paths: Vec<_> = app
                    .visible_rows()
                    .iter()
                    .filter(|r| r.ready())
                    .map(|r| r.spec.path.clone())
                    .collect();
                app.selected.extend(paths);
            }
            if ui.link("Deselect All").clicked() {
                app.selected.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.);
                if ui
                    .add_enabled_ui(!app.busy(), |ui| {
                        secondary(ui, "Add Custom Cache", "\u{e710}")
                    })
                    .inner
                    .clicked()
                {
                    app.edit(None);
                }
                sort_menu(ui, &mut order);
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
        if app.visible_rows().is_empty() {
            if !app.busy() {
                ui.data_mut(|data| data.remove::<Arc<Vec<RowKey>>>(display_id));
            }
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
            let previous = previous
                .as_deref()
                .map_or(app.settings.table_order.rows.as_slice(), Vec::as_slice);
            let rows = app.visible_rows();
            let measured = !app.busy() && app.last_scan.is_some();
            let indices = ordered_rows(rows, order, previous, !measured && order == previous_order);
            let changed = !matches_order(rows, &indices, previous);
            let saved = &app.settings.table_order;
            let save =
                measured && (order != saved.sort || !matches_order(rows, &indices, &saved.rows));
            if changed || save {
                let keys: Vec<_> = indices
                    .iter()
                    .map(|&i| RowKey {
                        path: rows[i].spec.path.clone(),
                        source: source(&rows[i]),
                    })
                    .collect();
                if save {
                    app.remember_table_order(TableOrder {
                        sort: order,
                        rows: keys.clone(),
                    });
                }
                ui.data_mut(|data| data.insert_temp(display_id, Arc::new(keys)));
            }
            let mut scroll = ScrollArea::vertical()
                .max_height(free)
                .auto_shrink([false, false]);
            if order != previous_order {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, row_height, indices.len(), |ui, range| {
                for visible in range {
                    let i = indices[visible];
                    let entries = scanning.as_ref().and_then(|(path, entries)| {
                        (path == &app.visible_rows()[i].spec.path).then_some(*entries)
                    });
                    let (rect, _) = ui.allocate_exact_size(
                        vec2(ui.available_width(), row_height),
                        Sense::hover(),
                    );
                    ui.push_id(i, |ui| {
                        row(app, ui, c, i, rect, entries);
                    });
                }
            });
        }
    });
    ui.data_mut(|data| data.insert_temp(sort_id, order));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::Spec;

    #[test]
    fn sorting_keeps_inventory_indices_and_unknown_sizes_last() {
        let dir = tempfile::tempdir().unwrap();
        let id = crate::safety::pin(dir.path()).unwrap().id;
        let row = |name: &str, kind: Kind, bytes, files, status, known| {
            let mut row = Row::new(Spec {
                name: name.into(),
                path: dir.path().join(name),
                kind,
            });
            row.bytes = bytes;
            row.files = files;
            row.status = status;
            row.id = if known { Some(id) } else { None };
            row
        };
        let rows = vec![
            row("zulu", Kind::Steam, 100, 2, "Scan only", true),
            row("alpha", Kind::Driver("AMD"), 500, 1, "Scan only", true),
            row("Beta", Kind::Custom(0), 500, 5, "Scan only", true),
            row("Unmeasured", Kind::Steam, 0, 0, "Not scanned", true),
            row("Empty", Kind::Driver("Intel"), 0, 0, "Empty", true),
            row("Missing", Kind::Custom(1), 0, 0, "Missing", false),
        ];
        assert_eq!(
            ordered_rows(&rows, SortOrder::default(), &[], false),
            [1, 2, 0, 4, 3, 5]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::SizeSmallest, &[], false),
            [4, 0, 1, 2, 3, 5]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::FilesMost, &[], false),
            [2, 0, 1, 4, 3, 5]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::FilesFewest, &[], false),
            [4, 1, 0, 2, 3, 5]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::NameAscending, &[], false),
            [1, 2, 4, 5, 3, 0]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::NameDescending, &[], false),
            [0, 3, 5, 4, 2, 1]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::Provider, &[], false),
            [1, 2, 5, 4, 0, 3]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::Discovery, &[], false),
            [0, 1, 2, 3, 4, 5]
        );
        assert_eq!(rows[0].spec.name, "zulu");
        assert_eq!(rows[2].spec.path, dir.path().join("Beta"));
    }

    #[test]
    fn scan_keeps_existing_positions_until_new_sizes_are_ready() {
        let dir = tempfile::tempdir().unwrap();
        let id = crate::safety::pin(dir.path()).unwrap().id;
        let make = |name: &str, bytes| {
            let mut row = Row::new(Spec {
                name: name.into(),
                path: dir.path().join(name),
                kind: Kind::Steam,
            });
            row.id = Some(id);
            row.status = "Scan only";
            row.bytes = bytes;
            row
        };
        let mut rows = [make("B", 400), make("New", 300), make("A", 200)];
        let previous = [
            RowKey {
                path: dir.path().join("A"),
                source: RowSource::Steam,
            },
            RowKey {
                path: dir.path().join("B"),
                source: RowSource::Steam,
            },
        ];
        assert_eq!(
            ordered_rows(&rows, SortOrder::SizeLargest, &previous, true),
            [2, 0, 1]
        );
        assert_eq!(
            ordered_rows(&rows, SortOrder::SizeLargest, &previous, false),
            [0, 1, 2]
        );
        rows[0].bytes = 200;
        rows[1].bytes = 100;
        assert_eq!(
            ordered_rows(&rows, SortOrder::SizeLargest, &previous, false),
            [2, 0, 1]
        );
    }

    #[test]
    fn reopened_table_keeps_the_second_largest_row_in_place_until_measurement() {
        let make = |name: &str| {
            Row::new(Spec {
                name: name.into(),
                path: name.into(),
                kind: Kind::Custom(0),
            })
        };
        let discovered = [make("Small"), make("Largest"), make("Second")];
        let saved = TableOrder {
            sort: SortOrder::SizeLargest,
            rows: ["Largest", "Second", "Small"]
                .into_iter()
                .map(|path| RowKey {
                    path: path.into(),
                    source: RowSource::Custom(0),
                })
                .collect(),
        };
        let reloaded: TableOrder =
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(
            ordered_rows(&discovered, reloaded.sort, &reloaded.rows, true),
            [1, 2, 0]
        );
    }

    #[test]
    fn sort_button_selects_smallest_first() {
        let ctx = Context::default();
        setup(&ctx);
        let order = std::cell::Cell::new(SortOrder::default());
        let button = std::cell::Cell::new(Rect::NOTHING);
        let run = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 400.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let mut selected = order.get();
                        button.set(sort_menu(ui, &mut selected).rect);
                        order.set(selected);
                    });
                },
            )
        };
        let click = |point: Pos2, pressed| Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = run(vec![]);
        let _ = run(vec![]);
        let point = button.get().center();
        let _ = run(vec![Event::PointerMoved(point), click(point, true)]);
        let _ = run(vec![click(point, false)]);
        let output = run(vec![]);
        fn option_position(shape: &epaint::Shape) -> Option<Pos2> {
            match shape {
                epaint::Shape::Text(text) if text.galley.job.text == "Size: smallest first" => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                epaint::Shape::Vec(shapes) => shapes.iter().find_map(option_position),
                _ => None,
            }
        }
        let point = output
            .shapes
            .iter()
            .find_map(|shape| option_position(&shape.shape))
            .expect("sort dropdown displays size options");
        let _ = run(vec![Event::PointerMoved(point), click(point, true)]);
        let _ = run(vec![click(point, false)]);
        assert!(order.get() == SortOrder::SizeSmallest);
    }
}
