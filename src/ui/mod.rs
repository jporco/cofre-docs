mod columns;
mod integration;
mod text_labels;
mod theme;
mod view;
use crate::{
    merge::{self, Plan},
    model::{Entry, Vault},
    storage::Store,
};
use chrono::Local;
use eframe::egui::{self, Align, Color32, RichText, ScrollArea, TextEdit, Ui};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Order {
    Name,
    Recent,
    Custom,
}
impl Order {
    fn load() -> Self {
        crate::sgc::staging()
            .and_then(|p| std::fs::read(p.join("order.json")).ok())
            .filter(|b| b.len() < 64)
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Self::Name)
    }
    fn save(self) -> anyhow::Result<()> {
        let dir = crate::sgc::staging()
            .ok_or_else(|| anyhow::anyhow!("Pasta de preferências indisponível."))?;
        columns::Columns::save_to(dir.join("order.json"), &self)
    }
}
const FIELD_TYPES: &[(&str, &str, &str)] = &[
    ("text", "Campo vazio", "Novo campo"),
    ("ip", "IP", "IP"),
    ("password", "Senha", "Senha"),
    ("name", "Nome", "Nome"),
    ("model", "Modelo", "Modelo"),
    ("version", "Versão", "Versão"),
    ("url", "Link", "Link"),
    ("note", "Texto longo", "Texto longo"),
];
fn field_default_name(format: &str) -> &str {
    FIELD_TYPES
        .iter()
        .find(|(kind, _, _)| *kind == format)
        .map_or("Novo campo", |(_, _, title)| *title)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Open,
    New,
    Import,
    Recover,
    RecoverySetup,
    ChangePassword,
    Export,
    Merge,
}
struct FileAction {
    mode: Mode,
    path: PathBuf,
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    new_password: Zeroizing<String>,
    remember: bool,
    recovery_opt_in: bool,
}
#[derive(Clone)]
struct Draft {
    items: BTreeMap<Uuid, Entry>,
    initial: BTreeMap<Uuid, Entry>,
    undo: VecDeque<BTreeMap<Uuid, Entry>>,
    redo: Vec<BTreeMap<Uuid, Entry>>,
}
impl Draft {
    fn new(items: BTreeMap<Uuid, Entry>) -> Self {
        Self {
            initial: items.clone(),
            items,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
    fn commit(&mut self, before: BTreeMap<Uuid, Entry>) {
        if before != self.items {
            if self.undo.len() == 40 {
                self.undo.pop_front();
            }
            self.undo.push_back(before);
            self.redo.clear();
        }
    }
    fn undo(&mut self) {
        if let Some(x) = self.undo.pop_back() {
            self.redo.push(std::mem::replace(&mut self.items, x));
        }
    }
    fn redo(&mut self) {
        if let Some(x) = self.redo.pop() {
            self.undo.push_back(std::mem::replace(&mut self.items, x));
        }
    }
    fn dirty(&self) -> bool {
        self.initial != self.items
    }
}
struct Review {
    plan: Option<Plan>,
    choices: Vec<Option<bool>>,
    show: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Leave {
    Edit,
    Lock,
    App,
}
enum Admin {
    Clients,
    Types,
    Integration,
    Security,
}
pub struct Cofre {
    window_size: crate::window_size::WindowSize,
    columns: columns::Columns,
    vault: Option<Vault>,
    store: Option<Store>,
    demo: bool,
    client: Option<Uuid>,
    category: Option<Uuid>,
    item: Option<Uuid>,
    query: String,
    cursor: usize,
    jump: bool,
    admin: Option<Admin>,
    file: Option<FileAction>,
    review: Option<Review>,
    draft: Option<Draft>,
    focus_new_field: Option<Uuid>,
    notice: String,
    author: String,
    shown: Option<Uuid>,
    delete: Option<Uuid>,
    clipboard: Option<arboard::Clipboard>,
    copied: Option<(Zeroizing<String>, Instant)>,
    idle: Instant,
    order: Order,
    create: Option<Entry>,
    leave: Option<Leave>,
    recovery_code: Option<Zeroizing<String>>,
    api: Option<crate::api::Api>,
    api_key: Option<crate::api::Credential>,
    api_scope: crate::api::Scope,
    api_regenerate: bool,
    dismiss_at: Option<Instant>,
}
impl Cofre {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        demo: bool,
        path: Option<PathBuf>,
        window_size: crate::window_size::WindowSize,
    ) -> Self {
        theme::set(&cc.egui_ctx);
        text_labels::load(&cc.egui_ctx);
        let mut s = Self {
            window_size,
            columns: columns::Columns::load(),
            vault: None,
            store: None,
            demo: false,
            client: None,
            category: None,
            item: None,
            query: String::new(),
            cursor: 0,
            jump: false,
            admin: None,
            file: None,
            review: None,
            draft: None,
            focus_new_field: None,
            notice: String::new(),
            author: "Operador local".into(),
            shown: None,
            delete: None,
            clipboard: None,
            copied: None,
            idle: Instant::now(),
            order: Order::load(),
            create: None,
            leave: None,
            recovery_code: None,
            api: None,
            api_key: None,
            api_scope: crate::api::Scope::Read,
            api_regenerate: false,
            dismiss_at: None,
        };
        if demo {
            s.demo();
        }
        if let Some(path) = path {
            s.file = Some(FileAction {
                mode: Mode::Import,
                path,
                password: Default::default(),
                confirm: Default::default(),
                new_password: Default::default(),
                remember: false,
                recovery_opt_in: true,
            });
        }
        if !demo
            && s.file.is_none()
            && let Ok(path) = crate::storage::local_path()
            && crate::storage::local_exists(&path).unwrap_or(false)
            && let Some(password) = crate::keyring::lookup()
            && crate::storage::prepare_local(&path).is_ok()
            && let Ok((store, vault)) = Store::open(&path, &password)
        {
            s.set_vault(vault, Some(store), false);
        }
        s
    }
    fn demo(&mut self) {
        self.set_vault(Vault::sample(), None, true);
        let v = self.vault.as_ref().unwrap();
        self.client = v
            .entries
            .values()
            .find(|e| e.get("kind") == "client")
            .map(|e| e.id);
        self.category = v
            .entries
            .values()
            .find(|e| e.get("name") == "Firewalls")
            .map(|e| e.id);
        self.item = v
            .entries
            .values()
            .find(|e| e.get("name") == "Firewall principal")
            .map(|e| e.id);
    }
    fn set_vault(&mut self, v: Vault, store: Option<Store>, demo: bool) {
        self.stop_integration();
        self.clear_clip();
        let key = store.as_ref().map(Store::integration).transpose();
        let mut key_error = None;
        self.api_key = match key {
            Ok(k) => k.flatten(),
            Err(e) => {
                key_error = Some(e);
                None
            }
        };
        self.api_scope = self
            .api_key
            .as_ref()
            .map_or(crate::api::Scope::Read, |k| k.scope);
        self.api_regenerate = false;
        self.vault = Some(v);
        self.store = store;
        self.demo = demo;
        self.client = None;
        self.category = None;
        self.item = None;
        self.draft = None;
        self.admin = None;
        self.query.clear();
        self.shown = None;
        self.idle = Instant::now();
        self.notice.clear();
        if let Some(e) = key_error {
            self.error(format!("Chave da integração indisponível: {e}"));
        }
    }
    fn local_action(&mut self, mode: Mode) {
        match crate::storage::local_path() {
            Ok(path) => self.prompt_file(mode, path),
            Err(e) => self.error(e),
        }
    }
    fn prompt_file(&mut self, mode: Mode, path: PathBuf) {
        self.file = Some(FileAction {
            mode,
            path,
            password: Default::default(),
            confirm: Default::default(),
            new_password: Default::default(),
            remember: false,
            recovery_opt_in: true,
        });
    }
    fn choose_file(&mut self, mode: Mode) {
        let d = rfd::FileDialog::new().add_filter("Cofre criptografado", &["cofre"]);
        let p = if mode == Mode::Export {
            d.set_file_name("cofre-docs.cofre").save_file()
        } else {
            d.pick_file()
        };
        if let Some(path) = p {
            self.prompt_file(mode, path);
        }
    }
    fn save_vault(&mut self, mut next: Vault) -> anyhow::Result<()> {
        let old = self.vault.as_ref().unwrap().revision;
        next.changed();
        if let Some(s) = &mut self.store {
            s.save(&next, old)?;
        }
        self.vault = Some(next);
        Ok(())
    }
    fn edit_selected(&mut self) {
        if let Some(id) = self.item.or(self.category).or(self.client)
            && let Some(kind) = self
                .vault
                .as_ref()
                .and_then(|v| v.entries.get(&id))
                .map(|e| e.get("kind").to_owned())
        {
            self.edit_entry(&kind, id);
        }
    }
    fn edit_entry(&mut self, kind: &str, id: Uuid) {
        if self.draft.as_ref().is_some_and(Draft::dirty) {
            self.notice = "Salve ou cancele a edição atual primeiro.".into();
            return;
        }
        self.navigate(kind, id);
        if kind == "device" {
            self.start_edit();
        } else {
            self.create = self
                .vault
                .as_ref()
                .and_then(|v| v.entries.get(&id))
                .filter(|e| !e.deleted())
                .cloned();
        }
    }
    fn start_edit(&mut self) {
        let Some(id) = self.item else {
            return;
        };
        let v = self.vault.as_ref().unwrap();
        let Some(e) = v.entries.get(&id).filter(|e| !e.deleted()) else {
            return;
        };
        let mut m = BTreeMap::from([(id, e.clone())]);
        m.extend(
            v.entries
                .values()
                .filter(|e| {
                    e.parent() == Some(id)
                        && !e.deleted()
                        && matches!(e.get("kind"), "login" | "field")
                })
                .map(|e| (e.id, e.clone())),
        );
        self.draft = Some(Draft::new(m));
    }
    fn add_typed_detail(&mut self, kind: &str, format: &str, title: &str) {
        let Some(parent) = self.item else {
            return;
        };
        if self.draft.is_none() {
            self.start_edit();
        }
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        if draft.items.get(&parent).is_none_or(Entry::deleted) {
            return;
        }
        let before = draft.items.clone();
        let mut entry = Entry::new(kind, title, Some(parent), &self.author);
        entry.set("field_format", format, &self.author);
        let next = draft
            .items
            .values()
            .filter_map(|e| e.get("field_order").parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        entry.set("field_order", &next.to_string(), &self.author);
        self.focus_new_field = Some(entry.id);
        draft.items.insert(entry.id, entry);
        draft.commit(before);
    }
    fn save_draft(&mut self) {
        let Some(d) = &self.draft else {
            return;
        };
        if d.items
            .values()
            .any(|e| !e.deleted() && e.get("name").trim().is_empty())
        {
            self.notice = "Preencha o nome dos itens.".into();
            return;
        }
        let mut next = self.vault.as_ref().unwrap().clone();
        next.entries.extend(d.items.clone());
        match self.save_vault(next) {
            Ok(()) => {
                self.draft = None;
                self.focus_new_field = None;
                self.shown = None;
                self.notice = "Alterações salvas.".into();
            }
            Err(e) => self.error(e),
        }
    }
    fn has_unsaved_edit(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::dirty)
            || self.create.as_ref().is_some_and(|e| {
                self.vault
                    .as_ref()
                    .and_then(|v| v.entries.get(&e.id))
                    .map_or(
                        e.get("name")
                            != match e.get("kind") {
                                "field" => field_default_name(e.get("field_format")),
                                "login" => "Novo login",
                                _ => "Novo item",
                            }
                            || !e.get("value").is_empty()
                            || !e.get("username").is_empty()
                            || !e.get("password").is_empty()
                            || !e.get("color").is_empty()
                            || !e.get("notes").is_empty()
                            || !e.get("type").is_empty(),
                        |old| {
                            old.fields.iter().any(|(k, _)| old.get(k) != e.get(k))
                                || e.fields.iter().any(|(k, _)| old.get(k) != e.get(k))
                        },
                    )
            })
    }
    fn discard_edit(&mut self) {
        self.focus_new_field = None;
        if self.draft.take().is_some()
            && self.item.is_some_and(|id| {
                self.vault
                    .as_ref()
                    .is_none_or(|v| !v.entries.contains_key(&id))
            })
        {
            self.item = None;
        }
        self.create = None;
        self.delete = None;
    }
    fn save_cadastro(&mut self) -> bool {
        let Some(e) = self.create.take() else {
            return true;
        };
        if e.get("name").trim().is_empty() {
            self.notice = "Preencha o nome.".into();
            self.create = Some(e);
            return false;
        }
        let id = e.id;
        let kind = e.get("kind").to_owned();
        let mut v = self.vault.as_ref().unwrap().clone();
        v.insert(e.clone());
        match self.save_vault(v) {
            Ok(()) => {
                if self.admin.is_none() && !matches!(kind.as_str(), "field" | "login") {
                    self.navigate(&kind, id);
                }
                self.notice = "Alterações salvas.".into();
                true
            }
            Err(e_save) => {
                self.error(e_save);
                self.create = Some(e);
                false
            }
        }
    }
    fn finish_leave(&mut self, ctx: &egui::Context, leave: Leave) {
        self.leave = None;
        self.discard_edit();
        match leave {
            Leave::Edit => {}
            Leave::Lock => self.lock(),
            Leave::App => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
    fn error(&mut self, e: impl std::fmt::Display) {
        self.notice = e.to_string();
    }
    fn clear_clip(&mut self) {
        if let Some((text, _)) = self.copied.take()
            && let Some(c) = &mut self.clipboard
        {
            let current = c.get_text().ok().map(Zeroizing::new);
            if current
                .as_ref()
                .is_some_and(|value| value.as_str() == text.as_str())
            {
                let _ = c.clear();
            }
        }
    }
    fn copy_secret(&mut self, value: &str) {
        self.clear_clip();
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        if let Some(c) = &mut self.clipboard
            && c.set_text(value.to_owned()).is_ok()
        {
            self.copied = Some((Zeroizing::new(value.to_owned()), Instant::now()));
            self.notice =
                "Senha copiada por até 30 s. O histórico do sistema pode guardar cópias.".into();
        } else {
            self.notice = "O ambiente não permitiu copiar a senha.".into();
        }
    }
    fn lock(&mut self) {
        self.focus_new_field = None;
        self.recovery_code = None;
        self.stop_integration();
        self.api_key = None;
        self.api_regenerate = false;
        self.dismiss_at = None;
        self.clear_clip();
        self.vault = None;
        self.store = None;
        self.draft = None;
        self.review = None;
        self.query.clear();
        self.shown = None;
        self.admin = None;
        self.file = None;
        self.leave = None;
        self.create = None;
        self.delete = None;
        self.notice.clear();
    }
    fn navigate(&mut self, kind: &str, id: Uuid) {
        if self.draft.as_ref().is_some_and(Draft::dirty) {
            self.notice = "Salve ou cancele a edição antes de trocar de ficha.".into();
            return;
        }
        self.draft = None;
        self.shown = None;
        match kind {
            "client" => {
                self.client = Some(id);
                self.category = None;
                self.item = None;
            }
            "category" => {
                self.category = Some(id);
                self.item = None;
            }
            _ => self.item = Some(id),
        }
    }
    fn results(&self) -> Vec<Uuid> {
        if self.query.trim().is_empty() {
            return vec![];
        }
        let q = self.query.trim().to_lowercase();
        let v = self.vault.as_ref().unwrap();
        let mut ids = Vec::new();
        for e in v.entries.values().filter(|e| !e.deleted()) {
            if !e.fields.iter().any(|(k, f)| {
                matches!(
                    k.as_str(),
                    "name" | "ip" | "url" | "username" | "notes" | "model" | "value"
                ) && f.value.to_lowercase().contains(&q)
            }) {
                continue;
            }
            let mut node = e;
            if matches!(node.get("kind"), "login" | "field") {
                let Some(parent) = node.parent().and_then(|id| v.entries.get(&id)) else {
                    continue;
                };
                node = parent;
            }
            let mut chain = Some(node);
            let mut live = true;
            for _ in 0..4 {
                if let Some(p) = chain {
                    live &= !p.deleted();
                    chain = p.parent().and_then(|id| v.entries.get(&id));
                }
            }
            if live
                && matches!(node.get("kind"), "client" | "category" | "device")
                && !ids.contains(&node.id)
            {
                ids.push(node.id);
            }
        }
        ids.sort_by_key(|id| v.entries[id].get("name").to_lowercase());
        ids
    }
    fn jump_to(&mut self, id: Uuid) {
        if self.draft.as_ref().is_some_and(Draft::dirty) {
            return;
        }
        let v = self.vault.as_ref().unwrap();
        let Some(e) = v.entries.get(&id) else {
            return;
        };
        let kind = e.get("kind");
        let (c, g, d) = match kind {
            "client" => (Some(id), None, None),
            "category" => (e.parent(), Some(id), None),
            _ => (
                e.parent()
                    .and_then(|x| v.entries.get(&x))
                    .and_then(Entry::parent),
                e.parent(),
                Some(id),
            ),
        };
        self.client = c;
        self.category = g;
        self.item = d;
        self.shown = None;
        self.admin = None;
        self.draft = None;
    }
    fn set_order(&mut self, order: Order) {
        if self.order != order {
            self.order = order;
            if let Err(e) = order.save() {
                self.error(e);
            }
        }
    }
    fn rows(&self, kind: &str, parent: Option<Uuid>) -> Vec<(Uuid, String, String, String)> {
        let v = self.vault.as_ref().unwrap();
        let mut rows: Vec<_> = v
            .entries
            .values()
            .filter(|e| e.get("kind") == kind && e.parent() == parent && !e.deleted())
            .collect();
        match self.order {
            Order::Name => rows.sort_by_key(|e| e.get("name").to_lowercase()),
            Order::Recent => {
                rows.sort_by_key(|e| std::cmp::Reverse(e.modified().map(|f| f.changed)))
            }
            Order::Custom => rows.sort_by_key(|e| {
                (
                    e.get(&format!("@ord:{}", self.author))
                        .parse::<i32>()
                        .unwrap_or(i32::MAX),
                    e.get("name").to_lowercase(),
                )
            }),
        }
        rows.into_iter()
            .map(|e| {
                (
                    e.id,
                    e.get("name").into(),
                    e.get("color").into(),
                    e.get("type").into(),
                )
            })
            .collect()
    }
    fn move_into(&mut self, id: Uuid, dest: Uuid) {
        let mut v = self.vault.as_ref().unwrap().clone();
        if !v.move_into(id, dest, &self.author) {
            return;
        }
        match self.save_vault(v) {
            Ok(()) => {
                let v = self.vault.as_ref().unwrap();
                let moved = &v.entries[&id];
                if matches!(moved.get("kind"), "field" | "login") {
                    self.shown = None;
                } else if self.item == Some(id) || self.category == Some(id) {
                    let category = if moved.get("kind") == "category" {
                        id
                    } else {
                        dest
                    };
                    self.client = v.entries[&category].parent();
                    self.category = Some(category);
                    self.item = (moved.get("kind") == "device").then_some(id);
                }
                self.notice = "Movido.".into();
            }
            Err(e) => self.error(e),
        }
    }
    fn reorder_details(&mut self, mut ids: Vec<Uuid>, from: Uuid, to: Uuid) {
        if !Self::move_in_list(&mut ids, from, to) {
            return;
        }
        let mut v = self.vault.as_ref().unwrap().clone();
        for (i, id) in ids.into_iter().enumerate() {
            v.entries
                .get_mut(&id)
                .unwrap()
                .set("field_order", &i.to_string(), &self.author);
        }
        if let Err(e) = self.save_vault(v) {
            self.error(e);
        }
    }
    fn move_in_list(ids: &mut Vec<Uuid>, from: Uuid, to: Uuid) -> bool {
        if from == to {
            return false;
        }
        let (Some(a), Some(b)) = (
            ids.iter().position(|x| *x == from),
            ids.iter().position(|x| *x == to),
        ) else {
            return false;
        };
        ids.remove(a);
        ids.insert(b, from);
        true
    }
    fn reorder(&mut self, kind: &str, parent: Option<Uuid>, from: Uuid, to: Uuid) {
        let mut ids: Vec<_> = self.rows(kind, parent).into_iter().map(|x| x.0).collect();
        if !Self::move_in_list(&mut ids, from, to) {
            return;
        }
        let mut v = self.vault.as_ref().unwrap().clone();
        for (i, id) in ids.into_iter().enumerate() {
            v.entries.get_mut(&id).unwrap().set(
                &format!("@ord:{}", self.author),
                &i.to_string(),
                &self.author,
            );
        }
        match self.save_vault(v) {
            Ok(()) => self.set_order(Order::Custom),
            Err(e) => self.error(e),
        }
    }
}
impl Drop for Cofre {
    fn drop(&mut self) {
        self.stop_integration();
        self.clear_clip();
    }
}
