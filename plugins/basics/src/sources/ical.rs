//! 일정 데이터소스: iCalendar(.ics) 구독 주소나 파일에서 일정을 읽는다.
//!
//! - 구글 캘린더의 "iCal 형식의 비공개 주소", 아웃룩의 게시한 일정 주소, `webcal://` 주소, 내 PC 의 .ics 파일.
//! - Corathing 에서 직접 적은 일정(`events`)도 함께 보여 주고, `export` 로 .ics 파일로 내보낸다 (다른 앱에서 가져가기).
//! - 포인트: `next` (다음 일정 한 줄), `next_title`, `next_time`, `next_start` (시각), `next_in_minutes`, `today_count`, `upcoming_count`, `status`.
//! - 항목 목록: `upcoming` (다가오는 일정), `all` (달력 위젯용, 지난 한 달 포함), `events` (내가 적은 일정, 고칠 수 있음).
//! - 액션: `refresh`, `export` (value: 파일 경로, 비우면 문서 폴더), `add`·`update`·`remove`·`duplicate` (내 일정).

use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use corathing_sdk::corathing_core::ical::{self, Occurrence, SimpleEvent, VEvent, When};
use corathing_sdk::corathing_core::ids;
use corathing_sdk::Field;
use corathing_sdk::corathing_runtime::{Cx, Job, Message, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, CollectionInfo, DataSourceFactory, Vetted, Item, PointInfo, Texts, Value, ValueKind, actions, texts};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{arg, first_config, new_item_fields, next_config, strict_config, thirty, unless};

pub const KIND: &str = "basics.ical";
pub const UPCOMING: &str = "upcoming";
pub const ALL: &str = "all";
pub const EVENTS: &str = "events";
const EXPORT: &str = "export";

/// Corathing 에서 적은 일정.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MyEvent {
    id: String,
    title: String,
    /// YYYY-MM-DD
    date: String,
    /// HH:MM, 비우면 하루 종일
    #[serde(default)]
    start: String,
    #[serde(default)]
    end: String,
    #[serde(default)]
    location: String,
}

impl MyEvent {
    fn date(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d").ok()
    }

    fn time(text: &str) -> Result<Option<NaiveTime>, String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(None);
        }
        NaiveTime::parse_from_str(t, "%H:%M").map(Some).map_err(|_| format!("시각 '{t}' 는 15:30 처럼 적어 주세요"))
    }

    fn check(&self) -> Result<(), String> {
        if self.date().is_none() {
            return Err(format!("날짜 '{}' 는 2026-12-24 처럼 적어 주세요", self.date));
        }
        Self::time(&self.start)?;
        Self::time(&self.end)?;
        Ok(())
    }

    fn to_vevent(&self) -> Option<VEvent> {
        let date = self.date()?;
        let start = Self::time(&self.start).ok()?;
        let end = Self::time(&self.end).ok()?;
        let (start, end) = match start {
            None => (When::Date(date), None),
            Some(s) => {
                let s = date.and_time(s);
                let mut e = date.and_time(end.unwrap_or(s.time() + chrono::Duration::hours(1)));
                if e <= s {
                    e += chrono::Duration::days(1);
                }
                (When::Floating(s), Some(When::Floating(e)))
            }
        };
        Some(VEvent {
            uid: format!("{}@corathing", self.id),
            summary: self.title.clone(),
            location: self.location.clone(),
            description: String::new(),
            start,
            end,
            duration: None,
            rrule: None,
            exdates: vec![],
            recurrence_id: None,
            cancelled: false,
        })
    }

    fn fields(&self) -> std::collections::BTreeMap<String, String> {
        [
            ("title", &self.title),
            ("date", &self.date),
            ("start", &self.start),
            ("end", &self.end),
            ("location", &self.location),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Config {
    /// 구독 주소·파일 경로.
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default = "thirty")]
    refresh_minutes: u64,
    #[serde(default = "thirty")]
    days_ahead: u64,
    #[serde(default)]
    export_path: String,
    #[serde(default)]
    events: Vec<MyEvent>,
}

