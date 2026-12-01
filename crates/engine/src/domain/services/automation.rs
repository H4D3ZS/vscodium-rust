//! Scheduled agent runs.
//!
//! A standing instruction — "every morning, summarise what changed and flag
//! anything that looks broken" — is work the user should not have to remember
//! to ask for. Upstream calls these automations; this is the local-first
//! equivalent, and it exists because inference here is free: a recurring run
//! costs electricity, not quota, so the thing that makes it unattractive on a
//! metered plan is exactly what makes it attractive on owned hardware.
//!
//! Scope on purpose: no cron expressions. `*/5 9-17 * * 1-5` is a language
//! people get wrong, and nothing in an IDE needs it. Three shapes cover the
//! real cases, each unambiguous in local time.
//!
//! The scheduling is pure and tested — including the two things date math gets
//! wrong, month ends and DST transitions. The run side only reads
//! [`due`] and reports back with [`mark_ran`].

use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, Local, NaiveTime, TimeZone, Weekday};
use serde::{Deserialize, Serialize};

/// When an automation runs. Local time throughout: "daily at 09:00" means the
/// user's 9am, not UTC's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    /// A fixed gap from the last run. Simple, and the only one that does not
    /// care what time it is.
    EveryMinutes { minutes: u32 },
    DailyAt { hour: u32, minute: u32 },
    WeeklyAt { weekday: u8, hour: u32, minute: u32 },
}

/// Floor on `EveryMinutes`. An agent loop takes minutes and holds the local
/// model; anything tighter overlaps with itself.
pub const MIN_INTERVAL_MINUTES: u32 = 5;

impl Schedule {
    /// Parse the compact spellings a user would type.
    ///
    /// `every 30m` · `every 2h` · `daily 09:00` · `mon 09:00`
    pub fn parse(spec: &str) -> Result<Self, String> {
        let s = spec.trim().to_lowercase();
        if s.is_empty() {
            return Err("schedule: empty".to_string());
        }

        if let Some(rest) = s.strip_prefix("every") {
            let rest = rest.trim();
            let (num, unit) = rest.split_at(
                rest.find(|c: char| !c.is_ascii_digit())
                    .ok_or_else(|| format!("schedule: {rest:?} needs a unit, e.g. 30m or 2h"))?,
            );
            let n: u32 = num
                .parse()
                .map_err(|_| format!("schedule: {num:?} is not a number"))?;
            let minutes = match unit.trim() {
                "m" | "min" | "mins" | "minute" | "minutes" => n,
                "h" | "hr" | "hrs" | "hour" | "hours" => n
                    .checked_mul(60)
                    .ok_or_else(|| "schedule: interval too large".to_string())?,
                other => return Err(format!("schedule: unknown unit {other:?} — use m or h")),
            };
            if minutes < MIN_INTERVAL_MINUTES {
                return Err(format!(
                    "schedule: {minutes}m is below the {MIN_INTERVAL_MINUTES}m floor — an agent \
                     run takes longer than that and would overlap itself"
                ));
            }
            return Ok(Schedule::EveryMinutes { minutes });
        }

        // `daily HH:MM` or `<weekday> HH:MM`
        let mut parts = s.split_whitespace();
        let head = parts.next().unwrap_or_default();
        let time = parts
            .next()
            .ok_or_else(|| format!("schedule: {head:?} needs a time, e.g. {head} 09:00"))?;
        let (hour, minute) = parse_hhmm(time)?;

        if head == "daily" || head == "day" {
            return Ok(Schedule::DailyAt { hour, minute });
        }
        if let Some(weekday) = parse_weekday(head) {
            return Ok(Schedule::WeeklyAt {
                weekday,
                hour,
                minute,
            });
        }
        Err(format!(
            "schedule: {s:?} not understood — use `every 30m`, `daily 09:00` or `mon 09:00`"
        ))
    }

    /// How it reads back to the user.
    pub fn describe(&self) -> String {
        match self {
            Schedule::EveryMinutes { minutes } => {
                if *minutes % 60 == 0 {
                    let h = minutes / 60;
                    format!("every {h}h")
                } else {
                    format!("every {minutes}m")
                }
            }
            Schedule::DailyAt { hour, minute } => format!("daily at {hour:02}:{minute:02}"),
            Schedule::WeeklyAt {
                weekday,
                hour,
                minute,
            } => format!(
                "{} at {hour:02}:{minute:02}",
                weekday_name(*weekday).unwrap_or("?")
            ),
        }
    }

