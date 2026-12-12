// Domain objects are independent of the UI and OS.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
use zeroize::Zeroize;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Zeroize)]
#[zeroize(drop)]
pub struct Field {
    pub value: String,
    #[zeroize(skip)]
    pub changed: DateTime<Utc>,
    pub author: String,
    #[zeroize(skip)]
    pub version: Uuid,
    #[zeroize(skip)]
    pub parents: BTreeSet<Uuid>,
}
impl Field {
    pub fn edited(previous: Option<&Self>, value: impl Into<String>, author: &str) -> Self {
        let mut parents = BTreeSet::new();
        if let Some(p) = previous {
            parents.extend(&p.parents);
            parents.insert(p.version);
        }
        Self {
            value: value.into(),
            changed: Utc::now(),
            author: author.into(),
            version: Uuid::new_v4(),
            parents,
        }
    }
    pub fn resolved(local: &Self, other: &Self, selected: &Self, author: &str) -> Self {
        let mut f = Self::edited(Some(local), selected.value.clone(), author);
        f.parents.extend(&other.parents);
        f.parents.insert(other.version);
        f
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub id: Uuid,
    pub fields: BTreeMap<String, Field>,
}
impl Default for Entry {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            fields: BTreeMap::new(),
        }
    }
}
impl Entry {
    pub fn new(kind: &str, name: &str, parent: Option<Uuid>, author: &str) -> Self {
        let mut e = Self::default();
        e.set("kind", kind, author);
        e.set("name", name, author);
        if let Some(p) = parent {
            e.set("parent", &p.to_string(), author);
        }
        e
    }
    pub fn get(&self, k: &str) -> &str {
        self.fields.get(k).map(|f| f.value.as_str()).unwrap_or("")
    }
    pub fn set(&mut self, k: &str, v: &str, author: &str) {
        if self.get(k) != v {
            self.fields
                .insert(k.into(), Field::edited(self.fields.get(k), v, author));
        }
    }
    pub fn modified(&self) -> Option<&Field> {
        self.fields
            .iter()
            .filter(|(key, _)| !key.starts_with("@ord:"))
            .map(|(_, f)| f)
            .max_by_key(|f| f.changed)
    }
    pub fn deleted(&self) -> bool {
        self.get("deleted") == "1"
    }
    pub fn parent(&self) -> Option<Uuid> {
        Uuid::parse_str(self.get("parent")).ok()
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Vault {
    pub id: Uuid,
    pub revision: Uuid,
    pub modified: DateTime<Utc>,
    pub entries: BTreeMap<Uuid, Entry>,
}
impl Default for Vault {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            revision: Uuid::new_v4(),
            modified: Utc::now(),
            entries: BTreeMap::new(),
        }
    }
}
impl Vault {
    pub fn insert(&mut self, e: Entry) -> Uuid {
        let id = e.id;
        self.entries.insert(id, e);
        id
    }
    pub fn move_into(&mut self, id: Uuid, dest: Uuid, author: &str) -> bool {
        let (Some(node), Some(container)) = (self.entries.get(&id), self.entries.get(&dest)) else {
            return false;
        };
        if node.deleted()
            || container.deleted()
            || node.parent() == Some(dest)
            || !matches!(
                (node.get("kind"), container.get("kind")),
                ("category", "client") | ("device", "category") | ("field" | "login", "device")
            )
        {
            return false;
        }
        let detail = matches!(node.get("kind"), "field" | "login");
        let order = if detail {
            self.entries
                .values()
                .filter(|e| !e.deleted() && e.parent() == Some(dest))
                .filter_map(|e| e.get("field_order").parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                .saturating_add(1)
        } else {
            0
        };
        let node = self.entries.get_mut(&id).unwrap();
        node.set("parent", &dest.to_string(), author);
        if detail {
            node.set("field_order", &order.to_string(), author);
        }
        true
    }
    pub fn changed(&mut self) {
        self.revision = Uuid::new_v4();
        self.modified = Utc::now();
    }
    pub fn sample() -> Self {
        let mut v = Self::default();
        let a = "Demonstração";
        let t = v.insert(Entry::new("type", "Empresas", None, a));
        let mut c = Entry::new("client", "Empresa Aurora", None, a);
        c.set("type", &t.to_string(), a);
        let c = v.insert(c);
        for (name, color) in [
            ("Firewalls", "#F07869"),
            ("Roteadores", "#EDA66D"),
            ("Switches", "#4EC6AD"),
            ("APs", "#49BFE5"),
            ("Servidores", "#689DFC"),
            ("Estações", "#B795F1"),
            ("Backups", "#C891B5"),
        ] {
            let mut g = Entry::new("category", name, Some(c), a);
            g.set("color", color, a);
            let g = v.insert(g);
            let mut e = Entry::new(
                "device",
                if name == "Firewalls" {
                    "Firewall principal"
                } else {
                    name
                },
                Some(g),
                a,
            );
            if name == "Firewalls" {
                e.set("ip", "192.0.2.10", a);
                e.set("url", "https://firewall.example", a);
                e.set("notes", "Exemplo fictício. Acesso pela rede interna.", a);
            }
            let dev = v.insert(e);
            if name == "Firewalls" {
                let mut l = Entry::new("login", "Painel", Some(dev), a);
                l.set("username", "operador", a);
                l.set("password", "APENAS-DEMO-SEM-VALOR", a);
                v.insert(l);
            }
        }
        v
    }
}

#[cfg(test)]
mod organization_tests {
    use super::*;

    #[test]
    fn moving_a_category_preserves_descendants_and_rejects_unrelated_targets() {
        let mut v = Vault::default();
        let c1 = v.insert(Entry::new("client", "A", None, "test"));
        let c2 = v.insert(Entry::new("client", "B", None, "test"));
        let cat = v.insert(Entry::new("category", "Pasta", Some(c1), "test"));
        let item = v.insert(Entry::new("device", "Ficha", Some(cat), "test"));
        let copy = v.insert(Entry::new("category", "Destino", Some(c2), "test"));
        let other = v.insert(Entry::new("device", "Outra ficha", Some(copy), "test"));
        let login = v.insert(Entry::new("login", "Acesso", Some(item), "test"));
        assert!(!v.move_into(cat, item, "test"));
        assert!(!v.move_into(item, c2, "test"));
        assert!(v.move_into(cat, c2, "test"));
        assert_eq!(v.entries[&item].parent(), Some(cat));
        assert!(v.move_into(item, copy, "test"));
        assert!(v.move_into(login, other, "test"));
        assert_eq!(v.entries[&login].parent(), Some(other));
        assert!(!v.move_into(login, other, "test"));
        v.entries
            .get_mut(&item)
            .unwrap()
            .set("deleted", "1", "test");
        assert!(!v.move_into(login, item, "test"));
    }
}
