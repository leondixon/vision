// Wired into runner.rs & routes.rs during integration.
#![allow(dead_code)]

use chrono::{DateTime, Datelike, Timelike, Utc};

#[derive(Debug, Clone)]
struct CronField {
    raw: String,
    values: Vec<bool>,
}

impl CronField {
    fn is_wildcard(&self) -> bool {
        self.raw == "*"
    }

    fn matches(&self, value: u32) -> bool {
        self.values.get(value as usize).copied().unwrap_or(false)
    }
}

#[derive(Debug, Clone)]
struct ParsedCron {
    minute: CronField,
    hour: CronField,
    day_of_month: CronField,
    month: CronField,
    day_of_week: CronField,
}

fn parse_field(
    raw: &str,
    field_name: &str,
    min: u32,
    max: u32,
    normalize_dow: bool,
) -> Result<CronField, String> {
    if raw.is_empty() {
        return Err(format!("Cron {field_name} field cannot be empty"));
    }

    let table_len = if normalize_dow { 7 } else { (max + 1) as usize };
    let mut values = vec![false; table_len];

    for part in raw.split(',') {
        if part.is_empty() {
            return Err(format!(
                "Invalid {field_name} field '{raw}': empty list element"
            ));
        }

        let mut slash_iter = part.split('/');
        let range_part = slash_iter.next().unwrap_or("");
        let step_part = slash_iter.next();
        if slash_iter.next().is_some() {
            return Err(format!(
                "Invalid {field_name} field '{part}': multiple '/' separators"
            ));
        }

        let step: u32 = match step_part {
            None => 1,
            Some(s) => {
                if s.is_empty() {
                    return Err(format!(
                        "Invalid {field_name} field '{part}': missing step value after '/'"
                    ));
                }
                if !s.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(format!(
                        "Invalid {field_name} step '{s}' in '{part}': expected positive integer"
                    ));
                }
                let parsed = s.parse::<u32>().map_err(|_| {
                    format!("Invalid {field_name} step '{s}' in '{part}': expected positive integer")
                })?;
                if parsed == 0 {
                    return Err(format!(
                        "Invalid {field_name} step '0' in '{part}': step must be >= 1"
                    ));
                }
                parsed
            }
        };

        let (start, end) = if range_part == "*" {
            (min, max)
        } else if let Some((a_str, b_str)) = range_part.split_once('-') {
            if b_str.contains('-') {
                return Err(format!(
                    "Invalid {field_name} range '{range_part}': multiple '-' separators"
                ));
            }
            let a = parse_bound(a_str, field_name, min, max)?;
            let b = parse_bound(b_str, field_name, min, max)?;
            if a > b {
                return Err(format!(
                    "Invalid {field_name} range '{range_part}': start {a} is greater than end {b}"
                ));
            }
            (a, b)
        } else {
            if step_part.is_some() {
                return Err(format!(
                    "Invalid {field_name} field '{part}': step requires '*' or a range 'a-b'"
                ));
            }
            let v = parse_bound(range_part, field_name, min, max)?;
            (v, v)
        };

        let mut v = start;
        while v <= end {
            let idx = if normalize_dow {
                (v % 7) as usize
            } else {
                v as usize
            };
            if let Some(slot) = values.get_mut(idx) {
                *slot = true;
            }
            match v.checked_add(step) {
                Some(next) => v = next,
                None => break,
            }
        }
    }

    Ok(CronField {
        raw: raw.to_string(),
        values,
    })
}

fn parse_bound(raw: &str, field_name: &str, min: u32, max: u32) -> Result<u32, String> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "Invalid {field_name} value '{raw}': expected integer between {min} and {max}"
        ));
    }
    let val = raw.parse::<u32>().map_err(|_| {
        format!("Invalid {field_name} value '{raw}': expected integer between {min} and {max}")
    })?;
    if val < min || val > max {
        return Err(format!(
            "Invalid {field_name} value {val}: must be between {min} and {max}"
        ));
    }
    Ok(val)
}

