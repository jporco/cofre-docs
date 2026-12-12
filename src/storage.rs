// Everything persisted, including metadata and passwords, lives inside SQLCipher.
use crate::{api::Credential, model::Vault};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;

pub struct Store {
    conn: Connection,
    pub path: PathBuf,
}
fn keyed(path: &Path, password: &str, readonly: bool) -> Result<Connection> {
    ensure!(!password.is_empty(), "Informe a senha do arquivo.");
    let flags = if readonly {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let c = Connection::open_with_flags(path, flags)?;
    ensure!(password.len() <= 4096, "Senha muito longa.");
    // SQLCipher copies the passphrase into the connection; no SQL string interpolation.
    // The handle is live and only accessed in this thread, and the byte buffer lives through the call.
    let rc = unsafe {
        rusqlite::ffi::sqlite3_key(c.handle(), password.as_ptr().cast(), password.len() as i32)
    };
    ensure!(
        rc == rusqlite::ffi::SQLITE_OK,
        "Não foi possível configurar a chave."
    );
    let ver: String = c
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .context("SQLCipher obrigatório")?;
    ensure!(!ver.is_empty(), "Criptografia indisponível.");
    c.execute_batch(
        "PRAGMA cipher_memory_security=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
    )?;
    c.busy_timeout(Duration::from_secs(2))?;
    Ok(c)
}
fn read(c: &Connection) -> Result<(Vault, u32)> {
    let (version, bytes): (u32, Vec<u8>) = c
        .query_row(
            "SELECT schema_version, payload FROM vault_state WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| anyhow::anyhow!("Senha incorreta, arquivo incompatível ou danificado."))?;
    let bytes = Zeroizing::new(bytes);
    ensure!(version == 1, "Versão de arquivo incompatível.");
    let vault: Vault = serde_json::from_slice(&bytes).context("Formato interno inválido")?;
    ensure!(
        vault
            .entries
            .iter()
            .all(|(id, e)| *id == e.id && !e.fields.is_empty()),
        "Estrutura do cofre inválida."
    );
    Ok((vault, version))
}
impl Store {
    pub fn create(path: &Path, password: &str, data: &Vault) -> Result<Self> {
        ensure!(
            password.chars().count() >= 12,
            "Use uma senha mestra de pelo menos 12 caracteres."
        );
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let tmp = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
        let conn = keyed(&tmp, password, false)?;
        conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; CREATE TABLE vault_state(singleton INTEGER PRIMARY KEY CHECK(singleton=1),schema_version INTEGER NOT NULL,payload BLOB NOT NULL);")?;
        let bytes = Zeroizing::new(serde_json::to_vec(data)?);
        conn.execute(
            "INSERT INTO vault_state VALUES(1,1,?1)",
            params![bytes.as_slice()],
        )?;
        conn.close().map_err(|(_, e)| e)?;
        fs::File::open(&tmp)?.sync_all()?;
        tmp.persist_noclobber(path)
            .context("O arquivo já existe ou não pode ser criado")?;
        #[cfg(unix)]
        let _ = fs::File::open(dir).and_then(|f| f.sync_all());
        Ok(Self::open(path, password)?.0)
    }
    pub fn open(path: &Path, password: &str) -> Result<(Self, Vault)> {
        let conn = keyed(path, password, false)?;
        let (v, _) = read(&conn)?;
        conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
        Ok((
            Self {
                conn,
                path: path.to_path_buf(),
            },
            v,
        ))
    }
    pub fn preview(path: &Path, password: &str) -> Result<Vault> {
        Ok(read(&keyed(path, password, true)?)?.0)
    }
    pub fn rollback_copy(&mut self, expected: uuid::Uuid) -> Result<PathBuf> {
        use std::io::Write;
        let dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = dir.join(format!(
            "backup-antes-de-sincronizar-{}.cofre",
            uuid::Uuid::new_v4()
        ));
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        ensure!(
            read(&tx)?.0.revision == expected,
            "Outra janela alterou o cofre."
        );
        // With DELETE journaling and BEGIN IMMEDIATE, no other writer can change the main file.
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut fs::File::open(&self.path)?, &mut tmp)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&path)?;
        #[cfg(unix)]
        let _ = fs::File::open(dir).and_then(|f| f.sync_all());
        tx.commit()?;
        Ok(path)
    }
    pub fn integration(&self) -> Result<Option<Credential>> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_integration')",
            [], |r| r.get(0),
        )?;
        if !exists {
            return Ok(None);
        }
        let data = Zeroizing::new(self.conn.query_row(
            "SELECT payload FROM local_integration WHERE singleton=1",
            [],
            |r| r.get::<_, Vec<u8>>(0),
        )?);
        Ok(Some(serde_json::from_slice(&data)?))
    }
    pub fn save_integration(&mut self, key: &Credential) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(key)?);
        let tx = self.conn.transaction()?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS local_integration(singleton INTEGER PRIMARY KEY CHECK(singleton=1),payload BLOB NOT NULL);")?;
        tx.execute(
            "INSERT OR REPLACE INTO local_integration VALUES(1,?1)",
            params![bytes.as_slice()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn save(&mut self, data: &Vault, expected: uuid::Uuid) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let original = read(&tx)?.0;
        ensure!(
            original.revision == expected,
            "Outra janela alterou este cofre. Reabra o arquivo antes de salvar."
        );
        let bytes = Zeroizing::new(serde_json::to_vec(data)?);
        tx.execute(
            "UPDATE vault_state SET payload=?1 WHERE singleton=1",
            params![bytes.as_slice()],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_roundtrip_and_independent_backup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.cofre");
        let backup = dir.path().join("b.cofre");
        let password = "uma ' senha \" fictícia longa";
        let v = Vault::sample();
        let mut a = Store::create(&path, password, &v)?;
        assert!(Store::preview(&path, "senha inválida").is_err());
        assert!(a.integration()?.is_none());
        let key = Credential::new(crate::api::Scope::Write);
        a.save_integration(&key)?;
        let loaded = Store::open(&path, password)?.0.integration()?.unwrap();
        assert!(loaded.scope == key.scope && loaded.token.as_str() == key.token.as_str());
        let raw = fs::read(&path)?;
        for s in [
            b"SQLite format 3".as_slice(),
            b"APENAS-DEMO-SEM-VALOR",
            b"Empresa Aurora",
            key.token.as_bytes(),
        ] {
            assert!(!raw.windows(s.len()).any(|w| w == s));
        }
        let mut edited = v.clone();
        edited.changed();
        a.save(&edited, v.revision)?;
        let rollback = a.rollback_copy(edited.revision)?;
        assert_eq!(
            Store::preview(&rollback, password)?.revision,
            edited.revision
        );
        assert!(a.save(&v, v.revision).is_err());
        assert!(Store::create(&path, password, &v).is_err());
        Store::create(&backup, "uma senha diferente para backup", &edited)?;
        assert_eq!(
            Store::preview(&backup, "uma senha diferente para backup")?.revision,
            edited.revision
        );
        assert_eq!(fs::read_dir(dir.path())?.count(), 3);
        Ok(())
    }
}
