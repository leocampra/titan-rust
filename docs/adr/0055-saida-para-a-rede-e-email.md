# ADR 0055 — A saída para a rede: um cliente só, e o e-mail

## Status

Aceito (Fase 7, Fatia 6, T176, T177 e T185).

## Contexto

O armazenamento S3, o SMTP e o OIDC fazem o servidor falar com outros. Um
cliente HTTP livre na linguagem abriria o SSRF em todo programa.

## Decisão

- **O crate `titan-rede`** tem o TLS (rustls com o `ring`, as raízes do
  sistema e as do Mozilla) e um cliente HTTP pequeno: não segue
  redirecionamento, tem prazo e teto de resposta.
- **Não é uma capability.** O programa não faz requisição livre; o framework
  só fala com os endereços da configuração do servidor.
- **`email.envia`** aceita um destinatário só, conferido, e recusa quebra de
  linha nos cabeçalhos. `smtp://` exige o STARTTLS: sem ele, não envia nada.
  `log:` escreve o e-mail no log, para o desenvolvimento.
- **O record de uma capability** entrou na linguagem por causa do e-mail:
  `email.Mensagem` pode ser escrito como tipo, montado num literal e lido.

## Consequências

- O `ring` não tem troca de chaves pós-quântica (o `aws-lc-rs` tem, e pede um
  compilador C e o CMake). O que se grava hoje de uma conexão poderia ser
  aberto por um computador quântico no futuro. Trocar o provedor é uma linha,
  quando houver um em Rust puro.
- Chamar a API de um terceiro (um pagamento, por exemplo) ainda não tem como.
  Quando vier, vem com a lista dos destinos permitidos no `titan.toml`.
