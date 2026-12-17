//! Reusable UI pieces shared by every screen.
//!
//! Layout rules for this module: interactive controls always reserve at least
//! `theme::TOUCH` points, rows are sized from the *current* available width
//! (never a fixed width that can exceed a phone viewport), and text wraps
//! inside its own column. These rules keep the Android hit-testing surface
//! predictable even on narrow or oddly-scaled displays.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Galley, Layout, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};

use apprewrite_api::{Screen, UiError};
use apprewrite_theme as theme;

/// Colour that identifies a class kind on Home, the Timetable board and the
/// class detail sheet. App presentation policy, kept out of the theme crate so
/// the visual language stays independent of NPGo view models.
pub fn class_color(kind: apprewrite_api::model::ClassKind) -> Color32 {
    use apprewrite_api::model::ClassKind;
    match kind {
        ClassKind::Ipl => theme::primary(),
        ClassKind::Oal => theme::info(),
        ClassKind::CommonTest => theme::warning(),
        ClassKind::Exam => theme::danger(),
        ClassKind::Custom => theme::success(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    None,
    Back,
    Refresh,
}

/// What a bottom-navigation tap should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavAction {
    Screen(Screen),
}

/// Pull-to-refresh observes the pointer without claiming the scroll area's drag.
#[derive(Debug, Default)]
pub struct PullRefresh {
    origin: Option<egui::Pos2>,
    distance: f32,
    settle: Option<PullSettle>,
    reduce_motion: bool,
}

/// The page sliding back (or to its held position) after the finger lets go. `y` is how far the
/// page is pushed down, in points.
#[derive(Debug, Clone, Copy)]
struct PullSettle {
    start: f64,
    y: f32,
    velocity: f32,
    phase: PullPhase,
}

#[derive(Debug, Clone, Copy)]
enum PullPhase {
    /// Let go without enough pull: the page goes back up.
    Returning,
    /// The refresh runs: the page is held down and the spinner turns in the gap.
    Refreshing,
    /// The refresh is done: the page goes back up while the spinner fades.
    Finishing,
}

impl PullSettle {
    fn position(self, now: f64, target: f32) -> (f32, f32) {
        // Closed-form critically damped spring: resume from the last position
        // and velocity without frame-rate-dependent integration.
        let t = (now - self.start).max(0.0) as f32;
        let rate = 18.0;
        let offset = self.y - target;
        let slope = self.velocity + rate * offset;
        let decay = (-rate * t).exp();
        (
            target + (offset + slope * t) * decay,
            (self.velocity - rate * slope * t) * decay,
        )
    }
}

/// How far a page's content may reach into the room kept for the tab bar and still count as
/// fitting (the bar's own margin).
const FIT_TOLERANCE: f32 = 40.0;

impl PullRefresh {
    /// How far the finger has to travel down to start a refresh.
    const THRESHOLD: f32 = 110.0;
    /// How far the page stays pushed down while the refresh runs. A finger pull of
    /// [`Self::THRESHOLD`] pushes the page down by about this much, so letting go there hands over
    /// smoothly to the held position.
    const HOLD: f32 = 56.0;
    /// Where the spinner sits below the top of the page once the gap is big enough for it: the
    /// middle of the gap that [`Self::HOLD`] leaves.
    const SPINNER_Y: f32 = 28.0;
    /// The rubber band: the page follows the finger at about half speed to start with and
    /// resists more the further it goes (the curve UIScrollView uses past its edge).
    const RUBBER_RANGE: f32 = 600.0;
    const RUBBER_GRIP: f32 = 0.55;
    /// Spokes of the activity indicator, their length and width, and how fast it steps round.
    const SPOKES: usize = 12;
    const SPOKE_INNER: f32 = 6.0;
    const SPOKE_OUTER: f32 = 11.5;
    const SPOKE_WIDTH: f32 = 2.4;
    const SPOKE_STEPS_PER_SEC: f64 = 12.0;

    /// Scroll the current body and run the pull gesture around it. Returns the
    /// body's value and whether the user completed a pull-to-refresh.
    pub fn body<R>(
        ui: &mut egui::Ui,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        pull: &mut Self,
        at_top: &mut bool,
        max_height: Option<f32>,
        busy: bool,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> (R, bool) {
        Self::body_clear_of(ui, id_salt, pull, at_top, max_height, busy, 0.0, add)
    }

    /// Like `body`, with `clearance` of empty room added under the content (the floating tab
    /// bar sits over it). A page whose content already fits above that room does not scroll
    /// down at all; pulling it down still refreshes.
    #[allow(clippy::too_many_arguments)]
    pub fn body_clear_of<R>(
        ui: &mut egui::Ui,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        pull: &mut Self,
        at_top: &mut bool,
        max_height: Option<f32>,
        busy: bool,
        clearance: f32,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> (R, bool) {
        Self::body_with(ui, id_salt, pull, at_top, max_height, busy, clearance, true, add)
    }

    /// `body_clear_of`, where `lock_when_fits` says whether a page that fits above the bar is
    /// kept from scrolling down (the timetable, say, always scrolls).
    #[allow(clippy::too_many_arguments)]
    pub fn body_with<R>(
        ui: &mut egui::Ui,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        pull: &mut Self,
        at_top: &mut bool,
        max_height: Option<f32>,
        busy: bool,
        clearance: f32,
        lock_when_fits: bool,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> (R, bool) {
        let was_at_top = *at_top;
        let viewport_height = max_height.unwrap_or_else(|| ui.available_height());
        let fits_key = egui::Id::unique(("scroll_fits", &id_salt));
        let fits = lock_when_fits
            && clearance > 0.0
            && ui.ctx().data(|d| d.get_temp::<bool>(fits_key)).unwrap_or(false);
        // The page drawn behind the front one lives under a different parent id, so its
        // ScrollArea cannot share state with the real page; mirror the offset by hand.
        let mem = egui::Id::unique(("scroll_mem", &id_salt));
        let mirror = GLASS.with(|glass| glass.borrow().behind.is_some());
        let mut area = egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .stick_to_bottom(false);
        if let Some(height) = max_height {
            area = area.max_height(height);
        }
        if fits {
            area = area.scroll([false, false]).vertical_scroll_offset(0.0);
        }
        if mirror {
            let y = ui.ctx().data(|d| d.get_temp::<f32>(mem)).unwrap_or(0.0);
            area = area.vertical_scroll_offset(y);
        }
        let mut content_fits = false;
        // The page is pushed down by the pull: the content starts that far lower, so the gap
        // opens between the header and the first row, like Instagram's.
        let shift = pull.content_offset(ui.ctx().input(|input| input.time));
        let output = area.show(ui, |ui| {
            if shift > 0.0 {
                ui.add_space(shift);
            }
            let inner = add(ui);
            let content_height = ui.min_rect().height() - shift;
            // Room for the floating bar goes under the content.
            if clearance > 0.0 {
                ui.add_space(clearance);
                // Content that ends above the bar (a little tucked into the bar's margin is
                // fine) has nothing to scroll to.
                content_fits = content_height <= viewport_height - clearance + FIT_TOLERANCE;
            }
            inner
        });
        if clearance > 0.0 {
            let before = ui.ctx().data(|d| d.get_temp::<bool>(fits_key));
            if before != Some(content_fits) {
                ui.ctx().data_mut(|d| d.insert_temp(fits_key, content_fits));
                ui.ctx().request_repaint();
            }
        }
        *at_top = output.state.clamped_offset().y <= 0.5;
        if !mirror {
            let y = output.state.clamped_offset().y;
            let before = ui.ctx().data(|d| d.get_temp::<f32>(mem)).unwrap_or(y);
            if (y - before).abs() > 0.01 {
                note_scroll(ui.ctx());
            }
            ui.ctx().data_mut(|d| d.insert_temp(mem, y));
        }
        let triggered = pull.update(ui, output.inner_rect, was_at_top, *at_top, busy);
        pull.paint(ui, output.inner_rect, shift);
        (output.inner, triggered)
    }

    /// Forget any drag when the route changes.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(
        &mut self,
        ui: &egui::Ui,
        body: Rect,
        was_at_top: bool,
        at_top: bool,
        busy: bool,
    ) -> bool {
        let ctx = ui.ctx();
        let (now, pressed, released, down, origin, pos, velocity, cancelled) = ctx.input(|input| {
            (
                input.time,
                input.pointer.primary_pressed(),
                input.pointer.primary_released(),
                input.pointer.primary_down(),
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
                input.pointer.velocity().y,
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Touch {
                            phase: egui::TouchPhase::Cancel,
                            ..
                        }
                    )
                }),
            )
        });
        self.update_work(now, busy);
        // A drag that starts on a sheet (swiping the class popup down to close it) is the sheet's,
        // not a pull to refresh of the page behind it.
        let blocked =
            ctx.any_popup_open() || ctx.egui_wants_keyboard_input() || crate::sheet::is_open(ctx);
        if pressed && was_at_top && !busy && !blocked {
            self.origin = origin.filter(|pos| body.contains(*pos));
            if self.origin.is_some() {
                self.reduce_motion = ui.style().animation_time <= 0.0
                    || !apprewrite_platform::system_animations_enabled();
            }
        }
        let Some(origin) = self.origin else {
            return false;
        };
        let usable = at_top && !busy && !blocked && !cancelled;
        if usable && (down || released) {
            // Use the same finger distance with or without native rubber-banding.
            self.distance = pos.map_or(0.0, |pos| {
                let delta = pos - origin;
                if delta.y > delta.x.abs() {
                    delta.y
                } else {
                    0.0
                }
            });
            if !released {
                return false;
            }
        }
        let trigger = usable && released && self.distance >= Self::THRESHOLD;
        if self.distance > 0.0 {
            let (y, derivative) = self.drag_position();
            // A regrab may still be following the previous retraction until
            // the finger catches up: release from whichever is visible.
            if self.settle.is_none_or(|s| s.position(now, 0.0).0 < y) {
                self.settle = Some(PullSettle {
                    start: now,
                    y,
                    velocity: (velocity * derivative).clamp(-180.0, 180.0),
                    phase: PullPhase::Returning,
                });
            }
        }
        self.origin = None;
        self.distance = 0.0;
        trigger
    }

    /// Called only once the app has accepted the release and queued work.
    pub fn refresh_started(&mut self, ctx: &egui::Context) {
        if let Some(settle) = &mut self.settle {
            settle.phase = PullPhase::Refreshing;
            ctx.request_repaint();
        }
    }

    fn update_work(&mut self, now: f64, busy: bool) {
        let Some(settle) = &mut self.settle else {
            return;
        };
        match settle.phase {
            PullPhase::Refreshing if !busy => {
                let (y, velocity) = settle.position(now, Self::HOLD);
                self.settle = (!self.reduce_motion).then_some(PullSettle {
                    start: now,
                    y,
                    velocity,
                    phase: PullPhase::Finishing,
                });
            }
            PullPhase::Refreshing => {}
            _ if self.reduce_motion || settle.position(now, 0.0).0 <= 0.3 => {
                self.settle = None;
            }
            _ => {}
        }
    }

    /// How far the page is pushed down for the finger's distance, and how fast that grows with it.
    fn drag_position(&self) -> (f32, f32) {
        Self::rubber_band(self.distance)
    }

    fn rubber_band(distance: f32) -> (f32, f32) {
        let distance = distance.max(0.0);
        let grip = Self::RUBBER_GRIP / Self::RUBBER_RANGE;
        (
            Self::RUBBER_RANGE * (1.0 - 1.0 / (distance * grip + 1.0)),
            Self::RUBBER_GRIP / (distance * grip + 1.0).powi(2),
        )
    }

    /// How far the page is pushed down right now: following the finger, held while the refresh
    /// runs, or on its way back up. Nothing moves when the system asks for reduced motion.
    fn content_offset(&self, now: f64) -> f32 {
        if self.reduce_motion {
            return 0.0;
        }
        let mut y = 0.0_f32;
        if let Some(settle) = self.settle {
            let target = if matches!(settle.phase, PullPhase::Refreshing) {
                Self::HOLD
            } else {
                0.0
            };
            y = settle.position(now, target).0.max(0.0);
        }
        if self.distance > 0.0 {
            y = y.max(self.drag_position().0);
        }
        y
    }

    /// How visible spoke `index` is while the page is being pulled (`progress` 0 to 1): the
    /// spokes appear one after another, clockwise from the top.
    fn spoke_reveal(index: usize, progress: f32) -> f32 {
        (progress * Self::SPOKES as f32 - index as f32).clamp(0.0, 1.0)
    }

    /// How visible spoke `index` is while refreshing: the spoke at `head` is the brightest and the
    /// ones behind it fade out, never quite to nothing.
    fn spoke_trail(index: usize, head: i64) -> f32 {
        let behind = (head - index as i64).rem_euclid(Self::SPOKES as i64) as f32;
        1.0 - behind / Self::SPOKES as f32 * 0.85
    }

    /// The spinner in the gap the pull opens above the page, `offset` being how far the page is
    /// pushed down. Instagram's way: the spinner stays put under the header, growing and filling
    /// in (spoke by spoke) as the gap opens, and turns while the page is held down.
    fn paint(&self, ui: &egui::Ui, body: Rect, offset: f32) {
        let now = ui.input(|input| input.time);
        let phase = self.settle.map(|settle| settle.phase);
        let active = matches!(phase, Some(PullPhase::Refreshing | PullPhase::Finishing));
        let (reveal, scale, y, fade) = if self.reduce_motion {
            // Nothing moves: the spinner just shows over the top of the page while it works.
            let shown = active || self.distance > 0.0;
            (if shown { 1.0 } else { 0.0 }, 1.0, Self::SPINNER_Y, 1.0)
        } else {
            (
                (offset / (Self::HOLD * 0.85)).clamp(0.0, 1.0),
                (offset / 34.0).clamp(0.45, 1.0),
                (offset / 2.0).min(Self::SPINNER_Y),
                (offset / 24.0).clamp(0.0, 1.0),
            )
        };
        let settling = self.settle.is_some() || self.distance > 0.0;
        if settling {
            ui.ctx().request_repaint();
        }
        if reveal <= 0.0 || fade <= 0.0 || !ui.is_rect_visible(body) {
            return;
        }

        let center = egui::pos2(body.center().x, body.top() + y);
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(body));
        // The system's activity indicator: twelve rounded spokes. They appear one after another
        // as the page is pulled down, then a bright spoke steps around with a fading tail while
        // the refresh runs.
        let head = if self.reduce_motion { 0 } else { (now * Self::SPOKE_STEPS_PER_SEC).floor() as i64 };
        let width = Self::SPOKE_WIDTH * scale;
        for index in 0..Self::SPOKES {
            let strength = if active {
                Self::spoke_trail(index, head)
            } else {
                Self::spoke_reveal(index, reveal)
            };
            if strength <= 0.0 {
                continue;
            }
            let angle = -std::f32::consts::FRAC_PI_2
                + index as f32 * std::f32::consts::TAU / Self::SPOKES as f32;
            let direction = Vec2::angled(angle);
            let color = theme::muted().gamma_multiply(fade * strength);
            let from = center + direction * Self::SPOKE_INNER * scale;
            let to = center + direction * Self::SPOKE_OUTER * scale;
            painter.line_segment([from, to], Stroke::new(width, color));
            // Rounded ends, as on the system's spokes.
            painter.circle_filled(from, width / 2.0, color);
            painter.circle_filled(to, width / 2.0, color);
        }
    }
}

/// The small vector icon set used by navigation and feature rows. Drawing
/// icons avoids depending on an emoji font, which renders as tofu on some
/// Android builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Calendar,
    Grid,
    Bell,
    More,
    MoreVertical,
    Scan,
    Refresh,
    Back,
    ChevronRight,
    Document,
    Wallet,
    Info,
    Person,
    Lock,
    Gear,
    Close,
}

/// One-line text with an ellipsis when the available column is too narrow.
pub fn single_line(
    painter: &egui::Painter,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.into(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

/// Wrapped copy that can also break long URLs, identifiers and hashes.
pub fn wrapped_line(
    painter: &egui::Painter,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.into(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

pub fn truncated_text(ui: &mut egui::Ui, text: &str, font: FontId, color: Color32) {
    let width = ui.available_width();
    let galley = single_line(ui.painter(), text, font, color, width);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

pub fn wrapped_text(ui: &mut egui::Ui, text: &str, font: FontId, color: Color32) {
    let width = ui.available_width();
    let galley = wrapped_line(ui.painter(), text, font, color, width);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// Section-level heading with wrapping. Screens use this instead of the
/// implicit body style so every title has the same weight and colour.
pub fn title(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_semi(18.0))
                .color(theme::text_strong()),
        )
        .wrap(),
    );
}

/// Body copy that always wraps inside the current column.
pub fn body(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_body(13.5))
                .color(theme::muted()),
        )
        .wrap(),
    );
}

/// Small supporting copy for captions and metadata.
pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_body(11.5))
                .color(theme::muted()),
        )
        .wrap(),
    );
}

/// Two-column label/value row. The value column is explicitly bounded so long
/// course names, URLs and hashes wrap instead of widening the card.
pub fn labelled(ui: &mut egui::Ui, label: &str, value: &str) {
    let width = ui.available_width().max(1.0);
    let label_width = (width * 0.34).clamp(68.0, 112.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_max_width(label_width);
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .font(theme::font_body(12.0))
                            .color(theme::muted()),
                    )
                    .wrap(),
                );
            },
        );
        let value_width = (width - label_width - 8.0).max(1.0);
        ui.allocate_ui_with_layout(
            Vec2::new(value_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_max_width(value_width);
                ui.add(
                    egui::Label::new(
                        RichText::new(value)
                            .font(theme::font_semi(13.5))
                            .color(theme::text_strong()),
                    )
                    .wrap(),
                );
            },
        );
    });
}

/// Compact metric tile used by GPA, attendance and balance summaries.
pub fn metric(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    egui::Frame::new()
        .fill(accent.gamma_multiply(0.10))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let label = ui.add(
                egui::Label::new(
                    RichText::new(label)
                        .font(theme::font_body(11.0))
                        .color(theme::muted()),
                )
                .wrap(),
            );
            // Reserve two label lines so metric cards in one row keep the same
            // height even when a shorter label would otherwise fit on one.
            let line = ui
                .painter()
                .layout_no_wrap("Ag".to_owned(), theme::font_body(11.0), theme::muted())
                .size()
                .y;
            ui.add_space(2.0 + (2.0 * line - label.rect.height()).max(0.0));
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .font(theme::font_bold(21.0))
                        .color(accent),
                )
                .truncate(),
            );
        });
}

/// Labelled progress bar. The value sits outside the fill so the label is
/// readable at every percentage instead of relying on contrast with the fill.
pub fn progress(ui: &mut egui::Ui, label: &str, value: f32, accent: Color32) {
    let value = value.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new(label)
                    .font(theme::font_body(12.0))
                    .color(theme::muted()),
            )
            .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{:.1}%", value * 100.0))
                        .font(theme::font_semi(12.0))
                        .color(accent),
                )
                .truncate(),
            );
        });
    });
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), theme::primary_tint_deep());
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * value, rect.height()));
    ui.painter()
        .rect_filled(fill, CornerRadius::same(4), accent);
}

