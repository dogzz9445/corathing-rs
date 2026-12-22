//! iCalendar (RFC 5545, `.ics`) 읽기와 쓰기. 일정 데이터소스가 쓴다.
//!
//! - 읽기: VEVENT 의 제목·장소·설명·시작·끝(또는 길이)·하루 종일, 시간대(TZID), 반복 규칙(RRULE 의 일·주·월·년,
//!   INTERVAL·COUNT·UNTIL·BYDAY·BYMONTHDAY), 빼는 날(EXDATE), 한 번만 바꾼 날(RECURRENCE-ID), 취소된 일정.
//! - 시간대 이름은 IANA(`Asia/Seoul`) 를 쓰고, 윈도우 이름(`Korea Standard Time`)은 흔한 것만 바꾼다.
//!   모르는 이름은 파일의 VTIMEZONE 표준시 차이를 쓴다 (서머타임은 보지 않는다).
//! - 쓰기: Corathing 에서 만든 일정을 지역 시각(시간대 없음) 또는 하루 종일로 낸다.
//!
//! 시각은 UTC 초(유닉스 시간)로 다루고, 하루 종일·시간대 없는 일정은 받은 지역 시차로 바꾼다.

use std::collections::HashMap;
use std::str::FromStr;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};
use chrono_tz::Tz;

/// 시각 하나가 적힌 방식.
#[derive(Debug, Clone, PartialEq)]
pub enum When {
    /// 하루 종일 (VALUE=DATE).
    Date(NaiveDate),
    /// UTC (끝에 Z).
    Utc(NaiveDateTime),
    /// 시간대가 붙은 지역 시각.
    Zoned(NaiveDateTime, Tz),
    /// 시간대 이름을 몰라 VTIMEZONE 의 표준시 차이(초)를 쓴다.
    Fixed(NaiveDateTime, i32),
    /// 시간대 없음: 보는 사람의 지역 시각.
    Floating(NaiveDateTime),
}

impl When {
    fn naive(&self) -> NaiveDateTime {
        match self {
            When::Date(d) => d.and_time(NaiveTime::MIN),
            When::Utc(t) | When::Zoned(t, _) | When::Fixed(t, _) | When::Floating(t) => *t,
        }
    }

    /// 같은 방식으로 다른 지역 시각을 만든다 (반복 일정 펼치기).
    fn with_naive(&self, t: NaiveDateTime) -> When {
        match self {
            When::Date(_) => When::Date(t.date()),
            When::Utc(_) => When::Utc(t),
            When::Zoned(_, tz) => When::Zoned(t, *tz),
            When::Fixed(_, o) => When::Fixed(t, *o),
            When::Floating(_) => When::Floating(t),
        }
    }

    /// UTC 초. `local_offset` 은 하루 종일·시간대 없는 시각에 쓸 지역 시차(초).
    pub fn utc(&self, local_offset: i32) -> i64 {
        match self {
            When::Utc(t) => t.and_utc().timestamp(),
            When::Zoned(t, tz) => tz
                .from_local_datetime(t)
                .earliest()
                .or_else(|| tz.from_local_datetime(&(*t + Duration::hours(1))).earliest())
                .map(|d| d.timestamp())
                .unwrap_or_else(|| t.and_utc().timestamp()),
            When::Fixed(t, o) => t.and_utc().timestamp() - i64::from(*o),
            When::Date(_) | When::Floating(_) => self.naive().and_utc().timestamp() - i64::from(local_offset),
        }
    }

