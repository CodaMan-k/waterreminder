use crate::scheduler::{SchedulerEvent, WaterEngine};
use crate::settings::{AppStore, SoundType};
use crate::sound::SoundPlayer;
use crate::system::{
    ipc_socket_path, set_auto_launch, show_macos_notification, IpcRequest, MacSystemMonitor,
};
use crate::ui::reminder_window::{ReminderUiOutcome, ReminderWindowManager};
use crate::ui::settings_window::{SettingsUiEvent, SettingsWindowController};
use crate::ui::tray::{TrayAction, TrayController};
use chrono::{Local, Timelike};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use std::cell::RefCell;
use std::ffi::c_void;
use std::fs;
use std::rc::Rc;
use std::sync::mpsc;

pub struct AppController {
    mtm: MainThreadMarker,
    wake_fn: extern "C" fn(*mut c_void),
    store: AppStore,
    engine: WaterEngine,
    monitor: MacSystemMonitor,
    sound: SoundPlayer,
    tray: TrayController,
    reminder_window: ReminderWindowManager,
    settings_window: Option<SettingsWindowController>,
    ipc_rx: Option<mpsc::Receiver<IpcRequest>>,
    pending_tray_actions: Rc<RefCell<Vec<TrayAction>>>,
    last_tick_secs: i64,
    last_tray_refresh_secs: i64,
    pending_first_launch: bool,
}

impl AppController {
    pub fn new(
        mtm: MainThreadMarker,
        store: AppStore,
        ipc_rx: Option<mpsc::Receiver<IpcRequest>>,
        wake_fn: extern "C" fn(*mut c_void),
    ) -> Self {
        let now = Local::now();
        let initial_settings = store.data.settings.clone();
        let hydration = store.data.hydration.clone();
        let pause_until_ms = store.data.pause_until_ms;
        let pending_first_launch = !store.data.app_initialized;

        if pending_first_launch && initial_settings.auto_launch {
            set_auto_launch(true);
        }

        let engine = WaterEngine::new(initial_settings, hydration, pause_until_ms, now);
        let tray = TrayController::new(mtm);
        let reminder_window = ReminderWindowManager::new(mtm, wake_fn);

        let mut controller = Self {
            mtm,
            wake_fn,
            store,
            engine,
            monitor: MacSystemMonitor,
            sound: SoundPlayer::new(),
            tray,
            reminder_window,
            settings_window: None,
            ipc_rx,
            pending_tray_actions: Rc::new(RefCell::new(Vec::new())),
            last_tick_secs: now.timestamp(),
            last_tray_refresh_secs: now.timestamp(),
            pending_first_launch,
        };
        controller.refresh_tray();
        controller
    }

    pub fn desired_timer_interval(&self) -> (f64, f64) {
        if self.reminder_window.is_open() {
            (0.05, 0.0)
        } else {
            (1.0, 0.25)
        }
    }

    fn ensure_settings_window(&mut self) -> &SettingsWindowController {
        let mtm = self.mtm;
        let wake_fn = self.wake_fn;
        let settings = &self.engine.settings;
        self.settings_window
            .get_or_insert_with(|| SettingsWindowController::new(mtm, settings.clone(), wake_fn))
    }

    fn open_settings(&mut self) {
        let current = self.engine.settings.clone();
        self.ensure_settings_window().show(&current);
    }

    fn sync_settings_window_if_open(&self) {
        if let Some(sw) = &self.settings_window {
            sw.sync_saved_settings(&self.engine.settings);
        }
    }

    pub fn run_startup_command(&mut self, args: &[String]) {
        let Some(cmd) = args.first().map(|s| s.as_str()) else {
            return;
        };
        let now = Local::now();
        match cmd {
            "settings" | "open_settings" => {
                self.pending_first_launch = false;
                self.open_settings();
            }
            "drink" => {
                let amount = args
                    .get(1)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(self.engine.settings.cup_size_ml);
                let ev = self.engine.log_water(now, amount);
                self.handle_scheduler_events(now, ev);
            }
            "undo" => {
                let ev = self.engine.undo_last_drink(now);
                self.handle_scheduler_events(now, ev);
            }
            "remind" => {
                let ev = self.engine.remind_now(now);
                self.handle_scheduler_events(now, ev);
            }
            "enable" => {
                let ev = self.engine.set_enabled(now, true);
                self.sync_settings_window_if_open();
                self.handle_scheduler_events(now, ev);
            }
            "disable" => {
                let ev = self.engine.set_enabled(now, false);
                self.sync_settings_window_if_open();
                self.handle_scheduler_events(now, ev);
            }
            _ => {}
        }
    }