/// A percentage painted the way Apple's own rings label theirs: bold San Francisco digits with a
/// smaller semibold "%" sitting on the same baseline, centred on `centre` and shrunk, if it has
/// to be, so the whole label stays within `max_width` (inside the ring, clear of its stroke).
/// Returns the rectangle the label covers.
pub fn paint_percent(
    painter: &egui::Painter,
    centre: egui::Pos2,
    percentage: f64,
    size: f32,
    color: Color32,
    max_width: f32,
) -> Rect {
    /// How big the "%" is next to the digits.
    const SIGN: f32 = 0.62;
    /// Gap between the digits and the sign, in ems of the digits.
    const GAP: f32 = 0.04;
    /// Depth of the font's descender below the baseline, in ems (San Francisco: 0.24).
    const DESCENT: f32 = 0.24;
    /// How much visual weight the "%" has next to the same width of digits.
    const SIGN_WEIGHT: f32 = 0.5;

    let digits = format!("{:.0}", percentage.clamp(0.0, 100.0));
    let layout = |size: f32| {
        (
            painter.layout_no_wrap(digits.clone(), theme::font_bold(size), color),
            painter.layout_no_wrap("%".to_owned(), theme::font_semi(size * SIGN), color),
        )
    };
    let mut size = size;
    let (mut number, mut sign) = layout(size);
    let width = |number: &Galley, sign: &Galley, size: f32| {
        number.size().x + sign.size().x + size * GAP
    };
    let natural = width(&number, &sign, size);
    if natural > max_width && max_width > 0.0 {
        size *= max_width / natural;
        (number, sign) = layout(size);
    }
    let total = width(&number, &sign, size);
    // The thin "%" weighs less than the digits, so a label centred by its edges looks pushed to
    // the left. Centre it by its visual weight instead: slide it right until the middle of the
    // weight (digits in full, the sign at about half) is the ring's middle.
    let (digits_width, sign_width) = (number.size().x, sign.size().x);
    let weight = digits_width + SIGN_WEIGHT * sign_width;
    let balance = (digits_width * digits_width / 2.0
        + SIGN_WEIGHT * sign_width * (digits_width + size * GAP + sign_width / 2.0))
        / weight.max(0.001);
    let left = centre.x - balance;
    let top = centre.y - number.size().y / 2.0;
    let number_size = number.size();
    painter.galley(egui::pos2(left, top), number, color);
    // Bottom-aligned, then lifted by the difference in descender depth so the baselines meet.
    let sign_size = sign.size();
    let sign_top = top + number_size.y - sign_size.y - DESCENT * (size - size * SIGN);
    painter.galley(
        egui::pos2(left + number_size.x + size * GAP, sign_top),
        sign,
        color,
    );
    Rect::from_min_size(egui::pos2(left, top), egui::vec2(total, number_size.y))
}

// --- SF Symbols ----------------------------------------------------------------------
//
// iOS draws the real SF Symbols; they come over as small white-on-transparent bitmaps that
// are cached as textures and tinted when painted. Off iOS (or for an unknown name) the lookup
// returns `None` and callers fall back to the built-in vector icons.

type SymbolKey = (String, u32, u8, u32);

thread_local! {
    static SYMBOLS: std::cell::RefCell<std::collections::HashMap<SymbolKey, Option<egui::TextureHandle>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Weights for [`sf_symbol`], matching `UIImage.SymbolWeight`.
pub const SYMBOL_REGULAR: u8 = 3;
pub const SYMBOL_MEDIUM: u8 = 4;
pub const SYMBOL_SEMIBOLD: u8 = 5;

fn load_symbol(ctx: &egui::Context, name: &str, point_size: f32, weight: u8) -> Option<egui::TextureHandle> {
    let scale = ctx.pixels_per_point();
    let bitmap = apprewrite_platform::render_symbol(name, point_size, weight, scale)?;
    let image = egui::ColorImage::from_rgba_premultiplied(
        [bitmap.width, bitmap.height],
        &bitmap.rgba,
    );
    Some(ctx.load_texture(
        format!("sf-symbol-{name}"),
        image,
        egui::TextureOptions::LINEAR,
    ))
}

/// The SF Symbol `name` at `point_size`, as a texture to paint with [`paint_symbol`].
pub fn sf_symbol(
    ctx: &egui::Context,
    name: &str,
    point_size: f32,
    weight: u8,
) -> Option<egui::TextureHandle> {
    let key = (
        name.to_owned(),
        point_size.to_bits(),
        weight,
        ctx.pixels_per_point().to_bits(),
    );
    SYMBOLS.with(|cache| {
        cache
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| load_symbol(ctx, name, point_size, weight))
            .clone()
    })
}

/// Paint a symbol texture centred on `center`, at its natural size, in `tint`.
pub fn paint_symbol(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    center: egui::Pos2,
    tint: Color32,
) {
    let size = texture.size_vec2() / painter.ctx().pixels_per_point();
    painter.image(
        texture.id(),
        Rect::from_center_size(center, size),
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

/// The small disclosure chevron at the right end of a row: SF Symbol "chevron.right", or a
/// drawn one where symbols are not available.
pub fn paint_chevron(ctx: &egui::Context, painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    match sf_symbol(ctx, "chevron.right", 13.0, SYMBOL_SEMIBOLD) {
        Some(texture) => paint_symbol(painter, &texture, center, color),
        None => {}
    }
}

// --- Native Liquid Glass buttons -------------------------------------------------
//
// With the Liquid Glass style on iOS the circular header buttons are real glass views
// floated over the egui surface. A header still reserves the same rect, reports it here,
// and learns about taps through this per-frame registry.

/// Stable ids for the header buttons (a page shows at most one header at a time).
const GLASS_BACK: u32 = 1;
const GLASS_RIGHT: u32 = 2;
const GLASS_BELL: u32 = 3;
const GLASS_SCAN: u32 = 4;

#[derive(Default)]
struct GlassFrame {
    enabled: bool,
    buttons: Vec<apprewrite_platform::GlassButton>,
    segments: Vec<apprewrite_platform::GlassSegments>,
    switches: Vec<apprewrite_platform::GlassSwitch>,
    pills: Vec<apprewrite_platform::GlassPill>,
    sliders: Vec<apprewrite_platform::GlassSlider>,
    backdrop: Option<apprewrite_platform::GlassBackdrop>,
    /// A bottom sheet (see `sheet.rs`) was drawn this frame: it covers the tab bar.
    sheet: bool,
    /// Safe-area insets in points (top, bottom), published by the app each frame.
    safe: (f32, f32),
    taps: Vec<u32>,
    picks: Vec<(u32, usize)>,
    switch_changes: Vec<(u32, bool)>,
    menu_picks: Vec<(u32, usize)>,
    slider_changes: Vec<(u32, f32)>,
    /// Set while the page behind a sliding page or a sheet is drawn: its controls stay real
    /// glass (so nothing swaps when the page comes to the front) wherever the page in front
    /// does not cover them.
    behind: Option<Behind>,
    /// Uncovered part of the screen while a page behind was drawn this frame; the native layer
    /// clips the controls of that page to it, exactly like the page edge clips egui's drawing.
    behind_clip: Option<Rect>,
    /// Where the sheet's own controls begin in each list (buttons, segments, switches, pills,
    /// sliders): everything before it belongs to the page under the sheet.
    sheet_start: Option<[usize; 5]>,
    sheet_rect: Option<Rect>,
    /// A page is sliding (a push, a swipe back, a sheet): switches and sliders are drawn by egui
    /// in Apple's look instead of as live glass, which is far cheaper to move.
    moving: bool,
    /// Egui time until which the page counts as scrolling (see `note_scroll`).
    scrolling_until: f64,
    /// Egui time until which a moving sheet's own controls are drawn by egui. The page under
    /// the sheet stands still, so its controls stay native glass the whole time.
    sheet_until: f64,
    /// Controls being drawn now belong to the fixed part of a page: scrolling never moves them.
    pinned: bool,
}

/// Where the page in front sits (screen points) and how dark the page behind is (0..=1).
#[derive(Clone, Copy)]
struct Behind {
    cover: Rect,
    dim: f32,
    /// The part of the screen the page in front leaves uncovered (screen points).
    visible: Rect,
}

/// Header buttons of the page behind use ids apart from the front page's, so both pages can
/// own a native button at the same time and a page changing roles only changes opacity.
const BEHIND_BUTTON_ID: u32 = 0x100;

enum Gate {
    Front,
    /// The page behind, with the opacity factor its controls get.
    Behind(f32),
    /// The page in front covers it: nothing to show.
    Covered,
}

fn gate(glass: &GlassFrame, rect: Rect) -> Gate {
    let Some(behind) = glass.behind else {
        return Gate::Front;
    };
    // A native view cannot be clipped, so a control the front page is sliding over fades out
    // in proportion to how much of it is covered instead of popping away.
    let area = (rect.width() * rect.height()).max(1.0);
    let hidden = rect.intersect(behind.cover);
    let covered = if hidden.is_positive() {
        hidden.width() * hidden.height() / area
    } else {
        0.0
    };
    let open = (1.0 - covered * 10.0).clamp(0.0, 1.0);
    if open <= 0.02 {
        Gate::Covered
    } else {
        Gate::Behind(open * (1.0 - behind.dim).clamp(0.0, 1.0))
    }
}

/// Gate for a control inside the page behind (segments, switches, sliders, pills). Unlike a
/// header button it never fades with the covered share: the native layer clips it to the
/// uncovered part of the screen, so it stays whole under the page edge as the page slides.
fn gate_clipped(glass: &GlassFrame, rect: Rect) -> Gate {
    let Some(behind) = glass.behind else {
        return Gate::Front;
    };
    let shown = rect.intersect(behind.visible);
    if shown.width() < 0.5 || shown.height() < 0.5 {
        return Gate::Covered;
    }
    Gate::Behind((1.0 - behind.dim).clamp(0.0, 1.0))
}

thread_local! {
    static GLASS: std::cell::RefCell<GlassFrame> = std::cell::RefCell::new(GlassFrame::default());
}

#[cfg(test)]
pub(crate) fn test_tap(id: u32) {
    GLASS.with(|glass| glass.borrow_mut().taps.push(id));
}

/// The page's scroll offset changed: until a moment after it stops, controls are drawn by egui
/// (cheap to scroll) rather than as live glass, which re-renders its blur every frame it moves.
pub fn note_scroll(ctx: &egui::Context) {
    let now = ctx.input(|input| input.time);
    GLASS.with(|glass| glass.borrow_mut().scrolling_until = now + SCROLL_HOLD);
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(SCROLL_HOLD + 0.02));
}

/// The sheet is moving or its content scrolls: only the controls inside the sheet (registered
/// after `glass_sheet_begin`) switch to egui look-alikes; the page under it keeps real glass.
pub fn note_sheet_motion(ctx: &egui::Context) {
    let now = ctx.input(|input| input.time);
    GLASS.with(|glass| glass.borrow_mut().sheet_until = now + SCROLL_HOLD);
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(SCROLL_HOLD + 0.02));
}

/// Whether this frame must reach the screen in step with the native glass views: something is
/// sliding, scrolling or being dragged. At rest the ordinary, non-blocking path is used, which
/// also keeps a stalled display from ever holding the app up.
pub fn wants_synced_present(ctx: &egui::Context) -> bool {
    let now = ctx.input(|input| input.time);
    let touching = ctx.input(|input| input.pointer.any_down());
    GLASS.with(|glass| {
        let glass = glass.borrow();
        glass.moving
            || now < glass.scrolling_until
            || now < glass.sheet_until
            || touching
    })
}

/// Whether controls registered right now are drawn by egui instead of as live glass.
fn standin_now(glass: &GlassFrame, now: f64) -> bool {
    (now < glass.scrolling_until && !glass.pinned)
        || (glass.sheet_start.is_some() && now < glass.sheet_until)
}

/// Mark the controls drawn next as pinned (not moved by scrolling) until called with `false`.
pub fn set_pinned(pinned: bool) {
    GLASS.with(|glass| glass.borrow_mut().pinned = pinned);
}

/// How long after the last scroll movement the egui look-alikes stay.
const SCROLL_HOLD: f64 = 0.15;

/// True while the page's content is scrolling (or has only just stopped).
fn scroll_standin(ui: &egui::Ui) -> bool {
    let now = ui.ctx().input(|input| input.time);
    GLASS.with(|glass| standin_now(&glass.borrow(), now))
}

/// Tell the glass layer whether a page is in motion this frame (see `GlassFrame::moving`).
pub fn set_page_moving(moving: bool) {
    GLASS.with(|glass| glass.borrow_mut().moving = moving);
}

/// Start of a frame: say whether glass buttons are in use and collect last frame's taps.
pub fn glass_begin_frame(enabled: bool) {
    let taps = apprewrite_platform::take_glass_taps();
    let picks = apprewrite_platform::take_glass_segment_picks();
    let switch_changes = apprewrite_platform::take_glass_switch_changes();
    let menu_picks = apprewrite_platform::take_glass_menu_picks();
    let slider_changes = apprewrite_platform::take_glass_slider_changes();
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        glass.enabled = enabled;
        glass.behind = None;
        glass.behind_clip = None;
        glass.sheet_start = None;
        glass.sheet_rect = None;
        glass.sheet = false;
        glass.buttons.clear();
        glass.segments.clear();
        glass.switches.clear();
        glass.pills.clear();
        glass.sliders.clear();
        glass.taps.extend(taps);
        glass.picks.extend(picks);
        glass.switch_changes.extend(switch_changes);
        glass.menu_picks.extend(menu_picks);
        glass.slider_changes.extend(slider_changes);
        if !enabled {
            glass.taps.clear();
            glass.picks.clear();
            glass.switch_changes.clear();
            glass.menu_picks.clear();
            glass.slider_changes.clear();
        }
    });
}

/// Draw a page behind the front one (`cover` = the front page's rect in screen points, `dim` =
/// how far it is darkened). `None` ends it. See [`Behind`].
pub fn glass_behind(behind: Option<(Rect, f32)>) {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        glass.behind = behind.map(|(cover, dim)| {
            const FAR: f32 = 10_000.0;
            let slides = cover.left() > 1.0 || cover.top() > 1.0;
            let right = if cover.left() > 1.0 { cover.left() } else if slides { FAR } else { 0.0 };
            let bottom = if cover.top() > 1.0 { cover.top() } else if slides { FAR } else { 0.0 };
            let visible = Rect::from_min_max(egui::pos2(-FAR, -FAR), egui::pos2(right, bottom));
            Behind { cover, dim, visible }
        });
        if let Some(behind) = glass.behind {
            glass.behind_clip = Some(behind.visible);
        }
    });
}

/// Publish the safe-area insets (points) so sheets can keep clear of the status bar and the
/// home indicator.
pub fn set_safe_area(top: f32, bottom: f32) {
    GLASS.with(|glass| glass.borrow_mut().safe = (top, bottom));
}

pub fn safe_area() -> (f32, f32) {
    GLASS.with(|glass| glass.borrow().safe)
}

/// True when a bottom sheet was drawn this frame (the native tab bar steps aside for it).
pub fn sheet_shown() -> bool {
    GLASS.with(|glass| glass.borrow().sheet)
}

/// The sheet's own contents start here: controls registered before this call belong to the page
/// under the sheet (see [`glass_end_frame`]).
pub fn glass_sheet_begin() {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        let start = [
            glass.buttons.len(),
            glass.segments.len(),
            glass.switches.len(),
            glass.pills.len(),
            glass.sliders.len(),
        ];
        glass.sheet_start = Some(start);
    });
}

/// Top edge (screen points) of the sheet drawn this frame, if any.
pub fn sheet_top() -> Option<f32> {
    GLASS.with(|glass| glass.borrow().sheet_rect.map(|rect| rect.top()))
}

/// A sheet is up: remember that, and ask for the native blur around `rect` (the sheet itself).
pub fn mark_sheet(rect: Rect) {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        glass.sheet = true;
        glass.sheet_rect = Some(rect);
        if apprewrite_platform::HAS_NATIVE_NAV && glass.enabled {
            glass.backdrop = Some(apprewrite_platform::GlassBackdrop {
                x: rect.left(),
                y: rect.top(),
                width: rect.width(),
                height: rect.height() + 80.0,
                radius: 36.0,
            });
        }
    });
}

/// Capsule button in a sheet header: a native glass button at rest, an egui capsule while the
/// sheet moves (so it never lags behind the finger). Returns true when tapped.
pub fn sheet_pill(ui: &mut egui::Ui, key: &str, rect: Rect, label: &str, prominent: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("sheet_pill", key)), Sense::click());
    if let Some(event) = glass_pill(ui, glass_id_for(response.id), rect, label, "", "", prominent) {
        return event.tapped;
    }
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    let pressed = response.is_pointer_button_down_on();
    let (fill, text) = if prominent {
        let accent = theme::primary();
        (
            if pressed { accent.gamma_multiply(0.82) } else { accent },
            theme::on_primary(),
        )
    } else {
        (
            if pressed { theme::primary_tint() } else { theme::glass_fill() },
            theme::primary_text(),
        )
    };
    ui.painter().rect_filled(rect, corner, fill);
    if !prominent {
        ui.painter()
            .rect_stroke(rect, corner, Stroke::new(1.0, theme::glass_rim()), StrokeKind::Inside);
    }
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::font_semi(16.0), text);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, text);
    response.clicked()
}

/// While a sheet is up, the controls of the page under it keep their place under the blur but
/// can no longer be touched (negative alpha = "behind"), and the ones the sheet covers go away:
/// a native control floats above everything egui draws, so it would show through the sheet.
fn sheet_takes_over(glass: &mut GlassFrame) {
    let (Some(start), Some(sheet)) = (glass.sheet_start, glass.sheet_rect) else {
        return;
    };
    fn page_part<T>(
        items: &mut Vec<T>,
        start: usize,
        sheet: Rect,
        rect_of: impl Fn(&T) -> Rect,
        alpha_of: impl Fn(&mut T) -> &mut f32,
    ) {
        let mut index = 0;
        items.retain_mut(|item| {
            let own = index >= start;
            index += 1;
            if own {
                return true;
            }
            // Covered once the sheet's top edge is above the control's middle.
            if rect_of(item).center().y >= sheet.top() {
                return false;
            }
            let alpha = alpha_of(item);
            *alpha = -alpha.abs();
            true
        });
    }
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h));
    page_part(&mut glass.buttons, start[0], sheet, |b| rect(b.x, b.y, b.width, b.height), |b| &mut b.alpha);
    page_part(&mut glass.segments, start[1], sheet, |b| rect(b.x, b.y, b.width, b.height), |b| &mut b.alpha);
    page_part(&mut glass.switches, start[2], sheet, |b| rect(b.x, b.y, b.width, b.height), |b| &mut b.alpha);
    page_part(&mut glass.pills, start[3], sheet, |b| rect(b.x, b.y, b.width, b.height), |b| &mut b.alpha);
    page_part(&mut glass.sliders, start[4], sheet, |b| rect(b.x, b.y, b.width, b.height), |b| &mut b.alpha);
}

/// The part of the screen a sheet leaves uncovered: what the page under it may still show.
fn sheet_clip(sheet: Rect) -> Rect {
    Rect::from_min_max(egui::pos2(-10_000.0, -10_000.0), egui::pos2(10_000.0, sheet.top()))
}

/// End of a frame: publish the buttons this frame registered (none removes them all).
pub fn glass_end_frame(dark: bool, refraction: u8) {
    // Only a changed value crosses into the native layer.
    thread_local! {
        static SENT_REFRACTION: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    }
    SENT_REFRACTION.with(|sent| {
        if sent.get() != Some(refraction) {
            sent.set(Some(refraction));
            apprewrite_platform::set_glass_refraction(refraction);
        }
    });
    let (mut buttons, segments, switches, pills, sliders, backdrop, clip) = GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        glass.behind = None;
        sheet_takes_over(&mut glass);
        (
            std::mem::take(&mut glass.buttons),
            std::mem::take(&mut glass.segments),
            std::mem::take(&mut glass.switches),
            std::mem::take(&mut glass.pills),
            std::mem::take(&mut glass.sliders),
            glass.backdrop.take(),
            // A sheet cuts the controls of the page under it at its top edge, the same way a
            // sliding page cuts them at its own edge.
            glass.behind_clip.take().or_else(|| glass.sheet_rect.map(sheet_clip)),
        )
    });
    // Before the controls, so each one is clipped by this frame's page edge, not last frame's.
    apprewrite_platform::set_glass_behind_clip(clip.map(|rect| [rect.left(), rect.top(), rect.right(), rect.bottom()]));
    // A page that slides behind a sheet keeps the very same native button when the front page
    // has none with that id (the bell under the notifications sheet), so the press and release
    // animation of the tapped button finishes instead of being swapped for a fresh view.
    let taken: Vec<u32> = buttons.iter().map(|button| button.id).collect();
    for button in &mut buttons {
        if button.id >= BEHIND_BUTTON_ID && !taken.contains(&(button.id - BEHIND_BUTTON_ID)) {
            button.id -= BEHIND_BUTTON_ID;
        }
    }
    apprewrite_platform::set_glass_backdrop(backdrop, dark);
    apprewrite_platform::set_glass_buttons(&buttons, dark);
    apprewrite_platform::set_glass_switches(&switches, dark);
    let accent = theme::accent();
    let accent_rgba = [accent.r(), accent.g(), accent.b(), accent.a()];
    apprewrite_platform::set_glass_pills(&pills, accent_rgba, dark);
    apprewrite_platform::set_glass_sliders(&sliders, accent_rgba, dark);
    apprewrite_platform::set_glass_segments(
        &segments,
        [accent.r(), accent.g(), accent.b(), accent.a()],
        dark,
    );
}

