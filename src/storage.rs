use crate::model::*;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Error, ErrorKind, Write},
    path::{Path, PathBuf},
};

pub fn decode(bytes: &[u8]) -> io::Result<Map> {
    let m: Map = serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))?;
    if m.version != 1 {
        return Err(Error::other("Неподдерживаемая версия проекта"));
    }
    let mut nodes = HashMap::new();
    for n in &m.nodes {
        if n.id.trim().is_empty()
            || nodes.insert(&n.id, n).is_some()
            || !KINDS.iter().any(|k| k.0 == n.r#type)
            || !n.x.is_finite()
            || !n.y.is_finite()
            || n.x.abs() > 1e7
            || n.y.abs() > 1e7
        {
            return Err(Error::other(format!("Некорректный узел: {}", n.id)));
        }
    }
    let mut ids = HashSet::new();
    let mut links = HashSet::new();
    let mut degree: HashMap<_, usize> = nodes.keys().map(|&id| (id, 0)).collect();
    let mut children = HashMap::new();
    for e in &m.edges {
        let a = &e.from;
        let b = &e.to;
        if e.id.trim().is_empty()
            || !ids.insert(&e.id)
            || !links.insert((&a.node, &a.port, &b.node, &e.r#type))
            || !nodes.contains_key(&b.node)
            || !nodes
                .get(&a.node)
                .is_some_and(|n| n.ports()[1..].contains(&a.port.as_str()))
            || b.port != "in"
            || !matches!(
                e.r#type.as_str(),
                "contains" | "flow" | "triggers" | "comment" | "data"
            )
        {
            return Err(Error::other(format!("Некорректная связь: {}", e.id)));
        }
        if e.r#type == "contains" {
            *degree.get_mut(&b.node).unwrap() += 1;
            children
                .entry(&a.node)
                .or_insert_with(Vec::new)
                .push(&b.node)
        }
    }
    let mut ready: Vec<_> = degree
        .iter()
        .filter_map(|(&k, &v)| (v == 0).then_some(k))
        .collect();
    let mut count = 0;
    while let Some(k) = ready.pop() {
        count += 1;
        for &child in children.get(k).into_iter().flatten() {
            let d = degree.get_mut(child).unwrap();
            *d -= 1;
            if *d == 0 {
                ready.push(child)
            }
        }
    }
    if count != nodes.len() {
        return Err(Error::other("Цикл вложенности contains"));
    }
    Ok(m)
}
pub fn encode(m: &Map) -> io::Result<Vec<u8>> {
    let data = serde_json::to_vec_pretty(m)?;
    if decode(&data)? != *m {
        return Err(Error::other("Ошибка проверки JSON"));
    }
    Ok(data)
}
pub fn suffix(path: &Path, s: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(s);
    name.into()
}
pub fn current(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
pub fn write(path: &Path, data: &[u8], expected: Option<&[u8]>, backup: bool) -> io::Result<()> {
    let temp = suffix(path, &format!(".{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        if fs::read(&temp)? != data {
            return Err(Error::other("Ошибка проверки записи"));
        }
        if current(path)?.as_deref() != expected {
            return Err(Error::other(
                "Файл изменился на диске. Откройте его заново или сохраните копию.",
            ));
        }
        if backup && let Some(old) = expected {
            let bak = suffix(path, ".bak");
            write(&bak, old, current(&bak)?.as_deref(), false)?;
        }
        if expected.is_none() {
            fs::hard_link(&temp, path)?;
            return Ok(());
        }
        if current(path)?.as_deref() != expected {
            return Err(Error::other("Файл изменился во время сохранения"));
        }
        fs::rename(&temp, path)
    })();
    let _ = fs::remove_file(temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let m = crate::showcase::calculator(true);
        assert!(decode(&encode(&m.map).unwrap()).unwrap() == m.map);
        assert!(decode(include_bytes!("../example.mindforge.json")).unwrap() == demo())
    }
    #[test]
    fn malformed() {
        assert!(decode(b"{").is_err());
        for i in 0..6 {
            let mut m = demo();
            match i {
                0 => m.version = 2,
                1 => m.nodes[1].id = "main".into(),
                2 => m.edges[0].to.node = "missing".into(),
                3 => m.edges[0].from.port = "yes".into(),
                4 => m.edges[0].to.node = "main".into(),
                _ => m.edges.push(m.edges[0].clone()),
            };
            assert!(encode(&m).is_err())
        }
    }
    #[test]
    fn backup_and_conflict() {
        let p = std::env::temp_dir().join(format!(
            "карта-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let a = encode(&demo()).unwrap();
        let b = encode(&crate::showcase::calculator(false).map).unwrap();
        write(&p, &a, None, true).unwrap();
        write(&p, &b, Some(&a), true).unwrap();
        assert!(write(&p, &a, Some(&a), true).is_err());
        assert_eq!(fs::read(&p).unwrap(), b);
        let bak = suffix(&p, ".bak");
        assert_eq!(fs::read(&bak).unwrap(), a);
        fs::remove_file(bak).unwrap();
        fs::remove_file(p).unwrap()
    }
}
