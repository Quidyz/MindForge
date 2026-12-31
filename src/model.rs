use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub version: u32,
    pub name: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    #[serde(default, skip_serializing_if = "Appearance::is_default")]
    pub appearance: Appearance,
    pub id: String,
    pub r#type: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub properties: serde_json::Map<String, serde_json::Value>,
    pub x: f32,
    pub y: f32,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub id: String,
    pub r#type: String,
    pub from: Endpoint,
    pub to: Endpoint,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub node: String,
    pub port: String,
}
pub fn demo() -> Map {
    serde_json::from_str(include_str!("../example.mindforge.json")).expect("demo JSON")
}
#[test]
fn scene() {
    let m = demo();
    assert_eq!(m.nodes.len(), 2);
    assert_eq!(m.nodes[0].title, "Главная");
    assert_eq!(m.edges[0].to.node, m.nodes[1].id);
}

pub const KINDS: [(&str, &str); 9] = [
    ("element", "Элемент"),
    ("screen", "Экран"),
    ("project", "Проект"),
    ("event", "Событие"),
    ("condition", "Условие"),
    ("action", "Действие"),
    ("data", "Данные"),
    ("note", "Заметка"),
    ("question", "Вопрос"),
];
pub const FIELDS: [(&str, &str); 7] = [
    ("title", "Название"),
    ("description", "Описание"),
    ("control", "Тип элемента"),
    ("formula", "Формула"),
    ("currency", "Валюта"),
    ("example", "Пример результата"),
    ("question", "Открытый вопрос"),
];
impl Node {
    pub fn field(&self, i: usize) -> &str {
        match i {
            0 => &self.title,
            1 => &self.description,
            _ => self
                .properties
                .get(FIELDS[i].0)
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        }
    }
    pub fn ports(&self) -> &'static [&'static str] {
        if self.r#type == "condition" {
            &["in", "yes", "no"]
        } else {
            &["in", "out"]
        }
    }
    pub fn relation(&self, target: &Node) -> &'static str {
        match (self.r#type.as_str(), target.r#type.as_str()) {
            ("note" | "question", _) | (_, "note" | "question") => "comment",
            ("data", _) | (_, "data") => "data",
            ("event" | "condition" | "action", _) => "flow",
            (_, "event") => "triggers",
            (_, "action" | "condition") => "flow",
            _ => "contains",
        }
    }
}
impl Map {
    pub fn missing(&self, n: &Node) -> &'static str {
        if n.r#type != "condition" {
            return "";
        }
        let has = |p: &str| {
            self.edges
                .iter()
                .any(|e| e.from.node == n.id && e.from.port == p)
        };
        match (has("yes"), has("no")) {
            (true, true) => "",
            (true, false) => "Нет связи: Нет",
            (false, true) => "Нет связи: Да",
            _ => "Нет связей: Да и Нет",
        }
    }
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub tint: Tint,
    pub icon: Icon,
    pub compact: bool,
    pub folded: bool,
    pub group: String,
}
impl Appearance {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}
#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum Tint {
    #[default]
    Auto,
    Mint,
    Gold,
    Rose,
    Blue,
}
#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum Icon {
    #[default]
    None,
    Star,
    Flag,
    Check,
    Diamond,
}