/// 1 버전의 설정은 ` | ` 나 줄바꿈으로 여러 개를 한 글자에 적었다.
fn split_sources(text: &str) -> Vec<String> {
    text.split(['\n', '|']).map(|s| s.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty()).collect()
}

/// 주소 하나를 읽는다 (백그라운드). webcal 은 https 로 바꾼다.
fn fetch(source: &str) -> Result<String, String> {
    let lower = source.to_lowercase();
    let url = if let Some(rest) = lower.strip_prefix("webcal://") {
        Some(format!("https://{}", &source[source.len() - rest.len()..]))
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(source.to_string())
    } else {
        None
    };
    match url {
        Some(url) => {
            let r = corathing_sdk::net::http("GET", &url, &[], None, Duration::from_secs(20))?;
            if r.status >= 400 { Err(format!("HTTP {}", r.status)) } else { Ok(r.body) }
        }
        None => std::fs::read_to_string(source).map_err(|e| e.to_string()),
    }
}

/// 구독한 주소 하나에서 읽은 것.
struct Feed {
    address: String,
    events: Vec<VEvent>,
    /// 상태 줄에 보일 글: 몇 개를 읽었는지, 또는 왜 읽지 못했는지.
    note: String,
    /// 한 번이라도 읽었는가. 읽지 못했으면 앞의 일정을 그대로 두므로 `events` 가 옛 것일 수 있다.
    read: bool,
}

/// 주소마다 읽은 결과. 읽지 못했으면 그 까닭. 까닭에는 주소 전체를 적지 않는다.
type Loaded = Vec<(String, Result<Feed, String>)>;

/// 구독한 일정을 모두 읽는다.
fn load(sources: &[String]) -> Loaded {
    let read = |(i, s): (usize, &String)| {
        let label = short_source(s, i);
        let feed = match fetch(s).and_then(|text| ical::parse(&text)) {
            Ok(cal) => {
                let name = if cal.name.is_empty() { label } else { cal.name };
                let count = cal.events.len();
                let note = if cal.problems.is_empty() { format!("{name}: {count}개") } else { format!("{name}: {count}개, 못 읽은 것 {}개", cal.problems.len()) };
                Ok(Feed { address: s.clone(), events: cal.events, note, read: true })
            }
            Err(e) => Err(format!("{label}: {e}")),
        };
        (s.clone(), feed)
    };
    sources.iter().enumerate().map(read).collect()
}

/// 새로 읽은 것으로 바꾼다. 읽지 못한 주소는 전에 읽은 일정을 두고 옛 것이라고 적는다.
fn renew(feeds: Vec<Feed>, loaded: Loaded) -> Vec<Feed> {
    let mut old = feeds;
    let keep = |(address, result): (String, Result<Feed, String>)| {
        let problem = match result {
            Ok(feed) => return feed,
            Err(problem) => problem,
        };
        match old.iter().position(|f| f.read && f.address == address) {
            Some(i) => Feed { note: format!("{problem} (전에 읽은 일정을 보여요)"), ..old.swap_remove(i) },
            None => Feed { address, events: Vec::new(), note: problem, read: false },
        }
    };
    loaded.into_iter().map(keep).collect()
}

/// 상태 줄에 쓸 짧은 이름 (비공개 주소 전체를 보이지 않게 호스트만).
fn short_source(source: &str, index: usize) -> String {
    match source.split("://").nth(1) {
        Some(rest) => rest.split('/').next().unwrap_or("주소").to_string(),
        None => std::path::Path::new(source).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| format!("파일 {}", index + 1)),
    }
}

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

fn local(ts: i64, offset: i32) -> NaiveDateTime {
    DateTime::from_timestamp(ts + i64::from(offset), 0).map(|d| d.naive_utc()).unwrap_or_default()
}