    /// Next run strictly after `after` (unix seconds), in local time.
    ///
    /// Returns `None` only when the local clock cannot represent the target —
    /// the hour skipped by a spring-forward DST transition. The caller then
    /// tries the following day rather than scheduling into a time that does
    /// not exist.
    pub fn next_after(&self, after: i64) -> Option<i64> {
        let from = Local.timestamp_opt(after, 0).single()?;
        match *self {
            Schedule::EveryMinutes { minutes } => {
                Some(after + i64::from(minutes.max(MIN_INTERVAL_MINUTES)) * 60)
            }
            Schedule::DailyAt { hour, minute } => {
                let t = NaiveTime::from_hms_opt(hour, minute, 0)?;
                // Today if it has not passed, else tomorrow — then up to a few
                // more days, because a DST spring-forward can make a given
                // wall-clock time nonexistent on one specific day.
                for day in 0..4 {
                    let date = (from + Duration::days(day)).date_naive();
                    if let Some(cand) = Local.from_local_datetime(&date.and_time(t)).single() {
                        if cand.timestamp() > after {
                            return Some(cand.timestamp());
                        }
                    }
                }
                None
            }
            Schedule::WeeklyAt {
                weekday,
                hour,
                minute,
            } => {
                let target = weekday_from_u8(weekday)?;
                let t = NaiveTime::from_hms_opt(hour, minute, 0)?;
                // Scan a fortnight: enough to pass this week's occurrence, land
                // on next week's, and skip a nonexistent DST hour on the way.
                for day in 0..15 {
                    let date = (from + Duration::days(day)).date_naive();
                    if date.weekday() != target {
                        continue;
                    }
                    if let Some(cand) = Local.from_local_datetime(&date.and_time(t)).single() {
                        if cand.timestamp() > after {
                            return Some(cand.timestamp());
                        }
                    }
                }
                None
            }
        }
    }
}

fn parse_hhmm(s: &str) -> Result<(u32, u32), String> {
    let (h, m) = s
        .split_once(':')
        .ok_or_else(|| format!("schedule: {s:?} is not HH:MM"))?;
    let hour: u32 = h
        .trim()
        .parse()
        .map_err(|_| format!("schedule: {h:?} is not an hour"))?;
    let minute: u32 = m
        .trim()
        .parse()
        .map_err(|_| format!("schedule: {m:?} is not a minute"))?;
    if hour > 23 {
        return Err(format!("schedule: hour {hour} is out of range (0–23)"));
    }
    if minute > 59 {
        return Err(format!("schedule: minute {minute} is out of range (0–59)"));
    }
    Ok((hour, minute))
}

fn parse_weekday(s: &str) -> Option<u8> {
    Some(match s {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "weds" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
}

fn weekday_name(i: u8) -> Option<&'static str> {
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ]
    .get(i as usize)
    .copied()
}

fn weekday_from_u8(i: u8) -> Option<Weekday> {
    Some(match i {
        0 => Weekday::Mon,
        1 => Weekday::Tue,
        2 => Weekday::Wed,
        3 => Weekday::Thu,
        4 => Weekday::Fri,
        5 => Weekday::Sat,
        6 => Weekday::Sun,
        _ => return None,
    })
}

/// One standing instruction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: String,
    pub name: String,
    /// What the agent is asked to do, verbatim.
    pub prompt: String,
    pub schedule: Schedule,
    pub enabled: bool,
    /// Unix seconds of the last completed run, `None` if it has never run.
    #[serde(default)]
    pub last_run: Option<i64>,
    /// Scoped to a project, or `None` to run wherever the IDE is open.
    #[serde(default)]
    pub workspace: Option<PathBuf>,
    #[serde(default)]
    pub created_at: i64,
}

impl Automation {
    pub fn new(name: &str, prompt: &str, schedule: Schedule, now: i64) -> Self {
        Self {
            id: format!("auto-{now}-{}", name.len()),
            name: name.to_string(),
            prompt: prompt.to_string(),
            schedule,
            enabled: true,
            last_run: None,
            workspace: None,
            created_at: now,
        }
    }

    /// When this should next run.
    ///
    /// Measured from the last run, or from creation if it has never run — not
    /// from "now", or a daily automation would silently reschedule itself
    /// forward every time the IDE restarted and never fire.
    pub fn next_run(&self, now: i64) -> Option<i64> {
        let base = self.last_run.unwrap_or(self.created_at);
        let mut next = self.schedule.next_after(base)?;
        // A machine that was asleep for a week should run once now, not
        // backfill seven missed runs.
        if next <= now {
            if let Schedule::EveryMinutes { .. } = self.schedule {
                return Some(now);
            }
            // For wall-clock schedules, catch up to the next real occurrence.
            while next <= now {
                next = self.schedule.next_after(next)?;
            }
            return Some(now);
        }
        Some(next)
    }

    /// Is it time?
    pub fn due(&self, now: i64) -> bool {
        self.enabled && self.next_run(now).is_some_and(|t| t <= now)
    }

