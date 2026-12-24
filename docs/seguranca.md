# Segurança do Titan Web

O Titan Web é seguro por padrão naquilo que é do framework:

- o escape no template e as props escapadas;
- o CSRF, a sessão cifrada e os cabeçalhos;
- o erro sem detalhe.

O que depende do programa fica com ele, e este documento diz o quê. A
referência é o **OWASP ASVS 4.0.3, nível 1**: os 128 requisitos, item por
item, tirados do CSV oficial do projeto (`OWASP/ASVS`, tag `v4.0.3`).

## Como ler

Cada item tem uma situação:

| Situação | Quer dizer |
|:--|:--|
| **Framework** | o Titan Web faz, sem o programa pedir; a coluna "Como" diz como e o teste que confere |
| **Parcial** | o framework faz uma parte; a coluna diz o que falta e de quem |
| **Da aplicação** | depende do que o programa faz; o framework dá a ferramenta, quando há |
| **Implantação** | é do proxy, do servidor ou do DNS (TLS, domínios) |
| **Contas** | faz o módulo que `titan gerar autenticacao` escreve no projeto. O código é do programa: quem o muda responde pela mudança |
| **Não se aplica** | o framework não tem o recurso (XML, LDAP, SOAP, SMS, OTP) |

Os testes citados:

| Nome | Onde |
|:--|:--|
| `t167` | `crates/titanc/tests/integration.rs`, `t167_suite_de_seguranca`: a suíte de segurança, um programa servido de verdade |
| `t160` a `t185` | os testes de integração das tarefas de mesmo número: sessão, CSRF, reexibição, formulário, páginas de erro, senha e limite, login, usuário por tipo, upload, arquivos, e-mail, tarefas, cache, admin, idioma e OIDC |
| `gerar` | `crates/titan-cli/tests/gerar_autenticacao.rs`: um projeto novo com o módulo de contas, percorrido por HTTP, com os links tirados dos e-mails |
| `titan-web` | `crates/titan-web/src/tests.rs` e os testes de `sessao.rs` |
| `t138` | o oráculo de render: o mesmo HTML no Rust, no JS e no DOM, com 300 sementes |
| `auditoria` | `scripts/auditoria.sh`: o `Cargo.lock` contra os avisos do RustSec |
| `implantacao` | `e2e/implantacao/rodar.sh`: a loja numa stack do Swarm, atualizada com carga |
| Playwright | `e2e/navegador/`, num Chromium de verdade, no servidor de homologação: a loja com contas, administração e foto |

## O que o framework garante

Em resumo, antes da lista:

- **Escape por contexto**, no Rust e no JS, com a paridade conferida por
  oráculo:
  - no texto e no atributo, o escape do HTML;
  - no URL de um dado (`href={x}`, `src={x}`), `javascript:`, `vbscript:` e
    `data:` viram `#`;
  - as props de uma tela vão num `<script type="application/json">`, com
    `<`, `>` e `&` como `<`, `>` e `&`.

  Os templates são compilados no build, e o dado nunca vira template. O
  runtime não usa `eval` nem `new Function`.
- **CSP sem `unsafe-inline` nem `unsafe-eval`:**
  `default-src 'self'; frame-ancestors 'none'; base-uri 'self';
  form-action 'self'`. O único script inline (o importmap) entra pelo hash.
- **CSRF** em toda alteração de `rotas web`:
  - um token mascarado por página, com o segredo na sessão;
  - a origem conferida (`Origin` e `Sec-Fetch-Site`);
  - o cookie `SameSite=Lax`.

  Nas `rotas api`, o token só é exigido quando a requisição traz o cookie
  da sessão (a API autenticada por `Authorization` não muda).
- **A sessão num cookie cifrado e autenticado** (XChaCha20-Poly1305, com a
  chave de `TITAN_SEGREDO`). Os atributos são `HttpOnly`, `SameSite=Lax` e
  `Path=/`; fora do loopback, também `Secure` e o prefixo `__Host-`. O
  cookie adulterado, expirado ou de outra chave vale como sem sessão.
- **O campo `privado`** de um modelo não sai do servidor: fica fora do
  JSON, das props e do bundle, e o componente que tenta lê-lo não compila.
- **O erro sem detalhe:**
  - o 500 responde só o id da requisição, e a mensagem vai para o log;
  - para quem pede HTML, uma página (a padrão ou a de `erro -> f`);
  - para a API, JSON.
