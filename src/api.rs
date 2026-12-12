use crate::model::{Entry, Vault};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, net::Ipv4Addr, thread, time::Duration};
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Scope {
    Read,
    Write,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Credential {
    pub scope: Scope,
    pub token: Zeroizing<String>,
}
impl Credential {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            token: Zeroizing::new(format!(
                "cpc_{}{}",
                Uuid::new_v4().simple(),
                Uuid::new_v4().simple()
            )),
        }
    }
}
pub type Reply = (StatusCode, Zeroizing<Vec<u8>>);
pub enum Operation {
    Read(Option<Uuid>),
    Create(Fields),
    Update(Uuid, Fields),
    Delete(Uuid),
}
pub struct Fields(pub BTreeMap<String, String>);
impl Drop for Fields {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.0.values_mut().for_each(Zeroize::zeroize);
    }
}
pub struct Job {
    pub operation: Operation,
    pub reply: oneshot::Sender<Reply>,
}
pub struct Api {
    pub address: std::net::SocketAddr,
    pub jobs: mpsc::Receiver<Job>,
    stop: Option<oneshot::Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}
#[derive(Clone)]
struct ApiState {
    credential: Credential,
    authority: String,
    jobs: mpsc::Sender<Job>,
}
impl Api {
    pub fn start(credential: Credential) -> anyhow::Result<Self> {
        Self::listen(credential, 47631)
    }
    fn listen(credential: Credential, port: u16) -> anyhow::Result<Self> {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (tx, jobs) = mpsc::channel(16);
        let (stop, rx) = oneshot::channel();
        let state = ApiState {
            credential,
            authority: address.to_string(),
            jobs: tx,
        };
        let handle = thread::Builder::new()
            .name("cofre-api-local".into())
            .spawn(move || {
                runtime.block_on(async {
                    if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                        let task = tokio::spawn(async move {
                            let _ = axum::serve(
                                listener,
                                Router::new().fallback(handle).with_state(state),
                            )
                            .await;
                        });
                        let _ = rx.await;
                        task.abort();
                    }
                });
            })?;
        Ok(Self {
            address,
            jobs,
            stop: Some(stop),
            handle: Some(handle),
        })
    }
}
impl Drop for Api {
    fn drop(&mut self) {
        self.jobs.close();
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
pub fn json(status: StatusCode, v: &impl Serialize) -> Reply {
    match serde_json::to_vec(v) {
        Ok(b) => (status, Zeroizing::new(b)),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Resposta indisponível."),
    }
}
pub fn error(status: StatusCode, msg: &str) -> Reply {
    (
        status,
        Zeroizing::new(serde_json::to_vec(&BTreeMap::from([("erro", msg)])).unwrap_or_default()),
    )
}
fn response(r: Reply) -> Response {
    (
        r.0,
        [
            ("content-type", "application/json"),
            ("cache-control", "no-store"),
            ("x-content-type-options", "nosniff"),
        ],
        Body::from(r.1.to_vec()),
    )
        .into_response()
}
async fn handle(State(state): State<ApiState>, req: Request) -> Response {
    let headers = req.headers();
    let err = |s, m| response(error(s, m));
    let host = headers.get("host").and_then(|v| v.to_str().ok());
    if host != Some(state.authority.as_str())
        || headers.contains_key("origin")
        || req.uri().authority().is_some()
        || req.uri().query().is_some()
    {
        return err(
            StatusCode::FORBIDDEN,
            "Use a integração por um programa local, não por páginas web.",
        );
    }
    if headers.get("x-cofre-usuario").and_then(|v| v.to_str().ok()) != Some("integracao-local") {
        return err(StatusCode::UNAUTHORIZED, "Usuário inválido.");
    }
    let given = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if !given.is_some_and(|t| bool::from(t.as_bytes().ct_eq(state.credential.token.as_bytes()))) {
        return err(StatusCode::UNAUTHORIZED, "Chave inválida.");
    }
    let path = req.uri().path();
    let item = path
        .strip_prefix("/v1/registros/")
        .and_then(|s| Uuid::parse_str(s).ok());
    let root = path == "/v1/registros";
    if !root && item.is_none() {
        return err(StatusCode::NOT_FOUND, "Rota inexistente.");
    }
    let method = req.method().clone();
    if method != Method::GET && state.credential.scope != Scope::Write {
        return err(StatusCode::FORBIDDEN, "A chave só permite leitura.");
    }
    let op = match (&method, root, item) {
        (&Method::GET, _, id) => Operation::Read(id),
        (&Method::DELETE, false, Some(id)) => Operation::Delete(id),
        (&Method::POST, true, _) | (&Method::PATCH, false, Some(_)) => {
            if headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next())
                != Some("application/json")
            {
                return err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Use application/json.");
            }
            let Ok(Ok(buf)) = tokio::time::timeout(
                Duration::from_secs(3),
                to_bytes(req.into_body(), 128 * 1024),
            )
            .await
            else {
                return err(
                    StatusCode::BAD_REQUEST,
                    "Corpo excedeu o limite ou não foi recebido.",
                );
            };
            let Ok(fields) = serde_json::from_slice(&buf) else {
                return err(
                    StatusCode::BAD_REQUEST,
                    "Envie um objeto JSON de campos de texto.",
                );
            };
            match item {
                Some(id) => Operation::Update(id, Fields(fields)),
                None => Operation::Create(Fields(fields)),
            }
        }
        _ => return err(StatusCode::METHOD_NOT_ALLOWED, "Método não permitido."),
    };
    let (reply, wait) = oneshot::channel();
    if state
        .jobs
        .try_send(Job {
            operation: op,
            reply,
        })
        .is_err()
    {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cofre ocupado ou integração desligada.",
        );
    }
    match tokio::time::timeout(Duration::from_secs(8), wait).await {
        Ok(Ok(r)) => response(r),
        _ => err(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cofre ocupado ou integração desligada.",
        ),
    }
}

