![Cofre Docs — Documentação técnica, sob seu controle.](docs/portfolio/banner.svg)

# Cofre Docs

Um cofre pessoal de documentação técnica para Linux: organize fichas, equipamentos, acessos e procedimentos em uma base local criptografada. O modo de demonstração permite explorar a interface sem criar nem abrir um cofre real.

**Organização em colunas e pastas · exportação criptografada · sincronização manual de cópias · integração HTTP local opcional**

## Demonstração

<p align="center"><img src="docs/portfolio/cofre-demo.png" alt="Demonstração de Cofre Docs, sem dados reais" width="1000"></p>

**Captura real da aplicação**, executada com `--demo`. Empresa, endereços e acessos são fictícios; nenhuma base de dados real foi aberta.

**Status:** protótipo sem auditoria externa; não tem permissões multiusuário. O aplicativo não realiza conexões de saída; a integração HTTP opcional é local, desativada por padrão e indisponível com o cofre bloqueado.

## Abrir

- `./abrir.sh --demo`: abre a interface com dados fictícios, sem criar um cofre.
- `./abrir.sh`: abre a tela para criar, importar ou desbloquear o cofre local. Criar pede só a senha mestra, sem seletor de pastas.
- `./abrir.sh /caminho/arquivo.cofre`: oferece importar uma cópia para o armazenamento privado se ainda não houver um cofre local.
- `cargo build --locked` e `cargo test --locked`: recompilar e testar. Para compilação inicial: Rust 1.95+, compilador C, Perl, make e bibliotecas de desenvolvimento usuais do Linux. O app usa o portal de arquivos do desktop para escolher arquivos; nenhum serviço remoto.

## Fluxo da interface

Clientes ficam à esquerda, agrupados por tipo. Ao selecionar, aparecem categorias, equipamentos e a ficha, em colunas. A ficha mostra a última alteração e o autor. A busca salta para a ficha e marca o termo em amarelo sem ocultar a lista; não pesquisa senhas. A ordem por nome, edição ou arraste está no menu da lista. A ordem arrastada não muda a data visível da ficha.

**Editar** ativa a edição no lugar. Clique em um texto para editar só aquele campo; Enter salva e Esc fecha (com confirmação se o valor mudou). **Arrastar** abre a árvore de pastas e habilita mover os blocos, sem precisar ligar Editar. Solte no centro para encaixar, nas bordas para ordenar, ou na **Raiz do cofre** para tirar de dentro. **Desfazer** (Ctrl+Z) volta os movimentos desta sessão, sem sobrescrever edições posteriores. **Pastas/Colunas** alterna a visualização. Use o botão direito no espaço vazio da ficha para adicionar um campo ou login sem alterar os outros. No nome do item, use o botão direito para mudar a cor ou remover com confirmação. IP, URLs e usuários podem ser copiados. Senhas ficam ocultas, podem ser copiadas e o app tenta limpá-las após 30 segundos sem apagar conteúdo copiado depois; gerenciadores de histórico e o SO podem reter cópias. Para não criar comunicação externa neste MVP, o app copia os endereços, mas não abre automaticamente um navegador.

A engrenagem abre uma **tela dedicada**. Cadastro de clientes e de tipos já pode ser criado e editado. O cofre é pessoal e não tem usuários nem grupos de acesso. Os logins nas fichas são dados guardados, não contas do aplicativo.

## Arquivos, cópias e sincronização

O cofre de trabalho é um banco SQLCipher na pasta de dados privada do aplicativo, por usuário do Linux, fora da pasta do código. A subpasta do cofre recebe permissão `0700` e o arquivo `0600`. Isso restringe outros usuários comuns, mas não impede que o mesmo usuário, um administrador ou malware com acesso suficiente copie o arquivo. A senha mestra protege os dados em repouso. Por padrão a senha não é guardada. As opções de chaveiro e recuperação são descritas abaixo.