- **Os cabeçalhos:**
  - `X-Content-Type-Options: nosniff`;
  - `X-Frame-Options: DENY`;
  - `Referrer-Policy: strict-origin-when-cross-origin`;
  - `Cross-Origin-Opener-Policy: same-origin`;
  - `Permissions-Policy` fechada;
  - o HSTS fora do loopback;
  - `Cache-Control: private, no-store` na resposta que usou a sessão;
  - `Content-Disposition: attachment` no JSON da API.

  O framework não manda `Server` nem `X-Powered-By`.
- **As regras de compilação**, que recusam o código inseguro antes de ele
  rodar:
  - o `get` que escreve no banco (sem `permite escrita`);
  - a tela cujo controlador escreve;
  - o formulário de alteração num componente que roda no navegador (D1);
  - o componente que lê um `privado`;
  - a página de erro que usa o banco ou a sessão.

## Os cuidados do programa

- **Uma rota `web` que devolve `string` responde o texto como HTML, sem
  escape.** É a saída de quem monta a página à mão. Com dado do usuário,
  use um componente com `visao`, que escapa por contexto.
- **`web.redireciona(url)` vai aonde o programa mandar.** Com um destino
  vindo do usuário, confira-o contra uma lista. O `_volta` dos formulários
  o framework já restringe ao próprio site.
- **`io.ler_arquivo` e `io.escrever_arquivo`** com um caminho vindo do
  usuário são inclusão de arquivo local: confira o caminho.
- **O dono do registro é o programa que confere.** O framework exige o login
  pelo tipo do parâmetro (`u: contas.Usuario`), e o módulo gerado traz grupos
  e permissões. Que o gasto 7 é da Ana, só a consulta sabe: comece-a pelo dono
  (`Gasto.onde(dono_id == u.id and id == gasto_id)`), e o de outra pessoa dá
  404.
- **O limite de tentativas é por processo.** Com mais de uma réplica, some o
  do proxy.
- **O HTML de um e-mail é do programa.** `email.envia` protege os cabeçalhos e
  o destinatário, e não o corpo.
- **O TLS de saída (S3, SMTP, OIDC) usa o `ring`,** que não tem troca de chaves
  pós-quântica: o que alguém gravar hoje poderia ser aberto por um computador
  quântico no futuro (ADR 0055).
- **A mensagem de um erro de execução vai para o log.** Não ponha nela
  senha nem dado pessoal.

## V2 — Autenticação

