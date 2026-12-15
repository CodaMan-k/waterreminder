use crate::settings::{parse_hex_color, Settings};
use crate::system::dispatch_to_main;
use crate::ui::{attach_control_action, ns_color_from_hex, ActionHandler};
use chrono::{DateTime, Local};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSPanel, NSScreen,
    NSScreenSaverWindowLevel, NSTextAlignment, NSTextField, NSView, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

const AUTO_DISMISS_MS: i64 = 45_000;
const FADE_IN_MS: f64 = 200.0;
const FADE_OUT_MS: f64 = 250.0;

#[derive(Clone, Copy, Debug)]
enum PopupAction {
    Drank(u32),
    Snooze,
    Dismiss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderUiOutcome {
    Drank(u32),
    Snoozed,
    Dismissed,
}

enum PopupPhase {
    Closed,
    Showing { started_at: DateTime<Local> },
    Closing { started_at: DateTime<Local>, outcome: ReminderUiOutcome },
}

pub struct ReminderWindowManager {
    mtm: MainThreadMarker,
    wake_fn: extern "C" fn(*mut c_void),
    phase: PopupPhase,
    panels: Vec<Retained<NSPanel>>,
    handlers: Vec<Retained<ActionHandler>>,
    pending_action: Rc<RefCell<Option<PopupAction>>>,
}

impl ReminderWindowManager {
    pub fn new(mtm: MainThreadMarker, wake_fn: extern "C" fn(*mut c_void)) -> Self {
        Self {
            mtm,
            wake_fn,
            phase: PopupPhase::Closed,
            panels: Vec::new(),
            handlers: Vec::new(),
            pending_action: Rc::new(RefCell::new(None)),
        }
    }

    pub fn is_open(&self) -> bool {
        !matches!(self.phase, PopupPhase::Closed)
    }

    pub fn open(&mut self, now: DateTime<Local>, settings: &Settings, today_ml: u32) {
        self.close_immediately();
        *self.pending_action.borrow_mut() = None;

        let card_width = 440.0;
        let card_height = 138.0;

        let screens = NSScreen::screens(self.mtm);
        let count = screens.count();
        let mut screen_rects = Vec::new();
        if count == 0 {
            if let Some(main_screen) = NSScreen::mainScreen(self.mtm) {
                screen_rects.push(main_screen.visibleFrame());
            }
        } else {
            for i in 0..count {
                screen_rects.push(screens.objectAtIndex(i).visibleFrame());
            }
        }

        let bg_color = ns_color_from_hex(&settings.accent_color, 1.0);
        let text_color = ns_color_from_hex(&settings.text_color, 1.0);
        let sub_text_color = ns_color_from_hex(&settings.text_color, 0.85);
        let track_color = ns_color_from_hex(&settings.text_color, 0.25);

        let pct = if settings.daily_goal_ml == 0 {
            100
        } else {
            ((today_ml as f64 / settings.daily_goal_ml as f64) * 100.0).round() as u32
        };
        let fill_ratio = if settings.daily_goal_ml == 0 {
            1.0
        } else {
            (today_ml as f64 / settings.daily_goal_ml as f64).clamp(0.0, 1.0)
        };
        let badge_text = format!("{} / {} ml · %{}", today_ml, settings.daily_goal_ml, pct);
        let drank_label = format!("İçtim (+{} ml)", settings.cup_size_ml);
        let snooze_label = format!("Ertele ({} dk)", settings.snooze_minutes);

        for visible in screen_rects {
            let x = visible.origin.x + visible.size.width - card_width - 20.0;
            let y = visible.origin.y + visible.size.height - card_height - 16.0;
            let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(card_width, card_height));

            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(self.mtm),
                frame,
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setLevel(NSScreenSaverWindowLevel);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            panel.setHidesOnDeactivate(false);
            panel.setHasShadow(true);
            panel.setBecomesKeyOnlyIfNeeded(true);
            unsafe {
                panel.setReleasedWhenClosed(false);
            }
            panel.setAlphaValue(0.0);

            let card = NSView::initWithFrame(
                NSView::alloc(self.mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_width, card_height)),
            );
            card.setWantsLayer(true);
            if let Some(layer) = card.layer() {
                layer.setCornerRadius(14.0);
                layer.setMasksToBounds(true);
                layer.setBackgroundColor(Some(&bg_color.CGColor()));
            }