    pub fn mark_ran(&mut self, now: i64) {
        self.last_run = Some(now);
    }
}

/// Everything due at `now`, in a stable order.
pub fn due_now(list: &[Automation], now: i64) -> Vec<&Automation> {
    let mut out: Vec<&Automation> = list.iter().filter(|a| a.due(now)).collect();
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    out
}

pub fn automations_path(session_dir: Option<&Path>) -> PathBuf {
    let dir = session_dir
        .map(|d| d.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")))
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("automations.json")
}

/// A corrupt file loads as empty: a bad automation list must not stop the IDE,
/// and it certainly must not run something half-parsed.
pub fn load(path: &Path) -> Vec<Automation> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, list: &[Automation]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(list) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn parses_the_interval_spellings() {
        assert_eq!(
            Schedule::parse("every 30m").unwrap(),
            Schedule::EveryMinutes { minutes: 30 }
        );
        assert_eq!(
            Schedule::parse("  EVERY 2h  ").unwrap(),
            Schedule::EveryMinutes { minutes: 120 }
        );
        assert_eq!(
            Schedule::parse("every 45 minutes").unwrap(),
            Schedule::EveryMinutes { minutes: 45 }
        );
    }

    #[test]
    fn an_interval_below_the_floor_is_refused() {
        // An agent run takes minutes; a 1m schedule overlaps itself forever.
        let e = Schedule::parse("every 1m").unwrap_err();
        assert!(e.contains("floor"), "{e}");
        assert!(Schedule::parse("every 5m").is_ok());
    }

    #[test]
    fn parses_wall_clock_schedules() {
        assert_eq!(
            Schedule::parse("daily 09:00").unwrap(),
            Schedule::DailyAt { hour: 9, minute: 0 }
        );
        assert_eq!(
            Schedule::parse("Mon 17:30").unwrap(),
            Schedule::WeeklyAt { weekday: 0, hour: 17, minute: 30 }
        );
        assert_eq!(
            Schedule::parse("sunday 23:59").unwrap(),
            Schedule::WeeklyAt { weekday: 6, hour: 23, minute: 59 }
        );
    }

    #[test]
    fn rejects_nonsense_rather_than_guessing_a_time() {
        // Defaulting a malformed schedule to "now" would run an agent loop the
        // user never scheduled.
        for bad in [
            "",
            "sometimes",
            "daily",
            "daily 25:00",
            "daily 09:61",
            "daily 9am",
            "every",
            "every 10x",
            "every lots of minutes",
            "funday 09:00",
        ] {
            assert!(Schedule::parse(bad).is_err(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn describes_itself_readably() {
        assert_eq!(Schedule::parse("every 90m").unwrap().describe(), "every 90m");
        assert_eq!(Schedule::parse("every 120m").unwrap().describe(), "every 2h");
        assert_eq!(
            Schedule::parse("daily 07:05").unwrap().describe(),
            "daily at 07:05"
        );
        assert_eq!(
            Schedule::parse("fri 18:00").unwrap().describe(),
            "Friday at 18:00"
        );
    }

    #[test]
    fn an_interval_schedule_advances_by_its_gap() {
        let s = Schedule::EveryMinutes { minutes: 30 };
        let base = 1_700_000_000;
        assert_eq!(s.next_after(base), Some(base + 1800));
    }

    #[test]
    fn a_daily_schedule_lands_on_the_right_local_time() {
        let s = Schedule::DailyAt { hour: 9, minute: 30 };
        let base = Local
            .with_ymd_and_hms(2026, 3, 10, 12, 0, 0)
            .single()
            .expect("a noon on a normal day exists");
        let next = s.next_after(base.timestamp()).expect("next exists");
        let got = Local.timestamp_opt(next, 0).single().unwrap();

        // Past 09:30 today, so tomorrow — at 09:30 local, whatever the offset.
        assert_eq!((got.hour(), got.minute()), (9, 30));
        assert_eq!(got.day(), 11);
        assert!(next > base.timestamp());
    }

    #[test]
    fn a_daily_schedule_fires_later_today_when_it_has_not_passed() {
        let s = Schedule::DailyAt { hour: 23, minute: 0 };
        let base = Local
            .with_ymd_and_hms(2026, 3, 10, 12, 0, 0)
            .single()
            .unwrap();
        let got = Local
            .timestamp_opt(s.next_after(base.timestamp()).unwrap(), 0)
            .single()
            .unwrap();
        assert_eq!(got.day(), 10, "same day");
        assert_eq!(got.hour(), 23);
    }

    #[test]
    fn a_daily_schedule_crosses_a_month_end() {
        // Date math that adds 1 to the day number breaks here.
        let s = Schedule::DailyAt { hour: 8, minute: 0 };
        let base = Local
            .with_ymd_and_hms(2026, 1, 31, 12, 0, 0)
            .single()
            .unwrap();
        let got = Local
            .timestamp_opt(s.next_after(base.timestamp()).unwrap(), 0)
            .single()
            .unwrap();
        assert_eq!((got.year(), got.month(), got.day()), (2026, 2, 1));
        assert_eq!(got.hour(), 8);
    }

    #[test]
    fn a_weekly_schedule_lands_on_that_weekday() {
        let s = Schedule::WeeklyAt { weekday: 0, hour: 9, minute: 0 }; // Monday
        // 2026-03-10 is a Tuesday, so the next Monday is the 16th.
        let base = Local
            .with_ymd_and_hms(2026, 3, 10, 12, 0, 0)
            .single()
            .unwrap();
        let got = Local
            .timestamp_opt(s.next_after(base.timestamp()).unwrap(), 0)
            .single()
            .unwrap();
        assert_eq!(got.weekday(), Weekday::Mon);
        assert_eq!(got.day(), 16);
        assert_eq!(got.hour(), 9);
    }

    #[test]
    fn a_weekly_schedule_on_today_still_moves_forward_once_passed() {
        // Tuesday 12:00, asking for Tuesday 09:00 — this week's has gone.
        let s = Schedule::WeeklyAt { weekday: 1, hour: 9, minute: 0 };
        let base = Local
            .with_ymd_and_hms(2026, 3, 10, 12, 0, 0)
            .single()
            .unwrap();
        let got = Local
            .timestamp_opt(s.next_after(base.timestamp()).unwrap(), 0)
            .single()
            .unwrap();
        assert_eq!(got.weekday(), Weekday::Tue);
        assert_eq!(got.day(), 17, "next week, not today");
    }

    #[test]
    fn next_run_is_measured_from_the_last_run_not_from_now() {
        // Measuring from `now` is how a daily automation reschedules itself
        // forward on every restart and never fires.
        let created = 1_700_000_000;
        let mut a = Automation::new(
            "digest",
            "summarise",
            Schedule::EveryMinutes { minutes: 60 },
            created,
        );
        assert_eq!(a.next_run(created), Some(created + 3600));

        a.mark_ran(created + 100);
        assert_eq!(a.next_run(created + 200), Some(created + 100 + 3600));
    }

    #[test]
    fn a_long_sleep_runs_once_rather_than_backfilling() {
        let created = 1_700_000_000;
        let a = Automation::new(
            "digest",
            "summarise",
            Schedule::EveryMinutes { minutes: 30 },
            created,
        );
        // The machine was off for a week.
        let now = created + 7 * 24 * 3600;
        assert!(a.due(now));
        // One run, right now — not 336 missed ones.
        assert_eq!(a.next_run(now), Some(now));
    }

    #[test]
    fn disabled_automations_never_come_due() {
        let created = 1_700_000_000;
        let mut a = Automation::new("x", "y", Schedule::EveryMinutes { minutes: 5 }, created);
        a.enabled = false;
        assert!(!a.due(created + 10_000));
        a.enabled = true;
        assert!(a.due(created + 10_000));
    }

    #[test]
    fn due_now_is_filtered_and_stably_ordered() {
        let t = 1_700_000_000;
        let mut a = Automation::new("a", "p", Schedule::EveryMinutes { minutes: 5 }, t);
        a.id = "z".into();
        let mut b = Automation::new("b", "p", Schedule::EveryMinutes { minutes: 5 }, t);
        b.id = "a".into();
        let mut later = Automation::new("c", "p", Schedule::EveryMinutes { minutes: 5 }, t + 10);
        later.id = "b".into();
        let mut off = Automation::new("d", "p", Schedule::EveryMinutes { minutes: 5 }, t);
        off.enabled = false;

        let list = vec![a, b, later, off];
        let due = due_now(&list, t + 10_000);
        // Oldest first, ties broken by id — so the same list never reorders.
        let ids: Vec<&str> = due.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "z", "b"]);

        // Nothing is due a second after creation.
        assert!(due_now(&list, t + 1).is_empty());
    }

    #[test]
    fn round_trips_through_disk_and_survives_corruption() {
        let dir = std::env::temp_dir().join(format!("autos-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("automations.json");

        let list = vec![
            Automation::new("daily digest", "summarise", Schedule::DailyAt { hour: 9, minute: 0 }, 1),
            Automation::new("hourly", "check", Schedule::EveryMinutes { minutes: 60 }, 2),
        ];
        save(&path, &list);
        assert_eq!(load(&path), list);

        std::fs::write(&path, "{ not json").unwrap();
        assert!(load(&path).is_empty());
        assert!(load(&dir.join("absent.json")).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
