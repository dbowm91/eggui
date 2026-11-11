//! Pure recurrence calculation for scheduled tasks.
//!
//! The model is deliberately bounded: `once`, `hourly`, `daily`, `weekdays`,
//! `weekly` and `monthly`. There is no cron or RRULE parser, and every function
//! takes an explicit `after_ms` so no test depends on the wall clock.
//!
//! DST policy (ADR-0015):
//!   * a local time inside a spring-forward gap runs at the first valid instant
//!     after the gap;
//!   * an ambiguous fall-back local time uses the earlier occurrence;
//!   * `hourly` advances by one elapsed hour, so a fall-back day does not run
//!     the same wall-clock hour twice.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use eggui_store::TaskSchedule;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleKind {
    Once,
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
}

impl ScheduleKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "once" => Some(Self::Once),
            "hourly" => Some(Self::Hourly),
            "daily" => Some(Self::Daily),
            "weekdays" => Some(Self::Weekdays),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            _ => None,
        }
    }
}

/// Parse an IANA name. Fixed offsets such as `+05:00` are rejected because a
/// scheduled task needs a real zone with DST rules.
pub fn parse_timezone(value: &str) -> Option<Tz> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 64 {
        return None;
    }
    value.parse::<Tz>().ok()
}

/// Validate a complete schedule. The returned message is owner-facing and is
/// echoed by the API/tool validation path.
pub fn validate(spec: &TaskSchedule) -> Result<(), String> {
    let kind = ScheduleKind::parse(&spec.kind)
        .ok_or_else(|| "Choose a supported repeat option.".to_owned())?;
    if parse_timezone(&spec.timezone).is_none() {
        return Err("Choose a valid IANA timezone.".to_owned());
    }
    match kind {
        ScheduleKind::Once => {
            if spec.once_at_ms.is_none() {
                return Err("A one-time task needs a run time.".to_owned());
            }
        }
        ScheduleKind::Hourly => {
            if !spec
                .minute_of_hour
                .is_some_and(|minute| (0..=59).contains(&minute))
            {
                return Err("Choose a minute between 0 and 59.".to_owned());
            }
        }
        ScheduleKind::Daily | ScheduleKind::Weekdays => {
            if !spec
                .time_of_day_minutes
                .is_some_and(|minutes| (0..=1439).contains(&minutes))
            {
                return Err("Choose a time of day.".to_owned());
            }
        }
        ScheduleKind::Weekly => {
            if !spec
                .time_of_day_minutes
                .is_some_and(|minutes| (0..=1439).contains(&minutes))
            {
                return Err("Choose a time of day.".to_owned());
            }
            if !spec
                .weekday_mask
                .is_some_and(|mask| (1..=127).contains(&mask))
            {
                return Err("Choose at least one weekday.".to_owned());
            }
        }
        ScheduleKind::Monthly => {
            if !spec
                .time_of_day_minutes
                .is_some_and(|minutes| (0..=1439).contains(&minutes))
            {
                return Err("Choose a time of day.".to_owned());
            }
            if !spec.day_of_month.is_some_and(|day| (1..=28).contains(&day)) {
                return Err("Choose a day between 1 and 28.".to_owned());
            }
        }
    }
    if let Some(end) = spec.end_at_ms {
        let anchor = spec.next_run_at_ms.or(spec.once_at_ms);
        if anchor.is_some_and(|anchor| end < anchor) {
            return Err("The end date is before the first run.".to_owned());
        }
    }
    Ok(())
}

