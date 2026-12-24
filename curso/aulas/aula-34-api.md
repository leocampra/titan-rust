# Aula 34 · A API: os mesmos dados para outros programas

**Módulo 7: Além da página** · 8 min · pasta `~/curso/assistencia`

**Ao final, o aluno** oferece dados em JSON, com documentação pronta, e sabe o que não expor.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais e o `titan servir` rodando.

## Abertura

> Um aplicativo de celular, a tela da recepção, a planilha do contador. Nenhum deles quer HTML. Eles querem os dados.

## 1. As rotas da API

**Tela:** `src/ordens.titan`: dois records e duas funções.

```diff src/ordens.titan
+-- O que a API conta de uma ordem.
+record ResumoDaOrdem
+    numero: integer
+    aparelho: string
+    situacao: Situacao
+    entrada: data
+    valor: decimal
+end
+
+record Acompanhamento
+    aparelho: string
+    situacao: Situacao
+end
+
+function em_json(u: contas.Usuario): {ResumoDaOrdem}
+    return Ordem.onde(dono_id == u.id).ordenar_desc(id).limite(100)
+        .selecionar({numero = id, aparelho = aparelho, situacao = situacao, entrada = entrada, valor = valor})
+end
+
+function acompanhar_em_json(passe: string): Acompanhamento?
+    local numero? = token.confere("acompanhar a ordem", passe)
+    if numero ~= nil then
+        local ordem? = Ordem.buscar(texto.para_inteiro(numero))
+        if ordem ~= nil then
+            return {aparelho = ordem.aparelho, situacao = ordem.situacao}
+        end
+    end
+    return nil
+end
+
 function acompanhar(passe: string): Acompanhar?
```

> É uma função comum que devolve um record, ou uma lista. Nada de montar JSON na mão. E eu escolho o que sai: não devolvo o modelo inteiro.

```diff src/app.titan
+rotas api "/api"
+    get "/servicos" -> site.servicos
+    get "/acompanhar/{passe}" -> ordens.acompanhar_em_json
+    get "/ordens" -> ordens.em_json
+end
+
 rotas web
     erro -> site.erro
```

> Lembra do `rotas api` da aula 12? Voltou. O que está aqui responde JSON, inclusive nos erros. E a primeira linha usa a função que o site já tinha.

## 2. Testar

```sh
titan servir
curl -s http://localhost:8000/api/servicos
```
```saida
"apelido":"tela"
```

```sh
curl -s -w " %{http_code}\n" http://localhost:8000/api/ordens
```
```saida
401
```

> A primeira é pública. A segunda recebe um `u`, então exige quem entrou. Numa página, isso levaria à tela de entrar. Numa API, é o código 401.

## 3. A documentação

**Tela:** `/docs` no navegador.

<!-- abre /docs 200 -->
<!-- abre /openapi.json 200 "/api/servicos" "/api/acompanhar/{passe}" -->

> Ninguém escreveu isto. Saiu dos tipos e das regras do código. Dá para experimentar daqui mesmo. E como sai do código, nunca fica velha.

**Tela:** entre na conta em outra aba, volte ao `/docs` e experimente `/api/ordens`.

<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /api/ordens 200 "\"numero\":" "Notebook" !"Videogame" -->

> No servidor, ela fica desligada: os arquivos de publicação da aula 37 já vêm com `TITAN_DOCS=0`. Se a sua API é para o público, troque por um.

## 4. De outro site

> Um site em outro endereço não consegue ler a sua API pelo navegador, e isso é bom. Se você quiser permitir, diga qual, com `TITAN_CORS`. Um por um, e não "todos".

## Erro de propósito

**Tela:** devolva o cliente inteiro, com telefone e e-mail, na rota pública. Compila.

> Repare que, desta vez, não tem mensagem de erro. O compilador confere tipos, e não bom senso. Quem decide o que é público é você. Antes de abrir uma rota, leia o record dela em voz alta.

## Tarefa

> Crie `/api/ordens/{id}`, que devolve uma ordem só, e responde 404 para a ordem de outra loja.

## Fechamento

> O sistema está completo. No último módulo a gente testa, troca o banco e coloca no ar.
