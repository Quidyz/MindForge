use serde::Deserialize;
#[derive(Deserialize, Clone, PartialEq)]
pub struct Map {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
#[derive(Deserialize, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub r#type: String,
    pub title: String,
    pub description: String,
    pub x: f32,
    pub y: f32,
}
#[derive(Deserialize, Clone, PartialEq)]
pub struct Edge {
    pub from: Endpoint,
    pub to: Endpoint,
}
#[derive(Deserialize, Clone, PartialEq)]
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
