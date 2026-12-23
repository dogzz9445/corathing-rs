//! 할 일 데이터소스 (C# 판 ToDoDataSource). 여러 할 일 위젯이 같은 목록을 본다.

use serde::{Deserialize, Serialize};

use crate::field::Field;
use crate::live::{Texts, CollectionInfo, Item, PointInfo, Value, ValueKind, actions};

pub const COLLECTION: &str = "items";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Todos {
    #[serde(default)]
    pub items: Vec<Todo>,
    #[serde(default)]
    next: u64,
}

impl Todos {
    pub fn from_texts(texts: &[(&str, bool)]) -> Self {
        let mut t = Todos::default();
        for (text, done) in texts {
            let id = t.new_id();
            t.items.push(Todo { id, text: text.to_string(), done: *done });
        }
        t
    }

    fn new_id(&mut self) -> String {
        loop {
            self.next += 1;
            let id = format!("t{}", self.next);
            if !self.items.iter().any(|i| i.id == id) {
                return id;
            }
        }
    }

    pub fn remaining(&self) -> usize {
        self.items.iter().filter(|i| !i.done).count()
    }

    pub fn points() -> Vec<PointInfo> {
        vec![
            PointInfo::new("count", "전체", ValueKind::Number),
            PointInfo::new("remaining", "남은 일", ValueKind::Number),
        ]
    }

    pub fn values(&self) -> [(&'static str, Value); 2] {
        [("count", Value::Number(self.items.len() as f64)), ("remaining", Value::Number(self.remaining() as f64))]
    }

    pub fn collection() -> CollectionInfo {
        CollectionInfo {
            id: COLLECTION.into(),
            name: "할 일".into(),
            fields: vec![Field::text("text", "할 일"), Field::boolean("done", "끝남")],
            item_actions: vec![actions::TOGGLE.into()],
            editable: true,
        }
    }

    pub fn items_view(&self) -> Vec<Item> {
        self.items
            .iter()
            .map(|t| Item {
                id: t.id.clone(),
                title: t.text.clone(),
                subtitle: None,
                fields: [("text".to_string(), t.text.clone()), ("done".to_string(), t.done.to_string())].into(),
                active: t.done,
            })
            .collect()
    }

    pub fn add(&mut self, args: &Texts) -> Result<String, String> {
        let text = args.get("text").map(|s| s.trim().to_string()).unwrap_or_default();
        if text.is_empty() {
            return Err("할 일 내용이 비었어요".into());
        }
        let done = args.get("done").is_some_and(|d| d == "true");
        let id = self.new_id();
        self.items.push(Todo { id: id.clone(), text, done });
        Ok(id)
    }

    pub fn update(&mut self, args: &Texts) -> Result<(), String> {
        let id = args.get(actions::ITEM).cloned().unwrap_or_default();
        let item = self.items.iter_mut().find(|i| i.id == id).ok_or_else(|| format!("할 일 '{id}' 가 없어요"))?;
        if let Some(text) = args.get("text").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            item.text = text.to_string();
        }
        if let Some(done) = args.get("done") {
            item.done = done == "true";
        }
        Ok(())
    }

    pub fn toggle(&mut self, id: &str) -> Result<bool, String> {
        let item = self.items.iter_mut().find(|i| i.id == id).ok_or_else(|| format!("할 일 '{id}' 가 없어요"))?;
        item.done = !item.done;
        Ok(item.done)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        before != self.items.len()
    }

    /// 끝난 일을 모두 지운다.
    pub fn clear_done(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|i| !i.done);
        before - self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
use crate::live::{args, texts};

    #[test]
    fn add_toggle_remove_and_counts() {
        let mut t = Todos::from_texts(&[("a", false), ("b", true)]);
        assert_eq!(t.remaining(), 1);
        let id = t.add(&texts(&args(&[("text", " c ")]))).unwrap();
        assert!(t.add(&texts(&args(&[("text", "  ")]))).is_err());
        assert_eq!(t.toggle(&id), Ok(true));
        t.update(&texts(&args(&[("item", &id), ("text", "cc"), ("done", "false")]))).unwrap();
        assert_eq!(t.items[2].text, "cc");
        assert_eq!(t.values()[1].1, Value::Number(2.0));
        assert_eq!(t.clear_done(), 1);
        assert!(t.remove(&id));
        assert_eq!(t.items.len(), 1);
    }

    #[test]
    fn ids_stay_unique_after_reload() {
        let t = Todos::from_texts(&[("a", false)]);
        let mut loaded: Todos = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        let id = loaded.add(&texts(&args(&[("text", "b")]))).unwrap();
        assert_ne!(id, loaded.items[0].id);
    }
}
