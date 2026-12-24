# Aula 12 · O projeto do site e as rotas

**Módulo 2: O primeiro site** · 8 min · pasta `~/curso`

**Ao final, o aluno** tem um servidor no ar na própria máquina e sabe criar um endereço.

## Abertura

**Tela:** você, na câmera.

> Acabou o aquecimento. A partir de hoje a gente constrói o sistema da assistência técnica, e ele cresce até a última aula. Não apague essa pasta.

## 1. Criar o projeto

```sh
cd ~/curso
titan novo assistencia
cd assistencia
```

**Tela:** abra a pasta no editor e mostre os arquivos.

> O `titan novo` criou a ficha do projeto, o `titan.toml`, que você já conhece, e a pasta `src`, com dois arquivos de exemplo.

## 2. Colocar no ar

<!-- pula -->
```sh
titan servir
```

**Tela:** o terminal e, ao lado, o navegador em `http://localhost:8000`.

> A primeira vez demora, porque ele compila o servidor web inteiro. Depois é questão de um ou dois segundos. Pronto: tem um site na sua máquina.

> Deixe esse terminal aberto. Quando você salva um arquivo, ele compila de novo sozinho. No navegador, é só atualizar a página. Para os outros comandos, abra um segundo terminal na mesma pasta.

## 3. As rotas

**Tela:** `src/app.titan`.

> Aqui não tem `main`. Tem `rotas`. Uma rota liga um endereço a uma função. Repare que ele já veio com dois grupos: `rotas api`, que devolve dados, e `rotas web`, que devolve páginas. A gente começa pelas páginas.

**Tela:** apague tudo do `src/app.titan` e escreva.

```titan src/app.titan
-- As rotas do sistema: cada endereço e a função que responde.
rotas web
    get "/" -> inicio
    get "/horario" -> horario
end

function inicio(): string
    return "<h1>Assistência da Bia</h1><p>Celular, notebook e tablet.</p>"
end

function horario(): string
    return "<h1>Horário</h1><p>De segunda a sexta, das 9h às 18h.</p>"
end
```

**Tela:** apague também o `src/saudacoes.titan` e tire a linha dele do `titan.toml`.

```sh
rm src/saudacoes.titan
```

```toml titan.toml
[pacote]
nome = "assistencia"
principal = "src/app.titan"

[modulos]
```

<!-- pula -->
```sh
titan servir
```

> O `get` é o pedido que o navegador faz quando você digita um endereço. A barra é a página inicial. E a função devolve o HTML.

**Tela:** no navegador, `/` e depois `/horario`.

```sh
titan servir
```
<!-- abre / 200 "Assistência da Bia" -->
<!-- abre /horario 200 "das 9h às 18h" -->

## 4. O endereço que não existe

**Tela:** no navegador, `/preco`.

<!-- abre /preco 404 -->

> Não existe essa rota, e o Titan responde "não encontrado", com uma página de erro. O código é o 404, que você já viu por aí.

## 5. A lista de rotas

**Tela:** o segundo terminal.

```sh
titan rotas
```
```saida
GET     /...inicio
GET     /horario...horario
```

> Quando o sistema crescer, este comando mostra o mapa inteiro.

## Erro de propósito

**Tela:** no `app.titan`, escreva errado o nome da função e salve.

<!-- guarda -->
```diff src/app.titan
-    get "/horario" -> horario
+    get "/horario" -> horarios
```
<!-- falha -->
```sh
titan rotas
```
```saida
horarios
```
<!-- desfaz -->

> A rota aponta para uma função que não existe, e ele avisa na hora de compilar. O site que estava no ar continua no ar com a versão boa. Corrija e salve.

## Tarefa

> Crie a rota `/contato`, com o telefone e o endereço da loja.

## Fechamento

> Escrever HTML dentro de aspas não vai longe. Na próxima aula, a página ganha um arquivo só dela, com CSS.
