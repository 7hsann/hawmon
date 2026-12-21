use eframe::egui::{self, Color32, Rounding, Stroke};

pub const BG: Color32 = Color32::from_rgb(8, 12, 26); // deepest: bar tracks, inputs
pub const PANEL: Color32 = Color32::from_rgb(12, 18, 36); // window background
pub const CARD: Color32 = Color32::from_rgb(18, 26, 48); // popups, windows
pub const BORDER: Color32 = Color32::from_rgb(40, 52, 84);
pub const ACCENT: Color32 = Color32::from_rgb(30, 144, 255); // selection, active widgets
pub const CARD_CPU: Color32 = Color32::from_rgb(30, 144, 255);
pub const CARD_MEMORY: Color32 = Color32::from_rgb(160, 80, 240);
pub const CARD_GPU: Color32 = Color32::from_rgb(50, 200, 80);
pub const CARD_DISK: Color32 = Color32::from_rgb(240, 150, 30);
pub const CARD_TEMP: Color32 = Color32::from_rgb(230, 60, 60);
pub const CARD_NET: Color32 = Color32::from_rgb(0, 190, 190);
pub const CARD_RECORD: Color32 = Color32::from_rgb(230, 80, 140);
pub const CARD_HEIGHT: f32 = 240.0; // every card at least this tall, so cards in a row match (raise if a card grows past it)

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = CARD;
    v.extreme_bg_color = BG; // dashboard bars and graphs use this as track
    v.faint_bg_color = CARD;
    v.selection.bg_fill = ACCENT;
    v.window_rounding = Rounding::same(12.0);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.rounding = Rounding::same(8.0);
    v.widgets.inactive.rounding = Rounding::same(8.0);
    v.widgets.hovered.rounding = Rounding::same(8.0);
    v.widgets.active.rounding = Rounding::same(8.0);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE); // white text
    ctx.set_visuals(v);
}

pub fn draw_card(
    ui: &mut egui::Ui,
    accent: Color32,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::none().inner_margin(12.0).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_min_height(CARD_HEIGHT);
        ui.colored_label(accent, egui::RichText::new(title).strong());
        add_contents(ui);
    });
}
