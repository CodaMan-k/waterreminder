use crate::settings::{DayOfWeek, ReminderStyle, Settings, SoundType, TrayDisplayMode};
use crate::tracker::HydrationLog;
use chrono::{DateTime, Datelike, Duration, Local, Timelike};

pub trait SystemMonitor {
    fn idle_seconds(&self) -> f64;
    fn is_screen_locked(&self) -> bool;
}

#[derive(Debug, Clone, PartialEq)]
pub enum SchedulerEvent {
    OpenReminderPopup,
    CloseReminderPopup,
    ShowNotification { title: String, body: String },
    PlaySound { sound: SoundType, volume: f32 },
    TrayNeedsUpdate,
    DataChanged,
}

pub struct WaterEngine {
    pub settings: Settings,
    pub hydration: HydrationLog,
    pub pause_until_ms: Option<i64>,
    next_reminder_at: Option<DateTime<Local>>,
    showing_reminder: bool,
    lock_start: Option<DateTime<Local>>,
    last_tick: Option<DateTime<Local>>,
}

impl WaterEngine {
    pub fn new(
        settings: Settings,
        mut hydration: HydrationLog,
        pause_until_ms: Option<i64>,
        now: DateTime<Local>,
    ) -> Self {
        hydration.rollover_if_needed(now, settings.daily_goal_ml);
        let mut engine = Self {
            settings,
            hydration,
            pause_until_ms,
            next_reminder_at: None,
            showing_reminder: false,
            lock_start: None,
            last_tick: None,
        };
        if engine.settings.enabled {
            engine.schedule_next(now, false);
        }
        engine
    }

    pub fn is_showing_reminder(&self) -> bool {
        self.showing_reminder
    }

    #[cfg(test)]
    pub fn next_reminder_at(&self) -> Option<DateTime<Local>> {
        self.next_reminder_at
    }

    fn interval_secs(&self) -> i64 {
        (self.settings.reminder_interval_minutes.max(1) as i64) * 60
    }

    fn snooze_secs(&self) -> i64 {
        (self.settings.snooze_minutes.max(1) as i64) * 60
    }

    fn idle_threshold_secs(&self) -> i64 {
        (self.settings.idle_minutes.max(1) as i64) * 60
    }

    pub fn check_in_working_hours(&self, now: DateTime<Local>) -> bool {
        check_in_working_hours_at(now, &self.settings)
    }

    pub fn check_idle(&mut self, now: DateTime<Local>, monitor: &dyn SystemMonitor) -> bool {
        if monitor.is_screen_locked() {
            match self.lock_start {
                None => {
                    self.lock_start = Some(now);
                    return false;
                }
                Some(start) => {
                    return (now - start).num_seconds() > self.idle_threshold_secs();
                }
            }
        }
        self.lock_start = None;

        if !self.settings.smart_pause_on_idle {
            return false;
        }
        monitor.idle_seconds() >= self.idle_threshold_secs() as f64
    }

    pub fn is_idle_now(&self, now: DateTime<Local>, monitor: &dyn SystemMonitor) -> bool {
        if monitor.is_screen_locked() {
            return self
                .lock_start
                .map(|s| (now - s).num_seconds() > self.idle_threshold_secs())
                .unwrap_or(false);
        }
        self.settings.smart_pause_on_idle
            && monitor.idle_seconds() >= self.idle_threshold_secs() as f64
    }

    fn schedule_next(&mut self, now: DateTime<Local>, is_snooze: bool) {
        let secs = if is_snooze {
            self.snooze_secs()
        } else {
            self.interval_secs()
        };
        self.next_reminder_at = Some(now + Duration::seconds(secs));
    }