    pub fn on_timer_tick(&mut self) {
        let now = Local::now();

        if self.pending_first_launch {
            self.pending_first_launch = false;
            self.open_settings();
            if let Some(sw) = &self.settings_window {
                sw.show_welcome_dialog();
            }
        }

        self.process_tray_actions(now);
        self.process_settings_events(now);
        self.process_ipc_requests(now);

        if self.reminder_window.is_open() {
            if let Some(outcome) = self.reminder_window.tick(now) {
                let ev = match outcome {
                    ReminderUiOutcome::Drank(ml) => self.engine.log_water(now, ml),
                    ReminderUiOutcome::Snoozed => self.engine.snooze_reminder(now),
                    ReminderUiOutcome::Dismissed => self.engine.dismiss_reminder(now),
                };
                self.handle_scheduler_events(now, ev);
            }
        }

        let now_secs = now.timestamp();
        if now_secs != self.last_tick_secs {
            self.last_tick_secs = now_secs;
            let sched_events = self.engine.tick(now, &self.monitor);
            let needs_tray = self.handle_scheduler_events(now, sched_events);
            if !needs_tray && (now_secs - self.last_tray_refresh_secs >= 5) {
                self.last_tray_refresh_secs = now_secs;
                self.refresh_tray();
            }
        }
    }

    fn persist_store(&mut self) {
        self.store.data.settings = self.engine.settings.clone();
        self.store.data.hydration = self.engine.hydration.clone();
        self.store.data.pause_until_ms = self.engine.pause_until_ms;
        let _ = self.store.save();
    }

    fn refresh_tray(&mut self) {
        self.last_tray_refresh_secs = Local::now().timestamp();
        let queue = Rc::clone(&self.pending_tray_actions);
        let wake_fn = self.wake_fn;
        self.tray.update(&self.engine, wake_fn, move |action| {
            queue.borrow_mut().push(action);
        });
    }