O framework dá as peças: `senha` (argon2id), `token` (assinado, com propósito e
validade), `limite`, o login na sessão e o usuário por tipo. O fluxo é do
módulo que `titan gerar autenticacao` escreve no projeto (**Contas**). O login
por um provedor (Keycloak e outros) é a capability `oidc`: ali, as senhas e o
segundo fator são do provedor.

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 2.1.1 | Senha com pelo menos 12 caracteres | Contas | `tamanho 12..128` nos records de cadastro e de troca. `gerar`, Playwright |
| 2.1.2 | Senha de 64 aceita; acima de 128, recusada | Contas | Idem. O argon2id não tem o corte de 72 bytes do bcrypt |
| 2.1.3 | Senha sem truncamento | Framework | Nada trunca a senha, nem junta espaços. `titan-contas` |
| 2.1.4 | Qualquer caractere Unicode imprimível | Framework | A `string` é UTF-8, e a senha vai ao argon2id byte a byte |
| 2.1.5 | O usuário pode trocar a senha | Contas | `/conta`. `gerar` |
| 2.1.6 | A troca pede a senha atual e a nova | Contas | A senha atual é conferida antes da troca. `gerar` |
| 2.1.7 | Senha conferida contra vazadas | Contas | `senha.comum(s)`: as 46 mil senhas de 12 ou mais caracteres mais usadas nos vazamentos, mais as repetições e as sequências. A conferência é local: a senha não vai a serviço nenhum. `titan-contas`, `gerar` |
| 2.1.8 | Medidor de força da senha | Contas | Um `<meter>` no cadastro e nas duas trocas: conta o tamanho, sem o que é repetição ou sequência. Não conhece a lista das senhas comuns, que é do servidor. `titan-cliente`, Playwright |
| 2.1.9 | Sem regras de composição | Contas | Só o tamanho e a lista de senhas comuns |
| 2.1.10 | Sem troca periódica obrigatória | Contas | Não há prazo nem histórico |
| 2.1.11 | Colar e gerenciadores de senha permitidos | Framework | O runtime não intercepta colar nem o preenchimento |
| 2.1.12 | Ver a senha mascarada | Contas | O botão "Ver a senha" em todo campo de senha. Enviar o formulário a esconde de novo. Playwright |
| 2.2.1 | Contra força bruta e teste de senhas vazadas | Contas | 5 tentativas por e-mail e endereço em 5 minutos, 20 por endereço e 50 por e-mail por hora, com a mesma mensagem e o mesmo tempo com e sem conta. Quem erra a senha de outra pessoa não a tranca fora. O limite é por processo. `t170`, `gerar`, Playwright |
| 2.2.2 | SMS e e-mail só como fator secundário | Contas | O e-mail só serve para recuperar a senha e confirmar o endereço |
| 2.2.3 | Aviso ao usuário depois de mudança de credencial | Contas | A troca de senha avisa por e-mail, também quando veio do "esqueci a senha". `gerar` |
| 2.3.1 | Senha inicial e código de ativação aleatórios | Não se aplica | Ninguém recebe senha inicial: cada um cria a sua |
| 2.5.1 | Segredo de recuperação não vai em claro | Contas | O link leva o id e a versão da sessão, assinados, vale 1 hora e uma vez. A senha nunca vai por e-mail. `gerar`, Playwright |
| 2.5.2 | Sem dica de senha nem pergunta secreta | Contas | Não há |
| 2.5.3 | A recuperação não revela a senha atual | Contas | Só o resumo existe; a recuperação cria uma senha nova |
| 2.5.4 | Sem conta padrão ou compartilhada ("admin") | Da aplicação | As sementes (`[web] sementes`) não devem criar conta com senha fixa |
| 2.5.5 | Aviso quando um fator muda | Contas | O aviso por e-mail da troca de senha. `gerar` |
| 2.5.6 | Recuperação por mecanismo seguro | Contas | O link assinado, com a mesma resposta para quem tem e quem não tem conta. `gerar`, Playwright |
| 2.7.1 | Sem SMS em claro por padrão | Não se aplica | O plano não tem SMS |
| 2.7.2 | O código fora de banda expira em 10 minutos | Não se aplica | Idem |
| 2.7.3 | O código fora de banda vale uma vez | Não se aplica | Idem |
| 2.7.4 | Canal fora de banda seguro e independente | Não se aplica | Idem |
| 2.8.1 | O OTP tem validade definida | Não se aplica | O plano não tem OTP |

## V3 — Sessão

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 3.1.1 | O token da sessão nunca no URL | Framework | Só no cookie. O token CSRF vai no corpo ou no `X-Titan-CSRF`, e não é o da sessão. `t167` |
| 3.2.1 | Token novo ao autenticar | Framework | `sessao.entra` cifra de novo, com um nonce aleatório, e troca o segredo do CSRF: o token do formulário de entrar deixa de valer. O `__Host-` impede que um subdomínio plante a sessão. `t171`, `t167` |
| 3.2.2 | Pelo menos 64 bits de entropia | Framework | Chave de 256 bits, nonce aleatório de 192 bits, e o AEAD autentica: forjar exige a chave. `titan-web` (`cookie_adulterado_ou_expirado_vale_como_sem_sessao`), `t167` |
| 3.2.3 | Token guardado de forma segura no navegador | Framework | Cookie `HttpOnly`; o runtime não usa `localStorage` nem `sessionStorage`. `t167` |
| 3.3.1 | Sair e expirar invalidam a sessão | Framework e contas | A expiração vai dentro do conteúdo autenticado, e o servidor a confere. A versão da sessão no usuário a revoga: trocar a senha ou "sair de todos os aparelhos" tira os outros, inclusive uma cópia do cookie. `sessao.sai()` sozinha apaga o cookie deste navegador, e uma cópia capturada antes vale até expirar. `t160`, `gerar`, Playwright |
| 3.3.2 | Reautenticação periódica | Framework | Sem uso, a sessão acaba em 2 horas (30 dias com "lembrar de mim"); e 30 dias depois da entrada, com ou sem uso (`TITAN_SESSAO_MAXIMO_DIAS`). `titan-web` |
| 3.4.1 | Cookie com `Secure` | Framework | Fora do loopback (em `localhost` o desenvolvimento roda em HTTP). `t167` |
| 3.4.2 | Cookie com `HttpOnly` | Framework | `t167`, `titan-web` |
| 3.4.3 | Cookie com `SameSite` | Framework | `SameSite=Lax`. `t167` |
| 3.4.4 | Cookie com o prefixo `__Host-` | Framework | `__Host-titan_sessao` fora do loopback. Só esse nome é lido, e o sem prefixo é ignorado. `t167` |
| 3.4.5 | `Path` restrito quando o domínio é compartilhado | Framework e implantação | `Path=/` com `__Host-` (só o host, sem `Domain`). Dois aplicativos no mesmo host precisam de hosts separados |
| 3.7.1 | Sessão válida ou reautenticação antes de operação sensível | Contas e da aplicação | Trocar a senha pede a atual. As outras operações sensíveis são do programa |