    fn fire_reminder(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        match self.settings.reminder_style {
            ReminderStyle::Notification => {
                let body = format!(
                    "{}\nBugün: {} / {} ml (%{})",
                    self.settings.reminder_message,
                    self.hydration.today_ml(),
                    self.settings.daily_goal_ml,
                    self.hydration.progress_percent(self.settings.daily_goal_ml)
                );
                events.push(SchedulerEvent::ShowNotification {
                    title: self.settings.reminder_title.clone(),
                    body,
                });
                if self.settings.sound_type != SoundType::None {
                    events.push(SchedulerEvent::PlaySound {
                        sound: self.settings.sound_type,
                        volume: self.settings.sound_volume as f32,
                    });
                }
                self.showing_reminder = false;
                self.schedule_next(now, false);
            }
            ReminderStyle::Popup => {
                self.showing_reminder = true;
                events.push(SchedulerEvent::OpenReminderPopup);
                if self.settings.sound_type != SoundType::None {
                    events.push(SchedulerEvent::PlaySound {
                        sound: self.settings.sound_type,
                        volume: self.settings.sound_volume as f32,
                    });
                }
            }
        }
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn log_water(&mut self, now: DateTime<Local>, amount_ml: u32) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        let res = self
            .hydration
            .add_drink(now, amount_ml, self.settings.daily_goal_ml);
        if self.showing_reminder {
            self.showing_reminder = false;
            events.push(SchedulerEvent::CloseReminderPopup);
        }
        if self.settings.enabled {
            self.schedule_next(now, false);
        }
        if res.crossed_goal {
            events.push(SchedulerEvent::ShowNotification {
                title: "Günlük su hedefine ulaştın!".to_string(),
                body: format!(
                    "Harika! Bugün toplam {} ml su içtin.",
                    res.new_total_ml
                ),
            });
        }
        events.push(SchedulerEvent::DataChanged);
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn undo_last_drink(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        if self
            .hydration
            .undo_last(now, self.settings.daily_goal_ml)
            .is_some()
        {
            events.push(SchedulerEvent::DataChanged);
            events.push(SchedulerEvent::TrayNeedsUpdate);
        }
        events
    }

    pub fn reset_today(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        self.hydration.reset_today(now);
        vec![SchedulerEvent::DataChanged, SchedulerEvent::TrayNeedsUpdate]
    }

    pub fn snooze_reminder(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        if self.showing_reminder {
            self.showing_reminder = false;
            events.push(SchedulerEvent::CloseReminderPopup);
        }
        if self.settings.enabled {
            self.schedule_next(now, true);
        }
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn dismiss_reminder(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        if self.showing_reminder {
            self.showing_reminder = false;
            events.push(SchedulerEvent::CloseReminderPopup);
        }
        if self.settings.enabled {
            self.schedule_next(now, false);
        }
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn remind_now(&mut self, now: DateTime<Local>) -> Vec<SchedulerEvent> {
        self.fire_reminder(now)
    }

    pub fn set_enabled(&mut self, now: DateTime<Local>, enabled: bool) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        self.settings.enabled = enabled;
        if enabled {
            self.pause_until_ms = None;
            self.schedule_next(now, false);
        } else {
            if self.showing_reminder {
                self.showing_reminder = false;
                events.push(SchedulerEvent::CloseReminderPopup);
            }
            self.next_reminder_at = None;
        }
        events.push(SchedulerEvent::DataChanged);
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn pause_for(&mut self, now: DateTime<Local>, duration_secs: i64) -> Vec<SchedulerEvent> {
        let mut events = self.set_enabled(now, false);
        self.pause_until_ms = Some(now.timestamp_millis() + duration_secs * 1000);
        events.push(SchedulerEvent::DataChanged);
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn apply_settings(
        &mut self,
        now: DateTime<Local>,
        new_settings: Settings,
    ) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();
        let was_enabled = self.settings.enabled;
        self.settings = new_settings;
        if !was_enabled && self.settings.enabled {
            self.pause_until_ms = None;
        }
        if self.settings.enabled {
            if !self.showing_reminder {
                self.schedule_next(now, false);
            }
        } else {
            if self.showing_reminder {
                self.showing_reminder = false;
                events.push(SchedulerEvent::CloseReminderPopup);
            }
            self.next_reminder_at = None;
        }
        events.push(SchedulerEvent::DataChanged);
        events.push(SchedulerEvent::TrayNeedsUpdate);
        events
    }

    pub fn tick(&mut self, now: DateTime<Local>, monitor: &dyn SystemMonitor) -> Vec<SchedulerEvent> {
        let mut events = Vec::new();

        if self
            .hydration
            .rollover_if_needed(now, self.settings.daily_goal_ml)
        {
            events.push(SchedulerEvent::DataChanged);
            events.push(SchedulerEvent::TrayNeedsUpdate);
        }

        if let Some(end_ms) = self.pause_until_ms {
            if now.timestamp_millis() >= end_ms {
                self.pause_until_ms = None;
                events.extend(self.set_enabled(now, true));
            }
        }

        let seconds_since_last = self
            .last_tick
            .map(|lt| (now - lt).num_milliseconds().abs() as f64 / 1000.0)
            .unwrap_or(0.0);

        if self.settings.smart_pause_on_idle && seconds_since_last > self.idle_threshold_secs() as f64 {
            // System slept or was inactive for longer than idle threshold
            self.lock_start = None;
            if self.settings.enabled && !self.showing_reminder {
                self.schedule_next(now, false);
                events.push(SchedulerEvent::TrayNeedsUpdate);
            }
        }

        let in_hours = self.check_in_working_hours(now);
        let idle = self.check_idle(now, monitor);
        let active = !self.showing_reminder && self.settings.enabled && in_hours && !idle;

        if !active && !self.showing_reminder && self.next_reminder_at.is_some() {
            self.next_reminder_at = None;
            events.push(SchedulerEvent::TrayNeedsUpdate);
            self.last_tick = Some(now);
            return events;
        }

        if active && self.next_reminder_at.is_none() {
            self.schedule_next(now, false);
            events.push(SchedulerEvent::TrayNeedsUpdate);
            self.last_tick = Some(now);
            return events;
        }

        if active {
            if let Some(target) = self.next_reminder_at {
                if now >= target {
                    events.extend(self.fire_reminder(now));
                }
            }
        }

        self.last_tick = Some(now);
        events
    }

    pub fn tray_title(&self, now: DateTime<Local>) -> Option<String> {
        match self.settings.tray_display_mode {
            TrayDisplayMode::Hidden => None,
            TrayDisplayMode::CupsAndGoal => {
                let cups = self.hydration.today_cups(self.settings.cup_size_ml);
                let goal = HydrationLog::goal_cups(
                    self.settings.daily_goal_ml,
                    self.settings.cup_size_ml,
                );
                Some(format!(" {}/{}", cups, goal))
            }
            TrayDisplayMode::MlAndGoal => Some(format!(" {}ml", self.hydration.today_ml())),
            TrayDisplayMode::Percentage => {
                let pct = self.hydration.progress_percent(self.settings.daily_goal_ml);
                Some(format!(" %{}", pct))
            }
            TrayDisplayMode::NextReminder => {
                if !self.settings.enabled || !self.check_in_working_hours(now) || self.showing_reminder
                {
                    return None;
                }
                let target = self.next_reminder_at?;
                let secs = (target - now).num_seconds().max(0);
                Some(format!(" {}", format_compact_duration_tr(secs)))
            }
        }
    }

    pub fn pause_remaining_label(&self, now: DateTime<Local>) -> Option<String> {
        if self.settings.enabled {
            return None;
        }
        let end_ms = self.pause_until_ms?;
        let remaining_mins = ((end_ms - now.timestamp_millis()).max(0)) / 60_000;
        let hours = remaining_mins / 60;
        let mins = remaining_mins % 60;
        let text = if remaining_mins < 1 {
            "<1 dk".to_string()
        } else if hours > 0 {
            format!("{} sa {} dk", hours, mins)
        } else {
            format!("{} dk", remaining_mins)
        };
        Some(format!("Duraklatıldı ({})", text))
    }

    pub fn next_reminder_menu_label(&self, now: DateTime<Local>) -> Option<String> {
        if !self.settings.enabled || !self.check_in_working_hours(now) || self.showing_reminder {
            return None;
        }
        let target = self.next_reminder_at?;
        let mins = (target - now).num_minutes();
        if mins > 1 {
            Some(format!("Sonraki hatırlatma: {} dakika", mins))
        } else if mins == 1 {
            Some("Sonraki hatırlatma: 1 dakika".to_string())
        } else {
            Some("Sonraki hatırlatma: <1 dakika".to_string())
        }
    }

    pub fn status_summary(&self, now: DateTime<Local>, monitor: &dyn SystemMonitor) -> String {
        let mut lines = vec![
            format!("enabled={}", self.settings.enabled),
            format!("today_ml={}", self.hydration.today_ml()),
            format!("daily_goal_ml={}", self.settings.daily_goal_ml),
            format!(
                "progress_percent={}",
                self.hydration.progress_percent(self.settings.daily_goal_ml)
            ),
            format!(
                "streak_days={}",
                self.hydration.streak_days(self.settings.daily_goal_ml)
            ),
            format!("in_working_hours={}", self.check_in_working_hours(now)),
            format!("idle={}", self.is_idle_now(now, monitor)),
        ];
        if let Some(next_lbl) = self.next_reminder_menu_label(now) {
            lines.push(format!("next_reminder={}", next_lbl));
        }
        if let Some(paused) = self.pause_remaining_label(now) {
            lines.push(format!("paused={}", paused));
        }
        lines.join("\n")
    }
}

pub fn check_in_working_hours_at(now: DateTime<Local>, settings: &Settings) -> bool {
    if !settings.working_hours_enabled {
        return true;
    }
    let current_minutes = (now.hour() * 60 + now.minute()) as u16;
    let day = DayOfWeek::from_chrono(now.weekday());
    let sched = settings.schedule(day);
    sched.enabled && current_minutes >= sched.from_minutes && current_minutes <= sched.to_minutes
}

pub fn format_compact_duration_tr(seconds: i64) -> String {
    if seconds < 60 {
        return "<1dk".to_string();
    }
    let total_minutes = seconds / 60;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    if hours > 0 {
        if minutes > 0 {
            format!("{}sa{}dk", hours, minutes)
        } else {
            format!("{}sa", hours)
        }
    } else {
        format!("{}dk", total_minutes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    struct MockMonitor {
        idle: f64,
        locked: bool,
    }

    impl SystemMonitor for MockMonitor {
        fn idle_seconds(&self) -> f64 {
            self.idle
        }
        fn is_screen_locked(&self) -> bool {
            self.locked
        }
    }

    fn daytime() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 15, 14, 0, 0).unwrap()
    }

    #[test]
    fn reminder_fires_after_interval_and_logs_drink() {
        let mut settings = Settings::default();
        settings.reminder_interval_minutes = 30;
        settings.daily_goal_ml = 500;
        settings.working_hours_enabled = false;

        let t0 = daytime();
        let monitor = MockMonitor {
            idle: 0.0,
            locked: false,
        };
        let mut engine = WaterEngine::new(settings, HydrationLog::default(), None, t0);

        let before = engine.tick(t0 + Duration::minutes(25), &monitor);
        assert!(!before
            .iter()
            .any(|e| matches!(e, SchedulerEvent::OpenReminderPopup)));

        let fired = engine.tick(t0 + Duration::minutes(31), &monitor);
        assert!(fired
            .iter()
            .any(|e| matches!(e, SchedulerEvent::OpenReminderPopup)));
        assert!(engine.is_showing_reminder());

        let logged = engine.log_water(t0 + Duration::minutes(32), 250);
        assert!(!engine.is_showing_reminder());
        assert_eq!(engine.hydration.today_ml(), 250);
        assert!(logged
            .iter()
            .any(|e| matches!(e, SchedulerEvent::CloseReminderPopup)));
        assert_eq!(
            engine.next_reminder_at(),
            Some(t0 + Duration::minutes(62))
        );

        let goal = engine.log_water(t0 + Duration::minutes(40), 250);
        assert!(goal.iter().any(|e| matches!(
            e,
            SchedulerEvent::ShowNotification { title, .. } if title.contains("hedefine")
        )));
    }

    #[test]
    fn snooze_and_idle_pause_work() {
        let mut settings = Settings::default();
        settings.working_hours_enabled = false;
        settings.snooze_minutes = 10;
        settings.idle_minutes = 5;

        let t0 = daytime();
        let active = MockMonitor {
            idle: 0.0,
            locked: false,
        };
        let idle = MockMonitor {
            idle: 400.0,
            locked: false,
        };
        let mut engine = WaterEngine::new(settings, HydrationLog::default(), None, t0);

        engine.remind_now(t0);
        assert!(engine.is_showing_reminder());
        engine.snooze_reminder(t0);
        assert!(!engine.is_showing_reminder());
        assert_eq!(engine.next_reminder_at(), Some(t0 + Duration::minutes(10)));

        engine.tick(t0 + Duration::seconds(10), &idle);
        assert!(engine.next_reminder_at().is_none());

        engine.tick(t0 + Duration::seconds(20), &active);
        assert!(engine.next_reminder_at().is_some());
    }

    #[test]
    fn tray_title_modes_format_cleanly() {
        let t0 = daytime();
        let mut settings = Settings::default();
        settings.working_hours_enabled = false;
        let mut engine = WaterEngine::new(settings, HydrationLog::default(), None, t0);
        engine.log_water(t0, 500);

        assert_eq!(engine.tray_title(t0), Some(" 2/8".to_string()));
        engine.settings.tray_display_mode = TrayDisplayMode::MlAndGoal;
        assert_eq!(engine.tray_title(t0), Some(" 500ml".to_string()));
        engine.settings.tray_display_mode = TrayDisplayMode::Percentage;
        assert_eq!(engine.tray_title(t0), Some(" %25".to_string()));
        engine.settings.tray_display_mode = TrayDisplayMode::Hidden;
        assert_eq!(engine.tray_title(t0), None);
    }
}
