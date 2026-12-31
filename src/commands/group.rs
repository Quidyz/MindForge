use super::*;
use std::collections::{BTreeSet, HashMap, HashSet};

pub struct Clip {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}
impl Editor {
    pub fn includes(&self, i: usize) -> bool {
        self.selected == Some(i) || self.group.contains(&i)
    }
    pub fn select(&mut self, mut set: BTreeSet<usize>) {
        self.edge = None;
        self.selected = if set.len() == 1 {
            set.pop_first()
        } else {
            None
        };
        self.group = set;
    }
    pub fn toggle(&mut self, i: usize) {
        let mut set = std::mem::take(&mut self.group);
        set.extend(self.selected);
        if !set.remove(&i) {
            set.insert(i);
        }
        self.select(set)
    }
    pub fn box_select(&mut self, a: P, b: P) {
        self.select(
            self.map
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    n.x <= a.0.max(b.0)
                        && n.x + W >= a.0.min(b.0)
                        && n.y <= a.1.max(b.1)
                        && n.y + n.height() >= a.1.min(b.1)
                })
                .map(|(i, _)| i)
                .collect(),
        )
    }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        for i in self.group.iter().copied().chain(self.selected) {
            let n = &mut self.map.nodes[i];
            n.x += dx;
            n.y += dy;
        }
    }
    pub fn snap_drag(&mut self, i: usize) {
        let Some(start) = &self.before else { return };
        let n = &self.map.nodes[i];
        let old = &start.map.nodes[i];
        if n.x != old.x || n.y != old.y {
            let shift = |v: f32| (v / 24.).round() * 24. - v;
            self.translate(shift(n.x), shift(n.y))
        }
    }
    pub fn copy(&self) -> Option<Clip> {
        let nodes: Vec<_> = self
            .group
            .iter()
            .copied()
            .chain(self.selected)
            .map(|i| self.map.nodes[i].clone())
            .collect();
        if nodes.is_empty() {
            return None;
        }
        let ids: HashSet<_> = nodes.iter().map(|n| &n.id).collect();
        let edges = self
            .map
            .edges
            .iter()
            .filter(|e| ids.contains(&e.from.node) && ids.contains(&e.to.node))
            .cloned()
            .collect();
        Some(Clip { nodes, edges })
    }
    pub fn paste(&mut self, clip: &Clip, center: Option<P>) {
        self.begin();
        let start = self.map.nodes.len();
        let mut ids: HashSet<_> = self.map.nodes.iter().map(|n| n.id.clone()).collect();
        let mut remap = HashMap::new();
        let mut left = f32::INFINITY;
        let mut top = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for n in &clip.nodes {
            left = left.min(n.x);
            right = right.max(n.x + W);
            top = top.min(n.y);
            bottom = bottom.max(n.y + n.height())
        }
        let (mut dx, mut dy) = center.map_or((0., bottom - top + 24.), |(x, y)| {
            (x - (left + right) / 2., y - (top + bottom) / 2.)
        });
        if self.snap {
            dx = ((left + dx) / 24.).round() * 24. - left;
            dy = ((top + dy) / 24.).round() * 24. - top;
        }
        // Move the entire bounding box below collisions without distorting its layout.
        let mut rows: Vec<_> = self
            .map
            .nodes
            .iter()
            .filter(|n| n.x + W + 24. > left + dx && n.x < right + dx + 24.)
            .map(|n| n.y)
            .collect();
        rows.sort_by(f32::total_cmp);
        for y in rows {
            if top + dy < y + H + 24. && bottom + dy + 24. > y {
                let next = y + H + 24.;
                dy = if self.snap {
                    (next / 24.).ceil() * 24.
                } else {
                    next
                } - top
            }
        }
        for mut n in clip.nodes.iter().cloned() {
            let id = loop {
                self.serial += 1;
                let id = format!("node-{}", self.serial);
                if ids.insert(id.clone()) {
                    break id;
                }
            };
            remap.insert(n.id, id.clone());
            n.id = id;
            n.x += dx;
            n.y += dy;
            self.map.nodes.push(n);
        }
        let mut edges: HashSet<_> = self.map.edges.iter().map(|e| e.id.clone()).collect();
        let mut serial = edges.len();
        for mut e in clip.edges.iter().cloned() {
            loop {
                serial += 1;
                e.id = format!("edge-{serial}");
                if edges.insert(e.id.clone()) {
                    break;
                }
            }
            e.from.node = remap[&e.from.node].clone();
            e.to.node = remap[&e.to.node].clone();
            self.map.edges.push(e);
        }
        self.select((start..self.map.nodes.len()).collect());
        self.finish(false)
    }
    pub(super) fn remove_group(&mut self) {
        self.begin();
        let ids: HashSet<_> = self
            .group
            .iter()
            .map(|&i| self.map.nodes[i].id.clone())
            .collect();
        self.map.nodes.retain(|n| !ids.contains(&n.id));
        self.map
            .edges
            .retain(|e| !ids.contains(&e.from.node) && !ids.contains(&e.to.node));
        self.group.clear();
        self.finish(false)
    }
}
#[test]
fn group_history() {
    let mut e = Editor::new(demo());
    e.box_select((700., 400.), (-10., -10.));
    assert_eq!(e.group.len(), 2);
    e.begin();
    e.translate(31., -22.);
    e.snap_drag(0);
    e.finish(false);
    assert_eq!(e.map.nodes[0].x, 24.);
    assert_eq!(e.map.nodes[1].y, 66.);
    e.history(false);
    assert!(e.map == demo());
    let clip = e.copy().unwrap();
    e.paste(&clip, None);
    assert_eq!(e.map.edges.len(), 2);
    assert_eq!(e.map.edges[1].from.node, e.map.nodes[2].id);
    assert_eq!(e.map.edges[1].to.node, e.map.nodes[3].id);
    e.delete();
    assert!(e.map == demo());
    e.history(false);
    assert_eq!(e.group.len(), 2);
    e.history(false);
    assert!(e.map == demo());
}
#[test]
fn internal_only() {
    let mut e = crate::showcase::calculator(false);
    e.toggle(4);
    e.toggle(5);
    let c = e.copy().unwrap();
    assert_eq!(c.edges.len(), 1);
    assert_eq!(c.edges[0].from.port, "yes");
    e.paste(&c, Some((300., 300.)));
    e.paste(&c, Some((300., 300.)));
    crate::storage::encode(&e.map).unwrap();
    e.toggle(12);
    assert_eq!(e.selected, Some(13));
}

