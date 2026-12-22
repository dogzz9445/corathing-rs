//! C# 판(WPF) 상태 파일 `cora-organizer-settings.json` 을 새 작업 공간 형식으로 바꾼다.
//!
//! C# 판의 구조 (System.Text.Json 기본값: PascalCase, enum 은 숫자):
//! `Dashboards.Projects[].WorkflowIds` → `Dashboards.Workflows[].WidgetIds` → `Dashboards.Widgets[]`,
//! 데이터소스는 `Dashboards.DataSources[]` (오타 그대로 `CustomSettigns`).
//!
//! - 위치: C# 판은 64px 칸 격자(`DashboardHost._widgetSize`)다. 새 카드는 머리줄이 있어서 64px 로는
//!   작은 위젯이 잘리므로 한 칸을 80px 로 넓혀 비율은 그대로 두고, 카드 사이를 8px 띄운다.
//! - 옮긴 위젯: 메모, 할 일(할 일 데이터소스의 항목), 타이머, 열기(파일·폴더·링크·실행 앱),
//!   토글·슬라이더(사용자 변수 데이터소스의 값).
//! - 아직 없는 위젯은 `csharp.<클래스 이름>` 으로 두고 원래 설정을 `state.csharp` 에 그대로 보관한다.
//!   나중에 그 위젯을 만들면 거기서 읽는다.
//! - 원본 파일은 읽기만 한다.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::board::{Board, Rect, WidgetPlacement};
use crate::workspace::Project;

/// C# 판 격자 한 칸을 새 화면에서 몇 px 로 둘지 (C# 판은 64px).
pub const CSHARP_BLOCK: i32 = 80;
/// 카드 사이 간격 (px).
const GUTTER: u32 = 8;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ImportReport {
    pub projects: usize,
    pub boards: usize,
    pub widgets: usize,
    /// 새 위젯으로 바꾼 수.
    pub converted: usize,
    /// 아직 없는 위젯 종류 (클래스 이름 → 개수).
    pub kept_as_is: Vec<(String, usize)>,
    pub warnings: Vec<String>,
}

impl ImportReport {
    /// 사용자에게 보여 줄 한 줄 요약.
    pub fn summary(&self) -> String {
        let mut line = format!(
            "C# 보드 가져옴: 프로젝트 {}개, 보드 {}개, 위젯 {}개 (바꾼 것 {}개)",
            self.projects, self.boards, self.widgets, self.converted
        );
        if !self.kept_as_is.is_empty() {
            let kinds: Vec<String> = self.kept_as_is.iter().map(|(k, n)| format!("{k} {n}")).collect();
            line.push_str(&format!(" / 아직 없는 위젯은 설정만 보관: {}", kinds.join(", ")));
        }
        line
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn i64_of(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn by_id(list: Option<&Value>) -> HashMap<String, &Value> {
    list.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| Some((str_of(item, "Id")?.to_ascii_lowercase(), item)))
                .collect()
        })
        .unwrap_or_default()
}

fn ids(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect())
        .unwrap_or_default()
}

/// `Corathing.Widgets.Basics.Widgets.Notes.NoteWidgetViewModel` → `NoteWidgetViewModel`
fn short_type(type_name: &str) -> &str {
    type_name.rsplit('.').next().unwrap_or(type_name)
}

/// 데이터소스 찾기 도우미.
struct DataSources<'a> {
    all: HashMap<String, &'a Value>,
}