## V4 — Controle de acesso

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 4.1.1 | Controle de acesso no servidor | Framework | O tipo do parâmetro exige o login (`u: Usuario`), e os middlewares `com` rodam no servidor, antes do controlador. A tela e a ilha só desenham; o que elas recebem são props, sem `privado`. `t172` |
| 4.1.2 | Atributos de acesso fora do alcance do usuário | Framework e da aplicação | A sessão é cifrada e autenticada; o `privado` não sai do servidor. O resto é do programa. `t167` |
| 4.1.3 | Menor privilégio | Contas e da aplicação | Quem não está num grupo com a permissão não tem nenhuma; o admin inteiro pede uma. As permissões são um `enum` do programa. `gerar`, Playwright |
| 4.1.5 | O controle falha fechado, também numa exceção | Framework | Um erro no middleware ou no controlador responde 500: nada depois dele roda, a transação volta e o que mudou na sessão também. `t160`, `titan-web` (`protegido_apanha_o_abortar_e_o_panico`) |
| 4.2.1 | Contra IDOR | Da aplicação | A consulta começa pelo dono, e o de outra pessoa dá 404. O módulo gerado traz o modelo pronto num comentário |
| 4.2.2 | Anti-CSRF forte | Framework | O token por sessão, mascarado a cada página, e a origem conferida. `t161`, `t167` |
| 4.3.1 | Admin com MFA | Parcial | O admin (T182) exige o login e a permissão, em toda rota dele. O segundo fator não é do framework: com o `oidc`, é do provedor. `t182`, Playwright |
| 4.3.2 | Sem listagem de diretório | Framework | `publico/` serve arquivos, nunca a lista; o caminho com `..` ou fora da pasta responde 404. `titan-web` (`cliente_com_hash_etag_publico_e_csp`) |

