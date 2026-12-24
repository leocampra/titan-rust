# Aula 25 · Cada loja no seu canto

**Módulo 5: Contas e segurança** · 11 min · pasta `~/curso/assistencia`

**Ao final, o aluno** faz com que cada conta só veja e só mude o que é dela.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais; o `titan servir` **parado**.

## Abertura

> A falha mais comum em sistema web não tem nada de filme de hacker. A pessoa está em `/ordens/12`, troca o doze por treze na barra de endereço, e vê a ordem de outra loja. Hoje a gente fecha isso, e o sistema passa a servir para várias lojas.

## 1. O dono nos modelos

**Tela:** `src/clientes.titan`.

```diff src/clientes.titan
 -- Os clientes da loja.
+import contas
 import moldura
@@
 modelo Cliente
+    dono: contas.Usuario
     nome: string      tamanho 2..80
-    telefone: string  tamanho 8..20, unico
+    telefone: string  tamanho 8..20, indice
     email: string?    formato email
 end
```

> O dono é o usuário que cadastrou. E o `unico` do telefone saiu. Por quê? Porque ele valia para o sistema inteiro: duas lojas podem ter o mesmo cliente. A conferência agora é por loja, e fica na função.

## 2. As funções dos clientes

**Tela:** troque da função `lista` até o fim do arquivo.

```sh
sed -i '/^function lista/,$d' src/clientes.titan
cat >> src/clientes.titan <<'FIM'
-- O cliente `qual`, se é desta loja. Toda busca de um registro passa por aqui.
function acha(u: contas.Usuario, qual: integer): Cliente?
    return Cliente.onde(dono_id == u.id and id == qual).primeiro()
end

function lista(u: contas.Usuario, busca: string?): ClientesLista
    if busca ~= nil then
        return {
            clientes = Cliente.onde(dono_id == u.id and (nome.procura(busca) or telefone.contem(busca)))
                .ordenar(nome).limite(50).todos(),
            busca = busca,
            aviso = nil
        }
    end
    return {
        clientes = Cliente.onde(dono_id == u.id).ordenar(nome).limite(50).todos(),
        busca = "",
        aviso = sessao.aviso()
    }
end

function novo(u: contas.Usuario): ClientesNovo
    return {}
end

-- Outro cliente desta loja já usa este telefone?
local function repetido(u: contas.Usuario, fone: string, menos: integer): boolean
    return Cliente.onde(dono_id == u.id and telefone == fone and id ~= menos).existe()
end

function cria(u: contas.Usuario, d: DadosDeCliente): web.Resposta
    if repetido(u, d.telefone, 0) then
        return web.invalido({["telefone"] = "já existe um cliente com este telefone"})
    end
    local cliente = Cliente.criar({dono_id = u.id, nome = d.nome, telefone = d.telefone, email = d.email})
    sessao.avisa(cliente.nome .. " foi cadastrado.")
    return web.redireciona(rota("clientes.mostra", cliente.id))
end

function mostra(u: contas.Usuario, id: integer): ClientesMostra?
    local cliente? = acha(u, id)
    if cliente ~= nil then
        return {cliente = cliente, aviso = sessao.aviso()}
    end
    return nil
end

function edita(u: contas.Usuario, id: integer): ClientesEdita?
    local cliente? = acha(u, id)
    if cliente ~= nil then
        return {cliente = cliente}
    end
    return nil
end

function atualiza(u: contas.Usuario, id: integer, d: DadosDeCliente): web.Resposta?
    local cliente? = acha(u, id)
    if cliente ~= nil then
        if repetido(u, d.telefone, id) then
            return web.invalido({["telefone"] = "já existe um cliente com este telefone"})
        end
        cliente.nome = d.nome
        cliente.telefone = d.telefone
        cliente.email = d.email
        cliente:salvar()
        sessao.avisa("Alterações gravadas.")
        return web.redireciona(rota("clientes.mostra", id))
    end
    return nil
end

function remove(u: contas.Usuario, id: integer): web.Resposta?
    local cliente? = acha(u, id)
    if cliente ~= nil then
        cliente:excluir()
        sessao.avisa(cliente.nome .. " foi excluído.")
        return web.redireciona(rota("clientes.lista"))
    end
    return nil
end
FIM
```

**Nota para você:** o bloco acima é um atalho para a conferência automática. No vídeo, faça no editor: ponha `u: contas.Usuario` na frente de cada função e troque `Cliente.buscar(id)` por `acha(u, id)`.

> São duas mudanças, repetidas. Toda função recebe `u`. E ninguém mais chama `buscar` direto: tudo passa pela `acha`, que procura só entre os clientes desta loja.