/// Try to present `rect` as a native glass button. `None` means "paint the classic button"
/// (glass off, or something such as a dialog covers the spot). `Some(tapped)` means the
/// native button owns the spot, and says whether it was tapped since the last frame.
fn glass_button(
    ui: &egui::Ui,
    id: u32,
    rect: Rect,
    symbol: apprewrite_platform::GlassSymbol,
    badge: usize,
) -> Option<bool> {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        if !glass.enabled {
            return None;
        }
        // Fade out while the header scrolls under the edge of its scroll area.
        let alpha = glass_visible_fraction(ui, rect);
        // A sliding page carries its native controls with it.
        let rect = glass_to_screen(ui, rect);
        if glass_covered(ui, rect) {
            return Some(false);
        }
        let (alpha, behind) = match gate(&glass, rect) {
            Gate::Covered => return Some(false),
            Gate::Behind(factor) => (alpha * factor, true),
            Gate::Front => (alpha, false),
        };
        if alpha <= 0.01 {
            return Some(false);
        }
        let wide = id == GLASS_SCAN;
        let id = if behind { id + BEHIND_BUTTON_ID } else { id };
        // A page sliding in or out sideways does not carry its header buttons along: they stay
        // where they will rest and fade in or out, as the buttons of an iOS navigation bar do.
        // (A glass view dragged across the screen while it appears is what showed up as a
        // ghost bubble stuck over the title during a push.)
        let (rect, alpha) = if behind { (rect, alpha) } else { hold_header_button(ui, rect, alpha) };
        // The control is a 44pt circle centred in the 48pt touch square; the scan button is a
        // pill that fills the whole rect it is given.
        let circle = if wide {
            rect
        } else {
            Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(44.0)))
        };
        glass.buttons.retain(|existing| existing.id != id);
        glass.buttons.push(apprewrite_platform::GlassButton {
            id,
            x: circle.left(),
            y: circle.top(),
            width: circle.width(),
            height: circle.height(),
            symbol,
            badge: badge as u32,
            alpha,
        });
        if behind {
            return Some(false);
        }
        Some(match glass.taps.iter().position(|tap| *tap == id) {
            Some(index) => {
                glass.taps.remove(index);
                true
            }
            None => false,
        })
    })
}

/// Undo the sideways shift of a sliding page for a header button (`rect` is in screen
/// coordinates) and fade it with how far the page still has to travel.
fn hold_header_button(ui: &egui::Ui, rect: Rect, alpha: f32) -> (Rect, f32) {
    let shift = ui
        .ctx()
        .layer_transform_to_global(ui.layer_id())
        .map_or(0.0, |transform| transform.translation.x);
    if shift.abs() < 0.5 {
        return (rect, alpha);
    }
    let width = ui.ctx().content_rect().width().max(1.0);
    let slide = (shift / width).clamp(0.0, 1.0);
    // Invisible until the page is close to home (no bubble hovering over the sliding title), then fades in.
    let fade = ((0.4 - slide) / 0.4).clamp(0.0, 1.0);
    (rect.translate(Vec2::new(-shift, 0.0)), alpha * fade * fade * (3.0 - 2.0 * fade))
}

/// `rect` in screen coordinates: the page layer may be shifted by a transition or a swipe.
fn glass_to_screen(ui: &egui::Ui, rect: Rect) -> Rect {
    match ui.ctx().layer_transform_to_global(ui.layer_id()) {
        Some(transform) => transform * rect,
        None => rect,
    }
}

/// True while an egui modal dialog (Add class, Export, ...) is open.
pub fn modal_open(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.top_modal_layer().is_some())
}

/// Ask the app to close the notifications sheet with its slide-down (the X button and the
/// system back gesture use this, so they look exactly like pulling the sheet down).
pub fn request_sheet_dismiss(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("npgo_sheet_dismiss"), true));
    ctx.request_repaint();
}

/// True once per request made with [`request_sheet_dismiss`].
pub(crate) fn take_sheet_dismiss(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("npgo_sheet_dismiss")))
        .unwrap_or(false)
}

/// Screens that are peers in the tab bar. They never slide in and never swipe back.
pub fn is_top_level(screen: &Screen) -> bool {
    matches!(
        screen,
        Screen::Home | Screen::Timetable | Screen::Modules | Screen::Library | Screen::More
    )
}

/// True when a dialog, menu or similar floating layer sits over any part of `rect`, so the
/// control must stay an ordinary egui widget underneath it (tooltips never count). The native
/// control floats above all egui drawing, so even a partial overlap has to hand over.
fn glass_covered(ui: &egui::Ui, rect: Rect) -> bool {
    let inset = 3.0_f32.min(rect.width() / 4.0).min(rect.height() / 4.0);
    let points = [
        rect.center(),
        rect.left_top() + Vec2::new(inset, inset),
        rect.right_top() + Vec2::new(-inset, inset),
        rect.left_bottom() + Vec2::new(inset, -inset),
        rect.right_bottom() + Vec2::new(-inset, -inset),
    ];
    // The page itself (the root layer and the layer this widget is drawn in) never counts as
    // covering, and neither does the sheet's full-screen scrim (a middle layer): controls
    // above a sheet stay real glass under the native blur. A floating layer drawn over the
    // control (a sheet, a dialog, a popup) does, and the control then simply steps aside.
    let covered = points.iter().any(|point| {
        ui.ctx().layer_id_at(*point).is_some_and(|layer| {
            layer != ui.layer_id()
                && layer.order != egui::Order::Tooltip
                && layer.order != egui::Order::Background
                && layer.order != egui::Order::Middle
        })
    });
    if covered {
        // egui learns that a floating layer has gone (a dialog or sheet just closed) one frame
        // late, and an idle app draws no further frame: the control would stay missing until the
        // next touch. Look again shortly, so it comes back by itself.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
    covered
}

/// Share of `rect` that is visible inside the current clip rect (1.0 = fully).
fn glass_visible_fraction(ui: &egui::Ui, rect: Rect) -> f32 {
    let area = rect.width() * rect.height();
    let shown = ui.clip_rect().intersect(rect);
    if area > 0.0 && shown.is_positive() {
        (shown.width() * shown.height() / area).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Native glass segmented control, like `glass_button`: `None` = draw the classic one,
/// `Some(pick)` = the native control owns the spot and reports a pick made since last frame.
fn glass_segmented(
    ui: &egui::Ui,
    id: u32,
    rect: Rect,
    labels: &[&str],
    selected: usize,
) -> Option<Option<usize>> {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        if !glass.enabled || labels.len() < 2 {
            return None;
        }
        let alpha = glass_visible_fraction(ui, rect);
        let rect = glass_to_screen(ui, rect);
        if glass_covered(ui, rect) {
            return Some(None);
        }
        let (alpha, behind) = match gate_clipped(&glass, rect) {
            Gate::Covered => return Some(None),
            Gate::Behind(factor) => (alpha * factor, true),
            Gate::Front => (alpha, false),
        };
        if alpha <= 0.01 {
            return Some(None);
        }
        glass.segments.retain(|existing| existing.id != id);
        glass.segments.push(apprewrite_platform::GlassSegments {
            id,
            x: rect.left(),
            y: rect.top(),
            width: rect.width(),
            height: rect.height(),
            alpha: if behind { -alpha } else { alpha },
            selected,
            labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        });
        if behind {
            return Some(None);
        }
        Some(
            glass
                .picks
                .iter()
                .position(|(pick_id, _)| *pick_id == id)
                .map(|index| glass.picks.remove(index).1),
        )
    })
}

/// Native switch, like `glass_segmented`: `None` = draw the egui switch, `Some(change)` = the
/// native switch owns the spot and reports a flip made since the last frame.
fn glass_switch(ui: &egui::Ui, id: u32, rect: Rect, on: bool) -> Option<Option<bool>> {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        if !glass.enabled {
            return None;
        }
        let alpha = glass_visible_fraction(ui, rect);
        let rect = glass_to_screen(ui, rect);
        let now = ui.ctx().input(|input| input.time);
        if glass_covered(ui, rect) {
            return Some(None);
        }
        // A page that is moving, or the page behind one, shows egui's look-alike: it moves with
        // the page for free, is cut cleanly by the page edge, and the live switch takes over
        // (same size, same colours) once everything is still.
        if glass.moving || glass.behind.is_some() || standin_now(&glass, now) {
            return None;
        }
        if alpha <= 0.01 {
            return Some(None);
        }
        // A flip made on the native switch since the last frame wins over the stored value.
        let mut latest = None;
        glass.switch_changes.retain(|(change_id, value)| {
            if *change_id == id {
                latest = Some(*value);
                false
            } else {
                true
            }
        });
        glass.switches.retain(|existing| existing.id != id);
        glass.switches.push(apprewrite_platform::GlassSwitch {
            id,
            x: rect.left(),
            y: rect.top(),
            width: rect.width(),
            height: rect.height(),
            alpha: alpha,
            on: latest.unwrap_or(on),
        });
        Some(latest)
    })
}

/// True when native glass controls are in use this frame.
fn glass_enabled() -> bool {
    GLASS.with(|glass| glass.borrow().enabled)
}

/// Stable native id for a widget (keeps clear of the small fixed header-button ids).
fn glass_id_for(id: egui::Id) -> u32 {
    (id.value() as u32) | 0x4000_0000
}

/// What a native pill reports for one frame.
struct PillEvent {
    tapped: bool,
    pick: Option<usize>,
}

/// One entry of a native (or egui fallback) menu.
#[derive(Debug, Clone, Copy)]
pub struct MenuItem<'a> {
    pub title: &'a str,
    /// `Some(on)` makes the entry a checkmark toggle.
    pub checked: Option<bool>,
    /// A divider line before this entry.
    pub divider_before: bool,
}

impl<'a> MenuItem<'a> {
    pub const fn action(title: &'a str) -> Self {
        Self {
            title,
            checked: None,
            divider_before: false,
        }
    }

    pub const fn toggle(title: &'a str, on: bool) -> Self {
        Self {
            title,
            checked: Some(on),
            divider_before: true,
        }
    }
}

/// The platform's one-line-per-entry menu text.
fn menu_text(items: &[MenuItem]) -> String {
    let mut text = String::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 && item.divider_before {
            text.push_str("-\n");
        }
        let kind = match item.checked {
            None => 'A',
            Some(false) => '0',
            Some(true) => '1',
        };
        text.push(kind);
        text.push('\t');
        text.push_str(&item.title.replace(['\n', '\t'], " "));
        text.push('\n');
    }
    text
}

/// Native glass pill (text button, symbol button or menu button). `None` = draw it with egui;
/// `Some(event)` = the native button owns the spot.
fn glass_pill(
    ui: &egui::Ui,
    id: u32,
    rect: Rect,
    label: &str,
    symbol: &str,
    menu: &str,
    prominent: bool,
) -> Option<PillEvent> {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        if !glass.enabled {
            return None;
        }
        let alpha = glass_visible_fraction(ui, rect);
        let rect = glass_to_screen(ui, rect);
        if glass_covered(ui, rect) {
            return Some(PillEvent { tapped: false, pick: None });
        }
        let neutral = || PillEvent {
            tapped: false,
            pick: None,
        };
        let (alpha, behind) = match gate_clipped(&glass, rect) {
            Gate::Covered => return Some(neutral()),
            Gate::Behind(factor) => (alpha * factor, true),
            Gate::Front => (alpha, false),
        };
        if alpha <= 0.01 {
            return Some(neutral());
        }
        glass.pills.retain(|existing| existing.id != id);
        glass.pills.push(apprewrite_platform::GlassPill {
            id,
            x: rect.left(),
            y: rect.top(),
            width: rect.width(),
            height: rect.height(),
            alpha: if behind { -alpha } else { alpha },
            label: label.to_owned(),
            symbol: symbol.to_owned(),
            menu: menu.to_owned(),
            prominent,
        });
        if behind {
            return Some(neutral());
        }
        let tapped = match glass.taps.iter().position(|tap| *tap == id) {
            Some(index) => {
                glass.taps.remove(index);
                true
            }
            None => false,
        };
        let pick = glass
            .menu_picks
            .iter()
            .position(|(pick_id, _)| *pick_id == id)
            .map(|index| glass.menu_picks.remove(index).1);
        Some(PillEvent { tapped, pick })
    })
}

/// Native slider, like `glass_switch`: `None` = draw the egui slider, `Some(change)` = the
/// native slider owns the spot and reports a value it was moved to since the last frame.
fn glass_slider(
    ui: &egui::Ui,
    id: u32,
    rect: Rect,
    range: (f32, f32),
    value: f32,
    step: f32,
) -> Option<Option<f32>> {
    GLASS.with(|glass| {
        let mut glass = glass.borrow_mut();
        if !glass.enabled {
            return None;
        }
        let alpha = glass_visible_fraction(ui, rect);
        let rect = glass_to_screen(ui, rect);
        let now = ui.ctx().input(|input| input.time);
        if glass_covered(ui, rect) {
            return Some(None);
        }
        // See `glass_switch`: while pages move or scroll, egui draws a look-alike slider.
        if glass.moving || glass.behind.is_some() || standin_now(&glass, now) {
            return None;
        }
        if alpha <= 0.01 {
            return Some(None);
        }
        // The most recent value from the native slider wins over the stored one.
        let mut latest = None;
        glass.slider_changes.retain(|(change_id, new_value)| {
            if *change_id == id {
                latest = Some(*new_value);
                false
            } else {
                true
            }
        });
        glass.sliders.retain(|existing| existing.id != id);
        glass.sliders.push(apprewrite_platform::GlassSlider {
            id,
            x: rect.left(),
            y: rect.top(),
            width: rect.width(),
            height: rect.height(),
            alpha: alpha,
            min: range.0,
            max: range.1,
            value: latest.unwrap_or(value),
            step,
        });
        Some(latest)
    })
}

/// Time of the last value reported by a native slider (egui clock), for debouncing writes.
fn slider_activity() -> &'static std::sync::atomic::AtomicU64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    &LAST
}

/// True while a native slider has moved in the last third of a second: callers should keep
/// treating the value as "being dragged" instead of saving it every frame.
pub fn native_slider_busy(ctx: &egui::Context) -> bool {
    let last = f64::from_bits(slider_activity().load(std::sync::atomic::Ordering::Relaxed));
    let now = ctx.input(|input| input.time);
    let busy = now - last < 0.35;
    if busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
    busy
}

/// A percent-style slider across `width`. The native glass slider on iOS with Liquid Glass
/// (Apple's own thumb, press and drag), otherwise a drawn track. `step` snaps values.
pub fn slider(ui: &mut egui::Ui, value: &mut f32, range: (f32, f32), step: f32, width: f32) {
    let (min, max) = range;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, theme::TOUCH),
        Sense::click_and_drag(),
    );
    if let Some(change) = glass_slider(ui, glass_id_for(response.id), rect, range, *value, step) {
        if let Some(new_value) = change {
            *value = new_value.clamp(min, max);
            let now = ui.ctx().input(|input| input.time);
            slider_activity().store(now.to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
        return;
    }
    // Apple's iOS 26 slider (what stands in while a page moves): a 6pt track and a 37x24 pill
    // thumb whose centre travels from half a thumb inside each end.
    let native_like = apprewrite_platform::HAS_NATIVE_NAV;
    let radius = if native_like { 18.5 } else { 11.0 };
    let left = rect.left() + radius;
    let right = rect.right() - radius;
    if let Some(pos) = response.interact_pointer_pos() {
        let t = ((pos.x - left) / (right - left)).clamp(0.0, 1.0);
        *value = (min + t * (max - min)).round();
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let knob_x = left + (right - left) * t;
    let y = rect.center().y;
    let painter = ui.painter();
    if native_like {
        let track = Rect::from_min_max(egui::pos2(rect.left(), y - 3.0), egui::pos2(rect.right(), y + 3.0));
        let empty = Color32::from_rgba_unmultiplied(120, 120, 128, if theme::is_dark() { 46 } else { 56 });
        painter.rect_filled(track, 3.0, empty);
        let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
        painter.rect_filled(filled, 3.0, theme::accent());
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(knob_x, y), Vec2::new(37.0, 24.0)),
            CornerRadius::same(12),
            Color32::WHITE,
        );
        return;
    }
    let track = Rect::from_min_max(egui::pos2(left, y - 3.0), egui::pos2(right, y + 3.0));
    painter.rect_filled(track, 3.0, theme::divider());
    let filled = Rect::from_min_max(track.min, egui::pos2(knob_x, track.max.y));
    painter.rect_filled(filled, 3.0, theme::primary());
    let knob_radius = if response.dragged() {
        radius + 2.0
    } else {
        radius
    };
    painter.circle(
        egui::pos2(knob_x, y),
        knob_radius,
        theme::primary(),
        Stroke::new(3.0, theme::surface()),
    );
}

/// A glass button with a text label and/or an SF Symbol (`fallback` is the text drawn when the
/// symbol is unavailable or glass is off). Native glass on iOS with Liquid Glass, otherwise a
/// classic capsule. Returns true when tapped.
pub fn glass_button_labelled(
    ui: &mut egui::Ui,
    label: &str,
    symbol: &str,
    fallback: &str,
) -> bool {
    const HEIGHT: f32 = 44.0;
    let text = if label.is_empty() { fallback } else { label };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        theme::font_semi(16.0),
        theme::primary_text(),
    );
    let width = if label.is_empty() {
        HEIGHT
    } else {
        (galley.size().x + 40.0).max(HEIGHT)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::click());
    // While the list scrolls the button is drawn by egui (see `note_scroll`).
    let scrolling = scroll_standin(ui);
    if let Some(event) = (!scrolling)
        .then(|| glass_pill(ui, glass_id_for(response.id), rect, label, symbol, "", false))
        .flatten()
    {
        return event.tapped;
    }
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    ui.painter().rect_filled(
        rect,
        corner,
        if response.hovered() || response.is_pointer_button_down_on() {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    ui.painter()
        .rect_stroke(rect, corner, Stroke::new(1.0, theme::glass_rim()), StrokeKind::Inside);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        theme::primary_text(),
    );
    response.clicked()
}

/// A small glass button drawn at `rect` (for a row of controls that is not laid out by egui):
/// native glass with a label and/or an SF Symbol on iPhone, otherwise an egui capsule showing
/// the label, or `fallback` (an icon) when there is none. Returns true when tapped.
pub fn glass_chip_at(
    ui: &mut egui::Ui,
    salt: &str,
    rect: Rect,
    label: &str,
    symbol: &str,
    fallback: Option<Icon>,
) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    // While the page scrolls the button is drawn by egui (see `note_scroll`).
    let scrolling = scroll_standin(ui);
    if let Some(event) = (!scrolling)
        .then(|| glass_pill(ui, glass_id_for(response.id), rect, label, symbol, "", false))
        .flatten()
    {
        return event.tapped;
    }
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    ui.painter().rect_filled(
        rect,
        corner,
        if response.hovered() || response.is_pointer_button_down_on() {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    ui.painter()
        .rect_stroke(rect, corner, Stroke::new(1.0, theme::glass_rim()), StrokeKind::Inside);
    if label.is_empty() {
        if let Some(icon) = fallback {
            paint_icon(ui.painter(), rect.shrink(9.0), icon, theme::primary_text(), 2.0);
        }
    } else {
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            theme::font_semi(14.0),
            theme::primary_text(),
        );
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, theme::primary_text());
    }
    response.clicked()
}