## V5 — Validação, sanitização e codificação

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 5.1.1 | Contra poluição de parâmetros | Framework | Cada parâmetro tem uma origem só (caminho, query ou corpo), a que a rota declara. Repetido na query, vale o primeiro. `t167` |
| 5.1.2 | Contra atribuição em massa | Framework | O corpo decodifica para o record declarado. Só os campos dele entram, e o resto é ignorado: o `id` e os campos automáticos de um modelo não vêm da requisição se o record não os declara |
| 5.1.3 | Toda entrada validada por lista positiva | Framework | Tipos e regras no campo (`tamanho`, `minimo`, `maximo`, `formato`, `padrao`, enums). O que não confere responde 422, antes do controlador. `t164` (oráculo de 300 envios) |
| 5.1.4 | Dado estruturado com tipo e esquema | Framework | Idem; o OpenAPI descreve o esquema das `rotas api` |
| 5.1.5 | Redirecionamento só para destino permitido | Framework e da aplicação | O `_volta` (PRG) só aceita um caminho deste site; senão, vale o `Referer` deste site, e por fim `/`. A `volta` da entrada passa por `web.caminho_local`. `web.redireciona(url)` é do programa. `t167`, `titan-web`, `gerar` |
| 5.2.1 | HTML de editor rico sanitizado | Da aplicação | O template não tem saída de HTML cru; a rota `web` que devolve `string` tem, e é do programa |
| 5.2.2 | Dado não estruturado com caracteres e tamanho limitados | Framework e da aplicação | As regras `tamanho` e `formato`; o programa as declara |
| 5.2.3 | Sanitizar o que vai para o e-mail | Framework | `email.envia` recusa quebra de linha e outro caractere de controle nos cabeçalhos e aceita um destinatário só. O `html` da mensagem é do programa. `titan-email` (`sem_injecao`) |
| 5.2.4 | Sem `eval` | Framework | A linguagem não tem `eval`; o runtime não usa `eval` nem `new Function`; a CSP não libera `unsafe-eval`. `t167` |
| 5.2.5 | Contra injeção de template | Framework | Os templates são compilados no build; o dado do usuário nunca vira template |
| 5.2.6 | Contra SSRF | Framework | O programa não faz requisição HTTP livre. O framework só fala com o S3, o SMTP e o provedor OIDC da configuração do servidor, e não segue redirecionamento. O link de um e-mail usa o `TITAN_URL`, e nunca o `Host` do pedido. `titan-rede`, `t181` |
| 5.2.7 | SVG enviado pelo usuário | Framework | O SVG é `text/plain`, desce como anexo `.svg.txt` e não abre no navegador. `t176` |
| 5.2.8 | Markdown, CSS ou XSL do usuário | Não se aplica | O framework não interpreta esse conteúdo |
| 5.3.1 | Codificação pelo contexto | Framework | No texto e no atributo, o escape do HTML. No URL de um dado, `javascript:`, `vbscript:` e `data:` viram `#`. Nas props, o JSON com `<`, `>` e `&` escapados. O mesmo escape no Rust e no JS. `t167`, `t138` |
| 5.3.2 | O conjunto de caracteres preservado | Framework | UTF-8 em toda parte; `charset=utf-8` no `Content-Type` |
| 5.3.3 | Escape automático contra XSS refletido, guardado e de DOM | Framework | Idem 5.3.1. O morph monta o HTML num `<template>` inerte e não executa script. A exceção é a rota `web` que devolve `string`. `t167`, `t138`, Playwright |
| 5.3.4 | Consultas parametrizadas | Framework | O `titan-db` gera o SQL com parâmetros (`$1`, `?`), e a linguagem não tem SQL cru |
| 5.3.5 | Codificação contra outras injeções | Framework | Os cabeçalhos são conferidos antes de sair (`define_cabecalho`, `redireciona`) |
| 5.3.6 | Contra injeção de JSON | Framework | O JSON é sempre codificado pelo serializador; o navegador lê com `JSON.parse` |
| 5.3.7 | Contra injeção de LDAP | Não se aplica | Sem LDAP |
| 5.3.8 | Contra injeção de comando do sistema | Não se aplica | A biblioteca padrão não executa processos |
| 5.3.9 | Contra inclusão de arquivo local ou remoto | Framework e da aplicação | `publico/` é confinado à pasta; os templates são fixos no build. `io.ler_arquivo` com caminho do usuário é do programa. `titan-web` |
| 5.3.10 | Contra injeção de XPath ou XML | Não se aplica | Sem XML |
| 5.5.1 | Objeto serializado com integridade | Framework | O único objeto que volta do navegador é a sessão, cifrada e autenticada |
| 5.5.2 | Parser de XML restrito | Não se aplica | Sem XML |
| 5.5.3 | Desserialização segura | Framework | JSON e formulário decodificam para tipos declarados, sem tipo polimórfico |
| 5.5.4 | `JSON.parse` no navegador | Framework | O runtime usa `JSON.parse` |

## V6 — Criptografia

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 6.2.1 | O módulo criptográfico falha com segurança, sem oráculo de padding | Framework | AEAD (XChaCha20-Poly1305), sem padding. Qualquer falha (base64, tamanho, autenticação, JSON) vale como sem sessão, com a mesma resposta. O token assinado e o do OIDC são conferidos em tempo constante ou por assinatura. `titan-web`, `t167`, `titan-oidc` |

## V7 — Registro e erros

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 7.1.1 | Sem credenciais no log | Parcial | O registro de cada requisição leva o método, o caminho sem a query, o status, o tempo e o id; nada de cabeçalho, cookie ou corpo. O segredo do OIDC, a senha do SMTP e a chave do S3 não aparecem em erro nenhum. `TITAN_SMTP_URL=log:` escreve o e-mail inteiro no log, com os links: só para o desenvolvimento. A mensagem de um erro de execução é do programa |
| 7.1.2 | Sem outros dados sensíveis no log | Da aplicação | Idem |
| 7.4.1 | Mensagem genérica com um id | Framework | O 500 responde "erro interno" com o id da requisição; a mensagem vai para o log com o mesmo id. Para quem pede HTML, a página mostra só o id. `t166`, `titan-web` |

