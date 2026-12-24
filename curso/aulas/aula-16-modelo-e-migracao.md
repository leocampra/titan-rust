# Aula 16 · O banco de dados: modelo, migração e sementes

**Módulo 3: O banco de dados** · 10 min · pasta `~/curso/assistencia`

**Ao final, o aluno** guarda clientes num banco e os mostra numa página.

**Deixe pronto antes de gravar:** o `titan servir` **parado**.

## Abertura

**Tela:** você, na câmera.

> Até agora, desligou, perdeu. Neste módulo os dados passam a morar num banco. A gente começa com o SQLite, que é um arquivo só e não precisa instalar. No fim do curso, trocamos para o Postgres mudando uma linha.

## 1. O modelo

**Tela:** arquivo novo, `src/clientes.titan`.

```titan src/clientes.titan
-- Os clientes da loja.
import moldura

modelo Cliente
    nome: string      tamanho 2..80
    telefone: string  tamanho 8..20, unico
    email: string?    formato email
end

componente ClientesLista
    prop clientes: {Cliente}
    visao "clientes_lista.html"
end

function lista(): ClientesLista
    return {clientes = Cliente.ordenar(nome).todos()}
end
```

> Troque a palavra `record` por `modelo` e ele vira uma tabela no banco. As regras são as mesmas da aula 11, e tem uma nova: `unico`. Dois clientes com o mesmo telefone, não pode. E o `id`, o número de cada um, o Titan põe sozinho.

> Aí embaixo, a consulta: `Cliente.ordenar(nome).todos()`. Todos os clientes, em ordem de nome. Você não escreve SQL.

```html src/clientes_lista.html
<moldura.Moldura titulo="Clientes">
  <h1>Clientes</h1>
  {#se #clientes == 0}<p>Nenhum cliente ainda.</p>{/se}
  <ul>
    {#para c em clientes}
      <li>{c.nome} · {c.telefone}{#se c.email ~= nil} · {c.email}{/se}</li>
    {/para}
  </ul>
</moldura.Moldura>
```

## 2. As sementes

**Tela:** arquivo novo, `src/sementes.titan`.

> Para testar, a gente precisa de dados. Sementes são os dados de exemplo, num arquivo que qualquer pessoa da equipe roda.

```titan src/sementes.titan
-- Os dados de exemplo: `./assistencia semear`.
import clientes

local function cliente(quem: string, fone: string, correio: string?)
    if not clientes.Cliente.onde(telefone == fone).existe() then
        clientes.Cliente.criar({nome = quem, telefone = fone, email = correio})
    end
end

function semear()
    cliente("Ana Souza", "11 98888-1111", "ana@exemplo.com")
    cliente("Caio Lima", "11 97777-2222", nil)
    cliente("Bia Prado", "11 96666-3333", "bia@exemplo.com")
end
```

> Antes de criar, ele confere se já existe. Assim dá para rodar de novo sem duplicar.

> Um detalhe: dentro do `onde`, `telefone` é a coluna do banco. Por isso o parâmetro tem outro nome, `fone`.

## 3. Ligar

```toml titan.toml
[pacote]
nome = "assistencia"
principal = "src/app.titan"

[modulos]
moldura = "src/moldura.titan"
site = "src/site.titan"
clientes = "src/clientes.titan"

[web]
sementes = "src/sementes.titan"
```

```titan src/app.titan
-- As rotas do sistema: cada endereço e a função que responde.
import clientes
import site

rotas web
    erro -> site.erro
    get "/" -> site.inicio
    get "/servicos/{apelido}" -> site.servico
    get "/sobre" -> site.sobre
    get "/clientes" -> clientes.lista
end
```

**Tela:** arquivo novo na pasta do projeto, `ambiente.sh`.

```sh ambiente.sh
# As configurações desta máquina. Em cada terminal novo:  source ambiente.sh
export TITAN_BANCO_URL=sqlite:assistencia.db
export TITAN_MIGRAR=1
```

> O endereço do banco não fica no código. Fica numa variável do terminal, porque na sua máquina é um e no servidor é outro. A segunda linha manda aplicar as mudanças do banco ao subir.

## 4. A migração

```sh
source ambiente.sh
titan migracao criar
```
```saida
criada: migracoes/0001_inicial.toml
  + tabela cliente (id, nome, telefone, email)
  + índice uq_cliente_telefone em cliente (telefone), único
```

**Tela:** abra `migracoes/0001_inicial.toml` no editor.

> Migração é a receita de como o banco muda. O Titan comparou o modelo com o que já existia, que era nada, e escreveu a receita. Ela vai junto com o código, e o servidor vai rodar a mesma.

```sh
titan servir
```

**Tela:** o segundo terminal, com o servidor no ar no primeiro.

```sh
source ambiente.sh
./assistencia semear
```

> O `source` é uma vez por terminal. Se esquecer, o programa avisa que falta o `TITAN_BANCO_URL`.

**Tela:** `/clientes` no navegador.

<!-- abre /clientes 200 "Ana Souza" "Caio Lima" "bia@exemplo.com" -->

> Pare o servidor, suba de novo e atualize. Os clientes continuam lá.

> Um aviso: por enquanto qualquer pessoa que abra este endereço vê os clientes. É só na sua máquina, e a gente fecha isso no módulo 5. Não ponha no ar antes.

## Erro de propósito

**Tela:** acrescente um campo no modelo e salve, sem criar a migração.

<!-- guarda -->
```diff src/clientes.titan
     email: string?    formato email
+    cidade: string    padrao "São Paulo"
 end
```
```sh
titan migracao estado
```
```saida
os modelos mudaram desde a última migração (1 operação): rode `titan migracao criar`.
  + coluna cliente.cidade: texto
```
<!-- desfaz -->

> Mudei o modelo e não mudei o banco. Ele avisa e diz o que fazer: criar a migração. A gente vai usar isso de verdade na aula 19.

## Tarefa

> Acrescente mais dois clientes nas sementes e rode de novo. Confira que ninguém duplicou.

## Fechamento

> Temos clientes. Na próxima aula, as ordens de serviço, e cada uma pertence a um cliente.
