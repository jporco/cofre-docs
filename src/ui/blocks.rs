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

/// History is tied to a single unlocked vault and refuses to overwrite intervening edits.
pub(super) struct MoveHistory {
    before: BTreeMap<Uuid, Option<Entry>>,
    after: Uuid,
}

pub(super) fn tree_parent_ok(v: &Vault, source: Uuid, parent: Option<Uuid>) -> bool {
    v.entries
        .get(&source)
        .is_some_and(|e| !e.deleted() && e.get("kind") != "type")
        && tree_parent_path_ok(v, Some(source), parent)
}

pub(super) fn tree_parent_path_ok(
    v: &Vault,
    source: Option<Uuid>,
    mut parent: Option<Uuid>,
) -> bool {
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = parent {
        if source == Some(id) || !seen.insert(id) {
            return false;
        }
        let Some(e) = v
            .entries
            .get(&id)
            .filter(|e| !e.deleted() && e.get("kind") != "type")
        else {
            return false;
        };
        parent = e.parent();
    }
    true
}

pub(super) fn tree_children(v: &Vault, parent: Option<Uuid>) -> Vec<Block> {
    let mut rows: Vec<_> = v
        .entries
        .values()
        .filter(|e| e.parent() == parent && !e.deleted() && e.get("kind") != "type")
        .map(|e| {
            (
                e.get("@ord:tree")
                    .parse::<i64>()
                    .ok()
                    .or_else(|| e.get("field_order").parse().ok())
                    .unwrap_or(i64::MAX),
                e.get("name").to_lowercase(),
                Block::Entry(e.id),
            )
        })
        .collect();
    if let Some(parent) = parent
        && let Some(e) = v.entries.get(&parent)
    {
        for (idx, &(key, title, _)) in LEGACY.iter().enumerate() {
            if !e.get(key).is_empty() {
                let order = e
                    .get(&format!("@ord:field:{key}"))
                    .parse::<i64>()
                    .unwrap_or(idx as i64 - 10);
                rows.push((order, title.to_lowercase(), Block::Builtin(parent, key)));
            }
        }
    }
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    rows.into_iter().map(|(_, _, b)| b).collect()
}

fn tree_move(
    v: &Vault,
    b: Block,
    parent: Option<Uuid>,
    beside: Option<(Block, bool)>,
    author: &str,
) -> Option<(Vault, Block)> {
    if beside.is_some_and(|(target, _)| target == b || !tree_children(v, parent).contains(&target))
    {
        return None;
    }
    let mut next = v.clone();
    let src = match b {
        Block::Entry(id) => {
            if !tree_parent_ok(v, id, parent) {
                return None;
            }
            next.entries.get_mut(&id)?.set(
                "parent",
                &parent.map(|x| x.to_string()).unwrap_or_default(),
                author,
            );
            Block::Entry(id)
        }
        Block::Builtin(id, key) => {
            let e = v
                .entries
                .get(&id)
                .filter(|e| !e.deleted() && !e.get(key).is_empty())?;
            if parent == Some(id) {
                b
            } else {
                if !tree_parent_path_ok(v, None, parent) {
                    return None;
                }
                let &(_, title, format) = LEGACY.iter().find(|x| x.0 == key)?;
                let title = if key == "notes" && e.get("presentation") == "document" {
                    "Texto"
                } else {
                    title
                };
                let mut field = Entry::new("field", title, parent, author);
                field.set("field_format", format, author);
                field.set("value", e.get(key), author);
                next.entries.get_mut(&id)?.set(key, "", author);
                Block::Entry(next.insert(field))
            }
        }
    };
    for (i, row) in place(tree_children(v, parent), src, beside)
        .into_iter()
        .enumerate()
    {
        match row {
            Block::Entry(id) => {
                let e = next.entries.get_mut(&id)?;
                e.set("@ord:tree", &i.to_string(), author);
                if matches!(e.get("kind"), "field" | "login") {
                    e.set("field_order", &i.to_string(), author);
                }
            }
            Block::Builtin(id, key) => {
                next.entries
                    .get_mut(&id)?
                    .set(&format!("@ord:field:{key}"), &i.to_string(), author)
            }
        }
    }
    (next.entries != v.entries).then_some((next, src))
}

