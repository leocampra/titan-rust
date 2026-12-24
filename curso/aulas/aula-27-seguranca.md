# Aula 27 · Ataque o seu próprio sistema

**Módulo 5: Contas e segurança** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** conhece quatro ataques comuns, viu cada um falhar e sabe o que continua sendo responsabilidade dele.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais, o `titan servir` rodando e as duas contas das sementes.

## Abertura

> Segurança não é um botão. É saber o que pode dar errado. Hoje a gente ataca o nosso sistema, só o nosso, na nossa máquina, e vê o que acontece.

**Nota para você:** diga com clareza que se testa só o próprio sistema. Testar o dos outros sem autorização é crime.

```sh
titan servir
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->

## 1. Código no lugar do nome (XSS)

**Tela:** cadastre um cliente com este nome: `<script>alert(1)</script>`.

<!-- envia /clientes/novo -> /clientes {"nome": "<script>alert(1)</script>", "telefone": "11 90000-0000", "email": ""} 303 /clientes/6 -->
<!-- abre /clientes/6 200 "&lt;script&gt;alert(1)" -->

> Se a página escrevesse isso como veio, o navegador de quem abrisse a lista rodaria o meu código, com a conta da pessoa. Aqui aparece só o texto. Tudo o que sai entre chaves é tratado como texto, sem exceção.

**Tela:** `Ctrl+U`: o nome no código da página.

## 2. O endereço do vizinho

**Tela:** `/ordens/5`, que é da outra loja.

<!-- abre /ordens/5 404 -->

> Esse você já fechou na aula 25. Guarde: o framework não sabe de quem é cada registro. Essa parte é sua.

## 3. O pedido que vem de outro site (CSRF)

> Você está com o sistema aberto numa aba. Em outra, abre um site malicioso, que manda um formulário para o seu sistema. O navegador levaria o seu login junto.

**Tela:** o terminal. O `curl` faz o papel do outro site.

```sh
curl -s -o /dev/null -w "%{http_code}\n" -X POST http://localhost:8000/ordens/1/avancar -H "Origin: https://site-malicioso.exemplo"
```
```saida
403
```

> Quatrocentos e três: recusado. Todo formulário nosso leva um código que só a nossa página conhece, e o Titan confere de onde veio o pedido. Você viu esse campo escondido na aula 20.

## 4. A senha no banco

**Tela:** olhe a tabela de usuários. Se não tiver o `sqlite3`: `sudo apt install sqlite3`.

<!-- pula -->
```sh
sqlite3 assistencia.db "select email, senha_resumo from usuario"
```

> Isto é o que alguém veria se roubasse o banco. Não é a senha, nem dá para voltar para ela. As duas contas têm a mesma senha, e os textos são diferentes. No seu código, esse campo está marcado como `privado`.

## 5. O que o Titan põe em toda resposta

```sh
curl -sI http://localhost:8000/ | grep -i "content-security-policy\|x-frame\|x-content-type\|referrer"
```
```saida
content-security-policy
```

> São ordens para o navegador. Por exemplo: só rode código que veio deste site.

## 6. O que continua sendo seu

**Tela:** esta lista.

- De quem é cada registro: a função `acha`, com o usuário.
- As regras do negócio: conferidas no servidor, nunca só na página.
- O `TITAN_SEGREDO` e a senha do banco: fora do GitHub.
- Cópia de segurança do banco.
- Só guardar o dado pessoal que você precisa.

## Erro de propósito

**Tela:** ponha um `<script>` dentro de um template e salve.

<!-- guarda -->
```diff src/sobre.html
   <h1>Sobre a loja</h1>
+  <script>alert("oi")</script>
```
<!-- falha -->
```sh
titan rotas
```
```saida
sobre.html
```
<!-- desfaz -->

> Nem você pode. Código que roda no navegador tem outro lugar, e é o assunto do próximo módulo.

## Tarefa

> Abra o `docs/seguranca.md` na pasta do Titan. Escolha um item da lista, e descubra se ele é do framework ou é seu.

## Fechamento

> Sistema fechado. No próximo módulo ele ganha vida: páginas que respondem sem recarregar.
