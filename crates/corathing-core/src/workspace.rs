//! 작업 공간: 프로젝트(맨 위 탭) → 워크플로우(보드 탭) → 위젯.
//!
//! 프로젝트 → 보드 → 위젯 3단 구조다. 파일 하나(workspace.json)에 통째로 저장한다.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::datasource::DataSourceDef;
use crate::quick::QuickAction;
use crate::settings::Settings;

/// 파일 형식 버전. 모양이 바뀌면 올리고 변환 코드를 넣는다.
pub const WORKSPACE_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub format: u32,
    pub projects: Vec<Project>,
    #[serde(default)]
    pub selected_project: usize,
    /// 빠른 실행 바 버튼. 비어 있으면 앱이 기본 버튼을 넣는다.
    #[serde(default)]
    pub quick_bar: Vec<QuickAction>,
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

impl Workspace {
    pub fn sample() -> Self {
        let daily = Board::sample();
        let device = Board::tools();
        let linked = Board::linked();
        Workspace {
            format: WORKSPACE_FORMAT,
            projects: vec![
                Project { name: "기본".into(), workflows: vec![daily, device, linked], selected_workflow: 0 },
                Project {
                    name: "회사".into(),
                    workflows: vec![Board::empty("보드 1")],
                    selected_workflow: 0,
                },
            ],
            selected_project: 0,
            quick_bar: Vec::new(),
            settings: Settings::default(),
            data_sources: Self::sample_sources(),
        }
    }

    /// 처음 실행할 때 들어 있는 데이터소스. `Board::linked` 가 이 id 를 쓴다.
    pub fn sample_sources() -> Vec<DataSourceDef> {
        let def = |id: &str, kind: &str, name: &str, config: serde_json::Value| DataSourceDef {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            config,
        };
        vec![
            def("ds1", "basics.variables", "내 변수", serde_json::to_value(crate::variables::Variables::sample()).unwrap_or_default()),
            def(
                "ds2",
                "basics.todos",
                "할 일 목록",
                serde_json::to_value(crate::todos::Todos::from_texts(&[
                    ("위젯 하나 추가해 보기", false),
                    ("데이터소스 창 열어 보기", false),
                    ("보드 둘러보기", true),
                ]))
                .unwrap_or_default(),
            ),
            def("ds3", "basics.system", "내 PC", serde_json::json!({ "interval_ms": 1000, "history": 60 })),
            def(
                "ds4",
                "basics.apps",
                "실행 앱",
                serde_json::json!({ "apps": [
                    { "name": "메모장", "path": if cfg!(windows) { "notepad.exe" } else { "xdg-open" }, "args": "" }
                ] }),
            ),
        ]
    }

    pub fn source(&self, id: &str) -> Option<&DataSourceDef> {
        self.data_sources.iter().find(|d| d.id == id)
    }

    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        let mut ws: Workspace = serde_json::from_str(text).map_err(LoadError::Parse)?;
        if ws.format != WORKSPACE_FORMAT {
            return Err(LoadError::UnknownFormat(ws.format));
        }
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

    /// 임시 파일에 쓰고 바꿔 넣어서, 쓰다가 꺼져도 원래 파일이 남게 한다.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json())?;
        std::fs::rename(&tmp, path)
    }

    /// 빈 프로젝트·보드가 없게 하고, 선택 번호를 범위 안으로 맞춘다.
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
        let name = next_name("프로젝트", self.projects.iter().map(|p| p.name.as_str()));
        self.projects.push(Project {
            name,
            workflows: vec![Board::empty("보드 1")],
            selected_workflow: 0,
        });
        self.selected_project = self.projects.len() - 1;
    }

    pub fn add_workflow(&mut self) {
        let project = &mut self.projects[self.selected_project];
        let name = next_name("보드", project.workflows.iter().map(|b| b.name.as_str()));
        project.workflows.push(Board::empty(name));
        project.selected_workflow = project.workflows.len() - 1;
    }
}

/// "보드 1", "보드 2" … 중 아직 없는 첫 이름.
fn next_name<'a>(prefix: &str, existing: impl Iterator<Item = &'a str> + Clone) -> String {
    (1..)
        .map(|n| format!("{prefix} {n}"))
        .find(|candidate| !existing.clone().any(|e| e == candidate))
        .expect("an unused name exists")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("corathing-ws-test-{}", std::process::id()));
        let path = dir.join("workspace.json");
        let ws = Workspace::sample();
        ws.save(&path).unwrap();
        assert_eq!(Workspace::load(&path).unwrap(), ws);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
