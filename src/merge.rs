use crate::model::{Field, Vault};
use anyhow::{Result, ensure};
use uuid::Uuid;

pub struct Conflict {
    pub id: Uuid,
    pub key: String,
    pub local: Field,
    pub incoming: Field,
    pub manual: bool,
}
impl Conflict {
    pub fn newer_incoming(&self) -> bool {
        self.incoming.changed > self.local.changed
    }
}
pub struct Plan {
    pub result: Vault,
    pub conflicts: Vec<Conflict>,
    pub accepted: usize,
}

pub fn compare(local: &Vault, incoming: &Vault) -> Result<Plan> {
    ensure!(
        local.id == incoming.id,
        "Arquivos de cofres diferentes. Use uma cópia do mesmo cofre."
    );
    let mut plan = Plan {
        result: local.clone(),
        conflicts: Vec::new(),
        accepted: 0,
    };
    for (id, other) in &incoming.entries {
        let Some(current) = plan.result.entries.get_mut(id) else {
            plan.result.entries.insert(*id, other.clone());
            plan.accepted += 1;
            continue;
        };
        // Concurrent deletion versus edit must not silently discard the edited branch.
        let divergent_deletion = (current.deleted()
            && !other.deleted()
            && other.fields.iter().any(|(k, b)| {
                k != "deleted"
                    && current
                        .fields
                        .get(k)
                        .is_none_or(|a| a.version != b.version && !a.parents.contains(&b.version))
            }))
            || (!current.deleted()
                && other.deleted()
                && current.fields.iter().any(|(k, a)| {
                    k != "deleted"
                        && other.fields.get(k).is_none_or(|b| {
                            b.version != a.version && !b.parents.contains(&a.version)
                        })
                }));
        if divergent_deletion {
            let fallback = |e: &crate::model::Entry| {
                let mut f = e.modified().expect("a stored entry has a kind").clone();
                f.value = if e.deleted() { "1" } else { "" }.into();
                f
            };
            plan.conflicts.push(Conflict {
                id: *id,
                key: "deleted".into(),
                local: current
                    .fields
                    .get("deleted")
                    .cloned()
                    .unwrap_or_else(|| fallback(current)),
                incoming: other
                    .fields
                    .get("deleted")
                    .cloned()
                    .unwrap_or_else(|| fallback(other)),
                manual: true,
            });
        }
        for (key, b) in &other.fields {
            if key == "deleted" && divergent_deletion {
                continue;
            }
            let Some(a) = current.fields.get(key) else {
                current.fields.insert(key.clone(), b.clone());
                plan.accepted += 1;
                continue;
            };
            if a.version == b.version || a.parents.contains(&b.version) {
                continue;
            }
            if b.parents.contains(&a.version) {
                current.fields.insert(key.clone(), b.clone());
                plan.accepted += 1;
            } else if a.value == b.value {
                current
                    .fields
                    .insert(key.clone(), Field::resolved(a, b, a, &a.author));
                plan.accepted += 1;
            } else {
                plan.conflicts.push(Conflict {
                    id: *id,
                    key: key.clone(),
                    local: a.clone(),
                    incoming: b.clone(),
                    manual: key == "deleted" || a.changed == b.changed,
                });
            }
        }
    }
    Ok(plan)
}
impl Plan {
    pub fn resolve(mut self, choices: &[Option<bool>], author: &str) -> Result<Vault> {
        ensure!(choices.len() == self.conflicts.len(), "Revisão incompleta.");
        for (c, pick) in self.conflicts.iter().zip(choices) {
            let Some(incoming) = pick else {
                anyhow::bail!("Escolha uma versão para cada conflito.");
            };
            let selected = if *incoming { &c.incoming } else { &c.local };
            self.result
                .entries
                .get_mut(&c.id)
                .expect("known entry")
                .fields
                .insert(
                    c.key.clone(),
                    Field::resolved(&c.local, &c.incoming, selected, author),
                );
        }
        self.result.changed();
        Ok(self.result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;
    #[test]
    fn combines_independent_fields_and_resolves_divergence() -> Result<()> {
        let mut base = Vault::default();
        let id = base.insert(Entry::new("device", "Exemplo", None, "A"));
        let mut a = base.clone();
        let mut b = base;
        a.entries.get_mut(&id).unwrap().set("ip", "192.0.2.1", "A");
        b.entries.get_mut(&id).unwrap().set("notes", "Passo 1", "B");
        let v = compare(&a, &b)?.resolve(&[], "A")?;
        assert_eq!(v.entries[&id].get("notes"), "Passo 1");
        assert_eq!(v.entries[&id].get("ip"), "192.0.2.1");
        let mut a = v.clone();
        let mut b = v;
        a.entries.get_mut(&id).unwrap().set("ip", "192.0.2.2", "A");
        b.entries.get_mut(&id).unwrap().set("ip", "192.0.2.3", "B");
        let p = compare(&a, &b)?;
        assert_eq!(p.conflicts.len(), 1);
        let resolved = p.resolve(&[Some(true)], "A")?;
        assert_eq!(resolved.entries[&id].get("ip"), "192.0.2.3");
        assert!(compare(&resolved, &a)?.conflicts.is_empty());
        assert!(compare(&a, &Vault::default()).is_err());
        Ok(())
    }
    #[test]
    fn concurrent_delete_requires_review() -> Result<()> {
        let mut a = Vault::default();
        let id = a.insert(Entry::new("device", "Exemplo", None, "A"));
        let mut b = a.clone();
        a.entries.get_mut(&id).unwrap().set("deleted", "1", "A");
        b.entries
            .get_mut(&id)
            .unwrap()
            .set("notes", "Nova nota", "B");
        let p = compare(&a, &b)?;
        assert!(p.conflicts.iter().any(|x| x.key == "deleted" && x.manual));
        let v = p.resolve(&[Some(true)], "A")?;
        assert!(!v.entries[&id].deleted());
        assert_eq!(v.entries[&id].get("notes"), "Nova nota");
        Ok(())
    }
}
