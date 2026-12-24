# Aula 35 · Testes: mexer sem medo

**Módulo 8: Qualidade e produção** · 10 min · pasta `~/curso/assistencia`

**Ao final, o aluno** testa uma regra, uma página e um e-mail, e vê um teste pegar uma falha de segurança.

**Deixe pronto antes de gravar:** `source ambiente.sh` no terminal; o `titan servir` parado.

## Abertura

**Tela:** você, na câmera.

> Sistema pronto não é o que funciona hoje. É o que continua funcionando depois que você mexe. Neste módulo a gente testa, troca o banco e coloca no ar.

## 1. A regra, sozinha

**Tela:** arquivo novo, `testes/ordens.titan`.

```titan testes/ordens.titan
-- Os testes das ordens: `titan testar ordens`.
import clientes
import contas
import ordens
import tempo
import teste

local function loja(endereco: string): contas.Usuario
    return contas.Usuario.criar({nome = "Loja", email = endereco, senha_resumo = "x", versao_da_sessao = 1})
end

local function ordem_de(u: contas.Usuario, quanto: decimal): ordens.Ordem
    local ana = clientes.Cliente.criar({dono_id = u.id, nome = "Ana", telefone = "11 98888-1111", email = "ana@exemplo.com"})
    return ordens.Ordem.criar({
        dono_id = u.id,
        cliente_id = ana.id,
        aparelho = "Celular",
        defeito = "Tela quebrada",
        situacao = ordens.EmConserto,
        valor = quanto,
        entrada = tempo.data(2026, 12, 1),
        foto = nil
    })
end

function teste_da_situacao_para_a_proxima()
    local depois? = ordens.proxima(ordens.Recebida)
    teste.igual(depois, ordens.EmConserto)
    teste.confere(ordens.proxima(ordens.Entregue) == nil, "de entregue não se vai a lugar nenhum")
end

function teste_sem_valor_nao_fica_pronta()
    local u = loja("a@loja.exemplo")
    local ordem = ordem_de(u, 0.00)
    local n = teste.navegador()
    n:entra(u.id, u.versao_da_sessao)
    local r = n:envia("/ordens/" .. ordem.id .. "/avancar", {})
    teste.igual(r.erros["id"], "ponha o valor antes de marcar como pronta")
end

function teste_a_ordem_e_so_da_loja_dela()
    local dona = loja("a@loja.exemplo")
    local vizinha = loja("b@loja.exemplo")
    local caminho = "/ordens/" .. ordem_de(dona, 100.00).id

    local n = teste.navegador()
    teste.igual(n:abre(caminho).status, 303)
    n:entra(vizinha.id, vizinha.versao_da_sessao)
    teste.igual(n:abre(caminho).status, 404)
    n:entra(dona.id, dona.versao_da_sessao)
    teste.igual(n:abre(caminho).status, 200)
end

function teste_pronta_manda_o_email_com_o_link()
    local u = loja("a@loja.exemplo")
    local ordem = ordem_de(u, 100.00)
    local n = teste.navegador()
    n:entra(u.id, u.versao_da_sessao)
    n:envia("/ordens/" .. ordem.id .. "/avancar", {})

    teste.igual(teste.roda_tarefas(), 1)
    local carta = teste.emails()[1]
    teste.igual(carta.para, "ana@exemplo.com")

    -- O link abre para quem não tem conta.
    local r = teste.navegador():abre(carta.links[1])
    teste.igual(r.status, 200)
    teste.contem(r.corpo, "Pronta")
end
```

> O primeiro teste é da aula 11: chama a função e compara. Os outros usam o `teste.navegador`. Ele abre páginas, envia formulários e entra numa conta, sem abrir um navegador de verdade. Por isso é rápido.

> Repare no terceiro. Quem não entrou é mandado para o login. A vizinha recebe "não encontrado". A dona vê. São as três respostas que a gente prometeu na aula 25.

> E no último, o e-mail inteiro: roda a fila, abre a carta e segue o link.

```sh
titan testar ordens
```
```saida
4 testes passaram
```

> Cada teste tem um banco só dele, novo e vazio. Um não atrapalha o outro, e o seu banco fica fora disso.

## Erro de propósito: a falha que ninguém viu

**Tela:** na função `acha`, em `src/ordens.titan`, apague a parte do dono.

<!-- guarda -->
```diff src/ordens.titan
-    return Ordem.onde(dono_id == u.id and id == qual).com(cliente).primeiro()
+    return Ordem.onde(id == qual).com(cliente).primeiro()
```
<!-- falha -->
```sh
titan testar ordens
```
```saida
FALHOU...ordens.a_ordem_e_so_da_loja_dela
```

**Tela:** o teste vermelho, com o arquivo, a linha, o que veio e o que se esperava.

> Compila. As páginas abrem. Se você testar com a sua conta, está tudo certo. E o sistema está vazando as ordens de todo mundo. Só este teste viu. Desfaça.

<!-- desfaz -->

```sh
titan testar
```
```saida
testes passaram
```

> Rode todos antes de cada publicação. São segundos.

## Tarefa

> Escreva o teste da foto: a vizinha não vê a foto da ordem. Dica: `n:envia_arquivo`.

## Fechamento

> Na próxima, a gente troca o banco. Sem mudar uma linha de código.
