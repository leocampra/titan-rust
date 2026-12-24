# Aula 31 · A foto do aparelho

**Módulo 7: Além da página** · 9 min · pasta `~/curso/assistencia`

**Ao final, o aluno** recebe uma imagem, guarda fora do banco e a mostra só para o dono.

**Deixe pronto antes de gravar:** `source ambiente.sh` nos dois terminais; o `titan servir` **parado**; uma foto de um aparelho (há uma em `curso/arquivos/celular.png`).

## Abertura

**Tela:** você, na câmera.

> "Essa tela já estava riscada quando eu entreguei." Quem trabalha com conserto já ouviu. Uma foto na entrada resolve a conversa. Hoje a ordem ganha foto.

## 1. O campo e o formulário

**Tela:** `src/ordens.titan`.

```diff src/ordens.titan
 -- As ordens de serviço.
+import arquivos
 import clientes
@@
     garantia: integer   minimo 0, maximo 365, padrao 90
+    foto: string?       tamanho 0..200
 end
+
+record NovaFoto
+    foto: web.Arquivo   tamanho_maximo "5 MB", tipos "image/png", "image/jpeg", "image/webp"
+end
```

**Tela:** toda ordem nova nasce sem foto. São dois lugares que criam ordens: a função `cria` e as sementes.

```diff src/ordens.titan
         valor = d.valor,
-        entrada = tempo.hoje("America/Sao_Paulo")
+        entrada = tempo.hoje("America/Sao_Paulo"),
+        foto = nil
     })
```

```diff src/sementes.titan
-            entrada = tempo.soma_dias(tempo.hoje("America/Sao_Paulo"), -ha_dias)
+            entrada = tempo.soma_dias(tempo.hoje("America/Sao_Paulo"), -ha_dias),
+            foto = nil
```

> No banco não vai a imagem: vai só o nome dela, um texto. A imagem fica numa pasta. E no record do formulário, o tipo é `web.Arquivo`, com duas regras: o tamanho e os tipos que eu aceito.

```diff src/ordens.titan
+function guarda_foto(u: contas.Usuario, id: integer, n: NovaFoto): web.Resposta?
+    local ordem? = acha(u, id)
+    if ordem ~= nil then
+        local antiga? = ordem.foto
+        ordem.foto = arquivos.guarda(n.foto, "ordens")
+        ordem:salvar()
+        if antiga ~= nil then
+            arquivos.apaga(antiga)
+        end
+        sessao.avisa("Foto guardada.")
+        return web.redireciona(rota("ordens.mostra", id))
+    end
+    return nil
+end
+
+function foto(u: contas.Usuario, id: integer): web.Resposta?
+    local ordem? = acha(u, id)
+    if ordem ~= nil then
+        local chave? = ordem.foto
+        if chave ~= nil then
+            return arquivos.serve(chave, "ordem " .. ordem.id)
+        end
+    end
+    return nil
+end
+
 function avanca(u: contas.Usuario, id: integer): web.Resposta?
```

> O `arquivos.guarda` devolve a chave, e é ela que vai para o banco. Se der erro no meio, o arquivo some junto: não fica lixo.

> E a função `foto` passa pela `acha`, com o usuário. A foto não tem um endereço público que alguém possa adivinhar. Ela não está na pasta `publico`.

## 2. A página e as rotas

```diff src/ordens_mostra.html
   </dl>
+  <h2>Foto</h2>
+  {#se ordem.foto ~= nil}<p><img class="foto" src={rota("ordens.foto", ordem.id)} alt={"Foto de " .. ordem.aparelho}></p>{/se}
+  <form acao={rota("ordens.guarda_foto", ordem.id)}>
+    <label for="foto">PNG, JPEG ou WebP, até 5 MB</label>
+    <input id="foto" name="foto" type="file">
+    <button>Guardar a foto</button>
+  </form>
 </moldura.Moldura>
```

```diff src/ordens.css
 dt { font-weight: 600; }
+.foto { max-width: 24rem; width: 100%; height: auto; border-radius: 0.6rem; }
```

```diff src/app.titan
     post "/ordens/{id}/avancar" -> ordens.avanca
+    get "/ordens/{id}/foto" -> ordens.foto
+    post "/ordens/{id}/foto" -> ordens.guarda_foto
```

## 3. Onde ficam os arquivos

```sh
echo "export TITAN_ARQUIVOS=disco:arquivos" >> ambiente.sh
echo "/arquivos/" >> .gitignore
source ambiente.sh
titan migracao criar foto
titan servir
```

> A pasta é uma configuração, como o banco. No servidor pode ser outra pasta, ou um serviço de arquivos no padrão do S3, sem mudar o código.

## 4. Testar

<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- envia /ordens/1 -> /ordens/1/foto {"arquivo:foto": "celular.png"} 303 /ordens/1 -->
<!-- abre /ordens/1 200 "Foto guardada." "/ordens/1/foto" -->
<!-- abre /ordens/1/foto 200 "PNG" -->
<!-- abre /ordens/5/foto 404 -->

**Tela:** abra uma ordem e envie a foto. Depois saia da conta e tente abrir `/ordens/1/foto`.

<!-- sai -->
<!-- abre /ordens/1/foto 303 -->

> Sem entrar, não vê.

## Erro de propósito

**Tela:** no terminal, crie um arquivo de texto com nome de imagem. Envie no formulário.

```sh
echo "eu nao sou uma imagem" > falsa.png
```
<!-- envia /entrar -> /entrar {"email": "bia@loja.exemplo", "senha": "a loja abre as nove"} 303 /ordens -->
<!-- envia /ordens/1 -> /ordens/1/foto {"arquivo:foto": "falsa.png"} 303 /ordens/1 -->
<!-- abre /ordens/1 200 "titan-erro-foto" -->

> O nome diz que é PNG. O Titan olha o começo do arquivo, e não o nome. É assim que se evita alguém enviar uma página ou um programa disfarçado.

```sh
rm falsa.png
```

## Tarefa

> Na lista de ordens, mostre um "com foto" ao lado das que têm.

## Fechamento

> Na próxima, o cliente acompanha o conserto pelo celular dele, sem criar conta.