/// "오늘 15:00–16:00", "12월 24일 (목) 하루 종일"
pub fn describe_time(o: &Occurrence, now: i64, offset: i32) -> String {
    let start = local(o.start, offset);
    let end = local(o.end, offset);
    let today = local(now, offset).date();
    let day = |d: NaiveDate| match (d - today).num_days() {
        0 => "오늘".to_string(),
        1 => "내일".to_string(),
        -1 => "어제".to_string(),
        _ => format!("{}월 {}일 ({})", d.month(), d.day(), WEEKDAYS[d.weekday().num_days_from_monday() as usize]),
    };
    if o.all_day {
        let last = (end - chrono::Duration::seconds(1)).date();
        return if last > start.date() { format!("{} ~ {}", day(start.date()), day(last)) } else { format!("{} 하루 종일", day(start.date())) };
    }
    let hm = |t: NaiveDateTime| format!("{:02}:{:02}", t.hour(), t.minute());
    if end.date() != start.date() {
        format!("{} {} ~ {} {}", day(start.date()), hm(start), day(end.date()), hm(end))
    } else if o.end > o.start {
        format!("{} {}–{}", day(start.date()), hm(start), hm(end))
    } else {
        format!("{} {}", day(start.date()), hm(start))
    }
}

fn occurrence_item(o: &Occurrence, now: i64, offset: i32) -> Item {
    let start = local(o.start, offset);
    let last = local((o.end - 1).max(o.start), offset);
    let when = describe_time(o, now, offset);
    Item {
        id: format!("{}@{}", o.uid, o.start),
        title: if o.summary.is_empty() { "(제목 없음)".into() } else { o.summary.clone() },
        subtitle: Some(if o.location.is_empty() { when.clone() } else { format!("{when} · {}", o.location) }),
        fields: [
            ("date".to_string(), start.date().format("%Y-%m-%d").to_string()),
            ("end_date".to_string(), last.date().format("%Y-%m-%d").to_string()),
            ("time".to_string(), if o.all_day { String::new() } else { start.format("%H:%M").to_string() }),
            ("when".to_string(), when),
            ("location".to_string(), o.location.clone()),
        ]
        .into(),
        active: o.start <= now && now < o.end,
    }
}

pub struct IcalFactory;

