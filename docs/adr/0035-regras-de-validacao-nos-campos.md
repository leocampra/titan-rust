# ADR 0035 — Regras de validação no campo, conferidas na compilação, e `validar()` gerado

## Status

Aceito (Fase 7, T118).

## Contexto

Todo formulário e toda API conferem a entrada: um nome que não pode ficar
vazio, um preço que não pode ser negativo, um e-mail com cara de e-mail. O
Pydantic põe essas regras no próprio campo do modelo; o Laravel, numa lista
de regras por campo (`'nome' => 'required|max:120'`); o Django, nos
`validators` do campo. Nos três, a resposta é a **lista de erros por campo**,
que é o que o formulário mostra ao lado de cada entrada. O plano do Titan Web
quer ainda que a mesma regra valide no navegador, compilada para JS (Fatia 5).

## Decisão

- **Sintaxe:** as regras vêm depois do tipo do campo, separadas por vírgula:

  ```titan
  record Produto
      nome: string     tamanho 1..120
      preco: float     minimo 0, maximo 100000
      sku: string      formato "[A-Z]{3}-[0-9]{4}"
      email: string?   formato email
      tipo: string     um_de("fisico", "digital"), padrao "fisico"
      itens: {Item}    tamanho 1..50
  end
  ```

  As regras são `tamanho a..b` (ou `tamanho n`), `minimo v`, `maximo v`,
  `formato email|url|"regex"`, `um_de(...)` e `padrao v`. Os nomes são
  **contextuais**: só são regra depois do tipo, então um campo pode continuar
  se chamando `tamanho`.
- **Conferência na compilação** (`regras.rs`). Cada uma destas é erro de
  compilação, em português:
  - regra no tipo errado (`tamanho` vale para `string`, array e map; `minimo`
    e `maximo` para `integer` e `float`; `formato` para `string`; `um_de`
    para `string` e `integer`);
  - mínimo acima do máximo;
  - expressão regular inválida. Ela é analisada pelo `regex-syntax`, o mesmo
    analisador que o crate `regex` usa em execução;
  - `um_de` com tipos misturados;
  - `padrao` do tipo errado, ou que viola outra regra do próprio campo;
  - regra repetida.

  Num campo `T?`, as regras valem quando há valor.
- **`validar()` gerado:**
  - um record com regra própria, ou que alcança um record validável (por
    campo, `T?`, array ou map, inclusive de outro módulo), ganha o método
    `validar()`, que devolve `{string: string}`;
  - a chave é o **caminho** do campo (`nome`, `itens[2].preco`,
    `pedido.email`, com índice a partir de 1) e o valor é a **primeira**
    mensagem que falhou nesse caminho;
  - a validabilidade é calculada em ponto fixo, porque um record pode
    depender de outro declarado depois dele;
  - escrever um `validar` à mão num record validável é erro. Num record sem
    regra, o nome fica livre.
- **Mensagens:** ficam no `titan_runtime::validacao` e não no código gerado.
  O codegen só decide qual função chamar:
  - "deve ter entre 3 e 60 caracteres", contando caracteres e não bytes;
  - "deve ser no mínimo 0";
  - "deve ser um e-mail válido";
  - "deve ser uma URL válida (http:// ou https://)";
  - "não está no formato esperado";
  - "deve ser um destes: fisico, digital".
- **`formato "regex"`:**
  - a expressão precisa casar com o valor **inteiro** (é ancorada como
    `^(?:...)$`);
  - cada padrão é compilado uma vez por processo;
  - o crate `regex` entra no programa (feature `regex` do runtime) só quando
    algum record usa `formato "..."`.
- **`email` e `url`** conferem a **forma**. Se a caixa de e-mail existe, só
  um e-mail de verdade diz.
- **`padrao`:**
  - um campo omitido no literal de record recebe o valor padrão;
  - com JSON (ADR 0034), vira `#[serde(default = ...)]`;
  - `padrao` sozinho não cria `validar()`.
- **`#` sobre map** passou a valer (número de entradas), para que a pergunta
  "não há erro?" seja `#p.validar() == 0`.

## Por que um mapa de erros, e não `Result` nem exceção

Um `Result` pararia no primeiro erro, e o formulário precisa de **todos**,
cada um no seu campo. Um mapa caminho → mensagem é o formato que Laravel,
Django e Pydantic já entregam ao template, e atravessa para o JSON sem
conversão. Por isso `validar()` não é falível (ADR 0033): achar erro na
entrada do usuário é o caso esperado, e não uma falha.

## Por que validar sob pedido, e não na construção

Um literal de record escrito no próprio programa é confiável, e o checker já
garante os tipos. Validar em toda construção custaria em todo laço e
obrigaria a tratar um erro onde ele não pode acontecer. A entrada que precisa
de validação vem de fora (corpo de requisição, formulário, JSON), e é nessa
fronteira que o framework web vai chamar `validar()` automaticamente: o corpo
inválido volta com 422 e os erros por campo (Fatia 2).

## Consequências

- Uma regra mudada no modelo vale para toda tela e toda rota que usam esse
  record. Com o alvo JS (Fatia 1) e os formulários (Fatia 5), passa a valer
  também no navegador, com as mesmas mensagens.
- As mensagens estão só em português. Traduzi-las é trabalho do
  runtime, sem mudar o código gerado.
- Um programa sem regras gera o Rust de antes, byte a byte.
- O teste multimódulo da T118 revelou mais um bug antigo do checker, que foi
  corrigido: um campo de record com tipo de outro módulo
  (`itens: {modelos.Item}`) dava "módulo 'modelos' não foi importado". O
  motivo era que os imports só eram registrados junto das assinaturas, depois
  dos records. Agora os imports vêm antes de tudo.
