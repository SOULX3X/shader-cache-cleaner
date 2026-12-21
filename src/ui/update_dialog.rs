use super::*;
use crate::updater::Popup;

#[derive(Clone, Copy)]
enum Action {
    Dismiss,
    Download,
    Restart,
}

const WIDTH: f32 = 290.;

fn compact_button(ui: &mut Ui, label: &str, primary: bool, c: Colors) -> Response {
    let mut text = RichText::new(label).size(12.5);
    if primary {
        text = text.color(Color32::WHITE);
    }
    let button = Button::new(text).min_size(vec2(0., 27.));
    if primary {
        ui.add(button.fill(c.primary).stroke(Stroke::NONE))
    } else {
        ui.add(button)
    }
}

fn title(ui: &mut Ui, text: &str, dismiss_hint: &str, action: &mut Option<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(bold(15.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("×").on_hover_text(dismiss_hint).clicked() {
                *action = Some(Action::Dismiss);
            }
        });
    });
}

fn notification(
    ctx: &Context,
    c: Colors,
    popup: Popup,
    dialog_open: bool,
    restart_waits: bool,
) -> InnerResponse<Option<Action>> {
    // Stay above the dashboard but behind any existing modal. The bottom inset
    // leaves the scan/cancel and cleaning controls accessible.
    Area::new(Id::new("update-notification"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-16., -72.))
        .order(if dialog_open {
            Order::Middle
        } else {
            Order::Foreground
        })
        .default_size(vec2(WIDTH + 24., 110.))
        .movable(false)
        .interactable(!dialog_open)
        .show(ctx, |ui| {
            card(c)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing.y = 6.;
                    let mut action = None;
                    match popup {
                        Popup::Checking => {
                            title(ui, "Checking for updates", "Cancel check", &mut action);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Checking GitHub…").color(c.muted).size(13.),
                                );
                            });
                        }
                        Popup::Available {
                            version,
                            size: bytes,
                        } => {
                            title(ui, "Update available", "Not now", &mut action);
                            ui.label(
                                RichText::new(format!("v{version} · {}", size(bytes as u64)))
                                    .color(c.muted)
                                    .size(13.),
                            );
                            ui.label("Download this update?");
                            ui.horizontal(|ui| {
                                if compact_button(ui, "Update", true, c).clicked() {
                                    action = Some(Action::Download);
                                }
                                if compact_button(ui, "Not now", false, c).clicked() {
                                    action = Some(Action::Dismiss);
                                }
                            });
                        }
                        Popup::Downloading {
                            version,
                            received,
                            total,
                        } => {
                            title(
                                ui,
                                &format!("Downloading v{version}"),
                                "Cancel download",
                                &mut action,
                            );
                            let fraction = (received as f32 / total.max(1) as f32).clamp(0., 1.);
                            ui.add(
                                ProgressBar::new(fraction)
                                    .desired_width(ui.available_width())
                                    .desired_height(16.)
                                    .fill(c.primary)
                                    .show_percentage(),
                            );
                            ui.label(
                                RichText::new(if received == total {
                                    "Verifying download…".into()
                                } else {
                                    format!("{} of {}", size(received as u64), size(total as u64))
                                })
                                .color(c.muted)
                                .size(13.),
                            );
                        }
                        Popup::Ready { version } => {
                            title(ui, "Update downloaded", "Restart later", &mut action);
                            ui.label(format!("v{version} is verified and ready."));
                            ui.label(
                                RichText::new(if restart_waits {
                                    "Restart waits until current work is complete."
                                } else {
                                    "Restart later installs it when you close the app."
                                })
                                .color(c.muted)
                                .size(12.5),
                            );
                            ui.horizontal(|ui| {
                                if compact_button(ui, "Restart now", true, c).clicked() {
                                    action = Some(Action::Restart);
                                }
                                if compact_button(ui, "Restart later", false, c).clicked() {
                                    action = Some(Action::Dismiss);
                                }
                            });
                        }
                        Popup::Waiting { version } => {
                            title(
                                ui,
                                &format!("Ready to install v{version}"),
                                "Restart later",
                                &mut action,
                            );
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Waiting for current work…")
                                        .color(c.muted)
                                        .size(13.),
                                );
                            });
                            if compact_button(ui, "Restart later", false, c).clicked() {
                                action = Some(Action::Dismiss);
                            }
                        }
                        Popup::Current => {
                            title(ui, "You're up to date", "Dismiss", &mut action);
                            ui.label(
                                RichText::new(format!(
                                    "v{} is the latest version.",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .color(c.muted)
                                .size(13.),
                            );
                        }
                        Popup::Failed(error) => {
                            title(ui, "Update unavailable", "Dismiss", &mut action);
                            ScrollArea::vertical().max_height(70.).show(ui, |ui| {
                                ui.add(
                                    Label::new(RichText::new(error).color(c.warn).size(13.)).wrap(),
                                );
                            });
                        }
                    }
                    action
                })
                .inner
        })
}

pub(super) fn show(app: &mut App, ctx: &Context, c: Colors) {
    let Some(popup) = app.updater.popup() else {
        return;
    };
    let dialog_open = app.dialog.is_some();
    let restart_waits = app.busy() || !app.update_dialog_resolved();
    let action = notification(ctx, c, popup, dialog_open, restart_waits).inner;
    match action {
        Some(Action::Download) => app.updater.approve(ctx),
        Some(Action::Restart) => app.updater.restart_now(app.update_dialog_resolved()),
        Some(Action::Dismiss) => app.updater.dismiss(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_notification_does_not_block_background_controls() {
        let ctx = Context::default();
        setup(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(820., 530.));
        let clicked = std::cell::Cell::new(false);
        let background = std::cell::Cell::new(Rect::NOTHING);
        let toast = std::cell::Cell::new(Rect::NOTHING);
        let run = |events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let response = ui.button("Scan");
                        clicked.set(clicked.get() || response.clicked());
                        background.set(response.rect);
                    });
                    let response = notification(
                        ctx,
                        Colors::new(true),
                        Popup::Available {
                            version: "1.3.0".into(),
                            size: 4_000_000,
                        },
                        false,
                        false,
                    );
                    toast.set(response.response.rect);
                    assert!(response.inner.is_none());
                },
            );
        };
        run(vec![]);
        run(vec![]);
        run(vec![]);
        let point = background.get().center();
        let bounds = toast.get();
        assert!(bounds.width() <= 330.);
        assert!(bounds.height() < 170.);
        assert!(bounds.right() > screen.right() - 40.);
        assert!(bounds.bottom() <= screen.bottom() - 65., "{bounds:?}");
        assert!(!bounds.contains(point));
        assert!(ctx.memory(|memory| memory.top_modal_layer().is_none()));
        run(vec![
            Event::PointerMoved(point),
            Event::PointerButton {
                pos: point,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        run(vec![Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(
            clicked.get(),
            "background Scan button must remain clickable during an update"
        );
    }
}
