//! 定时规则：给定上一次时间，算下一次运行时间（按任务所在时区的墙上时间）。

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    /// 每天固定时间。
    Daily { time: String },
    /// 周一到周五。
    Weekdays { time: String },
    /// 每周指定几天，1 = 周一 … 7 = 周日。
    Weekly { time: String, days: Vec<u8> },
    /// 每隔 N 分钟。
    Interval { minutes: u32 },
    /// 只跑一次，本地时间 `YYYY-MM-DD HH:MM`。
    Once { at: String },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ScheduleError {
    #[error("时间格式应为 HH:MM，如 09:00")]
    BadTime,
    #[error("请至少选择一天")]
    NoDays,
    #[error("间隔不能少于 {0} 分钟")]
    TooFrequent(u32),
    #[error("日期时间格式应为 YYYY-MM-DD HH:MM")]
    BadDateTime,
    #[error("未知的时区")]
    BadTimeZone,
}

fn parse_time(s: &str) -> Result<Time, ScheduleError> {
    let (h, m) = s.trim().split_once(':').ok_or(ScheduleError::BadTime)?;
    let h: i8 = h.parse().map_err(|_| ScheduleError::BadTime)?;
    let m: i8 = m.parse().map_err(|_| ScheduleError::BadTime)?;
    Time::new(h, m, 0, 0).map_err(|_| ScheduleError::BadTime)
}

fn parse_local(s: &str) -> Result<jiff::civil::DateTime, ScheduleError> {
    let s = s.trim().replace('T', " ");
    let (d, t) = s.split_once(' ').ok_or(ScheduleError::BadDateTime)?;
    let date: Date = d.parse().map_err(|_| ScheduleError::BadDateTime)?;
    let time = parse_time(t).map_err(|_| ScheduleError::BadDateTime)?;
    Ok(date.to_datetime(time))
}

pub fn tz(name: &str) -> Result<TimeZone, ScheduleError> {
    TimeZone::get(name).map_err(|_| ScheduleError::BadTimeZone)
}

impl Schedule {
    /// 校验并规范化（去重排序星期、修整空格）。
    pub fn validate(&self, min_interval: u32) -> Result<Schedule, ScheduleError> {
        Ok(match self {
            Schedule::Daily { time } => {
                let t = parse_time(time)?;
                Schedule::Daily { time: fmt_time(t) }
            }
            Schedule::Weekdays { time } => {
                let t = parse_time(time)?;
                Schedule::Weekdays { time: fmt_time(t) }
            }
            Schedule::Weekly { time, days } => {
                let t = parse_time(time)?;
                let mut d: Vec<u8> = days
                    .iter()
                    .copied()
                    .filter(|d| (1..=7).contains(d))
                    .collect();
                d.sort_unstable();
                d.dedup();
                if d.is_empty() {
                    return Err(ScheduleError::NoDays);
                }
                Schedule::Weekly {
                    time: fmt_time(t),
                    days: d,
                }
            }
            Schedule::Interval { minutes } => {
                if *minutes < min_interval {
                    return Err(ScheduleError::TooFrequent(min_interval));
                }
                Schedule::Interval {
                    minutes: (*minutes).min(60 * 24 * 31),
                }
            }
            Schedule::Once { at } => {
                let dt = parse_local(at)?;
                Schedule::Once {
                    at: format!("{} {}", dt.date(), fmt_time(dt.time())),
                }
            }
        })
    }

    /// 严格晚于 `after` 的下一次运行时间；一次性任务过了时间返回 `None`。
    pub fn next_after(&self, after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        let now: ZonedDateTime = after.to_zoned_datetime(zone.clone());
        let at_days = |time: &str, ok: &dyn Fn(Weekday) -> bool| -> Option<Timestamp> {
            let t = parse_time(time).ok()?;
            let mut date = now.date();
            for _ in 0..15 {
                if ok(date.weekday()) {
                    let z = date.to_datetime(t).to_zoned_datetime(zone.clone()).ok()?;
                    if z.timestamp() > after {
                        return Some(z.timestamp());
                    }
                }
                date = date.tomorrow().ok()?;
            }
            None
        };
        match self {
            Schedule::Daily { time } => at_days(time, &|_| true),
            Schedule::Weekdays { time } => at_days(time, &|w| w.to_monday_one_offset() <= 5),
            Schedule::Weekly { time, days } => {
                at_days(time, &|w| days.contains(&(w.to_monday_one_offset() as u8)))
            }
            Schedule::Interval { minutes } => after.checked_add(i64::from(*minutes).minutes()).ok(),
            Schedule::Once { at } => {
                let ts = parse_local(at)
                    .ok()?
                    .to_zoned_datetime(zone.clone())
                    .ok()?
                    .timestamp();
                (ts > after).then_some(ts)
            }
        }
    }

