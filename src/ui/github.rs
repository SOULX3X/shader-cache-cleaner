use super::*;

const REPOSITORY: &str = "https://github.com/SOULX3X/shader-cache-cleaner";

// A 32×32, antialiased alpha mask of Octicons' mark-github-16 SVG.
// https://github.com/primer/octicons/blob/main/icons/mark-github-16.svg
// Copyright (c) 2026 GitHub Inc. — MIT, see LICENSE.
const MARK: &str = concat!(
    "0000000000159ceffec9510000000000",
    "0000000039fffffffffffe9200000000",
    "00000008ffffffffffffffff80000000",
    "000002cffffffffffffffffffc200000",
    "00003effffffffffffffffffffe30000",
    "0002effffffffffffffffffffffe2000",
    "000cffffdeffffffffffffedffffc000",
    "008ffffe004cfdcaabdfc400effff800",
    "02fffffb0000200000010000dfffff20",
    "09fffffb0000000000000000dfffff90",
    "1efffffd0000000000000000efffffe0",
    "5ffffff900000000000000009ffffff5",
    "9ffffff200000000000000002ffffff9",
    "cfffffb000000000000000000bfffffc",
    "efffff80000000000000000008fffffe",
    "ffffff80000000000000000008ffffff",
    "ffffff90000000000000000009ffffff",
    "efffffd000000000000000000dfffffe",
    "cffffff400000000000000004ffffffc",
    "9ffffffc0000000000000000dffffff9",
    "5fffffffb00000000000001bfffffff5",
    "1ffffffffd400000000005dffffffff1",
    "0aff902dfffd82000029dfffffffffa0",
    "03fffc01dfffa000000bffffffffff30",
    "008fff603ce800000003fffffffff900",
    "000dffd0000000000000efffffffd100",
    "0003effa000000000000dffffffe3000",
    "00003effd85800000000dfffffe30000",
    "000002cfffff00000000dffffd300000",
    "00000008ffff00000000dfff90000000",
    "0000000028ea000000008fa300000000",
    "00000000000000000000000000000000",
);

fn texture(ctx: &Context) -> TextureHandle {
    let key = Id::new("github-mark-texture");
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(key)) {
        return texture;
    }
    let pixels = MARK
        .bytes()
        .map(|byte| {
            let alpha = (byte as char).to_digit(16).expect("valid GitHub mark") as u8 * 17;
            Color32::from_white_alpha(alpha)
        })
        .collect();
    let texture = ctx.load_texture(
        "GitHub mark",
        ColorImage::new([32, 32], pixels),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    texture
}

pub(super) fn link(ui: &mut Ui, c: Colors) -> Response {
    let mark = texture(ui.ctx());
    let image = Image::new((mark.id(), vec2(18., 18.))).tint(c.text);
    let response = ui
        .add(
            Button::image_and_text(image, RichText::new("GitHub").font(bold(13.5)))
                .min_size(vec2(0., 30.)),
        )
        .on_hover_text("Open Shader Cache Cleaner on GitHub")
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(REPOSITORY));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn github_button_opens_project_repository() {
        let ctx = Context::default();
        setup(&ctx);
        let bounds = std::cell::Cell::new(Rect::NOTHING);
        let run = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 120.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        bounds.set(link(ui, Colors::new(true)).rect);
                    });
                },
            )
        };
        let initial = run(vec![]);
        assert!(initial.platform_output.commands.is_empty());
        let _ = run(vec![]);
        let point = bounds.get().center();
        let _ = run(vec![
            Event::PointerMoved(point),
            Event::PointerButton {
                pos: point,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        let output = run(vec![Event::PointerButton {
            pos: point,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::OpenUrl(OpenUrl::new_tab(REPOSITORY)))
        );
    }
}
