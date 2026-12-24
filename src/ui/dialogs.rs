use super::*;
use crate::config::{Settings, Storage};
use crate::shortcuts::{self, Location};

fn display_name(ui: &mut Ui, name: &mut String) {
    ui.add(
        TextEdit::singleline(name)
            .desired_width(f32::INFINITY)
            .char_limit(80),
    );
}

fn shortcut_checkbox(
    ui: &mut Ui,
    label: &str,
    location: Location,
    state: &mut Result<bool, String>,
    error: &mut Option<String>,
) {
    match state {
        Ok(value) => {
            let mut desired = *value;
            if ui.checkbox(&mut desired, label).changed() {
                match shortcuts::set(location, desired) {
                    Ok(actual) => {
                        *value = actual;
                        *error = None;
                    }
                    Err(e) => {
                        // Refresh the state on the next Settings open; retain the
                        // actual value for a retry during this session.
                        *error = Some(e);
                    }
                }
            }
        }
        Err(e) => {
            ui.add_enabled(false, Checkbox::new(&mut false, label))
                .on_hover_text(e.as_str());
        }
    }
}

pub(super) fn right(ui: &mut Ui, actions: impl FnOnce(&mut Ui)) {
    ui.add_space(10.);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.),
        Layout::right_to_left(Align::Center),
        actions,
    );
}

fn details(ui: &mut Ui, log: &crate::logging::Log) {
    if log.lines.is_empty() {
        ui.label("No issues reported.");
        return;
    }
    ui.collapsing("Error log and skipped items", |ui| {
        ScrollArea::vertical().max_height(150.).show(ui, |ui| {
            ui.add(Label::new(log.text()).wrap().selectable(true));
        });
    });
}

fn storage_options(ui: &mut Ui, storage: &mut Storage, c: Colors) {
    for (value, label, explanation, path) in [
        (
            Storage::LocalAppData,
            "Local AppData (recommended)",
            "Keep settings for this Windows account, even if you move the EXE.",
            r"%LOCALAPPDATA%\ShaderCacheCleaner\settings.json",
        ),
        (
            Storage::BesideExecutable,
            "Same folder as the EXE (portable)",
            "Keep settings with this copy of the app. The folder must be writable.",
            "ShaderCacheCleaner.portable.json",
        ),
    ] {
        ui.radio_value(storage, value, label);
        ui.indent(value as u8, |ui| {
            ui.label(RichText::new(explanation).color(c.muted).size(13.));
            ui.label(RichText::new(path).monospace().color(c.muted).size(12.));
        });
    }
}

