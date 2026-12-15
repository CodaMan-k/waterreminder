use crate::scheduler::WaterEngine;
use crate::system::{dispatch_to_main, MacSystemMonitor};
use crate::tracker::HydrationLog;
use crate::ui::ActionHandler;
use chrono::Local;
use objc2::rc::Retained;
use objc2::{sel, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSFont, NSFontWeightRegular, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSSize, NSString};
use std::ffi::c_void;
use std::rc::Rc;

static TRAY_ICON_2X: &[u8] = include_bytes!("../../assets/tray/tray-iconTemplate@2x.png");

#[derive(Clone, Copy, Debug)]
pub enum TrayAction {
    AddCup,
    AddCustomMl(u32),
    UndoLast,
    ResetToday,
    EnableReminders,
    DisableIndefinitely,
    PauseForMinutes(i64),
    PauseRestOfDay,
    RemindNow,
    OpenSettings,
    Quit,
}

pub struct TrayController {
    mtm: MainThreadMarker,
    status_item: Retained<NSStatusItem>,
    handlers: Vec<Retained<ActionHandler>>,
    last_title: Option<String>,
}

impl TrayController {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);

        if let Some(button) = status_item.button(mtm) {
            let data = NSData::with_bytes(TRAY_ICON_2X);
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                image.setSize(NSSize::new(16.0, 16.0));
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            let font = unsafe {
                NSFont::monospacedDigitSystemFontOfSize_weight(13.0, NSFontWeightRegular)
            };
            button.setFont(Some(&font));
        }

        Self {
            mtm,
            status_item,
            handlers: Vec::new(),
            last_title: None,
        }
    }

    pub fn update<F>(&mut self, engine: &WaterEngine, wake_fn: extern "C" fn(*mut c_void), on_action: F)
    where
        F: Fn(TrayAction) + 'static,
    {
        let now = Local::now();
        let monitor = MacSystemMonitor;

        let new_title = engine.tray_title(now);
        if new_title != self.last_title {
            if let Some(button) = self.status_item.button(self.mtm) {
                let text = new_title.as_deref().unwrap_or("");
                button.setTitle(&NSString::from_str(text));
            }
            self.last_title = new_title;
        }

        let callback = Rc::new(on_action);
        self.handlers.clear();

        let menu = NSMenu::new(self.mtm);
        menu.setAutoenablesItems(false);

        let today_ml = engine.hydration.today_ml();
        let goal_ml = engine.settings.daily_goal_ml;
        let cup_ml = engine.settings.cup_size_ml;
        let cups = engine.hydration.today_cups(cup_ml);
        let goal_cups = HydrationLog::goal_cups(goal_ml, cup_ml);
        let pct = engine.hydration.progress_percent(goal_ml);
        let streak = engine.hydration.streak_days(goal_ml);

        self.add_info_item(
            &menu,
            &format!(
                "Bugün: {} / {} ml (%{} · {}/{} bardak)",
                today_ml, goal_ml, pct, cups, goal_cups
            ),
        );
        if streak > 0 {
            self.add_info_item(&menu, &format!("Seri: {} gün hedef tamamlandı", streak));
        }
        if let Some(next_label) = engine.next_reminder_menu_label(now) {
            self.add_info_item(&menu, &next_label);
        }
        if let Some(paused) = engine.pause_remaining_label(now) {
            self.add_info_item(&menu, &paused);
        }
        if !engine.check_in_working_hours(now) {
            self.add_info_item(&menu, "Çalışma saatleri dışında");
        }
        if engine.is_idle_now(now, &monitor) {
            self.add_info_item(&menu, "Bilgisayar boşta (duraklatıldı)");
        }

        menu.addItem(&NSMenuItem::separatorItem(self.mtm));

        self.add_action_item(&menu, &format!("+1 Bardak ({} ml)", cup_ml), wake_fn, {
            let cb = Rc::clone(&callback);
            move || cb(TrayAction::AddCup)
        });
        self.add_action_item(&menu, "+150 ml (Küçük)", wake_fn, {
            let cb = Rc::clone(&callback);
            move || cb(TrayAction::AddCustomMl(150))
        });
        self.add_action_item(&menu, "+500 ml (Şişe)", wake_fn, {
            let cb = Rc::clone(&callback);
            move || cb(TrayAction::AddCustomMl(500))
        });

        if !engine.hydration.entries.is_empty() {
            self.add_action_item(&menu, "Son ekleneni geri al", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::UndoLast)
            });
        }

        menu.addItem(&NSMenuItem::separatorItem(self.mtm));

        if !engine.settings.enabled {
            self.add_action_item(&menu, "Hatırlatıcıyı Etkinleştir", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::EnableReminders)
            });
        } else {
            let pause_parent = NSMenuItem::new(self.mtm);
            pause_parent.setTitle(&NSString::from_str("Duraklat..."));
            let submenu = NSMenu::new(self.mtm);
            submenu.setAutoenablesItems(false);

            self.add_action_item(&submenu, "Süresiz", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::DisableIndefinitely)
            });
            for (label, mins) in [
                ("30 dakika", 30),
                ("1 saat", 60),
                ("2 saat", 120),
                ("4 saat", 240),
            ] {
                self.add_action_item(&submenu, label, wake_fn, {
                    let cb = Rc::clone(&callback);
                    move || cb(TrayAction::PauseForMinutes(mins))
                });
            }
            self.add_action_item(&submenu, "Günün geri kalanı", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::PauseRestOfDay)
            });

            pause_parent.setSubmenu(Some(&submenu));
            menu.addItem(&pause_parent);
        }

        if !engine.is_showing_reminder() {
            self.add_action_item(&menu, "Şimdi hatırlat", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::RemindNow)
            });
        }

        if today_ml > 0 {
            self.add_action_item(&menu, "Bugünü sıfırla", wake_fn, {
                let cb = Rc::clone(&callback);
                move || cb(TrayAction::ResetToday)
            });
        }

        menu.addItem(&NSMenuItem::separatorItem(self.mtm));

        self.add_action_item(&menu, "Ayarlar...", wake_fn, {
            let cb = Rc::clone(&callback);
            move || cb(TrayAction::OpenSettings)
        });

        let mtm = self.mtm;
        self.add_action_item(&menu, "Hakkında...", wake_fn, move || {
            show_about_dialog(mtm);
        });

        self.add_action_item(&menu, "Çıkış", wake_fn, {
            let cb = Rc::clone(&callback);
            move || cb(TrayAction::Quit)
        });

        self.status_item.setMenu(Some(&menu));
    }

    fn add_info_item(&self, menu: &NSMenu, title: &str) {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm),
                &NSString::from_str(title),
                None,
                &NSString::from_str(""),
            )
        };
        item.setEnabled(false);
        menu.addItem(&item);
    }

    fn add_action_item<F: Fn() + 'static>(
        &mut self,
        menu: &NSMenu,
        title: &str,
        wake_fn: extern "C" fn(*mut c_void),
        f: F,
    ) {
        let handler = ActionHandler::new(self.mtm, move || {
            f();
            dispatch_to_main(wake_fn);
        });
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm),
                &NSString::from_str(title),
                Some(sel!(invoke:)),
                &NSString::from_str(""),
            )
        };
        unsafe {
            item.setTarget(Some(&handler));
        }
        item.setEnabled(true);
        menu.addItem(&item);
        self.handlers.push(handler);
    }
}

pub fn show_about_dialog(mtm: MainThreadMarker) {
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Informational);
    alert.setMessageText(&NSString::from_str("WaterReminder"));
    let detail = format!(
        "Sürüm: {} (Rust / Native macOS)\n\nGünlük su hatırlatıcısı ve hidrasyon takipçisi.",
        env!("CARGO_PKG_VERSION")
    );
    alert.setInformativeText(&NSString::from_str(&detail));
    alert.runModal();
}
