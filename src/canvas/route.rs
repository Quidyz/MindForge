use super::*;

// A single definition of the path for Direct2D and pointer hit testing.
pub struct Router<'a> {
    nodes: Vec<&'a Node>,
}
impl<'a> Router<'a> {
    pub fn new(map: &'a Map) -> Self {
        let mut nodes: Vec<_> = map.nodes.iter().collect();
        nodes.sort_by(|a, b| a.x.total_cmp(&b.x));
        Self { nodes }
    }
    pub fn path(&self, a: P, b: P) -> Route {
        let left = a.0.min(b.0) - 32.;
        let right = a.0.max(b.0) + 32.;
        let start = self.nodes.partition_point(|n| n.x + W < left);
        let end = self.nodes.partition_point(|n| n.x <= right);
        let nearby = &self.nodes[start..end];
        if b.0 > a.0
            && !nearby.iter().any(|n| {
                n.x + W > a.0 + 0.01
                    && n.x < b.0 - 0.01
                    && n.y < a.1.max(b.1) + 12.
                    && n.y + n.height() > a.1.min(b.1) - 12.
            })
        {
            return Route::Direct(a, b);
        }
        // Merge blocked vertical intervals across the horizontal span. The nearest
        // free channel keeps return edges outside the source and destination.
        let mut blocked: Vec<_> = nearby
            .iter()
            .map(|n| (n.y - 24., n.y + n.height() + 24.))
            .collect();
        blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mid = (a.1 + b.1) / 2.;
        let mut low = mid;
        let mut high = mid;
        for &(l, h) in &blocked {
            if l < high && high < h {
                high = h
            }
        }
        for &(l, h) in blocked.iter().rev() {
            if l < low && low < h {
                low = l
            }
        }
        let lane = if mid - low <= high - mid { low } else { high };
        Route::Bypass([
            a,
            (a.0 + 30., a.1),
            (a.0 + 30., lane),
            (b.0 - 30., lane),
            (b.0 - 30., b.1),
            b,
        ])
    }
}
pub enum Route {
    Direct(P, P),
    Bypass([P; 6]),
}
impl Route {
    pub fn visible(&self, v: &Viewport) -> bool {
        match *self {
            Self::Direct(a, b) => v.curve(a, b, handle(a, b)),
            Self::Bypass(p) => p.windows(2).any(|s| v.curve(s[0], s[1], 12.)),
        }
    }
    pub fn segments(&self, mut emit: impl FnMut([P; 4])) {
        match *self {
            Self::Direct(a, b) => {
                let dx = handle(a, b);
                emit([a, (a.0 + dx, a.1), (b.0 - dx, b.1), b])
            }
            Self::Bypass(points) => {
                let mut last = points[0];
                for trio in points.windows(3) {
                    let corner = trio[1];
                    let toward = |p: P| {
                        let dx = p.0 - corner.0;
                        let dy = p.1 - corner.1;
                        let f = (12. / dx.hypot(dy).max(0.01)).min(0.5);
                        (corner.0 + dx * f, corner.1 + dy * f)
                    };
                    let before = toward(trio[0]);
                    let after = toward(trio[2]);
                    emit([last, last, before, before]);
                    emit([before, corner, corner, after]);
                    last = after;
                }
                emit([last, last, points[5], points[5]])
            }
        }
    }
    pub fn near(&self, p: P, r: f32) -> bool {
        let mut found = false;
        self.segments(|s| found = found || near_curve(p, s, r, 0));
        found
    }
}
#[test]
fn obstacle_and_return() {
    let mut m = demo();
    let mut obstacle = m.nodes[0].clone();
    obstacle.id = "middle".into();
    obstacle.x = 360.;
    m.nodes[1].x = 720.;
    m.nodes[1].y = 0.;
    m.nodes.push(obstacle);
    let router = Router::new(&m);
    let path = router.path((W, 75.), (720., 75.));
    assert!(!path.near((490., 75.), 6.));
    assert!(path.near((490., -24.), 6.));
    assert_eq!(
        hit(
            &m,
            &Camera {
                z: 1.,
                offset: (0., 200.)
            },
            (1200., 700.),
            (490., 176.)
        ),
        Hit::Edge(0)
    );
    let back = router.path((984., 75.), (0., 75.));
    assert!(back.near((480., -24.), 6.));
}
