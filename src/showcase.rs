use crate::{commands::Editor, model::*};

pub fn calculator(stress: bool) -> Editor {
    let mut e = Editor::new(Map {
        version: 1,
        name: "Калькулятор".into(),
        nodes: vec![],
        edges: vec![],
    });
    let rows = [
        (
            "project",
            "Калькулятор",
            "Рассчитать цену подарка со скидкой.",
            0,
            0,
        ),
        (
            "screen",
            "Главная",
            "Введите цену и скидку в процентах.",
            1,
            0,
        ),
        (
            "element",
            "Рассчитать",
            "Проверить цену и показать сумму к оплате.",
            2,
            0,
        ),
        ("event", "Нажатие", "Прочитать значения полей формы.", 3, 0),
        (
            "condition",
            "Цена больше 0?",
            "Проверить цену до применения скидки.",
            4,
            0,
        ),
        (
            "action",
            "Показать итог",
            "Вывести 1 080 ₽ вместо 1 200 ₽.",
            5,
            -1,
        ),
        (
            "action",
            "Показать ошибку",
            "Подсветить поле: «Введите цену больше нуля».",
            5,
            1,
        ),
        ("data", "Стоимость", "Цена: 1 200 ₽. Скидка: 10 %.", 1, 1),
        (
            "note",
            "Промокод 🎁",
            "Промокод действует только на один подарок.",
            2,
            1,
        ),
        (
            "question",
            "Округление",
            "Оставлять копейки или округлять до рубля?",
            4,
            -1,
        ),
    ];
    for (kind, title, desc, x, y) in rows {
        let index = KINDS.iter().position(|k| k.0 == kind).unwrap();
        e.create(None, (x as f32 * 330., y as f32 * 210.), index);
        e.edit(0, title.into());
        e.edit(1, desc.into());
    }
    e.selected = Some(2);
    for (i, value) in [
        "Кнопка",
        "цена × (1 − скидка / 100)",
        "RUB · российский рубль",
        "1 200 ₽ − 10 % = 1 080 ₽",
        "Как округлять копейки?",
    ]
    .iter()
    .enumerate()
    {
        e.edit(i + 2, (*value).into())
    }
    for (a, key, b) in [
        (0, "out", 1),
        (1, "out", 2),
        (2, "out", 3),
        (3, "out", 4),
        (4, "yes", 5),
        (4, "no", 6),
        (7, "out", 8),
        (9, "out", 5),
    ] {
        e.connect(a, key, b)
    }
    if stress {
        for i in 0..40 {
            e.create(
                if i % 6 == 0 {
                    None
                } else {
                    Some((9 + i, "out"))
                },
                ((i % 6) as f32 * 330., (2 + i / 6) as f32 * 210.),
                7,
            );
            e.edit(
                0,
                format!("Проверка №{} — длинный заголовок с кириллицей 🎁", i + 1),
            );
        }
    }
    e.clear_history();
    e.selected = None;
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::*;
    #[test]
    fn sample_fields_and_ids() {
        let mut e = calculator(false);
        assert!((0..FIELDS.len()).all(|i| !e.map.nodes[2].field(i).is_empty()));
        assert!(
            KINDS
                .iter()
                .all(|k| e.map.nodes.iter().any(|n| n.r#type == k.0))
        );
        assert_eq!(e.map.missing(&e.map.nodes[4]), "");
        e.history(false);
        assert_eq!(e.map.nodes.len(), 10);
        e.create(None, (0., 0.), 0);
        assert_eq!(
            e.map
                .nodes
                .iter()
                .map(|n| &n.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            11
        );
    }
    #[test]
    fn stress_zoom_delete_restore() {
        let mut e = calculator(true);
        assert_eq!(e.map.nodes.len(), 50);
        let size = (1104., 721.);
        let mut c = Camera::fit(&e.map, size);
        for i in 0..500 {
            let p = ((i * 17 % 1000) as f32, (i * 13 % 650) as f32);
            let q = c.world(p);
            c.zoom(p, if i % 2 == 0 { 1.12 } else { 1. / 1.12 });
            let a = c.screen(q);
            assert!((a.0 - p.0).hypot(a.1 - p.1) < 0.01);
        }
        let original = e.map.clone();
        for i in (0..50).rev() {
            e.selected = Some(i);
            e.delete()
        }
        assert!(e.map.edges.is_empty());
        assert!(Camera::fit(&e.map, size).z.is_finite());
        for _ in 0..50 {
            e.history(false)
        }
        assert!(e.map == original);
    }
}
