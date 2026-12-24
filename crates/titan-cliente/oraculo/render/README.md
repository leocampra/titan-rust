# Oráculo de render Rust × Node × DOM

Confere que um componente desenha a mesma página no servidor (binário Rust)
e no navegador (o runtime `../../js/componente.js` sobre o DOM), e que o
morph do DOM chega à página certa depois de cada evento.

O teste `t138_oraculo_de_render` do `titanc` (`crates/titanc/tests/
integration.rs`) roda tudo com `cargo test`. À mão:

    cargo build -p titanc
    cp titan.toml *.titan *.html /tmp/oraculo && cd /tmp/oraculo
    titanc --alvo ambos --node --manifesto . --out .
    ./render > rust.txt
    node <este diretório>/oraculo.mjs build/render/cliente/src rust.txt

- `painel.titan`: os componentes `Painel` e `Etiqueta` (`painel.html`,
  `etiqueta.html`) e `gera(semente)`, que monta props pseudoaleatórias: texto
  com `<&"'>`, URLs perigosos (`javascript:`, `data:`, com espaço e
  tabulação), listas vazias, floats, booleanos, `decimal` e `data` (T147).
  `caso(s)` desenha a página da semente `s` e a mesma página depois dos
  eventos `alterna`, `marca`, `filtra` (o valor do campo, T165) e `so` (a
  caixa marcada, T165).
- `render.titan`: o `main`, que imprime os casos das sementes 1 a 300.
- `oraculo.mjs`: para cada semente, confere que o render em JS dá o mesmo
  texto, que `montar` por cima do HTML do servidor não troca nenhum nó,
  que `montar` por cima da página de outra semente chega à página certa, e
  que os cliques, o texto digitado e a caixa marcada chegam às páginas que o
  Rust desenhou depois dos mesmos eventos. As caixas (`checked`) e os campos (`value`) têm de mostrar o
  que o atributo diz.
- `dom.js`: o DOM mínimo, também usado em `../../test/componente.test.js`.
  O parser cobre o HTML que os templates geram. As correções do parser do
  navegador (o `<tbody>` implícito, por exemplo) ficam para o Playwright
  (T144).

Ao mexer em `componente.js`, no gerador de templates (`crates/titanc/src/
visao.rs`) ou em `titan_html`/`titan_url`, rode de novo. Plantar um defeito
no morph tem de fazer o oráculo falhar: na T138 foram plantados três (um
atributo que não sai, a propriedade `checked` sem acompanhar o atributo e
o nó trocado em vez de reaproveitado), e os três foram pegos.
