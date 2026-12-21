use super::*;
use crate::updater::Popup;

enum Action {
    Dismiss,
    Download,
    Restart,
}

pub(super) fn show(app: &mut App, ctx: &Context, c: Colors) -> bool {
    let Some(popup) = app.updater.popup() else {
        return false;
    };
    let mut action = None;
    let modal = Modal::new(Id::new("update-dialog"))
        .frame(card(c).inner_margin(22))
        .show(ctx, |ui| {
            ui.set_width(420.);
            ui.spacing_mut().item_spacing.y = 10.;
            match popup {
                Popup::Checking => {
                    heading(ui, "Checking for updates");
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking GitHub for a newer version…");
                    });
                    dialogs::right(ui, |ui| {
                        if secondary(ui, "Cancel", "").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Available { version, size: bytes } => {
                    heading(ui, "Update available");
                    ui.label(format!("Shader Cache Cleaner v{version} is available."));
                    ui.label(RichText::new(format!("Current version: v{}     ·     Download: {}", env!("CARGO_PKG_VERSION"), size(bytes as u64))).color(c.muted));
                    ui.label("Would you like to download the update?");
                    dialogs::right(ui, |ui| {
                        if primary(ui, "Update", true).clicked() {
                            action = Some(Action::Download);
                        }
                        if secondary(ui, "Not now", "").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Downloading { version, received, total } => {
                    heading(ui, &format!("Downloading v{version}"));
                    let fraction = (received as f32 / total.max(1) as f32).clamp(0., 1.);
                    ui.add(ProgressBar::new(fraction).desired_width(ui.available_width()).fill(c.primary).show_percentage());
                    ui.label(RichText::new(format!("{} of {}", size(received as u64), size(total as u64))).color(c.muted));
                    if received == total {
                        ui.label("Verifying the downloaded executable…");
                    }
                    dialogs::right(ui, |ui| {
                        if secondary(ui, "Cancel download", "").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Ready { version } => {
                    heading(ui, "Update downloaded");
                    ui.label(format!("v{version} has been downloaded and verified."));
                    ui.label("Restart now to apply it, or continue working and install it when you close the application.");
                    if app.busy() || !app.update_dialog_resolved() {
                        ui.label(RichText::new("The restart will wait until current work is complete and unsaved Settings changes are resolved.").color(c.muted).size(13.));
                    }
                    dialogs::right(ui, |ui| {
                        if primary(ui, "Restart now", true).clicked() {
                            action = Some(Action::Restart);
                        }
                        if secondary(ui, "Restart later", "").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Waiting { version } => {
                    heading(ui, &format!("Ready to install v{version}"));
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Waiting for current work to finish…");
                    });
                    dialogs::right(ui, |ui| {
                        if secondary(ui, "Restart later", "").clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Current => {
                    heading(ui, "You're up to date");
                    ui.label(format!("Shader Cache Cleaner v{} is the latest version.", env!("CARGO_PKG_VERSION")));
                    dialogs::right(ui, |ui| {
                        if primary(ui, "OK", true).clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
                Popup::Failed(error) => {
                    heading(ui, "Update unavailable");
                    ui.colored_label(c.warn, error);
                    dialogs::right(ui, |ui| {
                        if primary(ui, "OK", true).clicked() {
                            action = Some(Action::Dismiss);
                        }
                    });
                }
            }
        });
    if action.is_none() && modal.should_close() {
        action = Some(Action::Dismiss);
    }
    match action {
        Some(Action::Download) => app.updater.approve(ctx),
        Some(Action::Restart) => app.updater.restart_now(app.update_dialog_resolved()),
        Some(Action::Dismiss) => app.updater.dismiss(),
        None => {}
    }
    true
}