pub(super) fn show(app: &mut App, ctx: &Context, c: Colors) {
    let Some(mut dialog) = app.dialog.take() else {
        return;
    };
    let mut close = false;
    let frame = Modal::new(Id::new(("cache-dialog", std::mem::discriminant(&dialog))))
        .frame(card(c).inner_margin(22));
    let modal=frame.show(ctx,|ui|{
        ui.set_width(if matches!(dialog,Dialog::Confirm{..}){610.}else{475.});
        ui.spacing_mut().item_spacing.y=8.;
        match &mut dialog {
            Dialog::FirstRun { storage, error }=>{
                heading(ui,"Choose where to save settings");
                ui.label("Shader Cache Cleaner saves preferences and custom cache entries in the location you choose. You can change it later in Settings.");
                storage_options(ui,storage,c);
                if let Some(error)=error {ui.colored_label(c.warn,error);}
                right(ui,|ui|{
                    if primary(ui,"Continue",true).clicked(){
                        match app.save_settings(app.settings.clone(),*storage){
                            Ok(())=>close=true,
                            Err(e)=>*error=Some(format!("Could not save settings. {e}")),
                        }
                    }
                });
            }
            Dialog::Settings { settings: s, storage, shortcuts, error }=>{
                ui.horizontal(|ui|{
                    heading(ui,"Settings");
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{github::link(ui,c);});
                });
                ScrollArea::vertical().max_height((ctx.content_rect().height()-170.).max(220.)).show(ui,|ui|{
                ui.horizontal(|ui|{
                    ui.label("Theme");
                    for (option,name) in [(Setting::System,"System"),(Setting::Light,"Light"),(Setting::Dark,"Dark")]{
                        if ui.selectable_value(&mut s.theme,option,name).clicked(){theme(ctx,s.theme);}
                    }
                });
                ui.separator();
                ui.checkbox(&mut s.auto_scan,"Scan automatically on launch");
                ui.checkbox(&mut s.extra_confirm,"Require an extra confirmation before cleaning");
                ui.label(RichText::new("Every cleanup shows a list of folders for review.").color(c.muted).size(13.));
                ui.separator();
                ui.label(RichText::new("Settings storage").font(bold(14.)));
                storage_options(ui,storage,c);
                ui.separator();
                ui.label(RichText::new("Shortcuts (apply immediately)").font(bold(14.)));
                shortcut_checkbox(ui,"Create desktop shortcut",Location::Desktop,&mut shortcuts.desktop,&mut shortcuts.error);
                shortcut_checkbox(ui,"Create Start Menu shortcut",Location::StartMenu,&mut shortcuts.start_menu,&mut shortcuts.error);
                if let Some(error)=&shortcuts.error {ui.colored_label(c.warn,error);}
                ui.separator();
                ui.checkbox(&mut s.auto_update,"Check for updates on launch");
                ui.add_enabled_ui(!app.updater.busy(), |ui| {
                    if secondary(ui,app.updater.button_label(),"\u{e72c}").clicked(){app.check_updates(ctx,false);}
                });
                ui.label(RichText::new(app.updater.status()).color(c.muted).size(13.));
                ui.separator();
                if ui.link("Reset settings").on_hover_text("Restore defaults and keep custom cache entries").clicked(){
                    *s=Settings{custom:s.custom.clone(),table_order:s.table_order.clone(),..Default::default()};
                    theme(ctx,s.theme);
                }
                });
                if let Some(error)=error {ui.colored_label(c.warn,error);}
                right(ui,|ui|{
                    if primary(ui,"Save",true).clicked(){
                        match app.save_settings(s.clone(),*storage){
                            Ok(())=>close=true,
                            Err(e)=>*error=Some(format!("Could not save settings. {e}")),
                        }
                    }
                    if secondary(ui,"Cancel","").clicked(){close=true;}
                });
            }
            Dialog::Edit{index,name,path,error}=>{
                heading(ui,if index.is_some(){"Edit custom cache"}else{"Add custom cache"});
                ui.label("Display name");
                display_name(ui,name);
                ui.label("Shader cache folder");
                ui.horizontal(|ui|{
                    ui.add(TextEdit::singleline(path).desired_width(365.).hint_text(r"C:\Games\Example\ShaderCache"));
                    if secondary(ui,"Browse","").clicked() && let Some(folder)=rfd::FileDialog::new().set_title("Choose a dedicated shader cache").pick_folder(){
                        let selected=folder.to_string_lossy();
                        *path=selected.strip_prefix(r"\\?\").unwrap_or(&selected).to_string();
                        if name.trim().is_empty(){*name=folder.file_name().unwrap_or_default().to_string_lossy().into_owned();}
                    }
                });
                ui.label(RichText::new("Custom folders are scan only in v1.6.0. Choose a dedicated shader cache subfolder. Removing the entry keeps all files.").color(c.muted));
                if let Some(i)=*index && i<app.settings.custom.len() && ui.link("Remove entry").on_hover_text("Remove this entry from the list and keep all files").clicked(){
                    let old=app.settings.custom.remove(i);
                    app.selected.remove(&old.path);
                    app.refresh_custom(ctx);
                    close=true;
                }
                if !error.is_empty(){ui.colored_label(c.warn,error.as_str());}
                right(ui,|ui|{
                    if primary(ui,"Save cache",true).clicked(){
                        match app.save_custom(*index,name,path){
                            Ok(())=>{app.refresh_custom(ctx);close=true;}
                            Err(e)=>*error=e,
                        }
                    }
                    if secondary(ui,"Cancel","").clicked(){close=true;}
                });
            }
            Dialog::Confirm{rows,acknowledged}=>{
                heading(ui,"Clean these caches?");
                preview(ui,rows,c);
                ui.separator();
                ui.colored_label(c.warn,"Games may stutter temporarily while shaders recompile.");
                ui.label("Close games first. Locked, changed and read-only files stay in place. Folders are kept.");
                let extra=app.settings.extra_confirm;
                if extra{ui.checkbox(acknowledged,"I verified that these folders contain disposable shaders.");}
                right(ui,|ui|{
                    if primary(ui,"Clean now",!extra||*acknowledged).clicked(){
                        app.start(ctx,std::mem::take(rows),true);
                        close=true;
                    }
                    if secondary(ui,"Cancel","").clicked(){close=true;}
                });
            }
            Dialog::Results=>{
                let Some(r)=app.report.as_ref() else{close=true;return;};
                heading(ui,if r.cancelled{"Cleanup cancelled"}else{"Cleanup results"});
                let summary=r.summary();
                ui.label(summary.lines().skip(1).collect::<Vec<_>>().join("\n"));
                details(ui,&r.log);
                right(ui,|ui|{
                    if primary(ui,"Done",true).clicked(){close=true;}
                    if secondary(ui,"Copy results","\u{e8c8}").clicked(){ctx.copy_text(format!("{summary}\n{}",r.log.text()));}
                });
            }
            Dialog::ScanLog=>{
                heading(ui,"Scan log");
                ScrollArea::vertical().max_height(240.).show(ui,|ui|{
                    ui.add(Label::new(app.scan.log.text()).selectable(true).wrap());
                });
                right(ui,|ui|{
                    if primary(ui,"Close",true).clicked(){close=true;}
                    if secondary(ui,"Copy log","\u{e8c8}").clicked(){ctx.copy_text(app.scan.log.text());}
                });
            }
            Dialog::Adapters=>{
                heading(ui,"Graphics adapters");
                if app.gpus.is_empty(){ui.label("Windows returned no display devices.");}
                ScrollArea::vertical().max_height(250.).show(ui,|ui|{
                    for gpu in &app.gpus{
                        ui.label(RichText::new(&gpu.name).font(bold(15.)));
                        ui.label(format!("Driver {}",gpu.driver));
                    }
                });
                right(ui,|ui|{if primary(ui,"Close",true).clicked(){close=true;}});
            }
        }
    });
    if close || (!matches!(dialog, Dialog::FirstRun { .. }) && modal.should_close()) {
        if matches!(dialog, Dialog::Settings { .. }) {
            theme(ctx, app.settings.theme);
        }
    } else {
        app.dialog = Some(dialog);
    }
}