## V8 — Proteção de dados

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 8.2.1 | Sem cache de dado sensível | Framework | `Cache-Control: private, no-store` na resposta que usou a sessão, se a rota não disse outra coisa. `t167` |
| 8.2.2 | Nada sensível no armazenamento do navegador | Framework | O runtime não usa `localStorage`, `sessionStorage` nem IndexedDB; o cookie é cifrado e `HttpOnly` |
| 8.2.3 | O dado sai do navegador quando a sessão acaba | Framework | `sessao.sai()` apaga o cookie, e as páginas da sessão não ficam no cache. O que a página aberta mostra é do programa |
| 8.3.1 | Dado sensível no corpo, não na query | Framework e da aplicação | O `<form acao>` de uma alteração vai por POST; o formulário de um `get` (uma busca) põe os campos na query, e escolher é do programa |
| 8.3.2 | O usuário pode exportar ou apagar seus dados | Da aplicação | |
| 8.3.3 | Consentimento claro para o uso dos dados | Da aplicação | |
| 8.3.4 | O dado sensível identificado | Framework e da aplicação | `privado` marca o campo que não sai do servidor (JSON, props, bundle); classificar é do programa. `t148`, `t167` |

## V9 — Comunicação

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 9.1.1 | TLS em toda conexão do cliente | Implantação | O TLS fica no proxy (Traefik); o framework manda o HSTS fora do loopback. `t167` |
| 9.1.2 | Só cifras fortes | Implantação | |
| 9.1.3 | Só TLS 1.2 e 1.3 | Implantação | |

## V10 — Código malicioso

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 10.3.1 | Atualização automática segura e assinada | Não se aplica | Sem atualização automática |
| 10.3.2 | Integridade do código; nada de fonte não confiável | Framework | Todo JS e CSS vem da própria origem, com o hash do conteúdo no nome e `immutable`. A CSP é `script-src 'self'` mais o hash do importmap, sem CDN. As páginas levam o `integrity` de cada arquivo, e o importmap, o de cada módulo importado (este, só nos navegadores que o leem: Chrome 127, Safari 18 e Firefox 138 em diante). O que o template do programa pede por conta própria fica sem ele. `t142`, Playwright |
| 10.3.3 | Contra tomada de subdomínio | Implantação | |

## V11 — Lógica de negócio

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 11.1.1 | Passos em ordem, sem pular | Da aplicação | |
| 11.1.2 | Passos em tempo humano realista | Da aplicação | |
| 11.1.3 | Limites por usuário | Da aplicação | `limite.tenta(chave, maximo, segundos)` serve também para os limites do negócio |
| 11.1.4 | Contra automação excessiva | Parcial | O corpo é limitado, e `limite.tenta` está à mão. O módulo gerado limita a entrada, o cadastro e o "esqueci a senha"; o limite geral de requisições é do proxy |
| 11.1.5 | Limites contra riscos do negócio | Da aplicação | |

## V12 — Arquivos

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 12.1.1 | Sem arquivo grande demais | Framework | O corpo é limitado a 2 MiB (`LIMITE_DO_CORPO`), e só as rotas que recebem arquivo têm o `[web] limite_de_envio` (20 MB); o `tamanho_maximo` do campo limita cada arquivo. Acima do corpo, 413, também para quem pede HTML. `t175`, `titan-web` |
| 12.3.1 | O nome enviado não chega ao sistema de arquivos | Framework | O temporário e a chave de `arquivos.guarda` têm nome aleatório. `t175`, `t176` |
| 12.3.2 | Contra LFI pelo nome do arquivo | Framework | Só uma chave com a forma das de `guarda` chega ao destino; o resto é 404. `titan-arquivos` (`chave_de_fora_nao_chega_ao_disco`) |
| 12.3.3 | Contra RFI e SSRF pelo nome do arquivo | Framework | Idem: a chave nunca é um endereço |
| 12.3.4 | Contra download refletido (RFD) | Framework | O JSON da API vem como anexo de nome fixo (`api.json`), com `nosniff`. `t167` |
| 12.3.5 | Metadado de arquivo fora de API do sistema | Framework | Nenhum comando do sistema recebe o nome nem o conteúdo |
| 12.4.1 | Arquivo de fora guardado fora da raiz web | Framework e implantação | Os arquivos ficam no `TITAN_ARQUIVOS` (pastas `0700`, arquivos `0600`), e só saem por uma rota do programa. Não aponte para dentro de `publico/` |
| 12.4.2 | Antivírus no arquivo enviado | Implantação | O framework não traz antivírus. O tipo é conferido pelos bytes, e nada enviado é executado nem aberto como página |
| 12.5.1 | Só as extensões previstas são servidas | Parcial | `/_titan/` serve só os arquivos do build (a lista do manifesto). `publico/` serve o que estiver na pasta: não ponha fonte nem backup nela |
| 12.5.2 | Arquivo enviado nunca roda como HTML ou JS | Framework | O tipo servido é o detectado, com `nosniff` e CSP sem origem nenhuma; só imagem e PDF abrem no navegador. `t176` |
| 12.6.1 | Lista de destinos permitidos para o servidor | Framework | Só os endereços da configuração (5.2.6) |