/// The first occurrence strictly after `after_ms`, or `None` when the schedule
/// has no future occurrence inside its end date.
pub fn next_run_after(spec: &TaskSchedule, after_ms: i64) -> Option<i64> {
    let tz = parse_timezone(&spec.timezone)?;
    let kind = ScheduleKind::parse(&spec.kind)?;
    if kind == ScheduleKind::Once {
        let at = spec.once_at_ms?;
        return (at > after_ms && within_end(spec, at)).then_some(at);
    }
    let mut cursor = after_ms;
    // A DST resolution can produce an instant at or before the cursor. Three
    // bounded iterations guarantee progress without an unbounded scan.
    for _ in 0..3 {
        let next = match kind {
            ScheduleKind::Once => unreachable!(),
            ScheduleKind::Hourly => next_hourly(tz, spec.minute_of_hour?, cursor),
            ScheduleKind::Daily => next_on_days(tz, spec.time_of_day_minutes?, cursor, None),
            ScheduleKind::Weekdays => {
                next_on_days(tz, spec.time_of_day_minutes?, cursor, Some(0b0011111))
            }
            ScheduleKind::Weekly => next_on_days(
                tz,
                spec.time_of_day_minutes?,
                cursor,
                Some(spec.weekday_mask?),
            ),
            ScheduleKind::Monthly => {
                next_monthly(tz, spec.time_of_day_minutes?, spec.day_of_month?, cursor)
            }
        }?;
        if next > after_ms && within_end(spec, next) {
            return Some(next);
        }
        if !within_end(spec, next) {
            return None;
        }
        cursor = next;
    }
    None
}

fn within_end(spec: &TaskSchedule, instant: i64) -> bool {
    spec.end_at_ms.is_none_or(|end| instant <= end)
}

fn to_local(tz: Tz, instant_ms: i64) -> DateTime<Tz> {
    Utc.timestamp_millis_opt(instant_ms)
        .single()
        .unwrap_or_else(|| Utc.timestamp_millis_opt(0).single().expect("epoch"))
        .with_timezone(&tz)
}

fn resolve_local(tz: Tz, naive: chrono::NaiveDateTime) -> Option<i64> {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(value) => Some(value.timestamp_millis()),
        // The earlier occurrence is the documented fold policy.
        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
        LocalResult::None => {
            // Spring-forward gap: take the first valid instant after the gap.
            // The largest real-world gap is under three hours; 240 one-minute
            // probes stay bounded and deterministic.
            for step in 1..=240 {
                let shifted = naive + Duration::minutes(step);
                match tz.from_local_datetime(&shifted) {
                    LocalResult::Single(value) => return Some(value.timestamp_millis()),
                    LocalResult::Ambiguous(earliest, _) => {
                        return Some(earliest.timestamp_millis());
                    }
                    LocalResult::None => {}
                }
            }
            None
        }
    }
}

fn local_instant(tz: Tz, date: NaiveDate, minutes_of_day: i64) -> Option<i64> {
    if !(0..=1439).contains(&minutes_of_day) {
        return None;
    }
    let naive = date.and_hms_opt(
        (minutes_of_day / 60) as u32,
        (minutes_of_day % 60) as u32,
        0,
    )?;
    resolve_local(tz, naive)
}

fn weekday_allowed(mask: i64, weekday: chrono::Weekday) -> bool {
    mask & (1 << weekday.num_days_from_monday()) != 0
}

fn next_hourly(tz: Tz, minute_of_hour: i64, after_ms: i64) -> Option<i64> {
    let local = to_local(tz, after_ms);
    let naive = local
        .naive_local()
        .with_minute(u32::try_from(minute_of_hour).ok()?)?
        .with_second(0)?
        .with_nanosecond(0)?;
    let mut candidate = resolve_local(tz, naive)?;
    // One elapsed hour per step. A bounded walk keeps a fold from repeating a
    // wall-clock hour and a gap from stalling.
    for _ in 0..4 {
        if candidate > after_ms {
            return Some(candidate);
        }
        candidate = candidate.checked_add(3_600_000)?;
    }
    None
}

