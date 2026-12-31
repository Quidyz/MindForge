use crate::{canvas::*, commands::Editor, model::*, render::Renderer};
use std::{io::Write, path::Path, time::Instant};
use windows::{
    Win32::{
        Foundation::FILETIME,
        Graphics::Dwm::DwmFlush,
        System::{ProcessStatus::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::Result,
};

fn graph(count: usize) -> Editor {
    let cols = (count as f32).sqrt().ceil() as usize;
    let nodes = (0..count)
        .map(|i| Node {
            id: i.to_string(),
            r#type: "action".into(),
            title: format!("Действие №{i}"),
            description: "Проверка нагрузки на холст".into(),
            appearance: Default::default(),
            properties: Default::default(),
            x: (i % cols) as f32 * 330.,
            y: (i / cols) as f32 * 210.,
        })
        .collect();
    let edges = (0..count * 2)
        .map(|i| {
            let a = i / 2;
            let b = if i % 2 == 0 {
                (a + 1) % count
            } else if a > 0 && a < 65 {
                0
            } else {
                (a + cols) % count
            };
            Edge {
                id: format!("e{i}"),
                r#type: "flow".into(),
                from: Endpoint {
                    node: a.to_string(),
                    port: "out".into(),
                },
                to: Endpoint {
                    node: b.to_string(),
                    port: "in".into(),
                },
            }
        })
        .collect();
    Editor::new(Map {
        name: "Benchmark".into(),
        version: 1,
        nodes,
        edges,
    })
}
fn usage() -> Result<(f64, usize)> {
    unsafe {
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        GetProcessTimes(
            GetCurrentProcess(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut k,
            &mut u,
        )?;
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
        let mut mem = PROCESS_MEMORY_COUNTERS::default();
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut mem,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )?;
        Ok((
            (ticks(k) + ticks(u)) as f64 / 10000.,
            mem.WorkingSetSize / 1048576,
        ))
    }
}
fn metrics(mut data: Vec<f64>) -> (f64, f64) {
    data.sort_by(f64::total_cmp);
    let n = data.len();
    (
        (data[n / 2] + data[(n - 1) / 2]) / 2.,
        data[(95 * n).div_ceil(100) - 1],
    )
}
pub fn run(renderer: &mut Renderer, size: P, dpi: f32, path: &Path) -> Result<()> {
    let mut file = std::fs::File::create_new(path)?;
    writeln!(
        file,
        "backend,glass,width,height,dpi,nodes,edges,scenario,visible_mean,draw_p50_ms,draw_p95_ms,dwm_wait_p50_ms,dwm_wait_p95_ms,cpu_ms,working_set_mib"
    )?;
    for count in [100, 500, 2000] {
        let mut e = graph(count);
        for mode in ["pan", "zoom", "drag", "inspector"] {
            let mut draws = vec![];
            let mut waits = vec![];
            let mut visible = 0;
            let mut cpu = 0.;
            for frame in 0..36 {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        if msg.message == WM_CLOSE || msg.message == WM_QUIT {
                            return Ok(());
                        }
                        DispatchMessageW(&msg);
                    }
                }
                let t = frame as f32 / 35.;
                let mut c = Camera {
                    z: 0.72,
                    offset: (48., 90.),
                };
                e.selected = None;
                e.map.nodes[0].x = 0.;
                match mode {
                    "pan" => c.offset.0 -= t * 600.,
                    "zoom" => c.zoom((size.0 / 2., size.1 / 2.), 0.4 + t * 1.4),
                    "drag" => e.map.nodes[0].x = t * 240.,
                    _ => e.selected = (frame % 2 == 0).then_some(0),
                }
                if frame == 4 {
                    cpu = usage()?.0
                }
                let start = Instant::now();
                renderer.draw(&e, &c, size, dpi)?;
                let draw = start.elapsed().as_secs_f64() * 1000.;
                let start = Instant::now();
                // DwmFlush measures compositor synchronization, not photon latency.
                unsafe { DwmFlush()? }
                let wait = start.elapsed().as_secs_f64() * 1000.;
                if frame >= 4 {
                    draws.push(draw);
                    waits.push(wait);
                    visible += e
                        .map
                        .nodes
                        .iter()
                        .filter(|n| {
                            let (x, y) = c.screen((n.x, n.y));
                            x < size.0 && y < size.1 && x + W * c.z > 0. && y + H * c.z > 0.
                        })
                        .count();
                }
            }
            let (total, mem) = usage()?;
            let (p50, p95) = metrics(draws);
            let (w50, w95) = metrics(waits);
            writeln!(
                file,
                "{},{},{},{},{},{count},{},{mode},{:.1},{p50:.3},{p95:.3},{w50:.3},{w95:.3},{:.2},{mem}",
                renderer.backend,
                renderer.glass,
                size.0,
                size.1,
                dpi * 96.,
                count * 2,
                visible as f64 / 32.,
                total - cpu
            )?;
        }
    }
    Ok(())
}
#[test]
fn benchmark_maps() {
    for n in [100, 500, 2000] {
        let m = graph(n).map;
        assert_eq!(m.edges.len(), n * 2);
        crate::storage::encode(&m).unwrap();
    }
}
