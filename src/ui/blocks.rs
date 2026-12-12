use super::*;

pub(super) const LEGACY: &[(&str, &str, &str)] = &[
    ("ip", "IP", "ip"),
    ("url", "Painel", "url"),
    ("model", "Modelo", "model"),
    ("notes", "Procedimentos", "note"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Block {
    Entry(Uuid),
    Builtin(Uuid, &'static str),
}

#[derive(Clone, Copy)]
pub(super) enum DropAt {
    Inside(Uuid),
    Beside(Block, bool),
    End(&'static str, Option<Uuid>),
    Group(Option<Uuid>),
}

#[derive(Clone)]
pub(super) struct DragBlock {
    pub block: Block,
    pub kind: &'static str,
    pub parent: Option<Uuid>,
}

pub(super) fn detail_blocks(v: &Vault, parent: Uuid) -> Vec<Block> {
    let e = &v.entries[&parent];
    let mut blocks = Vec::new();
    for (idx, &(key, _, _)) in LEGACY.iter().enumerate() {
        if !e.get(key).is_empty() {
            let order = e
                .get(&format!("@ord:field:{key}"))
                .parse::<i64>()
                .unwrap_or(idx as i64 - 10);
            blocks.push((order, Block::Builtin(parent, key)));
        }
    }
    for child in v.entries.values().filter(|e| {
        !e.deleted() && e.parent() == Some(parent) && matches!(e.get("kind"), "field" | "login")
    }) {
        blocks.push((
            child.get("field_order").parse::<i64>().unwrap_or(0),
            Block::Entry(child.id),
        ));
    }
    blocks.sort_by_key(|(i, b)| {
        (
            *i,
            match b {
                Block::Entry(id) => *id,
                _ => Uuid::nil(),
            },
        )
    });
    blocks.into_iter().map(|(_, b)| b).collect()
}

fn place<T: Copy + PartialEq>(mut list: Vec<T>, source: T, beside: Option<(T, bool)>) -> Vec<T> {
    list.retain(|x| *x != source);
    let index = beside
        .and_then(|(target, after)| {
            list.iter()
                .position(|&x| x == target)
                .map(|i| i + usize::from(after))
        })
        .unwrap_or(list.len());
    list.insert(index, source);
    list
}

impl Cofre {
    pub(super) fn block(&self, b: Block) -> Option<DragBlock> {
        let v = self.vault.as_ref()?;
        let (kind, parent) = match b {
            Block::Builtin(id, key) => {
                let e = v
                    .entries
                    .get(&id)
                    .filter(|e| !e.deleted() && !e.get(key).is_empty())?;
                ("detail", Some(e.id))
            }
            Block::Entry(id) => {
                let e = v.entries.get(&id).filter(|e| !e.deleted())?;
                (
                    match e.get("kind") {
                        "client" => "client",
                        "category" => "category",
                        "device" => "device",
                        "field" | "login" => "detail",
                        _ => return None,
                    },
                    e.parent(),
                )
            }
        };
        Some(DragBlock {
            block: b,
            kind,
            parent,
        })
    }

    pub(super) fn apply_drop(&mut self, source: DragBlock, dest: DropAt) {
        let Some(src) = self.block(source.block) else {
            return;
        };
        let v = self.vault.as_ref().unwrap();
        let (parent, beside, group) = match dest {
            DropAt::Inside(id) => {
                let Some(t) = self.block(Block::Entry(id)) else {
                    return;
                };
                if !valid_inside(src.kind, t.kind) || src.parent == Some(id) {
                    return;
                }
                (Some(id), None, None)
            }
            DropAt::Beside(b, after) => {
                let Some(t) = self.block(b) else { return };
                if t.kind != src.kind || t.block == src.block {
                    return;
                }
                let group = match b {
                    Block::Entry(id) if t.kind == "client" => {
                        Some(v.entries[&id].get("type").to_owned())
                    }
                    _ => None,
                };
                (t.parent, Some((b, after)), group)
            }
            DropAt::End(kind, p) => {
                if kind != src.kind {
                    return;
                }
                (p, None, (kind == "client").then(String::new))
            }
            DropAt::Group(id) => {
                if src.kind != "client"
                    || id.is_some_and(|id| {
                        v.entries
                            .get(&id)
                            .is_none_or(|e| e.deleted() || e.get("kind") != "type")
                    })
                {
                    return;
                }
                (
                    None,
                    None,
                    Some(id.map_or_else(String::new, |id| id.to_string())),
                )
            }
        };
        if src.kind != "client" && parent.is_none() {
            return;
        }
        let mut next = v.clone();
        let mut block = src.block;
        if src.parent != parent {
            let dest = parent.unwrap();
            match src.block {
                Block::Entry(id) => {
                    if !next.move_into(id, dest, &self.author) {
                        return;
                    }
                }
                Block::Builtin(id, key) => {
                    let Some(&(_, title, format)) = LEGACY.iter().find(|x| x.0 == key) else {
                        return;
                    };
                    let e = &next.entries[&id];
                    let title = if key == "notes" && e.get("presentation") == "document" {
                        "Texto"
                    } else {
                        title
                    };
                    let mut field = Entry::new("field", title, Some(dest), &self.author);
                    field.set("field_format", format, &self.author);
                    field.set("value", e.get(key), &self.author);
                    next.entries
                        .get_mut(&id)
                        .unwrap()
                        .set(key, "", &self.author);
                    block = Block::Entry(next.insert(field));
                }
            }
        }
        if src.kind == "detail" {
            let parent = parent.unwrap();
            let ids = place(detail_blocks(v, parent), block, beside);
            for (i, b) in ids.into_iter().enumerate() {
                let target = match b {
                    Block::Entry(id) => (id, "field_order".to_owned()),
                    Block::Builtin(id, key) => (id, format!("@ord:field:{key}")),
                };
                next.entries.get_mut(&target.0).unwrap().set(
                    &target.1,
                    &i.to_string(),
                    &self.author,
                );
            }
        } else {
            if let Some(group) = &group
                && let Block::Entry(id) = block
            {
                next.entries
                    .get_mut(&id)
                    .unwrap()
                    .set("type", group, &self.author);
            }
            let rows = self
                .rows(src.kind, parent)
                .into_iter()
                .filter(|(_, _, _, row_group)| {
                    group.as_ref().is_none_or(|g| {
                        g == row_group
                            || g.is_empty()
                                && Uuid::parse_str(row_group)
                                    .ok()
                                    .and_then(|id| v.entries.get(&id))
                                    .is_none_or(Entry::deleted)
                    })
                })
                .map(|x| Block::Entry(x.0))
                .collect();
            for (i, b) in place(rows, block, beside).into_iter().enumerate() {
                if let Block::Entry(id) = b {
                    next.entries.get_mut(&id).unwrap().set(
                        &format!("@ord:{}", self.author),
                        &i.to_string(),
                        &self.author,
                    );
                }
            }
        }
        match self.save_vault(next) {
            Ok(()) => {
                if src.kind != "detail" {
                    self.set_order(Order::Custom);
                }
                self.shown = None;
                if let Block::Entry(id) = block
                    && matches!(src.kind, "category" | "device")
                {
                    self.jump_to(id);
                    self.jump = true;
                } else if src.kind == "detail" && src.parent != parent {
                    self.jump_to(parent.unwrap());
                    self.jump = true;
                }
                self.notice = "Bloco movido.".into();
            }
            Err(e) => self.error(e),
        }
    }
}

pub(super) fn valid_inside(source: &str, target: &str) -> bool {
    matches!(
        (source, target),
        ("category", "client") | ("device", "category") | ("detail", "device")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drops_before_after_or_at_end() {
        assert_eq!(place(vec![1, 2, 3], 1, Some((2, false))), vec![1, 2, 3]);
        assert_eq!(place(vec![1, 2, 3], 1, Some((2, true))), vec![2, 1, 3]);
        assert_eq!(place(vec![1, 2, 3], 3, Some((1, false))), vec![3, 1, 2]);
        assert_eq!(place(vec![1, 2, 3], 1, None), vec![2, 3, 1]);
    }
    #[test]
    fn imported_fields_share_the_order_with_custom_blocks() {
        let mut v = Vault::default();
        let e = v.insert(Entry::new("device", "Fictício", None, "test"));
        v.entries
            .get_mut(&e)
            .unwrap()
            .set("ip", "192.0.2.1", "test");
        let b = v.insert(Entry::new("field", "Teste", Some(e), "test"));
        assert_eq!(
            detail_blocks(&v, e),
            vec![Block::Builtin(e, "ip"), Block::Entry(b)]
        );
        v.entries
            .get_mut(&e)
            .unwrap()
            .set("@ord:field:ip", "1", "test");
        assert_eq!(
            detail_blocks(&v, e),
            vec![Block::Entry(b), Block::Builtin(e, "ip")]
        );
    }
}