            // Title & Progress badge (Cocoa y=0 at bottom)
            let title_lbl = NSTextField::labelWithString(
                &NSString::from_str(&settings.reminder_title),
                self.mtm,
            );
            title_lbl.setFrame(NSRect::new(
                NSPoint::new(18.0, card_height - 38.0),
                NSSize::new(220.0, 24.0),
            ));
            let title_font = unsafe { NSFont::systemFontOfSize_weight(16.0, NSFontWeightSemibold) };
            title_lbl.setFont(Some(&title_font));
            title_lbl.setTextColor(Some(&text_color));
            card.addSubview(&title_lbl);

            let badge_lbl = NSTextField::labelWithString(&NSString::from_str(&badge_text), self.mtm);
            badge_lbl.setFrame(NSRect::new(
                NSPoint::new(card_width - 196.0, card_height - 36.0),
                NSSize::new(178.0, 20.0),
            ));
            badge_lbl.setAlignment(NSTextAlignment::Right);
            let badge_font =
                unsafe { NSFont::monospacedDigitSystemFontOfSize_weight(12.0, NSFontWeightMedium) };
            badge_lbl.setFont(Some(&badge_font));
            badge_lbl.setTextColor(Some(&sub_text_color));
            card.addSubview(&badge_lbl);

            let msg_lbl = NSTextField::labelWithString(
                &NSString::from_str(&settings.reminder_message),
                self.mtm,
            );
            msg_lbl.setFrame(NSRect::new(
                NSPoint::new(18.0, card_height - 64.0),
                NSSize::new(card_width - 36.0, 20.0),
            ));
            let msg_font = unsafe { NSFont::systemFontOfSize_weight(13.0, NSFontWeightMedium) };
            msg_lbl.setFont(Some(&msg_font));
            msg_lbl.setTextColor(Some(&sub_text_color));
            card.addSubview(&msg_lbl);

            // Progress bar
            let bar_w = card_width - 36.0;
            let track = NSView::initWithFrame(
                NSView::alloc(self.mtm),
                NSRect::new(NSPoint::new(18.0, 56.0), NSSize::new(bar_w, 6.0)),
            );
            track.setWantsLayer(true);
            if let Some(layer) = track.layer() {
                layer.setCornerRadius(3.0);
                layer.setMasksToBounds(true);
                layer.setBackgroundColor(Some(&track_color.CGColor()));
            }
            let fill = NSView::initWithFrame(
                NSView::alloc(self.mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(bar_w * fill_ratio, 6.0)),
            );
            fill.setWantsLayer(true);
            if let Some(layer) = fill.layer() {
                layer.setCornerRadius(3.0);
                layer.setBackgroundColor(Some(&text_color.CGColor()));
            }
            track.addSubview(&fill);
            card.addSubview(&track);

            // Action buttons
            let cup_ml = settings.cup_size_ml;
            let wake_fn = self.wake_fn;
            let drank_btn = make_card_button(
                self.mtm,
                NSRect::new(NSPoint::new(18.0, 14.0), NSSize::new(142.0, 30.0)),
                &drank_label,
                &settings.text_color,
                true,
                &mut self.handlers,
                {
                    let pending = Rc::clone(&self.pending_action);
                    move || {
                        *pending.borrow_mut() = Some(PopupAction::Drank(cup_ml));
                        dispatch_to_main(wake_fn);
                    }
                },
            );
            card.addSubview(&drank_btn);

            let snooze_btn = make_card_button(
                self.mtm,
                NSRect::new(NSPoint::new(168.0, 14.0), NSSize::new(124.0, 30.0)),
                &snooze_label,
                &settings.text_color,
                false,
                &mut self.handlers,
                {
                    let pending = Rc::clone(&self.pending_action);
                    move || {
                        *pending.borrow_mut() = Some(PopupAction::Snooze);
                        dispatch_to_main(wake_fn);
                    }
                },
            );
            card.addSubview(&snooze_btn);

            let dismiss_btn = make_card_button(
                self.mtm,
                NSRect::new(NSPoint::new(card_width - 94.0, 14.0), NSSize::new(76.0, 30.0)),
                "Kapat",
                &settings.text_color,
                false,
                &mut self.handlers,
                {
                    let pending = Rc::clone(&self.pending_action);
                    move || {
                        *pending.borrow_mut() = Some(PopupAction::Dismiss);
                        dispatch_to_main(wake_fn);
                    }
                },
            );
            card.addSubview(&dismiss_btn);