fn next_on_days(
    tz: Tz,
    minutes_of_day: i64,
    after_ms: i64,
    weekday_mask: Option<i64>,
) -> Option<i64> {
    let after = to_local(tz, after_ms);
    let start = after.date_naive();
    for offset in 0..=8 {
        let date = start.checked_add_signed(Duration::days(offset))?;
        if let Some(mask) = weekday_mask
            && !weekday_allowed(mask, date.weekday())
        {
            continue;
        }
        if let Some(instant) = local_instant(tz, date, minutes_of_day)
            && instant > after_ms
        {
            return Some(instant);
        }
    }
    None
}

fn next_monthly(tz: Tz, minutes_of_day: i64, day_of_month: i64, after_ms: i64) -> Option<i64> {
    if !(1..=28).contains(&day_of_month) {
        return None;
    }
    let after = to_local(tz, after_ms);
    let mut year = after.year();
    let mut month = after.month();
    for _ in 0..=4 {
        let date = NaiveDate::from_ymd_opt(year, month, u32::try_from(day_of_month).ok()?)?;
        if let Some(instant) = local_instant(tz, date, minutes_of_day)
            && instant > after_ms
        {
            return Some(instant);
        }
        month += 1;
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
    None
}

/// Human summary used by the UI and the task-run trigger. Kept next to the
/// calculator so the display and the computation cannot drift.
pub fn describe(spec: &TaskSchedule, include_end: bool) -> String {
    let time = spec
        .time_of_day_minutes
        .map(format_time_of_day)
        .unwrap_or_default();
    let mut text = match ScheduleKind::parse(&spec.kind) {
        Some(ScheduleKind::Once) => {
            let at = spec
                .once_at_ms
                .and_then(|instant| parse_timezone(&spec.timezone).map(|tz| (instant, tz)))
                .map(|(instant, tz)| to_local(tz, instant).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "once".into());
            format!("Once on {at}")
        }
        Some(ScheduleKind::Hourly) => format!(
            "Every hour at :{:02}",
            spec.minute_of_hour.unwrap_or(0).clamp(0, 59)
        ),
        Some(ScheduleKind::Daily) => format!("Every day at {time}"),
        Some(ScheduleKind::Weekdays) => format!("Weekdays at {time}"),
        Some(ScheduleKind::Weekly) => {
            let mask = spec.weekday_mask.unwrap_or(0);
            let days = weekday_names(mask).join(", ");
            if days.is_empty() {
                format!("Weekly at {time}")
            } else {
                format!("Every {days} at {time}")
            }
        }
        Some(ScheduleKind::Monthly) => format!(
            "Monthly on day {} at {time}",
            spec.day_of_month.unwrap_or(1)
        ),
        None => "Custom schedule".into(),
    };
    if include_end
        && let Some(end) = spec.end_at_ms
        && let Some(tz) = parse_timezone(&spec.timezone)
    {
        text.push_str(&format!(" · ends {}", to_local(tz, end).format("%Y-%m-%d")));
    }
    text
}

pub fn weekday_names(mask: i64) -> Vec<&'static str> {
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| mask & (1 << index) != 0)
        .map(|(_, name)| name)
        .collect()
}

fn format_time_of_day(minutes: i64) -> String {
    format!(
        "{:02}:{:02}",
        (minutes / 60).clamp(0, 23),
        (minutes % 60).clamp(0, 59)
    )
}

/// Parse `HH:MM` into minutes since local midnight.
pub fn parse_time_of_day(value: &str) -> Option<i64> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour: i64 = hour.parse().ok()?;
    let minute: i64 = minute.parse().ok()?;
    ((0..=23).contains(&hour) && (0..=59).contains(&minute)).then_some(hour * 60 + minute)
}

/// Parse a `YYYY-MM-DD` date boundary in the task timezone. `end_of_day` maps
/// an end date to 23:59:59.999 local, so "ends on the 15th" includes that day.
pub fn parse_date_bound_ms(timezone: &str, value: &str, end_of_day: bool) -> Option<i64> {
    let tz = parse_timezone(timezone)?;
    let date = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()?;
    let naive = if end_of_day {
        date.and_hms_milli_opt(23, 59, 59, 999)?
    } else {
        date.and_hms_opt(0, 0, 0)?
    };
    resolve_local(tz, naive)
}

