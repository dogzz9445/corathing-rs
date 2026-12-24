//! iCalendar (RFC 5545, `.ics`) 읽기와 쓰기. 일정 데이터소스가 쓴다.
//!
//! - 읽기: VEVENT 의 제목·장소·설명·시작·끝(또는 길이)·하루 종일, 시간대(TZID), 반복 규칙(RRULE 의 일·주·월·년,
//!   INTERVAL·COUNT·UNTIL·BYMONTH·BYMONTHDAY·BYDAY·BYSETPOS), 빼는 날(EXDATE), 한 번만 바꾼 날(RECURRENCE-ID), 취소된 일정.
//!   따를 수 없는 반복(BYWEEKNO, 하루에 여러 번 등)은 엉뚱한 날에 보이지 않게 "못 읽은 것" 으로 센다. 한 주는 월요일부터로 본다.
//! - 시간대 이름은 IANA(`Asia/Seoul`) 를 쓰고, 윈도우 이름(`Korea Standard Time`)은 흔한 것만 바꾼다.
//!   모르는 이름은 파일의 VTIMEZONE 표준시 차이를 쓴다 (서머타임은 보지 않는다).
//! - 쓰기: Corathing 에서 만든 일정을 지역 시각(시간대 없음) 또는 하루 종일로 낸다.
//!
//! 시각은 UTC 초(유닉스 시간)로 다루고, 하루 종일·시간대 없는 일정은 받은 지역 시차로 바꾼다.

use std::collections::HashMap;
use std::str::FromStr;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Weekday};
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
    pub by_month: Vec<u32>,
    /// 한 주기에서 고른 날들 가운데 몇 번째만 쓸지. -1 은 마지막. 비면 모두.
    pub by_set_pos: Vec<i32>,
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

/// "1,-1" 같은 숫자 목록.
fn numbers<T: FromStr>(name: &str, text: &str) -> Result<Vec<T>, String> {
    text.split(',').map(|n| n.trim().parse().map_err(|_| format!("반복 {name} 의 '{n}' 을 못 읽어요"))).collect()
}