pub fn visible(v: &Vault, id: Uuid) -> bool {
    let mut current = Some(id);
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            return false;
        }
        let Some(e) = v.entries.get(&id).filter(|e| !e.deleted()) else {
            return false;
        };
        current = e.parent();
    }
    true
}
pub fn record(e: &Entry) -> impl Serialize + '_ {
    #[derive(Serialize)]
    struct Record<'a> {
        id: Uuid,
        campos: BTreeMap<&'a str, &'a str>,
        alterado_em: Option<chrono::DateTime<chrono::Utc>>,
    }
    Record {
        id: e.id,
        campos: e
            .fields
            .iter()
            .map(|(k, f)| (k.as_str(), f.value.as_str()))
            .collect(),
        alterado_em: e.modified().map(|f| f.changed),
    }
}
pub fn edit(v: &mut Vault, id: Option<Uuid>, fields: Fields) -> anyhow::Result<Uuid> {
    use anyhow::ensure;
    let name = fields.0.get("name");
    ensure!(
        fields.0.len() <= 64
            && fields.0.iter().all(|(k, s)| !k.is_empty()
                && k.len() <= 100
                && s.len() <= 32_768
                && k != "deleted"),
        "Campo inválido."
    );
    ensure!(
        name.is_none_or(|s| !s.trim().is_empty()) && (id.is_some() || name.is_some()),
        "Preencha o nome."
    );
    let old = id.and_then(|id| v.entries.get(&id));
    let value = |k| {
        fields
            .0
            .get(k)
            .map(String::as_str)
            .or_else(|| old.map(|e| e.get(k)))
            .unwrap_or("")
    };
    let parent = value("parent");
    let kind = value("kind");
    ensure!(
        old.is_none_or(|e| kind == e.get("kind")),
        "O tipo estrutural não pode mudar."
    );
    ensure!(
        matches!(
            kind,
            "type" | "client" | "category" | "device" | "login" | "field"
        ),
        "Tipo estrutural inválido."
    );
    let verify = |raw: &str, expected: &str| {
        Uuid::parse_str(raw)
            .ok()
            .is_some_and(|id| visible(v, id) && v.entries[&id].get("kind") == expected)
    };
    if !parent.is_empty() {
        ensure!(kind != "type", "Tipo de cliente não pode ser aninhado.");
        let pid = Uuid::parse_str(parent).map_err(|_| anyhow::anyhow!("Registro pai inválido."))?;
        ensure!(
            visible(v, pid) && v.entries[&pid].get("kind") != "type",
            "Registro pai inválido."
        );
        let mut cursor = Some(pid);
        while let Some(p) = cursor {
            ensure!(Some(p) != id, "Uma pasta não pode conter a si mesma.");
            cursor = v.entries[&p].parent();
        }
    }
    let group = value("type");
    ensure!(
        group.is_empty() || (kind == "client" && verify(group, "type")),
        "Tipo de cliente inválido."
    );
    let mut e = old.cloned().unwrap_or_default();
    for (k, value) in &fields.0 {
        e.set(k, value, "Integração local");
    }
    Ok(v.insert(e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };

    #[test]
    fn loopback_auth_scopes_and_shutdown() -> anyhow::Result<()> {
        fn request(
            address: std::net::SocketAddr,
            method: &str,
            token: &str,
            extra: &str,
        ) -> String {
            let mut s = TcpStream::connect(address).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            write!(s, "{method} /v1/registros HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nX-Cofre-Usuario: integracao-local\r\nAuthorization: Bearer {token}\r\n{extra}\r\n").unwrap();
            let mut response = String::new();
            s.read_to_string(&mut response).unwrap();
            response
        }
        let key = Credential::new(Scope::Read);
        let mut api = Api::listen(key.clone(), 0)?;
        let addr = api.address;
        assert!(addr.ip().is_loopback());
        assert!(request(addr, "GET", "bad", "").starts_with("HTTP/1.1 401"));
        assert!(
            request(addr, "GET", &key.token, "Origin: https://example.com\r\n")
                .starts_with("HTTP/1.1 403")
        );
        assert!(request(addr, "DELETE", &key.token, "").starts_with("HTTP/1.1 403"));
        thread::scope(|s| {
            let r = s.spawn(|| request(addr, "GET", &key.token, ""));
            let job = api.jobs.blocking_recv().unwrap();
            assert!(matches!(job.operation, Operation::Read(None)));
            job.reply
                .send(json(StatusCode::OK, &Vec::<String>::new()))
                .unwrap();
            assert!(r.join().unwrap().starts_with("HTTP/1.1 200"));
        });
        drop(api);
        assert!(TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_err());
        let write_key = Credential::new(Scope::Write);
        let mut api = Api::listen(write_key.clone(), 0)?;
        let addr = api.address;
        let mut stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let body = r#"{"kind":"client","name":"Cliente de teste"}"#;
        write!(
            stream,
            "POST /v1/registros HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nX-Cofre-Usuario: integracao-local\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            write_key.token.as_str(),
            body.len()
        )?;
        let job = api.jobs.blocking_recv().unwrap();
        let Operation::Create(fields) = job.operation else {
            panic!()
        };
        let mut v = Vault::default();
        let id = edit(&mut v, None, fields)?;
        assert_eq!(v.entries[&id].get("name"), "Cliente de teste");
        job.reply.send(json(StatusCode::CREATED, &id)).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        assert!(response.starts_with("HTTP/1.1 201"));
        Ok(())
    }
}