/// Combine a weekday mask from 0 = Monday values.
pub fn weekday_mask_from(values: &[u32]) -> Option<i64> {
    let mut mask = 0i64;
    for value in values {
        if *value > 6 {
            return None;
        }
        mask |= 1 << value;
    }
    (mask != 0).then_some(mask)
}

/// Owner/API/tool-level schedule input before it is validated into a
/// `TaskSchedule`. Every field is optional so a PATCH can replace only the
/// recurrence group it names.
#[derive(Debug, Clone, Default)]
pub struct ScheduleRequest {
    pub schedule_kind: Option<String>,
    pub timezone: Option<String>,
    /// `HH:MM`; for `hourly` the minute part (or a bare `MM`) is used.
    pub time: Option<String>,
    /// 0 = Monday .. 6 = Sunday.
    pub weekdays: Option<Vec<u32>>,
    pub day_of_month: Option<i64>,
    /// One-time convenience: 1 to 10080 minutes from now.
    pub in_minutes: Option<i64>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    /// Absolute one-time instant, used by tests and the API.
    pub once_at_ms: Option<i64>,
}

/// Validate request fields and compute both the recurrence and its first
/// future run. Returns owner-facing warnings; `timezone_defaulted` is the only
/// one produced here.
pub fn build(
    request: &ScheduleRequest,
    now_ms: i64,
    default_timezone: Option<&str>,
) -> Result<(TaskSchedule, Vec<String>), String> {
    let mut warnings = Vec::new();
    let timezone = match request.timezone.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => {
            let fallback = default_timezone
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("UTC")
                .to_owned();
            warnings.push("timezone_defaulted".to_owned());
            fallback
        }
    };
    if parse_timezone(&timezone).is_none() {
        return Err("Choose a valid IANA timezone.".to_owned());
    }
    let kind = match request.schedule_kind.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ if request.in_minutes.is_some() || request.once_at_ms.is_some() => "once".to_owned(),
        _ => return Err("Choose a repeat option.".to_owned()),
    };
    if ScheduleKind::parse(&kind).is_none() {
        return Err("Choose a supported repeat option.".to_owned());
    }
    let mut spec = TaskSchedule {
        kind: kind.clone(),
        timezone: timezone.clone(),
        ..Default::default()
    };
    match kind.as_str() {
        "once" => {
            let instant = match (request.in_minutes, request.once_at_ms) {
                (Some(minutes), _) => {
                    if !(1..=10_080).contains(&minutes) {
                        return Err("Choose between 1 and 10080 minutes from now.".to_owned());
                    }
                    now_ms.checked_add(minutes.saturating_mul(60_000))
                }
                (None, Some(instant)) => Some(instant),
                (None, None) => None,
            };
            let Some(instant) = instant else {
                return Err("A one-time task needs a run time.".to_owned());
            };
            if instant <= now_ms {
                return Err("Choose a future run time.".to_owned());
            }
            spec.once_at_ms = Some(instant);
        }
        "hourly" => {
            let minute = match request.time.as_deref().map(str::trim) {
                Some(value) if value.contains(':') => {
                    parse_time_of_day(value).map(|minutes| minutes % 60)
                }
                Some(value) if !value.is_empty() => value.parse::<i64>().ok(),
                _ => None,
            };
            let Some(minute) = minute.filter(|minute| (0..=59).contains(minute)) else {
                return Err("Choose a minute between 0 and 59.".to_owned());
            };
            spec.minute_of_hour = Some(minute);
        }
        "daily" | "weekdays" | "weekly" | "monthly" => {
            let Some(minutes) = request
                .time
                .as_deref()
                .and_then(parse_time_of_day)
                .filter(|minutes| (0..=1439).contains(minutes))
            else {
                return Err("Choose a time of day such as 09:00.".to_owned());
            };
            spec.time_of_day_minutes = Some(minutes);
            if kind == "weekly" {
                let Some(mask) = request.weekdays.as_deref().and_then(weekday_mask_from) else {
                    return Err("Choose at least one weekday.".to_owned());
                };
                spec.weekday_mask = Some(mask);
            }
            if kind == "monthly" {
                let Some(day) = request.day_of_month.filter(|day| (1..=28).contains(day)) else {
                    return Err("Choose a day between 1 and 28.".to_owned());
                };
                spec.day_of_month = Some(day);
            }
        }
        _ => return Err("Choose a supported repeat option.".to_owned()),
    }
    let start_at_ms = match request.start_date.as_deref() {
        Some(value) if !value.trim().is_empty() => Some(
            parse_date_bound_ms(&timezone, value, false)
                .ok_or_else(|| "Start date must be a valid YYYY-MM-DD date.".to_owned())?,
        ),
        _ => None,
    };
    let end_at_ms = match request.end_date.as_deref() {
        Some(value) if !value.trim().is_empty() => Some(
            parse_date_bound_ms(&timezone, value, true)
                .ok_or_else(|| "End date must be a valid YYYY-MM-DD date.".to_owned())?,
        ),
        _ => None,
    };
    spec.end_at_ms = end_at_ms;
    if let Some(end) = end_at_ms
        && end <= now_ms
    {
        return Err("The end date is in the past.".to_owned());
    }
    let after_ms = match start_at_ms {
        Some(start) if start > now_ms => start.saturating_sub(1),
        _ => now_ms,
    };
    let Some(next) = next_run_after(&spec, after_ms) else {
        return Err("That schedule has no future run.".to_owned());
    };
    spec.next_run_at_ms = Some(next);
    Ok((spec, warnings))
}

