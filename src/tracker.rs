use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterEntry {
    pub timestamp_ms: i64,
    pub amount_ml: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyRecord {
    pub date: String,
    pub total_ml: u32,
    pub goal_ml: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HydrationLog {
    pub today_date: String,
    pub entries: Vec<WaterEntry>,
    pub history: Vec<DailyRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrinkResult {
    pub new_total_ml: u32,
    pub crossed_goal: bool,
}

impl HydrationLog {
    pub fn date_string(now: DateTime<Local>) -> String {
        now.format("%Y-%m-%d").to_string()
    }

    pub fn rollover_if_needed(&mut self, now: DateTime<Local>, goal_ml: u32) -> bool {
        let today = Self::date_string(now);
        if self.today_date.is_empty() {
            self.today_date = today;
            return false;
        }
        if self.today_date == today {
            return false;
        }

        let prev_total = self.today_ml();
        if prev_total > 0 {
            self.history.push(DailyRecord {
                date: self.today_date.clone(),
                total_ml: prev_total,
                goal_ml,
            });
            if self.history.len() > 30 {
                let overflow = self.history.len() - 30;
                self.history.drain(0..overflow);
            }
        }
        self.today_date = today;
        self.entries.clear();
        true
    }

    pub fn add_drink(
        &mut self,
        now: DateTime<Local>,
        amount_ml: u32,
        goal_ml: u32,
    ) -> DrinkResult {
        self.rollover_if_needed(now, goal_ml);
        let prev_total = self.today_ml();
        let amount = amount_ml.max(1);
        self.entries.push(WaterEntry {
            timestamp_ms: now.timestamp_millis(),
            amount_ml: amount,
        });
        let new_total = prev_total.saturating_add(amount);
        let crossed_goal = goal_ml > 0 && prev_total < goal_ml && new_total >= goal_ml;
        DrinkResult {
            new_total_ml: new_total,
            crossed_goal,
        }
    }

    pub fn undo_last(&mut self, now: DateTime<Local>, goal_ml: u32) -> Option<u32> {
        self.rollover_if_needed(now, goal_ml);
        self.entries.pop().map(|e| e.amount_ml)
    }

    pub fn reset_today(&mut self, now: DateTime<Local>) {
        self.today_date = Self::date_string(now);
        self.entries.clear();
    }

    pub fn today_ml(&self) -> u32 {
        self.entries.iter().map(|e| e.amount_ml).sum()
    }

    pub fn today_cups(&self, cup_size_ml: u32) -> u32 {
        let cup = cup_size_ml.max(1);
        (self.today_ml() + cup / 2) / cup
    }

    pub fn goal_cups(goal_ml: u32, cup_size_ml: u32) -> u32 {
        let cup = cup_size_ml.max(1);
        ((goal_ml + cup - 1) / cup).max(1)
    }

    pub fn progress_percent(&self, goal_ml: u32) -> u32 {
        if goal_ml == 0 {
            return 100;
        }
        ((self.today_ml() as f64 / goal_ml as f64) * 100.0).round() as u32
    }

    pub fn streak_days(&self, goal_ml: u32) -> u32 {
        let mut streak = if goal_ml > 0 && self.today_ml() >= goal_ml {
            1
        } else {
            0
        };
        for rec in self.history.iter().rev() {
            if rec.goal_ml > 0 && rec.total_ml >= rec.goal_ml {
                streak += 1;
            } else {
                break;
            }
        }
        streak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn day1() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap()
    }

    #[test]
    fn add_undo_reset_and_goal_crossing() {
        let mut log = HydrationLog::default();
        let t0 = day1();

        let r1 = log.add_drink(t0, 250, 500);
        assert_eq!(r1.new_total_ml, 250);
        assert!(!r1.crossed_goal);

        let r2 = log.add_drink(t0 + Duration::minutes(30), 250, 500);
        assert_eq!(r2.new_total_ml, 500);
        assert!(r2.crossed_goal);
        assert_eq!(log.progress_percent(500), 100);
        assert_eq!(log.today_cups(250), 2);
        assert_eq!(HydrationLog::goal_cups(2000, 250), 8);

        assert_eq!(log.undo_last(t0 + Duration::minutes(35), 500), Some(250));
        assert_eq!(log.today_ml(), 250);

        log.reset_today(t0 + Duration::minutes(40));
        assert_eq!(log.today_ml(), 0);
    }

    #[test]
    fn rollover_archives_previous_day_and_tracks_streak() {
        let mut log = HydrationLog::default();
        let d1 = day1();
        let d2 = d1 + Duration::days(1);
        let d3 = d2 + Duration::days(1);

        log.add_drink(d1, 2000, 2000);
        log.add_drink(d2, 2000, 2000);
        assert_eq!(log.history.len(), 1);
        assert_eq!(log.streak_days(2000), 2);

        log.add_drink(d3, 500, 2000);
        assert_eq!(log.history.len(), 2);
        assert_eq!(log.today_ml(), 500);
        assert_eq!(log.streak_days(2000), 2);
    }
}