impl DataSourceFactory for IcalFactory {
    fn key(&self) -> &'static str {
        KIND
    }
    fn display_name(&self) -> &'static str {
        "일정 (iCal)"
    }
    fn description(&self) -> &'static str {
        "구글·아웃룩 일정의 iCal 주소나 .ics 파일에서 일정을 읽어요. 여기서 적은 일정은 .ics 로 내보낼 수 있어요."
    }
    fn default_name(&self) -> &'static str {
        "내 일정"
    }
    fn default_config(&self) -> Json {
        serde_json::json!({ "sources": [], "refresh_minutes": 30, "days_ahead": 30, "export_path": "", "events": [] })
    }
    fn config_fields(&self) -> Vec<Field> {
        vec![
            Field::secret_addresses("sources", "구독 주소·파일").hint("https://… .ics 또는 C:\\일정.ics"),
            Field::number("refresh_minutes", "다시 읽는 간격 (분)"),
            Field::number("days_ahead", "며칠 뒤까지 보기"),
            Field::text("export_path", "내보낼 파일").hint("비우면 문서 폴더의 corathing-일정.ics"),
        ]
    }
    fn config_version(&self) -> u32 {
        2
    }
    fn migrate(&self, _from: u32, mut config: Json) -> Result<Json, String> {
        if let Some(text) = config.get("sources").and_then(Json::as_str) {
            config["sources"] = split_sources(text).into();
        }
        Ok(config)
    }
    fn example(&self) -> Json {
        serde_json::json!({ "refresh_minutes": 30, "days_ahead": 30, "export_path": "", "events": [
            { "id": "e1", "title": "모의고사", "date": "2027-03-11", "start": "09:00", "end": "17:00", "location": "3층" },
            { "id": "e2", "title": "개교기념일", "date": "2027-03-19" },
        ] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (config, mut vetted) = strict_config::<Config>(config)?;
        let problems = config.events.iter().enumerate().filter_map(|(i, e)| Some(format!("{EVENTS}[{i}]: {}", e.check().err()?))).collect();
        if !config.export_path.trim().is_empty() {
            vetted.runs.push(format!("내보내기를 누르면 이 파일에 써요: {}", config.export_path));
        }
        unless(problems, vetted.points(points().into_iter().map(|p| p.id)))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(IcalSource { config: first_config(config), feeds: Vec::new(), job: None })
    }
}

struct IcalSource {
    config: Config,
    /// 구독에서 읽은 일정. 설정의 주소와 같은 차례.
    feeds: Vec<Feed>,
    /// 다음 읽기의 결과를 기다리는 일.
    job: Option<Job>,
}

/// 구독을 뒤에서 읽는 일과 다음에 읽을 때를 알리는 알람의 이름.
const LOAD: &str = "load";
/// 1분마다 "다음 일정까지" 와 오늘·내일 표시를 고치는 알람.
const TICK: &str = "tick";

fn notes(feeds: &[Feed]) -> String {
    feeds.iter().map(|f| f.note.as_str()).collect::<Vec<_>>().join(" / ")
}

fn points() -> Vec<PointInfo> {
    vec![
        PointInfo::new("next", "다음 일정", ValueKind::Text),
        PointInfo::new("next_title", "다음 일정 제목", ValueKind::Text),
        PointInfo::new("next_time", "다음 일정 시각", ValueKind::Text),
        PointInfo::new("next_start", "다음 일정 시작", ValueKind::Time),
        PointInfo::new("next_in_minutes", "다음 일정까지", ValueKind::Number).unit("분"),
        PointInfo::new("today_count", "오늘 남은 일정", ValueKind::Number),
        PointInfo::new("upcoming_count", "다가오는 일정", ValueKind::Number),
        PointInfo::new("status", "상태", ValueKind::Text),
    ]
}

fn publish(config: &Config, feeds: &[Feed], cx: &mut Cx) {
    let now = cx.now();
    let offset = corathing_sdk::clock::local_offset();
    let mut events: Vec<VEvent> = feeds.iter().flat_map(|f| f.events.iter().cloned()).collect();
    events.extend(config.events.iter().filter_map(MyEvent::to_vevent));
    let day = 86_400;
    let today_start = now - (now + i64::from(offset)).rem_euclid(day);
    let ahead = config.days_ahead.clamp(1, 366) as i64;
    let all = ical::occurrences(&events, today_start - 35 * day, today_start + (ahead + 1) * day, offset, 3000);
    let upcoming: Vec<&Occurrence> = all.iter().filter(|o| o.end > now || (o.end == o.start && o.start >= now)).collect();
    let today: Vec<&&Occurrence> = upcoming.iter().filter(|o| o.start < today_start + day).collect();
    let next = upcoming.iter().find(|o| o.start >= now).or(upcoming.first()).copied();
    let mut updates = vec![
        ("today_count".to_string(), Value::Number(today.len() as f64)),
        ("upcoming_count".to_string(), Value::Number(upcoming.len() as f64)),
    ];
    match next {
        Some(o) => {
            let when = describe_time(o, now, offset);
            updates.push(("next".into(), Value::Text(format!("{when} {}", o.summary))));
            updates.push(("next_title".into(), Value::Text(o.summary.clone())));
            updates.push(("next_time".into(), Value::Text(when)));
            updates.push(("next_start".into(), Value::Time(o.start)));
            updates.push(("next_in_minutes".into(), Value::Number(((o.start - now).max(0) / 60) as f64)));
        }
        None => {
            for p in ["next", "next_title", "next_time"] {
                updates.push((p.into(), Value::Text("일정 없음".into())));
            }
            updates.push(("next_start".into(), Value::Empty));
            updates.push(("next_in_minutes".into(), Value::Empty));
        }
    }
    let status = if feeds.is_empty() {
        if config.sources.is_empty() { "구독 주소가 없어요".to_string() } else { "읽는 중".to_string() }
    } else {
        notes(feeds)
    };
    updates.push(("status".into(), Value::Text(status)));
    let upcoming_items: Vec<Item> = upcoming.iter().take(200).map(|o| occurrence_item(o, now, offset)).collect();
    let all_items: Vec<Item> = all.iter().map(|o| occurrence_item(o, now, offset)).collect();
    let my_items: Vec<Item> = config
        .events
        .iter()
        .map(|e| Item {
            id: e.id.clone(),
            title: e.title.clone(),
            subtitle: Some(format!("{} {}{}", e.date, if e.start.is_empty() { "하루 종일".into() } else { format!("{}–{}", e.start, e.end) }, if e.location.is_empty() { String::new() } else { format!(" · {}", e.location) })),
            fields: e.fields(),
            active: false,
        })
        .collect();
    let text = Field::text;
    let state = cx.state_mut();
    state.set_points(points());
    let view = |id: &str, name: &str| CollectionInfo {
        id: id.into(),
        name: name.into(),
        fields: vec![text("when", "언제"), text("location", "장소"), text("date", "날짜"), text("end_date", "끝 날짜")],
        item_actions: vec![],
        editable: false,
    };
    state.set_collections(vec![
        view(UPCOMING, "다가오는 일정"),
        view(ALL, "달력용 일정 (지난 한 달 포함)"),
        CollectionInfo {
            id: EVENTS.into(),
            name: "내가 적은 일정".into(),
            fields: vec![text("title", "제목"), text("date", "날짜 (2026-12-24)"), text("start", "시작 (15:30)"), text("end", "끝"), text("location", "장소")],
            item_actions: vec![],
            editable: true,
        },
    ]);
    state.set_items(UPCOMING, upcoming_items);
    state.set_items(ALL, all_items);
    state.set_items(EVENTS, my_items);
    cx.publish_results(updates.into_iter().map(|(point, value)| (point, Ok(value))));
}

fn default_export_path() -> std::path::PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(std::path::PathBuf::from).unwrap_or_default();
    let documents = home.join("Documents");
    if documents.is_dir() { documents.join("corathing-일정.ics") } else { home.join("corathing-일정.ics") }
}

