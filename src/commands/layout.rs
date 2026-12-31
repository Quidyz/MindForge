use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq)]
pub enum Layout {
    Graph,
    Row,
    Column,
}
const X: f32 = 360.;
const Y: f32 = 216.;

impl Editor {
    pub fn arrange(&mut self, mode: Layout) {
        let mut ids: Vec<_> = if mode == Layout::Graph {
            (0..self.map.nodes.len()).collect()
        } else {
            self.group.iter().copied().collect()
        };
        if ids.len() < 2 {
            return;
        }
        self.begin();
        let nodes = &self.map.nodes;
        let mut x = ids
            .iter()
            .map(|&i| nodes[i].x)
            .fold(f32::INFINITY, f32::min);
        let mut y = ids
            .iter()
            .map(|&i| nodes[i].y)
            .fold(f32::INFINITY, f32::min);
        if self.snap {
            x = (x / 24.).round() * 24.;
            y = (y / 24.).round() * 24.
        }
        if mode == Layout::Graph {
            let positions = layers(&self.map);
            for (n, (col, row)) in self.map.nodes.iter_mut().zip(positions) {
                n.x = x + col as f32 * X;
                n.y = y + row as f32 * Y;
            }
        } else {
            let axis = |i: usize| {
                if mode == Layout::Row {
                    nodes[i].x
                } else {
                    nodes[i].y
                }
            };
            ids.sort_by(|&a, &b| axis(a).total_cmp(&axis(b)));
            let mut slots: Vec<_> = nodes
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.group.contains(i))
                .map(|(_, n)| (n.x, n.y))
                .collect();
            slots.sort_by(|a, b| {
                if mode == Layout::Row {
                    a.0.total_cmp(&b.0)
                } else {
                    a.1.total_cmp(&b.1)
                }
            });
            let mut obstacles = slots.into_iter().peekable();
            for i in ids {
                while let Some(&(ox, oy)) = obstacles.peek() {
                    if (mode == Layout::Row && ox >= x + W + 24.)
                        || (mode == Layout::Column && oy >= y + H + 24.)
                    {
                        break;
                    }
                    if (x - ox).abs() < W + 24. && (y - oy).abs() < H + 24. {
                        if mode == Layout::Row {
                            x = ox + W + 24.;
                            if self.snap {
                                x = (x / 24.).ceil() * 24.
                            }
                        } else {
                            y = oy + H + 24.;
                            if self.snap {
                                y = (y / 24.).ceil() * 24.
                            }
                        }
                    }
                    obstacles.next();
                }
                let n = &mut self.map.nodes[i];
                n.x = x;
                n.y = y;
                if mode == Layout::Row { x += X } else { y += Y }
            }
        }
        self.finish(false)
    }
}

// Longest forward path per layer. When a cycle stalls the queue, pick the
// earliest remaining node and treat edges back to processed nodes as returns.
fn layers(map: &Map) -> Vec<(usize, usize)> {
    let count = map.nodes.len();
    let index: HashMap<_, _> = map
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    let mut next = vec![vec![]; count];
    let mut incoming = vec![0usize; count];
    for e in &map.edges {
        let (a, b) = (index[&e.from.node], index[&e.to.node]);
        next[a].push((e.from.port == "no", b));
        incoming[b] += 1;
    }
    let mut queue = VecDeque::new();
    let mut isolated = vec![];
    for i in 0..count {
        next[i].sort_unstable();
        if incoming[i] == 0 {
            if next[i].is_empty() {
                isolated.push(i)
            } else {
                queue.push_back(i)
            }
        }
    }
    let mut placed = vec![false; count];
    let mut result = vec![(0, 0); count];
    for &i in &isolated {
        placed[i] = true
    }
    let mut rows = vec![0; count];
    let mut cursor = 0;
    loop {
        let i = if let Some(i) = queue.pop_front() {
            i
        } else {
            while cursor < count && placed[cursor] {
                cursor += 1
            }
            if cursor == count {
                break;
            }
            cursor
        };
        placed[i] = true;
        let col = result[i].0;
        result[i].1 = rows[col];
        rows[col] += 1;
        for &(_, j) in &next[i] {
            if placed[j] {
                continue;
            }
            result[j].0 = result[j].0.max(col + 1);
            incoming[j] -= 1;
            if incoming[j] == 0 {
                queue.push_back(j)
            }
        }
    }
    let base = rows.into_iter().max().unwrap_or(0);
    let width = (isolated.len() as f32).sqrt().ceil() as usize;
    for (k, i) in isolated.into_iter().enumerate() {
        result[i] = (k % width, base + k / width)
    }
    result
}
#[test]
fn layout_cycle_and_undo() {
    let mut e = crate::showcase::calculator(false);
    e.connect(5, "out", 1);
    let old = e.map.clone();
    e.arrange(Layout::Graph);
    let arranged = e.map.clone();
    for (i, n) in arranged.nodes.iter().enumerate() {
        assert!(arranged.nodes[..i].iter().all(|m| m.x != n.x || m.y != n.y))
    }
    assert!(arranged.edges == old.edges);
    e.arrange(Layout::Graph);
    assert!(arranged == e.map);
    e.history(false);
    assert!(old == e.map);
    e.history(true);
    assert!(arranged == e.map);
}
#[test]
fn alignment_skips_obstacles() {
    let mut e = Editor::new(demo());
    e.create(None, (780., 75.), 0);
    e.select([0, 2].into());
    let middle = e.map.nodes[1].clone();
    e.arrange(Layout::Row);
    assert!(e.map.nodes[1] == middle);
    assert!(e.map.nodes[2].x >= middle.x + W + 24.);
    e.arrange(Layout::Column);
    assert_eq!(e.map.nodes[0].x, e.map.nodes[2].x);
    assert_eq!(e.map.nodes[2].y - e.map.nodes[0].y, Y);
}
