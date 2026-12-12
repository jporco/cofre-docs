use crate::model::{Entry, Vault};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct Import {
    formato: u32,
    clientes: Vec<Client>,
    firewalls: Vec<Firewall>,
    servidores: Vec<Server>,
}
#[derive(Deserialize)]
struct Client {
    id: u64,
    nome: String,
}
#[derive(Deserialize)]
struct Firewall {
    id: u64,
    cliente_id: u64,
    marca: Option<String>,
    modelo: Option<String>,
    ip_gerencia: Option<String>,
    porta_gerencia: Option<serde_json::Value>,
    firmware_versao: Option<String>,
}
#[derive(Deserialize)]
struct Server {
    id: u64,
    cliente_id: u64,
    hostname: Option<String>,
    marca_modelo: Option<String>,
    sistema_operacional: Option<String>,
    os: Option<String>,
    ip_interno: Option<String>,
    ip: Option<String>,
    is_vm: Option<serde_json::Value>,
}

const SRC: &str = "Importação SGC";
const ID: &str = "@sgc-id";
pub fn staging() -> Option<PathBuf> {
    let d = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(d.join("cofre-docs"))
}

fn write(
    v: &mut Vault,
    kind: &str,
    src: &str,
    name: &str,
    parent: Option<Uuid>,
    fields: &[(&str, &str)],
) -> bool {
    if v.entries.values().any(|e| e.get(ID) == src) {
        return false;
    }
    let mut e = Entry::new(kind, name, parent, SRC);
    e.set(ID, src, SRC);
    for (name, value) in fields {
        e.set(name, value.trim(), SRC);
    }
    v.insert(e);
    true
}
fn id_for(v: &Vault, src: &str) -> Option<Uuid> {
    v.entries
        .values()
        .find(|e| !e.deleted() && e.get(ID) == src)
        .map(|e| e.id)
}
fn first<'a>(a: Option<&'a str>, b: Option<&'a str>) -> &'a str {
    a.filter(|s| !s.trim().is_empty())
        .or(b)
        .unwrap_or_default()
        .trim()
}
fn merge(v: &mut Vault, bytes: &[u8]) -> Result<[usize; 3]> {
    let u: Import = serde_json::from_slice(bytes).context("Inventário incompatível")?;
    ensure!(
        u.formato == 1 && !u.clientes.is_empty(),
        "Inventário incompatível."
    );
    write(
        v,
        "type",
        "type:contrato",
        "Clientes de contrato",
        None,
        &[],
    );
    let ty = id_for(v, "type:contrato")
        .context("Restaure o tipo Clientes de contrato antes de importar.")?
        .to_string();
    let mut map = BTreeMap::new();
    let mut counts = [0; 3];
    for c in u.clientes {
        let key = format!("cliente:{}", c.id);
        let name = if c.nome.trim().is_empty() {
            format!("Cliente {}", c.id)
        } else {
            c.nome
        };
        counts[0] += usize::from(write(v, "client", &key, &name, None, &[("type", &ty)]));
        if let Some(id) = id_for(v, &key) {
            map.insert(c.id, id);
        }
    }
    for f in u.firewalls {
        let Some(&parent) = map.get(&f.cliente_id) else {
            continue;
        };
        let group = format!("firewalls:{}", f.cliente_id);
        write(
            v,
            "category",
            &group,
            "Firewalls",
            Some(parent),
            &[("color", "#F07869")],
        );
        let Some(group) = id_for(v, &group) else {
            continue;
        };
        let model = format!(
            "{} {}",
            f.marca.as_deref().unwrap_or_default(),
            f.modelo.as_deref().unwrap_or_default()
        );
        let name = if model.trim().is_empty() {
            format!("Firewall {}", f.id)
        } else {
            model.trim().to_string()
        };
        let port = f
            .porta_gerencia
            .and_then(|p| {
                p.as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| p.as_str().map(str::to_owned))
            })
            .unwrap_or_default();
        counts[1] += usize::from(write(
            v,
            "device",
            &format!("firewall:{}", f.id),
            &name,
            Some(group),
            &[
                ("ip", f.ip_gerencia.as_deref().unwrap_or_default()),
                ("model", model.trim()),
                (
                    "notes",
                    &[
                        (!port.is_empty()).then(|| format!("Porta: {port}")),
                        f.firmware_versao
                            .filter(|s| !s.is_empty())
                            .map(|s| format!("Firmware: {s}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                ),
            ],
        ));
    }
    for s in u.servidores {
        let Some(&parent) = map.get(&s.cliente_id) else {
            continue;
        };
        let group = format!("servidores:{}", s.cliente_id);
        write(
            v,
            "category",
            &group,
            "Servidores",
            Some(parent),
            &[("color", "#689DFC")],
        );
        let Some(group) = id_for(v, &group) else {
            continue;
        };
        let model = s.marca_modelo.as_deref().unwrap_or_default();
        let name = first(s.hostname.as_deref(), Some(model));
        let name = if name.is_empty() {
            format!("Servidor {}", s.id)
        } else {
            name.to_owned()
        };
        let os = first(s.sistema_operacional.as_deref(), s.os.as_deref());
        let vm = s.is_vm.is_some_and(|v| {
            v.as_bool() == Some(true) || v.as_u64() == Some(1) || v.as_str() == Some("1")
        });
        let notes = [
            (!os.is_empty()).then(|| format!("Sistema: {os}")),
            vm.then(|| "Máquina virtual".into()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        counts[2] += usize::from(write(
            v,
            "device",
            &format!("servidor:{}", s.id),
            &name,
            Some(group),
            &[
                ("ip", first(s.ip_interno.as_deref(), s.ip.as_deref())),
                ("model", model),
                ("notes", &notes),
            ],
        ));
    }
    Ok(counts)
}

pub fn load(v: &mut Vault) -> Result<[usize; 3]> {
    let d = staging().context("Pasta local indisponível.")?;
    let file = d.join("sgc-inventario.cms");
    ensure!(
        std::fs::metadata(&file)?.len() <= 2_000_000,
        "Inventário maior que o limite."
    );
    let out = std::process::Command::new("openssl")
        .args(["cms", "-decrypt", "-binary", "-inform", "DER", "-in"])
        .arg(&file)
        .arg("-inkey")
        .arg(d.join("sgc-import-key.pem"))
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()?;
    let bytes = Zeroizing::new(out.stdout);
    ensure!(
        out.status.success(),
        "Não foi possível conferir a integridade do inventário."
    );
    merge(v, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_allowlisted_fields_without_duplicates() -> Result<()> {
        let mut v = Vault::default();
        let sample = br#"{"formato":1,"clientes":[{"id":1,"nome":"Teste"}],"firewalls":[{"id":5,"cliente_id":1,"modelo":"Teste FW","senha":"nao importar"}],"servidores":[{"id":6,"cliente_id":1,"hostname":"Teste VM","is_vm":1}]}"#;
        assert_eq!(merge(&mut v, sample)?, [1, 1, 1]);
        assert_eq!(merge(&mut v, sample)?, [0, 0, 0]);
        assert!(!serde_json::to_string(&v)?.contains("nao importar"));
        Ok(())
    }
}