impl<'a> DataSources<'a> {
    fn settings(&self, id: Option<&str>) -> Option<&'a Value> {
        let ds = self.all.get(&id?.to_ascii_lowercase())?;
        // C# 판의 속성 이름 오타(CustomSettigns)를 그대로 읽는다. 고쳐진 이름도 받는다.
        ds.get("CustomSettigns").or_else(|| ds.get("CustomSettings"))
    }

    fn todo_items(&self, id: Option<&str>) -> Vec<Value> {
        let Some(todos) = self.settings(id).and_then(|s| s.get("ToDos")).and_then(Value::as_array) else {
            return Vec::new();
        };
        todos
            .iter()
            .filter_map(|t| {
                let text = str_of(t, "Job")?.trim();
                if text.is_empty() {
                    return None;
                }
                // TaskType 4 = DONE (문자열로 저장된 경우도 받는다).
                let done_type = matches!(t.get("TaskType"), Some(Value::Number(n)) if n.as_i64() == Some(4))
                    || str_of(t, "TaskType").is_some_and(|s| s.eq_ignore_ascii_case("DONE"));
                let done = t.get("IsDone").and_then(Value::as_bool).unwrap_or(false) || done_type;
                Some(json!({ "text": text, "done": done }))
            })
            .collect()
    }

    /// 사용자 변수 데이터소스에서 포인트(변수 Id)의 정의.
    fn variable(&self, id: Option<&str>, point: Option<&str>) -> Option<&'a Value> {
        let point = point?;
        self.settings(id)?
            .get("Variables")?
            .as_array()?
            .iter()
            .find(|v| str_of(v, "Id") == Some(point))
    }
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// 위젯 하나를 바꾼다. (key, state, 바꿨는지)
fn convert_widget(widget: &Value, core: &Value, data: &DataSources) -> (String, Value, bool) {
    let type_name = str_of(core, "TypeName").unwrap_or("");
    let short = short_type(type_name);
    let custom = widget.get("CustomSettings").cloned().unwrap_or(Value::Null);
    let title = non_empty(str_of(core, "Title"));

    match short {
        // C# 판 메모는 글을 저장하지 않는다(NoteOption 이 비어 있음).
        "NoteWidgetViewModel" => ("basics.memo".into(), json!({ "text": "" }), true),
        "ToDoListWidgetContext" => {
            let items = data.todo_items(str_of(&custom, "ToDoDataSourceId"));
            ("basics.todo".into(), json!({ "items": items }), true)
        }
        // C# 판 타이머도 설정을 저장하지 않는다.
        "TimerWidgetViewModel" => ("basics.timer".into(), json!({ "minutes": 25 }), true),
        "ToggleWidgetContext" => {
            let var = data.variable(str_of(&custom, "DataSourceId"), str_of(&custom, "Point"));
            let on = var.and_then(|v| v.get("Value")).and_then(Value::as_bool).unwrap_or(false);
            let label = non_empty(str_of(&custom, "Label"))
                .or_else(|| var.and_then(|v| non_empty(str_of(v, "Name"))))
                .or(title)
                .unwrap_or_else(|| "토글".into());
            ("basics.toggle".into(), json!({ "label": label, "on": on }), true)
        }
        "SliderWidgetContext" => {
            let var = data.variable(str_of(&custom, "DataSourceId"), str_of(&custom, "Point"));
            let num = |key: &str| {
                custom
                    .get(key)
                    .and_then(Value::as_f64)
                    .or_else(|| var.and_then(|v| v.get(key)).and_then(Value::as_f64))
            };
            let min = num("Minimum").unwrap_or(0.0);
            let max = num("Maximum").unwrap_or(100.0).max(min + 1.0);
            let value = var.and_then(|v| v.get("Value")).and_then(Value::as_f64).unwrap_or(min).clamp(min, max);
            let step = custom.get("Step").and_then(Value::as_f64).filter(|s| *s > 0.0).unwrap_or(1.0);
            let label = non_empty(str_of(&custom, "Label"))
                .or_else(|| var.and_then(|v| non_empty(str_of(v, "Name"))))
                .or(title)
                .unwrap_or_else(|| "값".into());
            ("basics.slider".into(), json!({ "label": label, "value": value, "min": min, "max": max, "step": step }), true)
        }
        "OpenerWidgetContext" => {
            let mut entries = Vec::new();
            let list = |key: &str| -> Vec<String> {
                custom
                    .get(key)
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default()
            };
            // OpenerType(예전 파일은 OpenType): 0 파일, 1 폴더, 2 링크. 지금은 셋을 모두 담는다.
            for (kind, key) in [("file", "Files"), ("folder", "Folders"), ("link", "Links")] {
                for target in list(key) {
                    entries.push(json!({ "kind": kind, "target": target }));
                }
            }
            if let Some(app) = data.settings(str_of(&custom, "ExecutableAppDataSourceId")) {
                if let Some(path) = non_empty(str_of(app, "ExecutableAppPath")) {
                    let args = str_of(app, "CommandLineArguments").unwrap_or("").trim().to_string();
                    entries.push(json!({ "kind": "app", "target": path, "args": args }));
                }
            }
            ("basics.opener".into(), json!({ "entries": entries }), true)
        }
        _ => (
            format!("csharp.{short}"),
            json!({ "csharp": { "TypeName": type_name, "CustomSettings": custom } }),
            false,
        ),
    }
}