- `Arquivo → Exportar backup` cria uma cópia criptografada independente, com senha própria escolhida na exportação. Não sobrescreve um arquivo existente.
- Para restaurar em uma instalação sem cofre local, use **Importar cofre**. Digite a senha da exportação para ler o arquivo e escolha uma senha mestra diferente para usar no cofre local. O programa cria uma cópia local independente, não sobrescreve o cofre existente nem modifica o arquivo de origem. Depois de verificar a importação, você pode guardar ou apagar o arquivo de origem.
- `Arquivo → Importar e sincronizar` compara duas cópias do mesmo cofre. Mudanças independentes são combinadas. Para divergências, pode sugerir as versões mais recentes ou revisar manualmente. Empates e remoção concorrente exigem revisão. As datas são registradas pelo relógio local: **não use ordem automática se algum relógio estiver errado**.
- Antes de aplicar a sincronização, o programa salva uma cópia criptografada do estado anterior, na mesma pasta do arquivo atual. O arquivo selecionado não é modificado. Exporte o resultado para levar ao outro dispositivo.
- Copie o arquivo com o cofre fechado ou use Exportar backup. Não abra a mesma base ativa em pasta de rede ou de sincronização remota.

Veja [arquitetura e próximos passos](docs/ARQUITETURA.md).

## Integração local

Abra o cofre e vá em **⚙ → Integração**. Escolha **Só leitura** ou **Leitura e escrita**, gere a chave e ative quando precisar. A chave não expira e é guardada no banco criptografado. Desativar fecha a porta sem apagar a chave; trocar a chave invalida a anterior e desativa a integração até nova ativação. Reiniciar, bloquear ou trocar de cofre fecha o acesso. Exportar para outro cofre não copia a chave; backups integrais do arquivo preservam a chave.

Há três botões: **Copiar usuário**, **Copiar chave** e **Copiar instruções pra IA**. A chave de leitura pode consultar credenciais; a de escrita também pode gravar e remover registros. Não cole uma chave duradoura em chats ou sites. Use uma ferramenta local de confiança.

Endereço: `http://127.0.0.1:47631`. Cabeçalhos: `X-Cofre-Usuario: integracao-local` e `Authorization: Bearer <chave>`. Requisições com origem de páginas web não são aceitas. Use GET/POST em `/v1/registros` e GET/PATCH/DELETE em `/v1/registros/<UUID>`. POST/PATCH esperam `application/json` e um objeto de campos de texto. Não há rota para exportar o arquivo ou administrar a própria chave pela API.

O aplicativo pode importar um inventário criptografado preparado localmente. O botão **⚙ → Clientes → Importar inventário do SGC** aparece quando há uma carga compatível. A importação não sobrescreve fichas da mesma carga nem consulta ou modifica o SGC. Este repositório contém somente código e exemplos fictícios. Não envie cofres, credenciais, arquivos de clientes ou inventários ao Git.

Os arquivos do código estão visíveis para consulta. O projeto ainda não declara uma licença de código.

## Desbloqueio e recuperação

- **Lembrar senha neste PC** é opcional e vem desmarcado. No Linux, usa `secret-tool` e o chaveiro Secret Service da sessão. Sem chaveiro disponível, informe a senha mestra normalmente. Para remover a senha salva use **Arquivo → Esquecer senha neste PC**. Quem controla a sessão desbloqueada pode abrir o cofre se a senha estiver lembrada.
- O **código de recuperação** é aleatório, mostrado uma vez e permite recuperar acesso ao cofre local. Guarde-o fora do computador e nunca o publique. Use **Esqueci a senha** na tela inicial. Em cofres criados anteriormente, gere o código no menu **Arquivo**, digitando a senha mestra.
- O código abre um registro de recuperação local criptografado, associado ao cofre. Não abre backups exportados, que usam a senha escolhida na exportação. Sem a senha e sem um código de recuperação funcional, não existe desbloqueio de emergência.

Senhas novas aceitam a partir de quatro caracteres, inclusive PIN numérico, mas rejeitam sequências de quatro letras ou dígitos. Use uma senha mestra longa para dados reais: o limite mínimo não protege um PIN curto contra tentativas em uma cópia do cofre.

Em **Administração → Segurança**, troque a senha mestra informando a atual. Guarde o novo código de recuperação; o anterior para de funcionar. Os backups já exportados continuam com a senha usada na exportação.