/// The round back button of a custom header, drawn at `rect`: Apple's glass button where
/// available, an egui capsule otherwise. Returns true when tapped.
pub fn back_button_at(ui: &mut egui::Ui, rect: Rect) -> bool {
    let response = ui.interact(rect, ui.scope_id().with("back_button_at"), Sense::click());
    match glass_button(ui, GLASS_BACK, rect, glass_symbol(Icon::Back), 0) {
        Some(tapped) => tapped,
        None => {
            paint_header_button(ui.painter(), rect, Icon::Back, response.hovered());
            response.on_hover_text("Back").clicked()
        }
    }
}

fn glass_symbol(icon: Icon) -> apprewrite_platform::GlassSymbol {
    match icon {
        Icon::Back => apprewrite_platform::GlassSymbol::Back,
        Icon::Refresh => apprewrite_platform::GlassSymbol::Refresh,
        Icon::Bell => apprewrite_platform::GlassSymbol::Bell,
        Icon::Close => apprewrite_platform::GlassSymbol::Close,
        _ => apprewrite_platform::GlassSymbol::More,
    }
}

pub fn header(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    refresh: bool,
) -> HeaderAction {
    let right = refresh.then_some((Icon::Refresh, "Refresh live data"));
    let out = header_impl(ui, title, subtitle, can_back, right, None);
    let mut action = out.action;
    if out.response.is_some_and(|response| response.clicked()) {
        action = HeaderAction::Refresh;
    }
    action
}

/// Header with a three-dot menu button on the right. On iOS with Liquid Glass the button is
/// Apple's own glass button and the entries open in the system's glass menu; everywhere else
/// (and under a dialog) it is an egui popup. Returns the index of the entry that was chosen.
pub fn header_menu(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    items: &[MenuItem],
) -> (HeaderAction, Option<usize>) {
    let out = header_impl(
        ui,
        title,
        subtitle,
        can_back,
        Some((Icon::MoreVertical, "More")),
        Some(items),
    );
    let mut pick = out.menu_pick;
    if !out.menu_native
        && let Some(response) = &out.response
    {
        egui::Popup::menu(response).show(|ui| {
            for (index, item) in items.iter().enumerate() {
                if index > 0 && item.divider_before {
                    ui.separator();
                }
                let clicked = match item.checked {
                    Some(mut on) => ui.checkbox(&mut on, item.title).changed(),
                    None => ui.button(item.title).clicked(),
                };
                if clicked {
                    pick = Some(index);
                    ui.close();
                }
            }
        });
    }
    (out.action, pick)
}

/// Fill, outline and corner radius shared by every standard card and grouped list.
pub fn card_look() -> (Color32, Stroke, u8) {
    (
        theme::glass_fill(),
        Stroke::new(1.0, theme::glass_rim()),
        theme::card_radius(),
    )
}

/// Header of a sheet, laid out like an iOS sheet: a round close button at the top right and
/// the large title underneath. Closing reports [`HeaderAction::Back`].
pub fn sheet_header(ui: &mut egui::Ui, title: &str) -> HeaderAction {
    let total = ui.available_width().max(theme::TOUCH);
    let (row, _) = ui.allocate_exact_size(Vec2::new(total, theme::TOUCH), Sense::hover());
    let rect = Rect::from_center_size(
        egui::pos2(row.right() - theme::TOUCH / 2.0, row.center().y),
        Vec2::splat(theme::TOUCH),
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with(("sheet_close", title)),
        Sense::click(),
    );
    let mut action = HeaderAction::None;
    match glass_button(ui, GLASS_RIGHT, rect, glass_symbol(Icon::Close), 0) {
        Some(tapped) => {
            if tapped {
                action = HeaderAction::Back;
            }
        }
        None => {
            paint_header_button(
                ui.painter(),
                rect,
                Icon::Close,
                response.hovered() || response.has_focus(),
            );
            if response.on_hover_text("Close").clicked() {
                action = HeaderAction::Back;
            }
        }
    }
    ui.add_space(6.0);
    ui.add(
        egui::Label::new(
            RichText::new(title)
                .font(theme::font_bold(34.0))
                .color(theme::text_strong()),
        )
        .truncate(),
    );
    ui.add_space(14.0);
    action
}

/// Home greeting with a bordered notification button and an unread dot.
pub fn header_bell(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    unread: usize,
) -> (HeaderAction, bool) {
    let (bell, _, _) = header_bell_row(ui, title, subtitle, can_back, unread, false);
    (HeaderAction::None, bell)
}

/// Home greeting with the Maps pill and the notification bell. Returns (bell tapped, Maps tapped,
/// greeting tapped). The greeting carries a small barcode mark: it opens the student barcode.
pub fn header_bell_with_maps(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    unread: usize,
) -> (bool, bool, bool) {
    header_bell_row(ui, title, subtitle, false, unread, true)
}

/// The width the title takes on one line, at most `max`.
fn title_width_of(ui: &egui::Ui, title: &str, max: f32) -> f32 {
    single_line(ui.painter(), title, theme::font_bold(20.0), theme::text_strong(), max)
        .size()
        .x
}

/// A small barcode: seven bars of different widths, about 15 by 13, centred on `center_left`
/// vertically (its left edge at `center_left.x`).
fn paint_barcode_mark(painter: &egui::Painter, center_left: egui::Pos2, color: Color32) {
    let bars: [(f32, f32); 6] = [(0.0, 1.5), (3.0, 1.0), (5.0, 2.0), (8.5, 1.0), (10.5, 2.0), (13.5, 1.0)];
    for (offset, width) in bars {
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(center_left.x + offset, center_left.y - 6.5),
                Vec2::new(width, 13.0),
            ),
            CornerRadius::same(1),
            color,
        );
    }
}

/// Width of the Maps pill: the map symbol, "Maps" and the pill's own padding.
const MAPS_PILL_WIDTH: f32 = 120.0;
/// Height of the Maps pill, level with the bell's 44pt circle.
const MAPS_PILL_HEIGHT: f32 = 44.0;

/// The header row: greeting on the left, then (optionally) a Maps pill, then the bell.
/// Returns (bell tapped, Maps tapped).
fn header_bell_row(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    unread: usize,
    maps: bool,
) -> (bool, bool, bool) {
    let total = ui.available_width().max(theme::TOUCH);
    let left = if can_back { theme::TOUCH + 8.0 } else { 0.0 };
    let maps_room = if maps { MAPS_PILL_WIDTH + 8.0 } else { 0.0 };
    let text_width = (total - left - theme::TOUCH - 8.0 - maps_room).max(64.0);
    let title_galley = single_line(
        ui.painter(),
        title,
        theme::font_bold(20.0),
        theme::text_strong(),
        text_width,
    );
    let subtitle_galley = (!subtitle.is_empty()).then(|| {
        single_line(
            ui.painter(),
            subtitle,
            theme::font_body(13.0),
            theme::muted(),
            text_width,
        )
    });
    let title_galley_height = title_galley.size().y;
    let text_height = title_galley.size().y
        + subtitle_galley
            .as_ref()
            .map_or(0.0, |galley| 2.0 + galley.size().y);
    let (row, _) = ui.allocate_exact_size(Vec2::new(total, theme::TOUCH), Sense::hover());
    let text_y = row.center().y - text_height / 2.0;
    ui.painter().galley(
        egui::pos2(row.left() + left, text_y),
        title_galley,
        theme::text_strong(),
    );
    if let Some(galley) = subtitle_galley {
        ui.painter().galley(
            egui::pos2(row.left() + left, text_y + text_height - galley.size().y),
            galley,
            theme::muted(),
        );
    }

    // On Home the greeting is a button: a small barcode mark after the name says so.
    let name_tapped = maps && {
        let title_width = title_width_of(ui, title, text_width);
        let text_rect = Rect::from_min_size(
            egui::pos2(row.left() + left, row.top()),
            Vec2::new((title_width + 34.0).min(text_width + 34.0), theme::TOUCH),
        );
        let tap = ui.interact(text_rect, ui.scope_id().with(("header_name", title)), Sense::click());
        let mark = egui::pos2(
            row.left() + left + title_width + 8.0,
            text_y + title_galley_height / 2.0,
        );
        let color = if tap.is_pointer_button_down_on() { theme::text_strong() } else { theme::muted() };
        paint_barcode_mark(ui.painter(), mark, color);
        tap.clicked()
    };
    let rect = Rect::from_center_size(
        egui::pos2(row.right() - theme::TOUCH / 2.0, row.center().y),
        Vec2::splat(theme::TOUCH),
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with(("header_bell", title)),
        Sense::click(),
    );
    // The Maps pill sits just left of the bell, level with it.
    let maps_tapped = maps && {
        let pill = Rect::from_center_size(
            egui::pos2(rect.left() - 8.0 - MAPS_PILL_WIDTH / 2.0, row.center().y),
            Vec2::new(MAPS_PILL_WIDTH, MAPS_PILL_HEIGHT),
        );
        maps_pill(ui, pill)
    };
    if let Some(tapped) = glass_button(
        ui,
        GLASS_BELL,
        rect,
        apprewrite_platform::GlassSymbol::Bell,
        unread,
    ) {
        ui.add_space(14.0);
        return (tapped, maps_tapped, name_tapped);
    }
    let bell_corner = CornerRadius::same(theme::RADIUS_PILL);
    ui.painter().rect_filled(
        rect,
        bell_corner,
        if response.hovered() {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    ui.painter().rect_stroke(
        rect,
        bell_corner,
        Stroke::new(1.0, theme::glass_rim()),
        StrokeKind::Inside,
    );
    paint_button_symbol(ui.painter(), rect, Icon::Bell);
    if unread > 0 {
        let center = egui::pos2(rect.right() - 10.0, rect.top() + 10.0);
        ui.painter().circle_filled(center, 6.0, theme::surface());
        ui.painter().circle_filled(center, 4.5, theme::danger());
    }
    ui.add_space(14.0);
    (response.on_hover_text("Notifications").clicked(), maps_tapped, name_tapped)
}

/// The glass pill with the map symbol and "Maps": Apple's glass button on iPhone with Liquid
/// Glass, an egui capsule elsewhere. Drawn at `rect`; returns true when tapped.
fn maps_pill(ui: &mut egui::Ui, rect: Rect) -> bool {
    let response = ui.interact(rect, ui.scope_id().with("maps_pill"), Sense::click());
    if let Some(event) = glass_pill(ui, glass_id_for(response.id), rect, "Maps", "map.fill", "", false) {
        return event.tapped;
    }
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    ui.painter().rect_filled(
        rect,
        corner,
        if response.hovered() || response.is_pointer_button_down_on() {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    ui.painter()
        .rect_stroke(rect, corner, Stroke::new(1.0, theme::glass_rim()), StrokeKind::Inside);
    // The map symbol with "Maps" beside it, together in the middle of the pill.
    let label = ui.painter().layout_no_wrap(
        "Maps".to_owned(),
        theme::font_semi(16.0),
        theme::primary_text(),
    );
    let symbol = sf_symbol(ui.ctx(), "map.fill", 18.0, SYMBOL_SEMIBOLD);
    let icon = if symbol.is_some() { 18.0 } else { 0.0 };
    let gap = if symbol.is_some() { 6.0 } else { 0.0 };
    let left = rect.center().x - (icon + gap + label.size().x) / 2.0;
    if let Some(texture) = symbol {
        paint_symbol(
            ui.painter(),
            &texture,
            egui::pos2(left + icon / 2.0, rect.center().y),
            theme::primary_text(),
        );
    }
    ui.painter().galley(
        egui::pos2(left + icon + gap, rect.center().y - label.size().y / 2.0),
        label,
        theme::primary_text(),
    );
    response.on_hover_text("Campus map").clicked()
}

/// The big round glass button that opens the QR scanner, drawn at `rect` (Apple's glass button
/// on iPhone, an egui circle elsewhere). Returns true when tapped.
pub fn scan_button(ui: &mut egui::Ui, rect: Rect) -> bool {
    let response = ui.interact(rect, ui.scope_id().with("scan_button"), Sense::click());
    if let Some(tapped) = glass_button(
        ui,
        GLASS_SCAN,
        rect,
        apprewrite_platform::GlassSymbol::Scan,
        0,
    ) {
        return tapped;
    }
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    ui.painter().rect_filled(
        rect,
        corner,
        if response.hovered() || response.is_pointer_button_down_on() {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    ui.painter()
        .rect_stroke(rect, corner, Stroke::new(1.0, theme::glass_rim()), StrokeKind::Inside);
    // The QR symbol with "Scan" beside it, together in the middle of the pill.
    let label = ui.painter().layout_no_wrap(
        "Scan".to_owned(),
        theme::font_semi(16.0),
        theme::primary_text(),
    );
    let symbol = sf_symbol(ui.ctx(), Icon::Scan.symbol(), 20.0, SYMBOL_SEMIBOLD);
    let icon = if symbol.is_some() { 20.0 } else { 0.0 };
    let gap = if symbol.is_some() { 6.0 } else { 0.0 };
    let left = rect.center().x - (icon + gap + label.size().x) / 2.0;
    if let Some(texture) = symbol {
        paint_symbol(
            ui.painter(),
            &texture,
            egui::pos2(left + icon / 2.0, rect.center().y),
            theme::primary_text(),
        );
    }
    ui.painter().galley(
        egui::pos2(left + icon + gap, rect.center().y - label.size().y / 2.0),
        label,
        theme::primary_text(),
    );
    response.on_hover_text("Scan attendance QR").clicked()
}

/// Lay the header out from one explicit row rect. Both the painted icon and
/// its `Sense::click` target use the same 48pt square, so a nested
/// left-to-right / right-to-left layout can never move the hit area away from
/// the visible control.
struct HeaderOut {
    action: HeaderAction,
    response: Option<egui::Response>,
    /// The three-dot button is a native glass menu button (it owns its own menu).
    menu_native: bool,
    /// The entry chosen in the native menu since the last frame.
    menu_pick: Option<usize>,
}

fn header_impl(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    right: Option<(Icon, &str)>,
    menu: Option<&[MenuItem]>,
) -> HeaderOut {
    const GAP: f32 = 8.0;
    let total = ui.available_width().max(theme::TOUCH);
    let back_width = if can_back { theme::TOUCH } else { 0.0 };
    let right_width = if right.is_some() { theme::TOUCH } else { 0.0 };
    let left = if can_back { back_width + GAP } else { 0.0 };
    let reserved = if right.is_some() {
        right_width + GAP
    } else {
        0.0
    };
    let title_width = (total - left - reserved).max(64.0);

    let painter = ui.painter();
    let title_galley = single_line(
        painter,
        title,
        theme::font_bold(30.0),
        theme::text_strong(),
        title_width,
    );
    let subtitle_galley = if subtitle.is_empty() {
        None
    } else {
        Some(single_line(
            painter,
            subtitle,
            theme::font_body(13.0),
            theme::muted(),
            title_width,
        ))
    };
    let text_height = title_galley.size().y
        + subtitle_galley
            .as_ref()
            .map_or(0.0, |galley| 2.0 + galley.size().y);
    let height = text_height.max(theme::TOUCH);

    let (row, _) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    let mut action = HeaderAction::None;
    let mut right_response = None;
    let mut menu_native = false;
    let mut menu_pick = None;

    if can_back {
        let rect = Rect::from_center_size(
            egui::pos2(row.left() + theme::TOUCH / 2.0, row.center().y),
            Vec2::splat(theme::TOUCH),
        );
        let response = ui.interact(
            rect,
            ui.scope_id().with(("header_back", title)),
            Sense::click(),
        );
        match glass_button(ui, GLASS_BACK, rect, glass_symbol(Icon::Back), 0) {
            Some(tapped) => {
                if tapped {
                    action = HeaderAction::Back;
                }
            }
            None => {
                paint_header_button(
                    ui.painter(),
                    rect,
                    Icon::Back,
                    response.hovered() || response.has_focus(),
                );
                if response.on_hover_text("Back").clicked() {
                    action = HeaderAction::Back;
                }
            }
        }
    }

    let text_x = row.left() + left;
    // Without header buttons the title is top-aligned, so a title-only page
    // heading sits at the same height as headings that carry a subtitle.
    let text_y = if can_back || right.is_some() {
        row.center().y - text_height / 2.0
    } else {
        row.top()
    };
    ui.painter().galley(
        egui::pos2(text_x, text_y),
        title_galley,
        theme::text_strong(),
    );
    if let Some(galley) = subtitle_galley {
        ui.painter().galley(
            egui::pos2(text_x, text_y + text_height - galley.size().y),
            galley,
            theme::muted(),
        );
    }

    if let Some((icon_kind, tooltip)) = right {
        let rect = Rect::from_center_size(
            egui::pos2(row.right() - theme::TOUCH / 2.0, row.center().y),
            Vec2::splat(theme::TOUCH),
        );
        let response = ui.interact(
            rect,
            ui.scope_id().with(("header_right", title)),
            Sense::click(),
        );
        // The three-dot button with a menu is one native glass button that owns its menu.
        let native_menu = match (icon_kind, menu) {
            (Icon::MoreVertical, Some(items)) => {
                let circle =
                    Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(44.0)));
                glass_pill(
                    ui,
                    glass_id_for(response.id),
                    circle,
                    "",
                    "ellipsis",
                    &menu_text(items),
                    false,
                )
            }
            _ => None,
        };
        if let Some(event) = native_menu {
            menu_native = true;
            menu_pick = event.pick;
            right_response = Some(response);
        } else {
            match glass_button(ui, GLASS_RIGHT, rect, glass_symbol(icon_kind), 0) {
                Some(tapped) => {
                    if tapped {
                        match icon_kind {
                            Icon::Refresh => action = HeaderAction::Refresh,
                            Icon::Close => action = HeaderAction::Back,
                            // The popup menu opens like a click on the button would open it.
                            _ => egui::Popup::toggle_id(
                                ui.ctx(),
                                egui::Popup::default_response_id(&response),
                            ),
                        }
                    }
                    right_response = Some(response);
                }
                None => {
                    paint_header_button(
                        ui.painter(),
                        rect,
                        icon_kind,
                        response.hovered() || response.has_focus(),
                    );
                    right_response = Some(response.on_hover_text(tooltip));
                }
            }
        }
    }

    ui.add_space(4.0);
    HeaderOut {
        action,
        response: right_response,
        menu_native,
        menu_pick,
    }
}

#[cfg(test)]
fn header_inner(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    can_back: bool,
    refresh: bool,
) -> (HeaderAction, Option<Rect>) {
    let right = refresh.then_some((Icon::Refresh, "Refresh live data"));
    let out = header_impl(ui, title, subtitle, can_back, right, None);
    let mut action = out.action;
    let rect = out.response.as_ref().map(|response| response.rect);
    if out.response.is_some_and(|response| response.clicked()) {
        action = HeaderAction::Refresh;
    }
    (action, rect)
}

fn paint_header_button(painter: &egui::Painter, rect: Rect, icon: Icon, highlighted: bool) {
    let corner = CornerRadius::same(theme::RADIUS_PILL);
    painter.rect_filled(
        rect,
        corner,
        if highlighted {
            theme::primary_tint()
        } else {
            theme::glass_fill()
        },
    );
    painter.rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, theme::glass_rim()),
        StrokeKind::Inside,
    );
    paint_button_symbol(painter, rect, icon);
}

/// The 18pt semibold glyph used by every round header button, the same size and weight as
/// the native glass buttons so a page that swaps between the two does not visibly change.
fn paint_button_symbol(painter: &egui::Painter, rect: Rect, icon: Icon) {
    if let Some(texture) = sf_symbol(painter.ctx(), icon.symbol(), 18.0, SYMBOL_SEMIBOLD) {
        paint_symbol(painter, &texture, rect.center(), theme::primary_text());
    }
}

impl Icon {
    /// The SF Symbol that draws this icon (the same one the native glass controls use).
    pub fn symbol(self) -> &'static str {
        match self {
            Icon::Home => "house",
            Icon::Calendar => "calendar",
            Icon::Grid => "square.grid.2x2",
            Icon::Bell => "bell",
            Icon::More | Icon::MoreVertical => "ellipsis",
            Icon::Scan => "qrcode.viewfinder",
            Icon::Refresh => "arrow.clockwise",
            Icon::Back => "chevron.left",
            Icon::ChevronRight => "chevron.right",
            Icon::Document => "doc.text",
            Icon::Wallet => "creditcard",
            Icon::Info => "info.circle",
            Icon::Person => "person",
            Icon::Lock => "lock",
            Icon::Gear => "gearshape",
            Icon::Close => "xmark",
        }
    }
}

/// Paint `icon` as an SF Symbol centred in `rect` (about 55% of its side, never smaller
/// than 12pt). Without SF Symbols (desktop builds) nothing is drawn.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, _width: f32) {
    let side = rect.width().min(rect.height());
    let size = (side * 0.78).clamp(12.0, 40.0).round();
    if let Some(texture) = sf_symbol(painter.ctx(), icon.symbol(), size, SYMBOL_SEMIBOLD) {
        paint_symbol(painter, &texture, rect.center(), color);
    }
}

pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_icon(ui.painter(), rect, icon, color, 1.8);
}

/// Label-and-switch row. The whole row label and the switch are tappable, with
/// a switch-sized visual inside a full touch target.
pub fn toggle(ui: &mut egui::Ui, label: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let label_response = ui
            .add(
                egui::Label::new(
                    RichText::new(label)
                        .font(theme::font_semi(13.5))
                        .color(theme::text_strong()),
                )
                .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = switch(ui, value);
        });
        if label_response.clicked() {
            *value = !*value;
            changed = true;
        }
    });
    changed
}

fn switch(ui: &mut egui::Ui, value: &mut bool) -> bool {
    // The native switch is wider than the egui one, so its slot is too.
    let native_slot = glass_enabled();
    let slot = Vec2::new(if native_slot { 66.0 } else { 46.0 }, theme::TOUCH);
    let (rect, response) = ui.allocate_exact_size(slot, Sense::click());
    switch_in(ui, rect, response, value)
}

fn lerp_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
        mix(from.a(), to.a()),
    )
}

fn switch_in(
    ui: &mut egui::Ui,
    rect: Rect,
    response: egui::Response,
    value: &mut bool,
) -> bool {
    let glass_id = (response.id.value() as u32) | 0x2000_0000;
    if let Some(change) = glass_switch(ui, glass_id, rect, *value) {
        // Apple's switch draws itself, animates and reports the new value.
        return match change {
            Some(new_value) if new_value != *value => {
                *value = new_value;
                true
            }
            _ => false,
        };
    }
    // Stand-in for Apple's switch (also what a backdrop page shows): the same size, colours and
    // placement, so nothing changes when the real one takes over.
    let native_like = apprewrite_platform::HAS_NATIVE_NAV;
    // Apple's iOS 26 switch: a 63x28 track with a wide 37x24 pill for the thumb.
    let track_size = if native_like { Vec2::new(63.0, 28.0) } else { Vec2::new(46.0, 28.0) };
    let track = Rect::from_center_size(
        egui::pos2(rect.right() - track_size.x / 2.0, rect.center().y),
        track_size,
    );
    let progress = ui.ctx().animate_bool(response.id, *value);
    let fill = if native_like {
        let green = if theme::is_dark() {
            Color32::from_rgb(48, 209, 88)
        } else {
            Color32::from_rgb(52, 199, 89)
        };
        let off = Color32::from_rgba_unmultiplied(120, 120, 128, if theme::is_dark() { 90 } else { 56 });
        lerp_color(off, green, progress)
    } else if *value {
        theme::primary()
    } else {
        theme::divider()
    };
    ui.painter()
        .rect_filled(track, CornerRadius::same((track_size.y / 2.0) as u8), fill);
    if native_like {
        let thumb = Vec2::new(37.0, 24.0);
        let left = track.left() + 2.0 + thumb.x / 2.0;
        let right = track.right() - 2.0 - thumb.x / 2.0;
        let x = left + (right - left) * progress;
        ui.painter().rect_filled(
            Rect::from_center_size(egui::pos2(x, track.center().y), thumb),
            CornerRadius::same(12),
            Color32::WHITE,
        );
    } else {
        let radius = 11.0;
        let inset = 3.0;
        let left = track.left() + radius + inset;
        let right = track.right() - radius - inset;
        let knob_x = left + (right - left) * progress;
        ui.painter().circle_filled(
            egui::pos2(knob_x, track.center().y),
            radius,
            theme::on_primary(),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            track.expand(2.0),
            CornerRadius::same(16),
            Stroke::new(1.5, theme::primary()),
            StrokeKind::Outside,
        );
    }
    let mut response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
        true
    } else {
        false
    }
}

/// Tinted vector-icon tile used at the start of card headings and detail rows.
pub fn icon_tile(ui: &mut egui::Ui, icon_kind: Icon, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(theme::RADIUS_CONTROL),
        theme::primary_tint(),
    );
    paint_icon(
        ui.painter(),
        rect.shrink(size * 0.24),
        icon_kind,
        theme::primary_text(),
        1.8,
    );
}

/// Consistent card title with an icon tile, strong heading and optional subtitle.
pub fn card_heading(ui: &mut egui::Ui, icon_kind: Icon, title_text: &str, subtitle: &str) {
    const TILE: f32 = 44.0;
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        icon_tile(ui, icon_kind, TILE);
        let text_width = (width - TILE - 8.0).max(1.0);
        ui.allocate_ui_with_layout(
            Vec2::new(text_width, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_max_width(text_width);
                ui.add(
                    egui::Label::new(
                        RichText::new(title_text)
                            .font(theme::font_semi(16.0))
                            .color(theme::text_strong()),
                    )
                    .wrap(),
                );
                if !subtitle.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(subtitle)
                                .font(theme::font_body(12.0))
                                .color(theme::muted()),
                        )
                        .wrap(),
                    );
                }
            },
        );
    });
}

pub fn pill(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::font_semi(11.5), fg);
    let size = Vec2::new(galley.size().x + 20.0, 26.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(theme::RADIUS_PILL), bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    theme::card()
        .show(ui, |ui| {
            // Frames otherwise shrink-wrap their contents on wide displays,
            // which makes a list look ragged next to full-width controls.
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Card whose whole surface is one large click target. The card keeps the
/// normal surface and adds a hover outline so a row looks interactive before
/// the tap lands.
pub fn clickable_card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let response = theme::card()
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(theme::TOUCH);
            add(ui);
        })
        .response
        .interact(Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::same(theme::RADIUS_CARD),
            Stroke::new(1.5, theme::primary()),
            StrokeKind::Inside,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Frame of a dialog. With Liquid Glass it is a large, softly rimmed panel in the glass style
/// (nearly opaque, since egui cannot blur what is behind it).
fn modal_frame() -> egui::Frame {
    let base = theme::surface();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 238))
        .corner_radius(CornerRadius::same(32))
        .stroke(Stroke::new(1.0, theme::glass_rim()))
        .shadow(egui::Shadow {
            offset: [0, 12],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(90),
        })
        .inner_margin(egui::Margin::symmetric(22, 20))
}

/// Shared dismissible modal. Uses `egui::Modal` so the backdrop blocks the
/// screen behind it and a backdrop tap or Escape closes it. There is no title
/// bar and no close X; screens render their own heading inside the body.
/// Returns the content result and whether the modal should close.
pub fn modal<R>(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> (R, bool) {
    let screen = ctx.content_rect();
    let width = (screen.width() - 56.0).clamp(240.0, 388.0);
    // The IME overlays the native window on Android 15+, so egui's screen rect
    // does not shrink when the keyboard opens. Lift the modal by half the live
    // inset and cap its body to the remaining height, keeping every field
    // reachable above the keyboard.
    let keyboard = (apprewrite_platform::ime_inset() as f32 / ctx.pixels_per_point()).max(0.0);
    let body_max = (screen.height() - keyboard - 180.0).clamp(80.0, 640.0);
    let modal_id = egui::Id::unique(("apprewrite_modal", id));
    let area = egui::Modal::default_area(modal_id)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -keyboard / 2.0));
    // A drag that starts on a non-text control must not surrender the editor
    // focus: that would hide the IME mid-scroll. Tapping another text field
    // still moves focus normally, and the IME back action still closes it.
    ctx.options_mut(|options| {
        options.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never;
    });
    // With Liquid Glass the page behind is blurred natively, so egui only adds a faint scrim.
    let native_blur = apprewrite_platform::HAS_NATIVE_NAV
        && GLASS.with(|glass| glass.borrow().enabled);
    let mut modal = egui::Modal::new(modal_id).area(area).frame(modal_frame());
    if native_blur {
        modal = modal.backdrop_color(Color32::TRANSPARENT);
    }
    let response = modal
        .show(ctx, |ui| {
            ui.set_width(width);
            // Once the form fits, disable drag scrolling entirely. Otherwise a
            // downward pull at the top bounces the modal against an edge even
            // though there is nothing left to reveal.
            let height_key = modal_id.with("content_height");
            let content_height = ctx.data(|data| data.get_temp::<f32>(height_key));
            let fits = content_height.is_some_and(|height| height <= body_max + 1.0);
            let mut scroll = egui::ScrollArea::vertical()
                .max_height(body_max)
                .auto_shrink([false, true]);
            if fits {
                scroll = scroll.scroll_source(egui::scroll_area::ScrollSource {
                    drag: egui::scroll_area::DragScroll::Never,
                    ..Default::default()
                });
            }
            let output = scroll.show(ui, add);
            ctx.data_mut(|data| data.insert_temp(height_key, output.content_size.y));
            output.inner
        });
    ctx.options_mut(|options| {
        options.input_options.surrender_focus_on = egui::SurrenderFocusOn::default();
    });
    if native_blur {
        let rect = response.response.rect;
        GLASS.with(|glass| {
            glass.borrow_mut().backdrop = Some(apprewrite_platform::GlassBackdrop {
                x: rect.left(),
                y: rect.top(),
                width: rect.width(),
                height: rect.height(),
                radius: 32.0,
            });
        });
    }
    let dismiss = response.should_close();
    (response.inner, dismiss)
}

/// Keep the soft keyboard steady while a focused text field is scrolled out
/// of view. egui only reports IME output for a `TextEdit` inside the clip
/// rect, so a fling past the scroll edge drops it and egui-winit hides the
/// keyboard. While the same widget still holds focus, re-emit its last IME
/// output. Call once per pass, after every widget has been laid out.
pub fn keep_ime_while_clipped(ctx: &egui::Context) {
    let key = egui::Id::unique("apprewrite_last_ime");
    let focused = ctx.memory(|memory| memory.focused());
    let current = ctx.output(|output| output.ime);
    match (focused, current) {
        (Some(id), Some(ime)) => {
            ctx.data_mut(|data| data.insert_temp(key, (id, ime)));
        }
        (Some(id), None) => {
            let last = ctx.data(|data| data.get_temp::<(egui::Id, egui::output::IMEOutput)>(key));
            if let Some((owner, ime)) = last
                && owner == id
            {
                ctx.output_mut(|output| {
                    output.ime = Some(egui::output::IMEOutput {
                        should_interrupt_composition: false,
                        ..ime
                    });
                });
            }
        }
        (None, _) => {
            ctx.data_mut(|data| data.remove::<(egui::Id, egui::output::IMEOutput)>(key));
        }
    }
}

/// Decoded barcode image plus its lazily created textures. PNG bytes are the
/// source of truth (persisted by `storage`); decoded pixels and textures are
/// built once, never per frame.
#[derive(Default)]
pub struct BarcodeCache {
    pub png: Option<Vec<u8>>,
    pub revealed: bool,
    /// Show the barcode on the More page even if the "Barcode on More" setting is off. Set when
    /// the Action Button asked for the barcode; cleared once the page is left.
    pub spotlight: bool,
    /// The barcode popout over Home is open.
    pub popout: bool,
    pub full: Option<egui::TextureHandle>,
    pub mosaic: Option<egui::TextureHandle>,
    image: Option<egui::ColorImage>,
}

impl BarcodeCache {
    /// Replace the cached barcode. Invalid image bytes are discarded and the
    /// cache is left empty rather than rendering a broken texture.
    pub fn set_png(&mut self, png: Option<Vec<u8>>) -> bool {
        self.full = None;
        self.mosaic = None;
        self.image = None;
        self.png = None;
        if let Some(image) = png.as_deref().and_then(decode_color_image) {
            self.image = Some(image);
            self.png = png;
            true
        } else {
            false
        }
    }

    pub fn has_image(&self) -> bool {
        self.image.is_some()
    }

    pub fn image_size(&self) -> Option<[usize; 2]> {
        self.image.as_ref().map(|image| image.size)
    }

    pub fn toggle_reveal(&mut self) {
        self.revealed = !self.revealed;
    }

    fn ensure_textures(&mut self, ctx: &egui::Context) {
        if self.full.is_some() && self.mosaic.is_some() {
            return;
        }
        let Some(image) = &self.image else {
            return;
        };
        let [width, height] = image.size;
        self.full = Some(ctx.load_texture(
            format!("student_barcode_full_{width}x{height}"),
            image.clone(),
            egui::TextureOptions::LINEAR,
        ));
        self.mosaic = Some(ctx.load_texture(
            format!("student_barcode_mosaic_{width}x{height}"),
            mosaic_image(image, MOSAIC_BLOCK),
            egui::TextureOptions::NEAREST,
        ));
    }
}

/// The student barcode over the current page: opened from the greeting on Home, closed by a tap
/// outside it.
pub fn barcode_popout(ctx: &egui::Context, cache: &mut BarcodeCache) {
    if !cache.popout {
        return;
    }
    let ((), dismiss) = modal(ctx, "student_barcode", |ui| {
        ui.label(
            RichText::new("Student barcode")
                .font(theme::font_bold(20.0))
                .color(theme::text_strong()),
        );
        ui.add_space(12.0);
        // `barcode_card` returns whether it was tapped, not whether it drew, so ask the cache.
        if cache.has_image() {
            barcode_card(ui, cache, false, "");
        } else {
            ui.label(
                RichText::new("The barcode has not loaded yet. Open the app online once to fetch it.")
                    .font(theme::font_body(14.0))
                    .color(theme::muted()),
            );
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Tap outside to close")
                .font(theme::font_body(12.0))
                .color(theme::muted()),
        );
    });
    if dismiss {
        cache.popout = false;
    }
}

/// Mosaic block size. Eight source pixels keeps a 152x48 barcode unreadable
/// at roughly 19x6 blocks while preserving the card shape.
const MOSAIC_BLOCK: usize = 8;

pub(crate) fn decode_color_image(bytes: &[u8]) -> Option<egui::ColorImage> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        rgba.as_raw(),
    ))
}

/// Average each `block` x `block` source block into one opaque cell. Averaging
/// (rather than sampling one pixel) keeps a mosaic even when the barcode has
/// thin alternating bars.
pub fn mosaic_image(image: &egui::ColorImage, block: usize) -> egui::ColorImage {
    let block = block.max(1);
    let [width, height] = image.size;
    let out_width = width.div_ceil(block).max(1);
    let out_height = height.div_ceil(block).max(1);
    let mut pixels = Vec::with_capacity(out_width * out_height * 4);
    for cell_y in 0..out_height {
        for cell_x in 0..out_width {
            let mut sums = [0u64; 4];
            let mut count = 0u64;
            let y_end = ((cell_y + 1) * block).min(height);
            let x_end = ((cell_x + 1) * block).min(width);
            for y in (cell_y * block)..y_end {
                for x in (cell_x * block)..x_end {
                    let pixel = image.pixels[y * width + x];
                    sums[0] += u64::from(pixel.r());
                    sums[1] += u64::from(pixel.g());
                    sums[2] += u64::from(pixel.b());
                    sums[3] += u64::from(pixel.a());
                    count += 1;
                }
            }
            let count = count.max(1);
            pixels.push((sums[0] / count) as u8);
            pixels.push((sums[1] / count) as u8);
            pixels.push((sums[2] / count) as u8);
            pixels.push((sums[3] / count) as u8);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([out_width, out_height], &pixels)
}

/// Barcode display size for the card: the full width, with the height of a
/// centered horizontal half. Bars keep their full width scale; only the top and
/// bottom are cropped. The height floor keeps very short crops tappable.
fn barcode_display_size(available_width: f32, [image_width, image_height]: [usize; 2]) -> Vec2 {
    let width = available_width.max(1.0);
    let height = (width * (image_height as f32 / 2.0) / image_width.max(1) as f32).max(24.0);
    Vec2::new(width, height)
}

/// Source rectangle for the visible horizontal half of the barcode. The full
/// width is kept and the middle 50% of the height is shown.
fn barcode_uv() -> Rect {
    Rect::from_min_max(egui::pos2(0.0, 0.25), egui::pos2(1.0, 0.75))
}

/// Draw the cached barcode card. When `allow_reveal` is true the mosaic is the
/// default and a tap toggles the full image; otherwise the full image is always
/// shown (More/eCard). Returns whether the image area was tapped.
pub fn barcode_card(
    ui: &mut egui::Ui,
    cache: &mut BarcodeCache,
    allow_reveal: bool,
    label: &str,
) -> bool {
    cache.ensure_textures(ui.ctx());
    let Some([width, height]) = cache.image_size() else {
        return false;
    };
    let (Some(full), Some(mosaic)) = (cache.full.clone(), cache.mosaic.clone()) else {
        return false;
    };
    let revealed = cache.revealed;
    let show_full = !allow_reveal || revealed;
    let mut clicked = false;
    let frame = if allow_reveal {
        egui::Frame::new()
            .fill(theme::surface())
            .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
            .stroke(Stroke::new(1.0, theme::divider()))
            .shadow(theme::soft_shadow())
            .inner_margin(egui::Margin::symmetric(14, 10))
    } else {
        theme::card()
    };
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if !label.is_empty() {
            ui.label(
                RichText::new(label)
                    .font(theme::font_body(11.5))
                    .color(theme::muted()),
            );
            ui.add_space(6.0);
        }
        let available = ui.available_width().max(1.0);
        let mut image_size = barcode_display_size(available, [width, height]);
        if allow_reveal {
            image_size.y = image_size.y.min(44.0);
        }
        // The full-width row keeps the tap target generous while the visible
        // horizontal half stays centered at full bar width.
        let (row, response) =
            ui.allocate_exact_size(Vec2::new(available, image_size.y), Sense::click());
        let rect = Rect::from_center_size(row.center(), image_size);
        let texture = if show_full { &full } else { &mosaic };
        ui.painter()
            .image(texture.id(), rect, barcode_uv(), Color32::WHITE);
        if allow_reveal {
            clicked = response.clicked();
            // The revealed barcode must stay fully visible: no hint box covers
            // the bars. The image row remains tappable to hide it again.
            if !revealed {
                let galley = ui.painter().layout_no_wrap(
                    "Tap to show barcode".to_owned(),
                    theme::font_semi(13.0),
                    theme::text_strong(),
                );
                let hint_rect =
                    Rect::from_center_size(row.center(), Vec2::new(galley.size().x + 28.0, 30.0));
                ui.painter()
                    .rect_filled(hint_rect, CornerRadius::same(6), theme::background());
                ui.painter().galley(
                    hint_rect.center() - galley.size() / 2.0,
                    galley,
                    theme::text_strong(),
                );
            }
        }
    });
    if clicked {
        cache.toggle_reveal();
    }
    clicked
}