> E quando alguém digita o número de um cliente de outra loja? A `acha` não encontra, devolve `nil`, e a resposta é "não encontrado". Nem "proibido" ele diz, porque isso já contaria que o cliente existe.

## 3. O mesmo nas ordens

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 modelo Ordem
+    dono: contas.Usuario
     cliente: clientes.Cliente
@@
 function lista(u: contas.Usuario, em: Situacao?): OrdensLista
     if em ~= nil then
         return {
-            ordens = Ordem.onde(situacao == em).ordenar_desc(entrada).com(cliente).limite(100).todos(),
+            ordens = Ordem.onde(dono_id == u.id and situacao == em).ordenar_desc(entrada).com(cliente).limite(100).todos(),
             titulo = descreve(em),
-            quantas = Ordem.onde(situacao == em).contar(),
-            total = Ordem.onde(situacao == em).soma(valor),
+            quantas = Ordem.onde(dono_id == u.id and situacao == em).contar(),
+            total = Ordem.onde(dono_id == u.id and situacao == em).soma(valor),
             aviso = nil
         }
     end
     return {
-        ordens = Ordem.ordenar_desc(entrada).com(cliente).limite(100).todos(),
+        ordens = Ordem.onde(dono_id == u.id).ordenar_desc(entrada).com(cliente).limite(100).todos(),
         titulo = "Ordens de serviço",
-        quantas = Ordem.contar(),
-        total = Ordem.soma(valor),
+        quantas = Ordem.onde(dono_id == u.id).contar(),
+        total = Ordem.onde(dono_id == u.id).soma(valor),
         aviso = sessao.aviso()
     }
 end
 
--- A ordem `qual`, já com o cliente. Dentro do `onde`, `id` é a coluna.
-local function acha(qual: integer): Ordem?
-    return Ordem.onde(id == qual).com(cliente).primeiro()
+-- A ordem `qual`, se é desta loja, já com o cliente.
+local function acha(u: contas.Usuario, qual: integer): Ordem?
+    return Ordem.onde(dono_id == u.id and id == qual).com(cliente).primeiro()
 end
 
