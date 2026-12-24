# Registro de decisões de arquitetura (ADRs)

| ADR | Decisão |
|---|---|
| [0001](0001-compilador-novo-em-rust.md) | Compilador novo, escrito em Rust, do zero — Titan original só como referência |
| [0002](0002-print-via-runtime.md) | `print` vem do runtime, não é palavra-chave |
| [0003](0003-extensao-titan-e-nomes-fixados.md) | Extensão `.titan`, binário `titanc`, runtime `titan-runtime` |
| [0004](0004-for-desacucarado-para-while.md) | ~~`for` numérico desaçucarado para `while`, nunca `Range` do Rust~~ — superado pelo 0022 |
| [0005](0005-and-or-boolean-estrito.md) | `and`/`or` boolean estrito, divergindo do truthy/falsy do original |
| [0006](0006-semantica-de-valor-clone-na-atribuicao.md) | Semântica de valor com `clone()` na atribuição de compostos (diverge do aliasing do original) |
| [0007](0007-parametros-compostos-por-mut.md) | Parâmetros compostos passados por `&mut`, preservando o idioma in-place |
| [0008](0008-indexacao-checada-e-variancia-invariante.md) | Indexação checada no runtime (`T`, não `T?`); `Array`/`Map` invariantes em `compatible` |
| [0009](0009-records-como-struct-rust-nominal.md) | Records como `struct` Rust nominal |
| [0010](0010-string-sempre-string.md) | `string` é sempre `String` — fim da dualidade `&str`/`String` |
| [0011](0011-import-como-acucar-sintatico.md) | `import data` como declaração de topo, `data` como nome fixo (diverge do original) |
| [0012](0012-modulo-como-symbolkind-nao-tipo.md) | Módulo é `SymbolKind`, não `Type` (diverge do `Type.Module` do original) |
| [0013](0013-tipo-opaco-composto-por-heranca.md) | Tipo opaco `Type::Opaque`, composto por herança (exige `Clone`) |
| [0014](0014-metodo-com-ponto-nao-dois-pontos.md) | Método chamado com `.` e com `:`, sendo `.` a forma preferida (revisado na T72; a declaração de método em record está no 0032) |
| [0015](0015-api-data-como-contrato-backend-trocavel.md) | API `data.*` é o contrato; o backend (Polars) é detalhe interno trocável |
| [0016](0016-acesso-a-texto-por-capability.md) | Acesso a texto por capability `texto`, não builtins globais nem `s[i]` |
| [0017](0017-break-sim-continue-nao.md) | `break` sim, ~~`continue` não~~ (o `for` desaçucarado perderia o incremento) — o "não" a `continue` foi superado pelo 0023 |
| [0018](0018-titanc-lib-lsp-reusa-pipeline.md) | `titanc` exposto como lib: o LSP reusa o pipeline sem invocar o `cargo` |
| [0019](0019-lsp-tower-lsp-deps-isoladas.md) | LSP sobre `tower-lsp`; deps do servidor nunca entram no `Cargo.toml` gerado |
| [0020](0020-self-hosting-por-etapas.md) | Self-hosting por etapas: lexer na Fase 4, parser/checker na Fase 5 |
| [0021](0021-bitwise-exige-integer-sem-coercao.md) | Bitwise exige `integer` estrito, sem coagir `float` (diverge do original); `//` e deslocamentos vão para o runtime |
| [0022](0022-for-como-loop-com-incremento-no-topo.md) | `for` numérico como `loop` com o incremento no topo (supera o 0004, viabiliza `continue`) |
| [0023](0023-continue-entra-com-o-incremento-no-topo.md) | `continue` entra na linguagem, com o mesmo desenho de `break` (supera o "não" do 0017) |
| [0024](0024-for-in-nativo-sem-mutacao-do-container.md) | `for`-in como `for` nativo do Rust sobre `.iter()`; mutar o container durante a iteração é erro do checker; ordem de map não especificada |
| [0025](0025-foreign-function-com-assinatura-titan.md) | `foreign function` com assinatura Titan (diverge do `foreign import` de header do original); só escalares e `string` na fronteira |
| [0026](0026-enum-recursivo-com-box-na-emissao.md) | `enum` recursivo com `Box` inserido na emissão (revisita o 0009 para tipo soma); tipo soma clona como record mas não passa por `&mut`, e não sobe para `value` |
| [0027](0027-toolchain-fixado-e-polars-por-fork.md) | Toolchain fixado em Rust 1.99.0 e Polars por fork local (`../polars`); o `titanc` leva toolchain e `[patch]` ao projeto gerado |
| [0028](0028-titan-gpu-cudf-reescrito-em-rust-sobre-opencl.md) | `titan-gpu`: o cudf reescrito em Rust sobre OpenCL; tradução tudo-ou-nada no `_collect_post_opt`; `TITAN_DATA_ENGINE`; feature `gpu` desligada por padrão (`titanc --gpu`) |
| [0029](0029-expressoes-gpu-compiladas-em-kernel-unico.md) | Expressões da GPU compiladas num kernel único (fusão), tipos do Polars, semântica conferida no fork; cast estrito com overflow volta para a CPU |
| [0030](0030-relacional-por-ordenacao-nao-por-hash.md) | `group_by`, `join` e `unique` na GPU por ordenação estável, não por hash |
| [0031](0031-colunas-residentes-texto-ndarray-e-io.md) | Colunas residentes (cache por identidade do buffer Arrow), texto, `ndarray` estilo NumPy e IO de arquivo direto para a GPU |
| [0032](0032-metodos-em-record.md) | Métodos em record: `function R:m()` com `self` e `function R.f()` associada; no Rust, funções associadas com `self_titan: &mut R` |
| [0033](0033-efeitos-inferidos-assincrono-e-falivel.md) | Efeitos `assincrono` e `falivel` inferidos pelo grafo de chamadas (Tarjan), sem sintaxe; `async`/`.await`/`Result`/`?` no Rust; `main` pelo `titan_runtime::executar`/`encerrar` |
| [0034](0034-json-por-capability-com-as.md) | JSON pela capability `json`: `json.codifica(x)` e `json.decodifica(s) as T`; `serde` só quando usado; enum com etiqueta `tipo`/`dados`; erro com o caminho do campo |
| [0035](0035-regras-de-validacao-nos-campos.md) | Regras de validação no campo, conferidas na compilação; `validar()` gerado devolve caminho → mensagem; `padrao` no literal e no JSON |
| [0036](0036-alvo-javascript-com-paridade-por-oraculo.md) | Segundo alvo: JavaScript em módulos ES (`--alvo rust\|js\|ambos`), runtime `titan-cliente`; capabilities por alvo; paridade de saída conferida por oráculo; integer só até ±(2^53 − 1) no JS |
| [0037](0037-variaveis-de-modulo-e-efeito-estado.md) | Variáveis de módulo (`local` no topo, privadas) e o efeito `estado` inferido; `estado_titan: &mut crate::Estado` no Rust; leitura como cópia em comando com chamada com estado |
| [0038](0038-rotas-e-o-servidor-gerado.md) | Declaração `rotas web\|api` (rota, grupo, recurso) no módulo principal; origem do parâmetro e status da resposta tirados do tipo; servidor axum gerado, falha sem derrubar, estado restaurado |
| [0039](0039-openapi-gerado-pelo-compilador.md) | OpenAPI 3.1 gerado na compilação, com as regras como JSON Schema; `/docs` próprio, sem CDN, dentro da CSP |
| [0040](0040-cli-titan-e-build-compartilhado.md) | CLI `titan` (`novo`, `construir`, `rotas`, `servir` com recarga) e `TITAN_TARGET_DIR` compartilhado; tempos medidos |
| [0041](0041-componentes-e-templates-desacucarados.md) | `componente` e o template desaçucarados em Titan comum: `titan_visao`/`titan_render_x`, o mesmo código nos dois alvos; CSP por construção; erros com a posição no `.html`; map em `{#para}` é erro |
| [0042](0042-reatividade-por-invalidacao-e-morph.md) | Reatividade por invalidação: todo evento refaz o HTML do componente e o morph o aplica posição por posição, sem DOM virtual; eventos delegados; ilha como raiz |
| [0043](0043-telas-ilhas-e-navegacao.md) | `como tela` (envelope no `<head>`, props por `Accept`, 204 para o que não é tela), Navigation API e View Transition, a fatia do cliente, ilhas com `carregar` |
| [0044](0044-css-com-escopo-e-o-build-do-cliente.md) | CSS com escopo pelo lightningcss; `dist/` minificado pelo oxc com hash no nome, importmap com `'sha256-...'` na CSP, `modulepreload`, cache imutável/ETag, `publico/`; runtime da tela 5,2 KB com gzip |
| [0045](0045-decimal-e-datas.md) | `decimal` exato (literal pelo texto, `/` só por `decimal.divide`), `data` em dias e `data_hora` em milissegundos UTC com o mesmo calendário nos dois alvos; fuso IANA (`jiff`/`Intl`); efeito `relogio`; paridade por oráculo |
| [0046](0046-modelo-e-titan-db.md) | `modelo` desaçucarado num record com metadados e relações (`Relacao<T>`, `com(...)`), `privado` fora do navegador; `titan-db` sobre sqlx com todo valor como parâmetro e os três bancos iguais; Active Record com erro de campo e 422 |
| [0047](0047-dsl-de-colunas-e-efeitos-do-banco.md) | A consulta como tipo (passos e fins) e a DSL de colunas conferida na compilação; efeitos `le`/`escreve`, `get` que escreve é erro sem `permite escrita`; transação por requisição em `task_local` dentro do lock do estado |
| [0048](0048-migracoes-e-sementes.md) | `titan-esquema`; migrações em TOML de operações neutras e reversíveis, estado pelo replay, diferença em fases, recriação no SQLite, compensação no MySQL; `./app migracao`, servidor não sobe com pendente; sementes numa transação |
| [0049](0049-sessao-em-cookie-cifrado-e-csrf.md) | A sessão num cookie cifrado e autenticado (XChaCha20-Poly1305), `__Host-` fora do loopback, `no-store` na resposta que a usou; o CSRF mascarado por página (BREACH) e a origem conferida |
| [0050](0050-formularios-tipados-e-aprimoramento-progressivo.md) | PRG com o `_volta` local; `<form acao>` desaçucarado do record e da rota; a regra D1 (alteração só por página do servidor); o `formulario.js` com o mesmo esquema do servidor; o valor do campo no evento |
| [0051](0051-paginas-de-erro-e-a-linha-de-base-de-seguranca.md) | Páginas de erro em HTML para quem as pede, `erro -> f` com um componente, a API em JSON; o ASVS 4.0.3 nível 1 em `docs/seguranca.md` e a suíte de segurança |
| [0052](0052-senha-token-limite-e-o-login-na-sessao.md) | `senha` (argon2id da OWASP, `comum`), `token` (HMAC por propósito), `limite` em janela deslizante; o login no cookie com a versão da sessão no banco, que revoga |
| [0053](0053-usuario-por-tipo-e-as-contas-no-programa.md) | `usuario -> f` e o parâmetro `U`/`U?` como exigência de login; `titan gerar autenticacao` escreve o módulo de contas no programa; grupos e permissões; `web.url` pelo `TITAN_URL` |
| [0054](0054-upload-e-armazenamento.md) | `web.Arquivo` com o tipo pelos bytes; `tamanho_maximo` e `tipos` nos dois lados; `arquivos` com chave aleatória, em disco ou S3 (SigV4 própria), servido sem executar e ligado à sorte da requisição |
| [0055](0055-saida-para-a-rede-e-email.md) | `titan-rede`: TLS e HTTP de saída num lugar só, sem cliente livre na linguagem (SSRF); `email` por SMTP com STARTTLS obrigatório; o record de uma capability |
| [0056](0056-tarefas-e-agendador-no-banco.md) | Fila e agenda em tabelas do banco do programa, na transação da requisição; prazo renovado e tentativa como posse; a vez calculada pelo relógio, de uma réplica só; SQLite em WAL |
| [0057](0057-cache-em-memoria.md) | `cache` de texto na memória, com prazo e teto; o que a requisição guarda só entra se ela der certo |
| [0058](0058-admin-gerado-em-titan.md) | `admin "/x" -> f` vira um módulo Titan gerado, com o mesmo checker, CSRF e transação; sem JavaScript; `procura` na consulta, sem maiúsculas nem acentos, igual nos três bancos |
| [0059](0059-traducoes-conferidas-na-compilacao.md) | `traducoes/<idioma>.toml` e `t("chave", {...})` conferidos na compilação; o idioma da requisição; `formata` com tabela própria, igual no servidor e no navegador |
| [0060](0060-login-por-oidc.md) | `oidc.inicia`/`oidc.conclui`: código de autorização com PKCE, `state` e `nonce` de um segredo por tentativa; o token conferido por inteiro; a pessoa pelo assunto, e não pelo e-mail |
| [0061](0061-testes-do-programa-em-titan.md) | `testes/*.titan` e `function teste_x()`, sem declaração nova; um processo e um SQLite por teste; o navegador de mentira pelas camadas do servidor; o ambiente de quem chama não entra |
| [0062](0062-geradores-tudo-ou-nada.md) | O que sai é código do projeto; o gerador confere o programa inteiro e desfaz se não compila; `dono:` em toda consulta, e a recusa do que o dono não protege |
| [0063](0063-o-editor-analisa-o-programa-inteiro.md) | O LSP confere o programa do `titan.toml` com os textos abertos, pela mesma função do compilador; o arquivo que não se lê fica como era; o completar parte do texto |
| [0064](0064-saude-prontidao-e-implantacao.md) | `/_titan/saude` e `/_titan/pronto`; a prontidão que cai antes de parar; `TITAN_MIGRAR` com trava; `titan gerar implantacao` para o Swarm com o Traefik, pelo endereço do serviço |
| [0065](0065-versoes-presas-e-integridade.md) | O programa compila com o `Cargo.lock` do framework, conferido contra o RustSec; o `integrity` nas páginas e no importmap |