pub enum StyleChange {
    SetTint(Tint),
    SetIcon(Icon),
    Color,
    Symbol,
    Compact,
    Fold,
    Group(String),
    Reset,
}
impl Editor {
    pub fn first_selected(&self) -> Option<usize> {
        self.selected.or_else(|| self.group.first().copied())
    }
    pub fn select_named(&mut self) {
        let Some(i) = self.first_selected() else {
            return;
        };
        let name = &self.map.nodes[i].appearance.group;
        if !name.is_empty() {
            self.select(
                self.map
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.appearance.group == *name)
                    .map(|(i, _)| i)
                    .collect(),
            )
        }
    }
    pub fn style(&mut self, change: StyleChange) {
        let Some(i) = self.first_selected() else {
            return;
        };
        self.begin();
        let base = self.map.nodes[i].appearance.clone();
        for j in self.group.iter().copied().chain(self.selected) {
            let a = &mut self.map.nodes[j].appearance;
            match &change {
                StyleChange::SetTint(t) => a.tint = *t,
                StyleChange::SetIcon(i) => a.icon = *i,
                StyleChange::Color => {
                    a.tint = match base.tint {
                        Tint::Auto => Tint::Mint,
                        Tint::Mint => Tint::Gold,
                        Tint::Gold => Tint::Rose,
                        Tint::Rose => Tint::Blue,
                        Tint::Blue => Tint::Auto,
                    }
                }
                StyleChange::Symbol => {
                    a.icon = match base.icon {
                        Icon::None => Icon::Star,
                        Icon::Star => Icon::Flag,
                        Icon::Flag => Icon::Check,
                        Icon::Check => Icon::Diamond,
                        Icon::Diamond => Icon::None,
                    }
                }
                StyleChange::Compact => a.compact = !base.compact,
                StyleChange::Fold => a.folded = !base.folded,
                StyleChange::Group(name) => a.group = name.trim().to_owned(),
                StyleChange::Reset => {
                    *a = Appearance {
                        group: std::mem::take(&mut a.group),
                        ..Default::default()
                    }
                }
            }
        }
        self.finish(false)
    }
}
#[test]
fn appearance_roundtrip_and_group_history() {
    let mut e = Editor::new(demo());
    assert!(
        !serde_json::to_string(&e.map)
            .unwrap()
            .contains("appearance")
    );
    e.select([0, 1].into());
    e.style(StyleChange::Group(" Раздел ".into()));
    e.style(StyleChange::Color);
    e.style(StyleChange::Symbol);
    e.style(StyleChange::Compact);
    e.style(StyleChange::Fold);
    let saved = serde_json::to_string(&e.map).unwrap();
    assert!(serde_json::from_str::<Map>(&saved).unwrap() == e.map);
    e.history(false);
    assert!(
        e.map
            .nodes
            .iter()
            .all(|n| !n.appearance.folded && n.appearance.compact)
    );
    e.history(true);
    e.select([1].into());
    e.select_named();
    assert_eq!(e.group.len(), 2);
    e.style(StyleChange::Reset);
    assert!(
        e.map
            .nodes
            .iter()
            .all(|n| n.appearance.group == "Раздел" && !n.appearance.folded)
    );
}