            panel.setContentView(Some(&card));
            panel.orderFrontRegardless();
            self.panels.push(panel);
        }

        self.phase = PopupPhase::Showing { started_at: now };
    }

    pub fn close_immediately(&mut self) {
        for panel in self.panels.drain(..) {
            panel.orderOut(None);
            panel.close();
        }
        self.handlers.clear();
        *self.pending_action.borrow_mut() = None;
        self.phase = PopupPhase::Closed;
    }

    pub fn tick(&mut self, now: DateTime<Local>) -> Option<ReminderUiOutcome> {
        let action = self.pending_action.borrow_mut().take();
        if let Some(act) = action {
            let outcome = match act {
                PopupAction::Drank(ml) => ReminderUiOutcome::Drank(ml),
                PopupAction::Snooze => ReminderUiOutcome::Snoozed,
                PopupAction::Dismiss => ReminderUiOutcome::Dismissed,
            };
            self.phase = PopupPhase::Closing {
                started_at: now,
                outcome,
            };
        }

        match &self.phase {
            PopupPhase::Closed => None,
            PopupPhase::Showing { started_at } => {
                let elapsed_ms = (now - *started_at).num_milliseconds().max(0);
                let alpha = (elapsed_ms as f64 / FADE_IN_MS).clamp(0.0, 1.0);
                for panel in &self.panels {
                    panel.setAlphaValue(alpha);
                }
                if elapsed_ms >= AUTO_DISMISS_MS {
                    self.phase = PopupPhase::Closing {
                        started_at: now,
                        outcome: ReminderUiOutcome::Dismissed,
                    };
                }
                None
            }
            PopupPhase::Closing {
                started_at,
                outcome,
            } => {
                let elapsed_ms = (now - *started_at).num_milliseconds().max(0) as f64;
                if elapsed_ms >= FADE_OUT_MS {
                    let out = *outcome;
                    self.close_immediately();
                    Some(out)
                } else {
                    let alpha = (1.0 - elapsed_ms / FADE_OUT_MS).clamp(0.0, 1.0);
                    for panel in &self.panels {
                        panel.setAlphaValue(alpha);
                    }
                    None
                }
            }
        }
    }
}

fn make_card_button<F: Fn() + 'static>(
    mtm: MainThreadMarker,
    frame: NSRect,
    title: &str,
    text_hex: &str,
    primary: bool,
    handlers: &mut Vec<Retained<ActionHandler>>,
    callback: F,
) -> Retained<NSButton> {
    let btn = NSButton::initWithFrame(NSButton::alloc(mtm), frame);
    btn.setBordered(false);
    btn.setWantsLayer(true);
    if let Some(layer) = btn.layer() {
        layer.setCornerRadius(7.0);
        layer.setBorderWidth(1.0);
        let (r, g, b) = parse_hex_color(text_hex).unwrap_or((1.0, 1.0, 1.0));
        let border = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, if primary { 0.45 } else { 0.28 });
        let bg = NSColor::colorWithSRGBRed_green_blue_alpha(
            0.0,
            0.0,
            0.0,
            if primary { 0.22 } else { 0.12 },
        );
        layer.setBorderColor(Some(&border.CGColor()));
        layer.setBackgroundColor(Some(&bg.CGColor()));
    }
    let color = ns_color_from_hex(text_hex, 1.0);
    let font = unsafe {
        NSFont::systemFontOfSize_weight(
            12.5,
            if primary {
                NSFontWeightSemibold
            } else {
                NSFontWeightMedium
            },
        )
    };
    let ns_title = NSString::from_str(title);
    unsafe {
        let keys = [NSForegroundColorAttributeName, NSFontAttributeName];
        let attrs = NSDictionary::from_slices(
            &keys,
            &[
                (&*color as &objc2::runtime::AnyObject),
                (&*font as &objc2::runtime::AnyObject),
            ],
        );
        let attr_str = NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &ns_title,
            Some(&attrs),
        );
        btn.setAttributedTitle(&attr_str);
    }
    attach_control_action(mtm, &btn, handlers, callback);
    btn
}