impl IcalSource {
    /// 지금 설정으로 바로 다시 읽는다. 읽어 둔 것은 새로 읽을 때까지 두고, 설정에서 뺀 주소의 일정만 버린다.
    fn reload(&mut self, cx: &mut Cx) {
        let sources = &self.config.sources;
        self.feeds.retain(|f| sources.contains(&f.address));
        self.republish(cx);
        cx.cancel_timer(LOAD);
        cx.cancel_work(LOAD);
        if !self.config.sources.is_empty() {
            self.load(cx);
        } else if let Some(job) = self.job.take() {
            job.done("구독 주소가 없어요", cx);
        }
    }

    fn load(&self, cx: &mut Cx) {
        let sources = self.config.sources.clone();
        cx.work(LOAD, move || load(&sources));
    }

    /// 지금 설정과 읽어 둔 구독으로 다시 낸다 (구독은 다시 읽지 않는다).
    fn republish(&self, cx: &mut Cx) {
        publish(&self.config, &self.feeds, cx);
        cx.after(Duration::from_secs(60), TICK);
    }

    fn export(&self, path: &str, now: i64) -> Reply {
        let config = &self.config;
        let path = if path.trim().is_empty() {
            if config.export_path.trim().is_empty() { default_export_path() } else { config.export_path.trim().into() }
        } else {
            path.trim().into()
        };
        let dates: Vec<(NaiveDate, Option<NaiveTime>, Option<NaiveTime>)> = config
            .events
            .iter()
            .filter_map(|e| Some((e.date()?, MyEvent::time(&e.start).ok()?, MyEvent::time(&e.end).ok()?)))
            .collect();
        let uids: Vec<String> = config.events.iter().map(|e| format!("{}@corathing", e.id)).collect();
        let events: Vec<SimpleEvent> = config
            .events
            .iter()
            .zip(&uids)
            .filter(|(e, _)| e.check().is_ok())
            .zip(&dates)
            .map(|((e, uid), (date, start, end))| SimpleEvent { uid, title: &e.title, date: *date, start: *start, end: *end, location: &e.location })
            .collect();
        let stamp = DateTime::from_timestamp(now, 0).map(|d| d.naive_utc()).unwrap_or_default();
        let text = ical::write("Corathing 일정", &events, stamp);
        match std::fs::write(&path, text) {
            Ok(()) => Reply::done_with(format!("{}개를 {} 에 내보냈어요", events.len(), path.display())),
            Err(e) => Reply::fail(format!("{} 에 쓰지 못했어요: {e}", path.display())),
        }
    }

