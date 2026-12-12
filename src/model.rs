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