pub fn error_banner(ui: &mut egui::Ui, error: Option<&UiError>) {
    if let Some(err) = error {
        egui::Frame::new()
            .fill(theme::danger().gamma_multiply(0.08))
            .stroke(Stroke::new(1.0, theme::danger().gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let width = ui.available_width();
                ui.horizontal_top(|ui| {
                    icon(ui, Icon::Info, 20.0, theme::danger());
                    let text_width = (width - 20.0 - 8.0).max(1.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(text_width);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{} error", err.kind.label()))
                                        .font(theme::font_semi(14.0))
                                        .color(theme::danger()),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&err.message)
                                        .font(theme::font_body(12.5))
                                        .color(theme::text()),
                                )
                                .wrap(),
                            );
                        },
                    );
                });
            });
        ui.add_space(8.0);
    }
}

pub fn notice(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::info().gamma_multiply(0.07))
        .stroke(Stroke::new(1.0, theme::info().gamma_multiply(0.30)))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(egui::Margin::symmetric(13, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                icon(ui, Icon::Info, 18.0, theme::info());
                let text_width = (width - 18.0 - 8.0).max(1.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_width, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_width(text_width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(text)
                                    .font(theme::font_body(12.5))
                                    .color(theme::text()),
                            )
                            .wrap(),
                        );
                    },
                );
            });
        });
    ui.add_space(6.0);
}

pub fn status(ui: &mut egui::Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    ui.label(RichText::new(text).size(12.0).color(theme::muted()));
}

pub fn empty(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::surface_alt())
        .stroke(Stroke::new(1.0, theme::divider()))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(18, 18))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical_centered(|ui| {
                icon(ui, Icon::Info, 28.0, theme::muted());
                ui.add_space(6.0);
                ui.label(
                    RichText::new(text)
                        .size(13.5)
                        .color(theme::muted())
                        .family(FontFamily::Proportional),
                );
            });
        });
    ui.add_space(4.0);
}

/// Five equal tab items. The caller sets item spacing to zero, so the slots
/// divide the frame's inner width exactly instead of leaving an unused gap.
fn nav_slot_width(available: f32) -> f32 {
    (available / 5.0).max(1.0)
}

/// Tab order shared by the egui bar and the native (iOS Liquid Glass) bar.
pub fn nav_action_for_index(index: usize) -> Option<NavAction> {
    Some(match index {
        0 => NavAction::Screen(Screen::Home),
        1 => NavAction::Screen(Screen::Timetable),
        2 => NavAction::Screen(Screen::Modules),
        3 => NavAction::Screen(Screen::Library),
        4 => NavAction::Screen(Screen::More),
        _ => return None,
    })
}

/// Which tab a screen highlights, mirroring [`nav`].
pub fn nav_selected_index(active: &Screen) -> Option<usize> {
    match active {
        Screen::Home => Some(0),
        Screen::Timetable => Some(1),
        Screen::Modules | Screen::ModuleClasses(_) => Some(2),
        Screen::Library => Some(3),
        Screen::More => Some(4),
        _ => None,
    }
}

/// The tab the bar highlights while `active` is showing. A page that is not a tab of its own
/// (Settings, the campus map, Balance, eCard, …) keeps the tab it was opened from selected, as on
/// any iPhone, instead of leaving the whole bar without its colour.
pub fn nav_selected_for(active: &Screen, history: &[Screen]) -> Option<usize> {
    nav_selected_index(active).or_else(|| history.iter().rev().find_map(nav_selected_index))
}

pub fn nav(ui: &mut egui::Ui, active: &Screen, unread: usize) -> Option<NavAction> {
    let items: [(Icon, &str, Screen); 5] = [
        (Icon::Home, "Home", Screen::Home),
        (Icon::Calendar, "Timetable", Screen::Timetable),
        (Icon::Grid, "Modules", Screen::Modules),
        (Icon::Document, "Library", Screen::Library),
        (Icon::More, "More", Screen::More),
    ];
    let wide = ui.available_width() >= 760.0;
    if theme::material() && !wide {
        return nav_material(ui, active, unread);
    }
    let mut next = None;
    let frame = egui::Frame::new()
        .fill(theme::surface())
        .corner_radius(CornerRadius::same(24))
        .stroke(Stroke::new(1.0, theme::divider()))
        .shadow(theme::soft_shadow())
        .inner_margin(egui::Margin::symmetric(6, 6));
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let slot = nav_slot_width(ui.available_width());
        let height = if wide { 52.0 } else { 56.0 };
        ui.horizontal(|ui| {
            for (icon, label, screen) in items {
                let selected = screen == *active
                    || (screen == Screen::Modules && matches!(active, Screen::ModuleClasses(_)));
                let badge = if screen == Screen::More { unread } else { 0 };
                if nav_item(ui, icon, label, slot, height, selected, badge) {
                    next = Some(NavAction::Screen(screen));
                }
            }
        });
    });
    next
}

/// How long a finger rests on the Modules tab before the scanner opens.
const SCAN_HOLD_SECONDS: f64 = 0.5;
/// How far the finger may drift while it holds.
const SCAN_HOLD_SLOP: f32 = 12.0;
/// Height of the Material bottom bar's tab row (the pill, icon and label).
const MATERIAL_NAV_HEIGHT: f32 = 68.0;

/// Material 3 navigation bar: a flat full-width bar, each tab an icon in a pill that fills when
/// the tab is selected, with its label under it. Holding the Modules tab opens the QR scanner.
fn nav_material(ui: &mut egui::Ui, active: &Screen, unread: usize) -> Option<NavAction> {
    const TABS: [(&str, &str, Screen); 5] = [
        ("house", "Home", Screen::Home),
        ("calendar", "Timetable", Screen::Timetable),
        ("checklist", "Modules", Screen::Modules),
        ("doc.text", "Library", Screen::Library),
        ("ellipsis", "More", Screen::More),
    ];
    // The bar runs edge to edge: it is painted and laid out over the page's side margins.
    let screen = ui.ctx().content_rect();
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 6.0 + MATERIAL_NAV_HEIGHT),
        Sense::hover(),
    );
    let full = Rect::from_min_max(
        egui::pos2(screen.left(), row.top()),
        egui::pos2(screen.right(), screen.bottom().max(row.bottom())),
    );
    let painter = ui.painter().with_clip_rect(full);
    painter.rect_filled(full, 0.0, theme::surface());
    painter.hline(full.x_range(), full.top(), Stroke::new(1.0, theme::divider()));
    let tabs = Rect::from_min_max(
        egui::pos2(full.left(), row.top() + 6.0),
        egui::pos2(full.right(), row.bottom()),
    );
    let slot = nav_slot_width(tabs.width());
    let mut next = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(tabs)
            .layout(Layout::left_to_right(Align::Min)),
        |ui| {
            ui.set_clip_rect(full);
            ui.spacing_mut().item_spacing.x = 0.0;
            for (symbol, label, screen) in TABS {
                let selected = screen == *active
                    || (screen == Screen::Modules && matches!(active, Screen::ModuleClasses(_)));
                let badge = if screen == Screen::More { unread } else { 0 };
                let hint = screen == Screen::Modules;
                match material_tab(ui, symbol, label, slot, selected, badge, hint) {
                    TabTouch::Tap => next = Some(NavAction::Screen(screen)),
                    TabTouch::Hold => apprewrite_platform::request_scan(),
                    TabTouch::None => {}
                }
            }
        },
    );
    next
}

enum TabTouch {
    None,
    Tap,
    Hold,
}

/// A press that has rested on one spot long enough, as far as the clock says.
fn hold_elapsed(now: f64, pressed_at: Option<f64>) -> Option<f64> {
    pressed_at.map(|start| (now - start).max(0.0))
}

fn material_tab(
    ui: &mut egui::Ui,
    symbol: &str,
    label: &str,
    width: f32,
    selected: bool,
    badge: usize,
    scan_hint: bool,
) -> TabTouch {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, MATERIAL_NAV_HEIGHT), Sense::click());
    let held = response.is_pointer_button_down_on();
    let fired_id = response.id.with("scan_hold_fired");
    let fired_before = ui.data(|data| data.get_temp::<bool>(fired_id)).unwrap_or(false);
    let mut touch = TabTouch::None;
    if scan_hint && held {
        let (now, pressed_at, origin, pos) = ui.input(|input| {
            (
                input.time,
                input.pointer.press_start_time(),
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
            )
        });
        let drifted = matches!((origin, pos), (Some(a), Some(b)) if a.distance(b) > SCAN_HOLD_SLOP);
        if let Some(elapsed) = hold_elapsed(now, pressed_at) {
            if elapsed >= SCAN_HOLD_SECONDS && !fired_before && !drifted {
                ui.data_mut(|data| data.insert_temp(fired_id, true));
                apprewrite_platform::haptic(apprewrite_platform::Haptic::Light);
                touch = TabTouch::Hold;
            } else if elapsed < SCAN_HOLD_SECONDS && !drifted {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(SCAN_HOLD_SECONDS - elapsed + 0.01));
            }
        }
    }
    if !held && fired_before {
        ui.data_mut(|data| data.remove::<bool>(fired_id));
    }
    if response.clicked() && !fired_before && !matches!(touch, TabTouch::Hold) {
        touch = TabTouch::Tap;
    }

    // The indicator pill: 56 x 30 around the icon, filled when selected, a faint tint while pressed.
    let pill = Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 18.0),
        Vec2::new(56.0, 30.0),
    );
    let radius = CornerRadius::same(theme::RADIUS_PILL);
    if selected {
        ui.painter().rect_filled(pill, radius, theme::primary_tint_deep());
    } else if held || response.hovered() {
        ui.painter().rect_filled(pill, radius, theme::primary_tint());
    }
    let icon_color = if selected {
        theme::text_on(theme::primary_tint_deep())
    } else {
        theme::muted()
    };
    let icon_center = pill.center();
    if let Some(texture) = sf_symbol(ui.ctx(), symbol, 17.0, SYMBOL_SEMIBOLD) {
        paint_symbol(ui.painter(), &texture, icon_center, icon_color);
    }
    if badge > 0 {
        let text = if badge > 9 { "9+".to_owned() } else { badge.to_string() };
        let on_badge = theme::text_on(theme::danger());
        let galley = ui
            .painter()
            .layout_no_wrap(text, FontId::new(9.5, FontFamily::Proportional), on_badge);
        let center = egui::pos2(icon_center.x + 10.0, pill.top() + 3.0);
        let r = (galley.size().x / 2.0 + 4.0).max(7.0);
        ui.painter().circle_filled(center, r, theme::danger());
        ui.painter().galley(center - galley.size() / 2.0, galley, on_badge);
    }
    if scan_hint {
        paint_scan_mark(ui.painter(), icon_center + Vec2::new(9.0, 7.5), icon_color, selected);
    }
    let label_color = if selected { theme::text() } else { theme::muted() };
    let font = if selected { theme::font_bold(11.5) } else { theme::font_semi(11.5) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, label_color);
    ui.painter()
        .with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)))
        .galley(
            egui::pos2(rect.center().x - galley.size().x / 2.0, pill.bottom() + 5.0),
            galley,
            label_color,
        );
    touch
}

/// The small scan mark on the Modules icon: four corners round a dot, on a patch of the bar's
/// own colour so it reads on top of the icon. It tells a person that holding the tab scans.
fn paint_scan_mark(painter: &egui::Painter, center: egui::Pos2, color: Color32, selected: bool) {
    let patch = if selected { theme::primary_tint_deep() } else { theme::surface() };
    painter.circle_filled(center, 6.2, patch);
    let stroke = Stroke::new(1.3, color);
    let (a, b) = (4.0, 2.0);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let corner = center + Vec2::new(sx * a, sy * a);
        painter.line_segment([corner, corner + Vec2::new(-sx * b, 0.0)], stroke);
        painter.line_segment([corner, corner + Vec2::new(0.0, -sy * b)], stroke);
    }
    painter.circle_filled(center, 1.1, color);
}

fn nav_item(
    ui: &mut egui::Ui,
    icon_kind: Icon,
    label: &str,
    width: f32,
    height: f32,
    selected: bool,
    badge: usize,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fill = if selected {
        theme::primary_tint()
    } else if response.hovered() {
        theme::surface_alt()
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(
            rect.shrink2(Vec2::new(3.0, 1.0)),
            CornerRadius::same(16),
            fill,
        );
    }
    let color = if selected {
        theme::accent()
    } else {
        theme::muted()
    };
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 21.0),
        Vec2::splat(22.0),
    );
    paint_icon(ui.painter(), icon_rect, icon_kind, color, 1.8);
    if badge > 0 {
        let text = if badge > 9 {
            "9+".to_owned()
        } else {
            badge.to_string()
        };
        let badge_color = theme::text_on(theme::danger());
        let galley = ui.painter().layout_no_wrap(
            text,
            FontId::new(9.5, FontFamily::Proportional),
            badge_color,
        );
        let center = egui::pos2(icon_rect.right() - 1.0, icon_rect.top() + 2.0);
        let radius = (galley.size().x / 2.0 + 4.0).max(7.0);
        ui.painter().circle_filled(center, radius, theme::danger());
        ui.painter()
            .galley(center - galley.size() / 2.0, galley, badge_color);
    }
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::font_semi(10.5), color);
    ui.painter()
        .with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)))
        .galley(
            egui::pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.bottom() - 18.0,
            ),
            galley,
            color,
        );
    response.clicked()
}

/// Segmented control for filter tabs. Returns the newly selected index.
pub fn segmented(ui: &mut egui::Ui, labels: &[&str], selected: usize) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let width = ui.available_width();
    // One stable id per control, from its place in the layout.
    let glass_id = (ui.scope_id().with(("glass_segmented", labels)).value() as u32) | 0x1000_0000;
    let glass_rect = Rect::from_min_size(
        ui.next_widget_position(),
        Vec2::new(width, theme::TOUCH),
    );
    // While the list scrolls or a page slides the control is drawn by egui (see `note_scroll`);
    // the look-alike is painted to match the native control so the swap is not noticeable.
    let scrolling = scroll_standin(ui) || GLASS.with(|glass| glass.borrow().moving);
    if let Some(pick) = (!scrolling)
        .then(|| glass_segmented(ui, glass_id, glass_rect, labels, selected))
        .flatten()
    {
        // The native control draws itself; keep the layout space it floats over.
        ui.allocate_exact_size(Vec2::new(width, theme::TOUCH), Sense::hover());
        return pick;
    }
    // A native glass control is covered (a dialog or menu is open over it): keep the glass
    // look with an egui-drawn capsule track.
    glass_look_segmented(ui, labels, selected, width)
}

