use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::project::LOOM_DIR_NAME;
use crate::storage::{read_text_file, write_atomic};
use crate::time_util::today_utc_date;

const STATS_TOML_NAME: &str = "writing_stats.toml";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyWritingTracker {
    #[serde(default)]
    pub active_date: String,
    #[serde(default)]
    pub baseline_manuscript_words: usize,
    #[serde(default)]
    pub words_written_today: usize,
    #[serde(default)]
    pub history: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DailyGoalSnapshot {
    pub words_today: usize,
    pub daily_goal: usize,
    pub fraction: f64,
}

impl DailyWritingTracker {
    pub fn load_or_init(vault_root: &Path, current_manuscript_words: usize) -> Result<Self> {
        let stats_path = vault_root.join(LOOM_DIR_NAME).join(STATS_TOML_NAME);
        let today = today_utc_date();

        let mut tracker = if stats_path.is_file() {
            let raw = read_text_file(&stats_path)?;
            toml::from_str::<Self>(&raw).unwrap_or_default()
        } else {
            Self::default()
        };

        tracker.rollover_if_needed(&today, current_manuscript_words);
        Ok(tracker)
    }

    pub fn save(&self, vault_root: &Path) -> Result<()> {
        let stats_path = vault_root.join(LOOM_DIR_NAME).join(STATS_TOML_NAME);
        let serialized = toml::to_string_pretty(self)?;
        write_atomic(&stats_path, &serialized)
    }

    pub fn record_manuscript_words(&mut self, current_manuscript_words: usize) {
        let today = today_utc_date();
        self.rollover_if_needed(&today, current_manuscript_words);

        if current_manuscript_words < self.baseline_manuscript_words {
            // Adjust baseline downward if an existing scene was moved to trash so new words still count.
            self.baseline_manuscript_words = current_manuscript_words;
        } else {
            self.words_written_today =
                current_manuscript_words.saturating_sub(self.baseline_manuscript_words);
        }

        self.history
            .insert(self.active_date.clone(), self.words_written_today);
        while self.history.len() > 60 {
            if let Some(oldest_key) = self.history.keys().next().cloned() {
                self.history.remove(&oldest_key);
            }
        }
    }

    pub fn progress(&self, daily_goal: usize) -> DailyGoalSnapshot {
        let goal = daily_goal.max(1);
        let fraction = (self.words_written_today as f64 / goal as f64).clamp(0.0, 1.0);
        DailyGoalSnapshot {
            words_today: self.words_written_today,
            daily_goal: goal,
            fraction,
        }
    }

    fn rollover_if_needed(&mut self, today: &str, current_manuscript_words: usize) {
        if self.active_date != today {
            if !self.active_date.is_empty() {
                self.history
                    .insert(self.active_date.clone(), self.words_written_today);
            }
            self.active_date = today.to_string();
            self.baseline_manuscript_words = current_manuscript_words;
            self.words_written_today = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_daily_words_written_and_persists_to_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tracker = DailyWritingTracker::load_or_init(dir.path(), 500).expect("init");
        assert_eq!(tracker.words_written_today, 0);

        tracker.record_manuscript_words(750);
        assert_eq!(tracker.words_written_today, 250);
        let prog = tracker.progress(1000);
        assert_eq!(prog.words_today, 250);
        assert!((prog.fraction - 0.25).abs() < 1e-6);

        tracker.save(dir.path()).expect("save");
        let reloaded = DailyWritingTracker::load_or_init(dir.path(), 750).expect("reload");
        assert_eq!(reloaded.words_written_today, 250);
    }
}
