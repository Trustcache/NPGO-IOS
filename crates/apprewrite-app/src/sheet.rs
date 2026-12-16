//! An iOS-style bottom sheet: grabber, a glass Cancel button on the left, a centred title, a
//! glass confirm button on the right, and grouped content below. It opens at a medium height,
//! can be pulled up to full height and pulled down to close, and every one of those drags works
//! from anywhere on the sheet (not only its handle).

use egui::{
    Align, Color32, Context, CornerRadius, Id, Layout, Order, Pos2, Rect, Sense, Stroke, Ui,
    UiBuilder, Vec2,
};

use crate::widgets;
use apprewrite_theme as theme;

const CORNER: u8 = 36;
const SIDE: f32 = 16.0;
const PILL_HEIGHT: f32 = 40.0;
/// Space from the sheet's top edge to the header row.
const HEADER_TOP: f32 = 18.0;
/// Space from the sheet's top edge to the start of the body.
const BODY_TOP: f32 = HEADER_TOP + PILL_HEIGHT + 14.0;
/// A drag must travel this far, mostly vertically, before it becomes a sheet or scroll drag.
const DRAG_SLOP: f32 = 8.0;

/// What a sheet shows around its body.
#[derive(Debug, Clone, Copy)]
pub struct Spec<'a> {
    /// Unique per kind of sheet.
    pub id: &'a str,
    pub title: &'a str,
    /// Glass button at the left (e.g. "Cancel"); `None` leaves the corner empty.
    pub left: Option<&'a str>,
    /// Prominent glass button at the right (e.g. "Add").
    pub right: Option<&'a str>,
    /// Height of the lower detent as a fraction of the screen; `1.0` = full height only.
    pub medium: f32,
    /// Tapping the right button also closes the sheet ("Done"), instead of only being reported.
    pub right_closes: bool,
}

/// What happened this frame.
#[derive(Debug)]
pub struct Out<R> {
    pub inner: R,
    /// The left button was tapped.
    pub left: bool,
    /// The right button was tapped.
    pub right: bool,
    /// The sheet has finished closing (pulled down, tapped outside or left button): drop it.
    pub closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// Springing to the detent in `State::detent` (also the opening animation).
    Settling,
    /// The finger moves the sheet; `anchor` is the finger's y and `start` the height there.
    Dragging { anchor: f32, start: f32 },
    /// The finger scrolls the content.
    Scrolling { anchor: f32, start: f32 },
    /// Springing shut.
    Closing,
}

#[derive(Debug, Clone, Copy)]
struct State {
    height: f32,
    velocity: f32,
    detent: usize,
    mode: Mode,
    scroll: f32,
    scroll_velocity: f32,
    /// The finger went down on something that must keep the gesture (a text editor).
    reserved: bool,
    /// Scroll offset at the top (so a downward drag moves the sheet instead of the content).
    at_top: bool,
    max_scroll: f32,
}

impl State {
    fn new() -> Self {
        Self {
            height: 0.0,
            velocity: 0.0,
            detent: 0,
            mode: Mode::Settling,
            scroll: 0.0,
            scroll_velocity: 0.0,
            reserved: false,
            at_top: true,
            max_scroll: 0.0,
        }
    }
}

/// Where a released sheet comes to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    Dismiss,
    Detent(usize),
}

/// Pick the resting place for a sheet released at `height` while moving at `velocity_up` (points
/// per second, positive = upward). `detents` are heights, lowest first.
pub fn pick_rest(height: f32, velocity_up: f32, detents: &[f32]) -> Rest {
    // Project where the sheet would coast to, then take the nearest stop (closed counts as 0).
    let projected = height + velocity_up * 0.16;
    let mut best = (projected.abs(), Rest::Dismiss);
    for (index, detent) in detents.iter().enumerate() {
        let distance = (projected - detent).abs();
        if distance < best.0 {
            best = (distance, Rest::Detent(index));
        }
    }
    // A pull that is clearly downward and quick always closes the lowest sheet.
    if velocity_up < -1400.0 && height < detents.last().copied().unwrap_or(0.0) * 0.92 {
        return if detents.len() > 1 && height > detents[0] * 1.15 {
            Rest::Detent(0)
        } else {
            Rest::Dismiss
        };
    }
    best.1
}