/// `start` 는 일정이 시작하는 시각.
fn parse_rrule(value: &str, start: NaiveTime, fixed: &HashMap<String, i32>) -> Result<RRule, String> {
    let mut rule = RRule { freq: Freq::Daily, interval: 1, count: None, until: None, by_day: vec![], by_month_day: vec![], by_month: vec![], by_set_pos: vec![] };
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
            "BYMONTHDAY" => rule.by_month_day = numbers(k, v)?,
            "BYMONTH" => rule.by_month = numbers(k, v)?,
            "BYSETPOS" => rule.by_set_pos = numbers(k, v)?,
            // 시작 시각을 다시 적은 것이면 그대로 따를 수 있다.
            "BYHOUR" if v.trim().parse() == Ok(start.hour()) => {}
            "BYMINUTE" if v.trim().parse() == Ok(start.minute()) => {}
            "BYSECOND" if v.trim().parse() == Ok(start.second()) => {}
            other if other.starts_with("BY") => return Err(format!("반복 '{other}' 은 아직 못 읽어요")),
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
        Some((_, _, v)) => Some(parse_rrule(v, start.naive().time(), fixed).map_err(|e| format!("'{summary}': {e}"))?),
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

/// `k` 번째 주기(하루, 한 주, 한 달, 한 해)의 첫날. 달력 밖이면 None.
fn period_start(rule: &RRule, base: NaiveDate, k: i64) -> Option<NaiveDate> {
    let step = k.checked_mul(i64::from(rule.interval))?;
    let later = |start: NaiveDate, days: i64| start.checked_add_signed(Duration::try_days(days)?);
    match rule.freq {
        Freq::Daily => later(base, step),
        Freq::Weekly => later(later(base, -i64::from(base.weekday().num_days_from_monday()))?, step.checked_mul(7)?),
        Freq::Monthly => {
            let index = (i64::from(base.year()) * 12 + i64::from(base.month0())).checked_add(step)?;
            NaiveDate::from_ymd_opt(i32::try_from(index.div_euclid(12)).ok()?, index.rem_euclid(12) as u32 + 1, 1)
        }
        Freq::Yearly => NaiveDate::from_ymd_opt(i32::try_from(i64::from(base.year()).checked_add(step)?).ok()?, 1, 1),
    }
}

fn days_of_month(year: i32, month: u32) -> Vec<NaiveDate> {
    (1..=crate::calendar::days_in_month(year, month)).filter_map(|d| NaiveDate::from_ymd_opt(year, month, d)).collect()
}

/// `n` 번째(1부터, 음수는 뒤에서부터) 것.
fn nth<T: Copy>(all: &[T], n: i32) -> Option<T> {
    let back = n < 0;
    let i = (n.unsigned_abs() as usize).checked_sub(1)?;
    if back { all.iter().rev().nth(i).copied() } else { all.get(i).copied() }
}

/// 한 주기 안의 날짜들. `first` 는 [`period_start`] 가 준 첫날.
fn period_dates(rule: &RRule, base: NaiveDate, first: NaiveDate) -> Vec<NaiveDate> {
    let in_month = |d: &NaiveDate| rule.by_month.is_empty() || rule.by_month.contains(&d.month());
    let on_weekday = |d: &NaiveDate| rule.by_day.is_empty() || rule.by_day.iter().any(|(_, wd)| *wd == d.weekday());
    let on_month_day = |d: &NaiveDate| {
        let left = crate::calendar::days_in_month(d.year(), d.month()) as i32 - d.day() as i32 + 1;
        rule.by_month_day.is_empty() || rule.by_month_day.iter().any(|&n| n == d.day() as i32 || n == -left)
    };
    // 날들 가운데 "넷째 목요일" 처럼 고른다. 번호가 없으면 그 요일 모두.
    let pick_weekdays = |days: &[NaiveDate]| -> Vec<NaiveDate> {
        let mut picked = Vec::new();
        for &(n, wd) in &rule.by_day {
            let all: Vec<NaiveDate> = days.iter().copied().filter(|d| d.weekday() == wd).collect();
            if n == 0 { picked.extend(all) } else { picked.extend(nth(&all, n)) }
        }
        picked
    };
    // 달 하나 안에서 고른다. 아무 말이 없으면 시작한 날과 같은 날.
    let pick_in_month = |days: Vec<NaiveDate>| -> Vec<NaiveDate> {
        if !rule.by_month_day.is_empty() {
            days.into_iter().filter(|d| on_month_day(d) && on_weekday(d)).collect()
        } else if !rule.by_day.is_empty() {
            pick_weekdays(&days)
        } else {
            days.into_iter().filter(|d| d.day() == base.day()).collect()
        }
    };
    let mut out: Vec<NaiveDate> = match rule.freq {
        Freq::Daily => vec![first].into_iter().filter(|d| on_month_day(d) && on_weekday(d)).collect(),
        Freq::Weekly => {
            let days = first.iter_days().take(7);
            if rule.by_day.is_empty() { days.filter(|d| d.weekday() == base.weekday()).collect() } else { days.filter(on_weekday).collect() }
        }
        Freq::Monthly => pick_in_month(days_of_month(first.year(), first.month())),
        // 달을 적지 않은 "넷째 목요일" 은 한 해에서 센다.
        Freq::Yearly if rule.by_month.is_empty() && rule.by_month_day.is_empty() && !rule.by_day.is_empty() => {
            pick_weekdays(&(1..=12).flat_map(|m| days_of_month(first.year(), m)).collect::<Vec<_>>())
        }
        Freq::Yearly => {
            let own = rule.by_month.is_empty() && rule.by_month_day.is_empty();
            (1..=12).filter(|m| !own || *m == base.month()).flat_map(|m| pick_in_month(days_of_month(first.year(), m))).collect()
        }
    };
    out.retain(in_month);
    out.sort();
    out.dedup();
    if !rule.by_set_pos.is_empty() {
        let mut picked: Vec<NaiveDate> = rule.by_set_pos.iter().filter_map(|&n| nth(&out, n)).collect();
        picked.sort();
        picked.dedup();
        return picked;
    }
    out
}

/// 일정의 길이 (초).
fn length_of(e: &VEvent, local_offset: i32) -> i64 {
    match (&e.end, e.duration) {
        (Some(end), _) => end.utc(local_offset) - e.start.utc(local_offset),
        (None, Some(d)) => d,
        (None, None) if e.start.is_date() => 86_400,
        _ => 0,
    }
    .max(0)
}

/// 첫 일정에서 `seconds` 가 지나기 전에 틀림없이 끝난 주기의 수. 긴 달과 해로 세고 이틀 여유를 두어 모자라게 센다.
fn periods_before(rule: &RRule, seconds: i64) -> i64 {
    let days = match rule.freq {
        Freq::Daily => 1,
        Freq::Weekly => 7,
        Freq::Monthly => 31,
        Freq::Yearly => 366,
    };
    ((seconds / 86_400 - 2) / (days * i64::from(rule.interval)) - 1).max(0)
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
        let length = length_of(e, local_offset);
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
        // 세어야 할 횟수나 바꾼 날이 없으면, 볼 때보다 한참 앞은 건너뛴다. 오래된 매일 반복을 처음부터 세지 않게 한다.
        let from_start = rule.count.is_none() && !overrides.iter().any(|(uid, _, _)| *uid == e.uid);
        let skipped = if from_start { periods_before(rule, from - length_of(e, local_offset) - e.start.utc(local_offset)) } else { 0 };
        'periods: for k in skipped.. {
            let Some(first) = period_start(rule, base.date(), k) else { break };
            // 고를 날이 하나도 없는 규칙이어도 볼 때가 지나면 그만둔다.
            if e.start.with_naive(first.and_time(NaiveTime::MIN)).utc(local_offset) >= to {
                break;
            }
            for date in period_dates(rule, base.date(), first) {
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

    /// 2026-01-01 부터 `until` 까지 (UTC 로 본) 날짜들.
    fn dates(start: &str, rule: &str, until: (i32, u32, u32)) -> Vec<String> {
        let text = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:r\nDTSTART:{start}\nRRULE:{rule}\nSUMMARY:반복\nEND:VEVENT\nEND:VCALENDAR\n");
        let cal = parse(&text).unwrap();
        assert_eq!(cal.problems, Vec::<String>::new());
        let all = occurrences(&cal.events, ts(2026, 1, 1, 0, 0), ts(until.0, until.1, until.2, 0, 0), 0, 100);
        all.iter().map(|o| chrono::DateTime::from_timestamp(o.start, 0).unwrap().format("%Y-%m-%d").to_string()).collect()
    }

    #[test]
    fn rules_that_pick_a_day_within_the_period() {
        // 매달 마지막 평일, 매달 첫째 평일, 둘째와 마지막 화요일·목요일
        assert_eq!(dates("20260130T090000", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", (2026, 6, 1)), ["2026-01-30", "2026-02-27", "2026-03-31", "2026-04-30", "2026-05-29"]);
        assert_eq!(dates("20260101T090000", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1", (2026, 4, 1)), ["2026-01-01", "2026-02-02", "2026-03-02"]);
        assert_eq!(dates("20260106T090000", "FREQ=MONTHLY;BYDAY=TU,TH;BYSETPOS=2,-1", (2026, 3, 1)), ["2026-01-06", "2026-01-29", "2026-02-05", "2026-02-26"]);
        // 13일의 금요일
        assert_eq!(dates("20260213T090000", "FREQ=MONTHLY;BYMONTHDAY=13;BYDAY=FR", (2027, 1, 1)), ["2026-02-13", "2026-03-13", "2026-11-13"]);
        // COUNT 는 고른 것만 센다.
        assert_eq!(dates("20260130T090000", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2", (2027, 1, 1)), ["2026-01-30", "2026-02-27"]);
    }

    #[test]
    fn yearly_rules_follow_their_months_and_weekdays() {
        // 11월 넷째 목요일, 5월 마지막 월요일
        assert_eq!(dates("20261126T090000", "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", (2029, 1, 1)), ["2026-11-26", "2027-11-25", "2028-11-23"]);
        assert_eq!(dates("20260525T090000", "FREQ=YEARLY;BYMONTH=5;BYDAY=-1MO", (2028, 1, 1)), ["2026-05-25", "2027-05-31"]);
        assert_eq!(dates("20260315T090000", "FREQ=YEARLY;BYMONTH=3,9", (2027, 4, 1)), ["2026-03-15", "2026-09-15", "2027-03-15"]);
        assert_eq!(dates("20260301T090000", "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=1,-1", (2027, 3, 2)), ["2026-03-01", "2026-03-31", "2027-03-01"]);
        // 달이 없으면 한 해에서 센다: 첫째와 마지막 금요일
        assert_eq!(dates("20260102T090000", "FREQ=YEARLY;BYDAY=1FR,-1FR", (2027, 1, 2)), ["2026-01-02", "2026-12-25", "2027-01-01"]);
        assert_eq!(dates("20240229T090000", "FREQ=YEARLY", (2033, 1, 1)), ["2028-02-29", "2032-02-29"]);
    }

    #[test]
    fn daily_and_weekly_rules_can_be_limited() {
        // 평일마다, 7월에만 매주
        assert_eq!(dates("20260102T090000", "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR", (2026, 1, 8)), ["2026-01-02", "2026-01-05", "2026-01-06", "2026-01-07"]);
        assert_eq!(dates("20260706T090000", "FREQ=WEEKLY;BYMONTH=7;BYDAY=MO", (2027, 7, 6)), ["2026-07-06", "2026-07-13", "2026-07-20", "2026-07-27", "2027-07-05"]);
        // 오래전에 시작한 매일 반복도 계속된다.
        assert_eq!(dates("20000101T090000", "FREQ=DAILY", (2026, 1, 3)), ["2026-01-01", "2026-01-02"]);
        // 없는 날이나 셀 수 없이 큰 간격이어도 끝난다.
        assert!(dates("20260130T090000", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", (2100, 1, 1)).is_empty());
        for freq in ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] {
            assert_eq!(dates("20260130T090000", &format!("FREQ={freq};INTERVAL=4294967295"), (2027, 1, 1)), ["2026-01-30"]);
        }
    }

    /// 앞을 건너뛰어도, 처음부터 센 것(COUNT 가 있으면 건너뛰지 않는다)과 같아야 한다.
    #[test]
    fn skipping_old_periods_changes_nothing() {
        let rules = ["DAILY", "DAILY;INTERVAL=3", "WEEKLY;INTERVAL=2;BYDAY=MO,SU", "MONTHLY;BYMONTHDAY=31", "MONTHLY;INTERVAL=5;BYDAY=-1FR", "YEARLY;BYDAY=1MO", "YEARLY;INTERVAL=3"];
        for rule in rules {
            for days in [1, 45] {
                let read = |more: &str| {
                    let text = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:r\nDTSTART;TZID=America/New_York:20000131T233000\nDURATION:P{days}D\nRRULE:FREQ={rule}{more}\nEND:VEVENT\nEND:VCALENDAR\n");
                    let cal = parse(&text).unwrap();
                    (0..15).map(|i| occurrences(&cal.events, ts(2026, 1, 1, 0, 0) + i * 13 * 86_400, ts(2026, 1, 9, 0, 0) + i * 13 * 86_400, KST, 100)).collect::<Vec<_>>()
                };
                assert_eq!(read(""), read(";COUNT=99999"), "{rule} {days}일");
            }
        }
    }

    #[test]
    fn rules_it_cannot_follow_are_reported() {
        let read = |rule: &str| {
            let text = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:r\nDTSTART:20260105T093000\nRRULE:{rule}\nSUMMARY:점검\nEND:VEVENT\nEND:VCALENDAR\n");
            let cal = parse(&text).unwrap();
            (cal.events.len(), cal.problems)
        };
        assert_eq!(read("FREQ=YEARLY;BYWEEKNO=20").0, 0);
        assert_eq!(read("FREQ=YEARLY;BYYEARDAY=100").0, 0);
        assert_eq!(read("FREQ=DAILY;BYHOUR=9,14").1, ["'점검': 반복 'BYHOUR' 은 아직 못 읽어요"]);
        assert_eq!(read("FREQ=DAILY;BYHOUR=9;BYMINUTE=30;BYSECOND=0;WKST=SU"), (1, vec![]), "시작 시각을 그대로 적은 것은 읽는다");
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