fn parse_cron(expr: &str) -> Result<ParsedCron, String> {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return Err(format!(
            "Invalid cron expression '{expr}': expected 5 fields (minute hour day_of_month month day_of_week), got {}",
            parts.len()
        ));
    }

    let minute = parse_field(parts[0], "minute", 0, 59, false)?;
    let hour = parse_field(parts[1], "hour", 0, 23, false)?;
    let day_of_month = parse_field(parts[2], "day_of_month", 1, 31, false)?;
    let month = parse_field(parts[3], "month", 1, 12, false)?;
    let day_of_week = parse_field(parts[4], "day_of_week", 0, 7, true)?;

    Ok(ParsedCron {
        minute,
        hour,
        day_of_month,
        month,
        day_of_week,
    })
}

impl ParsedCron {
    fn matches(&self, dt: DateTime<Utc>) -> bool {
        if !self.minute.matches(dt.minute()) {
            return false;
        }
        if !self.hour.matches(dt.hour()) {
            return false;
        }
        if !self.month.matches(dt.month()) {
            return false;
        }

        let dom_match = self.day_of_month.matches(dt.day());
        let dow_match = self.day_of_week.matches(dt.weekday().num_days_from_sunday());

        // Standard Vixie cron semantics: when both day_of_month and day_of_week are
        // restricted (neither is `*`), a date matches if either field matches.
        match (
            self.day_of_month.is_wildcard(),
            self.day_of_week.is_wildcard(),
        ) {
            (true, true) => true,
            (true, false) => dow_match,
            (false, true) => dom_match,
            (false, false) => dom_match || dow_match,
        }
    }
}

fn utc_minute_key(dt: DateTime<Utc>) -> (i32, u32, u32, u32, u32) {
    (dt.year(), dt.month(), dt.day(), dt.hour(), dt.minute())
}

/// Validates a standard 5-field cron expression:
/// `minute hour day_of_month month day_of_week`.
///
/// Supports `*`, `*/n`, single numbers, ranges `a-b`, stepped ranges `a-b/n`,
/// and comma lists `a,b,c`.
pub fn validate_cron_expr(expr: &str) -> Result<(), String> {
    parse_cron(expr).map(|_| ())
}

/// Evaluates whether a cron expression matches `now` (at UTC minute granularity)
/// and has not already executed in the same UTC minute.
pub fn is_cron_due(expr: &str, last_run_at: Option<&str>, now: DateTime<Utc>) -> bool {
    let Ok(parsed) = parse_cron(expr) else {
        return false;
    };

    if !parsed.matches(now) {
        return false;
    }

    let Some(last_raw) = last_run_at else {
        return true;
    };

    match DateTime::parse_from_rfc3339(last_raw) {
        Ok(last_dt) => utc_minute_key(last_dt.with_timezone(&Utc)) != utc_minute_key(now),
        Err(_) => true,
    }
}

fn parse_single_u32(s: &str) -> Option<u32> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<u32>().ok()
    } else {
        None
    }
}

fn weekday_plural(dow: u32) -> &'static str {
    match dow % 7 {
        0 => "Sundays",
        1 => "Mondays",
        2 => "Tuesdays",
        3 => "Wednesdays",
        4 => "Thursdays",
        5 => "Fridays",
        _ => "Saturdays",
    }
}