// Flatten the visible range only. Large caches do not allocate a second list
// of display strings, and this is exactly the snapshot passed to the worker.
fn preview(ui: &mut Ui, rows: &[crate::scanner::Row], c: Colors) {
    let count: usize = rows.iter().map(|r| r.snapshot.len()).sum();
    let bytes = rows.iter().map(|r| r.bytes).fold(0, u64::saturating_add);
    let names = if count == 1 { "file" } else { "files" };
    let places = if rows.len() == 1 { "folder" } else { "folders" };
    ui.label(format!(
        "Permanently delete up to {} {names} ({}) from {} {places}.",
        number(count as u64),
        size(bytes),
        rows.len()
    ));
    ui.label(
        RichText::new("Review the files below. Hover over a path to see its full location.")
            .color(c.muted)
            .size(13.),
    );
    let height = (ui.ctx().content_rect().height() - 340.).clamp(88., 256.);
    Frame::new()
        .fill(c.bg)
        .stroke(Stroke::new(1_f32, c.line))
        .inner_margin(10)
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            ScrollArea::vertical()
                .id_salt("deletion-files")
                .max_height(height)
                .show_rows(ui, 22., count + rows.len(), |ui, range| {
                    let mut start = 0;
                    for row in rows {
                        let end = start + 1 + row.snapshot.len();
                        for n in (range.start.max(start))..range.end.min(end) {
                            let path = if n == start {
                                row.spec.path.clone()
                            } else {
                                row.spec.path.join(&row.snapshot[n - start - 1].0)
                            };
                            let label = if n == start {
                                RichText::new(format!(
                                    "{}   ·   {}",
                                    row.spec.provider(),
                                    path.display()
                                ))
                                .font(bold(13.))
                            } else {
                                let (relative, stamp) = &row.snapshot[n - start - 1];
                                RichText::new(format!(
                                    "{}    ·    {}",
                                    size(stamp.allocation),
                                    relative.display()
                                ))
                                .size(13.)
                                .color(c.muted)
                            };
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width() - 10., 22.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(Label::new(label).truncate().selectable(true))
                                        .on_hover_text(path.display().to_string());
                                },
                            );
                        }
                        start = end;
                        if start >= range.end {
                            break;
                        }
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered_name(name: &mut String) -> String {
        fn collect_text(shape: &epaint::Shape, result: &mut String) {
            match shape {
                epaint::Shape::Text(text) => result.push_str(&text.galley.job.text),
                epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect_text(shape, result);
                    }
                }
                _ => {}
            }
        }
        let ctx = Context::default();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 100.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| display_name(ui, name));
            },
        );
        let mut result = String::new();
        for shape in &output.shapes {
            collect_text(&shape.shape, &mut result);
        }
        result
    }

    #[test]
    fn custom_cache_display_name_has_no_placeholder() {
        let mut name = String::new();
        assert!(rendered_name(&mut name).is_empty());
        name.push_str("My custom cache");
        assert_eq!(rendered_name(&mut name), name);
    }
}