    pub fn is_date(&self) -> bool {
        matches!(self, When::Date(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RRule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<When>,
    /// (몇 번째, 요일). 0 이면 그 달의 모든 그 요일. -1 은 마지막.
    pub by_day: Vec<(i32, Weekday)>,
    pub by_month_day: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VEvent {
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub start: When,
    pub end: Option<When>,
    /// DURATION (초).
    pub duration: Option<i64>,
    pub rrule: Option<RRule>,
    pub exdates: Vec<When>,
    pub recurrence_id: Option<When>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Calendar {
    pub name: String,
    pub events: Vec<VEvent>,
    /// 빠진 일정과 이유.
    pub problems: Vec<String>,
}

/// 펼친 일정 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

/// 접힌 줄을 편다 (줄 끝 + 공백·탭으로 시작하는 줄은 앞 줄에 이어진다).
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
        } else if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

/// "NAME;P1=a;P2=\"b:c\":value" → (NAME, 매개변수, value)
fn split_line(line: &str) -> Option<(String, HashMap<String, String>, String)> {
    let mut quoted = false;
    let colon = line.char_indices().find(|&(_, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ':' && !quoted
    })?;
    let (head, value) = (&line[..colon.0], &line[colon.0 + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_uppercase(), v.trim().trim_matches('"').to_string()))
        .collect();
    Some((name, params, value.to_string()))
}

pub fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

/// 흔한 윈도우 시간대 이름 → IANA.
fn windows_zone(name: &str) -> Option<Tz> {
    let iana = match name {
        "Korea Standard Time" => "Asia/Seoul",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "China Standard Time" => "Asia/Shanghai",
        "Taipei Standard Time" => "Asia/Taipei",
        "Singapore Standard Time" => "Asia/Singapore",
        "UTC" | "Coordinated Universal Time" => "UTC",
        "GMT Standard Time" => "Europe/London",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Romance Standard Time" => "Europe/Paris",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "India Standard Time" => "Asia/Kolkata",
        _ => return None,
    };
    Tz::from_str(iana).ok()
}

fn find_zone(tzid: &str, fixed: &HashMap<String, i32>) -> Result<Tz, Option<i32>> {
    let name = tzid.trim().trim_start_matches('/');
    // "/mozilla.org/20050126_1/Asia/Seoul" 같은 이름은 뒤 두 마디만 본다.
    let tail: String = {
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() > 2 { parts[parts.len() - 2..].join("/") } else { name.to_string() }
    };
    Tz::from_str(name)
        .or_else(|_| Tz::from_str(&tail))
        .ok()
        .or_else(|| windows_zone(name))
        .ok_or_else(|| fixed.get(tzid).copied())
}

fn parse_offset(text: &str) -> Option<i32> {
    let t = text.trim();
    let sign = if t.starts_with('-') { -1 } else { 1 };
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return None;
    }
    let h: i32 = digits[0..2].parse().ok()?;
    let m: i32 = digits[2..4].parse().ok()?;
    let s: i32 = digits.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
    Some(sign * (h * 3600 + m * 60 + s))
}

fn parse_when(value: &str, params: &HashMap<String, String>, fixed: &HashMap<String, i32>) -> Result<When, String> {
    let v = value.trim();
    let bad = || format!("'{v}' 는 날짜가 아니에요");
    if params.get("VALUE").is_some_and(|x| x.eq_ignore_ascii_case("DATE")) || (v.len() == 8 && !v.contains('T')) {
        return NaiveDate::parse_from_str(&v[..8.min(v.len())], "%Y%m%d").map(When::Date).map_err(|_| bad());
    }
    let (body, utc) = match v.strip_suffix(['Z', 'z']) {
        Some(b) => (b, true),
        None => (v, false),
    };
    let t = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M"))
        .map_err(|_| bad())?;
    if utc {
        return Ok(When::Utc(t));
    }
    match params.get("TZID") {
        None => Ok(When::Floating(t)),
        Some(id) => match find_zone(id, fixed) {
            Ok(tz) => Ok(When::Zoned(t, tz)),
            Err(Some(offset)) => Ok(When::Fixed(t, offset)),
            Err(None) => Ok(When::Floating(t)),
        },
    }
}

/// "PT1H30M", "P1D", "-PT15M" → 초.
pub fn parse_duration(text: &str) -> Option<i64> {
    let t = text.trim();
    let (sign, t) = match t.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix('P')?;
    let mut total = 0i64;
    let mut number = String::new();
    let mut time = false;
    for c in t.chars() {
        match c {
            'T' => time = true,
            '0'..='9' => number.push(c),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                total += n * match (unit, time) {
                    ('W', _) => 7 * 86_400,
                    ('D', _) => 86_400,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(sign * total)
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

fn parse_rrule(value: &str, fixed: &HashMap<String, i32>) -> Result<RRule, String> {
    let mut rule = RRule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: vec![], by_month_day: vec![] };
    let mut freq = None;
    for part in value.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k.trim().to_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match v.trim().to_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    other => return Err(format!("반복 '{other}' 은 아직 못 읽어요")),
                })
            }
            "INTERVAL" => rule.interval = v.trim().parse::<u32>().unwrap_or(1).max(1),
            "COUNT" => rule.count = v.trim().parse().ok(),
            "UNTIL" => rule.until = parse_when(v, &HashMap::new(), fixed).ok(),
            "BYDAY" => {
                for d in v.split(',') {
                    let d = d.trim().to_uppercase();
                    let (n, code) = d.split_at(d.len().saturating_sub(2));
                    let wd = weekday(code).ok_or_else(|| format!("요일 '{d}' 를 못 읽어요"))?;
                    rule.by_day.push((n.parse().unwrap_or(0), wd));
                }
            }
            "BYMONTHDAY" => rule.by_month_day = v.split(',').filter_map(|d| d.trim().parse().ok()).collect(),
            _ => {}
        }
    }
    rule.freq = freq.ok_or("반복에 FREQ 가 없어요")?;
    Ok(rule)
}

/// `.ics` 글자를 읽는다. 읽지 못한 일정은 `problems` 에 남기고 건너뛴다.
pub fn parse(text: &str) -> Result<Calendar, String> {
    let lines = unfold(text);
    if !lines.iter().any(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCALENDAR")) {
        return Err("iCalendar 파일이 아니에요 (BEGIN:VCALENDAR 가 없어요)".into());
    }
    // 1. VTIMEZONE 의 표준시 차이
    let mut fixed: HashMap<String, i32> = HashMap::new();
    let mut zone: Option<String> = None;
    let mut in_standard = false;
    for line in &lines {
        let Some((name, _, value)) = split_line(line) else { continue };
        match (name.as_str(), value.trim().to_uppercase().as_str()) {
            ("BEGIN", "VTIMEZONE") => zone = Some(String::new()),
            ("END", "VTIMEZONE") => zone = None,
            ("BEGIN", "STANDARD") => in_standard = true,
            ("END", "STANDARD") => in_standard = false,
            ("TZID", _) if zone.is_some() => zone = Some(value.trim().to_string()),
            ("TZOFFSETTO", _) if in_standard => {
                if let (Some(z), Some(o)) = (&zone, parse_offset(&value)) {
                    fixed.insert(z.clone(), o);
                }
            }
            _ => {}
        }
    }
    // 2. VEVENT
    let mut cal = Calendar::default();
    let mut current: Option<Vec<(String, HashMap<String, String>, String)>> = None;
    let mut depth = 0;
    for line in &lines {
        let Some((name, params, value)) = split_line(line) else { continue };
        let upper = value.trim().to_uppercase();
        if name == "X-WR-CALNAME" && current.is_none() {
            cal.name = unescape(&value);
        }
        if name == "BEGIN" && upper == "VEVENT" {
            current = Some(Vec::new());
            depth = 0;
            continue;
        }
        if let Some(props) = &mut current {
            if name == "BEGIN" {
                depth += 1;
            } else if name == "END" && upper == "VEVENT" && depth == 0 {
                let props = current.take().unwrap_or_default();
                match build_event(&props, &fixed) {
                    Ok(e) => cal.events.push(e),
                    Err(e) => cal.problems.push(e),
                }
            } else if name == "END" {
                depth -= 1;
            } else if depth == 0 {
                props.push((name, params, value));
            }
        }
    }
    Ok(cal)
}

fn build_event(props: &[(String, HashMap<String, String>, String)], fixed: &HashMap<String, i32>) -> Result<VEvent, String> {
    let get = |n: &str| props.iter().find(|(name, _, _)| name == n);
    let summary = get("SUMMARY").map(|(_, _, v)| unescape(v)).unwrap_or_default();
    let (_, sp, sv) = get("DTSTART").ok_or_else(|| format!("'{summary}' 에 시작(DTSTART)이 없어요"))?;
    let start = parse_when(sv, sp, fixed).map_err(|e| format!("'{summary}': {e}"))?;
    let end = get("DTEND").and_then(|(_, p, v)| parse_when(v, p, fixed).ok());
    let mut exdates = Vec::new();
    for (name, p, v) in props {
        if name == "EXDATE" {
            exdates.extend(v.split(',').filter_map(|d| parse_when(d, p, fixed).ok()));
        }
    }
    let rrule = match get("RRULE") {
        Some((_, _, v)) => Some(parse_rrule(v, fixed).map_err(|e| format!("'{summary}': {e}"))?),
        None => None,
    };
    Ok(VEvent {
        uid: get("UID").map(|(_, _, v)| v.trim().to_string()).unwrap_or_default(),
        summary,
        location: get("LOCATION").map(|(_, _, v)| unescape(v)).unwrap_or_default(),
        description: get("DESCRIPTION").map(|(_, _, v)| unescape(v)).unwrap_or_default(),
        start,
        end,
        duration: get("DURATION").and_then(|(_, _, v)| parse_duration(v)),
        rrule,
        exdates,
        recurrence_id: get("RECURRENCE-ID").and_then(|(_, p, v)| parse_when(v, p, fixed).ok()),
        cancelled: get("STATUS").is_some_and(|(_, _, v)| v.trim().eq_ignore_ascii_case("CANCELLED")),
    })
}

fn add_months(date: NaiveDate, months: i64) -> Option<NaiveDate> {
    let index = date.year() as i64 * 12 + date.month0() as i64 + months;
    NaiveDate::from_ymd_opt(index.div_euclid(12) as i32, (index.rem_euclid(12) + 1) as u32, 1)
}

fn days_in_month(first: NaiveDate) -> u32 {
    crate::calendar::days_in_month(first.year(), first.month())
}

/// 한 주기(한 주, 한 달 …) 안의 날짜들.
fn period_dates(rule: &RRule, base: NaiveDate, k: i64) -> Vec<NaiveDate> {
    let step = k * rule.interval as i64;
    let mut out = match rule.freq {
        Freq::Daily => vec![base + Duration::days(step)],
        Freq::Weekly => {
            let monday = base - Duration::days(base.weekday().num_days_from_monday() as i64) + Duration::weeks(step);
            if rule.by_day.is_empty() {
                vec![monday + Duration::days(base.weekday().num_days_from_monday() as i64)]
            } else {
                rule.by_day.iter().map(|(_, wd)| monday + Duration::days(wd.num_days_from_monday() as i64)).collect()
            }
        }
        Freq::Monthly => {
            let Some(first) = add_months(base.with_day(1).unwrap_or(base), step) else { return vec![] };
            let len = days_in_month(first);
            let day = |d: i32| -> Option<NaiveDate> {
                let n = if d < 0 { len as i32 + d + 1 } else { d };
                (1..=len as i32).contains(&n).then(|| first.with_day(n as u32)).flatten()
            };
            if !rule.by_day.is_empty() {
                let mut v = Vec::new();
                for &(n, wd) in &rule.by_day {
                    let all: Vec<NaiveDate> = (1..=len).filter_map(|d| first.with_day(d)).filter(|d| d.weekday() == wd).collect();
                    match n {
                        0 => v.extend(all),
                        n if n > 0 => v.extend(all.get(n as usize - 1)),
                        n => v.extend(all.len().checked_sub((-n) as usize).and_then(|i| all.get(i))),
                    }
                }
                v
            } else if !rule.by_month_day.is_empty() {
                rule.by_month_day.iter().filter_map(|&d| day(d)).collect()
            } else {
                day(base.day() as i32).into_iter().collect()
            }
        }
        Freq::Yearly => NaiveDate::from_ymd_opt(base.year() + step as i32, base.month(), base.day()).into_iter().collect(),
    };
    out.sort();
    out.dedup();
    out
}

/// `from`..`to` (UTC 초) 사이에 걸치는 일정을 펼쳐 시작 순으로 돌려준다. 많아야 `limit` 개.
pub fn occurrences(events: &[VEvent], from: i64, to: i64, local_offset: i32, limit: usize) -> Vec<Occurrence> {
    // 한 번만 바꾼 날: (uid, 원래 시작) → 바꾼 일정
    let overrides: Vec<(&str, i64, &VEvent)> = events
        .iter()
        .filter_map(|e| e.recurrence_id.as_ref().map(|r| (e.uid.as_str(), r.utc(local_offset), e)))
        .collect();
    let mut out = Vec::new();
    let push = |e: &VEvent, start: &When, out: &mut Vec<Occurrence>| {
        let s = start.utc(local_offset);
        let length = match (&e.end, e.duration) {
            (Some(end), _) => end.utc(local_offset) - e.start.utc(local_offset),
            (None, Some(d)) => d,
            (None, None) if e.start.is_date() => 86_400,
            _ => 0,
        }
        .max(0);
        let end = s + length;
        if e.cancelled || !(end > from || (length == 0 && s >= from)) || s >= to {
            return;
        }
        out.push(Occurrence {
            uid: e.uid.clone(),
            summary: e.summary.clone(),
            location: e.location.clone(),
            description: e.description.clone(),
            start: s,
            end,
            all_day: start.is_date(),
        });
    };
    for e in events.iter().filter(|e| e.recurrence_id.is_none()) {
        let Some(rule) = &e.rrule else {
            push(e, &e.start, &mut out);
            continue;
        };
        let base = e.start.naive();
        let excluded: Vec<i64> = e.exdates.iter().map(|x| x.utc(local_offset)).collect();
        let until = rule.until.as_ref().map(|u| u.utc(local_offset));
        let mut produced = 0u32;
        'periods: for k in 0..5000i64 {
            let dates = period_dates(rule, base.date(), k);
            if dates.is_empty() && rule.freq != Freq::Monthly && rule.freq != Freq::Yearly {
                break;
            }
            for date in dates {
                let candidate = date.and_time(base.time());
                if candidate < base {
                    continue;
                }
                let when = e.start.with_naive(candidate);
                let s = when.utc(local_offset);
                if until.is_some_and(|u| s > u) || rule.count.is_some_and(|c| produced >= c) || s >= to {
                    break 'periods;
                }
                produced += 1;
                if excluded.contains(&s) {
                    continue;
                }
                match overrides.iter().find(|(uid, original, _)| *uid == e.uid && *original == s) {
                    Some((_, _, changed)) => push(changed, &changed.start, &mut out),
                    None => push(e, &when, &mut out),
                }
                if out.len() > limit * 4 {
                    break 'periods;
                }
            }
        }
    }
    out.sort_by(|a, b| (a.start, &a.summary).cmp(&(b.start, &b.summary)));
    out.truncate(limit);
    out
}

