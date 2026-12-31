use crate::model::*;
pub type P = (f32, f32);
pub const W: f32 = 264.;
pub const H: f32 = 150.;
pub const PANEL: P = (152., 48.);
pub fn panel((w, h): P) -> P {
    ((w - PANEL.0) / 2., h - 72.)
}
pub fn port(n: &Node, key: &str) -> P {
    (
        n.x + if key == "in" { 0. } else { W },
        n.y + match key {
            "yes" => 44.,
            "no" => 105.,
            _ => H / 2.,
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
pub struct Camera {
    pub z: f32,
    pub offset: P,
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
        self.z = (self.z * f).clamp(0.2, 3.);
        self.offset = (p.0 - q.0 * self.z, p.1 - q.1 * self.z)
    }
    pub fn fit(m: &Map, (w, h): P) -> Self {
        if m.nodes.is_empty() {
            return Self {
                z: 1.,
                offset: (w / 2., h / 2.),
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
            b = b.max(n.y + H)
        }
        let z = ((w - 112.) / (r - l))
            .min((h - 176.) / (b - t))
            .clamp(0.2, 3.);
        Self {
            z,
            offset: ((w - (l + r) * z) / 2., (h - 72. - (t + b) * z) / 2.),
        }
    }
}
#[derive(Debug, PartialEq)]
pub enum Hit {
    Panel,
    Port(usize, &'static str),
    Card(usize),
    Background,
}
pub fn hit(m: &Map, c: &Camera, size: P, p: P) -> Hit {
    if rounded(p, panel(size), PANEL, 24.) {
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
        if rounded(p, (n.x, n.y), (W, H), 20.) {
            return Hit::Card(i);
        }
    }
    Hit::Background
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