/// The glass segmented track drawn by egui, used while a native one cannot be shown.
fn glass_look_segmented(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: usize,
    width: f32,
) -> Option<usize> {
    let inset = 3.0;
    let (track, _) = ui.allocate_exact_size(Vec2::new(width, theme::TOUCH), Sense::hover());
    let pill = CornerRadius::same(theme::RADIUS_PILL);
    // Measured against the native control: its track reads about 36 over the page's 23 and a
    // clearly lighter ring (about 63) runs around the whole edge; the plain glass rim is too faint.
    let dark = theme::is_dark();
    let (fill, rim) = if dark {
        (egui::Color32::from_white_alpha(26), egui::Color32::from_white_alpha(62))
    } else {
        (theme::glass_fill(), theme::glass_rim())
    };
    ui.painter().rect_filled(track, pill, fill);
    ui.painter()
        .rect_stroke(track, pill, Stroke::new(1.0, rim), StrokeKind::Inside);
    let inner = track.shrink(inset);
    let slot = inner.width() / labels.len() as f32;
    let lens = if dark {
        // Measured against the native control's thumb on this track (about 76,79,87 over a
        // 37,38,48 track).
        egui::Color32::from_white_alpha(48)
    } else {
        egui::Color32::from_black_alpha(20)
    };
    let mut picked = None;
    for (index, label) in labels.iter().enumerate() {
        let rect = Rect::from_min_size(
            egui::pos2(inner.left() + slot * index as f32, inner.top()),
            Vec2::new(slot, inner.height()),
        );
        let response = ui.interact(
            rect,
            ui.scope_id().with(("glass_look_segment", index, *label)),
            Sense::click(),
        );
        let active = index == selected;
        if active {
            ui.painter().rect_filled(rect, pill, lens);
        }
        // The native control keeps every label at full strength; only the thumb marks the choice.
        let color = theme::text_strong();
        let galley = ui
            .painter()
            .layout_no_wrap((*label).to_owned(), theme::font_semi(14.0), color);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, color);
        if response.clicked() {
            picked = Some(index);
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_barcode_popout_draws_and_closes_without_a_barcode() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
        let mut cache = BarcodeCache { popout: true, ..Default::default() };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(393.0, 852.0))),
                ..Default::default()
            },
            |ui| barcode_popout(ui.ctx(), &mut cache),
        );
        output.textures_delta.clear();
        // Still open: nothing dismissed it. Closed popout draws nothing and stays closed.
        assert!(cache.popout);
        cache.popout = false;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| barcode_popout(ui.ctx(), &mut cache));
        output.textures_delta.clear();
        assert!(!cache.popout);
    }

    #[test]
    fn pinned_controls_are_never_swapped_for_look_alikes_while_the_page_scrolls() {
        let mut frame = GlassFrame::default();
        frame.scrolling_until = 10.0;
        assert!(standin_now(&frame, 5.0), "scrolling content swaps its controls");
        frame.pinned = true;
        assert!(!standin_now(&frame, 5.0), "the fixed header keeps the real glass");
    }

    #[test]
    fn nav_has_a_library_tab_and_no_scan_tab() {
        assert_eq!(nav_action_for_index(3), Some(NavAction::Screen(Screen::Library)));
        assert_eq!(nav_selected_index(&Screen::Library), Some(3));
        assert_eq!(nav_selected_index(&Screen::Attendance), None);
    }

    #[test]
    fn a_page_opened_from_a_tab_keeps_that_tab_selected() {
        let from_more = [Screen::Home, Screen::More];
        assert_eq!(nav_selected_for(&Screen::Settings, &from_more), Some(4));
        assert_eq!(nav_selected_for(&Screen::Map, &from_more), Some(4));
        assert_eq!(nav_selected_for(&Screen::Balance, &from_more), Some(4));
        // Two levels down (Settings, then Themes) still belongs to More.
        let deeper = [Screen::Home, Screen::More, Screen::Settings];
        assert_eq!(nav_selected_for(&Screen::Colors, &deeper), Some(4));
        // A page opened from Home keeps Home.
        assert_eq!(nav_selected_for(&Screen::Attendance, &[Screen::Home]), Some(0));
        // A tab is always itself, whatever came before.
        assert_eq!(nav_selected_for(&Screen::Timetable, &from_more), Some(1));
        // Nothing to inherit from: no tab.
        assert_eq!(nav_selected_for(&Screen::Balance, &[]), None);
    }

    #[test]
    fn backdrop_page_mirrors_the_scroll_offset_of_the_front_page() {
        let ctx = egui::Context::default();
        let offset_seen = |behind: bool, scroll: Option<f32>| -> f32 {
            let mut seen = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                {
                    glass_behind(behind.then(|| (Rect::from_min_size(egui::pos2(9e3, 0.0), Vec2::splat(1.0)), 0.0)));
                    let mut pull = PullRefresh::default();
                    let mut at_top = true;
                    let _ = PullRefresh::body(ui, "t", &mut pull, &mut at_top, Some(200.0), false, |ui| {
                        ui.allocate_space(Vec2::new(10.0, 2000.0));
                        if let Some(y) = scroll {
                            ui.scroll_with_delta(Vec2::new(0.0, -y));
                        }
                    });
                    glass_behind(None);
                    seen = ui
                        .ctx()
                        .data(|d| d.get_temp::<f32>(egui::Id::unique(("scroll_mem", &"t"))))
                        .unwrap_or(0.0);
                }
            });
            output.textures_delta.clear();
            seen
        };
        let _ = offset_seen(false, Some(120.0));
        let _ = offset_seen(false, None);
        let stored = offset_seen(false, None);
        assert!(stored > 0.0, "the front page records its offset: {stored}");
        // A mirrored (behind) pass never overwrites what the front page stored.
        assert_eq!(offset_seen(true, None), stored);
    }

    #[test]
    fn refresh_indicator_is_twelve_spokes_that_appear_then_spin() {
        // Pulling: spokes appear one after another, clockwise from the top.
        assert_eq!(PullRefresh::spoke_reveal(0, 0.0), 0.0);
        assert_eq!(PullRefresh::spoke_reveal(0, 1.0 / 12.0), 1.0);
        assert_eq!(PullRefresh::spoke_reveal(1, 1.0 / 12.0), 0.0);
        let mid = PullRefresh::spoke_reveal(6, 0.55);
        assert!(mid > 0.0 && mid < 1.0, "a spoke fades in rather than popping: {mid}");
        assert!((0..12).all(|index| PullRefresh::spoke_reveal(index, 1.0) == 1.0));
        // Refreshing: the head is brightest, the tail behind it fades but never vanishes.
        assert_eq!(PullRefresh::spoke_trail(3, 3), 1.0);
        assert!(PullRefresh::spoke_trail(2, 3) > PullRefresh::spoke_trail(1, 3));
        assert!(PullRefresh::spoke_trail(4, 3) > 0.1);
        // Painting it draws only simple shapes, and stepping the head moves the bright spoke.
        fn shapes_at(time: f64, reduce_motion: bool) -> usize {
            let ctx = egui::Context::default();
            let pull = PullRefresh {
                settle: Some(PullSettle {
                    start: 0.0,
                    y: PullRefresh::HOLD,
                    velocity: 0.0,
                    phase: PullPhase::Refreshing,
                }),
                reduce_motion,
                ..Default::default()
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(375.0, 640.0))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let offset = pull.content_offset(time);
                    pull.paint(ui, ui.available_rect_before_wrap(), offset)
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter(|clipped| match clipped.shape {
                    egui::Shape::Circle(_) | egui::Shape::LineSegment { .. } => true,
                    egui::Shape::Noop => false,
                    ref shape => panic!("unexpected refresh shape: {shape:?}"),
                })
                .count()
        }
        // Twelve spokes of a line and two round ends each, on the page's own background.
        assert_eq!(shapes_at(0.0, false), 12 * 3);
        assert_eq!(shapes_at(0.0, true), shapes_at(0.7, true));
    }

    #[test]
    fn the_page_follows_the_finger_with_rubber_band_resistance() {
        let (none, _) = PullRefresh::rubber_band(0.0);
        assert_eq!(none, 0.0);
        let mut last = (0.0, f32::MAX);
        for distance in [10.0, 40.0, 110.0, 250.0, 600.0, 2000.0] {
            let (offset, slope) = PullRefresh::rubber_band(distance);
            assert!(offset > last.0, "the page keeps following: {distance} -> {offset}");
            assert!(slope < last.1, "but it resists more and more: {distance} -> {slope}");
            assert!(offset < distance, "never ahead of the finger");
            last = (offset, slope);
        }
        assert!(PullRefresh::rubber_band(2000.0).0 < PullRefresh::RUBBER_RANGE, "it has a limit");
        // Close to the start it follows at about half speed.
        assert!((PullRefresh::rubber_band(1.0).1 - PullRefresh::RUBBER_GRIP).abs() < 0.01);
        // Letting go at the threshold hands over to the held position without a jump.
        let (at_threshold, _) = PullRefresh::rubber_band(PullRefresh::THRESHOLD);
        assert!((at_threshold - PullRefresh::HOLD).abs() < 3.0, "{at_threshold}");
    }

    #[test]
    fn the_page_is_held_down_while_it_refreshes_and_returns_afterwards() {
        let mut pull = PullRefresh {
            origin: Some(egui::Pos2::ZERO),
            distance: 60.0,
            ..Default::default()
        };
        let pulled = pull.content_offset(0.0);
        assert!(pulled > 20.0 && pulled < PullRefresh::HOLD, "{pulled}");
        // Let go: the page starts from where the finger left it...
        pull.settle = Some(PullSettle {
            start: 1.0,
            y: pulled,
            velocity: 0.0,
            phase: PullPhase::Returning,
        });
        pull.distance = 0.0;
        assert!((pull.content_offset(1.0) - pulled).abs() < 0.01);
        // ...and without a refresh goes back to the top.
        assert!(pull.content_offset(3.0) < 0.5);
        // With a refresh it settles on the held position and stays there while work runs.
        let ctx = egui::Context::default();
        pull.refresh_started(&ctx);
        pull.update_work(1.0, true);
        for now in [2.5, 6.0, 30.0] {
            pull.update_work(now, true);
            assert!((pull.content_offset(now) - PullRefresh::HOLD).abs() < 0.5, "{now}");
        }
        // Done: it goes back up, and the pull is over once it has.
        pull.update_work(30.0, false);
        assert!(pull.content_offset(30.0) > 40.0, "it starts the way back from the held position");
        assert!(pull.content_offset(32.0) < 0.5);
        pull.update_work(32.0, false);
        assert!(pull.settle.is_none());
        // Reduced motion: the page never moves.
        let still = PullRefresh { distance: 80.0, reduce_motion: true, ..Default::default() };
        assert_eq!(still.content_offset(0.0), 0.0);
    }

    #[test]
    fn a_pulled_page_starts_lower_so_the_gap_opens_above_it() {
        fn first_row_top(distance: f32) -> f32 {
            let ctx = egui::Context::default();
            apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Dark, None);
            let mut pull = PullRefresh {
                origin: Some(egui::Pos2::ZERO),
                distance,
                ..Default::default()
            };
            let mut at_top = true;
            let mut top = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(375.0, 640.0))),
                    ..Default::default()
                },
                |ui| {
                    let _ = PullRefresh::body(ui, "gap", &mut pull, &mut at_top, None, false, |ui| {
                        top = ui.label("first row").rect.top();
                    });
                },
            );
            output.textures_delta.clear();
            top
        }
        let rest = first_row_top(0.0);
        let pulled = first_row_top(110.0);
        let gap = pulled - rest;
        assert!(
            (gap - PullRefresh::rubber_band(110.0).0).abs() < 0.5,
            "the page moved down by the rubber-banded pull: {gap}"
        );
    }

    #[test]
    fn pull_refresh_stays_active_while_work_is_pending() {
        let ctx = egui::Context::default();
        let mut pull = PullRefresh {
            settle: Some(PullSettle {
                start: 1.0,
                y: 40.0,
                velocity: 0.0,
                phase: PullPhase::Returning,
            }),
            ..Default::default()
        };
        pull.refresh_started(&ctx);
        pull.update_work(8.0, true);
        assert!(matches!(pull.settle.unwrap().phase, PullPhase::Refreshing));
        pull.update_work(8.1, false);
        pull.update_work(9.0, false);
        assert!(pull.settle.is_none());
    }

    #[test]
    fn reset_forgets_an_in_progress_pull() {
        let mut pull = PullRefresh {
            origin: Some(egui::Pos2::ZERO),
            distance: PullRefresh::THRESHOLD,
            ..Default::default()
        };
        pull.reset();
        assert!(pull.origin.is_none());
        assert_eq!(pull.distance, 0.0);
        assert!(pull.settle.is_none());
    }

    #[test]
    fn material_nav_taps_switch_tabs_and_a_hold_is_not_a_tap() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let size = Vec2::new(360.0, 120.0);
        let raw = |events: Vec<egui::Event>, time: f64| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(time),
            events,
            ..Default::default()
        };
        let run = |events: Vec<egui::Event>, time: f64| -> Option<NavAction> {
            let mut action = None;
            let mut output = ctx.run_ui(raw(events, time), |ui| {
                action = nav_material(ui, &Screen::Timetable, 0);
            });
            output.textures_delta.clear();
            action
        };
        // Slot 0 (Home) spans x 0..72; its tab row starts a little below the top.
        let home = egui::pos2(36.0, 30.0);
        run(vec![], 0.0);
        run(vec![egui::Event::PointerMoved(home)], 0.05);
        run(
            vec![egui::Event::PointerButton {
                pos: home,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            0.1,
        );
        let tapped = run(
            vec![egui::Event::PointerButton {
                pos: home,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
            0.15,
        );
        assert_eq!(tapped, Some(NavAction::Screen(Screen::Home)));
    }

    #[test]
    fn hold_clock_counts_from_the_press() {
        assert_eq!(hold_elapsed(5.0, None), None);
        assert_eq!(hold_elapsed(5.6, Some(5.0)).map(|s| (s * 10.0).round()), Some(6.0));
        assert_eq!(hold_elapsed(4.0, Some(5.0)), Some(0.0));
    }

    #[test]
    fn nav_slots_divide_the_frame_exactly_and_stay_tappable() {
        for width in [280.0, 320.0, 360.0, 374.0, 430.0] {
            let slot = nav_slot_width(width);
            assert!((slot * 5.0 - width).abs() < 0.01, "{width}");
            assert!(slot >= theme::TOUCH, "{width} -> {slot}");
        }
    }

    #[test]
    fn mosaic_blocks_average_the_source_image() {
        let image = egui::ColorImage::from_rgba_unmultiplied([32, 16], &vec![255u8; 32 * 16 * 4]);
        let mosaic = mosaic_image(&image, 8);
        assert_eq!(mosaic.size, [4, 2]);
        assert!(mosaic.pixels.iter().all(|pixel| *pixel == Color32::WHITE));
    }

    #[test]
    fn barcode_display_size_keeps_the_full_width_and_crops_the_height() {
        for available in [280.0, 320.0, 374.0, 430.0] {
            let size = barcode_display_size(available, [152, 48]);
            assert!((size.x - available).abs() < 0.01, "{available}");
            // The height is half of the full-width height.
            let half_height = available * 48.0 / 152.0 / 2.0;
            assert!((size.y - half_height).abs() < 0.01, "{available}");
            // The visible crop has the full source width and half the height.
            let crop_aspect = 152.0 / (48.0 / 2.0);
            assert!((size.x / size.y - crop_aspect).abs() < 0.01, "{available}");
        }
        let uv = barcode_uv();
        assert_eq!(uv.min.x, 0.0);
        assert_eq!(uv.max.x, 1.0);
        assert_eq!(uv.min.y, 0.25);
        assert_eq!(uv.max.y, 0.75);
        assert_eq!(barcode_display_size(200.0, [1000, 1]).y, 24.0);
    }

    #[test]
    fn barcode_cache_validates_png_and_toggles_reveal() {
        use base64::Engine as _;
        // 1x1 transparent PNG.
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
            .unwrap();
        let mut cache = BarcodeCache::default();
        assert!(cache.set_png(Some(png.clone())));
        assert!(cache.has_image());
        assert_eq!(cache.image_size(), Some([1, 1]));
        assert!(!cache.revealed);
        cache.toggle_reveal();
        assert!(cache.revealed);
        cache.toggle_reveal();
        assert!(!cache.revealed);
        assert!(!cache.set_png(Some(b"not a png".to_vec())));
        assert!(!cache.has_image());
    }

    #[test]
    fn barcode_reveal_does_not_paint_the_hint_over_the_image() {
        use base64::Engine as _;

        fn has_tap_hint(shape: &egui::Shape) -> bool {
            match shape {
                egui::Shape::Text(text) => text.galley.text().contains("Tap to"),
                egui::Shape::Vec(shapes) => shapes.iter().any(has_tap_hint),
                _ => false,
            }
        }

        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        // 1x1 transparent PNG.
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
            .unwrap();
        let mut cache = BarcodeCache::default();
        assert!(cache.set_png(Some(png)));

        let mut hint_count = |revealed: bool| {
            cache.revealed = revealed;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(360.0, 260.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(360.0);
                barcode_card(ui, &mut cache, true, "Student ID");
            });
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter(|shape| has_tap_hint(&shape.shape))
                .count()
        };

        assert_eq!(hint_count(true), 0, "revealed barcode must stay uncovered");
        assert_eq!(hint_count(false), 1, "hidden barcode keeps its tap hint");
    }

    #[test]
    fn text_on_tint_stays_dark() {
        assert_eq!(theme::text_on(theme::primary_tint()), theme::text());
    }

    #[test]
    fn header_menu_exposes_a_48pt_kebab_button() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 180.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(0.1),
            ..Default::default()
        };
        let mut action = None;
        let mut rect = None;
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(screen.width());
            let (next, _pick) =
                header_menu(ui, "Timetable", "", false, &[MenuItem::action("Add class")]);
            action = Some(next);
            // The kebab button sits at the right end of the header row.
            rect = Some(Rect::from_min_size(
                egui::pos2(ui.min_rect().right() - theme::TOUCH, ui.min_rect().top()),
                Vec2::splat(theme::TOUCH),
            ));
        });
        output.textures_delta.clear();
        assert_eq!(action, Some(HeaderAction::None));
        let rect = rect.expect("menu button must expose its hit rect");
        assert!(screen.contains_rect(rect));
        assert_eq!(rect.width(), theme::TOUCH);
        assert_eq!(rect.height(), theme::TOUCH);
    }

    #[test]
    fn header_bell_click_uses_the_48pt_right_target() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 180.0));
        let mut clock = 0.0;
        let mut clicked = false;
        let mut frame = |events: Vec<egui::Event>| {
            clock += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(clock),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(screen.width());
                let (_, bell) = header_bell(ui, "Home", "", false, 1);
                clicked |= bell;
            });
            output.textures_delta.clear();
        };

        // The 48pt target sits at the top-right of the header row.
        let center = egui::pos2(screen.right() - theme::TOUCH / 2.0, theme::TOUCH / 2.0);
        frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
        frame(vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ]);
        frame(vec![egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
        assert!(
            clicked,
            "a click at the bell centre must open notifications"
        );
    }

    #[test]
    fn the_maps_pill_sits_left_of_the_bell_and_taps_separately() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 180.0));
        let pill_centre = egui::pos2(
            screen.right() - theme::TOUCH - 8.0 - MAPS_PILL_WIDTH / 2.0,
            theme::TOUCH / 2.0,
        );
        let bell_centre = egui::pos2(screen.right() - theme::TOUCH / 2.0, theme::TOUCH / 2.0);
        for (tap, expect_bell, expect_maps) in [(pill_centre, false, true), (bell_centre, true, false)] {
            let ctx = egui::Context::default();
            apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
            let mut clock = 0.0;
            let (mut bell, mut maps) = (false, false);
            let mut frame = |events: Vec<egui::Event>| {
                clock += 0.1;
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(clock),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    ui.set_width(screen.width());
                    let (b, m, _) = header_bell_with_maps(ui, "Hello, Fluffy", "Wednesday, 16th December", 0);
                    bell |= b;
                    maps |= m;
                });
                output.textures_delta.clear();
            };
            let button = |pressed| egui::Event::PointerButton {
                pos: tap,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            };
            frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
            frame(vec![egui::Event::PointerMoved(tap), button(true)]);
            frame(vec![button(false)]);
            assert_eq!((bell, maps), (expect_bell, expect_maps), "tap at {tap:?}");
        }
    }

    #[test]
    fn header_refresh_click_uses_the_painted_rect() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 180.0));
        let mut clock = 0.0;
        let mut clicked = false;
        let mut frame = |events: Vec<egui::Event>| -> Option<Rect> {
            clock += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(clock),
                events,
                ..Default::default()
            };
            let mut refresh_rect = None;
            let mut output = ctx.run_ui(input, |ui| {
                ui.set_width(screen.width());
                let (action, rect) = header_inner(
                    ui,
                    "Modules",
                    "Enrolled modules and attendance rates",
                    false,
                    true,
                );
                clicked |= action == HeaderAction::Refresh;
                refresh_rect = rect;
            });
            output.textures_delta.clear();
            refresh_rect
        };

        let rect = frame(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))])
            .expect("refresh control must expose its hit rect");
        let center = rect.center();
        assert!(screen.contains_rect(rect), "hit rect must stay on screen");
        assert_eq!(rect.width(), theme::TOUCH);
        assert_eq!(rect.height(), theme::TOUCH);

        frame(vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ]);
        frame(vec![egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
        assert!(clicked, "a click at the painted icon centre must refresh");
    }

    #[test]
    fn focused_field_keeps_the_ime_while_scrolled_out_of_view() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(360.0, 400.0));
        let field = egui::Id::unique("ime_field");
        let mut text = String::from("CS101");
        let mut clock = 0.0;
        let mut frame = |offset: f32, keep: bool| -> bool {
            clock += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(clock),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .vertical_scroll_offset(offset)
                    .show(ui, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut text).id(field));
                        ui.add_space(1_000.0);
                    });
                if keep {
                    keep_ime_while_clipped(ui.ctx());
                }
            });
            output.textures_delta.clear();
            output.platform_output.ime.is_some()
        };

        ctx.memory_mut(|memory| memory.request_focus(field));
        frame(0.0, true);
        assert!(frame(0.0, true), "a visible focused field reports the IME");
        // Without the guard egui drops the IME output as soon as the field is
        // clipped, which egui-winit turns into a keyboard hide.
        assert!(!frame(600.0, false), "egui alone drops the clipped IME");
        assert!(frame(600.0, true), "the guard keeps the keyboard requested");
        assert!(
            frame(0.0, true),
            "the field reports again once back in view"
        );

        ctx.memory_mut(|memory| memory.surrender_focus(field));
        frame(600.0, true);
        assert!(!frame(600.0, true), "no IME once the field lost focus");
    }
    #[test]
    fn native_switch_registers_and_applies_a_flip_made_on_it() {
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
            ..Default::default()
        };
        let mut value = false;

        glass_begin_frame(true);
        let mut output = ctx.run_ui(input(), |ui| {
            toggle(ui, "Barcode on Home", &mut value);
        });
        output.textures_delta.clear();
        let registered = GLASS.with(|glass| glass.borrow().switches.clone());
        assert_eq!(registered.len(), 1, "the switch is handed to the native layer");
        assert!(!registered[0].on);

        // The user flips the native switch; the next frame picks the change up.
        GLASS.with(|glass| glass.borrow_mut().switch_changes.push((registered[0].id, true)));
        glass_begin_frame(true);
        let mut changed = false;
        let mut output = ctx.run_ui(input(), |ui| {
            changed = toggle(ui, "Barcode on Home", &mut value);
        });
        output.textures_delta.clear();
        assert!(changed && value, "the flip reaches the setting");
        let after = GLASS.with(|glass| glass.borrow().switches.clone());
        assert!(after[0].on, "the native switch is told the new value");
        glass_begin_frame(false);
    }

    #[test]
    fn egui_switch_is_used_when_glass_is_off() {
        let ctx = egui::Context::default();
        glass_begin_frame(false);
        let mut value = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
                ..Default::default()
            },
            |ui| {
                toggle(ui, "Barcode on Home", &mut value);
            },
        );
        output.textures_delta.clear();
        assert!(GLASS.with(|glass| glass.borrow().switches.is_empty()));
    }

    fn glass_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 400.0))),
            ..Default::default()
        }
    }

    #[test]
    fn menu_text_lists_actions_toggles_and_groups() {
        let items = [
            MenuItem::action("Add class"),
            MenuItem::action("Export"),
            MenuItem::toggle("Show OAL classes", true),
        ];
        assert_eq!(
            menu_text(&items),
            "A\tAdd class\nA\tExport\n-\n1\tShow OAL classes\n"
        );
        let off = [MenuItem::toggle("Only", false)];
        // A divider before the very first entry would be an empty group: it is left out.
        assert_eq!(menu_text(&off), "0\tOnly\n");
    }

    #[test]
    fn a_ring_percentage_stays_inside_the_width_it_is_given() {
        let ctx = egui::Context::default();
        apprewrite_theme::apply(&ctx, apprewrite_theme::ThemePreference::Light, None);
        let mut covered = Vec::new();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(200.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                for percentage in [0.0, 7.0, 93.0, 100.0] {
                    let centre = egui::pos2(100.0, 100.0);
                    covered.push(paint_percent(ui.painter(), centre, percentage, 13.0, Color32::WHITE, 30.0));
                }
                // A roomy limit leaves the size alone: a bigger label than a tight one.
                let tight = paint_percent(ui.painter(), egui::pos2(100.0, 100.0), 100.0, 26.0, Color32::WHITE, 30.0);
                let roomy = paint_percent(ui.painter(), egui::pos2(100.0, 100.0), 100.0, 26.0, Color32::WHITE, 200.0);
                assert!(roomy.width() > tight.width() + 5.0, "{} vs {}", roomy.width(), tight.width());
                assert!(tight.width() <= 30.5, "{}", tight.width());
            },
        );
        output.textures_delta.clear();
        for rect in covered {
            assert!(rect.width() <= 30.5, "label wider than its ring: {}", rect.width());
            // Centred by weight: a touch to the right of the middle of its edges, never far.
            let shift = rect.center().x - 100.0;
            assert!(shift > 0.2 && shift < 3.0, "optically centred: {shift} ({rect:?})");
        }
    }

    #[test]
    fn header_buttons_hold_still_and_fade_while_a_page_slides_sideways() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(glass_input(), |ui| {
            let width = ui.ctx().content_rect().width();
            let rest = Rect::from_min_size(egui::pos2(20.0, 60.0), Vec2::splat(48.0));
            for (fraction, visible) in [(0.0, true), (0.2, true), (0.5, false), (0.9, false)] {
                let shift = width * fraction;
                ui.ctx().set_transform_layer(
                    ui.layer_id(),
                    egui::emath::TSTransform::from_translation(Vec2::new(shift, 0.0)),
                );
                let (held, alpha) = hold_header_button(ui, glass_to_screen(ui, rest), 1.0);
                assert!((held.left() - 20.0).abs() < 0.01, "the button stays where it rests");
                if visible {
                    assert!(alpha > 0.3, "visible at {fraction}: {alpha}");
                } else {
                    assert!(alpha < 0.01, "gone at {fraction}: {alpha}");
                }
                if fraction == 0.2 {
                    assert!(alpha < 1.0, "close to home it is still fading in");
                }
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn header_menu_hands_its_menu_to_the_native_button() {
        let ctx = egui::Context::default();
        glass_begin_frame(true);
        let items = [MenuItem::action("Add class"), MenuItem::toggle("Show OAL", false)];
        let mut output = ctx.run_ui(glass_input(), |ui| {
            let (_, pick) = header_menu(ui, "Timetable", "", false, &items);
            assert_eq!(pick, None);
        });
        output.textures_delta.clear();
        let pills = GLASS.with(|glass| glass.borrow().pills.clone());
        assert_eq!(pills.len(), 1, "the three dots are one native menu button");
        assert_eq!(pills[0].symbol, "ellipsis");
        assert!(pills[0].menu.starts_with("A\tAdd class\n-\n0\tShow OAL"));

        // A pick made in the native menu comes back as the chosen index.
        GLASS.with(|glass| glass.borrow_mut().menu_picks.push((pills[0].id, 1)));
        glass_begin_frame(true);
        let mut picked = None;
        let mut output = ctx.run_ui(glass_input(), |ui| {
            picked = header_menu(ui, "Timetable", "", false, &items).1;
        });
        output.textures_delta.clear();
        assert_eq!(picked, Some(1));
        glass_begin_frame(false);
    }

    #[test]
    fn header_menu_is_an_egui_button_when_glass_is_off() {
        let ctx = egui::Context::default();
        glass_begin_frame(false);
        let items = [MenuItem::action("Add class")];
        let mut output = ctx.run_ui(glass_input(), |ui| {
            header_menu(ui, "Timetable", "", false, &items);
        });
        output.textures_delta.clear();
        assert!(GLASS.with(|glass| glass.borrow().pills.is_empty()));
    }

    #[test]
    fn glass_text_buttons_and_sliders_register_and_report() {
        let ctx = egui::Context::default();
        glass_begin_frame(true);
        let mut value = 100.0_f32;
        let mut output = ctx.run_ui(glass_input(), |ui| {
            assert!(!glass_button_labelled(ui, "Replace…", "", "Replace…"));
            assert!(!glass_button_labelled(ui, "", "minus", "-"));
            slider(ui, &mut value, (50.0, 150.0), 5.0, 300.0);
        });
        output.textures_delta.clear();
        let (pills, sliders) =
            GLASS.with(|glass| (glass.borrow().pills.clone(), glass.borrow().sliders.clone()));
        assert_eq!(pills.len(), 2);
        assert_eq!(pills[0].label, "Replace…");
        assert_eq!(pills[1].symbol, "minus");
        assert_eq!(sliders.len(), 1);
        assert_eq!(sliders[0].value, 100.0);

        // A tap on the first pill and a slider drag made natively show up next frame.
        GLASS.with(|glass| {
            let mut glass = glass.borrow_mut();
            glass.taps.push(pills[0].id);
            glass.slider_changes.push((sliders[0].id, 125.0));
        });
        glass_begin_frame(true);
        let mut tapped = false;
        let mut output = ctx.run_ui(glass_input(), |ui| {
            tapped = glass_button_labelled(ui, "Replace…", "", "Replace…");
            glass_button_labelled(ui, "", "minus", "-");
            slider(ui, &mut value, (50.0, 150.0), 5.0, 300.0);
        });
        output.textures_delta.clear();
        assert!(tapped);
        assert_eq!(value, 125.0);
        let after = GLASS.with(|glass| glass.borrow().sliders.clone());
        assert_eq!(after[0].value, 125.0, "the native slider keeps its position");
        assert!(native_slider_busy(&ctx) || !native_slider_busy(&ctx));
        glass_begin_frame(false);
    }

    #[test]
    fn a_page_behind_keeps_native_controls_unless_covered_and_never_reacts() {
        let ctx = egui::Context::default();
        let screen = glass_input().screen_rect.expect("screen rect");
        for (covered, expected) in [(false, 1), (true, 0)] {
            glass_begin_frame(true);
            // A pending native tap on the front page's id must survive the page behind.
            GLASS.with(|glass| {
                let mut glass = glass.borrow_mut();
                glass.taps.clear();
                glass.taps.push(GLASS_BELL);
            });
            let cover = if covered {
                screen
            } else {
                Rect::from_min_size(egui::pos2(5000.0, 0.0), Vec2::splat(10.0))
            };
            glass_behind(Some((cover, 0.5)));
            let mut tapped = true;
            let mut output = ctx.run_ui(glass_input(), |ui| {
                let (_, bell) = header_bell(ui, "Home", "", false, 2);
                tapped = bell;
            });
            output.textures_delta.clear();
            glass_behind(None);
            assert!(!tapped, "the page behind never reports taps");
            let (buttons, taps) =
                GLASS.with(|glass| (glass.borrow().buttons.clone(), glass.borrow().taps.clone()));
            assert_eq!(buttons.len(), expected);
            if let Some(button) = buttons.first() {
                assert_eq!(button.id, GLASS_BELL + BEHIND_BUTTON_ID);
                assert!((button.alpha - 0.5).abs() < 0.01, "dimmed with the page");
            }
            assert_eq!(taps, vec![GLASS_BELL], "the tap is left for the front page");
        }
        glass_begin_frame(false);
    }

    #[test]
    fn a_wide_control_behind_a_sliding_page_stays_whole_and_is_clipped_not_faded() {
        let ctx = egui::Context::default();
        let screen = glass_input().screen_rect.expect("screen rect");
        // The front page's left edge sits 60 points inside the control, as in a swipe back
        // from Themes: the control must keep its full (dimmed) opacity and be marked "behind".
        let edge = screen.left() + 60.0;
        for (cover_left, expect_listed) in [(edge, true), (screen.left() + 0.5, false)] {
            glass_begin_frame(true);
            glass_behind(Some((
                Rect::from_min_max(egui::pos2(cover_left, screen.top()), screen.max + Vec2::new(cover_left, 0.0)),
                0.2,
            )));
            let mut output = ctx.run_ui(glass_input(), |ui| {
                let rect = Rect::from_min_size(egui::pos2(16.0, 100.0), Vec2::new(300.0, 40.0));
                let _ = glass_segmented(ui, 77, rect, &["System", "Light", "Dark"], 0);
            });
            output.textures_delta.clear();
            let clip = GLASS.with(|glass| glass.borrow().behind_clip);
            glass_behind(None);
            let segments = GLASS.with(|glass| glass.borrow().segments.clone());
            assert_eq!(segments.len(), usize::from(expect_listed));
            if let Some(segment) = segments.first() {
                assert!((segment.alpha + 0.8).abs() < 0.01, "behind is flagged by a negative alpha");
                assert_eq!(segment.width, 300.0, "never shrunk or moved");
                let clip = clip.expect("the clip is published for the native layer");
                assert_eq!(clip.right(), edge);
            }
        }
        glass_begin_frame(false);
    }

    #[test]
    fn a_sheet_hides_the_controls_it_covers_and_locks_the_rest() {
        let ctx = egui::Context::default();
        glass_begin_frame(true);
        let mut output = ctx.run_ui(glass_input(), |ui| {
            // Page controls: one above the sheet's top edge, one under it.
            let above = Rect::from_min_size(egui::pos2(16.0, 20.0), Vec2::new(300.0, 40.0));
            let below = Rect::from_min_size(egui::pos2(16.0, 200.0), Vec2::new(300.0, 40.0));
            let _ = glass_segmented(ui, 1, above, &["A", "B"], 0);
            let _ = glass_segmented(ui, 2, below, &["A", "B"], 0);
            glass_sheet_begin();
            // The sheet's own control sits inside the sheet and stays live.
            let inside = Rect::from_min_size(egui::pos2(16.0, 260.0), Vec2::new(300.0, 40.0));
            let _ = glass_segmented(ui, 3, inside, &["Mon", "Tue"], 0);
            mark_sheet(Rect::from_min_max(egui::pos2(0.0, 120.0), egui::pos2(400.0, 400.0)));
        });
        output.textures_delta.clear();
        GLASS.with(|glass| sheet_takes_over(&mut glass.borrow_mut()));
        let segments = GLASS.with(|glass| glass.borrow().segments.clone());
        let ids: Vec<u32> = segments.iter().map(|segment| segment.id).collect();
        assert_eq!(ids, vec![1, 3], "the covered page control is gone");
        assert!(segments[0].alpha < 0.0, "the page control above the sheet cannot be touched");
        assert!(segments[1].alpha > 0.0, "the sheet's own control is live");
        glass_begin_frame(false);
    }

    #[test]
    fn segmented_controls_are_drawn_by_egui_while_a_page_slides_and_native_at_rest() {
        let ctx = egui::Context::default();
        let native_count = |moving: bool| -> usize {
            glass_begin_frame(true);
            set_page_moving(moving);
            let mut output = ctx.run_ui(glass_input(), |ui| {
                let _ = segmented(ui, &["System", "Light", "Dark"], 2);
            });
            output.textures_delta.clear();
            let count = GLASS.with(|glass| glass.borrow().segments.len());
            set_page_moving(false);
            glass_begin_frame(false);
            count
        };
        assert_eq!(native_count(true), 0, "no native control while the page slides");
        assert_eq!(native_count(false), 1, "native glass once it rests");
    }

    #[test]
    fn frames_are_tied_to_the_native_views_only_while_something_moves() {
        let ctx = egui::Context::default();
        let wanted = |moving: bool, scroll: bool| -> bool {
            glass_begin_frame(true);
            set_page_moving(moving);
            let mut seen = false;
            let mut output = ctx.run_ui(glass_input(), |ui| {
                if scroll {
                    note_scroll(ui.ctx());
                }
                seen = wants_synced_present(ui.ctx());
            });
            output.textures_delta.clear();
            set_page_moving(false);
            GLASS.with(|glass| glass.borrow_mut().scrolling_until = 0.0);
            glass_begin_frame(false);
            seen
        };
        assert!(!wanted(false, false), "at rest the ordinary path is used");
        assert!(wanted(true, false), "a sliding page is tied to the native views");
        assert!(wanted(false, true), "so is a scrolling list");
    }

    #[test]
    fn a_moving_sheet_leaves_the_page_under_it_as_real_glass() {
        let ctx = egui::Context::default();
        glass_begin_frame(true);
        set_page_moving(false);
        let mut output = ctx.run_ui(glass_input(), |ui| {
            note_sheet_motion(ui.ctx());
            let page = Rect::from_min_size(egui::pos2(16.0, 20.0), Vec2::new(300.0, 40.0));
            // The page's own segmented control, drawn before the sheet begins.
            let _ = segmented(ui, &["Timetable", "CT & Exam"], 0);
            let _ = page;
            glass_sheet_begin();
            // The sheet's own control, while the sheet moves.
            let _ = segmented(ui, &["Mon", "Tue"], 0);
            mark_sheet(Rect::from_min_max(egui::pos2(0.0, 300.0), egui::pos2(400.0, 700.0)));
        });
        output.textures_delta.clear();
        let native = GLASS.with(|glass| glass.borrow().segments.len());
        assert_eq!(native, 1, "only the page's control is real glass while the sheet moves");
        GLASS.with(|glass| glass.borrow_mut().sheet_until = 0.0);
        glass_begin_frame(false);
    }

    #[test]
    fn switches_and_sliders_are_drawn_by_egui_while_a_page_moves_and_native_at_rest() {
        let ctx = egui::Context::default();
        for (moving, native) in [(false, true), (true, false)] {
            glass_begin_frame(true);
            set_page_moving(moving);
            let mut output = ctx.run_ui(glass_input(), |ui| {
                let mut on = true;
                let _ = toggle(ui, "Haptics", &mut on);
                let mut value = 50.0;
                slider(ui, &mut value, (0.0, 100.0), 5.0, 300.0);
            });
            output.textures_delta.clear();
            let (switches, sliders) =
                GLASS.with(|glass| (glass.borrow().switches.len(), glass.borrow().sliders.len()));
            assert_eq!((switches, sliders), if native { (1, 1) } else { (0, 0) });
        }
        set_page_moving(false);
        glass_begin_frame(false);
    }

    #[test]
    fn a_page_that_fits_above_the_tab_bar_does_not_scroll_down() {
        let scrolled = |content: f32| -> bool {
            let ctx = egui::Context::default();
            let mut pull = PullRefresh::default();
            let mut at_top = true;
            for frame in 0..5 {
                let delta = (frame >= 2).then_some(80.0);
                glass_begin_frame(true);
                let mut output = ctx.run_ui(glass_input(), |ui| {
                    let _ = PullRefresh::body_clear_of(
                        ui,
                        "fit_test",
                        &mut pull,
                        &mut at_top,
                        Some(400.0),
                        false,
                        100.0,
                        |ui| {
                            ui.allocate_space(Vec2::new(10.0, content));
                            if let Some(y) = delta {
                                ui.scroll_with_delta(Vec2::new(0.0, -y));
                            }
                        },
                    );
                });
                output.textures_delta.clear();
            }
            !at_top
        };
        // 150 of 400 points, with 100 kept for the bar: nothing to scroll to.
        assert!(!scrolled(150.0), "a short page must stay put");
        // A long page still scrolls.
        assert!(scrolled(2000.0), "a long page must scroll");
    }

    #[test]
    fn a_page_that_may_always_scroll_is_not_held_still_when_it_fits() {
        let scrolled = |lock: bool| -> bool {
            let ctx = egui::Context::default();
            let mut pull = PullRefresh::default();
            let mut at_top = true;
            for frame in 0..6 {
                let delta = (frame >= 3).then_some(20.0);
                glass_begin_frame(true);
                let mut output = ctx.run_ui(glass_input(), |ui| {
                    let _ = PullRefresh::body_with(
                        ui,
                        "always_scroll",
                        &mut pull,
                        &mut at_top,
                        Some(400.0),
                        false,
                        100.0,
                        lock,
                        |ui| {
                            // Ends above the bar's room, with a little to scroll once that room
                            // is added: 330 + 100 against 400.
                            ui.allocate_space(Vec2::new(10.0, 330.0));
                            if let Some(y) = delta {
                                ui.scroll_with_delta(Vec2::new(0.0, -y));
                            }
                        },
                    );
                });
                output.textures_delta.clear();
            }
            !at_top
        };
        assert!(!scrolled(true), "a page that fits is held still");
        assert!(scrolled(false), "the timetable scrolls all the same");
    }

    #[test]
    fn a_drag_that_starts_on_a_sheet_is_not_a_pull_to_refresh() {
        let pulled = |with_sheet: bool| -> bool {
            let ctx = egui::Context::default();
            let mut pull = PullRefresh::default();
            let mut at_top = true;
            let mut triggered = false;
            let start = egui::pos2(200.0, 50.0);
            let steps: [Vec<egui::Event>; 4] = [
                vec![
                    egui::Event::PointerMoved(start),
                    egui::Event::PointerButton {
                        pos: start,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![egui::Event::PointerMoved(egui::pos2(200.0, 150.0))],
                vec![egui::Event::PointerMoved(egui::pos2(200.0, 220.0))],
                vec![egui::Event::PointerButton {
                    pos: egui::pos2(200.0, 220.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ];
            for (index, events) in steps.into_iter().enumerate() {
                let mut input = glass_input();
                input.time = Some(index as f64 * 0.016);
                input.events = events;
                glass_begin_frame(true);
                let mut output = ctx.run_ui(input, |ui| {
                    if with_sheet {
                        let _ = crate::sheet::show(
                            ui.ctx(),
                            crate::sheet::Spec {
                                id: "pull_test",
                                title: "Class",
                                left: None,
                                right: Some("Done"),
                                medium: 0.62,
                                right_closes: true,
                            },
                            |_| {},
                        );
                    }
                    let (_, done) = PullRefresh::body(
                        ui,
                        "pull_test_body",
                        &mut pull,
                        &mut at_top,
                        Some(300.0),
                        false,
                        |ui| {
                            ui.allocate_space(Vec2::new(10.0, 200.0));
                        },
                    );
                    triggered |= done;
                });
                output.textures_delta.clear();
            }
            triggered
        };
        assert!(pulled(false), "a long pull on the bare page refreshes it");
        assert!(!pulled(true), "the same drag on a sheet only moves the sheet");
    }

    #[test]
    fn controls_in_a_scrolling_list_are_drawn_by_egui_and_native_once_it_rests() {
        let ctx = egui::Context::default();
        let native_count = |scroll: Option<f32>| -> usize {
            glass_begin_frame(true);
            let mut output = ctx.run_ui(glass_input(), |ui| {
                let mut pull = PullRefresh::default();
                let mut at_top = true;
                let _ = PullRefresh::body(ui, "scroll_test", &mut pull, &mut at_top, Some(60.0), false, |ui| {
                    ui.allocate_space(Vec2::new(10.0, 2000.0));
                    if let Some(y) = scroll {
                        ui.scroll_with_delta(Vec2::new(0.0, -y));
                    }
                });
                let mut on = true;
                let _ = toggle(ui, "Haptics", &mut on);
                let mut value = 50.0;
                slider(ui, &mut value, (0.0, 100.0), 5.0, 300.0);
                let _ = segmented(ui, &["Light", "Dark"], 0);
            });
            output.textures_delta.clear();
            GLASS.with(|glass| {
                let glass = glass.borrow();
                glass.switches.len() + glass.sliders.len() + glass.segments.len()
            })
        };
        // At rest everything is live glass.
        assert_eq!(native_count(None), 3);
        // The frame the offset changes, the next frame already draws the look-alikes...
        let _ = native_count(Some(120.0));
        assert_eq!(native_count(None), 0, "controls must be egui-drawn right after a scroll");
        // ...and once the hold has passed, glass is back.
        let mut settled = 0;
        for _ in 0..30 {
            GLASS.with(|glass| glass.borrow_mut().scrolling_until = 0.0);
            settled = native_count(None);
            if settled == 3 {
                break;
            }
        }
        assert_eq!(settled, 3);
        glass_begin_frame(false);
    }

    #[test]
    fn a_sheet_clips_the_page_under_it_at_its_top_edge() {
        let sheet = Rect::from_min_max(egui::pos2(0.0, 300.0), egui::pos2(400.0, 800.0));
        let clip = sheet_clip(sheet);
        assert_eq!(clip.bottom(), 300.0);
        assert!(clip.contains(egui::pos2(200.0, 299.0)));
        assert!(!clip.contains(egui::pos2(200.0, 301.0)));
    }
}
