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
/// Stable per-user storage, unrelated to the checkout or the current directory.
pub fn local_path() -> Result<PathBuf> {
    Ok(crate::sgc::staging()
        .context("Pasta de dados do usuário indisponível.")?
        .join("privado")
        .join("vault.cofre"))
}

pub fn local_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(
                m.is_file(),
                "O armazenamento local não é um arquivo normal."
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub fn prepare_local(path: &Path) -> Result<()> {
    let dir = path.parent().context("Pasta de armazenamento inválida.")?;
    let base = dir.parent().context("Pasta de dados inválida.")?;
    fs::create_dir_all(base)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        if let Err(e) = builder.create(dir)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        ensure!(
            fs::symlink_metadata(dir)?.is_dir(),
            "A pasta privada não é um diretório normal."
        );
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        if local_exists(path)? {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)?;
    Ok(())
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
fn recovery_path(path: &Path) -> PathBuf {
    path.with_file_name("recovery.cofre")
}

pub fn enable_recovery(path: &Path, master: &str) -> Result<Zeroizing<String>> {
    let target = recovery_path(path);
    ensure!(
        !local_exists(&target)?,
        "Já existe um código de recuperação neste cofre."
    );
    let (vault, _) = read(&keyed(path, master, true)?)?;
    let code = Zeroizing::new(format!(
        "{}-{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    ));
    let dir = target.parent().context("Pasta privada indisponível.")?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
    let conn = keyed(&tmp, &code, false)?;
    conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; CREATE TABLE recovery (id TEXT NOT NULL, secret TEXT NOT NULL);")?;
    conn.execute(
        "INSERT INTO recovery VALUES (?1,?2)",
        params![vault.id.to_string(), master],
    )?;
    conn.close().map_err(|(_, e)| e)?;
    fs::File::open(&tmp)?.sync_all()?;
    tmp.persist_noclobber(&target)?;
    #[cfg(unix)]
    let _ = fs::File::open(dir).and_then(|f| f.sync_all());
    Ok(code)
}

pub fn has_recovery(path: &Path) -> bool {
    local_exists(&recovery_path(path)).unwrap_or(false)
}
pub fn recover(path: &Path, code: &str) -> Result<Zeroizing<String>> {
    let code = code.trim();
    let conn = keyed(&recovery_path(path), code, true)?;
    let (id, master): (String, String) = conn
        .query_row("SELECT id, secret FROM recovery", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|_| anyhow::anyhow!("Código incorreto ou recuperação indisponível."))?;
    let master = Zeroizing::new(master);
    let (vault, _) = read(&keyed(path, &master, true)?)?;
    ensure!(
        vault.id.to_string() == id,
        "Este código não pertence ao cofre atual."
    );
    Ok(master)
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
    pub fn import_local(
        source: &Path,
        destination: &Path,
        password: &str,
    ) -> Result<(Self, Vault)> {
        ensure!(
            !local_exists(destination)?,
            "Já existe um cofre local. Desbloqueie e use Arquivo → Importar e sincronizar."
        );
        let vault = Self::preview(source, password)?;
        prepare_local(destination)?;
        let store = Self::create(destination, password, &vault)?;
        Ok((store, vault))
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
    fn recovery_is_encrypted_and_verifies_code() -> Result<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("vault.cofre");
        let pass = "chave mestra fictícia para teste";
        Store::create(&p, pass, &Vault::sample())?;
        let code = enable_recovery(&p, pass)?;
        let bytes = fs::read(recovery_path(&p))?;
        for secret in [pass.as_bytes(), code.as_bytes()] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret));
        }
        assert!(recover(&p, "código inválido").is_err());
        assert_eq!(recover(&p, &code)?.as_str(), pass);
        assert!(enable_recovery(&p, pass).is_err());
        Ok(())
    }
    #[test]
    #[cfg(unix)]
    fn private_import_is_independent_and_never_overwrites() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("backup.cofre");
        let local = dir.path().join("app/privado/vault.cofre");
        let password = "senha fictícia de teste";
        let v = Vault::sample();
        Store::create(&source, password, &v)?;
        let before = fs::read(&source)?;
        assert!(Store::import_local(&source, &local, "senha errada").is_err());
        assert!(!local_exists(&local)?);
        let (_, imported) = Store::import_local(&source, &local, password)?;
        assert_eq!(imported.revision, v.revision);
        assert_eq!(
            fs::metadata(local.parent().unwrap())?.permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(fs::metadata(&local)?.permissions().mode() & 0o777, 0o600);
        assert!(Store::import_local(&source, &local, password).is_err());
        assert_eq!(fs::read(&source)?, before);
        fs::remove_file(&source)?;
        assert_eq!(Store::open(&local, password)?.1.id, v.id);
        Ok(())
    }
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