    fn process_tray_actions(&mut self, now: chrono::DateTime<Local>) {
        let actions: Vec<TrayAction> = self.pending_tray_actions.borrow_mut().drain(..).collect();
        for action in actions {
            match action {
                TrayAction::AddCup => {
                    let ml = self.engine.settings.cup_size_ml;
                    let ev = self.engine.log_water(now, ml);
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::AddCustomMl(ml) => {
                    let ev = self.engine.log_water(now, ml);
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::UndoLast => {
                    let ev = self.engine.undo_last_drink(now);
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::ResetToday => {
                    let ev = self.engine.reset_today(now);
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::EnableReminders => {
                    let ev = self.engine.set_enabled(now, true);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::DisableIndefinitely => {
                    let ev = self.engine.set_enabled(now, false);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::PauseForMinutes(mins) => {
                    let ev = self.engine.pause_for(now, mins * 60);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::PauseRestOfDay => {
                    let secs_into_day =
                        (now.hour() * 3600 + now.minute() * 60 + now.second()) as i64;
                    let secs_left = (24 * 3600 - 1 - secs_into_day).max(60);
                    let ev = self.engine.pause_for(now, secs_left);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::RemindNow => {
                    let ev = self.engine.remind_now(now);
                    self.handle_scheduler_events(now, ev);
                }
                TrayAction::OpenSettings => {
                    self.open_settings();
                }
                TrayAction::Quit => {
                    self.shutdown();
                }
            }
        }
    }

    fn process_settings_events(&mut self, now: chrono::DateTime<Local>) {
        let events = match &self.settings_window {
            Some(sw) => sw.take_events(),
            None => return,
        };
        for ev in events {
            match ev {
                SettingsUiEvent::SaveSettings(new_settings) => {
                    if self.engine.settings.auto_launch != new_settings.auto_launch {
                        set_auto_launch(new_settings.auto_launch);
                    }
                    let sched_ev = self.engine.apply_settings(now, new_settings);
                    self.handle_scheduler_events(now, sched_ev);
                }
                SettingsUiEvent::PreviewSound { sound, volume } => {
                    self.sound.play(sound, volume);
                }
                SettingsUiEvent::WelcomeDismissed => {
                    self.store.data.app_initialized = true;
                    let _ = self.store.save();
                }
            }
        }
    }

    fn process_ipc_requests(&mut self, now: chrono::DateTime<Local>) {
        let mut requests = Vec::new();
        if let Some(rx) = &self.ipc_rx {
            while let Ok(req) = rx.try_recv() {
                requests.push(req);
            }
        }

        for req in requests {
            let mut parts = req.command.split_whitespace();
            let cmd = parts.next().unwrap_or("");
            match cmd {
                "open_settings" | "settings" => {
                    self.open_settings();
                    let _ = req.reply_tx.send("ok".to_string());
                }
                "drink" => {
                    let amount = parts
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(self.engine.settings.cup_size_ml);
                    let ev = self.engine.log_water(now, amount);
                    self.handle_scheduler_events(now, ev);
                    let _ = req.reply_tx.send(format!(
                        "logged {}ml (today: {}ml)",
                        amount,
                        self.engine.hydration.today_ml()
                    ));
                }
                "undo" => {
                    let ev = self.engine.undo_last_drink(now);
                    self.handle_scheduler_events(now, ev);
                    let _ = req
                        .reply_tx
                        .send(format!("today: {}ml", self.engine.hydration.today_ml()));
                }
                "remind" => {
                    let ev = self.engine.remind_now(now);
                    self.handle_scheduler_events(now, ev);
                    let _ = req.reply_tx.send("reminded".to_string());
                }
                "enable" => {
                    let ev = self.engine.set_enabled(now, true);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                    let _ = req.reply_tx.send("enabled".to_string());
                }
                "disable" => {
                    let ev = self.engine.set_enabled(now, false);
                    self.sync_settings_window_if_open();
                    self.handle_scheduler_events(now, ev);
                    let _ = req.reply_tx.send("disabled".to_string());
                }
                "status" => {
                    let summary = self.engine.status_summary(now, &self.monitor);
                    let _ = req.reply_tx.send(summary);
                }
                "quit" => {
                    let _ = req.reply_tx.send("quitting".to_string());
                    self.shutdown();
                }
                other => {
                    let _ = req.reply_tx.send(format!("unknown command: {}", other));
                }
            }
        }
    }

    fn handle_scheduler_events(
        &mut self,
        now: chrono::DateTime<Local>,
        events: Vec<SchedulerEvent>,
    ) -> bool {
        let mut tray_dirty = false;
        let mut data_dirty = false;

        for event in events {
            match event {
                SchedulerEvent::OpenReminderPopup => {
                    self.reminder_window.open(
                        now,
                        &self.engine.settings,
                        self.engine.hydration.today_ml(),
                    );
                }
                SchedulerEvent::CloseReminderPopup => {
                    self.reminder_window.close_immediately();
                }
                SchedulerEvent::ShowNotification { title, body } => {
                    show_macos_notification(&title, &body);
                }
                SchedulerEvent::PlaySound { sound, volume } => {
                    if sound != SoundType::None {
                        self.sound.play(sound, volume);
                    }
                }
                SchedulerEvent::TrayNeedsUpdate => {
                    tray_dirty = true;
                }
                SchedulerEvent::DataChanged => {
                    data_dirty = true;
                }
            }
        }

        if data_dirty {
            self.persist_store();
        }
        if tray_dirty {
            self.refresh_tray();
        }
        tray_dirty
    }

    fn shutdown(&mut self) {
        self.reminder_window.close_immediately();
        self.persist_store();
        let _ = fs::remove_file(ipc_socket_path());
        let app = NSApplication::sharedApplication(self.mtm);
        app.terminate(None);
    }
}
