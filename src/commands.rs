use crate::{canvas::*, model::*};

#[derive(Clone, PartialEq)]
struct Snapshot {
    map: Map,
    selected: Option<usize>,
}
pub struct Editor {
    pub map: Map,
    pub selected: Option<usize>,
    pub wire: Option<(usize, P)>,
    before: Option<Snapshot>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    serial: usize,
}
impl Editor {
    pub fn new(map: Map) -> Self {
        Self {
            map,
            selected: None,
            wire: None,
            before: None,
            undo: vec![],
            redo: vec![],
            serial: 0,
        }
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            map: self.map.clone(),
            selected: self.selected,
        }
    }
    fn restore(&mut self, s: Snapshot) {
        self.map = s.map;
        self.selected = s.selected
    }
    pub fn begin(&mut self) {
        self.before = Some(self.snapshot())
    }
    pub fn finish(&mut self, cancel: bool) {
        self.wire = None;
        if let Some(old) = self.before.take() {
            if cancel {
                self.restore(old)
            } else if old.map != self.map {
                if self.undo.len() == 100 {
                    self.undo.remove(0);
                }
                self.undo.push(old);
                self.redo.clear()
            }
        }
    }
    pub fn history(&mut self, redo: bool) {
        let prev = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(prev) = prev {
            let now = self.snapshot();
            if redo {
                self.undo.push(now)
            } else {
                self.redo.push(now)
            }
            self.restore(prev)
        }
    }
    pub fn delete(&mut self) {
        if let Some(i) = self.selected {
            self.begin();
            let id = self.map.nodes.remove(i).id;
            self.map
                .edges
                .retain(|e| e.from.node != id && e.to.node != id);
            self.selected = None;
            self.finish(false)
        }
    }
    pub fn create(&mut self, source: Option<usize>, p: P, screen: bool) {
        self.begin();
        self.serial += 1;
        let i = self.map.nodes.len();
        let (kind, title) = if screen {
            ("screen", "Экран")
        } else {
            ("element", "Элемент")
        };
        let mut y = p.1 - H / 2.;
        let mut rows: Vec<_> = self
            .map
            .nodes
            .iter()
            .filter(|n| (n.x - p.0).abs() < W + 24.)
            .map(|n| n.y)
            .collect();
        rows.sort_by(f32::total_cmp);
        for top in rows {
            if (top - y).abs() < H + 24. {
                y = top + H + 24.;
            }
        }
        self.map.nodes.push(Node {
            id: format!("node-{}", self.serial),
            r#type: kind.into(),
            title: format!("{title} {}", self.serial),
            description: String::new(),
            x: p.0,
            y,
        });
        if let Some(from) = source {
            self.link(from, i)
        }
        self.selected = Some(i);
        self.finish(false)
    }
    // All stage-one links represent containment. Reject duplicates and cycles.
    fn link(&mut self, a: usize, b: usize) {
        let from = &self.map.nodes[a].id;
        let to = &self.map.nodes[b].id;
        if self
            .map
            .edges
            .iter()
            .any(|e| &e.from.node == from && &e.to.node == to)
        {
            return;
        }
        let mut todo = vec![to];
        let mut seen = std::collections::HashSet::new();
        while let Some(id) = todo.pop() {
            if id == from {
                return;
            }
            if seen.insert(id) {
                for e in &self.map.edges {
                    if &e.from.node == id {
                        todo.push(&e.to.node)
                    }
                }
            }
        }
        self.map.edges.push(Edge {
            from: Endpoint {
                node: from.clone(),
                port: "out".into(),
            },
            to: Endpoint {
                node: to.clone(),
                port: "in".into(),
            },
        });
    }
    pub fn connect(&mut self, a: usize, b: usize) {
        self.begin();
        self.link(a, b);
        self.finish(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_card_clears_neighbours() {
        let mut e = Editor::new(demo());
        e.create(Some(0), (300., 180.), false);
        assert!(e.map.nodes[2].y >= e.map.nodes[1].y + H + 24.);
        assert_eq!(e.map.edges[1].from.node, "main");
    }
    #[test]
    fn delete_restores_both_directions() {
        let mut e = Editor::new(demo());
        e.create(Some(1), (800., 75.), false);
        e.selected = Some(1);
        let before = e.snapshot();
        e.delete();
        assert!(e.map.edges.is_empty());
        e.history(false);
        assert!(e.snapshot() == before);
        e.history(true);
        assert_eq!(e.map.nodes.len(), 2);
        assert!(e.map.edges.is_empty())
    }
    #[test]
    fn atomic_add_and_branch() {
        let mut e = Editor::new(demo());
        e.create(Some(0), (400., 400.), false);
        assert_eq!(e.map.edges.len(), 2);
        e.history(false);
        assert!(e.map == demo());
        e.create(None, (0., 0.), true);
        e.history(true);
        assert_eq!(e.map.edges.len(), 1)
    }
    #[test]
    fn drag_is_one_step() {
        let mut e = Editor::new(demo());
        e.begin();
        for x in 1..100 {
            e.map.nodes[0].x = x as f32
        }
        e.finish(false);
        e.history(false);
        assert!(e.map == demo());
        e.begin();
        e.map.nodes[0].y = 30.;
        e.finish(true);
        assert!(e.map == demo());
        e.history(true);
        assert_eq!(e.map.nodes[0].x, 99.)
    }
    #[test]
    fn reject_invalid_links() {
        let mut e = Editor::new(demo());
        e.connect(0, 1);
        e.connect(1, 0);
        e.connect(0, 0);
        assert!(e.undo.is_empty());
        e.create(None, (600., 0.), false);
        e.connect(1, 2);
        e.connect(2, 0);
        assert_eq!(e.map.edges.len(), 2)
    }
}