    /// 给人看的描述，如“每天 09:00”。
    pub fn describe(&self) -> String {
        const W: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
        match self {
            Schedule::Daily { time } => format!("每天 {time}"),
            Schedule::Weekdays { time } => format!("工作日 {time}"),
            Schedule::Weekly { time, days } => {
                let d: Vec<&str> = days
                    .iter()
                    .filter_map(|d| W.get(usize::from(*d).wrapping_sub(1)).copied())
                    .collect();
                format!("每周{} {time}", d.join("、"))
            }
            Schedule::Interval { minutes } if minutes % 60 == 0 => {
                format!("每 {} 小时", minutes / 60)
            }
            Schedule::Interval { minutes } => format!("每 {minutes} 分钟"),
            Schedule::Once { at } => format!("{at} 一次"),
        }
    }
}

fn fmt_time(t: Time) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().expect("ts")
    }

    #[test]
    fn daily_in_taipei() {
        let z = tz("Asia/Taipei").expect("tz");
        let s = Schedule::Daily {
            time: "09:00".into(),
        };
        // 台北 08:30（UTC 00:30）→ 当天 09:00（UTC 01:00）
        assert_eq!(
            s.next_after(ts("2026-12-13T00:30:00Z"), &z),
            Some(ts("2026-12-13T01:00:00Z"))
        );
        // 正好 09:00 → 明天
        assert_eq!(
            s.next_after(ts("2026-12-13T01:00:00Z"), &z),
            Some(ts("2026-12-14T01:00:00Z"))
        );
    }

    #[test]
    fn weekdays_skip_weekend() {
        let z = tz("Asia/Taipei").expect("tz");
        let s = Schedule::Weekdays {
            time: "17:00".into(),
        };
        // 2026-12-11 是周五，17:00 之后 → 下周一 12-14
        assert_eq!(
            s.next_after(ts("2026-12-11T10:00:00Z"), &z),
            Some(ts("2026-12-14T09:00:00Z"))
        );
    }

    #[test]
    fn weekly_days() {
        let z = tz("UTC").expect("tz");
        let s = Schedule::Weekly {
            time: "08:00".into(),
            days: vec![1, 3],
        };
        // 2026-12-13 周日 → 周一 12-14
        assert_eq!(
            s.next_after(ts("2026-12-13T12:00:00Z"), &z),
            Some(ts("2026-12-14T08:00:00Z"))
        );
        assert_eq!(
            s.next_after(ts("2026-12-14T08:00:00Z"), &z),
            Some(ts("2026-12-16T08:00:00Z"))
        );
        assert_eq!(s.describe(), "每周一、三 08:00");
    }

    #[test]
    fn dst_gap_still_runs() {
        // 纽约 2026-03-08 02:30 不存在，jiff 按兼容规则顺延，不会跳过这一天
        let z = tz("America/New_York").expect("tz");
        let s = Schedule::Daily {
            time: "02:30".into(),
        };
        let next = s.next_after(ts("2026-03-08T05:00:00Z"), &z).expect("next");
        assert_eq!(next, ts("2026-03-08T07:30:00Z"));
    }

    #[test]
    fn interval_and_once() {
        let z = tz("UTC").expect("tz");
        let s = Schedule::Interval { minutes: 30 };
        assert_eq!(
            s.next_after(ts("2026-12-13T00:00:00Z"), &z),
            Some(ts("2026-12-13T00:30:00Z"))
        );
        let o = Schedule::Once {
            at: "2026-12-20 10:00".into(),
        };
        assert_eq!(
            o.next_after(ts("2026-12-13T00:00:00Z"), &z),
            Some(ts("2026-12-20T10:00:00Z"))
        );
        assert_eq!(o.next_after(ts("2026-12-21T00:00:00Z"), &z), None);
    }

    #[test]
    fn validation() {
        assert_eq!(
            Schedule::Daily { time: "9:5".into() }.validate(15),
            Ok(Schedule::Daily {
                time: "09:05".into()
            })
        );
        assert_eq!(
            Schedule::Daily {
                time: "25:00".into()
            }
            .validate(15),
            Err(ScheduleError::BadTime)
        );
        assert_eq!(
            Schedule::Weekly {
                time: "08:00".into(),
                days: vec![]
            }
            .validate(15),
            Err(ScheduleError::NoDays)
        );
        assert_eq!(
            Schedule::Weekly {
                time: "08:00".into(),
                days: vec![5, 1, 5, 9]
            }
            .validate(15),
            Ok(Schedule::Weekly {
                time: "08:00".into(),
                days: vec![1, 5]
            })
        );
        assert_eq!(
            Schedule::Interval { minutes: 5 }.validate(15),
            Err(ScheduleError::TooFrequent(15))
        );
        assert!(
            Schedule::Once {
                at: "2026-12-20T10:00".into()
            }
            .validate(15)
            .is_ok()
        );
        assert!(
            Schedule::Once {
                at: "明天".into()
            }
            .validate(15)
            .is_err()
        );
    }
}