-function mostra(id: integer): OrdensMostra?
-    local ordem? = acha(id)
+function mostra(u: contas.Usuario, id: integer): OrdensMostra?
+    local ordem? = acha(u, id)
@@
-function novo(cliente: integer?): OrdensNovo
+function novo(u: contas.Usuario, cliente: integer?): OrdensNovo
@@
-    for c in clientes.Cliente.ordenar(nome).limite(500).todos() do
+    for c in clientes.Cliente.onde(dono_id == u.id).ordenar(nome).limite(500).todos() do
@@
-function cria(d: DadosDeOrdem): web.Resposta
-    if clientes.Cliente.buscar(d.cliente_id) == nil then
+function cria(u: contas.Usuario, d: DadosDeOrdem): web.Resposta
+    if clientes.acha(u, d.cliente_id) == nil then
         return web.invalido({["cliente_id"] = "escolha um cliente da lista"})
     end
     local ordem = Ordem.criar({
+        dono_id = u.id,
         cliente_id = d.cliente_id,
@@
-function avanca(id: integer): web.Resposta?
-    local ordem? = acha(id)
+function avanca(u: contas.Usuario, id: integer): web.Resposta?
+    local ordem? = acha(u, id)
```

> Atenção à função `cria`. O número do cliente vem do navegador. Se eu só conferisse que ele existe, daria para abrir uma ordem para o cliente de outra loja e ler o nome e o telefone dele na página. Por isso é a `acha`, com o usuário.

## 4. As sementes, com dono

> Os dados de exemplo também precisam de dono. Duas lojas, para a gente testar uma contra a outra.

```titan src/sementes.titan
-- Os dados de exemplo: `./assistencia semear`.
-- Entre com bia@loja.exemplo e a senha "a loja abre as nove".
import clientes
import contas
import ordens
import senha
import tempo

local function conta(quem: string, endereco: string): contas.Usuario
    local achada? = contas.Usuario.onde(email == endereco).primeiro()
    if achada ~= nil then
        return achada
    end
    return contas.Usuario.criar({
        nome = quem,
        email = endereco,
        email_confirmado = true,
        senha_resumo = senha.resumo("a loja abre as nove"),
        versao_da_sessao = 1
    })
end

local function cliente(loja: contas.Usuario, quem: string, fone: string, correio: string?): clientes.Cliente
    local achado? = clientes.Cliente.onde(dono_id == loja.id and telefone == fone).primeiro()
    if achado ~= nil then
        return achado
    end
    return clientes.Cliente.criar({dono_id = loja.id, nome = quem, telefone = fone, email = correio})
end

local function ordem(de: clientes.Cliente, o_que: string, problema: string, s: ordens.Situacao, quanto: decimal, ha_dias: integer)
    if not ordens.Ordem.onde(cliente_id == de.id and aparelho == o_que).existe() then
        ordens.Ordem.criar({
            dono_id = de.dono_id,
            cliente_id = de.id,
            aparelho = o_que,
            defeito = problema,
            situacao = s,
            valor = quanto,
            entrada = tempo.soma_dias(tempo.hoje("America/Sao_Paulo"), -ha_dias)
        })
    end
end

function semear()
    local loja = conta("Bia", "bia@loja.exemplo")
    local ana = cliente(loja, "Ana Souza", "11 98888-1111", "ana@exemplo.com")
    local caio = cliente(loja, "Caio Lima", "11 97777-2222", nil)
    local davi = cliente(loja, "Davi Reis", "11 96666-3333", "davi@exemplo.com")
    ordem(ana, "Celular", "Tela quebrada", ordens.Recebida, 350.00, 1)
    ordem(ana, "Tablet", "Não carrega", ordens.Entregue, 90.00, 40)
    ordem(caio, "Notebook", "Desliga sozinho", ordens.EmConserto, 320.00, 9)
    ordem(davi, "Celular", "Bateria acaba em uma hora", ordens.Pronta, 180.00, 5)

    local outra = conta("Eva", "eva@outra.exemplo")
    local gil = cliente(outra, "Gil Nunes", "21 95555-4444", nil)
    ordem(gil, "Videogame", "Não lê o disco", ordens.Recebida, 200.00, 2)
end
```

## 5. A migração, com dados dentro

```sh
titan migracao criar dono
```
```saida
é obrigatória e aponta para 'usuario': a migração só passa com 'cliente' vazia
criada: migracoes/0005_dono.toml
```

> Leia o aviso. Quem é o dono dos clientes que já existem? O Titan não tem como saber. Num sistema no ar, o caminho é ele quem diz: primeiro o campo opcional, depois você preenche, e só então o torna obrigatório.

> Aqui são dados de teste. Eu apago o banco e começo de novo.

**Tela:** no primeiro terminal, apague o banco e suba; no segundo, as sementes.

```sh
rm assistencia.db*
titan servir
./assistencia semear
```

## 6. Testar a porta

**Tela:** entre como `bia@loja.exemplo`, com a senha `a loja abre as nove`.

<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /ordens 200 "Olá, Bia." "Ana Souza" "4 ordens" !"Videogame" -->
<!-- abre /ordens/1 200 "Tela quebrada" -->
<!-- abre /ordens/5 404 -->
<!-- abre /clientes?busca=gil 200 "Ninguém encontrado" -->

**Tela:** `/ordens/5`, que é da outra loja.

> Não encontrado. Agora saio, e entro como a outra loja, `eva@outra.exemplo`, com a mesma senha.

<!-- sai -->
<!-- envia /entrar -> /entrar {"email": "eva@outra.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- abre /ordens/5 200 "Videogame" -->
<!-- abre /ordens/1 404 -->
<!-- envia /ordens/novo -> /ordens {"cliente_id": "1", "aparelho": "Rádio", "defeito": "Chiado", "valor": "10"} 303 /ordens/novo -->
<!-- abre /ordens/novo 200 "escolha um cliente da lista" -->
<!-- envia /clientes/novo -> /clientes {"nome": "Ana Souza", "telefone": "11 98888-1111", "email": ""} 303 /clientes/5 -->

> Aqui a cinco abre, e a um não. E a Eva pode cadastrar a Ana dela, com o mesmo telefone.

## Erro de propósito

**Tela:** na função `mostra`, chame `acha(id)` sem o usuário.

<!-- guarda -->
```diff src/ordens.titan
 function mostra(u: contas.Usuario, id: integer): OrdensMostra?
-    local ordem? = acha(u, id)
+    local ordem? = acha(id)
```
<!-- falha -->
```sh
titan rotas
```
```saida
'acha' espera 2 argumento(s), mas recebeu 1
```
<!-- desfaz -->

> É por isso que eu ponho a regra numa função só. Esqueceu o usuário, não compila.

## Tarefa

> A loja contratou um técnico, que precisa ver as ordens da dona. Que tabela você criaria? Desenhe no papel: não precisa programar.

## Fechamento

> Fizemos à mão para entender. Na próxima, o gerador faz um cadastro com dono em um comando.
