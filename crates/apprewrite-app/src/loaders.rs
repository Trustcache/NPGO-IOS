//! Small shared motion helpers: the ease-out curve, the module ring fill and the plain
//! "Loading" line shown while a screen's first data is on its way.

use egui::Ui;

use apprewrite_theme as theme;

fn now(ui: &Ui) -> f64 {
    ui.input(|input| input.time)
}

/// Strong ease-out, the curve every arrival uses.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// A quiet centred spinner with a caption, for a screen that has nothing to show yet.
pub fn loading(ui: &mut Ui, caption: &str) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.add(egui::Spinner::new().size(22.0).color(theme::muted()));
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(caption)
                .font(theme::font_body(13.5))
                .color(theme::muted()),
        );
    });
}

const FILL_SECS: f64 = 0.55;

fn fill_id() -> egui::Id {
    egui::Id::unique("module-attendance-fill")
}

/// Eased 0→1 progress for the module attendance ring fill and count-up. It
/// restarts whenever a different module is shown, and immediately (no delay)
/// on the first frame its data is on screen.
pub fn module_fill(ui: &Ui, module_id: &str) -> f32 {
    let time = now(ui);
    let id = fill_id();
    let start = ui
        .ctx()
        .data_mut(|data| match data.get_temp::<(String, f64)>(id) {
            Some((module, start)) if module == module_id => start,
            _ => {
                data.insert_temp(id, (module_id.to_owned(), time));
                time
            }
        });
    let t = ((time - start) / FILL_SECS) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    ease_out(t)
}

/// Forget the last fill so opening a module again replays it.
pub fn reset_module_fill(ui: &Ui) {
    ui.ctx()
        .data_mut(|data| data.remove::<(String, f64)>(fill_id()));
}