/// One step of a critically damped spring.
pub fn spring(value: &mut f32, velocity: &mut f32, target: f32, dt: f32) {
    const STIFFNESS: f32 = 520.0;
    let damping = 2.0 * STIFFNESS.sqrt();
    // Sub-step so a long frame cannot overshoot.
    let steps = ((dt / (1.0 / 240.0)).ceil() as u32).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let accel = STIFFNESS * (target - *value) - damping * *velocity;
        *velocity += accel * h;
        *value += *velocity * h;
    }
}

fn key(id: &str) -> Id {
    Id::NULL.with(("npgo_sheet", id))
}

fn rects_key() -> Id {
    Id::NULL.with("npgo_sheet_no_drag")
}

/// Mark a region (a text editor, say) whose drags belong to the widget, not the sheet.
pub fn no_drag(ui: &Ui, rect: Rect) {
    ui.ctx().data_mut(|data| {
        let list = data.get_temp_mut_or_default::<Vec<Rect>>(rects_key());
        list.push(rect);
    });
}

fn shown_key() -> Id {
    Id::NULL.with("npgo_sheet_shown_at")
}

/// Is a sheet up (drawn this frame, or just now while it slides away)? A drag that starts on a
/// sheet belongs to the sheet: the page behind must not read it as its own pull to refresh.
pub fn is_open(ctx: &Context) -> bool {
    let now = ctx.input(|input| input.time);
    ctx.data(|data| data.get_temp::<f64>(shown_key()))
        .is_some_and(|shown| now - shown <= 0.3)
}

