use super::*;

fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub(super) bg: Color32,
    pub(super) panel: Color32,
    pub(super) line: Color32,
    pub(super) muted: Color32,
    pub(super) text: Color32,
    pub(super) accent: Color32,
    pub(super) good: Color32,
    pub(super) warn: Color32,
    pub(super) hover: Color32,
    pub(super) primary: Color32,
}
impl Colors {
    pub(super) fn new(dark: bool) -> Self {
        let c = |l, d| rgb(if dark { d } else { l });
        Self {
            bg: c(0xf4f4f5, 0x19191a),
            panel: c(0xfdfdfd, 0x222223),
            line: c(0xe0e0e2, 0x343435),
            muted: c(0x606065, 0xb1b1b6),
            text: c(0x1e1e21, 0xf2f2f3),
            accent: c(0x5743bc, 0xbfb3ff),
            good: c(0x297452, 0x89cbae),
            warn: c(0xa25409, 0xffbd79),
            hover: c(0xebebee, 0x303032),
            primary: c(0x5849c4, 0x6556ce),
        }
    }
}

pub fn theme(ctx: &Context, theme: Setting) {
    ctx.set_theme(match theme {
        Setting::System => ThemePreference::System,
        Setting::Light => ThemePreference::Light,
        Setting::Dark => ThemePreference::Dark,
    });
}
pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir = crate::window::windows_dir()
        .unwrap_or_default()
        .join("Fonts");
    let regular = if dir.join("SegUIVar.ttf").is_file() {
        "SegUIVar.ttf"
    } else {
        "segoeui.ttf"
    };
    let symbols = if dir.join("SegoeIcons.ttf").is_file() {
        "SegoeIcons.ttf"
    } else {
        "segmdl2.ttf"
    };
    for (name, file, family) in [
        ("Segoe", regular, FontFamily::Proportional),
        ("Semibold", "seguisb.ttf", FontFamily::Name("bold".into())),
        ("Symbols", symbols, FontFamily::Name("icons".into())),
    ] {
        let mut list = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(dir.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            list.insert(0, name.into());
        }
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        let c = Colors::new(s.visuals.dark_mode);
        s.spacing.item_spacing = vec2(9., 7.);
        s.spacing.button_padding = vec2(13., 6.);
        s.spacing.interact_size.y = 28.;
        s.spacing.icon_width = 17.;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles.insert(TextStyle::Button, bold(13.5));
        s.text_styles.insert(TextStyle::Heading, bold(20.));
        let v = &mut s.visuals;
        v.panel_fill = c.bg;
        v.window_fill = c.panel;
        v.window_stroke = Stroke::new(1_f32, c.line);
        v.window_corner_radius = 8.into();
        s.animation_time = 0.06;
        v.extreme_bg_color = c.bg;
        v.hyperlink_color = c.accent;
        v.selection.bg_fill = c.primary;
        v.selection.stroke = Stroke::new(1.6_f32, Color32::WHITE);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.noninteractive,
            &mut v.widgets.open,
        ] {
            w.fg_stroke = Stroke::new(1.5_f32, c.text);
            w.bg_stroke = Stroke::new(1_f32, c.line);
            w.weak_bg_fill = c.panel;
            w.bg_fill = c.panel;
            w.corner_radius = 5.into();
            w.expansion = 0.;
        }
        v.widgets.inactive.bg_fill = c.bg;
        v.widgets.inactive.bg_stroke = Stroke::new(
            1_f32,
            if v.dark_mode {
                rgb(0x464648)
            } else {
                rgb(0xcacacc)
            },
        );
        v.widgets.inactive.corner_radius = 5.into();
        v.widgets.hovered.corner_radius = 5.into();
        v.widgets.hovered.weak_bg_fill = c.hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1_f32, c.muted.gamma_multiply(0.65));
        v.widgets.active.weak_bg_fill = if v.dark_mode {
            rgb(0x3b3b3e)
        } else {
            rgb(0xdedee1)
        };
        v.widgets.active.bg_stroke = Stroke::new(1_f32, c.accent);
        v.widgets.noninteractive.bg_fill = c.line;
    });
}
pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub(super) fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub(super) fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(bold(20.)));
}
pub(super) fn secondary(ui: &mut Ui, label: &str, icon: &str) -> Response {
    let c = Colors::new(ui.visuals().dark_mode);
    let mut job = text::LayoutJob::default();
    if !icon.is_empty() {
        job.append(icon, 0., TextFormat::simple(icons(15.), c.text));
    }
    job.append(
        label,
        if icon.is_empty() { 0. } else { 8. },
        TextFormat::simple(bold(13.5), c.text),
    );
    ui.add(Button::new(job).min_size(vec2(0., 35.)))
}
pub(super) fn primary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let c = Colors::new(ui.visuals().dark_mode);
    let fill = if enabled {
        c.primary
    } else {
        c.muted.gamma_multiply(0.6)
    };
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).color(Color32::WHITE).font(bold(13.5)))
            .fill(fill)
            .stroke(Stroke::NONE)
            .min_size(vec2(112., 36.)),
    )
}
pub(super) fn card(c: Colors) -> Frame {
    Frame::new()
        .corner_radius(8)
        .fill(c.panel)
        .stroke(Stroke::new(1_f32, c.line))
}
