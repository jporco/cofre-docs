# Arquitetura e continuação

## Escolha

- **Rust + egui/eframe**: interface nativa sem servidor local nem webview. Backend OpenGL no Linux. Permite compartilhar o núcleo com Windows e Android quando solicitado. Janelas de arquivo, área de transferência, empacotamento e UX móvel precisam de uma validação por plataforma. Fonte: https://github.com/emilk/egui/blob/main/crates/eframe/README.md
- **SQLCipher via rusqlite**: criptografia autenticada por página, aberta só com passphrase, não com criptografia própria. Configuração e origem: https://www.zetetic.net/sqlcipher/design/ e https://github.com/rusqlite/rusqlite/blob/master/README.md
- **Journal DELETE e transações FULL**: um arquivo de dados em repouso e diário transitório durante escrita. Não é um modo de edição concorrente em rede. Fonte: https://www.sqlite.org/atomiccommit.html

## Divisão para evolução

- `src/model.rs`: objetos, UUID, valores e metadados por campo, demonstrador.
- `src/storage.rs`: abertura autenticada, versão interna, transação, cópia criptografada e recusa de revisão obsoleta. Não exporta texto em claro.
- `src/merge.rs`: cálculo de mudanças e conflitos sem UI. Ancestralidade por UUID, não só timestamp. Mesclagem preserva remoções lógicas para não ressuscitá-las ao receber uma cópia velha.
- `src/ui/`: interface, rascunho/desfazer, navegação, busca, backup e comparação. Nada de regras SQL nos widgets.

O MVP mantém uma fotografia serializada **dentro** do banco criptografado, lê e busca em memória após abrir. É simples de evoluir e adequado para validar a interface e inventários modestos, mas não é uma afirmação de desempenho em escala. Para volume alto: medir com dados sintéticos, separar registros em tabelas com índices e migrar via transação, mantendo o adaptador de armazenamento/revisões. O histórico causal cresce com as edições; projetar compactação só com conhecimento das cópias que ainda existem.

## Segurança / limites antes de produção

Não há autenticação por usuário, gestão de chaves por grupo, controle efetivo por cliente, auditoria imutável, proteção contra captura de tela, malware com acesso ao sistema, ou garantia de eliminação física das cópias na memória/clipboard. Em repouso, quem tem a senha mestra pode ler **todo** o cofre. Nunca trate máscaras da interface como autorização. A interface reduz a exposição: senha mascarada, busca exclui senha, autobloqueio, temporários no banco em memória, zeroização dos buffers que controlamos. O SO e bibliotecas podem guardar cópias, inclusive em swap ou histórico.

Para grupo offline de verdade, definir ameaça e responsabilidade com o usuário: separar criptograficamente os domínios de acesso ou usar cofres distintos. Não basta esconder o item no menu. Projetar revogação e rotação sem prometer revogar cópias antigas já distribuídas. Antes de credenciais reais, revisar chaves, guarda da senha mestra, restauração, importação não confiável, os controles e dependências.

## Roteiro

1. Validar a ergonomia com o usuário no Linux; aprimorar cards e atalhos, acessibilidade e edição contextual.
2. Refinar perfis, grupos e permissões offline com política explícita. Criar testes de volume e ciclos de sincronização, testar relógios discrepantes, recuperação após interrupção e arquivos incompatíveis.
3. Se autorizado, desenvolver importador local com prévia e revisão para arquivo exportado do SGC ou TXT; sem conexão direta e sem alterar os originais.
4. Só quando solicitado: Windows e APK Android, teste com o mesmo arquivo e compatibilidade de bibliotecas, UX móvel e tratamento de arquivos. Não gerados nesta etapa.
