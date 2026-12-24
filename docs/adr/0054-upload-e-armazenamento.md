# ADR 0054 — Upload pelo tipo dos bytes, e o armazenamento em disco ou S3

## Status

Aceito (Fase 7, Fatia 6, T175 e T176). O teste num S3 de verdade está
pendente.

## Contexto

O arquivo é a entrada mais perigosa de um site: o nome aponta para fora da
pasta, o tipo declarado mente, e um HTML enviado como foto roda no domínio de
quem o serve.

## Decisão

- **O campo `web.Arquivo` num record** faz a rota aceitar
  `multipart/form-data`. O resto do record é o formulário de sempre.
- **O tipo é o dos bytes.** O `Content-Type` e o nome que o cliente mandou não
  decidem nada. HTML e SVG são `text/plain`: não têm como sair com um tipo que
  o navegador execute.
- **As regras** `tamanho_maximo` e `tipos` são conferidas na compilação (a
  unidade, o tipo que o servidor reconhece, o limite de envio), no navegador
  antes de enviar e no servidor.
- **O corpo vai para um temporário em pedaços**, e só as rotas com arquivo têm
  o limite maior.
- **`arquivos.guarda(a, pasta)`** devolve uma chave, `pasta/<aleatório>.ext`.
  O nome original o programa guarda no banco, se o quiser. Só uma chave com
  essa forma chega ao destino.
- **`arquivos.serve(chave, nome)`:** só imagem e PDF abrem no navegador, com
  `nosniff` e uma CSP que não carrega nem roda nada. O resto desce como anexo.
- **O arquivo segue a requisição:** o que ela guardou some se ela falhar, e o
  que mandou apagar só some se ela der certo.
- **O destino** (`TITAN_ARQUIVOS`) é uma pasta ou um S3, conferido ao subir. A
  assinatura SigV4 é nossa: são três pedidos, e o SDK da AWS traria uma centena
  de crates.

## Consequências

- O banco e o armazenamento não são uma transação só. Se o processo morrer
  entre os dois, pode sobrar um arquivo que ninguém aponta; nunca um registro
  sem o arquivo dele.
- Um formato que não está entre os treze reconhecidos é `application/octet-stream`
  e só desce como anexo.
- O arquivo passa pelo servidor, na ida e na volta: não há URL assinada direto
  para o S3.