/// Draw a sheet over everything and run `body` inside it.
pub fn show<R>(ctx: &Context, spec: Spec, body: impl FnOnce(&mut Ui) -> R) -> Out<R> {
    let now = ctx.input(|input| input.time);
    ctx.data_mut(|data| data.insert_temp(shown_key(), now));
    // The sheet reaches the very bottom of the screen, under the home indicator. (The content
    // rect stops above it: a sheet that stopped there left a dark strip of the page under its
    // bottom edge, which showed up as a bar while the sheet was up and while it slid away.)
    let content = ctx.content_rect();
    let full = ctx.viewport_rect();
    let screen = Rect::from_min_max(content.min, Pos2::new(content.max.x, full.max.y.max(content.max.y)));
    let home_indicator = screen.bottom() - content.bottom();
    let (safe_top, _safe_bottom) = widgets::safe_area();
    let ppp = ctx.pixels_per_point().max(0.5);
    let keyboard = (apprewrite_platform::ime_inset() as f32 / ppp).max(0.0);
    let usable = (screen.height() - keyboard).max(240.0);

    let large = (usable - safe_top - 12.0).max(200.0);
    let medium = if spec.medium >= 0.99 {
        large
    } else {
        (screen.height() * spec.medium).clamp(260.0, large)
    };
    let detents: Vec<f32> = if (large - medium).abs() < 24.0 {
        vec![large]
    } else {
        vec![medium, large]
    };

    let state_id = key(spec.id);
    let mut state: State = ctx
        .data(|data| data.get_temp(state_id))
        .unwrap_or_else(State::new);
    let blockers: Vec<Rect> = ctx.data(|data| data.get_temp(rects_key()).unwrap_or_default());
    ctx.data_mut(|data| data.insert_temp(rects_key(), Vec::<Rect>::new()));

    // The keyboard always wants the tall sheet; it keeps it after closing.
    if keyboard > 0.0 && state.detent == 0 && matches!(state.mode, Mode::Settling) {
        state.detent = detents.len() - 1;
    }
    state.detent = state.detent.min(detents.len() - 1);

    let dt = ctx.input(|input| input.stable_dt).clamp(1.0 / 240.0, 1.0 / 20.0);
    let (down, origin, latest, velocity_y, pressed_now) = ctx.input(|input| {
        (
            input.pointer.primary_down(),
            input.pointer.press_origin(),
            input.pointer.latest_pos(),
            input.pointer.velocity().y,
            input.pointer.primary_pressed(),
        )
    });
    let top_now = screen.bottom() - state.height;

    // --- gesture ---------------------------------------------------------------------------
    if pressed_now {
        state.reserved = origin.is_some_and(|point| blockers.iter().any(|rect| rect.contains(point)));
    }
    match state.mode {
        Mode::Settling | Mode::Closing if down && state.mode != Mode::Closing => {
            if let (Some(origin), Some(latest)) = (origin, latest) {
                let dy = latest.y - origin.y;
                let dx = latest.x - origin.x;
                let on_sheet = origin.y >= top_now;
                if on_sheet
                    && !state.reserved
                    && dy.abs() > DRAG_SLOP
                    && dy.abs() > dx.abs() * 1.3
                {
                    let in_header = origin.y < top_now + BODY_TOP;
                    let tall = state.detent + 1 >= detents.len();
                    let moves_sheet = if dy > 0.0 {
                        // Down: the sheet follows once the content is at its top.
                        in_header || state.at_top || state.max_scroll <= 0.5
                    } else {
                        // Up: raise a lower sheet first; a tall one scrolls its content.
                        !tall
                    };
                    state.mode = if moves_sheet {
                        Mode::Dragging { anchor: latest.y, start: state.height }
                    } else {
                        Mode::Scrolling { anchor: latest.y, start: state.scroll }
                    };
                    state.velocity = 0.0;
                    state.scroll_velocity = 0.0;
                }
            }
        }
        Mode::Dragging { anchor, start } => {
            if down {
                if let Some(latest) = latest {
                    let raw = start - (latest.y - anchor);
                    let top = *detents.last().unwrap_or(&large);
                    state.height = if raw > top {
                        top + (raw - top) * 0.2
                    } else {
                        raw.max(0.0)
                    };
                }
            } else {
                match pick_rest(state.height, -velocity_y, &detents) {
                    Rest::Dismiss => state.mode = Mode::Closing,
                    Rest::Detent(index) => {
                        state.detent = index;
                        state.mode = Mode::Settling;
                    }
                }
                state.velocity = -velocity_y;
            }
        }
        Mode::Scrolling { anchor, start } => {
            if down {
                if let Some(latest) = latest {
                    state.scroll = (start - (latest.y - anchor)).clamp(0.0, state.max_scroll.max(0.0));
                    state.scroll_velocity = -velocity_y;
                }
            } else {
                state.mode = Mode::Settling;
            }
        }
        _ => {}
    }

    // --- motion ----------------------------------------------------------------------------
    let animating;
    match state.mode {
        Mode::Settling => {
            let target = detents[state.detent];
            spring(&mut state.height, &mut state.velocity, target, dt);
            let animating_settle = (state.height - target).abs() > 0.4 || state.velocity.abs() > 6.0;
            if !animating_settle {
                state.height = target;
                state.velocity = 0.0;
            }
            // Content keeps coasting after a flick.
            let coasting = state.scroll_velocity.abs() > 30.0;
            if coasting {
                state.scroll =
                    (state.scroll + state.scroll_velocity * dt).clamp(0.0, state.max_scroll.max(0.0));
                state.scroll_velocity *= 0.94_f32.powf(dt * 60.0);
            } else {
                state.scroll_velocity = 0.0;
            }
            animating = animating_settle || coasting;
        }
        Mode::Closing => {
            spring(&mut state.height, &mut state.velocity, 0.0, dt);
            animating = state.height > 1.0;
        }
        Mode::Dragging { .. } | Mode::Scrolling { .. } => animating = true,
    }
    // While the sheet moves or its content scrolls, its controls are drawn by egui so they stay
    // exactly with the content (see `widgets::note_sheet_motion`); native glass takes over at
    // rest. The page under the sheet stands still and keeps its real glass controls.
    if animating {
        widgets::note_sheet_motion(ctx);
    }
    let closed = state.mode == Mode::Closing && !animating;
    let height = state.height.max(0.0);

    // --- scrim -----------------------------------------------------------------------------
    // Page contents sit under a catcher so nothing behind the sheet can be touched; a tap
    // outside the sheet closes it. The dimming and blur are native (see the blur backdrop).
    let sheet_top = screen.bottom() - height;
    let scrim = egui::Area::new(Id::NULL.with(("npgo_sheet_scrim", spec.id)))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
            if !apprewrite_platform::HAS_NATIVE_NAV {
                let alpha = ((height / medium.max(1.0)).clamp(0.0, 1.0) * 110.0) as u8;
                ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(alpha));
            }
            response
        });
    let outside_tap = scrim.inner.clicked()
        && latest.is_some_and(|point| point.y < sheet_top)
        && !matches!(state.mode, Mode::Closing);

    // --- the sheet -------------------------------------------------------------------------
    let sheet_rect = Rect::from_min_max(Pos2::new(screen.left(), sheet_top), screen.right_bottom());
    let mut result: Option<(R, bool, bool)> = None;
    egui::Area::new(Id::NULL.with(("npgo_sheet_area", spec.id)))
        .order(Order::Foreground)
        .fixed_pos(sheet_rect.min)
        .constrain(false)
        .interactable(true)
        .show(ctx, |ui| {
            widgets::glass_sheet_begin();
            ui.set_clip_rect(sheet_rect);
            let base = theme::surface();
            let corner = CornerRadius { nw: CORNER, ne: CORNER, sw: 0, se: 0 };
            ui.painter().add(
                egui::Shadow {
                    offset: [0, -4],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(70),
                }
                .as_shape(sheet_rect, corner),
            );
            ui.painter().rect_filled(
                sheet_rect,
                corner,
                Color32::from_rgb(base.r(), base.g(), base.b()),
            );
            ui.painter().rect_stroke(
                sheet_rect,
                corner,
                Stroke::new(1.0, theme::glass_rim()),
                egui::StrokeKind::Inside,
            );
            // The sheet itself takes every touch that lands on bare background.
            ui.interact(sheet_rect, Id::NULL.with(("npgo_sheet_body", spec.id)), Sense::click_and_drag());

            // Grabber.
            let grabber = Rect::from_center_size(
                Pos2::new(sheet_rect.center().x, sheet_rect.top() + 8.0),
                Vec2::new(38.0, 5.0),
            );
            ui.painter()
                .rect_filled(grabber, CornerRadius::same(3), theme::muted().gamma_multiply(0.55));

            let row_center = sheet_rect.top() + HEADER_TOP + PILL_HEIGHT / 2.0;
            fn pill(ui: &Ui, label: &str) -> f32 {
                let galley = ui.painter().layout_no_wrap(
                    label.to_owned(),
                    theme::font_semi(16.0),
                    theme::primary_text(),
                );
                (galley.size().x + 36.0).max(66.0)
            }
            let mut left = false;
            let mut right = false;
            let mut left_edge = sheet_rect.left() + SIDE;
            let mut right_edge = sheet_rect.right() - SIDE;
            if let Some(label) = spec.left {
                let width = pill(ui, label);
                let rect = Rect::from_min_size(
                    Pos2::new(left_edge, row_center - PILL_HEIGHT / 2.0),
                    Vec2::new(width, PILL_HEIGHT),
                );
                left = widgets::sheet_pill(ui, "left", rect, label, false);
                left_edge += width;
            }
            if let Some(label) = spec.right {
                let width = pill(ui, label);
                let rect = Rect::from_min_size(
                    Pos2::new(right_edge - width, row_center - PILL_HEIGHT / 2.0),
                    Vec2::new(width, PILL_HEIGHT),
                );
                right = widgets::sheet_pill(ui, "right", rect, label, true);
                right_edge -= width;
            }
            // Title, centred on the sheet and kept clear of the buttons.
            let room = (right_edge - left_edge - 16.0).max(40.0);
            let galley = ui.painter().layout(
                spec.title.to_owned(),
                theme::font_semi(17.0),
                theme::text_strong(),
                room.min(sheet_rect.width() - 2.0 * (SIDE + 80.0)).max(60.0),
            );
            let title_pos = Pos2::new(
                (sheet_rect.center().x - galley.size().x / 2.0)
                    .clamp(left_edge + 8.0, (right_edge - 8.0 - galley.size().x).max(left_edge + 8.0)),
                row_center - galley.size().y / 2.0,
            );
            ui.painter().galley(title_pos, galley, theme::text_strong());

            // Body.
            let body_top = sheet_rect.top() + BODY_TOP;
            let bottom_pad = keyboard.max(18.0 + home_indicator) + 18.0;
            let body_rect = Rect::from_min_max(
                Pos2::new(sheet_rect.left() + SIDE, body_top),
                Pos2::new(sheet_rect.right() - SIDE, sheet_rect.bottom()),
            );
            // The scroll view runs to the sheet's true bottom edge (the bottom margin is space at the
            // end of the content): a view that stopped above it cut rows off in a hard line.
            let view_height = body_rect.height().max(40.0);
            let mut body_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            body_ui.set_clip_rect(Rect::from_min_max(
                Pos2::new(sheet_rect.left(), body_top),
                sheet_rect.right_bottom(),
            ));
            let scrolling = matches!(state.mode, Mode::Scrolling { .. }) || state.scroll_velocity.abs() > 30.0;
            let mut area = egui::ScrollArea::vertical()
                .id_salt(("npgo_sheet_scroll", spec.id))
                .max_height(view_height)
                .auto_shrink([false, true])
                .scroll_source(egui::scroll_area::ScrollSource {
                    drag: egui::scroll_area::DragScroll::Never,
                    ..Default::default()
                });
            if scrolling {
                area = area.vertical_scroll_offset(state.scroll);
            }
            let output = area.show(&mut body_ui, |ui| {
                ui.set_width(body_rect.width());
                let value = body(ui);
                ui.add_space(8.0 + bottom_pad);
                value
            });
            if !scrolling {
                state.scroll = output.state.clamped_offset().y;
            }
            state.max_scroll = (output.content_size.y - output.inner_rect.height()).max(0.0);
            state.at_top = state.scroll <= 1.0;
            result = Some((output.inner, left, right));
        });

    widgets::mark_sheet(sheet_rect);
    if animating {
        ctx.request_repaint();
    }
    let asked_to_close = result
        .as_ref()
        .is_some_and(|(_, left, right)| *left || (*right && spec.right_closes));
    if (outside_tap || asked_to_close) && state.mode != Mode::Closing {
        state.mode = Mode::Closing;
        state.velocity = 0.0;
    }
    ctx.data_mut(|data| data.insert_temp(state_id, state));
    if closed {
        ctx.data_mut(|data| data.remove::<State>(state_id));
    }
    let (inner, left, right) = result.expect("the sheet body always runs");
    Out { inner, left, right, closed }
}