## V13 — API

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 13.1.1 | Os mesmos codificadores e parsers em toda parte | Framework | Um roteador e um decodificador por formato, UTF-8 |
| 13.1.3 | O URL da API sem segredo | Framework e da aplicação | Nem a sessão nem o CSRF vão no URL; o resto é do programa |
| 13.2.1 | Só os métodos certos para cada recurso | Framework | Cada rota declara o método; os outros recebem 405. O `_metodo` só vale num POST de formulário das `rotas web`. `t167`, `t159` |
| 13.2.2 | Esquema conferido antes de aceitar o JSON | Framework | O corpo decodifica para o record declarado e passa pelas regras antes do controlador; o OpenAPI publica o esquema |
| 13.2.3 | API com cookie protegida contra CSRF | Framework | A alteração das `rotas api` que traz o cookie da sessão exige o token CSRF; a origem também é conferida. `t161` |
| 13.3.1 | Esquema XSD | Não se aplica | Sem SOAP |

## V14 — Configuração

| Item | Requisito | Situação | Como |
|:--|:--|:--|:--|
| 14.2.1 | Dependências atualizadas, conferidas no build | Framework | O programa compila com as versões do `Cargo.lock` do framework, que o `scripts/auditoria.sh` confere contra o RustSec: rode-o antes de cada versão. Quem publica o programa compila de novo para receber uma correção. `auditoria` |
| 14.2.2 | Sem recurso, documentação ou exemplo desnecessário | Framework | `TITAN_DOCS=0` tira o `/docs` e o `/openapi.json` do ar, e o `stack.yml` do `titan gerar implantacao` já vem com ela. A imagem leva só o executável. `titan-web`, `implantacao` |
| 14.2.3 | SRI no que vem de CDN | Não se aplica | Nada vem de CDN |
| 14.3.2 | Sem modo de depuração na produção | Framework | Não há modo de depuração; o erro de execução responde 500 genérico |
| 14.3.3 | Sem versão de componente nos cabeçalhos | Framework | Sem `Server` nem `X-Powered-By`. `t167` |
| 14.4.1 | `Content-Type` com `charset` em toda resposta | Framework | Também no 404 de um caminho que não existe; a resposta sem corpo (204, 303) não leva tipo. `t167` |
| 14.4.2 | `Content-Disposition: attachment` na API | Framework | No JSON das `rotas api`, inclusive no erro. `t167`, `titan-web` |
| 14.4.3 | CSP | Framework | Sem `unsafe-inline` nem `unsafe-eval`. `t167`, Playwright (nenhuma violação) |
| 14.4.4 | `X-Content-Type-Options: nosniff` | Framework | `t167` |
| 14.4.5 | HSTS com subdomínios | Framework | `max-age=31536000; includeSubDomains` fora do loopback. `t167` |
| 14.4.6 | `Referrer-Policy` | Framework | `strict-origin-when-cross-origin`. `t167` |
| 14.4.7 | Não pode ser embutido em outro site | Framework | `X-Frame-Options: DENY` e `frame-ancestors 'none'`. `t167` |
| 14.5.1 | Só os métodos em uso, e o resto registrado | Framework | Os outros recebem 405, que o registro da requisição anota. `t167` |
| 14.5.2 | `Origin` não decide autenticação | Framework | O `Origin` só serve para recusar a alteração de outro site, junto do token; nunca libera acesso |
| 14.5.3 | CORS com lista estrita | Framework | O CORS fica desligado por padrão. `TITAN_CORS` recebe a lista de origens; `*` é possível, e escolhê-lo é da implantação. `titan-web` (`cors_so_quando_configurado`), `t167` |