impl Cofre {
    pub(super) fn apply_tree_drop(
        &mut self,
        b: Block,
        target: Option<Block>,
        beside: Option<(Block, bool)>,
    ) {
        let Some(v) = self.vault.as_ref() else {
            return;
        };
        let moving = match target {
            Some(t @ Block::Builtin(owner, _)) => {
                if t == b || matches!(b,Block::Entry(id) if !tree_parent_ok(v,id,Some(owner))) {
                    return;
                }
                // A built-in row becomes a standalone field only when it needs its own children.
                let Block::Builtin(_, key) = t else {
                    return;
                };
                let e = &v.entries[&owner];
                let Some(&(_, title, format)) = LEGACY.iter().find(|x| x.0 == key) else {
                    return;
                };
                let title = if key == "notes" && e.get("presentation") == "document" {
                    "Texto"
                } else {
                    title
                };
                let mut field = Entry::new("field", title, Some(owner), &self.author);
                field.set("field_format", format, &self.author);
                field.set("value", e.get(key), &self.author);
                if let Some(i) = tree_children(v, Some(owner)).iter().position(|b| *b == t) {
                    field.set("@ord:tree", &i.to_string(), &self.author);
                    field.set("field_order", &i.to_string(), &self.author);
                }
                let mut temp = v.clone();
                temp.entries
                    .get_mut(&owner)
                    .unwrap()
                    .set(key, "", &self.author);
                let id = temp.insert(field);
                tree_move(&temp, b, Some(id), None, &self.author)
                    .map(|(next, selected)| (next, selected, Some(id)))
            }
            other => {
                let parent = other.and_then(|b| match b {
                    Block::Entry(id) => Some(id),
                    _ => None,
                });
                tree_move(v, b, parent, beside, &self.author)
                    .map(|(next, selected)| (next, selected, parent))
            }
        };
        let Some((next, selected, parent)) = moving else {
            return;
        };
        let history = v
            .entries
            .iter()
            .filter(|(id, e)| next.entries.get(id) != Some(e))
            .map(|(id, e)| (*id, Some(e.clone())))
            .chain(
                next.entries
                    .keys()
                    .filter(|id| !v.entries.contains_key(id))
                    .map(|id| (*id, None)),
            )
            .collect();
        match self.save_vault(next) {
            Ok(()) => {
                self.tree_history.push(MoveHistory {
                    before: history,
                    after: self.vault.as_ref().unwrap().revision,
                });
                if self.tree_history.len() > 15 {
                    self.tree_history.remove(0);
                }
                if let Some(parent) = parent {
                    self.tree_open.insert(parent);
                }
                self.tree_selected = Some(selected);
                self.notice = "Bloco movido.".into();
            }
            Err(e) => self.error(e),
        }
    }
    pub(super) fn can_undo_tree(&self) -> bool {
        self.tree_history
            .last()
            .zip(self.vault.as_ref())
            .is_some_and(|(h, v)| h.after == v.revision)
    }
    pub(super) fn undo_tree(&mut self) {
        if !self.can_undo_tree() {
            return;
        }
        let h = self.tree_history.pop().unwrap();
        let mut next = self.vault.as_ref().unwrap().clone();
        // Record restored values as new edits, so encrypted export/merge won't resurrect a move.
        for (id, old) in &h.before {
            let Some(e) = next.entries.get_mut(id) else {
                continue;
            };
            if let Some(old) = old {
                let keys: Vec<_> = e.fields.keys().chain(old.fields.keys()).cloned().collect();
                for k in keys {
                    e.set(&k, old.get(&k), &self.author);
                }
            } else {
                e.set("deleted", "1", &self.author);
            }
        }
        match self.save_vault(next) {
            Ok(()) => {
                let v = self.vault.as_ref().unwrap();
                if let Some(prev) = self.tree_history.last_mut() {
                    prev.after = v.revision;
                }
                if self.tree_selected.is_some_and(|b| self.block(b).is_none()) {
                    self.tree_selected = None;
                }
                self.notice = "Movimento desfeito.".into();
            }
            Err(e) => {
                self.tree_history.push(h);
                self.error(e);
            }
        }
    }
}

#[cfg(test)]
mod tree_tests {
    use super::*;
    #[test]
    fn any_item_can_contain_subfolders_and_cycles_are_rejected() {
        let mut v = Vault::default();
        let a = v.insert(Entry::new("client", "A", None, "test"));
        let b = v.insert(Entry::new("device", "B", None, "test"));
        let c = v.insert(Entry::new("login", "C", None, "test"));
        let (v, _) = tree_move(&v, Block::Entry(b), Some(a), None, "test").unwrap();
        let (v, _) = tree_move(&v, Block::Entry(c), Some(b), None, "test").unwrap();
        assert!(tree_move(&v, Block::Entry(a), Some(c), None, "test").is_none());
        let (v, _) = tree_move(&v, Block::Entry(c), None, None, "test").unwrap();
        assert_eq!(v.entries[&c].parent(), None);
        assert_eq!(v.entries[&b].parent(), Some(a));
    }
    #[test]
    fn imported_field_can_move_into_a_login() {
        let mut v = Vault::default();
        let a = v.insert(Entry::new("device", "A", None, "test"));
        let b = v.insert(Entry::new("login", "B", Some(a), "test"));
        v.entries
            .get_mut(&a)
            .unwrap()
            .set("ip", "192.0.2.1", "test");
        let (v, n) = tree_move(&v, Block::Builtin(a, "ip"), Some(b), None, "test").unwrap();
        let Block::Entry(n) = n else {
            panic!("expected attached field");
        };
        assert_eq!(v.entries[&a].get("ip"), "");
        assert_eq!(v.entries[&n].parent(), Some(b));
        assert_eq!(v.entries[&n].get("value"), "192.0.2.1");
    }
}