    fn edit(&mut self, action: &str, args: &Args) -> Option<Result<(), String>> {
        let item = arg(args, actions::ITEM);
        let events = &mut self.config.events;
        let index = events.iter().position(|e| e.id == item);
        let next_id = |events: &[MyEvent]| ids::next("e", events.iter().map(|e| e.id.as_str()));
        let apply = |e: &mut MyEvent, fields: &Texts| {
            for (k, v) in fields {
                match k.as_str() {
                    "title" => e.title = v.trim().to_string(),
                    "date" => e.date = v.trim().to_string(),
                    "start" => e.start = v.trim().to_string(),
                    "end" => e.end = v.trim().to_string(),
                    "location" => e.location = v.trim().to_string(),
                    _ => {}
                }
            }
        };
        Some(match action {
            actions::ADD => {
                let (y, m, d) = corathing_sdk::clock::today();
                let mut e = MyEvent { id: next_id(events), title: "새 일정".into(), date: format!("{y:04}-{m:02}-{d:02}"), start: String::new(), end: String::new(), location: String::new() };
                let mut fields = new_item_fields(args);
                if let Some(name) = fields.get("name").cloned() {
                    fields.insert("title".into(), name);
                }
                apply(&mut e, &fields);
                e.check().map(|_| events.push(e))
            }
            actions::UPDATE => {
                let i = index?;
                let mut e = events[i].clone();
                apply(&mut e, &texts(args));
                e.check().map(|_| events[i] = e)
            }
            actions::REMOVE => {
                events.remove(index?);
                Ok(())
            }
            actions::DUPLICATE => {
                let mut e = events[index?].clone();
                e.id = next_id(events);
                events.push(e);
                Ok(())
            }
            _ => return None,
        })
    }
}

impl Source for IcalSource {
    fn start(&mut self, cx: &mut Cx) {
        self.reload(cx);
    }

    fn timer(&mut self, name: &str, cx: &mut Cx) {
        match name {
            LOAD => self.load(cx),
            _ => self.republish(cx),
        }
    }