/// Produces a concise, human-friendly description for common 5-field cron
/// patterns, falling back to the raw expression for complex schedules.
pub fn describe_cron(expr: &str) -> String {
    let trimmed = expr.trim();
    if validate_cron_expr(trimmed).is_err() {
        return trimmed.to_string();
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let (min_s, hour_s, dom_s, mon_s, dow_s) =
        (parts[0], parts[1], parts[2], parts[3], parts[4]);

    if dom_s == "*" && mon_s == "*" && dow_s == "*" {
        if min_s == "*" && hour_s == "*" {
            return "Every minute".to_string();
        }
        if let Some(step_s) = min_s.strip_prefix("*/") {
            if hour_s == "*" {
                if let Some(step) = parse_single_u32(step_s) {
                    return if step == 1 {
                        "Every minute".to_string()
                    } else {
                        format!("Every {step}m")
                    };
                }
            }
        }
        if let Some(m) = parse_single_u32(min_s) {
            if hour_s == "*" {
                return if m == 0 {
                    "Every hour".to_string()
                } else {
                    format!("Hourly at :{m:02} UTC")
                };
            }
            if m == 0 {
                if let Some(step_s) = hour_s.strip_prefix("*/") {
                    if let Some(step) = parse_single_u32(step_s) {
                        return if step == 1 {
                            "Every hour".to_string()
                        } else {
                            format!("Every {step}h")
                        };
                    }
                }
            }
            if let Some(h) = parse_single_u32(hour_s) {
                return format!("Daily at {h:02}:{m:02} UTC");
            }
        }
    }

    if let (Some(m), Some(h)) = (parse_single_u32(min_s), parse_single_u32(hour_s)) {
        if dom_s == "*" && mon_s == "*" {
            if dow_s == "1-5" {
                return format!("Weekdays at {h:02}:{m:02} UTC");
            }
            if matches!(dow_s, "0,6" | "6,0" | "6,7" | "7,6") {
                return format!("Weekends at {h:02}:{m:02} UTC");
            }
            if let Some(dow) = parse_single_u32(dow_s) {
                return format!("{} at {h:02}:{m:02} UTC", weekday_plural(dow));
            }
        }
        if mon_s == "*" && dow_s == "*" {
            if let Some(dom) = parse_single_u32(dom_s) {
                return format!("Monthly on day {dom} at {h:02}:{m:02} UTC");
            }
        }
    }

    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32, sec: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, sec).unwrap()
    }

    #[test]
    fn test_validate_cron_expr_accepts_valid_patterns() {
        let valid = [
            "* * * * *",
            "*/15 * * * *",
            "0 9 * * 1-5",
            "0 9 * * *",
            "30 14 1,15 * *",
            "0-30/10 8-18/2 * 1-6 1,3,5",
            "59 23 31 12 7",
            "0 0 1 1 0",
            "  0   9  *  *  1-5  ",
        ];
        for expr in valid {
            assert!(
                validate_cron_expr(expr).is_ok(),
                "expected '{expr}' to be valid, got: {:?}",
                validate_cron_expr(expr)
            );
        }
    }

    #[test]
    fn test_validate_cron_expr_rejects_invalid_patterns() {
        let invalid = [
            "",
            "* * * *",
            "* * * * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * 32 * *",
            "* * * 0 *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "10-5 * * * *",
            "1-5/0 * * * *",
            "5/2 * * * *",
            "1,,2 * * * *",
            ",1 * * * *",
            "1, * * * *",
            "1-2-3 * * * *",
            "*/2/3 * * * *",
            "mon * * * *",
            "-1 * * * *",
            "*/+2 * * * *",
            "*/ * * * *",
        ];
        for expr in invalid {
            let err = validate_cron_expr(expr);
            assert!(err.is_err(), "expected '{expr}' to be rejected");
            assert!(
                !err.unwrap_err().is_empty(),
                "expected non-empty error for '{expr}'"
            );
        }
    }

    #[test]
    fn test_is_cron_due_wildcards_steps_ranges_and_weekday_lists() {
        // 2026-01-05 is Monday (dow = 1), 2026-01-04 is Sunday (dow = 0)
        let mon_0900 = utc(2026, 1, 5, 9, 0, 12);
        let sun_0900 = utc(2026, 1, 4, 9, 0, 0);
        let wed_0930 = utc(2026, 1, 7, 9, 30, 5);
        let fri_1015 = utc(2026, 1, 9, 10, 15, 0);

        // Wildcard
        assert!(is_cron_due("* * * * *", None, mon_0900));

        // Steps
        assert!(is_cron_due("*/15 * * * *", None, mon_0900));
        assert!(is_cron_due("*/15 * * * *", None, fri_1015));
        assert!(!is_cron_due("*/15 * * * *", None, utc(2026, 1, 5, 9, 7, 0)));

        // Weekdays range 1-5
        assert!(is_cron_due("0 9 * * 1-5", None, mon_0900));
        assert!(!is_cron_due("0 9 * * 1-5", None, sun_0900));
        assert!(!is_cron_due("0 9 * * 1-5", None, utc(2026, 1, 5, 9, 1, 0)));

        // Sunday as 0 or 7
        assert!(is_cron_due("0 9 * * 0", None, sun_0900));
        assert!(is_cron_due("0 9 * * 7", None, sun_0900));
        assert!(!is_cron_due("0 9 * * 7", None, mon_0900));

        // Stepped ranges & comma lists
        assert!(is_cron_due("0-30/15 9,10 * * 1,3,5", None, mon_0900));
        assert!(is_cron_due("0-30/15 9,10 * * 1,3,5", None, wed_0930));
        assert!(is_cron_due("0-30/15 9,10 * * 1,3,5", None, fri_1015));
        assert!(!is_cron_due(
            "0-30/15 9,10 * * 1,3,5",
            None,
            utc(2026, 1, 6, 9, 0, 0) // Tuesday
        ));
        assert!(!is_cron_due(
            "0-30/15 9,10 * * 1,3,5",
            None,
            utc(2026, 1, 5, 9, 45, 0) // minute 45 outside 0-30
        ));

        // Both DOM and DOW restricted -> standard cron OR semantics
        assert!(is_cron_due("0 9 15 * 1", None, mon_0900)); // matches Monday
        assert!(is_cron_due("0 9 15 * 1", None, utc(2026, 1, 15, 9, 0, 0))); // matches 15th (Thursday)
        assert!(!is_cron_due("0 9 15 * 1", None, utc(2026, 1, 14, 9, 0, 0))); // neither 15th nor Mon

        // Invalid expression returns false
        assert!(!is_cron_due("not a cron", None, mon_0900));
    }

    #[test]
    fn test_is_cron_due_duplicate_minute_suppression() {
        let now = utc(2026, 1, 5, 9, 0, 45);

        // No prior run -> due
        assert!(is_cron_due("0 9 * * 1-5", None, now));

        // Ran earlier in the exact same UTC minute -> suppressed
        let same_minute = "2026-01-05T09:00:02Z";
        assert!(!is_cron_due("0 9 * * 1-5", Some(same_minute), now));

        // Ran in the same UTC minute expressed with a non-UTC offset -> suppressed
        let same_minute_offset = "2026-01-05T11:00:10+02:00";
        assert!(!is_cron_due("0 9 * * 1-5", Some(same_minute_offset), now));

        // Ran in an earlier minute -> due
        let prev_minute = "2026-01-05T08:59:59Z";
        assert!(is_cron_due("0 9 * * 1-5", Some(prev_minute), now));

        // Unparseable timestamp does not wedge scheduling
        assert!(is_cron_due("0 9 * * 1-5", Some("corrupt-ts"), now));
    }

    #[test]
    fn test_describe_cron_common_patterns_and_fallback() {
        assert_eq!(describe_cron("* * * * *"), "Every minute");
        assert_eq!(describe_cron("*/15 * * * *"), "Every 15m");
        assert_eq!(describe_cron("0 * * * *"), "Every hour");
        assert_eq!(describe_cron("15 * * * *"), "Hourly at :15 UTC");
        assert_eq!(describe_cron("0 */2 * * *"), "Every 2h");
        assert_eq!(describe_cron("0 9 * * *"), "Daily at 09:00 UTC");
        assert_eq!(describe_cron("0 9 * * 1-5"), "Weekdays at 09:00 UTC");
        assert_eq!(describe_cron("30 10 * * 0,6"), "Weekends at 10:30 UTC");
        assert_eq!(describe_cron("0 8 * * 1"), "Mondays at 08:00 UTC");
        assert_eq!(describe_cron("0 8 * * 7"), "Sundays at 08:00 UTC");
        assert_eq!(describe_cron("0 12 1 * *"), "Monthly on day 1 at 12:00 UTC");

        // Complex expression falls back to raw expression
        assert_eq!(
            describe_cron("0,30 9-17 * * 1,3,5"),
            "0,30 9-17 * * 1,3,5"
        );
        // Invalid expression falls back to raw expression
        assert_eq!(describe_cron("bad expr"), "bad expr");
    }
}
