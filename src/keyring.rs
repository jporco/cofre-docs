// Local desktop Secret Service. Never pass the password in argv, env or a file.
use std::io::Write;
use std::process::{Command, Stdio};
use zeroize::Zeroizing;

fn tool() -> Command {
    let mut c = Command::new("/usr/bin/timeout");
    c.args(["--kill-after=1s", "15s", "/usr/bin/secret-tool"])
        .stderr(Stdio::null());
    c
}
const ATTRS: [&str; 4] = ["application", "cofre-docs", "purpose", "local-master"];
pub fn lookup() -> Option<Zeroizing<String>> {
    let out = tool()
        .arg("lookup")
        .args(ATTRS)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let bytes = Zeroizing::new(out.stdout);
    if !out.status.success() {
        return None;
    }
    let s = std::str::from_utf8(&bytes).ok()?;
    if s.is_empty() {
        return None;
    }
    Some(Zeroizing::new(s.to_owned()))
}
pub fn save(password: &str) -> anyhow::Result<()> {
    let mut child = tool()
        .args(["store", "--label=cofre-docs: cofre pessoal"])
        .args(ATTRS)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let wrote = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("Chaveiro indisponível."))?
        .write_all(password.as_bytes());
    let status = child.wait()?;
    wrote?;
    anyhow::ensure!(status.success(), "O chaveiro não aceitou guardar a senha.");
    Ok(())
}
pub fn clear() -> anyhow::Result<()> {
    let status = tool()
        .arg("clear")
        .args(ATTRS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    anyhow::ensure!(
        status.success(),
        "Não foi possível remover a senha do chaveiro."
    );
    Ok(())
}