/// Local rendering of an instant in a task timezone, used for the run trigger
/// and the UI summary. Returns `None` for an unknown zone.
pub fn format_local(instant_ms: i64, timezone: &str, format: &str) -> Option<String> {
    let tz = parse_timezone(timezone)?;
    Some(to_local(tz, instant_ms).format(format).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> Tz {
        "America/New_York".parse().unwrap()
    }

    fn at_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        zone()
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .expect("unambiguous fixture instant")
            .timestamp_millis()
    }

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    fn render(instant: i64) -> String {
        to_local(zone(), instant)
            .format("%Y-%m-%d %H:%M %Z")
            .to_string()
    }

    fn base(kind: &str) -> TaskSchedule {
        TaskSchedule {
            kind: kind.into(),
            timezone: "America/New_York".into(),
            ..Default::default()
        }
    }

    fn daily(minutes: i64) -> TaskSchedule {
        TaskSchedule {
            time_of_day_minutes: Some(minutes),
            ..base("daily")
        }
    }

    #[test]
    fn daily_advances_to_the_next_local_time() {
        // Monday 2026-11-09 10:00 local → Tuesday 09:00.
        let next = next_run_after(&daily(9 * 60), at_ms(2026, 11, 9, 10, 0)).unwrap();
        assert_eq!(render(next), "2026-11-10 09:00 EST");
    }

    #[test]
    fn weekdays_skip_the_weekend() {
        let spec = TaskSchedule {
            time_of_day_minutes: Some(18 * 60),
            ..base("weekdays")
        };
        // Friday 2026-11-06 19:00 → Monday 2026-11-09 18:00.
        let next = next_run_after(&spec, at_ms(2026, 11, 6, 19, 0)).unwrap();
        assert_eq!(render(next), "2026-11-09 18:00 EST");
    }

    #[test]
    fn weekly_uses_the_weekday_mask() {
        let spec = TaskSchedule {
            time_of_day_minutes: Some(9 * 60),
            weekday_mask: Some(0b0000101),
            ..base("weekly")
        };
        // Monday 10:00 → Wednesday 09:00 (mask is Mon + Wed).
        let next = next_run_after(&spec, at_ms(2026, 11, 9, 10, 0)).unwrap();
        assert_eq!(render(next), "2026-11-11 09:00 EST");
    }

    #[test]
    fn monthly_moves_to_the_next_month() {
        let spec = TaskSchedule {
            time_of_day_minutes: Some(9 * 60),
            day_of_month: Some(15),
            ..base("monthly")
        };
        let next = next_run_after(&spec, at_ms(2026, 11, 16, 12, 0)).unwrap();
        assert_eq!(render(next), "2026-12-15 09:00 EST");
    }

    #[test]
    fn hourly_advances_one_elapsed_hour() {
        let spec = TaskSchedule {
            minute_of_hour: Some(0),
            ..base("hourly")
        };
        let next = next_run_after(&spec, at_ms(2026, 11, 9, 10, 0)).unwrap();
        assert_eq!(render(next), "2026-11-09 11:00 EST");
    }

    #[test]
    fn hourly_does_not_repeat_the_fall_back_hour() {
        let spec = TaskSchedule {
            minute_of_hour: Some(30),
            ..base("hourly")
        };
        // 01:30 EDT is the first occurrence before the fold; one elapsed hour
        // later is 01:30 EST, not a second 01:30 EDT.
        let first = utc_ms(2026, 11, 1, 5, 30);
        let next = next_run_after(&spec, first - 60_000).unwrap();
        assert_eq!(render(next), "2026-11-01 01:30 EDT");
        let following = next_run_after(&spec, next).unwrap();
        assert_eq!(render(following), "2026-11-01 01:30 EST");
        assert_eq!(following - next, 3_600_000);
    }

    #[test]
    fn spring_forward_gap_resolves_to_the_first_valid_instant() {
        let next = next_run_after(&daily(2 * 60 + 30), at_ms(2026, 3, 7, 12, 0)).unwrap();
        // 02:30 does not exist on 2026-03-08; the run happens at 03:00 EDT.
        assert_eq!(next, utc_ms(2026, 3, 8, 7, 0));
        assert_eq!(render(next), "2026-03-08 03:00 EDT");
    }

    #[test]
    fn fall_back_uses_the_earlier_occurrence() {
        let next = next_run_after(&daily(60 + 30), at_ms(2026, 10, 31, 12, 0)).unwrap();
        // 01:30 occurs twice on 2026-11-01; the earlier one is EDT (05:30 UTC).
        assert_eq!(next, utc_ms(2026, 11, 1, 5, 30));
        assert_eq!(render(next), "2026-11-01 01:30 EDT");
    }

    #[test]
    fn once_requires_a_future_instant() {
        let mut spec = base("once");
        spec.once_at_ms = Some(at_ms(2026, 11, 10, 9, 0));
        assert_eq!(
            next_run_after(&spec, at_ms(2026, 11, 9, 9, 0)),
            spec.once_at_ms
        );
        assert_eq!(next_run_after(&spec, spec.once_at_ms.unwrap()), None);
        assert_eq!(
            next_run_after(&spec, at_ms(2026, 11, 11, 9, 0)),
            None,
            "a past one-time task never fires again"
        );
    }

    #[test]
    fn end_date_stops_recurring_occurrences() {
        let mut spec = daily(9 * 60);
        let end = at_ms(2026, 11, 10, 9, 0);
        spec.end_at_ms = Some(end);
        assert_eq!(next_run_after(&spec, at_ms(2026, 11, 9, 10, 0)), Some(end));
        assert_eq!(next_run_after(&spec, end), None);
    }

    #[test]
    fn month_boundary_and_leap_day_are_handled() {
        let next = next_run_after(&daily(9 * 60), at_ms(2028, 2, 29, 10, 0)).unwrap();
        assert_eq!(render(next), "2028-03-01 09:00 EST");
        let monthly = TaskSchedule {
            time_of_day_minutes: Some(9 * 60),
            day_of_month: Some(31 % 28 + 3),
            ..base("monthly")
        };
        // Day 6 survives every month, including February.
        let next = next_run_after(&monthly, at_ms(2028, 2, 7, 0, 0)).unwrap();
        assert_eq!(render(next), "2028-03-06 09:00 EST");
    }

    #[test]
    fn invalid_timezone_and_fixed_offset_are_rejected() {
        let mut spec = daily(9 * 60);
        spec.timezone = "Mars/Olympus".into();
        assert!(parse_timezone(&spec.timezone).is_none());
        assert!(validate(&spec).is_err());
        spec.timezone = "+05:00".into();
        assert!(parse_timezone(&spec.timezone).is_none());
        assert!(next_run_after(&spec, 0).is_none());
        spec.timezone = "UTC".into();
        assert!(parse_timezone(&spec.timezone).is_some());
        assert!(validate(&spec).is_ok());
    }

    #[test]
    fn invalid_fields_are_rejected_for_every_kind() {
        let mut hourly = base("hourly");
        assert!(validate(&hourly).is_err(), "hourly needs a minute");
        hourly.minute_of_hour = Some(60);
        assert!(validate(&hourly).is_err());
        hourly.minute_of_hour = Some(0);
        assert!(validate(&hourly).is_ok());

        assert!(validate(&base("daily")).is_err());
        let mut daily = daily(9 * 60);
        daily.time_of_day_minutes = Some(1_440);
        assert!(validate(&daily).is_err());
        daily.time_of_day_minutes = Some(0);

        let mut weekly = TaskSchedule {
            time_of_day_minutes: Some(0),
            ..base("weekly")
        };
        assert!(
            validate(&weekly).is_err(),
            "an empty weekday mask is invalid"
        );
        weekly.weekday_mask = Some(0);
        assert!(validate(&weekly).is_err());
        weekly.weekday_mask = Some(127);
        assert!(validate(&weekly).is_ok());

        let mut monthly = TaskSchedule {
            time_of_day_minutes: Some(0),
            ..base("monthly")
        };
        assert!(validate(&monthly).is_err());
        monthly.day_of_month = Some(29);
        assert!(validate(&monthly).is_err());
        monthly.day_of_month = Some(28);
        assert!(validate(&monthly).is_ok());

        assert!(ScheduleKind::parse("cron").is_none());
        assert!(validate(&base("once")).is_err());
    }

    #[test]
    fn in_minutes_style_once_accepts_a_future_instant() {
        let after = utc_ms(2026, 11, 9, 12, 0);
        let mut spec = base("once");
        spec.timezone = "UTC".into();
        spec.once_at_ms = Some(after + 60 * 60_000);
        assert_eq!(next_run_after(&spec, after), spec.once_at_ms);
    }

    #[test]
    fn describe_formats_each_kind() {
        assert_eq!(describe(&daily(9 * 60), false), "Every day at 09:00");
        assert_eq!(
            describe(
                &TaskSchedule {
                    time_of_day_minutes: Some(18 * 60),
                    ..base("weekdays")
                },
                false
            ),
            "Weekdays at 18:00"
        );
        assert_eq!(
            describe(
                &TaskSchedule {
                    time_of_day_minutes: Some(9 * 60),
                    weekday_mask: Some(0b0000101),
                    ..base("weekly")
                },
                false
            ),
            "Every Mon, Wed at 09:00"
        );
        assert_eq!(
            describe(
                &TaskSchedule {
                    minute_of_hour: Some(5),
                    ..base("hourly")
                },
                false
            ),
            "Every hour at :05"
        );
        assert_eq!(
            describe(
                &TaskSchedule {
                    time_of_day_minutes: Some(9 * 60),
                    day_of_month: Some(15),
                    ..base("monthly")
                },
                false
            ),
            "Monthly on day 15 at 09:00"
        );
    }
}