/// Forget a sheet's state (so it opens fresh next time).
pub fn reset(ctx: &Context, id: &str) {
    ctx.data_mut(|data| data.remove::<State>(key(id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_release_settles_on_the_nearest_stop() {
        let stops = [400.0, 760.0];
        assert_eq!(pick_rest(430.0, 0.0, &stops), Rest::Detent(0));
        assert_eq!(pick_rest(700.0, 0.0, &stops), Rest::Detent(1));
        assert_eq!(pick_rest(60.0, 0.0, &stops), Rest::Dismiss);
    }

    #[test]
    fn a_flick_carries_the_sheet_past_the_nearest_stop() {
        let stops = [400.0, 760.0];
        assert_eq!(pick_rest(430.0, 1600.0, &stops), Rest::Detent(1));
        assert_eq!(pick_rest(430.0, -1800.0, &stops), Rest::Dismiss);
        assert_eq!(pick_rest(760.0, -1800.0, &stops), Rest::Detent(0));
    }

    #[test]
    fn the_spring_settles_without_overshooting_much() {
        let (mut value, mut velocity) = (0.0_f32, 0.0_f32);
        let mut peak = 0.0_f32;
        for _ in 0..180 {
            spring(&mut value, &mut velocity, 400.0, 1.0 / 60.0);
            peak = peak.max(value);
        }
        assert!((value - 400.0).abs() < 0.5, "settled at {value}");
        assert!(peak < 404.0, "overshot to {peak}");
    }

    fn run(ctx: &Context, body: impl FnOnce(&mut Ui)) -> Out<()> {
        let mut body = Some(body);
        let mut out = None;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(390.0, 844.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            out = Some(show(
                ui.ctx(),
                Spec { id: "t", title: "Add class", left: Some("Cancel"), right: Some("Add"), medium: 0.55, right_closes: false },
                |ui| {
                    if let Some(body) = body.take() {
                        body(ui);
                    }
                },
            ));
        });
        output.textures_delta.clear();
        out.expect("frame ran")
    }

    #[test]
    fn the_sheet_opens_from_the_bottom_and_marks_itself() {
        let ctx = Context::default();
        assert!(!is_open(&ctx), "no sheet has been drawn yet");
        let first = run(&ctx, |ui| {
            ui.label("hello");
        });
        assert!(!first.closed && !first.left && !first.right);
        assert!(widgets::sheet_shown());
        assert!(is_open(&ctx), "a sheet that was just drawn counts as up");
        let state: State = ctx.data(|data| data.get_temp(key("t"))).unwrap();
        assert!(state.height >= 0.0);
        reset(&ctx, "t");
        assert!(ctx.data(|data| data.get_temp::<State>(key("t"))).is_none());
    }
}
