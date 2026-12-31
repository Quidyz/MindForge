use crate::model::*;
use std::fmt::Write;
fn clean(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace(['\r', '\n'], " ")
        .replace(['\x60'], "ˋ")
}
pub fn markdown(m: &Map) -> String {
    let mut out = format!("# ТЗ: {}\n", clean(&m.name));
    for (title, kinds) in [
        ("Цель", &["project"][..]),
        ("Экраны и элементы", &["screen", "element"]),
        (
            "События, условия и действия",
            &["event", "condition", "action"],
        ),
        ("Данные и заметки", &["data", "note"]),
    ] {
        writeln!(out, "\n## {title}").unwrap();
        for n in m
            .nodes
            .iter()
            .filter(|n| kinds.contains(&n.r#type.as_str()))
        {
            let kind = KINDS.iter().find(|k| k.0 == n.r#type).unwrap().1;
            writeln!(
                out,
                "\n### {kind}: {} [{}]\n{}",
                clean(&n.title),
                clean(&n.id),
                clean(&n.description)
            )
            .unwrap();
            for (k, v) in &n.properties {
                if k == "question" {
                    continue;
                }
                let key = FIELDS.iter().find(|f| f.0 == k).map_or(k.as_str(), |f| f.1);
                writeln!(
                    out,
                    "- {}: {}",
                    clean(key),
                    clean(v.as_str().unwrap_or(&v.to_string()))
                )
                .unwrap()
            }
        }
    }
    out.push_str("\n## Сценарии и связи\n");
    let name = |a: &Endpoint| {
        let n = m.nodes.iter().find(|n| n.id == a.node).unwrap();
        format!("{} [{}]", clean(&n.title), clean(&n.id))
    };
    for e in &m.edges {
        let label = match e.from.port.as_str() {
            "yes" => "Да",
            "no" => "Нет",
            _ => match e.r#type.as_str() {
                "contains" => "содержит",
                "triggers" => "вызывает",
                "data" => "данные",
                "comment" => "комментарий",
                _ => "переход",
            },
        };
        writeln!(
            out,
            "- {} → **{}** → {} ({})",
            name(&e.from),
            label,
            name(&e.to),
            e.r#type
        )
        .unwrap()
    }
    out.push_str("\n## Открытые вопросы\n");
    for n in &m.nodes {
        if n.r#type == "question" {
            writeln!(
                out,
                "- [{}] {}: {}",
                clean(&n.id),
                clean(&n.title),
                clean(&n.description)
            )
            .unwrap()
        }
        if !n.field(6).is_empty() {
            writeln!(out, "- [{}] {}", clean(&n.id), clean(n.field(6))).unwrap()
        }
    }
    out.push_str("\n## Предупреждения\n");
    for n in &m.nodes {
        let warning = m.missing(n);
        if !warning.is_empty() {
            writeln!(out, "- [{}] {}: {warning}", clean(&n.id), clean(&n.title)).unwrap()
        }
    }
    out
}
#[test]
fn branches() {
    let mut e = crate::showcase::calculator(false);
    e.connect(5, "out", 1);
    let s = markdown(&e.map);
    for t in [
        "**Да**",
        "**Нет**",
        "Как округлять",
        "Формула",
        "Показать итог",
    ] {
        assert!(s.contains(t))
    }
    e.map.nodes[0].x = 12345.;
    assert_eq!(markdown(&e.map), s);
    e.map.edges.retain(|e| e.from.port != "no");
    assert!(markdown(&e.map).contains("Нет связи: Нет"))
}