/// Corathing 에서 만든 일정을 `.ics` 로 쓴다. 시각은 시간대 없는 지역 시각, `start` 가 없으면 하루 종일.
pub struct SimpleEvent<'a> {
    pub uid: &'a str,
    pub title: &'a str,
    pub date: NaiveDate,
    pub start: Option<NaiveTime>,
    pub end: Option<NaiveTime>,
    pub location: &'a str,
}

/// 75 바이트를 넘는 줄을 접는다 (글자 중간에서 자르지 않는다).
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for c in line.chars() {
        if count + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(c);
        count += c.len_utf8();
    }
    out
}

pub fn write(name: &str, events: &[SimpleEvent], stamp_utc: NaiveDateTime) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Corathing//Corathing//KO".into(),
        "CALSCALE:GREGORIAN".into(),
        format!("X-WR-CALNAME:{}", escape(name)),
    ];
    let stamp = stamp_utc.format("%Y%m%dT%H%M%SZ").to_string();
    for e in events {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", e.uid));
        lines.push(format!("DTSTAMP:{stamp}"));
        match e.start {
            None => {
                lines.push(format!("DTSTART;VALUE=DATE:{}", e.date.format("%Y%m%d")));
                lines.push(format!("DTEND;VALUE=DATE:{}", (e.date + Duration::days(1)).format("%Y%m%d")));
            }
            Some(start) => {
                let s = e.date.and_time(start);
                let mut end = e.date.and_time(e.end.unwrap_or(start + Duration::hours(1)));
                if end <= s {
                    end += Duration::days(1);
                }
                lines.push(format!("DTSTART:{}", s.format("%Y%m%dT%H%M%S")));
                lines.push(format!("DTEND:{}", end.format("%Y%m%dT%H%M%S")));
            }
        }
        lines.push(format!("SUMMARY:{}", escape(e.title)));
        if !e.location.is_empty() {
            lines.push(format!("LOCATION:{}", escape(e.location)));
        }
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    lines.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const KST: i32 = 9 * 3600;

    fn ts(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, min, 0).unwrap().and_utc().timestamp()
    }

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:회사\r\nBEGIN:VTIMEZONE\r\nTZID:Custom Zone\r\nBEGIN:STANDARD\r\nTZOFFSETTO:+0900\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Asia/Seoul:20261222T150000\r\nDTEND;TZID=Asia/Seoul:20261222T160000\r\nSUMMARY:주간 회\r\n 의\\, 3층\r\nLOCATION:회의실\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=4\r\nEXDATE;TZID=Asia/Seoul:20261224T150000\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261229T150000\r\nDTSTART;TZID=Asia/Seoul:20261229T170000\r\nDTEND;TZID=Asia/Seoul:20261229T180000\r\nSUMMARY:주간 회의 (늦게)\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261225\r\nSUMMARY:성탄절\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261223T010000Z\r\nDURATION:PT30M\r\nSUMMARY:UTC 통화\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nDTSTART;TZID=Korea Standard Time:20261223T120000\r\nSUMMARY:점심\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:e\r\nDTSTART;TZID=Custom Zone:20261223T130000\r\nSUMMARY:고정 시차\r\nSTATUS:CONFIRMED\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:f\r\nDTSTART:20261223T140000\r\nSUMMARY:취소\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:g\r\nSUMMARY:시작 없음\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_events_zones_and_recurrence() {
        let cal = parse(SAMPLE).unwrap();
        assert_eq!(cal.name, "회사");
        assert_eq!(cal.problems.len(), 1);
        assert_eq!(cal.events[0].summary, "주간 회의, 3층");
        assert_eq!(cal.events[0].location, "회의실");
        let all = occurrences(&cal.events, ts(2026, 12, 1, 0, 0), ts(2027, 2, 1, 0, 0), KST, 100);
        let names: Vec<(&str, i64)> = all.iter().map(|o| (o.summary.as_str(), o.start)).collect();
        // 주간 회의: 22일(화), 24일(목)은 빠짐, 29일(화)은 17시로 바뀜, 31일(목). COUNT=4 라 거기까지.
        assert!(names.contains(&("주간 회의, 3층", ts(2026, 12, 22, 6, 0))));
        assert!(!names.iter().any(|(_, s)| *s == ts(2026, 12, 24, 6, 0)));
        assert!(names.contains(&("주간 회의 (늦게)", ts(2026, 12, 29, 8, 0))));
        assert!(names.contains(&("주간 회의, 3층", ts(2026, 12, 31, 6, 0))));
        assert!(!names.iter().any(|(_, s)| *s == ts(2027, 1, 5, 6, 0)));
        let xmas = all.iter().find(|o| o.summary == "성탄절").unwrap();
        assert!(xmas.all_day);
        assert_eq!(xmas.start, ts(2026, 12, 24, 15, 0));
        assert_eq!(xmas.end - xmas.start, 86_400);
        let call = all.iter().find(|o| o.summary == "UTC 통화").unwrap();
        assert_eq!(call.end - call.start, 1800);
        assert_eq!(all.iter().find(|o| o.summary == "점심").unwrap().start, ts(2026, 12, 23, 3, 0));
        assert_eq!(all.iter().find(|o| o.summary == "고정 시차").unwrap().start, ts(2026, 12, 23, 4, 0));
        assert!(!names.iter().any(|(n, _)| *n == "취소"));
        assert!(all.windows(2).all(|w| w[0].start <= w[1].start));
    }

    #[test]
    fn monthly_and_yearly_rules() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:m\nDTSTART;VALUE=DATE:20260130\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1;UNTIL=20260501\nSUMMARY:월말\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:n\nDTSTART:20260105T090000\nRRULE:FREQ=MONTHLY;BYDAY=1MO;COUNT=3\nSUMMARY:첫 월요일\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:y\nDTSTART;VALUE=DATE:20260301\nRRULE:FREQ=YEARLY;INTERVAL=2\nSUMMARY:격년\nEND:VEVENT\nEND:VCALENDAR\n";
        let cal = parse(text).unwrap();
        let all = occurrences(&cal.events, ts(2026, 1, 1, 0, 0), ts(2030, 12, 31, 0, 0), 0, 100);
        let starts = |n: &str| all.iter().filter(|o| o.summary == n).map(|o| o.start).collect::<Vec<_>>();
        assert_eq!(starts("월말"), vec![ts(2026, 1, 31, 0, 0), ts(2026, 2, 28, 0, 0), ts(2026, 3, 31, 0, 0), ts(2026, 4, 30, 0, 0)]);
        assert_eq!(starts("첫 월요일"), vec![ts(2026, 1, 5, 9, 0), ts(2026, 2, 2, 9, 0), ts(2026, 3, 2, 9, 0)]);
        assert_eq!(starts("격년"), vec![ts(2026, 3, 1, 0, 0), ts(2028, 3, 1, 0, 0), ts(2030, 3, 1, 0, 0)]);
        assert!(parse("hello").is_err());
        assert_eq!(parse_duration("P1DT2H"), Some(93_600));
        assert_eq!(parse_duration("-PT15M"), Some(-900));
    }

    #[test]
    fn writes_and_reads_back() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let long = "아주 긴 제목 ".repeat(10);
        let events = [
            SimpleEvent { uid: "x1", title: "저녁; 모임", date, start: NaiveTime::from_hms_opt(19, 0, 0), end: None, location: "집" },
            SimpleEvent { uid: "x2", title: &long, date, start: None, end: None, location: "" },
        ];
        let text = write("내 일정", &events, date.and_hms_opt(0, 0, 0).unwrap());
        assert!(text.lines().all(|l| l.len() <= 76));
        let cal = parse(&text).unwrap();
        assert_eq!(cal.name, "내 일정");
        assert_eq!(cal.events[0].summary, "저녁; 모임");
        assert_eq!(cal.events[1].summary, long);
        let all = occurrences(&cal.events, ts(2026, 12, 1, 0, 0), ts(2027, 1, 1, 0, 0), KST, 10);
        let dinner = all.iter().find(|o| o.uid == "x1").unwrap();
        assert_eq!((dinner.start, dinner.end - dinner.start), (ts(2026, 12, 24, 10, 0), 3600));
    }
}
