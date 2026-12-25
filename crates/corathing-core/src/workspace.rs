//! 작업 공간: 프로젝트(맨 위 탭) → 워크플로우(보드 탭) → 위젯.
//!
//! 프로젝트 → 보드 → 위젯 3단 구조다. 파일 하나(workspace.json)에 통째로 저장한다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::board::Board;
use crate::datasource::{DataSourceDef, SOURCE_PREFIX};
use crate::ids;
use crate::quick::{self, Hotkey, Kept, QuickButton};
use crate::settings::Settings;

/// 보드 번호의 앞부분: `b1`, `b2` …
const BOARD_PREFIX: &str = "b";

/// 파일 형식 버전. 모양이 바뀌면 올리고 변환 코드를 넣는다.
/// - 2: 비밀 값을 [`crate::secrets`] 로 빼고, 설정마다 버전이 있다. 1 을 그대로 읽을 수 있고, 비밀 값은 본체가 옮긴다.
/// - 3: 빠른 실행 바의 버튼(`quick_buttons`)과 단축키(`hotkeys`)가 데이터소스에 시킬 일을 담고, 보드마다 번호가 있다.
///   버튼 목록의 이름도 `quick_bar` 에서 바꿨다. 그대로 두면 예전 판이 형식 번호를 보기 전에 버튼을 읽다 그만둔다.
pub const WORKSPACE_FORMAT: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub format: u32,
    pub projects: Vec<Project>,
    #[serde(default)]
    pub selected_project: usize,
    /// 빠른 실행 바 버튼. 비어 있으면 앱이 기본 버튼을 넣는다.
    #[serde(default)]
    pub quick_buttons: Vec<Kept<QuickButton>>,
    /// 다른 앱을 쓰고 있을 때도 듣는 단축키. 파일에 없으면 기본 단축키, 비어 있으면 없는 것이다.
    #[serde(default = "quick::default_hotkeys")]
    pub hotkeys: Vec<Kept<Hotkey>>,
    /// 창 자리 같은 앱 설정.
    #[serde(default)]
    pub settings: Settings,
    /// 여러 위젯이 함께 쓰는 데이터 (변수, 할 일, 시스템 지표 …).
    #[serde(default)]
    pub data_sources: Vec<DataSourceDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub workflows: Vec<Board>,
    #[serde(default)]
    pub selected_workflow: usize,
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Parse(serde_json::Error),
    UnknownFormat(u32),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "파일을 읽을 수 없음: {e}"),
            LoadError::Parse(e) => write!(f, "형식이 맞지 않음: {e}"),
            LoadError::UnknownFormat(v) => write!(f, "모르는 파일 형식 버전 {v}"),
        }
    }
}

/// 임시 파일에 쓰고 바꿔 넣는다. 쓰다가 꺼져도 원래 파일이 남는다.
pub fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    put_in_place(&tmp, path)
}