/// C# 상태 파일(JSON 글자)을 프로젝트 목록으로 바꾼다.
pub fn import(text: &str) -> Result<(Vec<Project>, ImportReport), String> {
    let text = text.trim_start_matches('\u{feff}');
    let root: Value = serde_json::from_str(text).map_err(|e| format!("JSON 을 읽을 수 없음: {e}"))?;
    let dash = root
        .get("Dashboards")
        .ok_or("Dashboards 항목이 없음 (C# 판 cora-organizer-settings.json 이 맞는지 확인)")?;

    let workflows = by_id(dash.get("Workflows"));
    let widgets = by_id(dash.get("Widgets"));
    let data = DataSources { all: by_id(dash.get("DataSources")) };
    let mut report = ImportReport::default();
    let mut kept: Vec<(String, usize)> = Vec::new();
    let mut projects = Vec::new();

    let project_list = dash.get("Projects").and_then(Value::as_array).cloned().unwrap_or_default();
    for project in &project_list {
        let project_id = str_of(project, "Id").unwrap_or("").to_ascii_lowercase();
        let name = project
            .get("CoreSettings")
            .and_then(|c| non_empty(str_of(c, "Name")))
            .unwrap_or_else(|| "가져온 프로젝트".into());
        let selected_id = str_of(project, "SelectedWorkflowId").map(str::to_ascii_lowercase);

        let mut boards = Vec::new();
        let mut selected_workflow = 0;
        for workflow_id in ids(project, "WorkflowIds") {
            let Some(workflow) = workflows.get(&workflow_id) else {
                report.warnings.push(format!("프로젝트 '{name}' 의 보드 {workflow_id} 가 파일에 없음"));
                continue;
            };
            if selected_id.as_deref() == Some(workflow_id.as_str()) {
                selected_workflow = boards.len();
            }
            let board_name = workflow
                .get("CoreSettings")
                .and_then(|c| non_empty(str_of(c, "Name")))
                .unwrap_or_else(|| format!("보드 {}", boards.len() + 1));
            let mut board = Board::empty(board_name);
            for widget_id in ids(workflow, "WidgetIds") {
                let Some(widget) = widgets.get(&widget_id) else {
                    report.warnings.push(format!("보드 '{}' 의 위젯 {widget_id} 가 파일에 없음", board.name));
                    continue;
                };
                let core = widget.get("CoreSettings").cloned().unwrap_or(Value::Null);
                let (key, state, converted) = convert_widget(widget, &core, &data);
                if converted {
                    report.converted += 1;
                } else {
                    match kept.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, n)) => *n += 1,
                        None => kept.push((key.clone(), 1)),
                    }
                }
                let col = i64_of(&core, "ColumnIndex").max(0) as i32;
                let row = i64_of(&core, "RowIndex").max(0) as i32;
                let w = i64_of(&core, "ColumnSpan").max(1) as u32;
                let h = i64_of(&core, "RowSpan").max(1) as u32;
                let rect = Rect::new(
                    col * CSHARP_BLOCK,
                    row * CSHARP_BLOCK,
                    (w * CSHARP_BLOCK as u32).saturating_sub(GUTTER),
                    (h * CSHARP_BLOCK as u32).saturating_sub(GUTTER),
                );
                board.widgets.push(WidgetPlacement {
                    widget: key,
                    rect: rect.normalized(1),
                    title: non_empty(str_of(&core, "Title")),
                    state,
                    locked: false,
                    hidden: false,
                });
                report.widgets += 1;
            }
            boards.push(board);
            report.boards += 1;
        }
        if boards.is_empty() {
            boards.push(Board::empty("보드 1"));
        }
        projects.push(Project {
            name,
            workflows: boards,
            selected_workflow,
            imported_from: Some(format!("csharp:{project_id}")),
        });
        report.projects += 1;
    }

    report.kept_as_is = kept;
    Ok((projects, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;

    const SAMPLE: &str = include_str!("../tests/data/cora-organizer-settings.sample.json");

    fn sample() -> (Vec<Project>, ImportReport) {
        import(SAMPLE).expect("sample imports")
    }

    #[test]
    fn keeps_project_and_board_structure() {
        let (projects, report) = sample();
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0].name, "일상");
        let names: Vec<_> = projects[0].workflows.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, vec!["보드", "제어"]);
        // SelectedWorkflowId 는 두 번째 보드
        assert_eq!(projects[0].selected_workflow, 1);
        // 보드가 없는 프로젝트에는 빈 보드 하나
        assert_eq!(projects[1].workflows.len(), 1);
        assert_eq!(report.projects, 2);
        assert_eq!(report.boards, 2);
        // 없는 보드·위젯 참조는 경고로
        assert_eq!(report.warnings.len(), 2);
        assert_eq!(report.widgets, 6);
    }

    #[test]
    fn converts_grid_cells_to_pixels() {
        let (projects, _) = sample();
        let todo = &projects[0].workflows[0].widgets[1];
        assert_eq!(todo.widget, "basics.todo");
        // ColumnIndex 4, RowIndex 0, ColumnSpan 4, RowSpan 4 → 80px 칸, 8px 간격
        assert_eq!(todo.rect, Rect::new(320, 0, 312, 312));
        assert_eq!(todo.title.as_deref(), Some("오늘 할 일"));
    }

    #[test]
    fn reads_todo_items_from_data_source() {
        let (projects, _) = sample();
        let state = &projects[0].workflows[0].widgets[1].state;
        assert_eq!(
            state["items"],
            json!([
                { "text": "보고서 쓰기", "done": false },
                { "text": "메일 확인", "done": true },
                { "text": "회의", "done": true }
            ])
        );
    }

    #[test]
    fn reads_toggle_and_slider_values_from_variables() {
        let (projects, _) = sample();
        let control = &projects[0].workflows[1];
        assert_eq!(control.widgets[0].widget, "basics.toggle");
        assert_eq!(control.widgets[0].state, json!({ "label": "조명", "on": true }));
        assert_eq!(control.widgets[1].widget, "basics.slider");
        assert_eq!(
            control.widgets[1].state,
            json!({ "label": "밝기", "value": 40.0, "min": 0.0, "max": 80.0, "step": 1.0 })
        );
    }

    #[test]
    fn converts_opener_entries() {
        let (projects, _) = sample();
        let opener = &projects[0].workflows[0].widgets[2];
        assert_eq!(opener.widget, "basics.opener");
        assert_eq!(
            opener.state["entries"],
            json!([
                { "kind": "folder", "target": "C:\\Users\\me\\Documents" },
                { "kind": "link", "target": "https://corathing.com" },
                { "kind": "app", "target": "C:\\Windows\\notepad.exe", "args": "memo.txt" }
            ])
        );
    }

    #[test]
    fn keeps_unknown_widgets_with_original_settings() {
        let (projects, report) = sample();
        let calendar = &projects[0].workflows[0].widgets[3];
        assert_eq!(calendar.widget, "csharp.CalendarWidgetViewModel");
        assert_eq!(calendar.state["csharp"]["CustomSettings"]["FirstDay"], json!(1));
        assert_eq!(report.kept_as_is, vec![("csharp.CalendarWidgetViewModel".to_string(), 1)]);
        assert_eq!(report.converted, 5);
        assert_eq!(report.widgets, 6);
    }

    #[test]
    fn importing_twice_does_not_duplicate() {
        let mut ws = Workspace::sample();
        let before = ws.projects.len();
        let (projects, _) = sample();
        assert_eq!(ws.merge_imported(projects.clone()), (2, vec![]));
        assert_eq!(ws.selected_project, before);
        let (added, skipped) = ws.merge_imported(projects);
        assert_eq!(added, 0);
        assert_eq!(skipped.len(), 2);
        assert_eq!(ws.projects.len(), before + 2);
    }

    #[test]
    fn imported_workspace_round_trips() {
        let mut ws = Workspace::sample();
        ws.merge_imported(sample().0);
        assert_eq!(Workspace::from_json(&ws.to_json()).unwrap(), ws);
    }

    #[test]
    fn rejects_other_files() {
        assert!(import("{}").is_err());
        assert!(import("not json").is_err());
    }
}