    fn received(&mut self, message: Message, cx: &mut Cx) {
        let Ok(loaded) = message.downcast::<Loaded>() else { return };
        self.feeds = renew(std::mem::take(&mut self.feeds), *loaded);
        publish(&self.config, &self.feeds, cx);
        if let Some(job) = self.job.take() {
            job.done(notes(&self.feeds), cx);
        }
        cx.after(Duration::from_secs(self.config.refresh_minutes.clamp(1, 1440) * 60), LOAD);
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![ActionInfo::new(actions::REFRESH, "지금 다시 읽기", vec![]), ActionInfo::new(EXPORT, "내 일정을 .ics 로 내보내기", vec![Field::text(actions::VALUE, "파일 (비우면 설정의 내보낼 파일)")])]
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        if let Some(result) = self.edit(action, args) {
            if result.is_ok() {
                self.republish(cx);
            }
            return result.map(|()| None).into();
        }
        match action {
            actions::REFRESH => {
                self.job = Some(cx.start_job("다시 읽는 중"));
                self.reload(cx);
                Reply::Started
            }
            EXPORT => self.export(&arg(args, actions::VALUE), cx.now()),
            _ => Reply::fail(format!("'{action}' 는 할 수 없는 일이에요")),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        let mut next: Config = next_config(config, &self.config);
        let previous = std::mem::take(&mut self.config);
        if next.events.is_empty() {
            next.events = previous.events;
        }
        let reload = next.sources != previous.sources || next.refresh_minutes != previous.refresh_minutes;
        self.config = next;
        if reload {
            // 앞의 주소에서 읽던 결과를 기다리던 일은 끝을 알 수 없다.
            self.job = None;
            self.reload(cx);
        } else {
            self.republish(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::Bench;
    use super::*;

    #[test]
    fn old_settings_turn_into_a_list_of_addresses() {
        let old = serde_json::json!({ "sources": "https://a.test/x.ics | C:\\cal.ics", "days_ahead": 7 });
        let config: Config = first_config(&IcalFactory.migrate(1, old).unwrap());
        assert_eq!(config.sources, ["https://a.test/x.ics", "C:\\cal.ics"]);
        assert_eq!(config.days_ahead, 7);
        // 이 PC 에서 열지 못해 빈 채로 와도 옮길 수 있어야 한다.
        assert!(IcalFactory.migrate(1, serde_json::json!({ "sources": null })).is_ok());
    }

    #[test]
    fn a_calendar_that_cannot_be_read_keeps_its_last_events() {
        let dir = std::env::temp_dir().join(format!("corathing-ical-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(name).display().to_string();
        let write = |name: &str, title: &str| {
            // 시험 시계(bench::START)의 다음 날
            let text = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:{name}\nDTSTART:20251224T010000Z\nSUMMARY:{title}\nEND:VEVENT\nEND:VCALENDAR\n");
            std::fs::write(file(name), text).unwrap();
        };
        let titles = |b: &Bench| {
            let mut all = b.titles(UPCOMING);
            all.sort();
            all
        };
        write("a.ics", "회의");
        write("b.ics", "점심");
        let mut b = Bench::new(IcalFactory, serde_json::json!({ "sources": [file("a.ics"), file("b.ics"), file("none.ics")] }));
        b.wait(|b| !b.titles(UPCOMING).is_empty());
        assert_eq!(titles(&b), ["점심", "회의"]);

        // 하나를 읽지 못해도 전에 읽은 것을 두고, 다른 것은 새로 읽는다.
        std::fs::remove_file(file("a.ics")).unwrap();
        write("b.ics", "늦은 점심");
        b.pass(30 * 60);
        b.wait(|b| b.titles(UPCOMING).contains(&"늦은 점심".to_string()));
        assert_eq!(titles(&b), ["늦은 점심", "회의"]);
        let status = b.text("status");
        assert_eq!(status.matches("전에 읽은 일정을 보여요").count(), 1, "{status}");

        // 지금 다시 읽기를 눌러도 그대로 있고, 다시 읽히면 새것으로 바뀐다.
        b.finish(actions::REFRESH, &[]);
        assert_eq!(titles(&b), ["늦은 점심", "회의"]);
        write("a.ics", "옮긴 회의");
        b.finish(actions::REFRESH, &[]);
        assert_eq!(titles(&b), ["늦은 점심", "옮긴 회의"]);
        assert!(!b.text("status").contains("전에 읽은"));

        // 구독에서 뺀 주소의 일정은 바로 사라진다.
        b.0.reconfigure("ds1", &serde_json::json!({ "sources": [file("b.ics")] })).unwrap();
        assert_eq!(titles(&b), ["늦은 점심"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn describes_times_in_korean() {
        let offset = 9 * 3600;
        let ts = |d: u32, h: u32, m: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap().and_utc().timestamp() - 9 * 3600;
        let now = ts(22, 19, 0);
        let o = |start, end, all_day| Occurrence { uid: "u".into(), summary: "s".into(), location: String::new(), description: String::new(), start, end, all_day };
        assert_eq!(describe_time(&o(ts(22, 20, 0), ts(22, 21, 0), false), now, offset), "오늘 20:00–21:00");
        assert_eq!(describe_time(&o(ts(23, 9, 0), ts(23, 9, 0), false), now, offset), "내일 09:00");
        assert_eq!(describe_time(&o(ts(25, 0, 0), ts(26, 0, 0), true), now, offset), "12월 25일 (금) 하루 종일");
        assert_eq!(describe_time(&o(ts(25, 0, 0), ts(27, 0, 0), true), now, offset), "12월 25일 (금) ~ 12월 26일 (토)");
        assert_eq!(split_sources("webcal://a.test/x.ics | C:\\cal.ics\n"), vec!["webcal://a.test/x.ics", "C:\\cal.ics"]);
        assert_eq!(short_source("https://calendar.google.com/calendar/ical/secret/basic.ics", 0), "calendar.google.com");
    }
}
