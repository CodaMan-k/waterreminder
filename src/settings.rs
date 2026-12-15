use crate::tracker::HydrationLog;
use chrono::Weekday;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReminderStyle {
    Popup,
    Notification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SoundType {
    None,
    Drop,
    Chime,
    Gentle,
}

impl SoundType {
    pub fn all() -> &'static [SoundType] {
        &[
            SoundType::None,
            SoundType::Drop,
            SoundType::Chime,
            SoundType::Gentle,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            SoundType::None => "Sessiz",
            SoundType::Drop => "Su Damlası",
            SoundType::Chime => "Çan",
            SoundType::Gentle => "Yumuşak",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TrayDisplayMode {
    CupsAndGoal,
    MlAndGoal,
    Percentage,
    NextReminder,
    Hidden,
}

impl TrayDisplayMode {
    pub fn all() -> &'static [TrayDisplayMode] {
        &[
            TrayDisplayMode::CupsAndGoal,
            TrayDisplayMode::MlAndGoal,
            TrayDisplayMode::Percentage,
            TrayDisplayMode::NextReminder,
            TrayDisplayMode::Hidden,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            TrayDisplayMode::CupsAndGoal => "Bardak / Hedef (ör. 3/8)",
            TrayDisplayMode::MlAndGoal => "Mililitre (ör. 750ml)",
            TrayDisplayMode::Percentage => "Yüzde (ör. %38)",
            TrayDisplayMode::NextReminder => "Kalan süre (ör. 42dk)",
            TrayDisplayMode::Hidden => "Gizli (yalnızca simge)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySchedule {
    pub enabled: bool,
    pub from_minutes: u16,
    pub to_minutes: u16,
}

impl Default for DaySchedule {
    fn default() -> Self {
        Self {
            enabled: true,
            from_minutes: 9 * 60,
            to_minutes: 21 * 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayOfWeek {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl DayOfWeek {
    pub fn all() -> &'static [DayOfWeek] {
        &[
            DayOfWeek::Monday,
            DayOfWeek::Tuesday,
            DayOfWeek::Wednesday,
            DayOfWeek::Thursday,
            DayOfWeek::Friday,
            DayOfWeek::Saturday,
            DayOfWeek::Sunday,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            DayOfWeek::Monday => "Pazartesi",
            DayOfWeek::Tuesday => "Salı",
            DayOfWeek::Wednesday => "Çarşamba",
            DayOfWeek::Thursday => "Perşembe",
            DayOfWeek::Friday => "Cuma",
            DayOfWeek::Saturday => "Cumartesi",
            DayOfWeek::Sunday => "Pazar",
        }
    }

    pub fn from_chrono(weekday: Weekday) -> Self {
        match weekday {
            Weekday::Mon => DayOfWeek::Monday,
            Weekday::Tue => DayOfWeek::Tuesday,
            Weekday::Wed => DayOfWeek::Wednesday,
            Weekday::Thu => DayOfWeek::Thursday,
            Weekday::Fri => DayOfWeek::Friday,
            Weekday::Sat => DayOfWeek::Saturday,
            Weekday::Sun => DayOfWeek::Sunday,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub daily_goal_ml: u32,
    pub cup_size_ml: u32,
    pub reminder_interval_minutes: u32,
    pub snooze_minutes: u32,
    pub reminder_style: ReminderStyle,
    pub working_hours_enabled: bool,
    pub schedule_monday: DaySchedule,
    pub schedule_tuesday: DaySchedule,
    pub schedule_wednesday: DaySchedule,
    pub schedule_thursday: DaySchedule,
    pub schedule_friday: DaySchedule,
    pub schedule_saturday: DaySchedule,
    pub schedule_sunday: DaySchedule,
    pub smart_pause_on_idle: bool,
    pub idle_minutes: u32,
    pub sound_type: SoundType,
    pub sound_volume: f64,
    pub tray_display_mode: TrayDisplayMode,
    pub accent_color: String,
    pub text_color: String,
    pub auto_launch: bool,
    pub reminder_title: String,
    pub reminder_message: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            daily_goal_ml: 2000,
            cup_size_ml: 250,
            reminder_interval_minutes: 45,
            snooze_minutes: 10,
            reminder_style: ReminderStyle::Popup,
            working_hours_enabled: true,
            schedule_monday: DaySchedule::default(),
            schedule_tuesday: DaySchedule::default(),
            schedule_wednesday: DaySchedule::default(),
            schedule_thursday: DaySchedule::default(),
            schedule_friday: DaySchedule::default(),
            schedule_saturday: DaySchedule::default(),
            schedule_sunday: DaySchedule::default(),
            smart_pause_on_idle: true,
            idle_minutes: 10,
            sound_type: SoundType::Drop,
            sound_volume: 0.85,
            tray_display_mode: TrayDisplayMode::CupsAndGoal,
            accent_color: "#0ea5e9".to_string(),
            text_color: "#ffffff".to_string(),
            auto_launch: true,
            reminder_title: "Su içme zamanı!".to_string(),
            reminder_message: "Bir bardak su iç, enerjini tazele.".to_string(),
        }
    }
}

impl Settings {
    pub fn schedule(&self, day: DayOfWeek) -> &DaySchedule {
        match day {
            DayOfWeek::Monday => &self.schedule_monday,
            DayOfWeek::Tuesday => &self.schedule_tuesday,
            DayOfWeek::Wednesday => &self.schedule_wednesday,
            DayOfWeek::Thursday => &self.schedule_thursday,
            DayOfWeek::Friday => &self.schedule_friday,
            DayOfWeek::Saturday => &self.schedule_saturday,
            DayOfWeek::Sunday => &self.schedule_sunday,
        }
    }

    pub fn schedule_mut(&mut self, day: DayOfWeek) -> &mut DaySchedule {
        match day {
            DayOfWeek::Monday => &mut self.schedule_monday,
            DayOfWeek::Tuesday => &mut self.schedule_tuesday,
            DayOfWeek::Wednesday => &mut self.schedule_wednesday,
            DayOfWeek::Thursday => &mut self.schedule_thursday,
            DayOfWeek::Friday => &mut self.schedule_friday,
            DayOfWeek::Saturday => &mut self.schedule_saturday,
            DayOfWeek::Sunday => &mut self.schedule_sunday,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AppStoreData {
    pub settings: Settings,
    pub hydration: HydrationLog,
    pub app_initialized: bool,
    pub pause_until_ms: Option<i64>,
}

pub struct AppStore {
    path: PathBuf,
    pub data: AppStoreData,
}

impl AppStore {
    pub fn app_support_dir() -> PathBuf {
        let base = dirs::data_dir().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("Library")
                .join("Application Support")
        });
        base.join("WaterReminderRust")
    }

    pub fn default_data_path() -> PathBuf {
        Self::app_support_dir().join("data.json")
    }

    pub fn load_default() -> Self {
        Self::load_from(Self::default_data_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let data = match fs::read_to_string(&path) {
            Ok(contents) => serde_json::from_str::<AppStoreData>(&contents).unwrap_or_default(),
            Err(_) => AppStoreData::default(),
        };
        let store = Self { path, data };
        if !store.path.exists() {
            let _ = store.save();
        }
        store
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.data)?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, json)?;
        fs::rename(tmp_path, &self.path)?;
        Ok(())
    }
}

pub fn parse_hex_color(hex: &str) -> Option<(f64, f64, f64)> {
    let trimmed = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if trimmed.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()? as f64 / 255.0;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()? as f64 / 255.0;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()? as f64 / 255.0;
    Some((r, g, b))
}

pub fn format_hm(minutes_from_midnight: u16) -> String {
    let clamped = minutes_from_midnight.min(23 * 60 + 59);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

pub fn parse_hm(input: &str) -> Option<u16> {
    let parts: Vec<&str> = input.trim().split(':').collect();
    if parts.len() != 2 {
        return None;
    }
    let hours: u16 = parts[0].parse().ok()?;
    let minutes: u16 = parts[1].parse().ok()?;
    if hours > 23 || minutes >= 60 {
        return None;
    }
    Some(hours * 60 + minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_values() {
        let s = Settings::default();
        assert!(s.enabled);
        assert_eq!(s.daily_goal_ml, 2000);
        assert_eq!(s.cup_size_ml, 250);
        assert_eq!(s.reminder_interval_minutes, 45);
        assert_eq!(s.snooze_minutes, 10);
        assert_eq!(s.reminder_style, ReminderStyle::Popup);
        assert_eq!(s.sound_type, SoundType::Drop);
        assert_eq!(s.tray_display_mode, TrayDisplayMode::CupsAndGoal);
        assert_eq!(s.accent_color, "#0ea5e9");
        assert_eq!(s.text_color, "#ffffff");
    }

    #[test]
    fn store_round_trip_and_parsers() {
        let dir = std::env::temp_dir().join(format!("waterreminder_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("data.json");

        let mut store = AppStore::load_from(path.clone());
        store.data.app_initialized = true;
        store.data.settings.daily_goal_ml = 2500;
        store.save().unwrap();

        let reloaded = AppStore::load_from(path);
        assert!(reloaded.data.app_initialized);
        assert_eq!(reloaded.data.settings.daily_goal_ml, 2500);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(format_hm(9 * 60), "09:00");
        assert_eq!(parse_hm("21:30"), Some(21 * 60 + 30));
        assert_eq!(parse_hm("25:00"), None);
        assert_eq!(parse_hex_color("#0ea5e9").is_some(), true);
    }
}
