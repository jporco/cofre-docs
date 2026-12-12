use super::*;
use crate::api::{self, Api, Credential, Fields, Operation, Scope};
use axum::http::StatusCode;

const USER: &str = "integracao-local";

impl Cofre {
    pub(super) fn stop_integration(&mut self) {
        if self.api.take().is_some() {
            self.clear_clip();
        }
    }

    pub(super) fn integration_ui(&mut self, ui: &mut Ui) {
        ui.strong("Integração local");
        ui.label("Conecta só programas deste PC (127.0.0.1). O cofre precisa estar aberto.");
        if self.demo || self.store.is_none() {
            ui.label("Abra ou crie um cofre para usar a integração.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Permissão da nova chave:");
            ui.radio_value(&mut self.api_scope, Scope::Read, "Só leitura");
            ui.radio_value(&mut self.api_scope, Scope::Write, "Leitura e escrita");
        });
        if self.api_regenerate {
            ui.label("Trocar a chave invalida a anterior.");
            ui.horizontal(|ui| {
                if ui.button("Confirmar troca").clicked() {
                    self.generate_key();
                }
                if ui.button("Cancelar").clicked() {
                    self.api_regenerate = false;
                }
            });
        } else if ui
            .button(if self.api_key.is_some() {
                "Trocar chave"
            } else {
                "Gerar chave"
            })
            .clicked()
        {
            if self.api_key.is_some() {
                self.api_regenerate = true;
            } else {
                self.generate_key();
            }
        }
        let Some(key) = self.api_key.clone() else {
            return;
        };
        ui.separator();
        let mode = if key.scope == Scope::Read {
            "Só leitura"
        } else {
            "Leitura e escrita"
        };
        ui.label(format!("Chave atual: {mode} · sem expiração"));
        ui.horizontal(|ui| {
            if let Some(api) = &self.api {
                ui.colored_label(
                    Color32::LIGHT_GREEN,
                    format!("Ativa · http://{}", api.address),
                );
                if ui.button("Desativar").clicked() {
                    self.stop_integration();
                }
            } else {
                ui.label("Desativada");
                if ui.button("Ativar").clicked() {
                    match Api::start(key.clone()) {
                        Ok(api) => self.api = Some(api),
                        Err(e) => self.error(format!("Não foi possível abrir a API local: {e}")),
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Copiar usuário").clicked() { self.copy_public(USER); }
            if ui.button("Copiar chave").clicked() {
                self.copy_secret(key.token.as_str());
                if self.copied.is_some() {
                    self.notice = "Chave copiada por até 30 s. O histórico do sistema pode guardar cópias.".into();
                }
            }
            if ui.button("Copiar instruções pra IA").clicked() {
                self.copy_public(&format!(
                    "Use um terminal neste mesmo PC para a API local cofre-docs. Base: http://127.0.0.1:47631. A integração precisa estar ativada e o cofre aberto. Permissão da chave: {mode}. Envie X-Cofre-Usuario: {USER} e Authorization: Bearer <CHAVE> em cada requisição. Não envie a chave ou dados do cofre a sites/serviços externos nem os coloque na URL. GET /v1/registros lista; GET /v1/registros/<UUID> consulta uma ficha. Só em Leitura e escrita: POST /v1/registros cria; PATCH /v1/registros/<UUID> edita; DELETE /v1/registros/<UUID> remove. Para POST/PATCH, use Content-Type: application/json e um objeto de campos de texto. Para criar, informe kind e name; hierarquia: client → category → device → login/field, com parent igual ao UUID do pai; type é cadastro de tipo separado e pode ser associado a um client pelo seu UUID. Sugestão: leia só as fichas necessárias; envie apenas os campos que quer alterar. O cofre não confia em sites: use cliente HTTP local, não JavaScript do navegador."
                ));
            }
        });
        ui.label("A chave de leitura já pode consultar senhas. Use apenas com ferramentas e sessões de confiança.");
    }

    fn copy_public(&mut self, value: &str) {
        self.clear_clip();
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.notice = if self
            .clipboard
            .as_mut()
            .is_some_and(|c| c.set_text(value.to_owned()).is_ok())
        {
            "Copiado.".into()
        } else {
            "Não foi possível copiar.".into()
        };
    }

    fn generate_key(&mut self) {
        self.api_regenerate = false;
        let key = Credential::new(self.api_scope);
        let Some(store) = self.store.as_mut() else {
            return;
        };
        match store.save_integration(&key) {
            Ok(()) => {
                self.stop_integration();
                self.clear_clip();
                self.api_key = Some(key);
                self.notice = "Chave salva. Ative a integração quando quiser usar.".into();
            }
            Err(e) => self.error(e),
        }
    }

    pub(super) fn serve_integration(&mut self, ctx: &egui::Context) {
        if self.api.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(160));
        for _ in 0..4 {
            let Some(job) = self.api.as_mut().and_then(|api| api.jobs.try_recv().ok()) else {
                break;
            };
            if job.reply.is_closed() {
                continue;
            }
            let result =
                self.integration_operation(job.operation, text_labels::active(ctx).is_some());
            let _ = job.reply.send(result);
        }
    }

    fn integration_operation(&mut self, op: Operation, editing_field: bool) -> api::Reply {
        let Some(vault) = &self.vault else {
            return api::error(StatusCode::SERVICE_UNAVAILABLE, "Cofre bloqueado.");
        };
        let not_found = || api::error(StatusCode::NOT_FOUND, "Registro não encontrado.");
        if let Operation::Read(id) = op {
            return match id {
                Some(id) if api::visible(vault, id) => {
                    api::json(StatusCode::OK, &api::record(&vault.entries[&id]))
                }
                Some(_) => not_found(),
                None => {
                    #[derive(serde::Serialize)]
                    struct Summary<'a> {
                        id: Uuid,
                        tipo: &'a str,
                        nome: &'a str,
                        pai: Option<Uuid>,
                    }
                    let rows: Vec<_> = vault
                        .entries
                        .values()
                        .filter(|e| api::visible(vault, e.id))
                        .map(|e| Summary {
                            id: e.id,
                            tipo: e.get("kind"),
                            nome: e.get("name"),
                            pai: e.parent(),
                        })
                        .collect();
                    api::json(StatusCode::OK, &rows)
                }
            };
        }
        if !self
            .api_key
            .as_ref()
            .is_some_and(|k| k.scope == Scope::Write)
        {
            return api::error(StatusCode::FORBIDDEN, "Chave sem permissão de escrita.");
        }
        if editing_field
            || self.review.is_some()
            || self.file.is_some()
            || self.create.is_some()
            || self.delete.is_some()
            || self.leave.is_some()
        {
            return api::error(
                StatusCode::CONFLICT,
                "Conclua a edição ou importação aberta na tela.",
            );
        }
        let mut next = vault.clone();
        let write = |v: &mut Vault, id: Option<Uuid>, fields: Fields| api::edit(v, id, fields);
        let created = matches!(op, Operation::Create(_));
        let id = match op {
            Operation::Create(f) => write(&mut next, None, f),
            Operation::Update(id, f) if api::visible(vault, id) => write(&mut next, Some(id), f),
            Operation::Delete(id) if api::visible(vault, id) => {
                next.entries
                    .get_mut(&id)
                    .unwrap()
                    .set("deleted", "1", "Integração local");
                Ok(id)
            }
            _ => return not_found(),
        };
        let id = match id {
            Ok(id) => id,
            Err(e) => return api::error(StatusCode::BAD_REQUEST, &e.to_string()),
        };
        if self.save_vault(next).is_err() {
            return api::error(
                StatusCode::CONFLICT,
                "Não foi possível gravar esta alteração.",
            );
        }
        let v = self.vault.as_ref().unwrap();
        if self.client.is_some_and(|id| !api::visible(v, id)) {
            self.client = None;
        }
        if self.category.is_some_and(|id| !api::visible(v, id)) {
            self.category = None;
        }
        if self.item.is_some_and(|id| !api::visible(v, id)) {
            self.item = None;
            self.shown = None;
        }
        api::json(
            if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            &serde_json::json!({"id": id}),
        )
    }
}
