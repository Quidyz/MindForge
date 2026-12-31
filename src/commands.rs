mod layout;
use crate::{canvas::*, model::*};
pub use layout::Layout;
mod group;
pub use group::{Clip, StyleChange};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq)]
struct Snapshot {
    group: BTreeSet<usize>,
    edge: Option<usize>,
    map: Map,
    selected: Option<usize>,
}
pub struct Editor {
    pub styling: bool,
    pub scroll: usize,
    pub hover: Option<Tool>,
    pub group: BTreeSet<usize>,
    pub marquee: Option<(P, P)>,
    pub minimap: bool,
    pub snap: bool,
    pub no_match: bool,
    pub edge: Option<usize>,
    pub map: Map,
    pub selected: Option<usize>,
    pub wire: Option<(usize, &'static str, P)>,
    before: Option<Snapshot>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    serial: usize,
    pub revision: u64,
}
impl Editor {
    pub fn inspector(&self) -> Option<usize> {
        if self.styling {
            self.first_selected()
        } else {
            self.selected
        }
    }

    pub fn available(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }

    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
    pub fn new(map: Map) -> Self {
        Self {
            styling: false,
            scroll: 0,
            hover: None,
            map,
            group: BTreeSet::new(),
            marquee: None,
            minimap: true,
            snap: false,
            selected: None,
            edge: None,
            no_match: false,
            wire: None,
            before: None,
            undo: vec![],
            redo: vec![],
            serial: 0,
            revision: 0,
        }
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            group: self.group.clone(),
            map: self.map.clone(),
            selected: self.selected,
            edge: self.edge,
        }
    }
    fn restore(&mut self, s: Snapshot) {
        self.group = s.group;
        self.map = s.map;
        self.edge = s.edge;
        self.selected = s.selected
    }
    pub fn begin(&mut self) {
        self.before = Some(self.snapshot())
    }
    pub fn finish(&mut self, cancel: bool) {
        self.marquee = None;
        self.wire = None;
        if let Some(old) = self.before.take() {
            if cancel {
                self.restore(old)
            } else if old.map != self.map {
                self.revision += 1;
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
            self.revision += 1;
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
        if !self.group.is_empty() {
            self.remove_group();
            return;
        }
        if let Some(i) = self.edge {
            self.begin();
            self.map.edges.remove(i);
            self.edge = None;
            self.finish(false);
            return;
        }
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
    pub fn create(&mut self, source: Option<(usize, &str)>, p: P, kind_index: usize) {
        self.insert(source, p, kind_index, None)
    }
    pub fn duplicate(&mut self) {
        if !self.group.is_empty()
            && let Some(c) = self.copy()
        {
            self.paste(&c, None);
            return;
        }
        let Some(i) = self.selected else { return };
        let n = self.map.nodes[i].clone();
        let Some(kind) = KINDS.iter().position(|k| k.0 == n.r#type) else {
            return;
        };
        self.insert(None, (n.x, n.y + H * 1.5 + 24.), kind, Some(n))
    }
    fn insert(
        &mut self,
        source: Option<(usize, &str)>,
        p: P,
        kind_index: usize,
        copy: Option<Node>,
    ) {
        self.begin();
        self.edge = None;
        self.group.clear();
        self.serial += 1;
        while self
            .map
            .nodes
            .iter()
            .any(|n| n.id == format!("node-{}", self.serial))
        {
            self.serial += 1;
        }
        let i = self.map.nodes.len();
        let (kind, title) = KINDS[kind_index];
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
            appearance: Default::default(),
            properties: Default::default(),
            x: p.0,
            y,
        });
        if let Some(n) = copy {
            let new = &mut self.map.nodes[i];
            new.title = format!("{} — копия", n.title);
            new.description = n.description;
            new.properties = n.properties;
            new.appearance = n.appearance;
        }
        if let Some((from, key)) = source {
            self.link(from, key, i)
        }
        self.selected = Some(i);
        self.finish(false)
    }
    pub fn edit(&mut self, i: usize, value: String) {
        let Some(index) = self.selected else { return };
        if i == 0 && value.trim().is_empty() {
            return;
        }
        self.begin();
        let n = &mut self.map.nodes[index];
        match i {
            0 => n.title = value,
            1 => n.description = value,
            _ => {
                let key = FIELDS[i].0;
                if value.is_empty() {
                    n.properties.remove(key);
                } else {
                    n.properties.insert(key.into(), value.into());
                }
            }
        }
        self.finish(false)
    }
    fn link(&mut self, a: usize, key: &str, b: usize) {
        let src = &self.map.nodes[a];
        if a == b || key == "in" || !src.ports().contains(&key) {
            return;
        }
        let relation = src.relation(&self.map.nodes[b]);
        let from = &src.id;
        let to = &self.map.nodes[b].id;
        if self
            .map
            .edges
            .iter()
            .any(|e| &e.from.node == from && e.from.port == key && &e.to.node == to)
        {
            return;
        }
        let mut todo = vec![to];
        let mut seen = std::collections::HashSet::new();
        while relation == "contains"
            && let Some(id) = todo.pop()
        {
            if id == from {
                return;
            }
            if seen.insert(id) {
                for e in &self.map.edges {
                    if e.r#type == "contains" && &e.from.node == id {
                        todo.push(&e.to.node)
                    }
                }
            }
        }
        let id = (self.map.edges.len() + 1..)
            .map(|i| format!("edge-{i}"))
            .find(|id| !self.map.edges.iter().any(|e| e.id == *id))
            .unwrap();
        self.map.edges.push(Edge {
            id,
            r#type: relation.into(),
            from: Endpoint {
                node: from.clone(),
                port: key.into(),
            },
            to: Endpoint {
                node: to.clone(),
                port: "in".into(),
            },
        });
    }
    pub fn connect(&mut self, a: usize, key: &str, b: usize) {
        self.begin();
        self.link(a, key, b);
        self.finish(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnect_and_duplicate() {
        let mut e = Editor::new(demo());
        e.edge = Some(0);
        e.delete();
        assert!(e.map.edges.is_empty());
        assert_eq!(e.map.nodes.len(), 2);
        e.history(false);
        assert!(e.map == demo());
        assert_eq!(e.edge, Some(0));
        e.edge = None;
        e.selected = Some(1);
        e.duplicate();
        assert_eq!(e.map.nodes[2].properties, e.map.nodes[1].properties);
        assert_ne!(e.map.nodes[2].id, e.map.nodes[1].id);
        assert_eq!(e.map.edges.len(), 1);
        e.history(false);
        assert!(e.map == demo());
    }
    #[test]
    fn calculator_branches_and_return() {
        let mut e = Editor::new(demo());
        e.create(Some((1, "out")), (720., 0.), 3);
        e.edit(0, "Нажатие".into());
        assert_eq!(e.map.edges[1].r#type, "triggers");
        e.create(Some((2, "out")), (1050., 0.), 4);
        e.edit(0, "Цена больше нуля?".into());
        let camera = Camera {
            z: 1.,
            offset: (0., 0.),
        };
        for (key, name) in [("yes", "Показать итог"), ("no", "Подсветить поле")]
        {
            let p = port(&e.map.nodes[3], key);
            assert_eq!(hit(&e.map, &camera, (2000., 900.), p), Hit::Port(3, key));
            assert!(!e.map.missing(&e.map.nodes[3]).is_empty());
            e.create(Some((3, key)), (1400., 0.), 5);
            e.edit(0, name.into());
        }
        assert_eq!(e.map.missing(&e.map.nodes[3]), "");
        e.connect(4, "out", 0);
        assert_eq!(e.map.edges.len(), 6);
        assert!(e.map.edges[2..].iter().all(|edge| edge.r#type == "flow"));
        e.delete();
        assert_eq!(e.map.missing(&e.map.nodes[3]), "Нет связи: Нет");
        e.history(false);
        assert_eq!(e.map.missing(&e.map.nodes[3]), "");
    }
    #[test]
    fn properties_are_undoable() {
        let mut e = Editor::new(demo());
        e.selected = Some(1);
        assert_eq!(e.map.nodes[1].field(2), "button");
        for (i, v) in [(3, "price * 2"), (4, "₽"), (5, "42"), (6, "Как округлять?")] {
            e.edit(i, v.into());
            assert_eq!(e.map.nodes[1].field(i), v);
        }
        e.history(false);
        assert_eq!(e.map.nodes[1].field(6), "");
        assert_eq!(e.map.nodes[1].field(5), "42");
    }
    #[test]
    fn new_card_clears_neighbours() {
        let mut e = Editor::new(demo());
        e.create(Some((0, "out")), (300., 180.), 0);
        assert!(e.map.nodes[2].y >= e.map.nodes[1].y + H + 24.);
        assert_eq!(e.map.edges[1].from.node, "main");
    }
    #[test]
    fn delete_restores_both_directions() {
        let mut e = Editor::new(demo());
        e.create(Some((1, "out")), (800., 75.), 0);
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
        e.create(Some((0, "out")), (400., 400.), 0);
        assert_eq!(e.map.edges.len(), 2);
        e.history(false);
        assert!(e.map == demo());
        e.create(None, (0., 0.), 1);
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
        e.connect(0, "out", 1);
        e.connect(1, "out", 0);
        e.connect(0, "out", 0);
        assert!(e.undo.is_empty());
        e.create(None, (600., 0.), 0);
        e.connect(1, "out", 2);
        e.connect(2, "out", 0);
        assert_eq!(e.map.edges.len(), 2)
    }
}