/// `path` 를 `tmp` 로 바꾼다. 윈도우는 백신이나 백업이 파일을 읽는 동안 바꾸지 못하게 하므로 잠깐 다시 해 본다.
/// 화면을 그리는 스레드에서 부르므로 오래 기다리지 않는다.
pub(crate) fn put_in_place(tmp: &Path, path: &Path) -> std::io::Result<()> {
    let mut left = if cfg!(windows) { 15 } else { 0 };
    loop {
        match std::fs::rename(tmp, path) {
            Err(_) if left > 0 => left -= 1,
            done => return done,
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// 형식 1·2 의 버튼을 새 이름과 모양으로 바꾼다. 다른 것은 건드리지 않는다.
fn reshape(mut file: Json) -> Json {
    if let Some(fields) = file.as_object_mut()
        && let Some(Json::Array(buttons)) = fields.remove("quick_bar")
    {
        fields.insert("quick_buttons".into(), buttons.into_iter().map(quick::from_format_2).collect());
    }
    file
}

/// `json` 안의 글자마다 `f` 를 부른다.
fn each_text(json: &Json, f: &mut dyn FnMut(&str)) {
    match json {
        Json::String(s) => f(s),
        Json::Array(items) => items.iter().for_each(|v| each_text(v, f)),
        Json::Object(fields) => fields.values().for_each(|v| each_text(v, f)),
        _ => {}
    }
}

impl Workspace {
    /// 지금까지 쓴 데이터소스 번호 중 가장 큰 것. 지워진 데이터소스를 아직 가리키는 카드·버튼·단축키의 번호도 센다.
    /// 새 데이터소스는 이보다 큰 번호를 받아야 옛 카드가 엉뚱한 데이터소스에 붙지 않는다.
    pub fn last_source_number(&self) -> u64 {
        let in_state = |state: &Json| {
            let mut last = 0;
            each_text(state, &mut |s| last = last.max(ids::number(SOURCE_PREFIX, s).unwrap_or(0)));
            last
        };
        let sources = self.data_sources.iter().filter_map(|d| ids::number(SOURCE_PREFIX, &d.id));
        let cards = self.projects.iter().flat_map(|p| &p.workflows).flat_map(|b| &b.widgets).map(|w| in_state(&w.state));
        let pressed = [serde_json::json!(self.quick_buttons), serde_json::json!(self.hotkeys)];
        sources.chain(cards).chain(pressed.iter().map(in_state)).max().unwrap_or(0)
    }

    pub fn source(&self, id: &str) -> Option<&DataSourceDef> {
        self.data_sources.iter().find(|d| d.id == id)
    }

    /// 예전 형식도 읽는다. 그때 `format` 은 파일에 적힌 버전이라, 본체가 옮긴 뒤에 [`WORKSPACE_FORMAT`] 으로 바꾼다.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        let file: Json = serde_json::from_str(text).map_err(LoadError::Parse)?;
        // 번호부터 본다. 더 새 판의 파일은 모양이 달라 읽다가 그만두게 되고, 그러면 까닭이 엉뚱하게 보인다.
        let format = file.get("format").and_then(Json::as_u64).map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        let file = match format {
            Some(1..WORKSPACE_FORMAT) => reshape(file),
            Some(format) if format != WORKSPACE_FORMAT => return Err(LoadError::UnknownFormat(format)),
            _ => file,
        };
        let mut ws: Workspace = serde_json::from_value(file).map_err(LoadError::Parse)?;
        ws.fix_selection();
        Ok(ws)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("workspace serializes")
    }

    pub fn load(path: &Path) -> Result<Self, LoadError> {
        let text = std::fs::read_to_string(path).map_err(LoadError::Io)?;
        Self::from_json(&text)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_whole(path, &self.to_json())
    }

    /// 빈 프로젝트·보드가 없게 하고, 선택 번호를 범위 안으로 맞추고, 보드마다 겹치지 않는 번호가 있게 한다.
    pub fn fix_selection(&mut self) {
        if self.projects.is_empty() {
            self.projects.push(Project { name: "기본".into(), workflows: Vec::new(), selected_workflow: 0 });
        }
        for project in &mut self.projects {
            if project.workflows.is_empty() {
                project.workflows.push(Board::empty("보드 1"));
            }
            project.selected_workflow = project.selected_workflow.min(project.workflows.len() - 1);
        }
        self.selected_project = self.selected_project.min(self.projects.len() - 1);
        self.number_boards();
    }

    /// 버튼, 단축키, 카드, 규칙이 가리키는 보드 번호. 지운 보드의 것도 들어 있다.
    fn boards_pointed_at(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut look = |state: &Json| each_text(state, &mut |s| found.extend(ids::number(BOARD_PREFIX, s).map(|_| s.to_string())));
        look(&serde_json::json!([self.quick_buttons, self.hotkeys]));
        self.boards().flat_map(|(_, _, b)| &b.widgets).for_each(|w| look(&w.state));
        self.data_sources.iter().for_each(|d| look(&d.config));
        found
    }

    /// 번호가 없거나 앞의 보드와 겹치는 보드에 새 번호를 붙인다. 있던 번호는 바꾸지 않는다.
    /// 지운 보드를 아직 가리키는 버튼이 있으면 그 번호는 건너뛴다. 그러지 않으면 옛 버튼이 엉뚱한 보드를 연다.
    fn number_boards(&mut self) {
        let missing = self.boards().enumerate().any(|(i, (_, _, b))| b.id.is_empty() || self.boards().take(i).any(|(_, _, other)| other.id == b.id));
        if !missing {
            return;
        }
        let mut used: Vec<String> = self.boards().map(|(_, _, b)| b.id.clone()).filter(|id| !id.is_empty()).collect();
        used.extend(self.boards_pointed_at());
        let mut seen: Vec<String> = Vec::new();
        for board in self.projects.iter_mut().flat_map(|p| &mut p.workflows) {
            if board.id.is_empty() || seen.contains(&board.id) {
                board.id = ids::next(BOARD_PREFIX, used.iter().map(String::as_str));
                used.push(board.id.clone());
            }
            seen.push(board.id.clone());
        }
    }

    /// 모든 보드: (프로젝트 자리, 보드 자리, 보드).
    pub fn boards(&self) -> impl Iterator<Item = (usize, usize, &Board)> {
        self.projects.iter().enumerate().flat_map(|(p, project)| project.workflows.iter().enumerate().map(move |(b, board)| (p, b, board)))
    }

    /// 번호로 보드의 자리를 찾는다: (프로젝트, 보드).
    pub fn find_board(&self, id: &str) -> Option<(usize, usize)> {
        self.boards().find(|(_, _, b)| b.id == id).map(|(p, b, _)| (p, b))
    }

    pub fn current_board(&self) -> &Board {
        let project = &self.projects[self.selected_project];
        &project.workflows[project.selected_workflow]
    }

    pub fn current_board_mut(&mut self) -> &mut Board {
        let project = &mut self.projects[self.selected_project];
        &mut project.workflows[project.selected_workflow]
    }

    pub fn add_project(&mut self) {
        let name = ids::next("프로젝트 ", self.projects.iter().map(|p| p.name.as_str()));
        self.projects.push(Project {
            name,
            workflows: vec![Board::empty("보드 1")],
            selected_workflow: 0,
        });
        self.selected_project = self.projects.len() - 1;
        self.number_boards();
    }

    /// 보드를 카드까지 지운다. 보던 보드가 지워지면 그 자리에 온 보드를 고르고, 하나도 남지 않으면 빈 보드를 만든다.
    pub fn remove_board(&mut self, project: usize, board: usize) {
        let Some(project) = self.projects.get_mut(project).filter(|p| board < p.workflows.len()) else { return };
        project.workflows.remove(board);
        if board < project.selected_workflow {
            project.selected_workflow -= 1;
        }
        self.fix_selection();
    }

    pub fn add_workflow(&mut self) {
        let name = ids::next("보드 ", self.projects[self.selected_project].workflows.iter().map(|b| b.name.as_str()));
        self.add_board(Board::empty(name));
    }

    /// 지금 프로젝트 맨 뒤에 보드를 더하고 연다. 번호는 새로 붙인다.
    pub fn add_board(&mut self, board: Board) {
        let project = &mut self.projects[self.selected_project];
        project.workflows.push(Board { id: String::new(), ..board });
        project.selected_workflow = project.workflows.len() - 1;
        self.number_boards();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_file_someone_is_reading_is_still_saved() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("corathing-read-{}.json", std::process::id()));
        write_whole(&path, "1").unwrap();
        // 지우거나 바꾸는 것을 허락하지 않고 연다.
        let reader = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let done = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(reader);
        });
        write_whole(&path, "2").unwrap();
        done.join().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "2");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn json_round_trip() {
        let ws = Workspace::sample();
        assert_eq!(Workspace::from_json(&ws.to_json()).unwrap(), ws);
    }

    #[test]
    fn rejects_unknown_format() {
        let mut ws = Workspace::sample();
        ws.format = 99;
        assert!(matches!(Workspace::from_json(&ws.to_json()), Err(LoadError::UnknownFormat(99))));
        // 모양이 전혀 달라도 번호부터 알린다.
        assert!(matches!(Workspace::from_json(r#"{ "format": 4, "projects": {} }"#), Err(LoadError::UnknownFormat(4))));
        assert!(matches!(Workspace::from_json(r#"{ "projects": [] }"#), Err(LoadError::Parse(_))));
    }

    #[test]
    fn an_old_file_gets_new_buttons_hotkeys_and_board_numbers() {
        let old = serde_json::json!({
            "format": 2,
            "projects": [{ "name": "a", "workflows": [
                { "name": "일", "widgets": [{ "widget": "x.y", "rect": { "x": 0, "y": 0, "width": 100, "height": 100 }, "state": { "source": "ds1" } }] },
                { "name": "집", "widgets": [] },
            ] }],
            "quick_bar": [{ "label": "문서", "kind": "folder", "target": "/docs" }, { "label": "?", "kind": "teleport", "target": "x" }],
            "data_sources": [{ "id": "ds1", "kind": "k", "name": "n", "config": { "a": 1 } }],
        });
        let ws = Workspace::from_json(&old.to_string()).unwrap();
        assert_eq!(ws.format, 2, "본체가 백업을 남긴 다음에 올린다");
        let buttons = serde_json::json!(ws.quick_buttons);
        assert_eq!(buttons[0], serde_json::json!({ "label": "문서", "command": { "source": "host", "action": "open", "args": { "target": "/docs" } } }));
        assert_eq!(buttons[1], old["quick_bar"][1], "모르는 버튼은 그대로 둔다");
        assert_eq!(ws.hotkeys, quick::default_hotkeys());
        assert_eq!(ws.boards().map(|(_, _, b)| b.id.as_str()).collect::<Vec<_>>(), ["b1", "b2"]);
        assert_eq!((&ws.data_sources[0].config, &ws.projects[0].workflows[0].widgets[0].state), (&old["data_sources"][0]["config"], &serde_json::json!({ "source": "ds1" })));
        // 지운 단축키는 다시 생기지 않는다.
        let none = Workspace::from_json(r#"{ "format": 3, "projects": [], "hotkeys": [] }"#).unwrap();
        assert!(none.hotkeys.is_empty());
    }

    #[test]
    fn fixes_empty_and_out_of_range() {
        let text = r#"{ "format": 1, "projects": [ { "name": "a", "workflows": [], "selected_workflow": 5 } ], "selected_project": 3 }"#;
        let ws = Workspace::from_json(text).unwrap();
        assert_eq!(ws.selected_project, 0);
        assert_eq!(ws.projects[0].workflows.len(), 1);
        assert_eq!(ws.projects[0].selected_workflow, 0);
    }

    #[test]
    fn new_names_do_not_collide() {
        let mut ws = Workspace::sample();
        ws.add_workflow();
        ws.add_workflow();
        let names: Vec<_> = ws.projects[0].workflows.iter().map(|b| b.name.clone()).collect();
        assert_eq!(names, vec!["일상", "도구", "연결", "보드 1", "보드 2"]);
        assert_eq!(ws.projects[0].selected_workflow, 4);
    }

    #[test]
    fn boards_keep_their_numbers() {
        let mut ws = Workspace::sample();
        let ids = |ws: &Workspace| ws.boards().map(|(_, _, b)| b.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&ws), ["b1", "b2", "b3", "b4"]);
        ws.add_workflow();
        ws.projects[0].workflows[0].name = "새 이름".into();
        assert_eq!((ids(&ws), ws.find_board("b1"), ws.find_board("b5")), (["b1", "b2", "b3", "b5", "b4"].map(String::from).to_vec(), Some((0, 0)), Some((0, 3))));
        // 손으로 고친 파일: 없는 번호와 겹친 번호만 새로 붙인다.
        ws.projects[0].workflows[1].id = "b4".into();
        ws.projects[0].workflows[2].id.clear();
        ws.fix_selection();
        assert_eq!(ids(&ws), ["b1", "b4", "b2", "b5", "b3"]);
        assert_eq!(ws.find_board("b9"), None);
    }

    #[test]
    fn a_removed_board_leaves_its_number_to_the_buttons_that_use_it() {
        let mut ws = Workspace::sample();
        ws.projects[0].selected_workflow = 2;
        ws.remove_board(0, 1);
        let names = |ws: &Workspace| ws.projects[0].workflows.iter().map(|b| format!("{} {}", b.id, b.name)).collect::<Vec<_>>();
        assert_eq!((names(&ws), ws.current_board().name.as_str()), (vec!["b1 일상".into(), "b3 연결".into()], "연결"));
        ws.hotkeys.push(Kept::Unknown(serde_json::json!({ "command": { "source": "host", "args": { "board": "b2" } } })));
        ws.add_workflow();
        assert_eq!(names(&ws)[2], "b5 보드 1", "단축키가 아직 b2 를 가리킨다");
        // 보던 마지막 보드를 지우면 그 앞의 것을, 다 지우면 빈 보드를 보인다.
        ws.remove_board(0, 2);
        assert_eq!(ws.current_board().name, "연결");
        ws.remove_board(0, 0);
        ws.remove_board(0, 0);
        assert_eq!((ws.projects[0].workflows.len(), ws.current_board().widgets.len()), (1, 0));
        ws.remove_board(0, 7);
        assert_eq!(ws.projects[0].workflows.len(), 1);
    }

    #[test]
    fn last_source_number_counts_deleted_sources_still_used_by_cards() {
        let mut ws = Workspace::sample();
        assert_eq!(ws.last_source_number(), 4);
        ws.data_sources.retain(|d| d.id != "ds4");
        assert_eq!(ws.last_source_number(), 4, "ds4 를 쓰는 카드가 아직 있다");
        ws.projects[1].workflows[0].add_widget("x.y", crate::board::Rect::new(0, 0, 100, 100), serde_json::json!({ "links": [{ "from": "ds12" }] }));
        assert_eq!(ws.last_source_number(), 12);
        ws.hotkeys.push(Kept::Unknown(serde_json::json!({ "command": { "source": "ds20" } })));
        assert_eq!(ws.last_source_number(), 20, "단축키가 가리키는 것도 센다");
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("corathing-ws-test-{}", std::process::id()));
        let path = dir.join("workspace.json");
        let ws = Workspace::sample();
        ws.save(&path).unwrap();
        assert_eq!(Workspace::load(&path).unwrap(), ws);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
