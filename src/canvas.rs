mod route;
use crate::model::*;
pub use route::{Route, Router};
pub type P = (f32, f32);
pub const W: f32 = 264.;
pub const H: f32 = 150.;
pub const PANEL: P = (406., 52.);
pub fn rail(w: f32) -> f32 {
    if w >= 650. { 208. } else { 0. }
}
pub fn center_x(w: f32) -> f32 {
    (w + rail(w)) / 2.
}
pub fn rows(h: f32) -> usize {
    ((h - 342.) / 36.).max(1.) as usize
}
pub fn panel((w, h): P) -> P {
    (center_x(w) - PANEL.0 / 2., h - 72.)
}
impl Node {
    pub fn height(&self) -> f32 {
        if self.appearance.folded {
            74.
        } else if self.appearance.compact {
            116.
        } else {
            H
        }
    }
}
pub fn port(n: &Node, key: &str) -> P {
    (
        n.x + if key == "in" { 0. } else { W },
        n.y + match key {
            "yes" => 44. * n.height() / H,
            "no" => 105. * n.height() / H,
            _ => n.height() / 2.,
        },
    )
}
pub const SIDE: f32 = 288.;
pub fn workspace(size: P, selected: Option<usize>) -> P {
    if selected.is_some() {
        ((size.0 - SIDE).max(1.), size.1)
    } else {
        size
    }
}
pub fn field_rect(size: P, i: usize) -> (P, P) {
    let h = ((size.1 - 88.) / 7.).clamp(38., 72.);
    (
        (size.0 - SIDE + 18., 70. + i as f32 * h),
        (SIDE - 36., h - 22.),
    )
}
fn rounded(p: P, o: P, s: P, r: f32) -> bool {
    let x = (p.0 - o.0).clamp(r, s.0 - r);
    let y = (p.1 - o.1).clamp(r, s.1 - r);
    (p.0 - o.0 - x).hypot(p.1 - o.1 - y) <= r
}
#[derive(Clone, Copy)]
pub struct Camera {
    pub z: f32,
    pub offset: P,
}
pub struct Viewport {
    min: P,
    max: P,
}
impl Viewport {
    pub fn spans_x(&self, a: P, b: P) -> bool {
        a.0.min(b.0) - 34. <= self.max.0 && a.0.max(b.0) + 34. >= self.min.0
    }
    pub fn new(c: &Camera, size: P) -> Self {
        Self {
            min: c.world((-2., -2.)),
            max: c.world((size.0 + 2., size.1 + 2.)),
        }
    }
    pub fn card(&self, n: &Node) -> bool {
        n.x - 10. <= self.max.0
            && n.x + W + 10. >= self.min.0
            && n.y - 10. <= self.max.1
            && n.y + n.height() + 10. >= self.min.1
    }
    // Include both control points: a backwards curve can leave its endpoints' box.
    pub fn curve(&self, a: P, b: P, dx: f32) -> bool {
        a.0.min(b.0 - dx) - 2. <= self.max.0
            && (a.0 + dx).max(b.0) + 2. >= self.min.0
            && a.1.min(b.1) - 2. <= self.max.1
            && a.1.max(b.1) + 2. >= self.min.1
    }
}
#[test]
fn viewport_boundaries() {
    let c = Camera {
        offset: (0., 0.),
        z: 1.,
    };
    let v = Viewport::new(&c, (400., 300.));
    let mut m = demo();
    m.nodes[0].x = -W - 5.;
    assert!(v.card(&m.nodes[0]));
    m.nodes[0].x = -W - 30.;
    assert!(!v.card(&m.nodes[0]));
    assert!(v.curve((-300., 10.), (800., 20.), 550.));
    assert!(v.curve((405., 10.), (402., 20.), 56.));
    assert!(!v.curve((600., 10.), (700., 20.), 56.));
}
impl Camera {
    pub fn world(&self, p: P) -> P {
        (
            (p.0 - self.offset.0) / self.z,
            (p.1 - self.offset.1) / self.z,
        )
    }
    pub fn screen(&self, p: P) -> P {
        (p.0 * self.z + self.offset.0, p.1 * self.z + self.offset.1)
    }
    pub fn zoom(&mut self, p: P, f: f32) {
        let q = self.world(p);
        self.z = (self.z * f).clamp(0.2, 1.15);
        self.offset = (p.0 - q.0 * self.z, p.1 - q.1 * self.z)
    }
    pub fn fit(m: &Map, (w, h): P) -> Self {
        if m.nodes.is_empty() {
            return Self {
                z: 1.,
                offset: (center_x(w), h / 2.),
            };
        }
        let (mut l, mut t, mut r, mut b) = (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        );
        for n in &m.nodes {
            l = l.min(n.x);
            t = t.min(n.y);
            r = r.max(n.x + W);
            b = b.max(n.y + n.height())
        }
        let z = ((w - rail(w) - 96.) / (r - l))
            .min((h - 204.) / (b - t))
            .clamp(0.2, 1.15);
        Self {
            z,
            offset: (
                (w + rail(w) - (l + r) * z) / 2.,
                (h - 12. - (t + b) * z) / 2.,
            ),
        }
    }
}
#[derive(Debug, PartialEq)]
pub enum Hit {
    Marquee,
    Mini,
    Edge(usize),
    Panel,
    Port(usize, &'static str),
    Card(usize),
    Background,
}
pub const MINI: P = (164., 104.);
pub fn mini_origin(size: P) -> P {
    (
        if rail(size.0) > 0. { 22. } else { 16. },
        size.1 - if rail(size.0) == 0. { 192. } else { 124. },
    )
}
pub fn mini_camera(m: &Map, c: &Camera, size: P) -> Camera {
    let (mut l, mut t) = c.world((rail(size.0), 0.));
    let (mut r, mut b) = c.world(size);
    for n in &m.nodes {
        l = l.min(n.x);
        t = t.min(n.y);
        r = r.max(n.x + W);
        b = b.max(n.y + n.height())
    }
    let z = ((MINI.0 - 20.) / (r - l)).min((MINI.1 - 20.) / (b - t));
    let (x, y) = mini_origin(size);
    Camera {
        z,
        offset: (
            x + (MINI.0 - (l + r) * z) / 2.,
            y + (MINI.1 - (t + b) * z) / 2.,
        ),
    }
}
#[test]
fn mini_bounds() {
    let m = demo();
    let c = Camera {
        offset: (3200., -2100.),
        z: 2.,
    };
    let size = (900., 600.);
    let mini = mini_camera(&m, &c, size);
    let (x, y) = mini_origin(size);
    for p in [c.world((0., 0.)), c.world(size), (0., 0.), (654., 240.)] {
        let q = mini.screen(p);
        assert!(q.0 >= x && q.0 <= x + MINI.0 && q.1 >= y && q.1 <= y + MINI.1);
    }
}
pub fn hit(m: &Map, c: &Camera, size: P, p: P) -> Hit {
    if tool(size, p).is_some() {
        return Hit::Panel;
    }
    let p = c.world(p);
    for (i, n) in m.nodes.iter().enumerate().rev() {
        for &out in n.ports() {
            let a = port(n, out);
            if (a.0 - p.0).hypot(a.1 - p.1) <= 8. {
                return Hit::Port(i, out);
            }
        }
    }
    for (i, n) in m.nodes.iter().enumerate().rev() {
        if rounded(p, (n.x, n.y), (W, n.height()), 20.) {
            return Hit::Card(i);
        }
    }
    let index: std::collections::HashMap<_, _> = m.nodes.iter().map(|n| (&n.id, n)).collect();
    let endpoint = |e: &Endpoint| index.get(&e.node).map(|n| port(n, &e.port));
    let router = Router::new(m);
    for (i, e) in m.edges.iter().enumerate().rev() {
        if let (Some(a), Some(b)) = (endpoint(&e.from), endpoint(&e.to))
            && p.0 >= a.0.min(b.0) - 30. - 6. / c.z
            && p.0 <= a.0.max(b.0) + 30. + 6. / c.z
            && router.path(a, b).near(p, 6. / c.z)
        {
            return Hit::Edge(i);
        }
    }
    Hit::Background
}
pub fn handle(a: P, b: P) -> f32 {
    if b.0 > a.0 { (b.0 - a.0) * 0.5 } else { 56. }
}
// Subdivide only spans whose control hull can contain the pointer.
fn near_curve(p: P, points: [P; 4], r: f32, depth: u8) -> bool {
    if points.iter().all(|q| q.0 < p.0 - r)
        || points.iter().all(|q| q.0 > p.0 + r)
        || points.iter().all(|q| q.1 < p.1 - r)
        || points.iter().all(|q| q.1 > p.1 + r)
    {
        return false;
    }
    let [a, b, c, d] = points;
    let distance = |q: P| {
        let (x, y) = (d.0 - a.0, d.1 - a.1);
        let t =
            (((q.0 - a.0) * x + (q.1 - a.1) * y) / (x * x + y * y).max(f32::EPSILON)).clamp(0., 1.);
        (q.0 - a.0 - t * x).hypot(q.1 - a.1 - t * y)
    };
    if depth >= 16 || distance(b).max(distance(c)) < r / 8. {
        return distance(p) <= r;
    }
    let mid = |a: P, b: P| ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
    let (l, h) = (mid(ab, bc), mid(bc, cd));
    let m = mid(l, h);
    near_curve(p, [a, ab, l, m], r, depth + 1) || near_curve(p, [m, h, cd, d], r, depth + 1)
}
#[test]
fn edge_tolerance_in_dips() {
    let m = demo();
    for z in [0.2, 1., 3.] {
        let c = Camera {
            z,
            offset: (320., 100.),
        };
        let (x, y) = c.screen((327., 120.));
        assert_eq!(hit(&m, &c, (1500., 900.), (x, y + 3.)), Hit::Edge(0));
        assert_eq!(hit(&m, &c, (1500., 900.), (x, y + 30.)), Hit::Background);
    }
}
#[test]
fn transforms() {
    let mut c = Camera::fit(&demo(), (930., 600.));
    let p = (178., 318.);
    let q = c.world(p);
    for f in [1., 1.2, 100., 0.001] {
        c.zoom(p, f);
        let a = c.screen(q);
        assert!((a.0 - p.0).hypot(a.1 - p.1) < 0.001);
        assert!((0.2..=3.).contains(&c.z))
    }
}
#[test]
fn priority() {
    let mut m = demo();
    m.nodes[1].x = 0.;
    m.nodes[1].y = 0.;
    let c = Camera {
        z: 1.,
        offset: (0., 0.),
    };
    let h = |p| hit(&m, &c, (300., 200.), p);
    assert_eq!(h((120., 140.)), Hit::Panel);
    assert_eq!(h((0., 75.)), Hit::Port(1, "in"));
    assert_eq!(h((30., 50.)), Hit::Card(1));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Canvas,
    Node(usize),
    Project,
    Add,
    Search,
    Minus,
    Reset,
    Plus,
    Fit,
    Theme,
    Undo,
    Redo,
    Export,
}
pub const DOCK: [(Tool, f32, &str); 7] = [
    (Tool::Add, 48., "＋"),
    (Tool::Search, 65., "Поиск"),
    (Tool::Minus, 36., "−"),
    (Tool::Reset, 62., ""),
    (Tool::Plus, 36., "+"),
    (Tool::Fit, 101., "Вся карта"),
    (Tool::Theme, 58., "Тема"),
];
pub const ACTIONS: [(Tool, f32, &str); 3] = [
    (Tool::Undo, 42., "↶"),
    (Tool::Redo, 42., "↷"),
    (Tool::Export, 90., "Экспорт"),
];
pub fn actions(size: P) -> P {
    (size.0 - 190., 16.)
}
pub fn project_width(size: P) -> f32 {
    (actions(size).0 - 122.).min(232.)
}
pub fn tool(size: P, p: P) -> Option<Tool> {
    if p.0 < rail(size.0) {
        if !(12. ..196.).contains(&p.0) {
            return None;
        }
        return match p.1 {
            60. ..=96. => Some(Tool::Search),
            106. ..=142. => Some(Tool::Project),
            146. ..=182. => Some(Tool::Canvas),
            y if y >= 214. && y < 214. + rows(size.1) as f32 * 36. => {
                Some(Tool::Node(((y - 214.) / 36.) as usize))
            }
            _ => None,
        };
    }
    let width = project_width(size);
    if width > 110. && rail(size.0) == 0. && rounded(p, (width + 24., 16.), (76., 40.), 12.) {
        return Some(Tool::Canvas);
    }

    if rail(size.0) == 0. && width > 110. && rounded(p, (16., 16.), (width, 40.), 20.) {
        return Some(Tool::Project);
    }
    for (origin, bounds, items) in [
        (panel(size), PANEL, &DOCK[..]),
        (actions(size), (174., 40.), &ACTIONS[..]),
    ] {
        if rounded(p, origin, bounds, bounds.1 / 2.) {
            let mut end = origin.0;
            for &(action, width, _) in items {
                end += width;
                if p.0 <= end {
                    return Some(action);
                }
            }
        }
    }
    None
}
impl Camera {
    pub fn transition(self, target: Self, t: f32) -> Self {
        let u = 1. - (1. - t.clamp(0., 1.)).powi(3);
        let mix = |a: f32, b: f32| a * (1. - u) + b * u;
        Self {
            z: mix(self.z, target.z),
            offset: (
                mix(self.offset.0, target.offset.0),
                mix(self.offset.1, target.offset.1),
            ),
        }
    }
}
#[test]
fn toolbar_dpi() {
    for scale in [1., 1.5, 2.] {
        let size = workspace((1100., 700.), Some(0));
        let (mut x, y) = panel(size);
        for (id, w, _) in DOCK {
            let px = ((x + w / 2.) * scale, (y + 26.) * scale);
            assert_eq!(tool(size, (px.0 / scale, px.1 / scale)), Some(id));
            x += w
        }
        assert_eq!(x - panel(size).0, PANEL.0)
    }
}
#[test]
fn motion_stops_at_target() {
    let c = Camera::fit(&demo(), (900., 620.));
    let mut t = c;
    t.zoom((120., 120.), 1.5);
    assert_eq!(c.transition(t, 0.).offset, c.offset);
    assert_eq!(c.transition(t, 1.1).offset, t.offset);
}

pub const TINTS: [Tint; 5] = [Tint::Auto, Tint::Mint, Tint::Gold, Tint::Rose, Tint::Blue];
pub const ICONS: [Icon; 5] = [
    Icon::None,
    Icon::Star,
    Icon::Flag,
    Icon::Check,
    Icon::Diamond,
];
pub fn style_rect(size: P, i: usize) -> (P, P) {
    let x = size.0 - SIDE + 18.;
    match i {
        0..=9 => (
            (x + 51. * (i % 5) as f32, 82. + 80. * (i / 5) as f32),
            (44., 38.),
        ),
        10..=13 => ((x, 218. + 46. * (i - 10) as f32), (248., 38.)),
        _ => ((x + 114., 17.), (134., 30.)),
    }
}
pub fn group_bounds(m: &Map) -> std::collections::BTreeMap<&str, (P, P)> {
    let mut groups = std::collections::BTreeMap::new();
    for n in &m.nodes {
        let name = n.appearance.group.as_str();
        if name.is_empty() {
            continue;
        }
        let (a, b) = groups
            .entry(name)
            .or_insert(((n.x, n.y), (n.x + W, n.y + n.height())));
        a.0 = a.0.min(n.x);
        a.1 = a.1.min(n.y);
        b.0 = b.0.max(n.x + W);
        b.1 = b.1.max(n.y + n.height());
    }
    groups
}
#[test]
fn frame_tracks_folded_nodes() {
    let mut m = demo();
    for n in &mut m.nodes {
        n.appearance.group = "A".into();
        n.appearance.folded = true;
        n.y = 5.;
    }
    assert_eq!(group_bounds(&m)["A"].1.1, 79.);
    m.nodes[1].y = 200.;
    assert_eq!(group_bounds(&m)["A"].1.1, 274.);
}

#[test]
fn responsive_navigation() {
    assert_eq!(tool((1104., 720.), (48., 120.)), Some(Tool::Project));
    assert_eq!(tool((816., 720.), (48., 230.)), Some(Tool::Node(0)));
    assert_eq!(tool((442., 470.), (36., 35.)), Some(Tool::Project));
    assert_eq!(tool((442., 470.), (182., 35.)), Some(Tool::Canvas));
    for w in [442., 650., 816., 1104.] {
        let c = Camera::fit(&demo(), (w, 600.));
        assert!(c.screen((0., 0.)).0 >= rail(w));
        assert!(panel((w, 600.)).0 >= rail(w));
    }
}
