# Oráculo JSON Rust × Node

Confere que a capability `json` do alvo JS (`../../js/json.js`) dá o mesmo
resultado que a do alvo Rust (`titan-json`, sobre `serde_json` +
`serde_path_to_error`): o mesmo texto em `json.codifica` e a mesma mensagem
em `json.decodifica`, com a mesma linha e coluna e o mesmo caminho.

    cargo build -p titanc
    python3 crates/titan-cliente/oraculo/json/oraculo.py            # semente 7
    python3 crates/titan-cliente/oraculo/json/oraculo.py --semente 11

`oj.titan` lê um arquivo JSON, decodifica com o tipo pedido na linha de
comando e imprime o `json.codifica` do valor, ou sai com o erro. O script o
compila com `titanc --alvo ambos --node`, gera cerca de 14 mil entradas e roda
cada uma nos dois alvos. São casos escritos à mão, floats aleatórios, mutações
byte a byte e valores estruturados com tipos trocados. Termina com código 1 se
houver diferença.

A única divergência aceita é a do ADR 0036: um integer além de ±(2^53 − 1),
que o Rust lê e o JavaScript recusa com um erro de `json.decodifica`. Esse
erro só sai se o resto do texto estiver certo, como no Rust.

Rode de novo ao mexer no `json.js` ou ao trocar a versão do `serde_json` ou do
`serde_path_to_error`, fixadas no `crates/titan-json/Cargo.toml`. A versão
1.0.157 do `serde_json` trocou o `ryu` pelo `zmij` e mudou o texto dos floats
(`1e16` passou a sair `1e+16`).
