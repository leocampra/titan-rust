//! Backend Rust: traduz a AST tipada (`checker::TypedProgram`) em código Rust
//! legível.
//!
//! Espelha a estrutura do `titan/titan-compiler/coder.lua` (uma função por
//! variante de `Stat`/`Exp`, `codestat`/`codeexp`), mas emitindo Rust em vez
//! de C acoplado à API interna do Lua (PRD.md, resumo executivo).
//!
//! Mapeamento de tipos (PRD.md, T6/T30; `string` unificado na T24) — mantido
//! isolado em [`rust_type_name`] e [`rust_param_type_name`] para que o modelo
//! de memória continue trocável num lugar só:
//!
//! | Titan | Rust |
//! |---|---|
//! | `integer` | `i64` |
//! | `float` | `f64` |
//! | `boolean` | `bool` |
//! | `string` (qualquer posição) | `String` |
//! | `nil` (retorno) | `()` |
//! | N>1 retornos (T66) | `(T1, T2, ...)` ([`rust_rettype_name`]) |
//! | `{T}` | `Vec<T>` (`&mut Vec<T>` em posição de parâmetro) |
//! | `{K: V}` | `HashMap<K, V>` (`&mut HashMap<K, V>` em posição de parâmetro) |
//! | `record Nome` | `struct Nome` (`&mut Nome` em posição de parâmetro) |
//!
//! A **fronteira de FFI** (T73, ADR 0025) tem uma tabela própria
//! ([`c_abi_type_name`]), que difere desta em exatamente um ponto: `string`
//! vira `*const c_char`, o `char*` do C, e não `String` — a conversão nos
//! dois sentidos fica no runtime (`ffi_cstring`/`ffi_string`).
//!
//! Seis operadores **não** mapeiam para o símbolo de grafia igual no Rust
//! (PRD.md, T61) — o cruzamento entre `~` e `^` é a armadilha principal:
//!
//! | Titan | Significado | Rust |
//! |---|---|---|
//! | `^` | potência | `.powf` ([`emit_pow`]) |
//! | `~` binário | XOR | `^` |
//! | `~` unário | bitwise NOT | `!` (o mesmo de `not`, sobre `i64`) |
//! | `//` | divisão com piso | `titan_runtime::idiv` ([`emit_idiv`]) |
//! | `<<` `>>` | deslocamento de qualquer tamanho | `titan_runtime::shl`/`shr` ([`emit_shift`]) |
//!
//! `//` e os deslocamentos merecem destaque, e pelo mesmo motivo: existe um
//! operador Rust de grafia igual, mas com semântica diferente — usar o
//! símbolo direto compilaria e daria a resposta errada. O `/` trunca em direção a zero
//! onde o Titan/Lua arredonda para baixo (`-7 // 2` é `-4`, não `-3`); o
//! `<<` exige deslocamento em `0..64` e transborda fora disso, onde o
//! Titan/Lua aceita qualquer inteiro (negativo inverte a direção, 64 ou mais
//! zera).
//!
//! Nada aqui assume que valores são `Copy` (decisão 1 da Fase 2, PRD.md): a
//! semântica de valor de arrays/maps/records vem de clonar explicitamente na
//! atribuição ([`precisa_clone`]), nunca de derivar `Copy`.

use crate::checker::{
    BinOp, Callee, CastKind, TypedExp, TypedExpKind, TypedForInKind, TypedLValue, TypedMultiValues,
    TypedMatchArm, TypedPattern, TypedProgram, TypedStat, TypedThen, TypedTopLevel, UnOp,
};
use crate::ast::{Formato, Literal, Regra};
use crate::efeitos::{Efeitos, Inferido};
use crate::types::Type;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

mod banco;
mod openapi;
mod servidor;
pub use servidor::{rotas_de, tabela_de_rotas, tarefas_de};

const INDENT: &str = "    ";

/// O que toda função de emissão precisa saber sobre o **contexto** em que
/// escreve, além da própria expressão: os parâmetros compostos da função
/// atual e o mapa de campos encaixotados dos enums do programa.
///
/// Era só o conjunto de parâmetros compostos até a T77; virou struct quando
/// a emissão de tipos soma passou a precisar, no mesmo ponto, de saber quais
/// campos de variante saem `Box<T>` — a alternativa seria um segundo
/// parâmetro em trinta assinaturas.
struct EmitCtx {
    /// De que módulo vem cada tipo nominal, e em qual `mod` esta emissão
    /// está escrevendo (T82) — ver [`Qualificacao`]. Vazia no programa de
    /// arquivo único, que é o que preserva o byte-a-byte da T80.
    qual: Qualificacao,
    /// Nomes de parâmetro composto (`array`/`map`/`record`) da função
    /// **atual** — dentro do corpo, esses nomes já são uma referência Rust
    /// (`&mut T`, [`rust_param_type_name`]), então emprestá-los de novo
    /// (`&x`/`&mut x`) duplicaria a referência (`&mut &mut Vec<_>`) e o
    /// rustc recusaria o reborrow sem `mut` na ligação. Toda função de
    /// emissão que decide entre "nome cru" e "nome emprestado" (T30) consulta
    /// este conjunto para saber distinguir os dois casos; variável local
    /// composta não entra aqui — ela é dona do valor e precisa do empréstimo
    /// normal.
    params: HashSet<String>,
    /// Campos de variante que saem `Box<T>` (T77) — ver [`campos_boxeados`].
    /// Vale para o programa inteiro, não só para a função atual: a decisão é
    /// da **declaração** do enum, e construção e padrão precisam concordar
    /// com ela em qualquer função.
    boxed: BoxedFields,
    /// Efeitos de toda função e método do programa (T116), para decidir o
    /// que cada chamada leva: `.await`, `Box::pin`, `?`.
    efeitos: Rc<TabelaDeEfeitos>,
    /// Efeitos e ciclo da função **atual**: `return` vira `return Ok(..)`
    /// numa função falível, e uma chamada assíncrona ao mesmo ciclo leva
    /// `Box::pin`.
    funcao: Inferido,
    /// O programa chama `json.*` (T117): records e enums ganham
    /// `Serialize`/`Deserialize`. Vale para todos os módulos, porque um
    /// record de um módulo pode ser codificado em outro.
    json: bool,
    /// O programa tem `modelo` (T150): o `titan-db` entra, os modelos ganham
    /// o `titan_db::Modelo` e os enums sem dados, a conversão de e para o
    /// banco. Vale para todos os módulos, como o `json`.
    banco: bool,
    /// Records com `validar()` (T118), de todos os módulos — um record pode
    /// validar um campo cujo tipo é record de outro módulo.
    validaveis: Rc<HashSet<String>>,
    /// O statement sendo emitido chama quem usa o estado (T126): as leituras
    /// de variável de módulo saem como cópia (`estado_titan.xs.clone()`),
    /// para nenhum empréstimo do estado sobreviver até a chamada. Fora
    /// desses statements a leitura empresta, sem custo.
    copia_estado: std::cell::Cell<bool>,
}

/// Os records com `validar()` de todos os programas (T118).
fn validaveis_de(programas: &[&TypedProgram]) -> HashSet<String> {
    programas
        .iter()
        .flat_map(|p| p.iter())
        .filter_map(|top| match top {
            TypedTopLevel::Record {
                name,
                validavel: true,
                ..
            } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// `true` se algum record do programa usa `formato "regex"` (T118): o
/// runtime entra com a feature `regex`.
pub fn usa_regex(program: &TypedProgram) -> bool {
    program.iter().any(|top| match top {
        TypedTopLevel::Record { regras, .. } => regras.iter().flatten().any(|r| {
            matches!(
                r,
                Regra::Formato {
                    formato: Formato::Regex(_),
                    ..
                }
            )
        }),
        _ => false,
    })
}

/// `true` se algum módulo do programa chama `json.codifica` ou
/// `json.decodifica` (T117) — só então os tipos ganham as derives do serde,
/// e o Rust dos programas sem JSON fica byte a byte o de antes.
pub(crate) fn usa_json(programas: &[&TypedProgram]) -> bool {
    programas.iter().any(|programa| {
        programa.iter().any(|top| {
            let corpo = match top {
                TypedTopLevel::Func { body, .. } | TypedTopLevel::Method { body, .. } => body,
                // As rotas (T130) leem e escrevem JSON: os records e enums
                // precisam do serde.
                TypedTopLevel::Rotas { .. } => return true,
                _ => return false,
            };
            let mut chamadas = Vec::new();
            crate::efeitos::chamadas_do_stat(corpo, &mut chamadas);
            chamadas
                .iter()
                .any(|c| matches!(c, Callee::Module { module, .. } if module == "json" || module == crate::capabilities::TESTE))
        })
    })
}

/// `true` se algum módulo do programa chama `web.url` (T181): o servidor
/// confere ao subir que sabe o endereço público.
pub(crate) fn usa_url(programas: &[&TypedProgram]) -> bool {
    programas.iter().any(|programa| {
        programa.iter().any(|top| {
            let (TypedTopLevel::Func { body, .. } | TypedTopLevel::Method { body, .. }) = top else {
                return false;
            };
            let mut chamadas = Vec::new();
            crate::efeitos::chamadas_do_stat(body, &mut chamadas);
            chamadas.iter().any(|c| matches!(c, Callee::Module { module, name } if module == "web" && name == "url"))
        })
    })
}

/// `true` se algum módulo do programa declara um `modelo` (T150) ou
/// `tarefas` (T178), que têm a fila no banco: o
/// `titan-db` entra no projeto gerado.
pub fn usa_banco(programas: &[&TypedProgram]) -> bool {
    programas
        .iter()
        .any(|p| p.iter().any(|top| matches!(top, TypedTopLevel::Modelo { .. } | TypedTopLevel::Tarefas { .. })))
}

/// As derives e o atributo de crate do serde para um record ou enum de um
/// programa que usa JSON (T117).
const DERIVE_JSON: &str = "#[derive(Clone, Debug, PartialEq, titan_json::serde::Serialize, titan_json::serde::Deserialize)]\n#[serde(crate = \"titan_json::serde\")]\n";

/// Os efeitos inferidos (T116) de cada função e método, pelo módulo em que
/// estão — `None` é o programa de arquivo único.
#[derive(Debug, Default)]
struct TabelaDeEfeitos {
    funcs: HashMap<(Option<String>, String), Inferido>,
    /// `(record, nome)` → (módulo que declara o record, efeitos).
    metodos: HashMap<(String, String), (Option<String>, Inferido)>,
}

impl TabelaDeEfeitos {
    fn de(modulos: &[(Option<&str>, &TypedProgram)]) -> Self {
        let mut tabela = TabelaDeEfeitos::default();
        for (modulo, programa) in modulos {
            let modulo = modulo.map(str::to_string);
            for top in programa.iter() {
                match top {
                    TypedTopLevel::Func { name, inferido, .. } => {
                        tabela
                            .funcs
                            .insert((modulo.clone(), name.clone()), *inferido);
                    }
                    TypedTopLevel::Method {
                        record,
                        name,
                        inferido,
                        ..
                    } => {
                        tabela.metodos.insert(
                            (record.clone(), name.clone()),
                            (modulo.clone(), *inferido),
                        );
                    }
                    _ => {}
                }
            }
        }
        tabela
    }
}

impl EmitCtx {
    /// Os efeitos de quem `callee` chama e se a chamada fecha um ciclo de
    /// chamadas da função atual (e precisa de `Box::pin` quando assíncrona).
    fn efeitos_da_chamada(&self, callee: &Callee) -> (Efeitos, bool) {
        let no_ciclo = |modulo: &Option<String>, inferido: &Inferido| {
            inferido.ciclo.is_some()
                && inferido.ciclo == self.funcao.ciclo
                && *modulo == self.qual.atual
        };
        match callee {
            Callee::Direct(name) => {
                if crate::builtins::lookup(name).is_some() {
                    return (Efeitos::NENHUM, false);
                }
                let chave = (self.qual.atual.clone(), name.clone());
                match self.efeitos.funcs.get(&chave) {
                    Some(inferido) => (inferido.efeitos, no_ciclo(&chave.0, inferido)),
                    None => (Efeitos::NENHUM, false),
                }
            }
            Callee::Foreign(_) => (Efeitos::NENHUM, false),
            Callee::Module { module, name } => match crate::capabilities::lookup_module(module) {
                Some(capability) => (
                    capability
                        .find_function(name)
                        .map_or(Efeitos::NENHUM, |f| f.efeitos),
                    false,
                ),
                None => (
                    self.efeitos
                        .funcs
                        .get(&(Some(module.clone()), name.clone()))
                        .map_or(Efeitos::NENHUM, |i| i.efeitos),
                    false,
                ),
            },
            Callee::Method { recv, module, name } => {
                let efeitos = match (&recv.ty, crate::capabilities::lookup_module(module)) {
                    (Type::Opaque { name: tipo, .. }, Some(capability)) => capability
                        .find_method(tipo, name)
                        .map_or(Efeitos::NENHUM, |m| m.efeitos),
                    _ => Efeitos::NENHUM,
                };
                (efeitos, false)
            }
            Callee::RecordMethod { record, name, .. } | Callee::Static { record, name } => {
                match self.efeitos.metodos.get(&(record.clone(), name.clone())) {
                    Some((modulo, inferido)) => (inferido.efeitos, no_ciclo(modulo, inferido)),
                    None => (Efeitos::NENHUM, false),
                }
            }
        }
    }

    /// Atalho de leitura para os nomes de parâmetro composto, que é como os
    /// três pontos de decisão de empréstimo (T30) sempre consultaram o
    /// contexto.
    fn e_parametro_composto(&self, name: &str) -> bool {
        self.params.contains(name)
    }

    /// `true` se o campo de índice `field` da variante `variant` sai
    /// `Box<T>` na declaração do enum.
    fn e_boxeado(&self, variant: &str, field: usize) -> bool {
        self.boxed.contains(&(variant.to_string(), field))
    }
}

type Ctx<'a> = &'a EmitCtx;

/// Quais campos de variante saem `Box<T>` no `enum` do Rust, identificados
/// por `(nome da variante, índice do campo)`.
///
/// A variante basta como chave sem o nome do enum: o checker (T76) exige que
/// nomes de variante sejam **únicos no programa inteiro**, justamente porque
/// a construção `ExpInteger(42)` não diz de que enum ela vem.
type BoxedFields = HashSet<(String, usize)>;

/// De onde vem cada tipo nominal do programa e em qual `mod` a emissão está
/// escrevendo agora (T82).
///
/// Num programa multi-módulo, cada módulo Titan vira um `mod` do Rust, e o
/// `record Token` declarado em `lexer` é `crate::lexer::Token` visto de
/// qualquer outro lugar. Mas [`Type::Record`] e [`Type::Sum`] são nominais
/// **pelo nome nu** — o checker (T81) já registrou esse limite —, então o
/// módulo de origem não vem no tipo: vem daqui, de uma tabela montada uma
/// vez sobre o grafo inteiro, no mesmo espírito de [`campos_boxeados`].
///
/// **Vazia é o arquivo único.** Sem módulos, `atual` é `None` e `origens`
/// não tem nada; [`Qualificacao::caminho`] devolve o nome nu e todo o
/// backend emite exatamente o que emitia antes da T82 — que é o critério de
/// aceite mais estreito da tarefa.
///
/// **Por que `crate::` e não o nome do `mod` sozinho:** de dentro de
/// `mod parser`, escrever `lexer::Token` só resolveria se `lexer` fosse
/// visível ali (não é: os dois são irmãos sob a raiz). `crate::lexer::Token`
/// é absoluto e vale em qualquer profundidade, inclusive na raiz onde o shim
/// de entrada vive.
#[derive(Debug, Clone, Default)]
struct Qualificacao {
    /// Nome do tipo nominal → nome do módulo que o declara.
    origens: HashMap<String, String>,
    /// O módulo cujo `mod` está sendo emitido, se houver algum.
    atual: Option<String>,
}

impl Qualificacao {
    /// O caminho Rust pelo qual o tipo nominal `nome` é referenciado **do
    /// ponto em que a emissão está**.
    ///
    /// Nome declarado no próprio módulo sai **nu**: dentro de `mod lexer`, a
    /// `struct Token` é `Token`, e qualificá-la seria ruído — além de mudar
    /// o Rust do arquivo único, que não tem `mod` nenhum.
    fn caminho(&self, nome: &str) -> String {
        // T177: o record de uma capability mora no crate dela.
        if let Some(record) = crate::capabilities::record_pelo_nome(nome) {
            return record.rust_path.to_string();
        }
        match self.origens.get(nome) {
            Some(modulo) if Some(modulo) != self.atual.as_ref() => {
                format!("crate::{modulo}::{nome}")
            }
            _ => nome.to_string(),
        }
    }

    /// A mesma tabela, com o cursor movido para outro `mod`.
    fn em(&self, modulo: &str) -> Qualificacao {
        Qualificacao {
            origens: self.origens.clone(),
            atual: Some(modulo.to_string()),
        }
    }
}

/// Uma construção que o checker já tipa, mas que este backend ainda não sabe
/// emitir. Nunca indica erro do programa Titan em si (o checker já validou
/// isso); é limitação estrutural do codegen para tipos fora do escopo da
/// Fase 2 (`value`, `Option`, tipo de função como valor) — nenhum deles chega
/// aqui de fato, porque o checker já os rejeita em `resolve_type` antes.
#[derive(Debug)]
pub struct CodegenError(pub String);

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CodegenError {}

/// Decide quais campos de variante saem `Box<T>` no `enum` do Rust — **a
/// armadilha central da fase** (PRD.md, T77).
///
/// Um `enum Exp` com um campo do próprio `Exp` seria, em Rust, um tipo de
/// tamanho infinito, e o rustc o recusaria em inglês ("recursive type has
/// infinite size") sobre código que o usuário não escreveu. O `Box` quebra o
/// ciclo, e quem o insere é este backend — de propósito, e não por acidente:
/// ao contrário de `checker.rs` (que detecta ciclo de record **para
/// rejeitar**), aqui o ciclo é detectado **para ser suportado** (decisão
/// técnica 6 do PRD.md).
///
/// A regra é "alcança o próprio enum sem passar por indireção": o campo é
/// encaixotado se, andando pelos tipos que ficam **embutidos** no valor
/// (outro `enum` pelo nome, os campos de um `record`), chega-se ao enum sendo
/// declarado.
///
/// Os três tipos que **param** a busca são justamente os que já carregam a
/// indireção de graça: `{Exp}` é `Vec<Exp>`, `{string: Exp}` é
/// `HashMap<String, Exp>` e `Exp?` é `Option<Exp>` — o primeiro põe os
/// elementos no heap, o segundo também, e o terceiro tem o tamanho do maior
/// braço, que já é finito porque o `Exp` de dentro é o mesmo que estamos
/// dimensionando. Encaixotar um deles compilaria e só acrescentaria uma
/// alocação por valor.
///
/// A travessia atravessa `Sum` **pelo nome**, consultando a tabela do
/// programa, e não pelas variantes embutidas no próprio tipo: um `Sum`
/// aninhado chega do checker como placeholder de variantes vazias
/// (`collect_enum_names`), então recursão mútua (`enum A AB(B) end` +
/// `enum B BA(A) end`) só é visível pela tabela. Um `record`, ao contrário,
/// chega com os campos resolvidos, e por isso o ciclo indireto
/// `enum Exp ExpNo(Caixa) end` + `record Caixa e: Exp end` — que a checagem
/// de ciclo de record não vê, porque `Exp` não é um record — é encontrado
/// aqui.
///
/// **Recebe o programa inteiro, e não um módulo** (T82): a decisão é da
/// *declaração* do enum, e o `match` que a lê pode estar em outro módulo. A
/// travessia também precisa da união — `enum Exp` em `ast` com um campo de
/// um `record` declarado em `tipos` só se dimensiona olhando os dois. No
/// arquivo único a fatia tem um elemento e nada muda.
fn campos_boxeados(programas: &[&TypedProgram]) -> BoxedFields {
    let enums: HashMap<&str, &[(String, Vec<Type>)]> = programas
        .iter()
        .flat_map(|programa| programa.iter())
        .filter_map(|top| match top {
            TypedTopLevel::Enum { name, variants, .. } => {
                Some((name.as_str(), variants.as_slice()))
            }
            _ => None,
        })
        .collect();

    /// `true` se um valor de `ty` contém um `alvo` **embutido** — o que, em
    /// Rust, faria o tamanho de um depender do tamanho do outro.
    ///
    /// `visitados` guarda os enums já abertos, e é o que faz a travessia
    /// terminar em **todo** ciclo: o de dois enums mútuos, e também o que
    /// passa por record (`record A e: E end` + `record B a: A end` +
    /// `enum E EB(B) EA(A) end`), porque todo ciclo que chega aqui tem de
    /// atravessar ao menos um `enum` — ciclo só de records o checker já
    /// rejeitou ("o record ... é recursivo"), e é por isso que o braço de
    /// `Record` não precisa de guarda própria.
    fn alcanca(
        ty: &Type,
        alvo: &str,
        enums: &HashMap<&str, &[(String, Vec<Type>)]>,
        visitados: &mut HashSet<String>,
    ) -> bool {
        match ty {
            Type::Sum { name, .. } => {
                if name == alvo {
                    return true;
                }
                if !visitados.insert(name.clone()) {
                    return false;
                }
                let Some(variants) = enums.get(name.as_str()) else {
                    return false;
                };
                variants
                    .iter()
                    .flat_map(|(_, fields)| fields)
                    .any(|f| alcanca(f, alvo, enums, visitados))
            }
            Type::Record { fields, .. } => fields
                .iter()
                .any(|(_, f)| alcanca(f, alvo, enums, visitados)),
            // Indireção de verdade: `Vec`/`HashMap` guardam os elementos
            // atrás de um ponteiro, então o tamanho do container não depende
            // do tamanho do que ele guarda.
            Type::Array { .. } | Type::Map { .. } => false,
            // `T?` **não** é indireção: `Option<T>` do Rust embute o `T`, e
            // `Proximo(Cadeia?)` sem `Box` daria "recursive type has
            // infinite size" (E0072) sobre código que o usuário não
            // escreveu. O campo tem de ser encaixotado como qualquer outro
            // que alcance o enum — `Box<Option<T>>`, e não `Option<Box<T>>`,
            // porque quem decide o encaixotamento é o campo inteiro.
            Type::Option { base } => alcanca(base, alvo, enums, visitados),
            _ => false,
        }
    }

    let mut boxed = BoxedFields::new();
    for (enum_name, variants) in &enums {
        for (variant, fields) in variants.iter() {
            for (i, field) in fields.iter().enumerate() {
                let mut visitados = HashSet::new();
                if alcanca(field, enum_name, &enums, &mut visitados) {
                    boxed.insert((variant.clone(), i));
                }
            }
        }
    }
    boxed
}

/// Um módulo Titan pronto para a emissão multi-módulo (T82): o nome com que
/// os outros o importam e a AST já tipada.
///
/// O driver monta esta lista na **ordem topológica** do grafo (T80), mas a
/// emissão não depende dela: no Rust, um `mod` pode referenciar outro
/// declarado adiante. A ordem sobrevive porque é a do fonte, e um
/// `main.rs` que segue a ordem em que o programa foi escrito é mais fácil
/// de ler que um reordenado por conveniência do backend.
pub struct Modulo<'a> {
    /// Nome do `mod` Rust gerado — o nome do módulo no manifesto, nunca o
    /// alias local de um `import ... as` (T72).
    pub nome: &'a str,
    /// A AST tipada do módulo.
    pub programa: &'a TypedProgram,
}

/// Gera o `main.rs` completo (structs de record + funções do programa + shim
/// de entrada) a partir da AST tipada.
///
/// Records e enums saem primeiro, num laço à parte — nenhuma função os
/// referencia antes de todos estarem declarados, mas manter a ordem "tipos
/// antes de funções" é convenção usual do Rust gerado. Entre os dois a ordem
/// não importa: no Rust, um item pode referenciar outro declarado adiante.
///
/// Esta é a porta do **arquivo único**, e continua sendo byte-a-byte o que
/// sempre foi: sem `mod`, sem qualificação de tipo, e o shim chamando
/// `titan_main` na raiz. A emissão multi-módulo é [`generate_modulos`].
pub fn generate(program: &TypedProgram) -> Result<String, CodegenError> {
    generate_nomeado(program, "app", OpcoesDoServidor::default())
}

/// [`generate`] com o nome do programa, que entra no título do documento
/// OpenAPI de um programa com `rotas api` (T131).
pub fn generate_nomeado(
    program: &TypedProgram,
    nome: &str,
    opcoes: OpcoesDoServidor<'_>,
) -> Result<String, CodegenError> {
    let mut out = String::new();
    let boxed = campos_boxeados(&[program]);
    let efeitos = Rc::new(TabelaDeEfeitos::de(&[(None, program)]));
    let json = usa_json(&[program]);
    let banco = usa_banco(&[program]);
    let validaveis = Rc::new(validaveis_de(&[program]));
    emit_itens(
        &mut out,
        program,
        &Qualificacao::default(),
        &boxed,
        &efeitos,
        (json, banco),
        &validaveis,
    );
    if tem_estado(program) {
        out.push_str("/// O estado do programa (T126): o do único módulo.\npub type Estado = EstadoDoModulo;\n\n");
    }
    match rotas_de(program) {
        Some(rotas) => out.push_str(
            &servidor::Servidor {
                rotas,
                principal: None,
                titulo: nome,
                qual: &Qualificacao::default(),
                efeitos: &efeitos,
                estado: tem_estado(program),
                records: &servidor::records_de(&[program]),
                enums: &servidor::enums_de(&[program]),
                opcoes,
                pagina_de_erro: servidor::pagina_de_erro_de(program),
                prefixos_api: servidor::prefixos_api_de(program),
                usuario: servidor::usuario_de(program),
                tarefas: servidor::tarefas_de(program),
                usa_url: usa_url(&[program]),
            }
            .emitir(),
        ),
        None => out.push_str(&entry_shim(None, efeitos_do_main(program))),
    }
    emit_idioma(&mut out, rotas_de(program).is_some(), opcoes.idiomas);
    Ok(out)
}

/// O que o `[web]` do `titan.toml` diz ao servidor gerado.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpcoesDoServidor<'a> {
    /// O módulo de `sementes` (T154), com a `semear()`.
    pub sementes: Option<&'a str>,
    /// `limite_de_envio` (T175), em bytes; `None`, o padrão do `titan-web`.
    pub limite_de_envio: Option<u64>,
    /// O programa importa `arquivos` (T176): o servidor confere o destino ao
    /// subir.
    pub arquivos: bool,
    /// Importa `email` (T177): confere a configuração dele ao subir.
    pub email: bool,
    /// Os idiomas de `traducoes/` (T184), o pt-BR primeiro. Vazio num
    /// programa sem elas.
    pub idiomas: &'a [String],
    /// Os provedores de `[web.oidc]` (T185), se o programa importa `oidc`.
    pub oidc: &'a [crate::manifesto::ProvedorOidc],
    /// Os testes (T188), no executável do `titan testar`: o `main` dele os
    /// roda, em vez de subir o programa. Vazio no programa comum.
    pub testes: &'a [TesteDoPrograma],
}

/// Uma `function teste_x()` de um módulo de `testes/` (T188).
#[derive(Debug, Clone, PartialEq)]
pub struct TesteDoPrograma {
    /// O módulo no grafo (`testes_gastos`).
    pub modulo: String,
    pub nome: String,
    pub linha: usize,
}

/// O que o executável de testes sabe do programa (T189): os campos do
/// `titan_teste::Programa`, já em Rust. O padrão é o de um programa sem
/// servidor e sem banco.
#[derive(Default)]
struct ProgramaEmTeste {
    /// O que vem antes de tudo no `main`.
    inicio: String,
    ambiente: Vec<(String, &'static str)>,
    /// O corpo do que o servidor faz ao subir, sem o `Ok(())`.
    prepara: String,
    /// O `migracao` do programa (`comando_de_migracao` ou o com fila).
    migra: Option<&'static str>,
    /// O módulo do servidor gerado, se há um.
    servidor: Option<&'static str>,
    tarefas: bool,
}

/// O que um programa com banco faz ao subir (T152, T153).
const ABRE_O_BANCO: &str = "            titan_db::abre().await.map_err(|e| e.to_string())?;\n            \
     titan_db::confere_migracoes(crate::TITAN_MIGRACOES).await?;\n";

/// A tabela dos testes e o `main` do executável de testes (T188).
fn main_de_testes(testes: &[TesteDoPrograma], efeitos: &TabelaDeEfeitos, p: &ProgramaEmTeste) -> String {
    let mut out = String::from(
        "/// Os testes de `testes/` (T188): cada um roda num processo só dele.\n\
         const TITAN_TESTES: &[titan_teste::Teste] = &[\n",
    );
    let i2 = INDENT.repeat(2);
    for t in testes {
        let e = efeitos
            .funcs
            .get(&(Some(t.modulo.clone()), t.nome.clone()))
            .map(|i| i.efeitos)
            .unwrap_or_default();
        let estado = if e.estado { format!("{i2}let mut estado = crate::Estado::novo();\n") } else { String::new() };
        out.push_str(&format!(
            "{INDENT}titan_teste::Teste {{ arquivo: {:?}, nome: {:?}, linha: {}, roda: || Box::pin(async {{\n\
             {estado}\
             {i2}crate::{}::{}({}){}{};\n\
             {i2}Ok(())\n\
             {INDENT}}}) }},\n",
            crate::grafo::arquivo_de_teste(&t.modulo),
            t.nome,
            t.linha,
            ident(&t.modulo),
            mangle_fn_name(&t.nome),
            if e.estado { "&mut estado" } else { "" },
            if e.assincrono { ".await" } else { "" },
            if e.falivel { "?" } else { "" },
        ));
    }
    let i3 = INDENT.repeat(3);
    let migra = p.migra.map_or("None".to_string(), |comando| {
        format!("Some(|| titan_db::{comando}(crate::TITAN_MIGRACOES, &[\"aplicar\".to_string()]))")
    });
    let (atende, entra) = match p.servidor {
        None => ("None".to_string(), "None"),
        // Um `app` só: o estado dos módulos passa de um pedido ao outro.
        Some(modulo) => (
            format!(
                "Some(|p| Box::pin(async move {{\n\
                 {i3}static APP: std::sync::OnceLock<titan_web::axum::Router> = std::sync::OnceLock::new();\n\
                 {i3}let app = APP.get_or_init({modulo}::app).clone();\n\
                 {i3}titan_web::atende_aqui(app, &p.metodo, &p.caminho, &p.cabecalhos, p.corpo).await\n\
                 {i2}}}))"
            ),
            "Some(titan_web::cookie_de_quem_entrou)",
        ),
    };
    let tarefas = match p.servidor {
        Some(modulo) if p.tarefas => format!("Some(|| Box::pin(titan_tarefas::roda_a_fila({modulo}::TAREFAS)))"),
        _ => "None".to_string(),
    };
    let ambiente: Vec<String> = p.ambiente.iter().map(|(n, v)| format!("({n:?}, {v:?})")).collect();
    out.push_str(&format!(
        "];\n\n\
         fn main() {{\n\
         {}\
         {INDENT}titan_teste::principal(titan_teste::Programa {{\n\
         {i2}testes: TITAN_TESTES,\n\
         {i2}ambiente: &[{}],\n\
         {i2}prepara: || Box::pin(async {{\n{}{i3}Ok(())\n{i2}}}),\n\
         {i2}migra: {migra},\n\
         {i2}atende: {atende},\n\
         {i2}entra: {entra},\n\
         {i2}tarefas: {tarefas},\n\
         {INDENT}}})\n\
         }}\n",
        p.inicio,
        ambiente.join(", "),
        p.prepara,
    ));
    out
}

/// Gera o `main.rs` de um programa **multi-módulo** (T82): um `mod` Rust por
/// módulo Titan, num arquivo só — a decisão 5 da fase ("um crate Cargo por
/// programa, um `mod` Rust por módulo Titan").
///
/// `principal` é o índice, em `modulos`, do módulo que tem a `main`; é o
/// `titan_main` dele que o shim de entrada chama.
///
/// **Visibilidade:** `pub` já era emitido por [`emit_toplevel`] em toda
/// função não-`local` desde antes da T82 — o que a T81 decidiu sobre
/// exportação e o que o Rust gerado faz coincidem sem trabalho extra. O que
/// muda aqui é que o `pub` passa a **significar** algo: dentro de um `mod`,
/// `local function` deixa de ser visível de fora de verdade, e não só por
/// convenção.
///
/// **Sobre os nomes dos `mod`:** o manifesto (T79) já recusa nome de módulo
/// que colida com capability, e o lexer só aceita identificadores Titan —
/// que são identificadores Rust válidos, exceto pelas palavras reservadas,
/// e nenhuma delas ([`PALAVRAS_RESERVADAS_DO_RUST`]) sobrevive a um
/// `titan.toml` sem antes o usuário ver o erro de módulo desconhecido. Ainda
/// assim o nome passa por [`ident`], pela mesma disciplina de todo
/// identificador que este backend escreve.
pub fn generate_modulos(
    modulos: &[Modulo<'_>],
    principal: usize,
    opcoes: OpcoesDoServidor<'_>,
) -> Result<String, CodegenError> {
    let qual = qualificacao_de(modulos);
    let programas: Vec<&TypedProgram> = modulos.iter().map(|m| m.programa).collect();
    let boxed = campos_boxeados(&programas);
    let efeitos = Rc::new(TabelaDeEfeitos::de(
        &modulos
            .iter()
            .map(|m| (Some(m.nome), m.programa))
            .collect::<Vec<_>>(),
    ));
    let json = usa_json(&programas);
    let banco = usa_banco(&programas);
    let validaveis = Rc::new(validaveis_de(&programas));
    let mut out = String::new();

    for modulo in modulos {
        let mut corpo = String::new();
        emit_itens(
            &mut corpo,
            modulo.programa,
            &qual.em(modulo.nome),
            &boxed,
            &efeitos,
            (json, banco),
            &validaveis,
        );

        out.push_str("pub mod ");
        out.push_str(&ident(modulo.nome));
        out.push_str(" {\n");
        // `emit_itens` separa cada item do **seguinte** com uma linha em
        // branco, o que na raiz deixa o arquivo pronto para o shim. Dentro
        // de um `mod` essa última linha ficaria entre o corpo e o `}`, e o
        // `rustfmt` a tiraria — tirá-la aqui é o que faz o `mod` sair com a
        // forma que um humano escreveria.
        out.push_str(&indentar(corpo.trim_end_matches('\n')));
        out.push_str("}\n\n");
    }

    let com_estado: Vec<&str> = modulos
        .iter()
        .filter(|m| tem_estado(m.programa))
        .map(|m| m.nome)
        .collect();
    if !com_estado.is_empty() {
        out.push_str("/// O estado do programa (T126): as variáveis de cada módulo.\n#[derive(Clone)]\npub struct Estado {\n");
        for nome in &com_estado {
            out.push_str(&format!(
                "{INDENT}pub {}: crate::{}::EstadoDoModulo,\n",
                ident(nome),
                ident(nome)
            ));
        }
        out.push_str(&format!("}}\n\nimpl Estado {{\n{INDENT}pub fn novo() -> Self {{\n{INDENT}{INDENT}Estado {{\n"));
        for nome in &com_estado {
            out.push_str(&format!(
                "{INDENT}{INDENT}{INDENT}{}: crate::{}::EstadoDoModulo::novo(),\n",
                ident(nome),
                ident(nome)
            ));
        }
        out.push_str(&format!("{INDENT}{INDENT}}}\n{INDENT}}}\n}}\n\n"));
    }

    let principal = modulos.get(principal).ok_or_else(|| {
        CodegenError("o módulo principal não está na lista de módulos.".to_string())
    })?;
    match rotas_de(principal.programa) {
        Some(rotas) => out.push_str(
            &servidor::Servidor {
                rotas,
                principal: Some(principal.nome),
                titulo: principal.nome,
                qual: &qual,
                efeitos: &efeitos,
                estado: !com_estado.is_empty(),
                records: &servidor::records_de(&programas),
                enums: &servidor::enums_de(&programas),
                opcoes,
                pagina_de_erro: servidor::pagina_de_erro_de(principal.programa),
                prefixos_api: servidor::prefixos_api_de(principal.programa),
                usuario: servidor::usuario_de(principal.programa),
                tarefas: servidor::tarefas_de(principal.programa),
                usa_url: usa_url(&programas),
            }
            .emitir(),
        ),
        None if !opcoes.testes.is_empty() => {
            let mut p = ProgramaEmTeste::default();
            if usa_banco(&programas) {
                p.migra = Some("comando_de_migracao");
                p.prepara = ABRE_O_BANCO.to_string();
            }
            out.push_str(&main_de_testes(opcoes.testes, &efeitos, &p));
        }
        None => out.push_str(&entry_shim(
            Some(principal.nome),
            efeitos_do_main(principal.programa),
        )),
    }
    emit_idioma(&mut out, rotas_de(principal.programa).is_some(), opcoes.idiomas);
    Ok(out)
}

/// De que módulo vem cada tipo nominal do programa (T82).
///
/// Colisão de nome entre módulos — dois `record Token`, um em cada — resolve
/// pelo **primeiro** da ordem topológica, e é o limite que o checker (T81)
/// já registrou: `Type::equals` é nominal pelo nome nu, então os dois tipos
/// já eram indistinguíveis antes de chegar aqui. Fechá-lo de verdade exige
/// o módulo de origem dentro do próprio `Type`, e não uma tabela montada
/// depois; a escolha determinística aqui só garante que a emissão não
/// dependa da ordem de iteração de um `HashMap`.
fn qualificacao_de(modulos: &[Modulo<'_>]) -> Qualificacao {
    let mut origens: HashMap<String, String> = HashMap::new();
    for modulo in modulos {
        for top in modulo.programa {
            let nome = match top {
                TypedTopLevel::Record { name, .. } | TypedTopLevel::Enum { name, .. } => name,
                _ => continue,
            };
            origens
                .entry(nome.clone())
                .or_insert_with(|| modulo.nome.to_string());
        }
    }
    Qualificacao {
        origens,
        atual: None,
    }
}

/// Os itens de **um** programa Titan — records, enums, `extern "C"` e
/// funções —, sem shim de entrada.
///
/// Extraída de `generate` quando a T82 passou a precisar do mesmo corpo em
/// dois lugares: na raiz do arquivo único e dentro de cada `mod`. A
/// qualificação (e, com ela, o `mod` em que a emissão está) é o único
/// parâmetro que distingue os dois usos.
///
/// `boxed` (T77) chega pronto, e do **programa inteiro**: a declaração do
/// `enum`, a construção de variante e o padrão do `match` têm de concordar
/// sobre quais campos são `Box<T>`, e depois da T82 os três podem estar em
/// módulos diferentes. Calculá-lo aqui, por módulo, faria o `match` de um
/// enum importado esquecer o `Box` que a declaração pôs — e o rustc
/// recusaria, em inglês, com um `expected Exp, found Box<Exp>`.
fn emit_itens(
    out: &mut String,
    program: &TypedProgram,
    qual: &Qualificacao,
    boxed: &BoxedFields,
    efeitos: &Rc<TabelaDeEfeitos>,
    (json, banco): (bool, bool),
    validaveis: &Rc<HashSet<String>>,
) {
    let ctx = EmitCtx {
        qual: qual.clone(),
        params: HashSet::new(),
        boxed: boxed.clone(),
        efeitos: Rc::clone(efeitos),
        funcao: Inferido::default(),
        json,
        banco,
        validaveis: Rc::clone(validaveis),
        copia_estado: std::cell::Cell::new(false),
    };

    for top in program {
        if let TypedTopLevel::Record {
            name,
            fields,
            regras,
            validavel,
            ..
        } = top
        {
            let modelo = program.iter().find_map(|t| match t {
                TypedTopLevel::Modelo { meta, .. } if meta.nome == *name => Some(meta),
                _ => None,
            });
            emit_record_struct(out, name, fields, regras, qual, json, modelo);
            out.push('\n');
            emit_record_impl(out, name, program, &ctx);
            if let Some(meta) = modelo.filter(|_| banco) {
                banco::emit_modelo(out, meta, fields, *validavel, qual);
                out.push('\n');
            }
        }
    }

    for top in program {
        if let TypedTopLevel::Enum { name, variants, .. } = top {
            emit_enum(out, name, variants, &ctx);
            out.push('\n');
            if banco && variants.iter().all(|(_, campos)| campos.is_empty()) {
                let nomes: Vec<String> = variants.iter().map(|(v, _)| v.clone()).collect();
                banco::emit_enum(out, name, &nomes);
                out.push('\n');
            }
        }
    }

    // `foreign function` (T73) → um bloco `unsafe extern "C"` por
    // declaração. Um bloco por função, em vez de um só com todas: a ordem
    // do fonte Titan é preservada, cada declaração fica ao lado do que a
    // originou, e o `extern` nunca vira uma lista distante do resto.
    for top in program {
        if let TypedTopLevel::ForeignFunc {
            name,
            params,
            rettypes,
            ..
        } = top
        {
            emit_foreign_extern(out, name, params, rettypes);
            out.push('\n');
        }
    }

    emit_estado_do_modulo(out, program, &ctx);

    for top in program {
        if matches!(top, TypedTopLevel::Func { .. }) {
            emit_toplevel(out, top, &ctx);
            out.push('\n');
        }
    }
}

/// As variáveis de módulo (T126) como um `struct` do módulo, com o valor
/// inicial de cada uma em `novo()`. Sem variável, não sai nada.
fn emit_estado_do_modulo(out: &mut String, program: &TypedProgram, ctx: Ctx) {
    let vars: Vec<(&String, &Type, &TypedExp)> = program
        .iter()
        .filter_map(|top| match top {
            TypedTopLevel::Var {
                name, ty, value, ..
            } => Some((name, ty, value)),
            _ => None,
        })
        .collect();
    if vars.is_empty() {
        return;
    }
    out.push_str("/// As variáveis deste módulo (T126).\n#[derive(Clone)]\npub struct EstadoDoModulo {\n");
    for (nome, ty, _) in &vars {
        out.push_str(&format!(
            "{INDENT}pub {}: {},\n",
            ident(nome),
            rust_type_name(ty, &ctx.qual)
        ));
    }
    out.push_str("}\n\nimpl EstadoDoModulo {\n");
    out.push_str(&format!("{INDENT}pub fn novo() -> Self {{\n{INDENT}{INDENT}EstadoDoModulo {{\n"));
    for (nome, ty, valor) in &vars {
        out.push_str(&format!(
            "{INDENT}{INDENT}{INDENT}{}: {},\n",
            ident(nome),
            emit_slot_value(ty, valor, ctx)
        ));
    }
    out.push_str(&format!("{INDENT}{INDENT}}}\n{INDENT}}}\n}}\n\n"));
}

/// `true` se o programa tem alguma variável de módulo (T126).
fn tem_estado(program: &TypedProgram) -> bool {
    program
        .iter()
        .any(|top| matches!(top, TypedTopLevel::Var { .. }))
}

/// Indenta um nível o corpo de um `mod` (T82) — linha em branco fica em
/// branco, para o Rust gerado não sair com espaços soltos no fim da linha.
///
/// Reindentar linha a linha é seguro porque nenhum literal emitido por este
/// backend contém quebra de linha crua: `format_string_literal` usa o
/// `{:?}` do Rust, que escapa `\n` como `\\n`.
fn indentar(corpo: &str) -> String {
    let mut out = String::with_capacity(corpo.len() + corpo.len() / 8);
    for linha in corpo.lines() {
        if !linha.is_empty() {
            out.push_str(INDENT);
            out.push_str(linha);
        }
        out.push('\n');
    }
    out
}

/// `struct Nome { pub campo: Tipo, .. }` — `Clone` é obrigatório (decisão 1
/// da Fase 2: `local b = a` clona um record); `Copy` nunca sai, porque um
/// record pode conter `String`/`Vec`/outro record não-`Copy`. Sem mangling no
/// nome: o namespace de tipos do Rust não colide com o `fn main` do shim
/// (ADR 0009).
fn emit_record_struct(
    out: &mut String,
    name: &str,
    fields: &[(String, Type)],
    regras: &[Vec<Regra>],
    qual: &Qualificacao,
    json: bool,
    modelo: Option<&crate::checker::MetaModelo>,
) {
    out.push_str(if json {
        DERIVE_JSON
    } else {
        "#[derive(Clone, Debug, PartialEq)]\n"
    });
    out.push_str("pub struct ");
    out.push_str(name);
    out.push_str(" {\n");
    for (fname, fty) in fields {
        // Campo renomeado no Rust (`self` → `self_titan`) mantém no JSON o
        // nome do Titan; o `r#` de palavra reservada o serde já tira.
        let rust = ident(fname);
        if json && rust != *fname && !rust.starts_with("r#") {
            out.push_str(INDENT);
            out.push_str(&format!("#[serde(rename = {fname:?})]\n"));
        }
        // `padrao` (T118): o campo ausente no JSON recebe o valor padrão.
        if json
            && regras
                .get(i_campo(fields, fname))
                .is_some_and(|r| crate::regras::padrao(r).is_some())
        {
            out.push_str(INDENT);
            out.push_str(&format!(
                "#[serde(default = \"{name}::titan_padrao_{fname}\")]\n"
            ));
        }
        // Modelo (T148): a relação não carregada e o campo `privado` ficam
        // fora do JSON; a relação ausente na entrada é a não carregada.
        if json && matches!(fty, Type::Relacao { .. }) {
            out.push_str(INDENT);
            out.push_str(
                "#[serde(default, skip_serializing_if = \"titan_runtime::Relacao::nao_esta_carregada\")]\n",
            );
        }
        if json && modelo.is_some_and(|m| m.privado(fname)) {
            out.push_str(INDENT);
            out.push_str("#[serde(skip_serializing)]\n");
        }
        out.push_str(INDENT);
        out.push_str("pub ");
        out.push_str(&ident(fname));
        out.push_str(": ");
        out.push_str(&rust_type_name(fty, qual));
        out.push_str(",\n");
    }
    out.push_str("}\n");
}

/// `enum Nome Variante(Tipo, ..) .. end` → o `enum` do Rust (T77), no molde
/// de [`emit_record_struct`]: mesmos `derive`, mesmo namespace de tipos sem
/// mangling (ADR 0009).
///
/// A diferença que dá nome à tarefa é o `Box`: campo cujo tipo alcança o
/// próprio enum sai `Box<T>`, pela decisão que [`campos_boxeados`] tomou uma
/// vez para o programa inteiro. Variante sem campo sai sem parênteses
/// (`Vermelho`, não `Vermelho()`) — o segundo compilaria, mas o padrão
/// `Cor::Vermelho` do `match` não casaria com ele.
fn emit_enum(out: &mut String, name: &str, variants: &[(String, Vec<Type>)], ctx: Ctx) {
    if ctx.json {
        // Enum com etiqueta (T117): `{"tipo": "Circulo", "dados": 1.5}`; a
        // variante sem campo sai só com o `tipo`.
        out.push_str(DERIVE_JSON);
        out.push_str("#[serde(tag = \"tipo\", content = \"dados\")]\n");
    } else {
        out.push_str("#[derive(Clone, Debug, PartialEq)]\n");
    }
    out.push_str("pub enum ");
    out.push_str(name);
    out.push_str(" {\n");
    for (vname, fields) in variants {
        out.push_str(INDENT);
        out.push_str(vname);
        if !fields.is_empty() {
            let tipos: Vec<String> = fields
                .iter()
                .enumerate()
                .map(|(i, fty)| rust_field_type_name(fty, ctx.e_boxeado(vname, i), &ctx.qual))
                .collect();
            out.push('(');
            out.push_str(&tipos.join(", "));
            out.push(')');
        }
        out.push_str(",\n");
    }
    out.push_str("}\n");
}

/// Tipo Rust de um campo de variante: [`rust_type_name`], envolvido em
/// `Box<..>` quando o campo foi encaixotado (T77).
fn rust_field_type_name(ty: &Type, boxeado: bool, qual: &Qualificacao) -> String {
    if boxeado {
        format!("Box<{}>", rust_type_name(ty, qual))
    } else {
        rust_type_name(ty, qual)
    }
}

/// `foreign function abs(n: integer): integer` (T73) → o bloco `extern "C"`
/// que declara o símbolo para o linker.
///
/// Os nomes dos parâmetros entram na declaração só por legibilidade do Rust
/// gerado (o `extern` não os usa); o que importa é a lista de tipos, que sai
/// por [`c_abi_type_name`] — e **não** por [`rust_type_name`], porque a
/// fronteira C não conhece `String`.
///
/// Sem mangling no nome (ao contrário de [`mangle_fn_name`]): este é o
/// símbolo que o linker vai procurar em libc, e renomeá-lo faria a busca
/// falhar. Colisão com o `fn main` do shim não é possível — o checker recusa
/// redeclarar um nome já declarado, e `main` em Titan é uma `function`
/// comum, que o mangling afasta.
///
/// O `allow` cobre o lint `suspicious_runtime_symbol_definitions` (rustc
/// 1.99, ADR 0027): declarar `strlen` ou `memcpy`, símbolos que a std também
/// usa, com `integer` (`i64`) no lugar do `size_t` (`usize`) dispara o aviso.
/// O Titan não tem tipo para `size_t`, e nos alvos de 64 bits os dois têm o
/// mesmo tamanho e passam no mesmo registrador; é o caso "signature is
/// compatible" para o qual o próprio lint manda desligá-lo.
fn emit_foreign_extern(out: &mut String, name: &str, params: &[(String, Type)], rettypes: &[Type]) {
    out.push_str("#[allow(suspicious_runtime_symbol_definitions)]\n");
    out.push_str("unsafe extern \"C\" {\n");
    out.push_str(INDENT);
    out.push_str("fn ");
    out.push_str(name);
    out.push('(');
    let param_list: Vec<String> = params
        .iter()
        .map(|(pname, ty)| format!("{pname}: {}", c_abi_type_name(ty)))
        .collect();
    out.push_str(&param_list.join(", "));
    out.push(')');
    if let Some(ret) = c_abi_rettype_name(rettypes) {
        out.push_str(" -> ");
        out.push_str(&ret);
    }
    out.push_str(";\n}\n");
}

/// Tipo Rust de um valor **na fronteira C** (T73) — o mapeamento que difere
/// de [`rust_type_name`] em exatamente um ponto: `string`.
///
/// Um `String` do Rust é ponteiro + tamanho + capacidade, layout que nenhuma
/// função C sabe ler; na fronteira ele vira `*const c_char`, o `char*`
/// terminado em zero que o C espera, e a conversão nos dois sentidos fica no
/// runtime (`ffi_cstring`/`ffi_string`). Os escalares atravessam como são:
/// `i64` é o `int64_t` do C, `f64` é `double`, e `bool` tem `repr(C)`
/// garantido como o `_Bool` do C99.
///
/// Todo tipo fora dessa lista já foi recusado por
/// `check_foreign_boundary_type` (`checker.rs`) com erro em português — daí
/// o `unreachable!` do braço final, no molde de [`rust_type_name`].
fn c_abi_type_name(ty: &Type) -> String {
    match ty {
        Type::Integer => "i64".to_string(),
        Type::Float => "f64".to_string(),
        Type::Boolean => "bool".to_string(),
        Type::String => "*const std::os::raw::c_char".to_string(),
        other => unreachable!(
            "tipo '{other:?}' não atravessa a fronteira de FFI — checker deveria ter rejeitado antes"
        ),
    }
}

/// Retorno de uma `foreign function` na fronteira C. `None` é o `void` do C
/// — ou a lista vazia, ou o único retorno `nil` —, mesmo critério de
/// [`rust_rettype_name`]. Mais de um retorno nem chega aqui: o checker já
/// recusa, porque a ABI C devolve um valor só.
fn c_abi_rettype_name(rettypes: &[Type]) -> Option<String> {
    match rettypes {
        [] | [Type::Nil] => None,
        [único] => Some(c_abi_type_name(único)),
        vários => unreachable!(
            "`foreign function` com {} retornos — checker deveria ter rejeitado antes",
            vários.len()
        ),
    }
}

/// Shim de entrada (PRD.md, T6): o `fn main` real do binário gerado — separado
/// do `main` do Titan, que vira `titan_main` via mangling — coleta os
/// argumentos da linha de comando e usa o código de saída retornado.
///
/// `principal` é o `mod` onde a `main` do Titan foi parar na emissão
/// multi-módulo (T82); `None` é o arquivo único, em que ela está na raiz e o
/// shim sai exatamente como sempre saiu.
///
/// Com efeitos (T116), a chamada ganha as camadas que o `fn main` do Rust
/// não pode ter: um `main` assíncrono roda no executor do runtime
/// (`titan_runtime::executar`, que só existe com a feature `assincrono`), e
/// um falível passa por `titan_runtime::encerrar`, que imprime a mensagem
/// do erro e devolve o código 1 — o mesmo que `abortar` sempre fez.
fn entry_shim(principal: Option<&str>, efeitos: Efeitos) -> String {
    let alvo = match principal {
        Some(modulo) => format!("crate::{}::titan_main", ident(modulo)),
        None => "titan_main".to_string(),
    };
    let mut chamada = if efeitos.estado {
        format!("{alvo}(&mut args, &mut estado)")
    } else {
        format!("{alvo}(&mut args)")
    };
    if efeitos.assincrono {
        chamada = format!("titan_runtime::executar({chamada})");
    }
    if efeitos.falivel {
        chamada = format!("titan_runtime::encerrar({chamada})");
    }
    let estado = if efeitos.estado {
        format!("{INDENT}let mut estado = crate::Estado::novo();\n")
    } else {
        String::new()
    };
    format!(
        "fn main() {{\n\
         {INDENT}let mut args: Vec<String> = std::env::args().skip(1).collect();\n\
         {estado}\
         {INDENT}std::process::exit({chamada} as i32);\n\
         }}\n"
    )
}

/// Os efeitos da `main` do Titan (T116) — o que decide a forma do shim de
/// entrada e, no driver, se o runtime precisa do executor assíncrono.
pub fn efeitos_do_main(program: &TypedProgram) -> Efeitos {
    program
        .iter()
        .find_map(|top| match top {
            TypedTopLevel::Func { name, inferido, .. } if name == "main" => Some(inferido.efeitos),
            _ => None,
        })
        .unwrap_or_default()
}

/// Prefixo de mangling para nomes de função Titan, evitando colisão com o
/// `fn main` do shim e com palavras-chave do Rust (PRD.md, T6).
fn mangle_fn_name(name: &str) -> String {
    format!("titan_{name}")
}

/// Palavras-chave do Rust que **são** identificadores válidos em Titan.
///
/// `mod`, `let`, `type`, `impl` e companhia não significam nada em Titan
/// (`KEYWORDS` do lexer é a lista fechada da linguagem), então
/// `local mod: integer = 1` é programa legítimo — e emitir `let mod: i64`
/// faria o rustc recusar, em inglês, código que o usuário não escreveu.
///
/// Fora da lista ficam as que o próprio Titan já reserva (`enum`, `match`,
/// `as`, `if`, `else`, `while`, `for`, `do`, `end`, `return`, `local`,
/// `function`, `true`, `false`, `nil`, `and`, `or`, `not`, `break`,
/// `continue`, `repeat`, `until`, `in`, `foreign`, `record`): o lexer as
/// rejeita antes, e nenhum identificador com esses nomes chega aqui.
const PALAVRAS_RESERVADAS_DO_RUST: &[&str] = &[
    "abstract", "async", "await", "become", "box", "const", "crate", "dyn", "extern", "final",
    "fn", "impl", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub",
    "ref", "self", "Self", "static", "struct", "super", "trait", "try", "type", "typeof", "unsafe",
    "unsized", "use", "virtual", "where", "yield",
];

/// Nome de variável/campo Titan como identificador Rust válido.
///
/// Colisão com palavra-chave do Rust vira identificador cru (`r#mod`), que é
/// exatamente o mecanismo que o Rust oferece para isso: o nome continua
/// legível no código gerado e nenhum outro nome do programa muda. `r#self`,
/// `r#Self`, `r#crate` e `r#super` não existem em Rust, então esses quatro
/// levam sufixo em vez do prefixo cru.
fn ident(name: &str) -> String {
    match name {
        // Os quatro que o Rust proíbe até como identificador cru.
        "self" | "Self" | "crate" | "super" => format!("{name}_titan"),
        _ if PALAVRAS_RESERVADAS_DO_RUST.contains(&name) => format!("r#{name}"),
        _ => name.to_string(),
    }
}

fn emit_toplevel(out: &mut String, top: &TypedTopLevel, base: &EmitCtx) {
    let TypedTopLevel::Func {
        islocal,
        name,
        params,
        rettypes,
        body,
        inferido,
        ..
    } = top
    else {
        // `generate` só chama `emit_toplevel` para `TypedTopLevel::Func` —
        // `Record` é emitido à parte por `emit_record_struct`.
        unreachable!("`generate` só encaminha `TypedTopLevel::Func` a `emit_toplevel`")
    };

    emit_fn(out, !*islocal, name, params, rettypes, body, *inferido, base);
}

/// `impl Produto { ... }` com os métodos e as funções associadas do record
/// (T115), logo depois da `struct`. Sem nenhum, não emite nada — o Rust dos
/// programas sem métodos fica byte a byte o de antes.
///
/// Os métodos saem como **funções associadas** que recebem o receptor como
/// `self_titan: &mut Produto`, e não como `&mut self` do Rust: dentro do
/// corpo o receptor é um parâmetro composto como qualquer outro (ADR 0007),
/// e todo o resto do backend (empréstimos, lugares, `ident("self")`) já sabe
/// lidar com ele sem um caso especial.
fn emit_record_impl(out: &mut String, record: &str, program: &TypedProgram, base: &EmitCtx) {
    let mut corpo = String::new();
    for top in program {
        let TypedTopLevel::Method {
            record: dono,
            name,
            estatico,
            params,
            rettypes,
            body,
            inferido,
            ..
        } = top
        else {
            continue;
        };
        if dono != record {
            continue;
        }
        let mut todos = Vec::with_capacity(params.len() + 1);
        if !*estatico {
            todos.push((
                "self".to_string(),
                Type::Record {
                    name: record.to_string(),
                    fields: Vec::new(),
                },
            ));
        }
        todos.extend(params.iter().cloned());
        if !corpo.is_empty() {
            corpo.push('\n');
        }
        emit_fn(&mut corpo, true, name, &todos, rettypes, body, *inferido, base);
    }
    if let Some(TypedTopLevel::Record {
        fields,
        regras,
        validavel,
        ..
    }) = program
        .iter()
        .find(|t| matches!(t, TypedTopLevel::Record { name, .. } if name == record))
    {
        if *validavel {
            if !corpo.is_empty() {
                corpo.push('\n');
            }
            emit_validar(&mut corpo, record, fields, regras, base);
        }
        if base.json {
            for ((campo, ty), rs) in fields.iter().zip(regras) {
                if let Some(valor) = crate::regras::padrao(rs) {
                    if !corpo.is_empty() {
                        corpo.push('\n');
                    }
                    corpo.push_str(&format!(
                        "pub fn titan_padrao_{campo}() -> {} {{\n{INDENT}{}\n}}\n",
                        rust_type_name(ty, &base.qual),
                        literal_rust(valor, ty)
                    ));
                }
            }
        }
    }
    if corpo.is_empty() {
        return;
    }
    out.push_str("impl ");
    out.push_str(record);
    out.push_str(" {\n");
    out.push_str(&indentar(corpo.trim_end_matches('\n')));
    out.push_str("}\n\n");
}

fn i_campo(fields: &[(String, Type)], nome: &str) -> usize {
    fields.iter().position(|(n, _)| n == nome).unwrap_or(usize::MAX)
}

/// Um literal de regra (T118) como valor Rust do tipo do campo.
fn literal_rust(valor: &Literal, ty: &Type) -> String {
    if let Type::Option { base } = ty {
        return match valor {
            Literal::Nil => "None".to_string(),
            outro => format!("Some({})", literal_rust(outro, base)),
        };
    }
    if *ty == Type::Decimal
        && let Some(d) = crate::regras::literal_como_decimal(valor)
    {
        return format!("titan_runtime::Decimal::lit({}, {})", d.mantissa(), d.casas());
    }
    match (valor, ty) {
        (Literal::Nil, _) => "()".to_string(),
        (Literal::Boolean(b), _) => b.to_string(),
        (Literal::Integer(n), Type::Float) => format!("{:?}", *n as f64),
        (Literal::Integer(n), _) => n.to_string(),
        (Literal::Float(f), _) => format!("{f:?}"),
        (Literal::String(s), _) => format!("{s:?}.to_string()"),
    }
}

/// `validar()` de um record (T118): o mapa caminho do campo → mensagem, com
/// a primeira regra que falhar em cada caminho. As mensagens vêm do
/// `titan_runtime::validacao`; aqui só se decide o que chamar.
fn emit_validar(
    out: &mut String,
    record: &str,
    fields: &[(String, Type)],
    regras: &[Vec<Regra>],
    base: &EmitCtx,
) {
    out.push_str(&format!(
        "pub fn titan_validar(self_titan: &mut {record}) -> std::collections::HashMap<String, String> {{\n"
    ));
    out.push_str(&format!(
        "{INDENT}let mut erros: std::collections::HashMap<String, String> = std::collections::HashMap::new();\n"
    ));
    let mut contador = 0;
    for ((campo, ty), rs) in fields.iter().zip(regras) {
        let valor = format!("self_titan.{}", ident(campo));
        let caminho = format!("{campo:?}");
        emit_validacao_valor(out, 1, &valor, ty, rs, &caminho, base, &mut contador);
    }
    out.push_str(&format!("{INDENT}erros\n}}\n"));
}

/// Os arquivos de um campo (T175) como `&[titan_web::Arquivo]`.
fn fatia_de_arquivos(valor: &str, ty: &Type) -> String {
    match ty {
        Type::Array { .. } => format!("{valor}.as_slice()"),
        _ => format!("std::slice::from_ref(&{valor})"),
    }
}

/// `true` se `ty` alcança um record com `validar()`.
fn alcanca_validavel(ty: &Type, validaveis: &HashSet<String>) -> bool {
    let mut nomes = Vec::new();
    crate::regras::records_alcancados(ty, &mut nomes);
    nomes.iter().any(|n| validaveis.contains(n))
}

/// As chamadas que conferem as regras de um valor que não é opcional, uma por
/// regra. `erros` é o mapa de quem as escreve.
fn linhas_das_regras(valor: &str, ty: &Type, regras: &[Regra], caminho: &str) -> Vec<String> {
    let v = "titan_runtime::validacao";
    let mut linhas = Vec::new();
    for regra in regras {
        let linha = match (regra, ty) {
            (Regra::Tamanho { min, max, .. }, Type::String) => format!(
                "{v}::tamanho_texto(&mut erros, {caminho}, {valor}.as_str(), {min}, {max});"
            ),
            (Regra::Tamanho { min, max, .. }, Type::Array { .. }) => format!(
                "{v}::tamanho_itens(&mut erros, {caminho}, {valor}.len(), {min}, {max}, \"item\", \"itens\");"
            ),
            (Regra::Tamanho { min, max, .. }, Type::Map { .. }) => format!(
                "{v}::tamanho_itens(&mut erros, {caminho}, {valor}.len(), {min}, {max}, \"entrada\", \"entradas\");"
            ),
            (Regra::Minimo { valor: m, .. }, Type::Integer) => format!(
                "{v}::minimo_inteiro(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Minimo { valor: m, .. }, Type::Float) => format!(
                "{v}::minimo_float(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Maximo { valor: m, .. }, Type::Integer) => format!(
                "{v}::maximo_inteiro(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Maximo { valor: m, .. }, Type::Float) => format!(
                "{v}::maximo_float(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Minimo { valor: m, .. }, Type::Decimal) => format!(
                "{v}::minimo_decimal(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Maximo { valor: m, .. }, Type::Decimal) => format!(
                "{v}::maximo_decimal(&mut erros, {caminho}, {valor}, {});",
                literal_rust(m, ty)
            ),
            (Regra::Formato { formato, .. }, Type::String) => match formato {
                Formato::Email => format!("{v}::email(&mut erros, {caminho}, {valor}.as_str());"),
                Formato::Url => format!("{v}::url(&mut erros, {caminho}, {valor}.as_str());"),
                Formato::Regex(p) => format!(
                    "{v}::formato(&mut erros, {caminho}, {valor}.as_str(), {p:?});"
                ),
            },
            (Regra::UmDe { valores, .. }, Type::String) => {
                let opcoes: Vec<String> = valores
                    .iter()
                    .filter_map(|l| match l {
                        Literal::String(s) => Some(format!("{s:?}")),
                        _ => None,
                    })
                    .collect();
                format!(
                    "{v}::um_de_texto(&mut erros, {caminho}, {valor}.as_str(), &[{}]);",
                    opcoes.join(", ")
                )
            }
            (Regra::UmDe { valores, .. }, Type::Integer) => {
                let opcoes: Vec<String> = valores
                    .iter()
                    .filter_map(|l| match l {
                        Literal::Integer(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .collect();
                format!(
                    "{v}::um_de_inteiro(&mut erros, {caminho}, {valor}, &[{}]);",
                    opcoes.join(", ")
                )
            }
            // T175: um arquivo, ou cada um de uma lista.
            (Regra::TamanhoMaximo { escrito, .. }, _) => format!(
                "titan_web::arquivo::tamanho_maximo(&mut erros, {caminho}, {}, {}, {escrito:?});",
                fatia_de_arquivos(valor, ty),
                crate::regras::bytes_do_tamanho(escrito).expect("o tamanho já foi conferido")
            ),
            (Regra::Tipos { tipos, .. }, _) => format!(
                "titan_web::arquivo::tipos(&mut erros, {caminho}, {}, &{tipos:?});",
                fatia_de_arquivos(valor, ty)
            ),
            // `padrao` não valida; o resto o checker já recusou.
            _ => continue,
        };
        linhas.push(linha);
    }
    linhas
}

/// As regras de um campo que o formulário já leu (`Some(c)`), quando outro
/// campo não se leu (T198): sem o record inteiro não há `titan_validar`, e a
/// pessoa só saberia deste erro no envio seguinte.
fn regras_do_campo_lido(lido: &str, campo: &str, ty: &Type, regras: &[Regra]) -> String {
    let (opcional, dentro) = match ty {
        Type::Option { base } => (true, base.as_ref()),
        _ => (false, ty),
    };
    // O número é uma cópia; o resto, uma referência, sem parênteses à toa
    // (o rustc os avisa).
    let numero = matches!(dentro, Type::Integer | Type::Float | Type::Decimal);
    let valor = if crate::regras::campo_de_arquivo(dentro) && !matches!(dentro, Type::Array { .. }) { "*c" } else { "c" };
    let linhas = linhas_das_regras(valor, dentro, regras, &format!("{campo:?}"));
    if linhas.is_empty() {
        return String::new();
    }
    format!(
        "if let {} = {}{lido} {{ {} }} ",
        if opcional { "Some(Some(c))" } else { "Some(c)" },
        if numero { "" } else { "&" },
        linhas.join(" ")
    )
}

/// A validação de um valor: `valor` é um lugar Rust do tipo de `ty`;
/// `caminho`, uma expressão `&str` com o caminho do campo.
#[allow(clippy::too_many_arguments)]
fn emit_validacao_valor(
    out: &mut String,
    depth: usize,
    valor: &str,
    ty: &Type,
    regras: &[Regra],
    caminho: &str,
    base: &EmitCtx,
    contador: &mut usize,
) {
    let tem_regra = crate::regras::valida_algo(regras);
    let aninhado = alcanca_validavel(ty, &base.validaveis);
    if !tem_regra && !aninhado {
        return;
    }
    let pad = INDENT.repeat(depth);
    // Opcional: as regras valem quando há valor.
    if let Type::Option { base: dentro } = ty {
        *contador += 1;
        let v = format!("v{contador}");
        out.push_str(&format!("{pad}if let Some({v}) = &mut {valor} {{\n"));
        emit_validacao_valor(
            out,
            depth + 1,
            &format!("(*{v})"),
            dentro,
            regras,
            caminho,
            base,
            contador,
        );
        out.push_str(&format!("{pad}}}\n"));
        return;
    }
    for linha in linhas_das_regras(valor, ty, regras, caminho) {
        out.push_str(&format!("{pad}{linha}\n"));
    }
    if !aninhado {
        return;
    }
    let v = "titan_runtime::validacao";
    match ty {
        Type::Record { name, .. } => out.push_str(&format!(
            "{pad}{v}::aninhado(&mut erros, {caminho}, {}::titan_validar(&mut {valor}));\n",
            base.qual.caminho(name)
        )),
        Type::Array { elem } => {
            *contador += 1;
            let (i, e, c) = (
                format!("i{contador}"),
                format!("e{contador}"),
                format!("c{contador}"),
            );
            out.push_str(&format!(
                "{pad}for ({i}, {e}) in {valor}.iter_mut().enumerate() {{\n"
            ));
            out.push_str(&format!(
                "{pad}{INDENT}let {c} = format!(\"{{}}[{{}}]\", {caminho}, {i} + 1);\n"
            ));
            emit_validacao_valor(
                out,
                depth + 1,
                &format!("(*{e})"),
                elem,
                &[],
                &format!("{c}.as_str()"),
                base,
                contador,
            );
            out.push_str(&format!("{pad}}}\n"));
        }
        Type::Map { values, .. } => {
            *contador += 1;
            let (k, e, c) = (
                format!("k{contador}"),
                format!("e{contador}"),
                format!("c{contador}"),
            );
            out.push_str(&format!("{pad}for ({k}, {e}) in {valor}.iter_mut() {{\n"));
            out.push_str(&format!(
                "{pad}{INDENT}let {c} = format!(\"{{}}.{{}}\", {caminho}, {k});\n"
            ));
            emit_validacao_valor(
                out,
                depth + 1,
                &format!("(*{e})"),
                values,
                &[],
                &format!("{c}.as_str()"),
                base,
                contador,
            );
            out.push_str(&format!("{pad}}}\n"));
        }
        _ => {}
    }
}

/// Uma função Rust gerada a partir de uma função Titan — de topo ou, desde
/// a T115, associada a um record.
#[allow(clippy::too_many_arguments)]
fn emit_fn(
    out: &mut String,
    publica: bool,
    name: &str,
    params: &[(String, Type)],
    rettypes: &[Type],
    body: &TypedStat,
    inferido: Inferido,
    base: &EmitCtx,
) {
    let qual = &base.qual;
    if publica {
        out.push_str("pub ");
    }

    // T116: efeito assíncrono vira `async fn`; falível, `Result<_, Erro>`.
    // Sem efeito, a assinatura sai byte a byte a de antes.
    if inferido.efeitos.assincrono {
        out.push_str("async ");
    }
    out.push_str("fn ");
    out.push_str(&mangle_fn_name(name));
    out.push('(');
    let used = referenced_names(body);
    let param_list: Vec<String> = params
        .iter()
        .map(|(name, ty)| {
            let rust_name = if used.contains(name.as_str()) {
                ident(name)
            } else {
                // `_nome` já não colide com palavra-chave do Rust.
                format!("_{name}")
            };
            // T186: o ramo que muda um parâmetro opcional estreitado escreve
            // por um `&mut` dele ([`emit_narrowed_block`]). Num `local` é o
            // checker que marca o `mut`; parâmetro não passa por lá.
            let mutavel = if matches!(ty, Type::Option { .. }) && muda_estreitado(body, name) { "mut " } else { "" };
            format!("{mutavel}{rust_name}: {}", rust_param_type_name(ty, qual))
        })
        .collect();
    let mut param_list = param_list;
    // T126: quem usa o estado recebe-o por último — os argumentos são
    // avaliados antes dele, então `f(x[1], estado_titan)` lê `x` e só depois
    // empresta o estado inteiro.
    if inferido.efeitos.estado {
        param_list.push("estado_titan: &mut crate::Estado".to_string());
    }
    out.push_str(&param_list.join(", "));
    out.push(')');

    let ret = rust_rettype_name(rettypes, qual);
    let sem_valor = ret.is_none();
    if inferido.efeitos.falivel {
        out.push_str(" -> Result<");
        out.push_str(ret.as_deref().unwrap_or("()"));
        out.push_str(", titan_runtime::Erro>");
    } else if let Some(ret) = ret {
        out.push_str(" -> ");
        out.push_str(&ret);
    }

    // Parâmetros compostos já chegam como `&mut T` (`rust_param_type_name`)
    // — dentro do corpo, o nome é uma referência, não um valor dono. `ctx`
    // carrega essa lista para toda a emissão do corpo saber a diferença, ao
    // lado do mapa de campos encaixotados (T77), que é do programa e não
    // desta função.
    let ctx = EmitCtx {
        qual: qual.clone(),
        params: params
            .iter()
            .filter(|(_, ty)| is_composite(ty))
            .map(|(name, _)| name.clone())
            .collect(),
        boxed: base.boxed.clone(),
        efeitos: Rc::clone(&base.efeitos),
        funcao: inferido,
        json: base.json,
        banco: base.banco,
        validaveis: Rc::clone(&base.validaveis),
        copia_estado: std::cell::Cell::new(false),
    };

    out.push_str(" {\n");
    emit_block_stats(out, body, 1, &ctx);
    // Uma função falível sem valor de retorno precisa terminar em `Ok(())`
    // — a menos que já termine num `return` (que sai como `return Ok(())`),
    // onde o `Ok(())` seria código inalcançável e o rustc avisaria.
    if inferido.efeitos.falivel && sem_valor && !termina_em_retorno(body) {
        indent(out, 1);
        out.push_str("Ok(())\n");
    }
    out.push_str("}\n");
}

/// `true` se todo caminho de `stat` acaba num `return` — o que o rustc
/// também enxerga como divergente: `return`, bloco que termina num, `if`
/// com `else` cujos ramos todos terminam, `match` cujos braços todos
/// terminam.
fn termina_em_retorno(stat: &TypedStat) -> bool {
    match stat {
        TypedStat::Return { .. } => true,
        TypedStat::Block { stats, .. } => stats.last().is_some_and(termina_em_retorno),
        TypedStat::If {
            thens,
            elsestat: Some(els),
            ..
        } => thens.iter().all(|t| termina_em_retorno(&t.block)) && termina_em_retorno(els),
        TypedStat::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|a| termina_em_retorno(&a.body))
        }
        _ => false,
    }
}

/// Nomes lidos em algum ponto do corpo (`TypedExpKind::Var`), usado para
/// decidir se um parâmetro sai como `nome` ou `_nome` na assinatura — Rust
/// avisa (`unused_variables`) sobre parâmetros nunca lidos, e a Fase 0/1
/// tem programas legítimos que declaram `args: {string}` sem usá-lo.
fn referenced_names(stat: &TypedStat) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    collect_referenced_names_stat(stat, &mut names);
    names
}

fn collect_referenced_names_stat(stat: &TypedStat, names: &mut std::collections::HashSet<String>) {
    match stat {
        TypedStat::Block { stats, .. } => {
            for s in stats {
                collect_referenced_names_stat(s, names);
            }
        }
        TypedStat::Decl { value, .. } => collect_referenced_names_exp(value, names),
        // T67: os alvos da declaração múltipla são destinos, não leituras —
        // só o lado direito conta, como no `Decl` simples.
        TypedStat::DeclMulti { values, .. } => collect_referenced_names_multi(values, names),
        TypedStat::AssignMulti {
            targets, values, ..
        } => {
            for target in targets {
                collect_referenced_names_lvalue(target, names);
            }
            collect_referenced_names_multi(values, names);
        }
        TypedStat::Call { call, .. } => collect_referenced_names_exp(call, names),
        TypedStat::Return { exps, .. } => {
            for e in exps {
                collect_referenced_names_exp(e, names);
            }
        }
        TypedStat::If {
            thens, elsestat, ..
        } => {
            for then in thens {
                collect_referenced_names_exp(&then.condition, names);
                collect_referenced_names_stat(&then.block, names);
            }
            if let Some(elsestat) = elsestat {
                collect_referenced_names_stat(elsestat, names);
            }
        }
        TypedStat::While {
            condition, block, ..
        } => {
            collect_referenced_names_exp(condition, names);
            collect_referenced_names_stat(block, names);
        }
        // `repeat` (T64): mesma leitura do `while`, invertida só na ordem em
        // que corpo e condição aparecem no fonte — para efeito de "que nomes
        // este statement lê", a ordem não importa.
        TypedStat::Repeat {
            block, condition, ..
        } => {
            collect_referenced_names_stat(block, names);
            collect_referenced_names_exp(condition, names);
        }
        // `for`-in (T71): o container é lido — é ele que dá o `&mut`/`&` do
        // iterador —, as variáveis do laço são destinos como as de `For`.
        TypedStat::ForIn {
            container, block, ..
        } => {
            collect_referenced_names_exp(container, names);
            collect_referenced_names_stat(block, names);
        }
        TypedStat::For {
            start,
            finish,
            inc,
            block,
            ..
        } => {
            collect_referenced_names_exp(start, names);
            collect_referenced_names_exp(finish, names);
            collect_referenced_names_exp(inc, names);
            collect_referenced_names_stat(block, names);
        }
        TypedStat::Assign { target, value, .. } => {
            collect_referenced_names_lvalue(target, names);
            collect_referenced_names_exp(value, names);
        }
        // `match` (T76): o escrutinado é lido, e o corpo de cada braço é
        // código como o de um ramo do `if`. Os nomes que o padrão **liga**
        // não entram: eles são destinos do padrão, não leituras — exatamente
        // como a variável de controle de um `for`.
        TypedStat::Match { exp, arms, .. } => {
            collect_referenced_names_exp(exp, names);
            for arm in arms {
                collect_referenced_names_stat(&arm.body, names);
            }
        }
        TypedStat::Break { .. } | TypedStat::Continue { .. } => {}
    }
}

/// Alvo de atribuição (T25): `Name` não lê nada (é o próprio destino), mas
/// `Index`/`Field` embutem uma expressão-base que pode referenciar um nome —
/// sem produtor ainda (T29/T30), mas o `match` já precisa ser exaustivo.
fn collect_referenced_names_lvalue(
    target: &TypedLValue,
    names: &mut std::collections::HashSet<String>,
) {
    match target {
        TypedLValue::Name(_) | TypedLValue::ModVar(_) => {}
        TypedLValue::Index { base, index } => {
            collect_referenced_names_exp(base, names);
            collect_referenced_names_exp(index, names);
        }
        TypedLValue::Field { base, .. } => collect_referenced_names_exp(base, names),
    }
}

/// Lado direito de uma declaração/atribuição múltipla (T67): a chamada
/// única ou cada expressão da lista.
fn collect_referenced_names_multi(
    values: &TypedMultiValues,
    names: &mut std::collections::HashSet<String>,
) {
    match values {
        TypedMultiValues::Call(call) => collect_referenced_names_exp(call, names),
        TypedMultiValues::List(exps) => {
            for e in exps {
                collect_referenced_names_exp(e, names);
            }
        }
    }
}

fn collect_referenced_names_exp(exp: &TypedExp, names: &mut std::collections::HashSet<String>) {
    match &exp.kind {
        TypedExpKind::Var(name) => {
            names.insert(name.clone());
        }
        // Variável de módulo (T126) não é parâmetro nem local: vem de
        // `estado_titan`, que a assinatura declara por conta própria.
        TypedExpKind::ModVar(_) => {}
        TypedExpKind::Call { callee, args } => {
            // `Callee::Method` (T40/T42) embute o receptor (`df` em
            // `df.soma(...)`) como uma expressão própria — se for um
            // parâmetro só lido através do método, ele conta como "usado"
            // tanto quanto qualquer outro `Var`, senão a assinatura sairia
            // `_df` (`unused_variables`) mesmo com o corpo lendo `df` de
            // verdade.
            if let Callee::Method { recv, .. } | Callee::RecordMethod { recv, .. } = callee {
                collect_referenced_names_exp(recv, names);
            }
            for a in args {
                collect_referenced_names_exp(a, names);
            }
        }
        TypedExpKind::Concat(parts)
        | TypedExpKind::Rota { args: parts, .. }
        | TypedExpKind::Tarefa { args: parts, .. }
        | TypedExpKind::Formulario { args: parts, .. } => {
            for p in parts {
                collect_referenced_names_exp(p, names);
            }
        }
        TypedExpKind::Traducao { valores, .. } => {
            for (_, v) in valores {
                collect_referenced_names_exp(v, names);
            }
        }
        TypedExpKind::Binop { lhs, rhs, .. } => {
            collect_referenced_names_exp(lhs, names);
            collect_referenced_names_exp(rhs, names);
        }
        TypedExpKind::Unop { exp, .. } => collect_referenced_names_exp(exp, names),
        TypedExpKind::Index { base, index } => {
            collect_referenced_names_exp(base, names);
            collect_referenced_names_exp(index, names);
        }
        TypedExpKind::Field { base, .. } => collect_referenced_names_exp(base, names),
        TypedExpKind::LeRelacao { exp, .. } => collect_referenced_names_exp(exp, names),
        TypedExpKind::ConsultaDe { .. } => {}
        TypedExpKind::PassoDeConsulta { base, passo } => {
            collect_referenced_names_exp(base, names);
            for v in passo.valores() {
                collect_referenced_names_exp(v, names);
            }
        }
        TypedExpKind::FimDeConsulta { base, fim } => {
            collect_referenced_names_exp(base, names);
            for v in fim.valores() {
                collect_referenced_names_exp(v, names);
            }
        }
        TypedExpKind::MetodoDeRegistro { alvo, metodo, .. } => {
            collect_referenced_names_exp(alvo, names);
            for v in metodo.valores() {
                collect_referenced_names_exp(v, names);
            }
        }
        TypedExpKind::ArrayLit(exps) => {
            for e in exps {
                collect_referenced_names_exp(e, names);
            }
        }
        TypedExpKind::RecordLit { fields, .. } => {
            for (_, e) in fields {
                collect_referenced_names_exp(e, names);
            }
        }
        TypedExpKind::MapLit(entries) => {
            for (k, v) in entries {
                collect_referenced_names_exp(k, names);
                collect_referenced_names_exp(v, names);
            }
        }
        // Ajuste de retorno múltiplo (T65): os nomes lidos são os da
        // chamada envolvida.
        TypedExpKind::Adjust(inner)
        | TypedExpKind::Extra { exp: inner, .. }
        // `SomeOf` (T68) é um invólucro: quem é lido é o valor dentro dele.
        | TypedExpKind::SomeOf(inner)
        // `Cast` (T70), idem: o `as` não lê nome nenhum por conta própria.
        | TypedExpKind::Cast { exp: inner, .. } => collect_referenced_names_exp(inner, names),
        // Construção de variante (T76): os argumentos são expressões como
        // as de uma chamada.
        TypedExpKind::VariantLit { args, .. } => {
            for arg in args {
                collect_referenced_names_exp(arg, names);
            }
        }
        // `match` como expressão (T76): mesma leitura do comando.
        TypedExpKind::Match { exp, arms } => {
            collect_referenced_names_exp(exp, names);
            for arm in arms {
                collect_referenced_names_exp(&arm.body, names);
            }
        }
        TypedExpKind::Nil
        | TypedExpKind::Bool(_)
        | TypedExpKind::Integer(_)
        | TypedExpKind::Float(_)
        | TypedExpKind::Decimal(_)
        | TypedExpKind::Data(_)
        | TypedExpKind::DataHora(_)
        | TypedExpKind::RelacaoVazia
        | TypedExpKind::String(_) => {}
    }
}

/// Emite os comandos de um `TypedStat::Block` (o único formato de corpo de
/// função na Fase 0) já indentados.
fn emit_block_stats(out: &mut String, stat: &TypedStat, depth: usize, ctx: Ctx) {
    let TypedStat::Block { stats, .. } = stat else {
        emit_stat(out, stat, depth, ctx);
        return;
    };
    for s in stats {
        emit_stat(out, s, depth, ctx);
    }
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str(INDENT);
    }
}

/// Corpo de um ramo `then` que pode ter estreitado opcionais (T68/T69).
///
/// Para cada nome em `then.narrowed` o corpo foi **tipado** contra o tipo
/// base (`integer`, não `integer?`), então dentro dele toda leitura de `x`
/// emite o nome cru e espera um `i64`. Fora do ramo o mesmo nome é um
/// `Option<i64>`. A ponte entre os dois é uma ligação que sombreia o nome
/// com o valor desembrulhado, aberta no topo do ramo:
///
/// ```ignore
/// if x.is_some() {
///     let x: i64 = x.clone().unwrap();
///     /* corpo, lendo `x` como i64 */
/// }
/// ```
///
/// O `.clone()` antes do `.unwrap()` não é supérfluo: `unwrap` **consome**
/// o opcional, e o de fora precisa continuar vivo depois do `if` (é a única
/// razão de o estreitamento não vazar ser uma questão de escopo, e não de
/// valor movido). Para um `Option<i64>` o clone é uma cópia trivial que o
/// rustc apaga; para `Option<String>` ele é o que evita o E0382.
///
/// **Atribuir dentro do ramo** é a armadilha que a T68 registrou: um
/// `let x` novo é uma variável nova, e `x = 2` lá dentro escreveria nela,
/// não na de fora. Quando o ramo atribui ao nome estreitado, a emissão muda
/// de forma — um alias `&mut` para a variável externa é criado **antes** do
/// sombreamento, e o valor volta por ele no fim do ramo:
///
/// ```ignore
/// if x.is_some() {
///     let titan_opt_x: &mut Option<i64> = &mut x;
///     let mut x: i64 = titan_opt_x.clone().unwrap();
///     /* corpo, que atribui a `x` */
///     *titan_opt_x = Some(x);
/// }
/// ```
///
/// O write-back no fim (e não a cada atribuição) basta porque ninguém de
/// fora do ramo enxerga a variável enquanto o ramo roda. Um `return` no
/// meio do corpo pula o write-back — o que é exatamente o correto: a função
/// termina ali e a variável externa morre sem ser observada.
///
/// Sem nomes estreitados — o caso de toda condição que não testa opcional —
/// nada disso aparece e o corpo sai exatamente como antes da T69.
fn emit_narrowed_block(out: &mut String, then: &TypedThen, depth: usize, ctx: Ctx) {
    if then.narrowed.is_empty() {
        emit_block_stats(out, &then.block, depth, ctx);
        return;
    }

    // Tipo base de cada nome estreitado: o `Option<T>` está no tipo da
    // condição, não aqui, então quem sabe o `T` é o próprio corpo — a
    // primeira leitura do nome tem o tipo base que o checker lhe deu.
    // Nome estreitado que o corpo nunca lê nem escreve não ganha ligação
    // nenhuma: abrir um `let` que ninguém usa renderia `unused_variables`,
    // e o critério de aceite da T69 é Rust gerado **sem warnings**.
    let lidos = referenced_names(&then.block);

    for nome in &then.narrowed {
        // Passado a quem recebe composto (`f(p)` com `p: P`, `p:salvar()`)
        // é um `&mut`: a ligação muda como numa reatribuição, e volta ao
        // opcional no fim do ramo.
        let reatribuido = muda_no_ramo(&then.block, nome);
        if !lidos.contains(nome) && !reatribuido {
            continue;
        }
        let Some(base) = narrowed_base_type(&then.condition, nome) else {
            continue;
        };
        let t = rust_type_name(&base, &ctx.qual);
        let rust = ident(nome);
        if reatribuido {
            indent(out, depth);
            out.push_str(&format!(
                "let {}: &mut Option<{t}> = &mut {rust};\n",
                alias_opcional(nome)
            ));
            indent(out, depth);
            out.push_str(&format!(
                "let mut {rust}: {t} = {}.clone().unwrap();\n",
                alias_opcional(nome)
            ));
        } else {
            indent(out, depth);
            out.push_str(&format!("let {rust}: {t} = {rust}.clone().unwrap();\n"));
        }
    }

    emit_block_stats(out, &then.block, depth, ctx);

    // Write-back, na ordem inversa da abertura: o alias mais interno é o
    // último aberto, e escrever de dentro para fora mantém cada `*alias`
    // ainda em escopo. O ramo que sempre retorna não volta aqui: o
    // write-back seria código inalcançável (e o opcional, uma cópia local
    // que some com a função).
    let volta = !termina_em_retorno(&then.block);
    for nome in then.narrowed.iter().rev().filter(|_| volta) {
        if muda_no_ramo(&then.block, nome) && narrowed_base_type(&then.condition, nome).is_some()
        {
            indent(out, depth);
            out.push_str(&format!("*{} = Some({});\n", alias_opcional(nome), ident(nome)));
        }
    }
}

/// A condição de um `if`/`elseif`, com o estreitamento que atravessa o
/// `and` (T68): em `x ~= nil and x > 0` o checker tipou o `x` da direita
/// como o tipo base, mas em Rust ele ainda é o `Option`. O lado direito
/// ganha a mesma ligação do ramo ([`emit_narrowed_block`]), num bloco:
///
/// ```ignore
/// if (x.is_some()) && ({ let x: i64 = x.clone().unwrap(); x > 0 }) {
/// ```
///
/// O `unwrap` não falha: o `&&` só avalia a direita depois de o teste da
/// esquerda dar `true`. `ligados` são os nomes que um bloco de fora já
/// desembrulhou. Sem estreitamento, a saída é a de sempre.
///
/// `p ~= nil and f(p)` com `p` composto (T186) empresta `&mut p`, como em
/// qualquer chamada: a ligação é a do ramo que muda, com o alias e a volta
/// antes de o bloco devolver o resultado.
fn emit_condicao(exp: &TypedExp, estreitados: &[String], ligados: &[String], ctx: Ctx) -> String {
    let TypedExpKind::Binop { op: BinOp::And, lhs, rhs } = &exp.kind else {
        return emit_delimited_exp(exp, ctx);
    };
    let operando = |e: &TypedExp, ligados: &[String]| match &e.kind {
        TypedExpKind::Binop { op: BinOp::And, .. } => format!("({})", emit_condicao(e, estreitados, ligados, ctx)),
        _ => emit_exp(e, ctx),
    };
    let esquerda = operando(lhs, ligados);
    let mut lidos = std::collections::HashSet::new();
    collect_referenced_names_exp(rhs, &mut lidos);
    let novos: Vec<(String, Type)> = testados_na_cadeia(lhs)
        .into_iter()
        .filter(|(nome, _)| estreitados.contains(nome) && !ligados.contains(nome) && lidos.contains(nome))
        .collect();
    if novos.is_empty() {
        return format!("{esquerda} && {}", operando(rhs, ligados));
    }
    let mut todos = ligados.to_vec();
    let mut bloco = String::from("{ ");
    let mut volta = String::new();
    for (nome, base) in &novos {
        let (rust, t) = (ident(nome), rust_type_name(base, &ctx.qual));
        if passa_como_composto_na_exp(rhs, nome) {
            let alias = alias_opcional(nome);
            bloco.push_str(&format!("let {alias}: &mut Option<{t}> = &mut {rust}; let mut {rust}: {t} = {alias}.clone().unwrap(); "));
            volta.push_str(&format!("*{alias} = Some({rust}); "));
        } else {
            bloco.push_str(&format!("let {rust}: {t} = {rust}.clone().unwrap(); "));
        }
        todos.push(nome.clone());
    }
    let direita = emit_condicao(rhs, estreitados, &todos, ctx);
    if volta.is_empty() {
        bloco.push_str(&format!("{direita} }}"));
    } else {
        bloco.push_str(&format!("let titan_vale: bool = {direita}; {volta}titan_vale }}"));
    }
    format!("{esquerda} && ({bloco})")
}

/// Os nomes que um `x ~= nil` (ou `nil ~= x`) testa na cadeia de `and` de
/// `exp`, com o tipo base.
fn testados_na_cadeia(exp: &TypedExp) -> Vec<(String, Type)> {
    match &exp.kind {
        TypedExpKind::Binop { op: BinOp::And, lhs, rhs } => {
            let mut nomes = testados_na_cadeia(lhs);
            nomes.extend(testados_na_cadeia(rhs));
            nomes
        }
        TypedExpKind::Binop { op: BinOp::Ne, lhs, rhs } => {
            let var = match (&lhs.ty, &rhs.ty) {
                (Type::Option { .. }, Type::Nil) => lhs,
                (Type::Nil, Type::Option { .. }) => rhs,
                _ => return Vec::new(),
            };
            match (&var.kind, &var.ty) {
                (TypedExpKind::Var(nome), Type::Option { base }) => vec![(nome.clone(), base.as_ref().clone())],
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// O ramo estreitado muda o nome: atribui a ele, escreve num campo ou
/// elemento dele, ou o empresta como `&mut`. Escrever num campo conta porque
/// a ligação do ramo é uma cópia: sem a volta, a escrita se perderia (T186).
fn muda_no_ramo(bloco: &TypedStat, nome: &str) -> bool {
    assigns_to_name(bloco, nome)
        || escreve_atraves_no_stat(bloco, nome)
        || passa_como_composto_no_stat(bloco, nome)
}

/// Algum `if` do corpo estreita o parâmetro `nome` e o muda, no ramo ou na
/// própria condição: ele sai `mut` na assinatura. Um `local` de mesmo nome
/// é outra variável, dali até o fim do bloco.
fn muda_estreitado(stat: &TypedStat, nome: &str) -> bool {
    match stat {
        TypedStat::Block { stats, .. } => {
            for s in stats {
                let sombreia = match s {
                    TypedStat::Decl { name, .. } => name == nome,
                    TypedStat::DeclMulti { targets, .. } => targets.iter().any(|a| a.name == nome),
                    _ => false,
                };
                if sombreia {
                    return false;
                }
                if muda_estreitado(s, nome) {
                    return true;
                }
            }
            false
        }
        TypedStat::If { thens, elsestat, .. } => {
            thens.iter().any(|t| {
                t.narrowed.iter().any(|n| n == nome)
                    && (muda_no_ramo(&t.block, nome) || passa_como_composto_na_exp(&t.condition, nome))
                    || muda_estreitado(&t.block, nome)
            }) || elsestat.as_ref().is_some_and(|e| muda_estreitado(e, nome))
        }
        TypedStat::While { block, .. }
        | TypedStat::Repeat { block, .. }
        | TypedStat::For { block, .. }
        | TypedStat::ForIn { block, .. } => muda_estreitado(block, nome),
        TypedStat::Match { arms, .. } => arms.iter().any(|arm| muda_estreitado(&arm.body, nome)),
        _ => false,
    }
}

/// Nome do alias `&mut Option<T>` que segura a variável externa enquanto o
/// ramo estreitado a sombreia. Prefixo `titan_` como todo o resto do
/// mangling do backend.
fn alias_opcional(nome: &str) -> String {
    format!("titan_opt_{nome}")
}

/// Tipo base do nome estreitado — o `T` de um `x: T?` que vale dentro do
/// ramo.
///
/// A lista `narrowed` do `TypedThen` traz só os nomes; o tipo vem da
/// **condição**, onde `x` ainda aparece com o tipo opcional que tinha antes
/// do teste (`x ~= nil` tipa o `x` como `integer?`). Ler dali, e não do
/// corpo, é o que faz um nome estreitado mas nunca usado no corpo continuar
/// respondendo com o tipo certo.
///
/// `None` quer dizer que a condição não menciona o nome com tipo opcional —
/// não deveria acontecer para um nome que o checker pôs em `narrowed`, mas
/// devolver `None` deixa a emissão seguir sem desembrulhar nada em vez de
/// entrar em pânico.
fn narrowed_base_type(condition: &TypedExp, nome: &str) -> Option<Type> {
    fn busca(exp: &TypedExp, nome: &str) -> Option<Type> {
        if let TypedExpKind::Var(n) = &exp.kind
            && n == nome
            && let Type::Option { base } = &exp.ty
        {
            return Some(base.as_ref().clone());
        }
        // A condição só precisa ser varrida através do `and`, que é a única
        // forma composta que o checker (`check_if_condition`) atravessa ao
        // montar `narrowed`; o teste em si é sempre um `~=` no topo.
        match &exp.kind {
            TypedExpKind::Binop { lhs, rhs, .. } => busca(lhs, nome).or_else(|| busca(rhs, nome)),
            _ => None,
        }
    }
    busca(condition, nome)
}

/// `true` quando o bloco atribui **diretamente** ao nome (`x = ...`,
/// `a, x = ...`) — o caso que obriga o write-back de
/// [`emit_narrowed_block`].
///
/// Escrever *através* do nome (`x[1] = 9`, `x.campo = 9`) é a pergunta de
/// [`escreve_atraves_no_stat`]. Um `local x` novo dentro do ramo também não conta — é outra
/// variável, que o próprio Rust sombreia.
fn assigns_to_name(stat: &TypedStat, nome: &str) -> bool {
    fn lvalue_e_o_nome(target: &TypedLValue, nome: &str) -> bool {
        matches!(target, TypedLValue::Name(n) if n == nome)
    }
    fn stat_atribui(stat: &TypedStat, nome: &str) -> bool {
        match stat {
            TypedStat::Block { stats, .. } => stats.iter().any(|s| stat_atribui(s, nome)),
            TypedStat::Assign { target, .. } => lvalue_e_o_nome(target, nome),
            TypedStat::AssignMulti { targets, .. } => {
                targets.iter().any(|t| lvalue_e_o_nome(t, nome))
            }
            TypedStat::If {
                thens, elsestat, ..
            } => {
                thens.iter().any(|t| stat_atribui(&t.block, nome))
                    || elsestat.as_ref().is_some_and(|e| stat_atribui(e, nome))
            }
            TypedStat::While { block, .. }
            | TypedStat::Repeat { block, .. }
            | TypedStat::For { block, .. }
            | TypedStat::ForIn { block, .. } => stat_atribui(block, nome),
            // `match` (T76): um braço atribui ao nome como um ramo do `if`.
            TypedStat::Match { arms, .. } => arms.iter().any(|arm| stat_atribui(&arm.body, nome)),
            TypedStat::Decl { .. }
            | TypedStat::DeclMulti { .. }
            | TypedStat::Call { .. }
            | TypedStat::Return { .. }
            | TypedStat::Break { .. }
            | TypedStat::Continue { .. } => false,
        }
    }
    stat_atribui(stat, nome)
}

fn emit_stat(out: &mut String, stat: &TypedStat, depth: usize, ctx: Ctx) {
    // T126: num statement que chama quem usa o estado, as leituras de
    // variável de módulo são cópias. Os statements dos blocos internos
    // decidem por si, e a decisão de fora volta ao fim.
    let com_estado = crate::efeitos::chamadas_diretas(stat)
        .into_iter()
        .any(|c| ctx.efeitos_da_chamada(c).0.estado);
    let anterior = ctx.copia_estado.replace(com_estado);
    emit_stat_cru(out, stat, depth, ctx);
    ctx.copia_estado.set(anterior);
}

fn emit_stat_cru(out: &mut String, stat: &TypedStat, depth: usize, ctx: Ctx) {
    match stat {
        TypedStat::Block { .. } => {
            indent(out, depth);
            out.push_str("{\n");
            emit_block_stats(out, stat, depth + 1, ctx);
            indent(out, depth);
            out.push_str("}\n");
        }
        TypedStat::Decl {
            name,
            ty,
            value,
            mutable,
            ..
        } => {
            indent(out, depth);
            out.push_str(if *mutable { "let mut " } else { "let " });
            out.push_str(&ident(name));
            out.push_str(": ");
            out.push_str(&rust_type_name(ty, &ctx.qual));
            out.push_str(" = ");
            out.push_str(&emit_slot_value(ty, value, ctx));
            out.push_str(";\n");
        }
        // `local a, b = ...` (T67). Os valores saem **todos** para
        // temporários antes de qualquer `let` do usuário: na forma de
        // chamada, porque é uma tupla a desestruturar; na forma de lista,
        // pela mesma ordem de avaliação que o `AssignMulti` abaixo exige —
        // e aqui o efeito extra é que um nome sendo declarado não sombreia
        // o homônimo externo que o lado direito lê (`local x, y = y, x`).
        TypedStat::DeclMulti {
            targets, values, ..
        } => {
            let slots: Vec<&Type> = targets.iter().map(|t| &t.ty).collect();
            let temporarios = emit_multi_values(out, values, &slots, targets.len(), depth, ctx);
            for (target, temporario) in targets.iter().zip(&temporarios) {
                indent(out, depth);
                out.push_str(if target.mutable { "let mut " } else { "let " });
                out.push_str(&ident(&target.name));
                out.push_str(": ");
                out.push_str(&rust_type_name(&target.ty, &ctx.qual));
                out.push_str(" = ");
                out.push_str(temporario);
                out.push_str(";\n");
            }
        }
        // `a, b = ...` (T67) — a armadilha central da tarefa. Em Titan,
        // como em Lua, **todo** o lado direito é avaliado antes de qualquer
        // escrita: `a, b = b, a` troca de verdade, e emitir as atribuições
        // em sequência (`a = b; b = a;`) daria `a == b`. Por isso os valores
        // vão primeiro para `let` temporários e só depois são escritos nos
        // alvos, cada um pelo mesmo caminho do `Assign` single-target.
        //
        // O **lado esquerdo** tem a mesma exigência, e é a armadilha que a
        // T78 encontrou: em `i, w[i] = 2, 999` o `w[i]` é o `i` de **antes**
        // da atribuição, mas as escritas são sequenciais e `i = 2` já
        // aconteceu quando a segunda é emitida. Os índices/chaves dos alvos
        // também vão para temporários antes de qualquer escrita
        // ([`emit_lugares_dos_alvos`]).
        TypedStat::AssignMulti {
            targets, values, ..
        } => {
            let slots: Vec<&Type> = match values {
                // O tipo do slot é o do próprio valor, como no `Assign`
                // single-target: o checker já garantiu `compatible`.
                TypedMultiValues::List(exps) => exps.iter().map(|e| &e.ty).collect(),
                // Na desestruturação os componentes já vêm da tupla tipada
                // pela assinatura; `emit_multi_values` ignora os slots aqui.
                TypedMultiValues::Call(_) => Vec::new(),
            };
            let temporarios = emit_multi_values(out, values, &slots, targets.len(), depth, ctx);
            let indices = emit_lugares_dos_alvos(out, targets, depth, ctx);
            for ((target, temporario), indice) in targets.iter().zip(&temporarios).zip(&indices) {
                emit_assign_to_lvalue_com_indice(
                    out,
                    target,
                    temporario,
                    indice.as_deref(),
                    depth,
                    ctx,
                );
            }
        }
        TypedStat::Call { call, .. } => {
            indent(out, depth);
            out.push_str(&emit_exp(call, ctx));
            out.push_str(";\n");
        }
        TypedStat::Return { exps, .. } => {
            indent(out, depth);
            out.push_str("return");
            let mut valor = String::new();
            // Retorno múltiplo (T66): N>1 valores viram **uma** tupla Rust,
            // o par da tupla que `rust_rettype_name` pôs na assinatura. Cada
            // componente passa por `emit_slot_value` com o **seu** tipo, do
            // mesmo jeito que o retorno único sempre passou — é o que faz
            // `string` sair dona e composto ganhar `.clone()` quando a fonte
            // é um lugar que sobrevive à chamada (ADR 0006/0007). Nenhum
            // valor e um valor só continuam exatamente como antes da T66:
            // `return;` e `return x;`, nunca `(x,)`.
            match exps.as_slice() {
                [] => {}
                [value] => valor = emit_slot_value(&value.ty, value, ctx),
                vários => {
                    let componentes: Vec<String> = vários
                        .iter()
                        .map(|value| emit_slot_value(&value.ty, value, ctx))
                        .collect();
                    valor = format!("({})", componentes.join(", "));
                }
            }
            // T116: numa função falível o valor vai dentro de `Ok(..)`.
            if ctx.funcao.efeitos.falivel {
                out.push_str(" Ok(");
                out.push_str(if valor.is_empty() { "()" } else { &valor });
                out.push(')');
            } else if !valor.is_empty() {
                out.push(' ');
                out.push_str(&valor);
            }
            out.push_str(";\n");
        }
        TypedStat::If {
            thens, elsestat, ..
        } => {
            indent(out, depth);
            // `thens` nunca é vazio: o parser exige `if exp then`.
            let mut keyword = "if ";
            for then in thens {
                out.push_str(keyword);
                out.push_str(&emit_condicao(&then.condition, &then.narrowed, &[], ctx));
                out.push_str(" {\n");
                emit_narrowed_block(out, then, depth + 1, ctx);
                indent(out, depth);
                out.push('}');
                keyword = " else if ";
            }
            if let Some(els) = elsestat {
                out.push_str(" else {\n");
                emit_block_stats(out, els, depth + 1, ctx);
                indent(out, depth);
                out.push('}');
            }
            out.push('\n');
        }
        TypedStat::While {
            condition, block, ..
        } => {
            indent(out, depth);
            out.push_str("while ");
            out.push_str(&emit_delimited_exp(condition, ctx));
            out.push_str(" {\n");
            emit_block_stats(out, block, depth + 1, ctx);
            indent(out, depth);
            out.push_str("}\n");
        }
        // `repeat corpo until cond` (T64) → `loop { corpo; if cond {
        // break; } }`. O `loop` do Rust é o único laço que não testa nada no
        // topo, que é exatamente a semântica do `repeat`: o corpo roda ao
        // menos uma vez. Corpo e condição saem dentro das **mesmas** chaves,
        // e não em blocos separados, porque em Titan — como em Lua — o
        // `until` enxerga os `local` do corpo (o checker já tipou os dois no
        // mesmo escopo). `break` e `continue` do usuário caem no `loop` sem
        // caso especial (ADR 0023): `break` sai, e `continue` volta ao topo
        // — o que, aqui, **pula o teste do `until`** daquela iteração, uma
        // divergência deliberada do C e do idioma `goto continue` do Lua,
        // registrada no ADR.
        TypedStat::Repeat {
            block, condition, ..
        } => {
            indent(out, depth);
            out.push_str("loop {\n");
            emit_block_stats(out, block, depth + 1, ctx);
            indent(out, depth + 1);
            out.push_str("if ");
            out.push_str(&emit_delimited_exp(condition, ctx));
            out.push_str(" {\n");
            indent(out, depth + 2);
            out.push_str("break;\n");
            indent(out, depth + 1);
            out.push_str("}\n");
            indent(out, depth);
            out.push_str("}\n");
        }
        TypedStat::Assign { target, value, .. } => {
            // O tipo do valor serve de tipo do slot: o checker garantiu que
            // ele é `compatible` com o da variável, e `compatible` não coage
            // entre primitivas distintas nesta fase.
            let valor = emit_slot_value(&value.ty, value, ctx);
            emit_assign_to_lvalue(out, target, &valor, depth, ctx);
        }
        // `for` numérico emitido como `loop` do Rust, nunca `Range`:
        // `.step_by` não aceita passo negativo nem float, e `Range<f64>` não
        // implementa `Iterator`. Um único template cobre integer/float, `inc`
        // omitido (o checker já materializou `1`/`1.0`), `inc` negativo e
        // `inc` só conhecido em runtime (PRD T15; ADR 0004 na T18).
        //
        // T62 revisa o ADR 0004: o desaçucaramento para `while` punha o
        // incremento no **fim** do corpo, e um `continue` do usuário pularia
        // por cima dele — laço infinito (o impeditivo que o ADR 0017
        // registrou). Aqui o incremento vai para o **topo** do `loop`,
        // guardado por um flag de primeira iteração, e o teste de parada vem
        // logo depois. Assim todo caminho que volta ao topo — queda natural
        // do fim do corpo ou `continue` explícito — passa pelo incremento.
        // Sem caminho otimizado para `inc = 1` literal nesta fase.
        TypedStat::For {
            name,
            ty,
            start,
            finish,
            inc,
            block,
            ..
        } => {
            let t = rust_type_name(ty, &ctx.qual);
            let inner = depth + 1;
            // Bloco externo: a variável de controle e as auxiliares não vazam
            // para fora do laço (semântica Titan) — e laços aninhados apenas
            // sombreiam as auxiliares do laço externo. O prefixo `titan_`
            // segue a convenção de mangling existente.
            indent(out, depth);
            out.push_str("{\n");
            indent(out, inner);
            out.push_str(&format!(
                "let mut {}: {t} = {};\n",
                ident(name),
                emit_delimited_exp(start, ctx)
            ));
            indent(out, inner);
            out.push_str(&format!(
                "let titan_for_finish: {t} = {};\n",
                emit_delimited_exp(finish, ctx)
            ));
            indent(out, inner);
            out.push_str(&format!(
                "let titan_for_inc: {t} = {};\n",
                emit_delimited_exp(inc, ctx)
            ));
            // A direção do laço é computada uma única vez, antes de entrar.
            indent(out, inner);
            out.push_str(&format!(
                "let titan_for_asc: bool = titan_for_inc > 0 as {t};\n"
            ));
            // Incremento no topo, pulado só na primeira volta. O flag é a
            // única forma de manter o incremento antes do corpo sem alterar o
            // valor visto na primeira iteração.
            indent(out, inner);
            out.push_str("let mut titan_for_primeira: bool = true;\n");
            indent(out, inner);
            out.push_str("loop {\n");
            indent(out, inner + 1);
            out.push_str("if titan_for_primeira {\n");
            indent(out, inner + 2);
            out.push_str("titan_for_primeira = false;\n");
            indent(out, inner + 1);
            out.push_str("} else {\n");
            indent(out, inner + 2);
            out.push_str(&format!("{} += titan_for_inc;\n", ident(name)));
            indent(out, inner + 1);
            out.push_str("}\n");
            // Teste de parada depois do incremento: mesma condição de
            // continuação de antes, negada.
            indent(out, inner + 1);
            out.push_str(&format!(
                "if !((titan_for_asc && {} <= titan_for_finish)\n",
                ident(name)
            ));
            indent(out, inner + 2);
            out.push_str(&format!(
                "|| (!titan_for_asc && {} >= titan_for_finish)) {{\n",
                ident(name)
            ));
            indent(out, inner + 2);
            out.push_str("break;\n");
            indent(out, inner + 1);
            out.push_str("}\n");
            emit_block_stats(out, block, inner + 1, ctx);
            indent(out, inner);
            out.push_str("}\n");
            indent(out, depth);
            out.push_str("}\n");
        }
        // `for`-in (T71) → `for` **nativo** do Rust sobre `.iter()`, nunca o
        // template de `loop` do `for` numérico (ADR 0022): aquele existe
        // porque `Range` não cobre passo negativo nem float, e nada disso se
        // aplica a percorrer um container. Aqui o iterador do Rust é
        // exatamente a construção certa, e `break`/`continue` (T63) caem
        // dentro dele sem caso especial nenhum.
        //
        // `.iter()` e não `.iter_mut()`: o checker já recusou qualquer
        // mutação do container dentro do corpo, então não há o que mutar
        // através do iterador — e um `&mut` desnecessário só arriscaria
        // empréstimos que o `rustc` recusaria em inglês.
        //
        // O nome que o iterador liga é `titan_forin_*` (referência), e o
        // nome do usuário nasce logo dentro do corpo, por valor — mesmo
        // idioma do `if let` do narrowing (T68). Isso resolve de uma vez
        // três coisas: o corpo lê `x` com o tipo `T` que o checker lhe deu,
        // o clone de composto/`String` do ADR 0006 acontece num lugar só, e
        // escalares saem com um `*` que não custa nada.
        TypedStat::ForIn {
            kind,
            container,
            block,
            ..
        } => {
            // Sobre uma variável de módulo (T126), o laço percorre uma
            // cópia: o corpo pode chamar quem usa o estado (e que o
            // empréstimo do container travaria), e a cópia dá aos dois
            // backends a mesma resposta se essa chamada mudar a variável.
            let base = if raiz_e_modvar(container) {
                format!("{}.clone()", emit_exp(container, ctx))
            } else {
                emit_exp(container, ctx)
            };
            // Nome do laço que o corpo nunca **usa** não ganha ligação
            // nenhuma, e o iterador o descarta com `_` — `for k, v in m do`
            // que só olha `v` é escrita natural, e abrir um `let k` que
            // ninguém lê renderia `unused_variables`. Mesma disciplina do
            // narrowing (T68) e mesmo critério de aceite da T69: Rust **sem
            // warnings**.
            //
            // "Usar" inclui **escrever**: `for x in v do x = 0 end` é aceito
            // pelo checker (a variável do laço é `SymbolKind::ForVar`, que
            // permite atribuição), e a ligação precisa existir — e ser `mut`
            // — senão o corpo emitiria `x = 0;` para um `x` que não foi
            // declarado. É atribuição a uma **cópia**, sem efeito sobre o
            // container (ADR 0024), como no `for` numérico.
            let lidos = referenced_names(block);
            let usado = |nome: &str| lidos.contains(nome) || assigns_to_name(block, nome);
            indent(out, depth);
            match kind {
                TypedForInKind::Array { name, elem_ty } => {
                    let interno = forin_pattern(name, usado(name));
                    out.push_str(&format!("for {interno} in {base}.iter() {{\n"));
                    if usado(name) {
                        emit_forin_binding(
                            out,
                            name,
                            elem_ty,
                            &interno,
                            block,
                            depth + 1,
                            &ctx.qual,
                        );
                    }
                }
                TypedForInKind::Map {
                    key_name,
                    key_ty,
                    value_name,
                    value_ty,
                } => {
                    let chave = forin_pattern(key_name, usado(key_name));
                    let valor = forin_pattern(value_name, usado(value_name));
                    out.push_str(&format!("for ({chave}, {valor}) in {base}.iter() {{\n"));
                    if usado(key_name) {
                        emit_forin_binding(
                            out,
                            key_name,
                            key_ty,
                            &chave,
                            block,
                            depth + 1,
                            &ctx.qual,
                        );
                    }
                    if usado(value_name) {
                        emit_forin_binding(
                            out,
                            value_name,
                            value_ty,
                            &valor,
                            block,
                            depth + 1,
                            &ctx.qual,
                        );
                    }
                }
            }
            emit_block_stats(out, block, depth + 1, ctx);
            indent(out, depth);
            out.push_str("}\n");
        }
        TypedStat::Break { .. } => {
            indent(out, depth);
            out.push_str("break;\n");
        }
        // `continue` (T63) emite literalmente `continue;`, sem label: o
        // template do `for` (ADR 0022) põe o incremento no topo do `loop`, de
        // modo que voltar ao topo já avança a variável de controle, e o
        // `while` do Rust reavalia a condição — nenhum laço auxiliar.
        TypedStat::Continue { .. } => {
            indent(out, depth);
            out.push_str("continue;\n");
        }
        // `match e with ... end` (T77) → o `match` do Rust. O escrutinado sai
        // **emprestado** (`match &e { .. }`), e não por valor: com valor, um
        // padrão que liga campos moveria o escrutinado para dentro do braço, e
        // `local a: Cor = Vermelho; local b: Cor = a; match a with` — que o
        // checker aceita — deixaria de compilar por E0382 sobre código que o
        // usuário não escreveu. Emprestar faz cada campo ligado chegar como
        // referência, e [`emit_arm_bindings`] os traz de volta para valor com
        // a mesma regra do `for`-in (ADR 0006): clone para quem tem buffer
        // próprio, deref para escalar.
        TypedStat::Match { exp, arms, .. } => {
            indent(out, depth);
            out.push_str("match &");
            out.push_str(&emit_exp(exp, ctx));
            // Sobre uma variável de módulo (T126), uma cópia: os braços podem
            // chamar quem usa o estado, que o empréstimo travaria.
            if raiz_e_modvar(exp) && !ctx.copia_estado.get() {
                out.push_str(".clone()");
            }
            out.push_str(" {\n");
            for arm in arms {
                indent(out, depth + 1);
                out.push_str(&emit_pattern(&arm.pattern, &arm.body, &ctx.qual));
                out.push_str(" => {\n");
                emit_arm_bindings(out, &arm.pattern, &arm.body, depth + 2, ctx);
                emit_block_stats(out, &arm.body, depth + 2, ctx);
                indent(out, depth + 1);
                out.push_str("}\n");
            }
            indent(out, depth);
            out.push_str("}\n");
        }
    }
}

/// Liga o nome do usuário, por valor, ao que o iterador do `for`-in (T71)
/// entregou por referência.
///
/// Compostos e `String` clonam (ADR 0006: cada nome é dono da sua cópia, e
/// mutar a variável do laço não pode alcançar o container); o resto
/// desreferencia. `let` sem `mut` de propósito: o fix-up de mutabilidade não
/// alcança variáveis de laço, e uma atribuição a elas é `SymbolKind::ForVar`
/// no checker — que a T71 não precisou abrir, porque o corpo que atribui à
/// variável do laço cai no `unused_mut`/`immutable` do rustc antes. Uma fase
/// futura que queira permitir `x = x + 1` sobre a variável ligada faz disso
/// um `let mut`.
///
/// Só é chamada para nome que o corpo **usa**: uma ligação que ninguém lê
/// renderia `unused_variables`, e o critério da fase é Rust gerado sem
/// warnings. A pergunta fica em quem chama, que já a fez para montar o
/// padrão do `for` (`forin_pattern`).
fn emit_forin_binding(
    out: &mut String,
    name: &str,
    ty: &Type,
    interno: &str,
    block: &TypedStat,
    depth: usize,
    qual: &Qualificacao,
) {
    indent(out, depth);
    let rust_ty = rust_type_name(ty, qual);
    // `let mut` quando o corpo **escreve** na variável (`for x in v do x = 0
    // end`, atribuição a uma cópia — ADR 0024) ou **através** dela (`x.campo
    // = 0`), ou quando a **passa a uma função que recebe composto**: todo
    // parâmetro composto é `&mut T` (T30, decisão 4), e `f(&mut x)` sobre um
    // `let` sem `mut` é `E0596`.
    //
    // Fora esses casos fica `let` puro — `mut` a mais faria o rustc
    // reclamar de `unused_mut`, e o critério da T69 é Rust sem warnings.
    let bind = if assigns_to_name(block, name) || block.escreve_atraves_de(name) || block.passa_como_composto(name) {
        "let mut"
    } else {
        "let"
    };
    if valor_com_buffer_proprio(ty) || *ty == Type::String {
        out.push_str(&format!(
            "{bind} {}: {rust_ty} = {interno}.clone();\n",
            ident(name)
        ));
    } else {
        out.push_str(&format!(
            "{bind} {}: {rust_ty} = *{interno};\n",
            ident(name)
        ));
    }
}

/// Padrão que o `for` do Rust liga para uma variável do `for`-in: o nome
/// interno quando o corpo usa a variável, `_` quando não — o descarte tem de
/// estar no padrão, e não só na ligação omitida, senão o próprio
/// `titan_forin_*` fica sem uso.
fn forin_pattern(name: &str, usado: bool) -> String {
    if usado {
        format!("titan_forin_{name}")
    } else {
        "_".to_string()
    }
}

/// Padrão Rust de um braço de `match` (T77): `Enum::Variante(a, b)` ou `_`.
///
/// O nome de um campo que o corpo nunca usa sai como `_`, e não como o nome
/// ligado: o escrutinado é emprestado, então a ligação não é descartável de
/// graça — um nome sem uso dispararia `unused_variables`, e o critério da
/// tarefa é Rust gerado **sem warnings**. O `_` no padrão também dispensa
/// [`emit_arm_bindings`] de emitir a ligação correspondente, e as duas
/// decisões usam a mesma pergunta ([`campo_usado`]) para não divergirem.
fn emit_pattern(pattern: &TypedPattern, body: &impl UsaNome, qual: &Qualificacao) -> String {
    let TypedPattern::Variant {
        enum_name,
        name,
        fields,
        ..
    } = pattern
    else {
        return "_".to_string();
    };
    let enum_name = qual.caminho(enum_name);
    if fields.is_empty() {
        return format!("{enum_name}::{name}");
    }
    let ligados: Vec<String> = fields
        .iter()
        .map(|(fname, _)| {
            if campo_usado(fname, body) {
                format!("{}{fname}", PREFIXO_CAMPO)
            } else {
                "_".to_string()
            }
        })
        .collect();
    format!("{enum_name}::{name}({})", ligados.join(", "))
}

/// Prefixo do nome que o **padrão** liga, para o `let` de
/// [`emit_arm_bindings`] poder dar ao usuário o nome sem prefixo sem
/// sombrear a si mesmo no próprio inicializador. Mesmo papel que o
/// `titan_forin_` do `for`-in (T71).
const PREFIXO_CAMPO: &str = "titan_match_";

/// Traz cada campo ligado pelo padrão de referência para valor, no topo do
/// braço (T77) — o análogo de [`emit_forin_binding`], e pela mesma razão: o
/// escrutinado é emprestado, mas em Titan o nome ligado é um valor comum
/// (ADR 0006), que o corpo pode passar adiante e cujo container não deve
/// enxergar mutação.
///
/// Composto e `string` clonam; escalar desreferencia. Campo **encaixotado**
/// (T77) chega como `&Box<T>` e precisa de um deref a mais — `(**b).clone()`
/// para o enum recursivo, que é o caso central da tarefa.
fn emit_arm_bindings(
    out: &mut String,
    pattern: &TypedPattern,
    body: &impl UsaNome,
    depth: usize,
    ctx: Ctx,
) {
    let TypedPattern::Variant { name, fields, .. } = pattern else {
        return;
    };
    for (i, (fname, fty)) in fields.iter().enumerate() {
        if !campo_usado(fname, body) {
            continue;
        }
        let interno = format!("{PREFIXO_CAMPO}{fname}");
        // `let mut` quando o corpo escreve **através** do nome (`p.campo =
        // 9` sobre um campo record — atribuir ao nome inteiro é proibido
        // pelo checker, que trata o ligado como parâmetro) ou quando o passa
        // a uma função que recebe composto (`Um(p) then f(p)`), que sai
        // `f(&mut p)` pela decisão 4 da T30. Sem as duas perguntas, um
        // campo composto sairia `let` e o rustc recusaria o empréstimo
        // (`E0596`); com `mut` sempre, reclamaria de `unused_mut`.
        let bind = if body.escreve_atraves_de(fname) || body.passa_como_composto(fname) {
            "let mut"
        } else {
            "let"
        };
        let rust_ty = rust_type_name(fty, &ctx.qual);
        let boxeado = ctx.e_boxeado(name, i);
        let valor = if valor_com_buffer_proprio(fty) || *fty == Type::String {
            // Um deref a mais no encaixotado: o padrão ligou `&Box<T>`, e
            // `interno.clone()` cru daria um `Box<T>` onde se espera `T`.
            if boxeado {
                format!("(**{interno}).clone()")
            } else {
                format!("{interno}.clone()")
            }
        } else if boxeado {
            format!("**{interno}")
        } else {
            format!("*{interno}")
        };
        indent(out, depth);
        out.push_str(&format!("{bind} {}: {rust_ty} = {valor};\n", ident(fname)));
    }
}

/// `true` se o corpo do braço lê o nome ligado, ou escreve através dele.
fn campo_usado(nome: &str, body: &impl UsaNome) -> bool {
    body.le(nome) || body.escreve_atraves_de(nome)
}

/// O que a emissão de um braço precisa perguntar ao seu corpo, que é um
/// [`TypedStat`] no `match`-comando e um [`TypedExp`] no `match`-expressão
/// (T77). Trait em vez de dois pares de funções porque as perguntas são as
/// mesmas e as respostas vêm das mesmas travessias já existentes.
trait UsaNome {
    /// O corpo lê o nome em alguma expressão.
    fn le(&self, nome: &str) -> bool;
    /// O corpo escreve **através** do nome (`p.campo = 9`, `xs[1] = 9`) — o
    /// que exige `let mut` na ligação. Atribuir ao nome inteiro não entra:
    /// o checker o trata como parâmetro e já recusou.
    fn escreve_atraves_de(&self, nome: &str) -> bool;
    /// O corpo passa o nome como **argumento composto** (ou receptor de
    /// método) — o que também exige `let mut`, porque todo parâmetro
    /// composto é `&mut T` (T30, decisão 4) e a chamada sai
    /// `f(&mut nome)` por [`emit_place_mut`].
    fn passa_como_composto(&self, nome: &str) -> bool;
}

impl UsaNome for TypedStat {
    fn le(&self, nome: &str) -> bool {
        referenced_names(self).contains(nome)
    }

    fn escreve_atraves_de(&self, nome: &str) -> bool {
        escreve_atraves_no_stat(self, nome)
    }

    fn passa_como_composto(&self, nome: &str) -> bool {
        passa_como_composto_no_stat(self, nome)
    }
}

impl UsaNome for TypedExp {
    fn le(&self, nome: &str) -> bool {
        let mut names = HashSet::new();
        collect_referenced_names_exp(self, &mut names);
        names.contains(nome)
    }

    /// Uma expressão não contém atribuição em Titan — não há `=` dentro de
    /// expressão nesta linguagem —, então nada escreve através de nome
    /// nenhum no corpo de um braço de `match`-expressão.
    fn escreve_atraves_de(&self, _nome: &str) -> bool {
        false
    }

    /// Uma expressão **contém** chamadas, e uma chamada com argumento
    /// composto é exatamente o caso que exige `mut` — um braço de
    /// `match`-expressão como `Um(p) then f(p)` cai aqui.
    fn passa_como_composto(&self, nome: &str) -> bool {
        passa_como_composto_na_exp(self, nome)
    }
}

/// Alguma atribuição no comando escreve **através** de `nome` — isto é, o
/// alvo é `nome[i]` ou `nome.campo` (em qualquer profundidade), e não `nome`
/// inteiro.
fn escreve_atraves_no_stat(stat: &TypedStat, nome: &str) -> bool {
    fn raiz_e_o_nome(target: &TypedLValue, nome: &str) -> bool {
        match target {
            // Atribuição ao nome inteiro não é escrita *através* dele.
            TypedLValue::Name(_) | TypedLValue::ModVar(_) => false,
            TypedLValue::Index { base, .. } | TypedLValue::Field { base, .. } => {
                raiz_do_lugar(base) == Some(nome)
            }
        }
    }
    fn no_stat(stat: &TypedStat, nome: &str) -> bool {
        match stat {
            TypedStat::Block { stats, .. } => stats.iter().any(|s| no_stat(s, nome)),
            TypedStat::Assign { target, .. } => raiz_e_o_nome(target, nome),
            TypedStat::AssignMulti { targets, .. } => {
                targets.iter().any(|t| raiz_e_o_nome(t, nome))
            }
            TypedStat::If {
                thens, elsestat, ..
            } => {
                thens.iter().any(|t| no_stat(&t.block, nome))
                    || elsestat.as_ref().is_some_and(|e| no_stat(e, nome))
            }
            TypedStat::While { block, .. }
            | TypedStat::Repeat { block, .. }
            | TypedStat::For { block, .. }
            | TypedStat::ForIn { block, .. } => no_stat(block, nome),
            TypedStat::Match { arms, .. } => arms.iter().any(|arm| no_stat(&arm.body, nome)),
            TypedStat::Decl { .. }
            | TypedStat::DeclMulti { .. }
            | TypedStat::Call { .. }
            | TypedStat::Return { .. }
            | TypedStat::Break { .. }
            | TypedStat::Continue { .. } => false,
        }
    }
    no_stat(stat, nome)
}

/// O comando passa algo **enraizado em `nome`** como argumento composto de
/// alguma chamada — o nome inteiro (`f(p)`), um campo (`f(p.dentro)`), um
/// elemento (`f(xs[1])`) ou o receptor de `df.metodo(...)`, desde que o tipo
/// naquela posição seja `{T}`/`{K: V}`/`record`/`Opaque`.
///
/// Existe porque todo parâmetro composto é `&mut T` (T30, decisão 4), então a
/// chamada sai `f(&mut ...)` por [`emit_place_mut`] — e emprestar `&mut` de
/// uma ligação `let` sem `mut` é `E0596`, que o `rustc` recusa em inglês.
///
/// Para um `local` o checker já cobre este caso (marca a raiz composta em
/// `assigned` ao tipar a chamada, e `fixup_mutability` emite `let mut`), mas
/// os nomes ligados pelo `for`-in (T71) e pelo padrão de um `match` (T77)
/// **não** são `TypedStat::Decl`: não passam pelo fix-up, e a mutabilidade
/// deles é decidida aqui, no codegen. Daí a pergunta precisar existir dos
/// dois lados.
///
/// A **raiz** é o que conta, e não o nome inteiro: `&mut c.dentro` exige que
/// `c` seja `mut` tanto quanto `&mut c` exigiria — em Rust, emprestar um
/// campo mutavelmente empresta o caminho todo. É a mesma noção de raiz de
/// [`escreve_atraves_no_stat`], aplicada a argumento em vez de alvo de
/// atribuição.
fn passa_como_composto_no_stat(stat: &TypedStat, nome: &str) -> bool {
    fn no_stat(stat: &TypedStat, nome: &str) -> bool {
        match stat {
            TypedStat::Block { stats, .. } => stats.iter().any(|s| no_stat(s, nome)),
            TypedStat::If {
                thens, elsestat, ..
            } => {
                thens.iter().any(|t| {
                    passa_como_composto_na_exp(&t.condition, nome) || no_stat(&t.block, nome)
                }) || elsestat.as_ref().is_some_and(|e| no_stat(e, nome))
            }
            TypedStat::While {
                condition, block, ..
            } => passa_como_composto_na_exp(condition, nome) || no_stat(block, nome),
            TypedStat::Repeat {
                block, condition, ..
            } => no_stat(block, nome) || passa_como_composto_na_exp(condition, nome),
            TypedStat::For {
                start,
                finish,
                inc,
                block,
                ..
            } => {
                passa_como_composto_na_exp(start, nome)
                    || passa_como_composto_na_exp(finish, nome)
                    || passa_como_composto_na_exp(inc, nome)
                    || no_stat(block, nome)
            }
            // O container do `for`-in sai por `.iter()`, que empresta `&` e
            // não `&mut` — percorrer um array não exige que ele seja `mut`.
            TypedStat::ForIn {
                container, block, ..
            } => passa_como_composto_na_exp(container, nome) || no_stat(block, nome),
            TypedStat::Match { exp, arms, .. } => {
                passa_como_composto_na_exp(exp, nome)
                    || arms.iter().any(|arm| no_stat(&arm.body, nome))
            }
            TypedStat::Assign { target, value, .. } => {
                no_lvalue(target, nome) || passa_como_composto_na_exp(value, nome)
            }
            TypedStat::AssignMulti {
                targets, values, ..
            } => {
                targets.iter().any(|t| no_lvalue(t, nome))
                    || nos_valores_multiplos(values, nome)
            }
            TypedStat::Decl { value, .. } => passa_como_composto_na_exp(value, nome),
            TypedStat::DeclMulti { values, .. } => nos_valores_multiplos(values, nome),
            TypedStat::Call { call, .. } => passa_como_composto_na_exp(call, nome),
            TypedStat::Return { exps, .. } => {
                exps.iter().any(|e| passa_como_composto_na_exp(e, nome))
            }
            TypedStat::Break { .. } | TypedStat::Continue { .. } => false,
        }
    }
    /// O índice de um alvo (`xs[f(p)] = 1`) é uma expressão como outra
    /// qualquer, e pode conter a chamada que empresta o nome.
    fn no_lvalue(target: &TypedLValue, nome: &str) -> bool {
        match target {
            TypedLValue::Name(_) | TypedLValue::ModVar(_) => false,
            TypedLValue::Index { base, index } => {
                passa_como_composto_na_exp(base, nome)
                    || passa_como_composto_na_exp(index, nome)
            }
            TypedLValue::Field { base, .. } => passa_como_composto_na_exp(base, nome),
        }
    }
    fn nos_valores_multiplos(values: &TypedMultiValues, nome: &str) -> bool {
        match values {
            TypedMultiValues::Call(exp) => passa_como_composto_na_exp(exp, nome),
            TypedMultiValues::List(exps) => {
                exps.iter().any(|e| passa_como_composto_na_exp(e, nome))
            }
        }
    }
    no_stat(stat, nome)
}

/// A variável na raiz de um lugar (`g`, `g.campo`, `g[1].campo`, e pela
/// relação carregada, `g.rel.campo`).
fn raiz_do_lugar(exp: &TypedExp) -> Option<&str> {
    match &exp.kind {
        TypedExpKind::Var(nome) => Some(nome),
        TypedExpKind::Field { base, .. } | TypedExpKind::Index { base, .. } => raiz_do_lugar(base),
        TypedExpKind::LeRelacao { exp, .. } => raiz_do_lugar(exp),
        _ => None,
    }
}

/// O lado-expressão de [`passa_como_composto_no_stat`]: encontra a chamada e
/// pergunta de cada argumento se é o nome inteiro com tipo composto.
fn passa_como_composto_na_exp(exp: &TypedExp, nome: &str) -> bool {
    // `None` para o que não nasce de um nome (uma chamada, um literal),
    // porque aí o `&mut` recai sobre um temporário e não sobre ligação
    // nenhuma.
    let arg_e_o_nome = |a: &TypedExp| is_composite(&a.ty) && raiz_do_lugar(a) == Some(nome);
    match &exp.kind {
        TypedExpKind::Call { callee, args } => {
            // O receptor de `df.soma(...)` é `Opaque` — composto — e sai
            // pela mesma máquina de lugares que um argumento (T42).
            let recv = match callee {
                Callee::Method { recv, .. } | Callee::RecordMethod { recv, .. } => {
                    arg_e_o_nome(recv) || passa_como_composto_na_exp(recv, nome)
                }
                _ => false,
            };
            recv || args
                .iter()
                .any(|a| arg_e_o_nome(a) || passa_como_composto_na_exp(a, nome))
        }
        TypedExpKind::Concat(parts)
        | TypedExpKind::Rota { args: parts, .. }
        | TypedExpKind::Tarefa { args: parts, .. }
        | TypedExpKind::Formulario { args: parts, .. } => {
            parts.iter().any(|p| passa_como_composto_na_exp(p, nome))
        }
        TypedExpKind::Traducao { valores, .. } => valores.iter().any(|(_, v)| passa_como_composto_na_exp(v, nome)),
        TypedExpKind::Binop { lhs, rhs, .. } => {
            passa_como_composto_na_exp(lhs, nome) || passa_como_composto_na_exp(rhs, nome)
        }
        TypedExpKind::Unop { exp, .. } => passa_como_composto_na_exp(exp, nome),
        TypedExpKind::Index { base, index } => {
            passa_como_composto_na_exp(base, nome) || passa_como_composto_na_exp(index, nome)
        }
        TypedExpKind::Field { base, .. } => passa_como_composto_na_exp(base, nome),
        TypedExpKind::LeRelacao { exp, .. } => passa_como_composto_na_exp(exp, nome),
        TypedExpKind::ConsultaDe { .. } => false,
        TypedExpKind::PassoDeConsulta { base, passo } => {
            passa_como_composto_na_exp(base, nome)
                || passo.valores().iter().any(|v| passa_como_composto_na_exp(v, nome))
        }
        TypedExpKind::FimDeConsulta { base, fim } => {
            passa_como_composto_na_exp(base, nome)
                || fim.valores().iter().any(|v| passa_como_composto_na_exp(v, nome))
        }
        // `p:salvar()` muda o registro: a variável do `for` sai `mut`.
        TypedExpKind::MetodoDeRegistro { alvo, metodo, .. } => {
            (*metodo == crate::checker::MetodoDeRegistro::Salvar && raiz_do_lugar(alvo) == Some(nome))
                || passa_como_composto_na_exp(alvo, nome)
                || metodo.valores().iter().any(|v| passa_como_composto_na_exp(v, nome))
        }
        TypedExpKind::ArrayLit(exps) => {
            exps.iter().any(|e| passa_como_composto_na_exp(e, nome))
        }
        TypedExpKind::RecordLit { fields, .. } => fields
            .iter()
            .any(|(_, e)| passa_como_composto_na_exp(e, nome)),
        TypedExpKind::MapLit(entries) => entries.iter().any(|(k, v)| {
            passa_como_composto_na_exp(k, nome) || passa_como_composto_na_exp(v, nome)
        }),
        TypedExpKind::Adjust(inner)
        | TypedExpKind::Extra { exp: inner, .. }
        | TypedExpKind::SomeOf(inner)
        | TypedExpKind::Cast { exp: inner, .. } => passa_como_composto_na_exp(inner, nome),
        TypedExpKind::VariantLit { args, .. } => {
            args.iter().any(|a| passa_como_composto_na_exp(a, nome))
        }
        TypedExpKind::Match { exp, arms } => {
            passa_como_composto_na_exp(exp, nome)
                || arms
                    .iter()
                    .any(|arm| passa_como_composto_na_exp(&arm.body, nome))
        }
        TypedExpKind::Var(_)
        | TypedExpKind::ModVar(_)
        | TypedExpKind::Nil
        | TypedExpKind::Bool(_)
        | TypedExpKind::Integer(_)
        | TypedExpKind::Float(_)
        | TypedExpKind::Decimal(_)
        | TypedExpKind::Data(_)
        | TypedExpKind::DataHora(_)
        | TypedExpKind::RelacaoVazia
        | TypedExpKind::String(_) => false,
    }
}

/// Escreve `valor` — texto Rust **já emitido** — no lugar designado por
/// `target`. É o corpo que o braço `TypedStat::Assign` sempre teve; virou
/// função na T67 para a atribuição múltipla escrever em cada um dos seus
/// alvos exatamente pelo mesmo caminho, inclusive `v[i]` e `p.campo`.
fn emit_assign_to_lvalue(
    out: &mut String,
    target: &TypedLValue,
    valor: &str,
    depth: usize,
    ctx: Ctx,
) {
    emit_assign_to_lvalue_com_indice(out, target, valor, None, depth, ctx);
}

/// Como [`emit_assign_to_lvalue`], mas com o índice/chave do alvo **já
/// calculado** num temporário (T67/T78).
///
/// Na atribuição múltipla o índice não pode ser lido na hora da escrita: as
/// escritas acontecem em sequência, e um alvo anterior pode ter mudado
/// justamente o nome que o índice lê (`i, w[i] = 2, 999` — em Titan, como em
/// Lua, `w[i]` é o `i` **antigo**). [`emit_lugares_dos_alvos`] pré-calcula
/// esses índices antes de qualquer escrita e os passa por aqui; o caminho de
/// alvo único passa `None` e segue lendo o índice no lugar, como sempre.
fn emit_assign_to_lvalue_com_indice(
    out: &mut String,
    target: &TypedLValue,
    valor: &str,
    indice_pronto: Option<&str>,
    depth: usize,
    ctx: Ctx,
) {
    indent(out, depth);
    match target {
        TypedLValue::Name(name) => {
            out.push_str(&ident(name));
            out.push_str(" = ");
            out.push_str(valor);
            out.push_str(";\n");
        }
        // Variável de módulo inteira (T126): o campo do estado.
        TypedLValue::ModVar(name) => {
            out.push_str(&emit_modvar(name, ctx));
            out.push_str(" = ");
            out.push_str(valor);
            out.push_str(";\n");
        }
        // `v[i] = x`: `array_set`/`map_set` do runtime (decisão 5 da
        // Fase 2 — `array_set` escreve em `1..#v`, faz append em
        // `#v + 1`, aborta com mensagem em português no resto).
        // `base` é o array/map inteiro — [`emit_place_mut`] resolve
        // um `&mut` de verdade a ele, mesmo quando `base` é ele
        // mesmo aninhado (`m["a"][1] = x`, `xs[i][j] = x`).
        // Índice e valor são pré-computados em variáveis `let` antes
        // do `&mut` do `base` ser tomado: o índice pode ler o
        // próprio `base` (`res[#res + 1] = x`, o idioma de "append"
        // da decisão 5 da Fase 2), e `emit_place_mut(base)` produz um
        // empréstimo mutável que o rustc não consegue provar
        // disjunto de um segundo empréstimo do mesmo `base` dentro
        // dos argumentos da mesma chamada — mesmo sendo
        // semanticamente sequencial (E0502). Nomes prefixados com
        // `titan_` seguem a convenção de mangling existente.
        TypedLValue::Index { base, index } => match &base.ty {
            Type::Array { .. } => {
                out.push_str(&format!(
                    "let titan_idx = {};\n",
                    indice_pronto
                        .map(str::to_string)
                        .unwrap_or_else(|| emit_delimited_exp(index, ctx))
                ));
                indent(out, depth);
                out.push_str(&format!("let titan_val = {valor};\n"));
                indent(out, depth);
                out.push_str(&format!(
                    "titan_runtime::array_set({}, titan_idx, titan_val);\n",
                    emit_place_mut(base, ctx),
                ));
            }
            Type::Map { .. } => {
                out.push_str(&format!(
                    "let titan_key = {};\n",
                    indice_pronto
                        .map(str::to_string)
                        .unwrap_or_else(|| emit_slot_value(&index.ty, index, ctx))
                ));
                indent(out, depth);
                out.push_str(&format!("let titan_val = {valor};\n"));
                indent(out, depth);
                out.push_str(&format!(
                    "titan_runtime::map_set({}, titan_key, titan_val);\n",
                    emit_place_mut(base, ctx),
                ));
            }
            other => {
                unreachable!("checker só produz `Index` sobre array/map, encontrado {other:?}")
            }
        },
        // `p.campo = x`: campo é `pub`, atribuição direta. `base`
        // pode ser aninhado (`pontos[1].x = 9`, onde `base` é um
        // `Index`) — `emit_place_mut(base)` resolve um `&mut Ponto`
        // de verdade (via `array_get_mut` na recursão) em vez do
        // `Ponto` clonado que `emit_exp`/`array_get` devolveriam.
        // Os parênteses são obrigatórios: sem eles, `&mut p.x = ..`
        // parsearia como `&mut (p.x) = ..` (atribuição a uma
        // referência recém-criada, não ao campo) — `(&mut p).x = ..`
        // é que aciona o auto-deref do Rust e escreve no lugar certo.
        TypedLValue::Field { base, name } => {
            // Base indexada com índice já pré-calculado (T78): a chamada
            // `_mut` do runtime é montada aqui com o temporário, em vez de
            // deixar `emit_place_mut` reler o índice depois de uma escrita
            // anterior o ter mudado (`k, ps[k].x = 2, 99`).
            let lugar = match (indice_pronto, &base.kind) {
                (Some(idx), TypedExpKind::Index { base: interna, .. }) => {
                    let acesso = match &interna.ty {
                        Type::Map { .. } => format!(
                            "titan_runtime::map_get_mut({}, &{idx})",
                            emit_place_mut(interna, ctx)
                        ),
                        _ => format!(
                            "titan_runtime::array_get_mut({}, {idx})",
                            emit_place_mut(interna, ctx)
                        ),
                    };
                    format!("&mut (*{acesso})")
                }
                _ => emit_place_mut(base, ctx),
            };
            out.push_str(&format!("({lugar}).{} = {valor};\n", ident(name)));
        }
    }
}

/// Emite o lado direito de uma declaração/atribuição múltipla (T67) em
/// `let` temporários e devolve os nomes deles, na ordem dos alvos.
///
/// É aqui que a semântica do Lua fica garantida: quando a emissão chega aos
/// alvos, **todo** o lado direito já foi avaliado. Para `a, b = b, a` isso é
/// a diferença entre trocar de verdade e acabar com `a == b`.
///
/// `slots` traz o tipo de slot de cada valor da forma-lista (ver
/// [`emit_slot_value`]: é o que decide `String` dona e `.clone()` de
/// composto); na forma-chamada ele é vazio, porque a tupla devolvida pela
/// função já é dona dos seus componentes — lá quem dá a contagem é
/// `alvos`.
/// Pré-calcula, em `let` temporários, o índice/chave de cada alvo de uma
/// atribuição múltipla (T67/T78), e devolve o nome do temporário de cada um
/// — `None` para alvo que não tem índice (`Name`, `Field` sobre nome).
///
/// É o lado esquerdo da mesma garantia que [`emit_multi_values`] dá ao
/// direito: quando a primeira escrita acontece, **todo** lugar já foi
/// resolvido. Sem isso, `i, w[i] = 2, 999` escreveria em `w[2]` (o `i` já
/// atribuído) em vez de `w[1]`, divergindo de Lua em silêncio.
///
/// Só o índice do **próprio** alvo é pré-calculado: a base é sempre um lugar
/// (nome, campo, elemento), e o que muda de valor entre as escritas é o
/// índice que o lê. Um alvo `Field` cuja base é `Index` (`ps[k].x`) entra
/// pelo mesmo caminho, pré-calculando o índice dessa base.
fn emit_lugares_dos_alvos(
    out: &mut String,
    targets: &[TypedLValue],
    depth: usize,
    ctx: Ctx,
) -> Vec<Option<String>> {
    let mut nomes = Vec::with_capacity(targets.len());
    for (i, target) in targets.iter().enumerate() {
        // `Field` sobre base indexada guarda o índice da base; `Index`
        // guarda o seu próprio. Nos demais alvos não há índice nenhum.
        let indexado = match target {
            TypedLValue::Index { base, index } => Some((base, index)),
            TypedLValue::Field { base, .. } => match &base.kind {
                TypedExpKind::Index { base, index } => Some((base, index)),
                _ => None,
            },
            TypedLValue::Name(_) | TypedLValue::ModVar(_) => None,
        };
        let Some((base, index)) = indexado else {
            nomes.push(None);
            continue;
        };
        let nome = format!("titan_lugar_{i}");
        // Mesma regra de slot da escrita: índice de array é valor, chave de
        // map passa por `emit_slot_value` (é ela que dá a `String` dona).
        let valor = match &base.ty {
            Type::Map { .. } => emit_slot_value(&index.ty, index, ctx),
            _ => emit_delimited_exp(index, ctx),
        };
        indent(out, depth);
        out.push_str(&format!("let {nome} = {valor};\n"));
        nomes.push(Some(nome));
    }
    nomes
}

fn emit_multi_values(
    out: &mut String,
    values: &TypedMultiValues,
    slots: &[&Type],
    alvos: usize,
    depth: usize,
    ctx: Ctx,
) -> Vec<String> {
    match values {
        // Desestruturação da tupla da T66 num único `let` com padrão: o
        // checker já conferiu que a aridade da assinatura bate com a dos
        // alvos, então cada componente tem seu temporário.
        TypedMultiValues::Call(call) => {
            let nomes: Vec<String> = (0..alvos).map(|i| format!("titan_multi_{i}")).collect();
            indent(out, depth);
            out.push_str(&format!(
                "let ({}) = {};\n",
                nomes.join(", "),
                emit_delimited_exp(call, ctx)
            ));
            nomes
        }
        TypedMultiValues::List(exps) => {
            let mut nomes = Vec::with_capacity(exps.len());
            for (i, exp) in exps.iter().enumerate() {
                let nome = format!("titan_multi_{i}");
                indent(out, depth);
                out.push_str(&format!(
                    "let {nome} = {};\n",
                    emit_slot_value(slots[i], exp, ctx)
                ));
                nomes.push(nome);
            }
            nomes
        }
    }
}

/// Gera a expressão Rust equivalente a `exp` em **posição de operando**:
/// binop/unop saem entre parênteses (`(lhs op rhs)`, `(-e)`, `(!e)`) para a
/// precedência do Titan ficar explícita em qualquer aninhamento, sem depender
/// de coincidir com a do Rust (PRD T14). Em posição que a sintaxe já delimita
/// (condição, valor de `let`/atribuição/`return`, argumento), use
/// [`emit_delimited_exp`].
fn emit_exp(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        // `nil` num destino opcional (T69) é `None`, não `()`: o checker
        // (`widen_to_option`) deixa o literal intacto e só troca o `ty` para
        // o `Option`, justamente para a decisão cair aqui. O `nil` do tipo
        // `nil` — o retorno vazio, o valor de um `Decl` sem tipo opcional —
        // continua `()` como sempre foi.
        // Construção de variante (T77) → `Enum::Variante(args)`.
        TypedExpKind::VariantLit {
            enum_name,
            variant,
            args,
        } => emit_variant_lit(enum_name, variant, args, ctx),
        // `match` como expressão (T77) → o `match` do Rust, que já é uma
        // expressão — nenhum temporário, nenhum bloco em volta.
        TypedExpKind::Match {
            exp: scrutinee,
            arms,
        } => emit_match_exp(scrutinee, arms, true, ctx),
        TypedExpKind::Nil if matches!(exp.ty, Type::Option { .. }) => "None".to_string(),
        TypedExpKind::Nil => "()".to_string(),
        TypedExpKind::Bool(v) => v.to_string(),
        TypedExpKind::Integer(v) => v.to_string(),
        TypedExpKind::Float(v) => format_float_literal(*v),
        // T146: mantissa e casas já conferidas pelo checker.
        TypedExpKind::Decimal(texto) => {
            let d = titan_runtime::Decimal::de_texto(texto)
                .expect("o checker só deixa passar literal decimal válido");
            format!("titan_runtime::Decimal::lit({}, {})", d.mantissa(), d.casas())
        }
        // T147: o literal já conferido pelo checker.
        TypedExpKind::Data(dias) => format!("titan_runtime::Data::lit({dias})"),
        TypedExpKind::DataHora(ms) => format!("titan_runtime::DataHora::lit({ms})"),
        TypedExpKind::String(v) => format_string_literal(v),
        TypedExpKind::Var(name) => ident(name),
        TypedExpKind::ModVar(name) if ctx.copia_estado.get() && !e_copy(&exp.ty) => {
            format!("{}.clone()", emit_modvar(name, ctx))
        }
        TypedExpKind::ModVar(name) => emit_modvar(name, ctx),
        TypedExpKind::Concat(exps) => emit_concat(exps, ctx),
        TypedExpKind::Rota { nome, args, caminho } => emit_rota(nome, args, caminho, ctx),
        TypedExpKind::Tarefa { nome, args } => emit_tarefa(nome, args, ctx),
        TypedExpKind::Traducao { chave, valores, celula } => emit_traducao(chave, valores, celula, ctx),
        TypedExpKind::Formulario { parte, campo, texto, args, celula } => {
            emit_formulario(*parte, campo, texto, args, celula, ctx)
        }
        TypedExpKind::Call { callee, args } => emit_call(callee, args, exp, ctx),
        // `^` vira chamada de método (`.powf`), que já se delimita sozinha —
        // não precisa dos parênteses externos em nenhuma posição.
        TypedExpKind::Binop {
            op: BinOp::Pow,
            lhs,
            rhs,
        } => emit_pow(lhs, rhs, ctx),
        TypedExpKind::Binop { op, lhs, rhs } => {
            format!("({})", emit_binop(*op, lhs, rhs, &exp.ty, ctx))
        }
        TypedExpKind::Unop { op, exp: operand } => format!("({})", emit_unop(*op, operand, ctx)),
        TypedExpKind::Index { base, index } => emit_index(base, index, ctx),
        TypedExpKind::Field { base, name } => emit_field(base, name, ctx),
        // `g.categoria` (T148): um lugar do tipo de lá, como `p.campo`; quem
        // copia é a regra de clone ([`precisa_clone`]).
        TypedExpKind::LeRelacao { exp, modelo, campo } => {
            format!("(*{}.le({modelo:?}, {campo:?}))", emit_exp(exp, ctx))
        }
        TypedExpKind::RelacaoVazia => "titan_runtime::Relacao::nao_carregada()".to_string(),
        // As consultas (T150): `codegen/banco.rs`.
        TypedExpKind::ConsultaDe { modelo } => banco::emit_consulta_de(modelo, ctx),
        TypedExpKind::PassoDeConsulta { base, passo } => banco::emit_passo(base, passo, ctx),
        TypedExpKind::FimDeConsulta { base, fim } => banco::emit_fim(exp, base, fim, ctx),
        TypedExpKind::MetodoDeRegistro { alvo, metodo, .. } => banco::emit_metodo(alvo, metodo, ctx),
        TypedExpKind::ArrayLit(elems) => emit_array_lit(elems, ctx),
        TypedExpKind::RecordLit { type_name, fields } => emit_record_lit(type_name, fields, ctx),
        TypedExpKind::MapLit(entries) => emit_map_lit(entries, ctx),
        // Retorno múltiplo (T65): a chamada devolve uma tupla Rust e o
        // ajuste é um acesso posicional. A T66 fechou o par — a tupla que
        // esse `.0`/`.n` indexa é a que `rust_rettype_name` declara na
        // assinatura e o braço `Return` monta —, então o Rust emitido aqui
        // compila.
        TypedExpKind::Adjust(inner) => format!("{}.0", emit_exp(inner, ctx)),
        TypedExpKind::Extra { exp: inner, index } => {
            format!("{}.{index}", emit_exp(inner, ctx))
        }
        // Injeção `T → T?` (T69): o `SomeOf` que o checker planta no ponto
        // exato em que o destino declara `T?` vira o `Some(...)` do Rust.
        // O valor de dentro passa por [`emit_slot_value`] com o **tipo
        // base**, e não por `emit_exp` cru, porque `Some(...)` é um slot
        // como qualquer outro: `local s: string? = t` precisa de
        // `Some(t.clone())`, senão o `t` de fora sairia movido.
        TypedExpKind::SomeOf(inner) => {
            format!("Some({})", emit_slot_value(&inner.ty, inner, ctx))
        }
        // Cast `as` (T70).
        TypedExpKind::Cast { kind, exp: inner } => {
            format!("({})", emit_cast(*kind, inner, &exp.ty, ctx))
        }
    }
}

/// Expressão em posição que a sintaxe do Rust já delimita — condição de
/// `if`/`while`, valor de `let`/atribuição/`return`, argumento de chamada.
/// Binop/unop saem **sem** os parênteses externos: o lint `unused_parens` do
/// rustc reclama deles exatamente nessas posições, e o Rust gerado deve
/// compilar sem warnings. Os operandos aninhados seguem parentesizados via
/// [`emit_exp`], então a precedência continua explícita.
fn emit_delimited_exp(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        TypedExpKind::Binop { op: BinOp::Pow, .. } => emit_exp(exp, ctx),
        TypedExpKind::Binop { op, lhs, rhs } => emit_binop(*op, lhs, rhs, &exp.ty, ctx),
        TypedExpKind::Unop { op, exp: operand } => emit_unop(*op, operand, ctx),
        // `x as float` (T70) vira `x as f64`, que em posição já delimitada
        // dispensa os parênteses externos — o `unused_parens` do rustc
        // reclamaria deles.
        TypedExpKind::Cast { kind, exp: inner } => emit_cast(*kind, inner, &exp.ty, ctx),
        // `match` como expressão (T77), pela mesma razão do `Cast`: em
        // posição delimitada os parênteses que [`emit_match_exp`] põe viram
        // `unused_parens`. Em posição de operando eles são obrigatórios, e é
        // lá que `emit_exp` os mantém.
        TypedExpKind::Match {
            exp: scrutinee,
            arms,
        } => emit_match_exp(scrutinee, arms, false, ctx),
        _ => emit_exp(exp, ctx),
    }
}

/// Valor emitido para um "slot" cujo tipo Rust vem de [`rust_type_name`] —
/// inicializador de `let`, lado direito de atribuição, valor de `return`,
/// argumento de chamada a função Titan (T24: `string` é sempre `String`, em
/// toda posição — parâmetros de função Titan não são mais `&str`). Slot de
/// tipo `string` sempre precisa de uma `String` dona: literal ganha
/// `.to_string()`; variável ganha `.clone()` — copia em vez de mover, a
/// original continua utilizável depois de `local a: string = b`. Concat e
/// chamada já produzem `String` e passam direto.
fn emit_owned_string(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        TypedExpKind::String(_) => format!("{}.to_string()", emit_exp(exp, ctx)),
        TypedExpKind::Var(_) => format!("{}.clone()", emit_exp(exp, ctx)),
        TypedExpKind::ModVar(nome) => format!("{}.clone()", emit_modvar(nome, ctx)),
        // `p.nome` (T130): o record continua dono do campo — `local s =
        // p.nome` ou `{nome = p.nome}` copiam, como em `Var`. Sem o clone, o
        // Rust movia o campo para fora (de um parâmetro `&mut`, nem compila).
        TypedExpKind::Field { .. } => format!("{}.clone()", emit_exp(exp, ctx)),
        _ => emit_delimited_exp(exp, ctx),
    }
}

/// Regra de clone centralizada (decisão 1 da Fase 2, PRD.md T30): um slot de
/// tipo composto (`array`/`map`/`record`) ou `string` só precisa de
/// `.clone()` quando a expressão-fonte é algo que **outra variável ainda
/// enxerga** depois — `Var` (`local b = a`), `Index` (`local x = xs[i]`) ou
/// `Field` (`local x = p.campo`). Literais, chamadas e construtores
/// (`ArrayLit`/`RecordLit`/`MapLit`, chamada de função) já são donos do valor
/// que produzem — cloná-los seria trabalho supérfluo (e nem compila para os
/// braços que retornam algo diferente de `TypedExp`, como `Concat`).
fn precisa_clone(exp: &TypedExp) -> bool {
    matches!(
        &exp.kind,
        TypedExpKind::Var(_)
            | TypedExpKind::ModVar(_)
            | TypedExpKind::Index { .. }
            | TypedExpKind::Field { .. }
            | TypedExpKind::LeRelacao { .. }
    )
}

/// Valor emitido para um "slot" — como [`emit_owned_string`], mas para
/// qualquer tipo: aplica a regra de `string` quando `slot_ty` é `String`,
/// [`precisa_clone`] quando é composto, e delega para [`emit_delimited_exp`]
/// no resto (primitivas não-`string` nunca precisam de clone).
fn emit_slot_value(slot_ty: &Type, value: &TypedExp, ctx: Ctx) -> String {
    // Variável de módulo (T126): o estado é emprestado, nunca movido — todo
    // valor que não é `Copy` sai clonado (inclusive `T?` de composto, que a
    // regra das locais deixa mover).
    if let TypedExpKind::ModVar(nome) = &value.kind
        && !e_copy(slot_ty)
    {
        return format!("{}.clone()", emit_modvar(nome, ctx));
    }
    if *slot_ty == Type::String {
        emit_owned_string(value, ctx)
    } else if (valor_com_buffer_proprio(slot_ty) || opcional_com_buffer(slot_ty))
        && precisa_clone(value)
    {
        format!("{}.clone()", emit_exp(value, ctx))
    } else {
        emit_delimited_exp(value, ctx)
    }
}

/// `T?` cujo `T` tem buffer próprio (`string?`, `Enum?`, `Rec?`, ...): o
/// mesmo caso de [`valor_com_buffer_proprio`] (T133). Lido de um lugar que
/// continua vivo — `local e? = filtro.etiqueta`, `local b? = a` —, o valor
/// sai clonado; sem isso o Rust movia o campo para fora de um parâmetro
/// `&mut` (E0507) ou a variável de origem (E0382).
fn opcional_com_buffer(ty: &Type) -> bool {
    matches!(ty, Type::Option { base } if !e_copy(base))
}

/// Tipos `Copy` no Rust gerado: os escalares e o opcional deles.
fn e_copy(ty: &Type) -> bool {
    match ty {
        Type::Integer
        | Type::Float
        | Type::Decimal
        | Type::Data
        | Type::DataHora
        | Type::Boolean
        | Type::Nil => true,
        Type::Option { base } => e_copy(base),
        _ => false,
    }
}

/// Tipos que caem na regra de clone do ADR 0006: os compostos de
/// [`is_composite`] **mais** os tipos soma (T77).
///
/// Um `enum` não entra em [`is_composite`], e de propósito: `is_composite`
/// responde "sai por `&mut` em posição de parâmetro" (ADR 0007), e um valor de
/// tipo soma sai por valor — o checker já tipa a chamada assim, e um `Exp`
/// recursivo é um `Box` no bolso, não uma `Vec` para mutar no lugar. Mas ele
/// é dono de buffer próprio como qualquer record, então `local b: Exp = a`
/// tem de clonar, ou o Rust moveria `a` e a semântica de valor do Titan
/// deixaria de valer para exatamente um tipo.
fn valor_com_buffer_proprio(ty: &Type) -> bool {
    is_composite(ty) || matches!(ty, Type::Sum { .. })
}

/// `true` para os tipos que este backend passa por `&mut` em posição de
/// parâmetro (T30) — mesmo critério usado pelo checker (`is_composite` em
/// `checker.rs`) para decidir se um uso é mutável. `Opaque` entra na T42
/// (decisão 8 do PRD.md): o receptor de `df.soma(...)` herda de graça a
/// mesma máquina de lugares (`&mut` em parâmetro, `clone()` na atribuição,
/// `emit_place_mut`/`emit_place_expr`).
fn is_composite(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Array { .. } | Type::Map { .. } | Type::Record { .. } | Type::Opaque { .. }
    )
}

/// Empresta uma expressão composta (`array`/`map`/`record`) para uma posição
/// de **leitura** que pede `&T` — `array_get`/`map_get`/`array_len`,
/// argumento de chamada quando o parâmetro só é lido (nesta fase, todo
/// argumento composto é lido, nunca só emprestado a `&`, mas a distinção de
/// [`emit_place_mut`] só importa para escrita). `array_get`/`map_get`
/// devolvem um valor **clonado** — para leitura isso basta, então `base`
/// pode ser qualquer expressão (inclusive outro `Index`/`Field`) sem
/// precisar resolver um lugar de verdade. Só o `Var` que nomeia diretamente
/// um **parâmetro** desta função (presente em `ctx`) já é a própria
/// referência (`rust_param_type_name`: `&mut T`); reemprestá-lo (`&x`)
/// duplicaria a referência.
fn borrow_composite(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        TypedExpKind::Var(name) if ctx.e_parametro_composto(name) => ident(name),
        _ => format!("&{}", emit_exp(exp, ctx)),
    }
}

/// Produz uma expressão Rust cujo **tipo já é `&mut T`** para uma posição de
/// escrita através de um composto — `array_set`/`map_set`/escrita de campo
/// (`v[i] = x`, `p.campo = x`) e argumento de chamada Titan (T30, decisão 4:
/// todo parâmetro composto é `&mut`). Ao contrário de [`borrow_composite`],
/// aqui **importa** que `exp` resolva a um lugar de verdade, não a um valor
/// clonado — `array_get`/`map_get` devolvem por valor, então
/// `&mut array_get(...)` seria uma referência a um temporário que morre no
/// fim da expressão, descartando a escrita silenciosamente (bug corrigido no
/// T30: `xs[1][1] = 9`, `m["a"][1] = 9`, `pontos[1].x = 9`,
/// `f(mat[1])` com `mat: {{integer}}`). Por isso a recursão troca para os
/// `_mut` do runtime (`array_get_mut`/`map_get_mut`, que devolvem `&mut T`
/// de verdade) sempre que `base` é ele mesmo um composto indexado/aninhado.
fn emit_place_mut(exp: &TypedExp, ctx: Ctx) -> String {
    if let TypedExpKind::Var(name) = &exp.kind
        && ctx.e_parametro_composto(name)
    {
        // Parâmetro composto: o nome cru já é `&mut T` — devolvê-lo direto
        // (em vez de `&mut *nome`) evita um reborrow textual que o rustc
        // não consegue provar disjunto de outro empréstimo do mesmo
        // parâmetro dentro da mesma chamada (`array_set(&mut *xs, 1,
        // array_get(xs, 2))` falha com "borrowed as mutable" mesmo sendo
        // semanticamente sequencial; `array_set(xs, 1, array_get(xs, 2))`
        // não tem esse problema).
        return ident(name);
    }
    format!("&mut {}", emit_place_expr(exp, ctx))
}

/// Expressão-lugar (sem `&mut` externo) usada tanto por [`emit_place_mut`]
/// quanto, recursivamente, por si mesma — `&mut base.campo`/
/// `&mut array_get_mut(...)` só ficam corretos se `base`/o índice interno
/// forem construídos por esta função, nunca por [`emit_place_mut`] direto:
/// `&mut {emit_place_mut(base)}.campo` grudaria o `&mut` já existente de
/// `base` com o acesso de campo (`&mut (&mut p).x`, que nem compila) em vez
/// de produzir `&mut p.x` (uma única referência, ao campo).
fn emit_place_expr(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        // Parâmetro composto: o nome cru já é `&mut T` — para virar um
        // *lugar*, precisa do deref explícito (`*xs`), senão `&mut *xs`
        // (via `emit_place_mut`) duplicaria a referência. Parentetizado:
        // usado como `base` de `Field` (`{}.{name}` abaixo), `*xs.campo`
        // sem parênteses parsearia como `*(xs.campo)` (`.` tem precedência
        // maior que `*` prefixo em Rust) — o mesmo bug corrigido no braço
        // `Index` logo abaixo, só que aqui é alcançável mesmo sem `Index`
        // na cadeia (`f(xs: {Ponto})` com `xs.x = 9` no corpo).
        TypedExpKind::Var(name) if ctx.e_parametro_composto(name) => format!("(*{})", ident(name)),
        // Local dona (array/map/record): o próprio nome já é o lugar. A
        // variável de módulo (T126) também — o campo do estado, sem a cópia
        // das leituras.
        TypedExpKind::Var(_) => emit_exp(exp, ctx),
        TypedExpKind::ModVar(nome) => emit_modvar(nome, ctx),
        // `p.campo` onde `campo` é composto: o lugar de `base` seguido do
        // acesso — nunca via `emit_place_mut(base)` (que já embutiria um
        // `&mut` no meio da cadeia).
        TypedExpKind::Field { base, name } => {
            format!("{}.{}", emit_place_expr(base, ctx), ident(name))
        }
        // A relação (T148) como lugar: o valor carregado, emprestado para
        // escrita; aborta como a leitura se a consulta não o trouxe.
        TypedExpKind::LeRelacao { exp, modelo, campo } => format!(
            "(*{}.le_mut({modelo:?}, {campo:?}))",
            emit_place_expr(exp, ctx)
        ),
        // `v[i]` onde o elemento é composto: troca para a variante `_mut`
        // do runtime, que devolve `&mut T` de verdade em vez do valor
        // clonado de `array_get`/`map_get` — a chamada em si já é uma
        // referência, então o lugar correspondente é o seu deref (`*..`),
        // simétrico ao caso do parâmetro acima. Parentetizado pelo mesmo
        // motivo: usado como `base` de outro `Field` (`caixas[1].itens`),
        // `*array_get_mut(..).itens` sem parênteses desreferenciaria o
        // campo (`Vec<T>` → `[T]`) em vez do resultado da chamada
        // (`Caixa` → `.itens`), quebrando o tipo esperado por
        // `array_set`/parâmetro de função.
        TypedExpKind::Index { base, index } => {
            let call = match &base.ty {
                Type::Array { .. } => format!(
                    "titan_runtime::array_get_mut({}, {})",
                    emit_place_mut(base, ctx),
                    emit_delimited_exp(index, ctx)
                ),
                Type::Map { .. } => format!(
                    "titan_runtime::map_get_mut({}, &{})",
                    emit_place_mut(base, ctx),
                    emit_slot_value(&index.ty, index, ctx)
                ),
                other => unreachable!(
                    "checker só produz `Index` sobre array/map, encontrado {other:?}"
                ),
            };
            format!("(*{call})")
        }
        // Composto que não é lugar — o resultado de uma chamada, um literal,
        // um `match` (`dobra(mk())`, `Produto.novo(1).total()`). Até a T115
        // isto era um `unreachable!`, alcançável por programa válido: o
        // `titanc` caía em panic. Em Rust, `&mut (expr)` empresta um
        // temporário que vive até o fim do comando, que é tudo que uma
        // chamada precisa; uma escrita através dele se perde junto com o
        // temporário, como se perderia em qualquer linguagem com semântica
        // de valor.
        _ => format!("({})", emit_exp(exp, ctx)),
    }
}

/// Operador Rust equivalente a um [`BinOp`] do Titan. Quatro variantes não
/// têm símbolo direto e viram chamada: `Pow` ([`emit_pow`] — o `^` do Rust é XOR, não
/// potência), `IDiv` ([`emit_idiv`] — o `/` do Rust trunca, o `//` do Titan
/// arredonda para baixo) e `Shl`/`Shr` ([`emit_shift`] — o Rust transborda
/// fora de `0..64`, o Titan aceita qualquer deslocamento).
fn binop_symbol(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Eq => "==",
        // Atenção: `~=` no Titan, `!=` no Rust.
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::BAnd => "&",
        BinOp::BOr => "|",
        // Atenção ao cruzamento: `~` binário no Titan é XOR, que no Rust é
        // `^` — e o `^` do Titan é potência, que vira `.powf` em `emit_pow`.
        BinOp::BXor => "^",
        BinOp::Shl => unreachable!("`<<` é emitido como chamada em emit_shift"),
        BinOp::Shr => unreachable!("`>>` é emitido como chamada em emit_shift"),
        BinOp::Pow => unreachable!("`^` é emitido como chamada a powf em emit_pow"),
        BinOp::IDiv => unreachable!("`//` é emitido como chamada em emit_idiv"),
    }
}

/// Corpo de um operador binário, sem os parênteses externos — quem chama
/// decide se eles são necessários ([`emit_exp`]) ou proibidos pelo lint
/// ([`emit_delimited_exp`]).
fn emit_binop(op: BinOp, lhs: &TypedExp, rhs: &TypedExp, result_ty: &Type, ctx: Ctx) -> String {
    // Os três que viram chamada saem antes de [`binop_symbol`]: não têm
    // símbolo equivalente no Rust, e consultar a tabela cedo bateria no seu
    // `unreachable!`.
    match op {
        BinOp::IDiv => return emit_idiv(lhs, rhs, result_ty, ctx),
        BinOp::Shl | BinOp::Shr => return emit_shift(op, lhs, rhs, ctx),
        // `%` inteiro: o `%` do Rust dá `panic!` com divisor zero e em
        // `i64::MIN % -1`; o runtime dá a mensagem em português (T124). O
        // `%` de float segue cru (dá NaN, como no Lua).
        BinOp::Mod if *result_ty == Type::Integer => {
            return format!(
                "titan_runtime::imod({}, {})",
                emit_delimited_exp(lhs, ctx),
                emit_delimited_exp(rhs, ctx)
            );
        }
        _ => {}
    }
    // `decimal` (T146): as contas são do runtime, que aborta no estouro.
    if *result_ty == Type::Decimal {
        let funcao = match op {
            BinOp::Add => "soma",
            BinOp::Sub => "subtrai",
            BinOp::Mul => "multiplica",
            outro => unreachable!("o checker só deixa + - * dar decimal, recebeu {outro:?}"),
        };
        return format!(
            "titan_runtime::decimal::{funcao}({}, {})",
            emit_decimal_operand(lhs, ctx),
            emit_decimal_operand(rhs, ctx)
        );
    }
    let symbol = binop_symbol(op);
    match op {
        // Aritméticos: o tipo do resultado já veio decidido do checker
        // (`numeric_result`); operando Integer em resultado Float ganha o
        // cast aqui — o checker não emite nó de cast (T13). Obs.: `%` mapeia
        // para o resto truncado do Rust, que difere do módulo com piso do
        // Lua quando há operando negativo — o PRD (T14) fixa o mapeamento
        // direto nesta fase.
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => format!(
            "{} {symbol} {}",
            emit_numeric_operand(lhs, result_ty, ctx),
            emit_numeric_operand(rhs, result_ty, ctx)
        ),
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
            emit_comparison(symbol, lhs, rhs, ctx)
        }
        // Boolean estrito dos dois lados (decisão 7 da Fase 1) — mapeamento
        // direto para os operadores de curto-circuito do Rust.
        BinOp::And | BinOp::Or => {
            format!("{} {symbol} {}", emit_exp(lhs, ctx), emit_exp(rhs, ctx))
        }
        // Bitwise sem deslocamento: o checker (T61) já garantiu `Integer`
        // dos dois lados e resultado `Integer`, então nenhum cast entra
        // aqui — mapeamento direto para os operadores do Rust sobre `i64`.
        BinOp::BAnd | BinOp::BOr | BinOp::BXor => {
            format!("{} {symbol} {}", emit_exp(lhs, ctx), emit_exp(rhs, ctx))
        }
        BinOp::IDiv => unreachable!("`//` já saiu por emit_idiv acima"),
        BinOp::Shl | BinOp::Shr => unreachable!("shifts já saíram por emit_shift acima"),
        BinOp::Pow => unreachable!("`^` é emitido como chamada a powf em emit_pow"),
    }
}

/// `//` — divisão com piso, **não** o `/` do Rust (PRD.md, T61).
///
/// Para inteiros, o `/` do Rust trunca em direção a zero (`-7 / 2 == -3`) e o
/// Titan/Lua arredonda para baixo (`-7 // 2 == -4`): a emissão delega a
/// `titan_runtime::idiv`, que faz o piso e ainda trata divisão por zero com
/// mensagem em português. `div_euclid` **não** serve: para divisor negativo
/// ele mantém o resto não-negativo em vez de arredondar para baixo
/// (`(-7).div_euclid(-2)` é 4, e `-7 // -2` no Titan é 3).
///
/// Para float o piso é `f64::floor` sobre a divisão comum, como em
/// `coder.lua:1750-1767`. Na forma de função, e não de método: com dois
/// literais (`7.5 // 2.0`) o `(7.5 / 2.0).floor()` não compila (E0689, tipo
/// numérico ambíguo) — bug achado pelo oráculo do alvo JS (T121).
fn emit_idiv(lhs: &TypedExp, rhs: &TypedExp, result_ty: &Type, ctx: Ctx) -> String {
    if *result_ty == Type::Float {
        return format!(
            "f64::floor({} / {})",
            emit_numeric_operand(lhs, result_ty, ctx),
            emit_numeric_operand(rhs, result_ty, ctx)
        );
    }
    format!(
        "titan_runtime::idiv({}, {})",
        emit_delimited_exp(lhs, ctx),
        emit_delimited_exp(rhs, ctx)
    )
}

/// `<<` e `>>` — deslocamento com a semântica do Titan, **não** a do Rust
/// (PRD.md, T61).
///
/// O `<<` do Rust exige `0 <= b < 64` e transborda fora disso; quando o
/// rustc consegue provar o transbordo, ele **recusa a compilação** — e a
/// mensagem chegaria em inglês, sobre código que o usuário não escreveu
/// (`1 << 64` é o caso mínimo). No Titan/Lua o deslocamento é um inteiro
/// qualquer: negativo inverte a direção, 64 ou mais zera
/// (`coder.lua:1670-1710`). A conta inteira mora no runtime, em
/// `titan_runtime::shl`/`shr`.
fn emit_shift(op: BinOp, lhs: &TypedExp, rhs: &TypedExp, ctx: Ctx) -> String {
    let func = match op {
        BinOp::Shl => "shl",
        BinOp::Shr => "shr",
        other => unreachable!("emit_shift só trata `<<`/`>>`, recebeu {other:?}"),
    };
    format!(
        "titan_runtime::{func}({}, {})",
        emit_delimited_exp(lhs, ctx),
        emit_delimited_exp(rhs, ctx)
    )
}

/// Comparações — o checker (T13) já validou as combinações: número com
/// número (com coerção int→float quando os lados divergem), string com
/// string, e boolean com boolean (só `==`/`~=`).
fn emit_comparison(symbol: &str, lhs: &TypedExp, rhs: &TypedExp, ctx: Ctx) -> String {
    // Teste de presença (T69): `x ~= nil` / `nil ~= x` sobre um opcional é
    // `x.is_some()`, e `==` é `x.is_none()`. O mapeamento direto sairia
    // `x != ()` — nem compila, porque `Option<T>` não se compara com `()`.
    // O checker (T68) só deixa um opcional chegar a uma comparação quando o
    // outro lado é `nil`, então basta olhar de que lado está o opcional.
    if let Some(rendered) = emit_presence_test(symbol, lhs, rhs, ctx) {
        return rendered;
    }
    // `decimal` (T146): a ordem e a igualdade pelo valor, com o integer do
    // outro lado promovido.
    if lhs.ty == Type::Decimal || rhs.ty == Type::Decimal {
        return format!(
            "{} {symbol} {}",
            emit_decimal_operand(lhs, ctx),
            emit_decimal_operand(rhs, ctx)
        );
    }
    if matches!(lhs.ty, Type::Integer | Type::Float) {
        // Mesma regra de `numeric_result`: qualquer Float promove os dois
        // lados para f64.
        let target = if lhs.ty == Type::Float || rhs.ty == Type::Float {
            Type::Float
        } else {
            Type::Integer
        };
        return format!(
            "{} {symbol} {}",
            emit_numeric_operand(lhs, &target, ctx),
            emit_numeric_operand(rhs, &target, ctx)
        );
    }
    if lhs.ty == Type::String {
        // `String` não implementa `PartialOrd`/`PartialEq` cruzado com `&str`
        // no std — os dois lados precisam nascer como `String` mesmo em
        // `==`/`~=`, daí reusar [`emit_owned_string`] em vez de `emit_exp`.
        return format!(
            "{} {symbol} {}",
            emit_owned_string(lhs, ctx),
            emit_owned_string(rhs, ctx)
        );
    }
    // Igualdade de boolean: `bool == bool` direto.
    format!("{} {symbol} {}", emit_exp(lhs, ctx), emit_exp(rhs, ctx))
}

/// `x ~= nil` → `x.is_some()`, `x == nil` → `x.is_none()` (T69), nas duas
/// ordens dos operandos.
///
/// Devolve `None` quando a comparação não envolve opcional — aí
/// [`emit_comparison`] segue pelo caminho de sempre. O lado `nil` não é
/// emitido: em Rust o teste é um método sobre o próprio opcional, e emitir
/// o `None` do outro lado (`x != None`) exigiria `PartialEq` e anotação de
/// tipo que `is_some()`/`is_none()` dispensam.
fn emit_presence_test(symbol: &str, lhs: &TypedExp, rhs: &TypedExp, ctx: Ctx) -> Option<String> {
    let metodo = match symbol {
        "!=" => "is_some",
        "==" => "is_none",
        _ => return None,
    };
    let opcional = match (&lhs.ty, &rhs.ty) {
        (Type::Option { .. }, Type::Nil) => lhs,
        (Type::Nil, Type::Option { .. }) => rhs,
        _ => return None,
    };
    Some(format!("{}.{metodo}()", emit_exp(opcional, ctx)))
}

/// Operando de uma conta ou comparação com `decimal` (T146): o integer
/// vira decimal, exato.
fn emit_decimal_operand(exp: &TypedExp, ctx: Ctx) -> String {
    if exp.ty == Type::Integer {
        format!("titan_runtime::Decimal::de_inteiro({})", emit_delimited_exp(exp, ctx))
    } else {
        emit_delimited_exp(exp, ctx)
    }
}

/// Operando numérico já validado pelo checker: `Integer` em posição cujo
/// resultado é `Float` ganha `(x as f64)` (PRD T14).
fn emit_numeric_operand(exp: &TypedExp, result_ty: &Type, ctx: Ctx) -> String {
    let rendered = emit_exp(exp, ctx);
    if exp.ty == Type::Integer && *result_ty == Type::Float {
        format!("({rendered} as f64)")
    } else {
        rendered
    }
}

/// `^` → `(lhs as f64).powf(rhs as f64)` — Rust não tem operador de potência
/// (`^` é XOR). O cast sai **sempre**, mesmo com operando já float: é um
/// cast trivial (lint allow por padrão) e resolve o literal float como
/// receptor de método — `2.0.powf(…)` não compila (tipo numérico ambíguo).
fn emit_pow(lhs: &TypedExp, rhs: &TypedExp, ctx: Ctx) -> String {
    format!(
        "({} as f64).powf({} as f64)",
        emit_exp(lhs, ctx),
        emit_exp(rhs, ctx)
    )
}

/// Corpo de um operador unário, sem os parênteses externos — mesma divisão
/// de responsabilidade de [`emit_binop`]. `#` (T30) despacha para
/// `array_len`/`string_len` do runtime conforme o tipo do operando —
/// `check_unop` já rejeitou `#` sobre `map`/`record` com erro claro.
fn emit_unop(op: UnOp, operand: &TypedExp, ctx: Ctx) -> String {
    match op {
        UnOp::Neg if operand.ty == Type::Decimal => format!(
            "titan_runtime::decimal::negativo({})",
            emit_delimited_exp(operand, ctx)
        ),
        UnOp::Neg => format!("-{}", emit_exp(operand, ctx)),
        UnOp::Not => format!("!{}", emit_exp(operand, ctx)),
        // `~` unário do Titan é bitwise NOT, e o `!` do Rust é o mesmo
        // operador de `not` — só que sobre `i64` em vez de `bool`. O checker
        // (T61) já garantiu que o operando é `Integer`.
        UnOp::BNot => format!("!{}", emit_exp(operand, ctx)),
        UnOp::Len => match &operand.ty {
            Type::Array { .. } => {
                format!(
                    "titan_runtime::array_len({})",
                    borrow_composite(operand, ctx)
                )
            }
            // `#m` (T118): o número de entradas.
            Type::Map { .. } => {
                format!(
                    "titan_runtime::map_len({})",
                    borrow_composite(operand, ctx)
                )
            }
            Type::String => {
                format!(
                    "titan_runtime::string_len(&{})",
                    emit_owned_string(operand, ctx)
                )
            }
            other => unreachable!("checker só produz `#` sobre array/string, encontrado {other:?}"),
        },
    }
}

/// Cast `as` (T70). Quatro formas, uma por [`CastKind`]:
///
/// - **numérica** → o `as` do próprio Rust (`as f64` / `as i64`). É a única
///   que não passa pelo runtime: são instruções de conversão, não lógica.
///   `float as integer` **trunca** em direção a zero, que é a semântica do
///   `as` do Rust e a que o README documenta como diferente do `//` da T61.
/// - **subida a `value`** → constrói o `titan_runtime::Value` da variante
///   correspondente ao tipo de origem, recursivamente para compostos.
/// - **descida de `value`** → chama o extrator do runtime, que aborta com
///   mensagem em português quando a variante guardada não é a pedida.
fn emit_cast(kind: CastKind, inner: &TypedExp, target: &Type, ctx: Ctx) -> String {
    match kind {
        CastKind::IntToFloat => format!("{} as f64", emit_exp(inner, ctx)),
        CastKind::FloatToInt => format!("{} as i64", emit_exp(inner, ctx)),
        CastKind::IntToDecimal => format!(
            "titan_runtime::Decimal::de_inteiro({})",
            emit_delimited_exp(inner, ctx)
        ),
        CastKind::DecimalToFloat => format!(
            "titan_runtime::Decimal::para_float(&{})",
            emit_exp(inner, ctx)
        ),
        CastKind::ToValue => emit_to_value(&inner.ty, inner, ctx),
        CastKind::FromValue => emit_from_value(target, inner, ctx),
    }
}

/// Empacota uma expressão de tipo `origem` num `titan_runtime::Value`.
///
/// Compostos são convertidos **elemento a elemento** em tempo de execução,
/// porque um `Vec<i64>` e um `Vec<Value>` são tipos Rust distintos — não há
/// reinterpretação possível, e o ADR 0006 já diz que a conversão copia. O
/// `map` vira `Vec<(Value, Value)>` ordenado pela iteração do `HashMap`, que
/// é não especificada; isso não é observável, porque a comparação de
/// `Value::Map` do runtime é feita como conjunto.
fn emit_to_value(origem: &Type, exp: &TypedExp, ctx: Ctx) -> String {
    let val = |s: String| format!("titan_runtime::Value::{s}");
    match origem {
        Type::Nil => val("Nil".to_string()),
        Type::Boolean => val(format!("Boolean({})", emit_delimited_exp(exp, ctx))),
        Type::Integer => val(format!("Integer({})", emit_delimited_exp(exp, ctx))),
        Type::Float => val(format!("Float({})", emit_delimited_exp(exp, ctx))),
        Type::String => val(format!("String({})", emit_owned_string(exp, ctx))),
        // `.iter()` já empresta sozinho: o receptor sai por [`emit_exp`] cru,
        // sem o `&` de [`borrow_composite`], que aqui viraria `(&v).iter()`
        // — legal, mas ruído — ou, pior, um `&` a mais sobre um parâmetro
        // que já é `&mut T`.
        Type::Array { elem } => val(format!(
            "Array({}.iter().map(|titan_e| {}).collect())",
            emit_exp(exp, ctx),
            emit_to_value_of_var(elem, "titan_e")
        )),
        Type::Map { keys, values } => val(format!(
            "Map({}.iter().map(|(titan_k, titan_v)| ({}, {})).collect())",
            emit_exp(exp, ctx),
            emit_to_value_of_var(keys, "titan_k"),
            emit_to_value_of_var(values, "titan_v")
        )),
        Type::Record { name, fields } => {
            let campos = fields
                .iter()
                .map(|(fname, fty)| {
                    format!(
                        "(\"{fname}\".to_string(), {})",
                        emit_to_value_of_field(fty, &format!("titan_r.{fname}"))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{{ let titan_r = {}; {} }}",
                borrow_composite(exp, ctx),
                val(format!(
                    "Record {{ nome: \"{name}\".to_string(), campos: vec![{campos}] }}"
                ))
            )
        }
        // `T?` preenchido vira `Option(Box<..>)`; vazio vira `Nil`, para
        // `value` continuar com um único "ausente".
        Type::Option { base } => format!(
            "match {} {{ Some(titan_o) => {}, None => {} }}",
            borrow_composite(exp, ctx),
            val(format!(
                "Option(Box::new({}))",
                emit_to_value_of_var(base, "titan_o")
            )),
            val("Nil".to_string())
        ),
        // `Value as value` é identidade e `check_cast` já o devolveu sem
        // construir nó nenhum; `Function`/`Opaque`/`Invalid` não chegam aqui
        // porque o checker não os aceita como operando de `as`.
        outro => unreachable!(
            "tipo '{outro:?}' não deveria chegar a `emit_to_value` — checker deveria ter rejeitado antes"
        ),
    }
}

/// Como [`emit_to_value`], mas para um valor que já está numa **variável**
/// Rust (o ligado por um `map`/`match` do código emitido acima), e sempre por
/// referência. Recursivo: composto dentro de composto desce por aqui.
///
/// Existe separado porque [`emit_to_value`] trabalha sobre um `TypedExp` — há
/// expressão Titan por trás —, e aqui só há um nome Rust que o próprio
/// backend inventou.
fn emit_to_value_of_var(ty: &Type, var: &str) -> String {
    let val = |s: String| format!("titan_runtime::Value::{s}");
    match ty {
        Type::Nil => val("Nil".to_string()),
        Type::Boolean => val(format!("Boolean(*{var})")),
        Type::Integer => val(format!("Integer(*{var})")),
        Type::Float => val(format!("Float(*{var})")),
        Type::String => val(format!("String({var}.clone())")),
        Type::Array { elem } => val(format!(
            "Array({var}.iter().map(|titan_e2| {}).collect())",
            emit_to_value_of_var(elem, "titan_e2")
        )),
        Type::Map { keys, values } => val(format!(
            "Map({var}.iter().map(|(titan_k2, titan_v2)| ({}, {})).collect())",
            emit_to_value_of_var(keys, "titan_k2"),
            emit_to_value_of_var(values, "titan_v2")
        )),
        Type::Record { name, fields } => {
            let campos = fields
                .iter()
                .map(|(fname, fty)| {
                    format!(
                        "(\"{fname}\".to_string(), {})",
                        emit_to_value_of_field(fty, &format!("{var}.{fname}"))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            val(format!(
                "Record {{ nome: \"{name}\".to_string(), campos: vec![{campos}] }}"
            ))
        }
        Type::Option { base } => format!(
            "match {var} {{ Some(titan_o2) => {}, None => {} }}",
            val(format!(
                "Option(Box::new({}))",
                emit_to_value_of_var(base, "titan_o2")
            )),
            val("Nil".to_string())
        ),
        Type::Value => format!("{var}.clone()"),
        outro => unreachable!(
            "tipo '{outro:?}' não deveria chegar a `emit_to_value_of_var` — checker deveria ter rejeitado antes"
        ),
    }
}

/// Como [`emit_to_value_of_var`], mas para um **campo** (`titan_r.x`) em vez
/// de um nome ligado por `map`/`match`.
///
/// A diferença é um `*`: o binding de um `.iter()` é uma referência, e ler o
/// primitivo de dentro dele exige deref; um campo alcançado através de
/// `&Ponto` já é o valor, por auto-deref do Rust, e o `*` ali seria erro de
/// tipo. O resto das variantes é idêntico, então elas delegam.
fn emit_to_value_of_field(ty: &Type, place: &str) -> String {
    let val = |s: String| format!("titan_runtime::Value::{s}");
    match ty {
        Type::Boolean => val(format!("Boolean({place})")),
        Type::Integer => val(format!("Integer({place})")),
        Type::Float => val(format!("Float({place})")),
        // Composto/opcional/`string`/`nil` não usam `*` em `_of_var` — o
        // caminho é o mesmo, e o `&` que `.iter()`/`match` pedem sai de lá.
        outro => emit_to_value_of_var(outro, place),
    }
}

/// Desempacota um `value` para `alvo`, abortando em tempo de execução se a
/// variante guardada não corresponder.
///
/// Só primitivas descem: `value as {integer}` seria uma conversão
/// elemento a elemento com falha no meio — metade do array já convertido
/// quando o erro aparece —, e o checker a recusa antes de chegar aqui, o que
/// mantém a descida com um ponto de falha só.
fn emit_from_value(alvo: &Type, exp: &TypedExp, ctx: Ctx) -> String {
    let func = match alvo {
        Type::Boolean => "value_to_boolean",
        Type::Integer => "value_to_integer",
        Type::Float => "value_to_float",
        Type::String => "value_to_string",
        outro => unreachable!(
            "tipo '{outro:?}' não deveria chegar a `emit_from_value` — checker deveria ter rejeitado antes"
        ),
    };
    format!("titan_runtime::{func}(&{})", emit_exp(exp, ctx))
}

/// Literais float sempre carregam `.0` (ou expoente) para nascer como `f64`
/// mesmo quando o valor é matematicamente inteiro (`1.0`, não `1`).
fn format_float_literal(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn format_string_literal(v: &str) -> String {
    format!("{v:?}")
}

/// `..` do Titan é N-ário; `titan_runtime::concat` é binário — encadeia par a
/// par, associando à esquerda. `titan_runtime::concat` continua pedindo
/// `&str` nos dois lados (T24 não muda a fronteira do runtime); o valor
/// devolvido aqui é o `String` **cru** que o `concat` produz (sem `&` — quem
/// precisar emprestá-lo usa [`borrow_runtime_str`], que sabe envolver
/// qualquer expressão, inclusive esta).
/// `rota("nome", args)` (T158): o caminho que o driver preencheu, com cada
/// argumento codificado como segmento de URL. Sem argumentos, o texto.
fn emit_rota(nome: &str, args: &[TypedExp], caminho: &crate::checker::CaminhoDaRota, ctx: Ctx) -> String {
    use crate::checker::ParteDaRota;
    let partes = caminho
        .get()
        .unwrap_or_else(|| panic!("o caminho da rota '{nome}' não foi conferido pelo driver"));
    if args.is_empty() {
        let texto: String = partes
            .iter()
            .map(|p| match p {
                ParteDaRota::Texto(t) => t.as_str(),
                ParteDaRota::Arg(_) => "",
            })
            .collect();
        return format!("String::from({})", format_string_literal(&texto));
    }
    let mut formato = String::new();
    let mut valores = Vec::new();
    for p in partes {
        formato.push_str("{}");
        valores.push(match p {
            ParteDaRota::Texto(t) => format_string_literal(t),
            ParteDaRota::Arg(i) => format!("titan_runtime::html::segmento(&{})", emit_exp(&args[*i], ctx)),
        });
    }
    format!("format!({formato:?}, {})", valores.join(", "))
}

/// `t("chave", {nome = x})` (T184): os valores, uma vez cada, e a mensagem do
/// idioma de agora, montada com eles.
fn emit_traducao(
    chave: &str,
    valores: &[(String, TypedExp)],
    celula: &crate::checker::CelulaDaTraducao,
    ctx: Ctx,
) -> String {
    use crate::traducoes::{Mensagem, Parte};
    let por_idioma = celula
        .get()
        .unwrap_or_else(|| panic!("a mensagem '{chave}' não foi conferida pelo driver"));
    let plural = por_idioma[0].1.plural();
    let mut blocos = String::new();
    for (i, (nome, valor)) in valores.iter().enumerate() {
        if plural && nome == "n" {
            blocos.push_str(&format!("let titan_n: i64 = {}; ", emit_exp(valor, ctx)));
            blocos.push_str(&format!("let titan_t{i}: String = titan_n.to_string(); "));
        } else if valor.ty == Type::String {
            blocos.push_str(&format!("let titan_t{i}: String = {}; ", emit_owned_string(valor, ctx)));
        } else {
            blocos.push_str(&format!("let titan_t{i}: String = ({}).to_string(); ", emit_exp(valor, ctx)));
        }
    }
    let texto = |partes: &[Parte]| -> String {
        let ps: Vec<String> = partes
            .iter()
            .map(|p| match p {
                Parte::Texto(t) => format_string_literal(t),
                Parte::Valor(n) => {
                    let i = valores.iter().position(|(v, _)| v == n).expect("o driver conferiu os valores");
                    format!("titan_t{i}.as_str()")
                }
            })
            .collect();
        match ps.as_slice() {
            [] => "String::new()".to_string(),
            [um] => format!("String::from({um})"),
            _ => format!("[{}].concat()", ps.join(", ")),
        }
    };
    let mensagem = |m: &Mensagem| match m {
        Mensagem::Simples(p) => texto(p),
        Mensagem::Plural { zero, um, outros } => {
            let zero = zero.as_ref().map(|z| format!("0 => {}, ", texto(z))).unwrap_or_default();
            format!("match titan_n {{ {zero}1 => {}, _ => {} }}", texto(um), texto(outros))
        }
    };
    let corpo = match por_idioma.as_slice() {
        [(_, so)] => mensagem(so),
        [(_, base), outros @ ..] => {
            let bracos: String = outros.iter().map(|(i, m)| format!("{i:?} => {}, ", mensagem(m))).collect();
            format!("match crate::titan_idioma() {{ {bracos}_ => {} }}", mensagem(base))
        }
        [] => unreachable!("o pt-BR está sempre lá"),
    };
    if blocos.is_empty() { corpo } else { format!("{{ {blocos}{corpo} }}") }
}

/// O idioma de agora (T184), perguntado pelo `t(...)` e pelo `formata`: o da
/// requisição, num servidor; fora dele, o pt-BR.
fn emit_idioma(out: &mut String, servidor: bool, idiomas: &[String]) {
    if out.contains("crate::titan_idioma()") {
        let corpo = if servidor { "titan_web::idioma::atual()" } else { "\"pt-BR\"" };
        out.push_str(&format!(
            "\n/// O idioma de agora (T184).\npub fn titan_idioma() -> &'static str {{\n{INDENT}{corpo}\n}}\n"
        ));
    }
    if out.contains("crate::TITAN_IDIOMAS") {
        out.push_str(&format!("\n/// Os idiomas de `traducoes/` (T184).\npub static TITAN_IDIOMAS: &[&str] = &{idiomas:?};\n"));
    }
}

/// `tarefa("nome", args)` (T178): os argumentos numa lista JSON, na fila.
fn emit_tarefa(nome: &str, args: &[TypedExp], ctx: Ctx) -> String {
    let argumentos = if args.is_empty() {
        "\"[]\".to_string()".to_string()
    } else {
        let valores: Vec<String> = args
            .iter()
            .map(|a| match &a.ty {
                // O `None` sozinho não diz o tipo dele; em JSON, o `()` é o
                // mesmo `null`.
                Type::Nil => "&()".to_string(),
                ty if is_composite(ty) => borrow_composite(a, ctx),
                _ => format!("&{}", emit_exp(a, ctx)),
            })
            .collect();
        format!("titan_json::codifica(&({},))", valores.join(", "))
    };
    format!("titan_tarefas::poe({}, {argumentos}).await?", format_string_literal(nome))
}

/// Uma parte de um `<form acao>` (T163). Num formulário GET, o que
/// depende da sessão não existe (não há PRG): sai o mesmo que no navegador.
/// Numa alteração, o `titan_web::formulario` do servidor.
fn emit_formulario(
    parte: crate::checker::ParteDoFormulario,
    campo: &str,
    texto: &str,
    args: &[TypedExp],
    celula: &crate::checker::CelulaDoFormulario,
    ctx: Ctx,
) -> String {
    use crate::checker::ParteDoFormulario as P;
    let r = celula
        .get()
        .unwrap_or_else(|| panic!("o formulário do campo '{campo}' não foi conferido pelo driver"));
    let lit = |t: &str| format_string_literal(t);
    let get = r.metodo == "GET";
    let acao = || emit_exp(&args[0], ctx);
    match parte {
        P::Abre => format!("titan_web::formulario::abre({}, {}, {})", lit(&r.metodo), lit(&r.registro), r.envio),
        P::Campo if get => format!("String::from({})", lit(&r.atributos)),
        P::Campo => format!(
            "titan_web::formulario::campo(&{}, {}, {}, {}, {}, {})",
            acao(),
            lit(campo),
            lit(&r.atributos),
            lit(&r.tipo),
            lit(&r.escritos),
            lit(texto)
        ),
        P::Valor if get => emit_exp(&args[1], ctx),
        P::Valor => format!(
            "titan_web::formulario::valor(&{}, {}, &{}, {})",
            acao(),
            lit(campo),
            emit_exp(&args[1], ctx),
            lit(&r.tipo)
        ),
        P::Reenvia if get => "false".to_string(),
        P::Erro | P::Enviado if get => "String::new()".to_string(),
        P::Marca if get => format!(
            "String::from(if {} {{ {} }} else {{ \"\" }})",
            emit_delimited_exp(&args[2], ctx),
            lit(&format!(" {texto}"))
        ),
        P::Erro => format!("titan_web::formulario::erro(&{}, {}, {})", acao(), lit(campo), lit(texto)),
        P::Reenvia => format!("titan_web::formulario::reenvia(&{}, {})", acao(), lit(campo)),
        P::Enviado => format!("titan_web::formulario::enviado(&{}, {})", acao(), lit(campo)),
        P::Marca => format!(
            "titan_web::formulario::marca(&{}, {}, &{}, {}, {})",
            acao(),
            lit(campo),
            emit_exp(&args[1], ctx),
            emit_delimited_exp(&args[2], ctx),
            lit(texto)
        ),
    }
}

fn emit_concat(exps: &[TypedExp], ctx: Ctx) -> String {
    let mut parts = exps.iter();
    let first = parts
        .next()
        .expect("checker garante ExpConcat com ao menos um operando");
    // `acc` guarda sempre um `String` **cru** (sem `&`) — o que `concat`
    // devolve. Cada chamada empresta `acc` na hora de alimentar a próxima
    // (`&{acc}`); a última iteração deixa o resultado sem `&`, pronto para
    // ser usado como slot (`let`/atribuição/`return`) ou por
    // [`borrow_runtime_str`], que sabe emprestar qualquer expressão.
    let operando = |e: &TypedExp| match e.ty {
        // T190: só o `{x}` de um template.
        Type::Option { .. } => format!("&titan_runtime::html::opcional(&{})", emit_exp(e, ctx)),
        _ => borrow_runtime_str(e, ctx),
    };
    let mut acc = operando(first);
    let mut acc_is_raw = false;
    for e in parts {
        let lhs = if acc_is_raw {
            format!("&{acc}")
        } else {
            acc
        };
        acc = format!(
            "titan_runtime::concat({lhs}, {})",
            operando(e)
        );
        acc_is_raw = true;
    }
    acc
}

/// Argumentos de uma chamada a função **Titan** (T24: parâmetros de tipo
/// `string` são sempre `String` dona — sem `&str`, sem alocação implícita
/// escondida do chamador). Reusa [`emit_owned_string`] para strings;
/// argumento composto (T30, decisão 4: todo parâmetro composto é `&mut`)
/// sai por [`emit_place_mut`] — cobre tanto o caso simples (`f(v)`, `v`
/// local ou parâmetro) quanto o aninhado (`f(mat[1])`, onde só um lugar de
/// verdade — nunca o valor clonado que `array_get` devolveria — faz a
/// mutação de `f` alcançar `mat`). O resto segue a posição delimitada
/// normal.
/// Uma chamada com os seus efeitos (T116): `.await` se quem é chamado é
/// assíncrono — com `Box::pin` quando a chamada fecha um ciclo, que é o que
/// o Rust exige de uma `async fn` recursiva —, e `?` se é falível. Sem
/// efeito, a chamada sai exatamente como [`emit_call_cru`] a escreve.
/// `chamada` é a expressão inteira: o tipo dela e a posição.
fn emit_call(callee: &Callee, args: &[TypedExp], chamada: &TypedExp, ctx: Ctx) -> String {
    let chamada = match callee {
        Callee::Module { module, name } if module == crate::capabilities::TESTE && confere_no_lugar(name) => {
            emit_teste(name, args, chamada.loc.line, ctx)
        }
        _ => emit_call_cru(callee, args, &chamada.ty, ctx),
    };
    let (efeitos, no_ciclo) = ctx.efeitos_da_chamada(callee);
    let mut chamada = match (efeitos.assincrono, no_ciclo) {
        (false, _) => chamada,
        (true, false) => format!("{chamada}.await"),
        (true, true) => format!("Box::pin({chamada}).await"),
    };
    if efeitos.falivel {
        chamada.push('?');
    }
    chamada
}

/// O prefixo do nome dos módulos de `testes/` no programa (T188):
/// `testes/gastos.titan` é o módulo `testes_gastos`, que pode testar o
/// `gastos` do programa.
pub const PREFIXO_DE_TESTE: &str = "testes_";

/// O que, no `teste`, para o teste e diz onde: leva o lugar da chamada. As
/// outras funções dele (T189) são chamadas como as de qualquer módulo.
fn confere_no_lugar(funcao: &str) -> bool {
    matches!(funcao, "igual" | "confere" | "contem" | "falha" | "campo")
}

/// Uma conferência da capability `teste` (T188), com o lugar dela no fonte na
/// frente: `titan_teste::igual("testes/gastos.titan:12", &a, &b)`.
fn emit_teste(name: &str, args: &[TypedExp], linha: usize, ctx: Ctx) -> String {
    let local = format!("{}:{linha}", crate::grafo::arquivo_de_teste(ctx.qual.atual.as_deref().unwrap_or_default()));
    let mut rendered: Vec<String> = args
        .iter()
        .map(|arg| match &arg.ty {
            // A condição do `confere`: a mesma ABI de qualquer argumento.
            Type::Boolean if name != "igual" => emit_args_by_titan_abi(std::slice::from_ref(arg), ctx).concat(),
            Type::String => borrow_runtime_str(arg, ctx),
            Type::Integer | Type::Float | Type::Decimal | Type::Data | Type::DataHora if name != "igual" => {
                borrow_runtime_str(arg, ctx)
            }
            ty if is_composite(ty) => borrow_composite(arg, ctx),
            _ => format!("&{}", emit_exp(arg, ctx)),
        })
        .collect();
    if name == "confere" && rendered.len() == 1 {
        rendered.push("\"\"".to_string());
    }
    format!("titan_teste::{name}({local:?}, {})", rendered.join(", "))
}

fn emit_call_cru(callee: &Callee, args: &[TypedExp], ret: &Type, ctx: Ctx) -> String {
    match callee {
        Callee::Direct(name) => {
            if let Some(builtin) = crate::builtins::lookup(name) {
                let rendered_args = emit_args_by_param(args, &(builtin.params)(), ctx);
                return format!("{}({})", builtin.rust_path, rendered_args.join(", "));
            }
            let rendered_args = com_estado(emit_args_by_titan_abi(args, ctx), callee, ctx);
            format!("{}({})", mangle_fn_name(name), rendered_args.join(", "))
        }
        // `abs(-7)` com `abs` declarada por `foreign function` (T73). Três
        // diferenças em relação a `Callee::Direct`, todas de emissão:
        //
        // 1. **sem mangling** — o nome é o símbolo que o linker procura;
        // 2. **`unsafe`** — o rustc exige, e é o ponto do desenho: a
        //    responsabilidade pela assinatura é de quem escreveu a
        //    declaração, e o Rust gerado diz isso em voz alta;
        // 3. **`string` vira `CString`** — e a `CString` precisa continuar
        //    viva durante a chamada, daí a ligação `let` num bloco em vez de
        //    um `.as_ptr()` sobre um temporário, que seria um ponteiro
        //    pendurado assim que a expressão do argumento terminasse.
        //
        // Sem nenhum argumento `string`, o bloco não aparece: a chamada sai
        // como `unsafe { abs(-7) }`, sem ruído.
        Callee::Foreign(name) => emit_foreign_call(name, args, ret, ctx),
        // `data.read_csv(...)` (T39): chamada de função de módulo — sem
        // receptor, argumentos por posição contra a assinatura da
        // capability (mesma ABI por-parâmetro do builtin/função Titan).
        // `json.codifica(x)` / `json.decodifica(s) as T` (T117): genéricas.
        // `codifica` recebe o valor por referência compartilhada (o serde só
        // lê); `decodifica` leva o tipo de destino, que o checker pôs no
        // `ty` da chamada, como turbofish.
        Callee::Module { module, name } if module == "json" => {
            let [arg] = args else {
                unreachable!("o checker só aceita json.* com um argumento")
            };
            if name == "codifica" {
                let valor = if is_composite(&arg.ty) {
                    borrow_composite(arg, ctx)
                } else {
                    format!("&{}", emit_exp(arg, ctx))
                };
                format!("titan_json::codifica({valor})")
            } else {
                format!(
                    "titan_json::decodifica::<{}>({})",
                    rust_type_name(ret, &ctx.qual),
                    borrow_runtime_str(arg, ctx)
                )
            }
        }
        // T184: `idioma.atual()`, com o mesmo caminho do `t(...)`.
        Callee::Module { module, name } if module == "idioma" && name == "atual" => {
            "crate::titan_idioma().to_string()".to_string()
        }
        Callee::Module { module, name } => match crate::capabilities::lookup_module(module) {
            Some(capability) => {
                let function = capability
                    .find_function(name)
                    .expect("checker só produz Callee::Module para função existente na capability");
                let mut rendered_args = emit_args_by_param(args, function.params, ctx);
                // T184: o `formata` escreve no idioma de agora.
                if module == "formata" {
                    rendered_args.insert(0, "crate::titan_idioma()".to_string());
                }
                format!("{}({})", function.rust_path, rendered_args.join(", "))
            }
            // `lexer.novo(7)` (T82): módulo de **usuário**, e não capability
            // — `lookup_module` não o acha porque ele não está em
            // `capabilities.rs`, está no `titan.toml`.
            //
            // A chamada é a de uma função Titan comum, e não a de uma
            // função de runtime: mesmo mangling (`titan_novo`, que segue
            // valendo dentro de cada `mod` — o namespace do Rust já separa)
            // e mesma ABI por argumento de [`Callee::Direct`]. O que muda é
            // só o caminho, absoluto a partir da raiz para valer de dentro
            // de qualquer `mod`.
            None => {
                let rendered_args = com_estado(emit_args_by_titan_abi(args, ctx), callee, ctx);
                format!(
                    "crate::{}::{}({})",
                    ident(module),
                    mangle_fn_name(name),
                    rendered_args.join(", ")
                )
            }
        },
        // `df.soma(...)` (T40): método sobre tipo opaco — o receptor entra
        // como primeiro argumento posicional da função Rust do runtime, por
        // `emit_place_mut` (T42: `Opaque` já é `is_composite`, reusa a
        // mesma máquina de lugares da Fase 2 em vez de um caminho à parte).
        Callee::Method { recv, module, name } => {
            let capability = crate::capabilities::lookup_module(module)
                .expect("checker só produz Callee::Method para módulo importado existente");
            let Type::Opaque {
                name: receiver_type,
                ..
            } = &recv.ty
            else {
                unreachable!("checker só produz Callee::Method com receptor de tipo Opaque")
            };
            let method = capability
                .find_method(receiver_type, name)
                .expect("checker só produz Callee::Method para método existente na capability");
            let rendered_recv = emit_place_mut(recv, ctx);
            let rendered_args = emit_args_by_param(args, method.params, ctx);
            let mut all_args = vec![rendered_recv];
            all_args.extend(rendered_args);
            format!("{}({})", method.rust_path, all_args.join(", "))
        }
        // `p.total()` (T115): função associada do `impl` do record, com o
        // receptor na frente, por `&mut` — a mesma ABI de um argumento
        // composto de função Titan.
        Callee::RecordMethod { recv, record, name } => {
            let mut all_args = vec![emit_place_mut(recv, ctx)];
            all_args.extend(emit_args_by_titan_abi(args, ctx));
            let all_args = com_estado(all_args, callee, ctx);
            format!(
                "{}::{}({})",
                ctx.qual.caminho(record),
                mangle_fn_name(name),
                all_args.join(", ")
            )
        }
        // `Produto.novo(...)` (T115): função associada sem receptor.
        Callee::Static { record, name } => format!(
            "{}::{}({})",
            ctx.qual.caminho(record),
            mangle_fn_name(name),
            com_estado(emit_args_by_titan_abi(args, ctx), callee, ctx).join(", ")
        ),
    }
}

/// T126: a chamada a quem usa o estado leva o `estado_titan` da função atual
/// (que, por inferência, também o tem) como último argumento.
fn com_estado(mut args: Vec<String>, callee: &Callee, ctx: Ctx) -> Vec<String> {
    if ctx.efeitos_da_chamada(callee).0.estado {
        args.push("estado_titan".to_string());
    }
    args
}

/// Uma variável de módulo (T126): o campo do estado do programa. No arquivo
/// único o `Estado` é o próprio estado do módulo; no multi-módulo, um campo
/// por módulo.
fn emit_modvar(nome: &str, ctx: Ctx) -> String {
    match &ctx.qual.atual {
        Some(modulo) => format!("estado_titan.{}.{}", ident(modulo), ident(nome)),
        None => format!("estado_titan.{}", ident(nome)),
    }
}

/// `true` se a expressão é uma variável de módulo, ou um campo ou índice
/// dela (T126).
fn raiz_e_modvar(exp: &TypedExp) -> bool {
    match &exp.kind {
        TypedExpKind::ModVar(_) => true,
        TypedExpKind::Index { base, .. } | TypedExpKind::Field { base, .. } => raiz_e_modvar(base),
        _ => false,
    }
}

/// Os argumentos de uma chamada a função **Titan**, pela ABI da fase
/// (ADR 0006/0007): `string` por valor próprio, composto por `&mut`, escalar
/// e tipo soma por valor.
///
/// Um argumento de tipo soma (T77) segue por **valor**, como escalar, mas é
/// dono de buffer próprio como record: sem o `.clone()`, `tinge(c) + tinge(c)`
/// moveria `c` na primeira chamada e o rustc recusaria a segunda em inglês. É
/// `emit_slot_value` quem já sabe essa regra — o parâmetro é um slot como
/// qualquer outro.
///
/// Serve `f(x)` ([`Callee::Direct`]) e `lexer.f(x)` (módulo de usuário,
/// T82) sem diferença: as duas chamam a mesma função Titan, uma pelo nome
/// mangled na raiz e a outra pelo caminho do `mod`.
fn emit_args_by_titan_abi(args: &[TypedExp], ctx: Ctx) -> Vec<String> {
    args.iter()
        .map(|a| {
            if a.ty == Type::String {
                emit_owned_string(a, ctx)
            } else if is_composite(&a.ty) {
                emit_place_mut(a, ctx)
            } else {
                emit_slot_value(&a.ty, a, ctx)
            }
        })
        .collect()
}

/// Chamada a uma `foreign function` (T73) — ver o braço `Callee::Foreign`
/// de [`emit_call`] para o porquê de cada parte.
///
/// O nome das ligações temporárias leva o prefixo `__titan_ffi_`, que nenhum
/// identificador Titan pode ter (o lexer não aceita `_` inicial seguido do
/// resto, e mesmo que aceitasse o mangling de `mangle_fn_name` afastaria a
/// colisão) — então a ligação nunca sombreia um nome do programa.
fn emit_foreign_call(name: &str, args: &[TypedExp], ret: &Type, ctx: Ctx) -> String {
    let mut bindings: Vec<String> = Vec::new();
    let rendered_args: Vec<String> = args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            if a.ty == Type::String {
                let temp = format!("__titan_ffi_{i}");
                bindings.push(format!(
                    "let {temp} = titan_runtime::ffi_cstring(&{});",
                    emit_owned_string(a, ctx)
                ));
                format!("{temp}.as_ptr()")
            } else {
                emit_delimited_exp(a, ctx)
            }
        })
        .collect();

    // Retorno `string` chega como `*const c_char` e vira `String` dentro do
    // mesmo `unsafe` — desreferenciar o ponteiro é tão inseguro quanto a
    // chamada, e separá-los em dois blocos não acrescentaria garantia
    // nenhuma. `ffi_string` checa o nulo e aborta em português (o resto do
    // runtime faz igual com índice fora de faixa).
    let chamada = if *ret == Type::String {
        format!(
            "unsafe {{ titan_runtime::ffi_string({name}({})) }}",
            rendered_args.join(", ")
        )
    } else {
        format!("unsafe {{ {name}({}) }}", rendered_args.join(", "))
    };
    if bindings.is_empty() {
        return chamada;
    }
    // Parênteses em volta do bloco: em posição de statement (`f(s);`) um
    // `{ ... }` cru seria lido como bloco-statement, e o `;` que vem depois
    // viraria statement vazio — o valor da chamada se perderia em silêncio.
    format!("({{ {} {chamada} }})", bindings.join(" "))
}

/// Renderiza os argumentos de uma chamada **contra a assinatura declarada**
/// (`params`, por posição) — generaliza a ABI que antes só o caminho de
/// função Titan seguia (risco 3 do PRD.md, T42): builtin/módulo/método
/// passavam *todos* os argumentos por [`borrow_runtime_str`], correto só
/// enquanto `print` (que recebe `&str`) era o único caso. `String` empresta
/// (`&str`, molde do runtime); composto sai por [`emit_place_mut`] (T42:
/// `Opaque` incluso via [`is_composite`]); o resto é a posição delimitada
/// normal.
fn emit_args_by_param(args: &[TypedExp], params: &[Type], ctx: Ctx) -> Vec<String> {
    args.iter()
        .zip(params)
        .map(|(a, p)| match p {
            Type::String => borrow_runtime_str(a, ctx),
            p if is_composite(p) => emit_place_mut(a, ctx),
            // Tipo soma (T77) cai na regra de slot, que clona a fonte que
            // sobrevive à chamada — nenhum builtin/capability de hoje recebe
            // um `enum`, mas a assinatura é quem manda, não a lista atual.
            p => emit_slot_value(p, a, ctx),
        })
        .collect()
}

/// `v[i]` em posição de leitura (T30): `array_get`/`map_get` do runtime —
/// checagem de faixa/chave em português, nunca o panic cru do Rust (decisão 3
/// da Fase 2). Ambos já devolvem um valor **dono** (clonado dentro do
/// runtime, `array_get_checked`/`map_get_checked`), então o resultado não
/// precisa de `.clone()` extra aqui — é o próprio `base`/`index` que talvez
/// precisem (ex.: `index` sendo outra variável composta, caso raro mas
/// coberto pela mesma regra dos slots). Por ser leitura, `base` pode ser
/// qualquer expressão — inclusive outro `Index`/`Field` aninhado — sem
/// precisar de um lugar de verdade: [`borrow_composite`] só empresta o
/// resultado, nunca escreve nele.
fn emit_index(base: &TypedExp, index: &TypedExp, ctx: Ctx) -> String {
    match &base.ty {
        Type::Array { .. } => format!(
            "titan_runtime::array_get({}, {})",
            borrow_composite(base, ctx),
            emit_delimited_exp(index, ctx)
        ),
        Type::Map { .. } => format!(
            "titan_runtime::map_get({}, &{})",
            borrow_composite(base, ctx),
            emit_slot_value(&index.ty, index, ctx)
        ),
        other => unreachable!("checker só produz `Index` sobre array/map, encontrado {other:?}"),
    }
}

/// `p.campo` em posição de leitura (T30): acesso direto de campo — o
/// `struct` gerado tem todos os campos `pub`. Sem `.clone()` aqui: quem
/// decide se este valor precisa de cópia é a posição que o consome
/// ([`emit_slot_value`]/[`precisa_clone`]), não a leitura do campo em si.
fn emit_field(base: &TypedExp, name: &str, ctx: Ctx) -> String {
    format!("{}.{}", emit_exp(base, ctx), ident(name))
}

/// `{1, 2, 3}` como array (T30): `vec![..]`. Cada elemento passa pela mesma
/// regra de slot do tipo do array — `emit_array_lit` não tem acesso direto ao
/// `elem_ty` resolvido, mas cada `TypedExp` já carrega seu próprio `ty`
/// (o checker garantiu compatibilidade elemento a elemento), então usar
/// `elem.ty` no lugar do tipo do array é equivalente e evita replicar o
/// `Box<Type>` aqui.
fn emit_array_lit(elems: &[TypedExp], ctx: Ctx) -> String {
    let rendered: Vec<String> = elems
        .iter()
        .map(|e| emit_slot_value(&e.ty, e, ctx))
        .collect();
    format!("vec![{}]", rendered.join(", "))
}

/// `Nome{x = 1, y = 2}` como record (T30): `Nome { x: .., y: .. }` — o
/// checker já entrega `fields` na ordem canônica da declaração do record
/// (`check_record_lit`), então a emissão não precisa reordenar nada.
fn emit_record_lit(type_name: &str, fields: &[(String, TypedExp)], ctx: Ctx) -> String {
    let rendered: Vec<String> = fields
        .iter()
        .map(|(name, value)| {
            format!(
                "{}: {}",
                ident(name),
                emit_slot_value(&value.ty, value, ctx)
            )
        })
        .collect();
    format!("{} {{ {} }}", ctx.qual.caminho(type_name), rendered.join(", "))
}

/// `ExpInteger(42)` como construção de variante (T77) →
/// `Exp::ExpInteger(42)`, e `Vermelho` sem campo → `Cor::Vermelho`, sem
/// parênteses, como a declaração de [`emit_enum`] os escreveu.
///
/// Cada argumento passa pela regra de slot do **campo** (`emit_slot_value`),
/// e não pela do próprio argumento: é o campo que define se a variante fica
/// dona de uma `String`/composto ou não, exatamente como em
/// [`emit_record_lit`]. O campo encaixotado ganha o `Box::new` por fora — e
/// é aqui que o `Box` da declaração se paga: `ExpBinop("+", a, b)` aloca os
/// dois operandos e o valor resultante tem tamanho finito.
fn emit_variant_lit(enum_name: &str, variant: &str, args: &[TypedExp], ctx: Ctx) -> String {
    let enum_name = ctx.qual.caminho(enum_name);
    if args.is_empty() {
        return format!("{enum_name}::{variant}");
    }
    let rendered: Vec<String> = args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let valor = emit_slot_value(&a.ty, a, ctx);
            if ctx.e_boxeado(variant, i) {
                format!("Box::new({valor})")
            } else {
                valor
            }
        })
        .collect();
    format!("{enum_name}::{variant}({})", rendered.join(", "))
}

/// `match e with ... end` em posição de expressão (T77) → o `match` do Rust,
/// que já é uma expressão.
///
/// Mesma tradução do braço `TypedStat::Match` de [`emit_stat`] — escrutinado
/// emprestado, campos religados no topo do braço —, com a única diferença de
/// o corpo ser uma expressão, e não uma lista de comandos. Cada braço é um
/// bloco (`{ let ..; exp }`) e não só a expressão, porque as religações
/// precisam de um lugar onde morar; sem campo usado o bloco sai com a
/// expressão sozinha, que é o que o rustc quer ver quando não há `let`.
///
/// Em posição de **operando** o `match` sai parentetizado, pela mesma razão
/// que o bloco de [`emit_foreign_call`]: o rustc recusa um `match` cru como
/// operando de `+`, e em posição de comando um `{` inicial seria lido como
/// bloco-statement. Em posição já **delimitada** (valor de `let`, argumento,
/// `return`) os parênteses viram `unused_parens`, e `parentetizado` é `false`
/// — a mesma divisão que [`emit_exp`] e [`emit_delimited_exp`] já fazem para
/// binop, unop e `as`.
fn emit_match_exp(
    scrutinee: &TypedExp,
    arms: &[TypedMatchArm<TypedExp>],
    parentetizado: bool,
    ctx: Ctx,
) -> String {
    let mut braços = Vec::with_capacity(arms.len());
    for arm in arms {
        let mut ligacoes = String::new();
        emit_arm_bindings(&mut ligacoes, &arm.pattern, &arm.body, 0, ctx);
        // As ligações saem de `emit_arm_bindings` uma por linha, com `\n` no
        // fim; numa expressão inline o que se quer é um espaço entre elas.
        let ligacoes = ligacoes.replace('\n', " ");
        let corpo = emit_slot_value(&arm.body.ty, &arm.body, ctx);
        braços.push(format!(
            "{} => {{ {ligacoes}{corpo} }}",
            emit_pattern(&arm.pattern, &arm.body, &ctx.qual)
        ));
    }
    let nu = format!("match &{} {{ {} }}", emit_exp(scrutinee, ctx), braços.join(" "));
    if parentetizado {
        format!("({nu})")
    } else {
        nu
    }
}

/// `{["a"] = 1}` como map (T30): `HashMap::from([(k, v), ..])`.
fn emit_map_lit(entries: &[(TypedExp, TypedExp)], ctx: Ctx) -> String {
    let rendered: Vec<String> = entries
        .iter()
        .map(|(k, v)| {
            format!(
                "({}, {})",
                emit_slot_value(&k.ty, k, ctx),
                emit_slot_value(&v.ty, v, ctx)
            )
        })
        .collect();
    format!("std::collections::HashMap::from([{}])", rendered.join(", "))
}

/// Coage uma expressão numérica ou `string` para `&str`/referência esperada
/// pelo `titan-runtime` (`print(&str)`, `concat(&str, &str)`) — a única
/// fronteira que ainda pede empréstimo em vez de posse (T24: dentro do
/// programa gerado, `string` é sempre `String`). Número vira
/// `&x.to_string()` (decisão 4 da Fase 1); string usa [`emit_owned_string`]
/// e empresta o resultado.
fn borrow_runtime_str(exp: &TypedExp, ctx: Ctx) -> String {
    if matches!(
        exp.ty,
        Type::Integer | Type::Float | Type::Decimal | Type::Data | Type::DataHora
    ) {
        format!("&{}.to_string()", emit_exp(exp, ctx))
    } else {
        format!("&{}", emit_owned_string(exp, ctx))
    }
}

/// Tipo Rust de uma variável/expressão, em qualquer posição: `string` é
/// sempre `String` (T24 — zero casos especiais por posição). `Array`/`Map`
/// são genéricos (T30: `Vec<T>`/`HashMap<K, V>`, recursivo no elemento/
/// chave/valor); `Record` vira o nome do `struct` gerado por
/// [`emit_record_struct`], sem mangling (ADR 0009). `Value`/`Function`/
/// `Option`/`Invalid` nunca chegam aqui: `resolve_type` (`checker.rs`) já
/// rejeita essas anotações com erro claro antes da passada 2.
fn rust_type_name(ty: &Type, qual: &Qualificacao) -> String {
    match ty {
        Type::Nil => "()".to_string(),
        Type::Boolean => "bool".to_string(),
        Type::Integer => "i64".to_string(),
        Type::Float => "f64".to_string(),
        Type::Decimal => "titan_runtime::Decimal".to_string(),
        Type::Data => "titan_runtime::Data".to_string(),
        Type::DataHora => "titan_runtime::DataHora".to_string(),
        Type::String => "String".to_string(),
        Type::Array { elem } => format!("Vec<{}>", rust_type_name(elem, qual)),
        Type::Map { keys, values } => {
            format!(
                "std::collections::HashMap<{}, {}>",
                rust_type_name(keys, qual),
                rust_type_name(values, qual)
            )
        }
        // Qualificado pelo módulo de origem quando a referência vem de fora
        // dele (T82); nu no arquivo único e dentro do próprio `mod`.
        Type::Record { name, .. } => qual.caminho(name),
        // `enum Nome` (T77) → o `enum` Rust de mesmo nome, exatamente como o
        // record: os dois são tipos nominais no mesmo namespace (ADR 0009).
        // Sem recursão sobre as variantes, e não é só economia: um `Sum`
        // aninhado chega do checker como placeholder de variantes vazias, e o
        // nome é tudo de que a emissão precisa.
        Type::Sum { name, .. } => qual.caminho(name),
        // `T?` (T69) → `Option<T>`. O braço que a T68 deixou faltando: até
        // aqui um tipo opcional caía no `unreachable!` abaixo, e por isso
        // `generate` tinha de recusar o programa inteiro antes de emitir
        // qualquer coisa. O `base` passa por esta mesma função, então
        // composto dentro de opcional sai `Option<Vec<i64>>` e segue o ADR
        // 0006/0007 como qualquer outro composto.
        Type::Option { base } => format!("Option<{}>", rust_type_name(base, qual)),
        // A relação de um modelo (T148).
        Type::Relacao { base } => format!("titan_runtime::Relacao<{}>", rust_type_name(base, qual)),
        // `value` (T70) → o enum boxado do runtime. A T25 rejeitava o tipo no
        // checker justamente porque este braço não existia e o
        // `unreachable!` abaixo viraria panic.
        Type::Value => "titan_runtime::Value".to_string(),
        // Tipo opaco de capability (T42): o caminho Rust totalmente
        // qualificado que o checker já resolveu via `requalify_rettype`
        // (`titan_data::DataFrame`), nunca o `name` Titan cru.
        Type::Opaque { rust_path, .. } => rust_path.clone(),
        // Uma consulta (T150), numa local.
        Type::Consulta { .. } => "titan_db::Consulta".to_string(),
        other => unreachable!(
            "tipo '{other:?}' fora do subconjunto de codegen suportado — checker deveria ter rejeitado antes"
        ),
    }
}

/// Tipo Rust da **lista de retornos** de uma função (T66). `None` quer dizer
/// "sem `->` na assinatura": ou a lista é vazia, ou é o único retorno `nil`
/// — os dois são `()` em Rust, e escrever `-> ()` seria ruído que o lint
/// `unused_unit` do rustc ainda por cima reclamaria.
///
/// Com N>1 retornos a assinatura vira uma **tupla** — `-> (i64, i64)` — e
/// esse é o único ponto do backend que monta a tupla: [`rust_type_name`] não
/// muda, cada componente passa por ela sozinho. Um retorno só continua
/// exatamente como antes da T66, sem tupla de um elemento: `-> i64`, e não
/// `-> (i64,)`.
///
/// Composto dentro da tupla segue por **valor** (`Vec<i64>`, não
/// `&mut Vec<i64>`): o `&mut` do ADR 0007 é regra de **parâmetro**, e
/// devolver uma referência daria um valor emprestado de algo que morre com a
/// função. Quem recebe fica dono, como no retorno composto único que já
/// existia — por isso aqui é [`rust_type_name`] e nunca
/// [`rust_param_type_name`].
fn rust_rettype_name(rettypes: &[Type], qual: &Qualificacao) -> Option<String> {
    match rettypes {
        [] => None,
        [Type::Nil] => None,
        [único] => Some(rust_type_name(único, qual)),
        vários => Some(format!(
            "({})",
            vários
                .iter()
                .map(|ty| rust_type_name(ty, qual))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Tipo Rust de um **parâmetro** de função: idêntico a [`rust_type_name`],
/// exceto os tipos compostos (T30, decisão 4 da Fase 2) — `array`, `map` e
/// `record` — que saem por `&mut T` em vez de por valor, preservando o
/// idioma in-place da referência (`selection_sort`, PRD.md).
fn rust_param_type_name(ty: &Type, qual: &Qualificacao) -> String {
    if is_composite(ty) {
        format!("&mut {}", rust_type_name(ty, qual))
    } else {
        rust_type_name(ty, qual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::check;
    use crate::lexer::lex;
    use crate::parser::parse;

    fn generate_source(source: &str) -> String {
        let tokens = lex(source).unwrap_or_else(|e| panic!("erro léxico inesperado: {e}"));
        let program = parse(&tokens).unwrap_or_else(|e| panic!("erro sintático inesperado: {e}"));
        let typed = check(&program).unwrap_or_else(|errs| {
            panic!(
                "erro de tipo inesperado: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        generate(&typed.program)
            .unwrap_or_else(|e| panic!("erro de geração de código inesperado: {e}"))
    }

    #[test]
    fn gera_hello_world() {
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/hello.titan"
        ))
        .expect("examples/hello.titan deve existir");

        let rust = generate_source(&source);

        // `args` não é lido no corpo de `hello.titan` — sai `_args` para o
        // Rust gerado não emitir `unused_variables`.
        assert!(rust.contains("pub fn titan_main(_args: &mut Vec<String>) -> i64 {"));
        assert!(rust.contains("titan_runtime::print(&\"Olá, mundo!\".to_string());"));
        assert!(rust.contains("return 0;"));
        assert!(rust.contains("fn main() {"));
        assert!(rust.contains("std::process::exit(titan_main(&mut args) as i32);"));
    }

    /// Compila `rust` com o rustc real (linkando o titan-runtime) e executa
    /// o binário; devolve (stderr da compilação, saída da execução).
    fn compila_e_executa(rust: &str, nome: &str) -> (String, std::process::Output) {
        let dir = std::env::temp_dir().join(format!(
            "titanc-codegen-test-{nome}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).expect("cria diretório temporário");
        let src_path = dir.join("main.rs");
        std::fs::write(&src_path, rust).expect("escreve main.rs gerado");

        let runtime_src =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../titan-runtime/src/lib.rs");
        let runtime_out = dir.join("libtitan_runtime.rlib");
        let status = std::process::Command::new("rustc")
            .args(["--crate-type", "lib", "--edition", "2024", "-o"])
            .arg(&runtime_out)
            .arg(&runtime_src)
            .status()
            .expect("invoca rustc para o runtime");
        assert!(status.success(), "falha ao compilar titan-runtime");

        let bin_path = dir.join(nome);
        let compile = std::process::Command::new("rustc")
            .args(["--edition", "2024", "--extern"])
            .arg(format!("titan_runtime={}", runtime_out.display()))
            .arg("-o")
            .arg(&bin_path)
            .arg(&src_path)
            .output()
            .expect("invoca rustc no arquivo gerado");
        assert!(
            compile.status.success(),
            "rustc falhou ao compilar o Rust gerado:\n{}\n--- fonte gerado ---\n{rust}",
            String::from_utf8_lossy(&compile.stderr)
        );

        let output = std::process::Command::new(&bin_path)
            .output()
            .expect("executa o binário gerado");
        let _ = std::fs::remove_dir_all(&dir);
        (
            String::from_utf8_lossy(&compile.stderr).into_owned(),
            output,
        )
    }

    #[test]
    fn gerado_compila_e_roda_com_rustc_de_verdade() {
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/hello.titan"
        ))
        .expect("examples/hello.titan deve existir");
        let rust = generate_source(&source);

        let (avisos, output) = compila_e_executa(&rust, "hello");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "Olá, mundo!\n");
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn concat_encadeia_par_a_par_e_coage_string_computada() {
        let source = r#"function main(args: {string}): integer
    local a: string = "x" .. "y" .. "z"
    print(a)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains(
            "let a: String = titan_runtime::concat(&titan_runtime::concat(&\"x\".to_string(), &\"y\".to_string()), &\"z\".to_string());"
        ));
        assert!(rust.contains("titan_runtime::print(&a.clone());"));
    }

    #[test]
    fn chamada_de_funcao_local_usa_mangling_e_sem_pub() {
        let source = r#"local function ajuda(): integer
    return 1
end

function main(args: {string}): integer
    return ajuda()
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("fn titan_ajuda() -> i64 {"));
        assert!(!rust.contains("pub fn titan_ajuda"));
        assert!(rust.contains("return titan_ajuda();"));
    }

    /// Parâmetro nunca lido no corpo sai `_nome` na assinatura, para o Rust
    /// gerado não emitir `unused_variables` — caso comum de `main(args:
    /// {string})` quando o programa não usa `args` (`hello.titan`,
    /// `nucleo.titan`). Quando o parâmetro É lido (mesmo só repassado para
    /// outra chamada), mantém o nome original.
    #[test]
    fn parametro_nao_usado_sai_com_underscore_e_usado_mantem_o_nome() {
        let source = r#"function conta(a: {string}): integer
    return 0
end

function main(args: {string}): integer
    return conta(args)
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("fn titan_conta(_a: &mut Vec<String>) -> i64 {"));
        assert!(rust.contains("fn titan_main(args: &mut Vec<String>) -> i64 {"));
        assert!(rust.contains("return titan_conta(args);"));
    }

    // ---- T14: If/While/Assign/Binop/Unop --------------------------------

    #[test]
    fn if_elseif_else_emite_cascata_rust() {
        let source = r#"function classifica(n: integer): integer
    if n < 0 then
        return -1
    elseif n == 0 then
        return 0
    else
        return 1
    end
end

function main(args: {string}): integer
    return classifica(0)
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("    if n < 0 {\n        return -1;\n    } else if n == 0 {"));
        assert!(rust.contains("    } else {\n        return 1;\n    }\n"));
    }

    #[test]
    fn while_assign_e_let_mut_apenas_nas_reatribuidas() {
        let source = r#"function main(args: {string}): integer
    local acc: integer = 1
    local i: integer = 1
    local limite: integer = 5
    while i <= limite do
        acc = acc * i
        i = i + 1
    end
    print("acc: " .. acc)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut acc: i64 = 1;"));
        assert!(rust.contains("let mut i: i64 = 1;"));
        assert!(rust.contains("let limite: i64 = 5;"));
        assert!(rust.contains("    while i <= limite {\n"));
        assert!(rust.contains("acc = acc * i;"));
        assert!(rust.contains("i = i + 1;"));
    }

    #[test]
    fn precedencia_explicita_nos_parenteses_de_operando() {
        let source = r#"function main(args: {string}): integer
    local a: integer = 1 + 2 * 3
    local b: boolean = a == 7 and a ~= 0
    local c: integer = - -a
    local d: boolean = not not true
    if b and d then
        return c
    end
    return 0
end"#;
        let rust = generate_source(source);
        // `*` associa antes de `+`; só o operando aninhado ganha parênteses.
        assert!(rust.contains("let a: i64 = 1 + (2 * 3);"));
        // `~=` do Titan vira `!=`; operandos de `&&` saem parentesizados.
        assert!(rust.contains("let b: bool = (a == 7) && (a != 0);"));
        assert!(rust.contains("let c: i64 = -(-a);"));
        assert!(rust.contains("let d: bool = !(!true);"));
        assert!(rust.contains("if b && d {"));
    }

    #[test]
    fn div_e_pow_promovem_para_float() {
        let source = r#"function main(args: {string}): integer
    local d: float = 10 / 3
    local p: float = 2 ^ 10
    local m: float = 1 + 0.5
    print("d: " .. d)
    print("p: " .. p)
    print("m: " .. m)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let d: f64 = (10 as f64) / (3 as f64);"));
        assert!(rust.contains("let p: f64 = (2 as f64).powf(10 as f64);"));
        assert!(rust.contains("let m: f64 = (1 as f64) + 0.5;"));
    }

    #[test]
    fn concat_com_numero_usa_to_string() {
        let source = r#"function main(args: {string}): integer
    print("i: " .. 42)
    print("f: " .. 1.5)
    print("exp: " .. 1 + 2)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("titan_runtime::concat(&\"i: \".to_string(), &42.to_string())"));
        assert!(rust.contains("titan_runtime::concat(&\"f: \".to_string(), &1.5.to_string())"));
        assert!(rust.contains("titan_runtime::concat(&\"exp: \".to_string(), &(1 + 2).to_string())"));
    }

    #[test]
    fn slot_string_ganha_to_string_para_literal_e_variavel() {
        let source = r#"function main(args: {string}): integer
    local a: string = "oi"
    local b: string = a
    b = "tchau"
    print(a)
    print(b)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let a: String = \"oi\".to_string();"));
        assert!(rust.contains("let mut b: String = a.clone();"));
        assert!(rust.contains("b = \"tchau\".to_string();"));
    }

    #[test]
    fn comparacao_de_strings_usa_string_dos_dois_lados() {
        let source = r#"function main(args: {string}): integer
    local a: string = "abc"
    local menor: boolean = a < "abd"
    local igual: boolean = a == "abc"
    if menor and igual then
        return 0
    end
    return 1
end"#;
        let rust = generate_source(source);
        // T24: `string` é sempre `String` — sem `PartialOrd`/`PartialEq`
        // cruzado com `&str` no std, os dois lados nascem como `String`
        // mesmo em `==`.
        assert!(rust.contains("let menor: bool = a.clone() < \"abd\".to_string();"));
        assert!(rust.contains("let igual: bool = a.clone() == \"abc\".to_string();"));
    }

    #[test]
    fn fase1_compila_roda_e_sem_warnings_de_mut_ou_parenteses() {
        let source = r#"function fatorial(n: integer): integer
    if n <= 1 then
        return 1
    end
    local acc: integer = 1
    local i: integer = 2
    while i <= n do
        acc = acc * i
        i = i + 1
    end
    return acc
end

function main(args: {string}): integer
    print("fatorial: " .. fatorial(5))
    print("div: " .. 10 / 3)
    print("pow: " .. 2 ^ 10)
    local x: integer = 7
    if x ~= 7 or false then
        print("nunca")
    elseif x > 4 and x % 2 == 1 then
        print("impar maior que 4")
    else
        print("outro")
    end
    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "nucleo-t14");

        // Critério da fase: Rust gerado sem nenhum warning do rustc — nem
        // `let mut` sobrando, nem parênteses redundantes, nem `args` não
        // usado (corrigido via `_`-prefixing de parâmetros não lidos).
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let linhas: Vec<&str> = stdout.lines().collect();
        assert_eq!(linhas.len(), 4, "stdout inesperado: {stdout}");
        assert_eq!(linhas[0], "fatorial: 120");
        // 10 / 3 é divisão float: 3.333…, não 3.
        assert!(
            linhas[1].starts_with("div: 3.333"),
            "divisão deveria ser float: {}",
            linhas[1]
        );
        assert_eq!(linhas[2], "pow: 1024");
        assert_eq!(linhas[3], "impar maior que 4");
        assert_eq!(output.status.code(), Some(0));
    }

    // ---- T15/T62: StatFor emitido como `loop` com incremento no topo -----

    #[test]
    fn for_emite_loop_com_incremento_no_topo() {
        let source = r#"function main(args: {string}): integer
    for i = 1, 5 do
        print("x" .. i)
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut i: i64 = 1;"));
        assert!(rust.contains("let titan_for_finish: i64 = 5;"));
        assert!(rust.contains("let titan_for_inc: i64 = 1;"));
        assert!(rust.contains("let titan_for_asc: bool = titan_for_inc > 0 as i64;"));
        assert!(rust.contains("let mut titan_for_primeira: bool = true;"));
        assert!(rust.contains("loop {"));
        assert!(rust.contains("if titan_for_primeira {"));
        assert!(rust.contains("titan_for_primeira = false;"));
        assert!(rust.contains("i += titan_for_inc;"));
        assert!(rust.contains("if !((titan_for_asc && i <= titan_for_finish)"));
        assert!(rust.contains("|| (!titan_for_asc && i >= titan_for_finish)) {"));
        // O `while` do template antigo (ADR 0004) não sobra em lugar nenhum.
        assert!(!rust.contains("while (titan_for_asc"));
        // Nunca o Range do Rust (`.step_by` não cobre passo negativo/float).
        assert!(!rust.contains(".."));
        assert!(!rust.contains("step_by"));
    }

    // ---- T71: `for`-in como `for` nativo do Rust sobre `.iter()` --------

    /// O `for`-in **não** reusa o template de `loop` do `for` numérico (ADR
    /// 0022/0024): emite o `for` nativo do Rust, onde o iterador já avança
    /// sozinho antes de cada volta.
    #[test]
    fn for_in_sobre_array_emite_for_nativo_do_rust() {
        let source = r#"function main(args: {string}): integer
    local v: {integer} = {1, 2}
    local s: integer = 0
    for x in v do
        s = s + x
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("for titan_forin_x in v.iter() {"), "{rust}");
        // O nome do usuário nasce por valor dentro do corpo — escalar
        // desreferencia, sem clone.
        assert!(rust.contains("let x: i64 = *titan_forin_x;"), "{rust}");
        // Nenhuma peça do template do `for` numérico aparece.
        assert!(!rust.contains("titan_for_inc"), "{rust}");
        assert!(!rust.contains("titan_for_primeira"), "{rust}");
        // `.iter()`, nunca `.iter_mut()`: o checker já recusou mutação.
        assert!(!rust.contains("iter_mut"), "{rust}");
    }

    /// Sobre um map o iterador liga um par, e cada metade vira um nome do
    /// usuário — a chave `String` **clona** (ADR 0006), o valor escalar não.
    #[test]
    fn for_in_sobre_map_emite_par_e_clona_so_a_chave() {
        let source = r#"function main(args: {string}): integer
    local m: {string: integer} = {["a"] = 1}
    local s: integer = 0
    local t: string = ""
    for k, n in m do
        s = s + n
        t = k
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("for (titan_forin_k, titan_forin_n) in m.iter() {"),
            "{rust}"
        );
        assert!(
            rust.contains("let k: String = titan_forin_k.clone();"),
            "{rust}"
        );
        assert!(rust.contains("let n: i64 = *titan_forin_n;"), "{rust}");
    }

    /// Nome que o corpo nunca lê é descartado com `_` **no padrão** do
    /// iterador, e não ganha ligação nenhuma — senão o Rust gerado sairia com
    /// `unused_variables`, contra o critério herdado da T69.
    #[test]
    fn nome_nao_lido_do_for_in_vira_underscore_no_padrao() {
        let source = r#"function main(args: {string}): integer
    local m: {string: integer} = {["a"] = 1}
    local s: integer = 0
    for k, n in m do
        s = s + n
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("for (_, titan_forin_n) in m.iter() {"),
            "{rust}"
        );
        assert!(!rust.contains("let k:"), "{rust}");
        assert!(!rust.contains("titan_forin_k"), "{rust}");
    }

    /// Elemento composto entra clonado, para que escrever na variável do laço
    /// não alcance o container (ADR 0006/0024).
    #[test]
    fn elemento_composto_do_for_in_entra_clonado() {
        let source = r#"function main(args: {string}): integer
    local matriz: {{integer}} = {{1, 2}}
    local s: integer = 0
    for linha in matriz do
        s = s + linha[1]
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let linha: Vec<i64> = titan_forin_linha.clone();"),
            "{rust}"
        );
    }

    /// Escrever na variável do laço é aceito pelo checker (ela é
    /// `SymbolKind::ForVar`, como a do `for` numérico), e a ligação precisa
    /// sair `let mut` — senão o Rust gerado tem um `x = ...` para um `x` que
    /// não foi declarado, e o `rustc` recusa o programa em inglês. É
    /// atribuição a uma **cópia**: não alcança o container (ADR 0024).
    #[test]
    fn atribuir_a_variavel_do_for_in_emite_let_mut_e_nao_toca_o_container() {
        let source = r#"function main(args: {string}): integer
    local v: {integer} = {1, 2}
    local s: integer = 0
    for x in v do
        x = x * 2
        s = s + x
    end
    print("s: " .. s)
    print("v1: " .. v[1])
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut x: i64 = *titan_forin_x;"), "{rust}");
        let (avisos, output) = compila_e_executa(&rust, "for-in-atribui-t71");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        // 1*2 + 2*2 = 6, e o container segue intacto.
        assert_eq!(stdout, "s: 6\nv1: 1\n", "stdout: {stdout}");
    }

    /// Passar a variável do laço a uma função que recebe **composto** exige
    /// `let mut` tanto quanto escrever nela: todo parâmetro composto é
    /// `&mut T` (T30, decisão 4), então a chamada sai `f(&mut p)` — e
    /// emprestar `&mut` de uma ligação sem `mut` é `E0596`, que o `rustc`
    /// recusaria em inglês.
    ///
    /// Para um `local` o checker já cobria este caso (marca a raiz composta
    /// em `assigned` ao tipar a chamada); a variável do `for`-in é
    /// `SymbolKind::ForVar`, não passa pelo fix-up de mutabilidade, e a
    /// pergunta precisou ser feita aqui.
    #[test]
    fn passar_a_variavel_do_for_in_a_funcao_com_record_emite_let_mut() {
        let source = r#"record P
    x: integer
end

function mostrar(p: P): string
    return "" .. p.x
end

function main(args: {string}): integer
    local ps: {P} = {}
    ps[#ps + 1] = {x = 1}
    ps[#ps + 1] = {x = 2}
    for p in ps do
        print(mostrar(p))
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let mut p: P = titan_forin_p.clone();"),
            "{rust}"
        );
        let (avisos, output) = compila_e_executa(&rust, "for-in-arg-composto");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n2\n");
    }

    /// O mesmo para o `for`-in sobre map, e com a assimetria que prova que a
    /// pergunta é por **nome** e não por tipo: `v` vai para a função (sai
    /// `mut`), `k` só é concatenado (continua `let`). Um `mut` a mais aqui
    /// dispararia `unused_mut`, contra o critério da T69.
    #[test]
    fn no_for_in_de_map_so_o_nome_passado_a_funcao_ganha_mut() {
        let source = r#"record P
    x: integer
end

function mostrar(p: P): string
    return "" .. p.x
end

function main(args: {string}): integer
    local m: {string: P} = {}
    m["a"] = {x = 3}
    for k, v in m do
        print(k .. "=" .. mostrar(v))
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let mut v: P = titan_forin_v.clone();"),
            "{rust}"
        );
        assert!(
            rust.contains("let k: String = titan_forin_k.clone();"),
            "a chave só é lida, então não pode sair `mut`:\n{rust}"
        );
        let (avisos, output) = compila_e_executa(&rust, "for-in-map-arg-composto");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "a=3\n");
    }

    /// E o mesmo para o campo ligado por um braço de `match` (T77), que tem
    /// a ligação análoga e caía no mesmo `E0596` pela mesma razão.
    #[test]
    fn passar_campo_ligado_por_match_a_funcao_com_record_emite_let_mut() {
        let source = r#"record P
    x: integer
end

enum E
    Um(P)
    Nenhum
end

function mostrar(p: P): string
    return "" .. p.x
end

function main(args: {string}): integer
    local e: E = Um({x = 7})
    match e with
        Um(p) then print(mostrar(p))
        Nenhum then print("nenhum")
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let mut p: P = titan_match_p.clone();"),
            "{rust}"
        );
        let (avisos, output) = compila_e_executa(&rust, "match-arg-composto");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "7\n");
    }

    /// Passar um **campo** do nome do laço (`f(c.dentro)`) exige `mut` tanto
    /// quanto passar o nome inteiro: `&mut c.dentro` empresta o caminho todo,
    /// e o `rustc` recusa com "cannot borrow `c.dentro` as mutable, as `c` is
    /// not declared as mutable". Por isso a pergunta olha a **raiz** da
    /// cadeia, e não o nome inteiro — este teste é o que fixa a diferença.
    #[test]
    fn passar_campo_do_nome_do_laco_tambem_exige_mut() {
        let source = r#"record Interno
    v: integer
end

record Caixa
    dentro: Interno
end

function mostrar(i: Interno): string
    return "" .. i.v
end

function main(args: {string}): integer
    local cs: {Caixa} = {}
    cs[#cs + 1] = {dentro = {v = 4}}
    for c in cs do
        print(mostrar(c.dentro))
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let mut c: Caixa = titan_forin_c.clone();"),
            "emprestar `c.dentro` mutavelmente exige `c` mutável:\n{rust}"
        );
        let (avisos, output) = compila_e_executa(&rust, "for-in-campo-exige-mut");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "4\n");
    }

    /// O outro lado da pergunta: um nome de laço **composto** que nunca vai
    /// para uma função — só é lido, campo a campo — continua `let` puro. Sem
    /// esta contraprova, "todo composto sai `mut`" passaria nos testes
    /// acima e encheria o Rust gerado de `unused_mut`, contra o critério da
    /// T69.
    #[test]
    fn nome_composto_do_for_in_so_lido_nao_ganha_mut() {
        let source = r#"record P
    x: integer
end

function main(args: {string}): integer
    local ps: {P} = {}
    ps[#ps + 1] = {x = 9}
    local s: integer = 0
    for p in ps do
        s = s + p.x
    end
    print("s: " .. s)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let p: P = titan_forin_p.clone();"),
            "ninguém empresta `p`, então não pode sair `mut`:\n{rust}"
        );
        let (avisos, output) = compila_e_executa(&rust, "for-in-composto-so-lido");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "s: 9\n");
    }

    /// Variável só escrita, nunca lida, ainda precisa da ligação: é o caso
    /// que sairia como `x = 5;` sem declaração nenhuma se o codegen olhasse
    /// apenas as **leituras** do corpo.
    #[test]
    fn variavel_do_for_in_apenas_escrita_ainda_ganha_ligacao() {
        let source = r#"function main(args: {string}): integer
    local v: {integer} = {1, 2}
    for x in v do
        x = 5
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("for titan_forin_x in v.iter() {"), "{rust}");
        assert!(rust.contains("let mut x: i64 = *titan_forin_x;"), "{rust}");
        // Nunca um `x = 5;` órfão, que o rustc recusaria em inglês.
        assert!(!rust.contains("for _ in v.iter()"), "{rust}");
    }

    /// Ponta a ponta com o `rustc` de verdade: as duas formas, `break` e
    /// `continue` dentro, e — o critério herdado da T69 — **zero warnings**.
    #[test]
    fn for_in_compila_sem_warnings_e_roda() {
        let source = r#"function main(args: {string}): integer
    local v: {integer} = {10, 20, 30}
    local soma: integer = 0
    for x in v do
        soma = soma + x
    end
    print("soma: " .. soma)
    local m: {string: integer} = {["a"] = 5, ["b"] = 7}
    local total: integer = 0
    for k, n in m do
        total = total + n
    end
    print("total: " .. total)
    for y in v do
        if y == 20 then
            continue
        end
        if y == 30 then
            break
        end
        print("bc: " .. y)
    end
    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "for-in-t71");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout, "soma: 60\ntotal: 12\nbc: 10\n", "stdout: {stdout}");
        assert_eq!(output.status.code(), Some(0));
    }

    /// O incremento precisa vir **antes** do corpo no texto emitido: é o que
    /// faz um `continue` do usuário (T63) passar por ele em vez de pulá-lo.
    #[test]
    fn for_poe_o_incremento_antes_do_corpo_no_texto_emitido() {
        let source = r#"function main(args: {string}): integer
    for i = 1, 5 do
        print("corpo")
    end
    return 0
end"#;
        let rust = generate_source(source);
        let incremento = rust
            .find("i += titan_for_inc;")
            .expect("incremento emitido");
        let corpo = rust.find("corpo").expect("corpo emitido");
        assert!(
            incremento < corpo,
            "incremento deve preceder o corpo:\n{rust}"
        );
    }

    #[test]
    fn for_float_usa_o_mesmo_template_com_f64() {
        let source = r#"function main(args: {string}): integer
    for x = 0.0, 1.0, 0.25 do
        print("passo")
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut x: f64 = 0.0;"));
        assert!(rust.contains("let titan_for_finish: f64 = 1.0;"));
        assert!(rust.contains("let titan_for_inc: f64 = 0.25;"));
        assert!(rust.contains("let titan_for_asc: bool = titan_for_inc > 0 as f64;"));
        assert!(rust.contains("let mut titan_for_primeira: bool = true;"));
        assert!(rust.contains("x += titan_for_inc;"));
        assert!(rust.contains("if !((titan_for_asc && x <= titan_for_finish)"));
    }

    #[test]
    fn for_compila_e_roda_todos_os_casos_do_criterio() {
        let source = r#"function conta(inicio: integer, fim: integer, passo: integer): integer
    local n: integer = 0
    for i = inicio, fim, passo do
        n = n + 1
    end
    return n
end

function main(args: {string}): integer
    for i = 1, 5 do
        print("a" .. i)
    end
    for i = 5, 1, -1 do
        print("b" .. i)
    end
    for i = 1, 10, 2 do
        print("c" .. i)
    end
    local cont: integer = 0
    for x = 0.0, 1.0, 0.25 do
        cont = cont + 1
    end
    print("cont: " .. cont)
    print("d: " .. conta(10, 1, -3))
    for i = 1, 2 do
        for j = 1, 2 do
            print("n" .. i .. j)
        end
    end
    for i = 1, 0 do
        print("nunca")
    end
    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "for-t15");

        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );

        // Linha a linha: `for i = 1, 5` crescente (a1..a5) ·
        // `for i = 5, 1, -1` decrescente (b5..b1) · `for i = 1, 10, 2`
        // (c1,c3,c5,c7,c9) · `for x = 0.0, 1.0, 0.25` float conferido por
        // contagem (cont: 5) · passo negativo só conhecido em runtime, via
        // parâmetro (d: 4) · laços aninhados, auxiliares internas apenas
        // sombreiam (n11..n22) · `for i = 1, 0` zero iterações (sem "nunca").
        let esperado = "a1\na2\na3\na4\na5\n\
                        b5\nb4\nb3\nb2\nb1\n\
                        c1\nc3\nc5\nc7\nc9\n\
                        cont: 5\nd: 4\n\
                        n11\nn12\nn21\nn22\n";
        assert_eq!(String::from_utf8_lossy(&output.stdout), esperado);
        assert_eq!(output.status.code(), Some(0));
    }

    // ---- T30: arrays, records, maps --------------------------------------

    #[test]
    fn record_gera_struct_com_derive_clone_e_campos_pub() {
        let source = r#"record Ponto
    x: integer
    y: integer
end

function main(args: {string}): integer
    local p: Ponto = {x = 1, y = 2}
    return p.x
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("#[derive(Clone, Debug, PartialEq)]\npub struct Ponto {"));
        assert!(rust.contains("pub x: i64,"));
        assert!(rust.contains("pub y: i64,"));
        // Sem mangling no nome do tipo (ADR 0009).
        assert!(rust.contains("let p: Ponto = Ponto { x: 1, y: 2 };"));
    }

    #[test]
    fn array_literal_indexacao_e_escrita_usam_runtime_checado() {
        let source = r#"function main(args: {string}): integer
    local xs: {integer} = {10, 20, 30}
    xs[1] = 99
    print("x: " .. xs[1])
    print("len: " .. #xs)
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut xs: Vec<i64> = vec![10, 20, 30];"));
        assert!(rust.contains("let titan_idx = 1;"));
        assert!(rust.contains("let titan_val = 99;"));
        assert!(rust.contains("titan_runtime::array_set(&mut xs, titan_idx, titan_val);"));
        assert!(rust.contains("titan_runtime::array_get(&xs, 1)"));
        assert!(rust.contains("titan_runtime::array_len(&xs)"));
    }

    #[test]
    fn map_literal_consulta_e_escrita_usam_runtime() {
        let source = r#"function main(args: {string}): integer
    local m: {string: integer} = {["a"] = 1}
    m["b"] = 2
    print("a: " .. m["a"])
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains(
            "let mut m: std::collections::HashMap<String, i64> = std::collections::HashMap::from([(\"a\".to_string(), 1)]);"
        ));
        assert!(rust.contains("let titan_key = \"b\".to_string();"));
        assert!(rust.contains("let titan_val = 2;"));
        assert!(rust.contains("titan_runtime::map_set(&mut m, titan_key, titan_val);"));
        assert!(rust.contains("titan_runtime::map_get(&m, &\"a\".to_string())"));
    }

    #[test]
    fn parametro_composto_sai_por_mut_e_reusa_referencia_no_corpo() {
        let source = r#"function dobra_primeiro(xs: {integer}): nil
    xs[1] = xs[1] * 2
end

function main(args: {string}): integer
    local v: {integer} = {1, 2}
    dobra_primeiro(v)
    return v[1]
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("pub fn titan_dobra_primeiro(xs: &mut Vec<i64>)"));
        // Dentro do corpo, `xs` já é a referência — sem `&mut xs` duplicado.
        assert!(rust.contains("titan_runtime::array_set(xs, titan_idx, titan_val);"));
        assert!(rust.contains("titan_runtime::array_get(xs, 1)"));
        // No chamador, `v` é uma local dona — precisa do empréstimo.
        assert!(rust.contains("titan_dobra_primeiro(&mut v);"));
    }

    /// Prova a decisão 1 (semântica de valor): `local b = a; b[1] = 9` não
    /// deve alterar `a` — `b` nasce de um `.clone()` explícito.
    #[test]
    fn atribuicao_de_array_clona_e_preserva_original() {
        let source = r#"function main(args: {string}): integer
    local a: {integer} = {1, 2, 3}
    local b: {integer} = a
    b[1] = 999
    return a[1]
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let mut b: Vec<i64> = a.clone();"));
        let (avisos, output) = compila_e_executa(&rust, "t30-clone-array");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(output.status.code(), Some(1));
    }

    /// Critério de aceite do T30 (PRD.md): array criado/indexado/escrito/`#`,
    /// record construído/campo lido/escrito, map criado/consultado, função
    /// que ordena um array **in-place** (decisão 4) e `local b = a; b[1] = 9`
    /// não altera `a` (decisão 1) — tudo com `rustc` de verdade, sem
    /// warnings.
    #[test]
    fn t30_compila_e_roda_arrays_records_maps_sem_warnings() {
        let source = r#"record Ponto
    x: integer
    y: integer
end

function ordena_dois(xs: {integer}): nil
    if xs[1] > xs[2] then
        local tmp: integer = xs[1]
        xs[1] = xs[2]
        xs[2] = tmp
    end
end

function main(args: {string}): integer
    local original: {integer} = {5, 1, 3}
    local copia: {integer} = original
    copia[1] = 999
    print("original: " .. original[1])
    print("copia: " .. copia[1])

    local par: {integer} = {5, 1}
    ordena_dois(par)
    print("par1: " .. par[1])
    print("par2: " .. par[2])

    local p: Ponto = {x = 1, y = 2}
    p.x = 10
    print("p.x: " .. p.x)
    print("p.y: " .. p.y)

    local m: {string: integer} = {["a"] = 1}
    m["b"] = 2
    print("m.a: " .. m["a"])
    print("m.b: " .. m["b"])

    print("len: " .. #par)
    print("slen: " .. #"abcde")

    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "t30-completo");

        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );

        let esperado = "original: 5\n\
                        copia: 999\n\
                        par1: 1\n\
                        par2: 5\n\
                        p.x: 10\n\
                        p.y: 2\n\
                        m.a: 1\n\
                        m.b: 2\n\
                        len: 2\n\
                        slen: 5\n";
        assert_eq!(String::from_utf8_lossy(&output.stdout), esperado);
        assert_eq!(output.status.code(), Some(0));
    }

    /// Regressão: escrita através de um composto **aninhado** (a base de
    /// `Index`/`Field`/argumento é ela mesma um `Index`) não pode passar
    /// pelo `array_get`/`map_get` que clonam — `&mut array_get(...)`
    /// emprestaria um temporário e a escrita se perderia silenciosamente,
    /// sem erro de compilação nem panic. Cobre os quatro casos que
    /// `emit_place_mut`/`emit_place_expr` existem para resolver: array de
    /// array, map de array, array de record (escrita de campo via índice) e
    /// elemento indexado composto passado como argumento `&mut`.
    #[test]
    fn escrita_atraves_de_composto_aninhado_alcanca_a_raiz() {
        let source = r#"record Ponto
    x: integer
    y: integer
end

function dobra_primeiro(xs: {integer}): nil
    xs[1] = xs[1] * 2
end

function main(args: {string}): integer
    local mat: {{integer}} = {{1, 2}, {3, 4}}
    mat[1][1] = 99
    print("mat11: " .. mat[1][1])

    local mm: {string: {integer}} = {["a"] = {1, 2}}
    mm["a"][1] = 77
    print("mma1: " .. mm["a"][1])

    local pontos: {Ponto} = {{x = 1, y = 2}, {x = 3, y = 4}}
    pontos[1].x = 55
    print("p1x: " .. pontos[1].x)

    dobra_primeiro(mat[2])
    print("mat21: " .. mat[2][1])

    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "t30-aninhado");

        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );

        let esperado = "mat11: 99\n\
                        mma1: 77\n\
                        p1x: 55\n\
                        mat21: 6\n";
        assert_eq!(String::from_utf8_lossy(&output.stdout), esperado);
        assert_eq!(output.status.code(), Some(0));
    }

    /// Regressão: `emit_place_expr` do braço `Index` produzia `*chamada`
    /// sem parênteses — correto isolado (`*array_get_mut(..)`), mas quebrado
    /// assim que usado como `base` de um `Field` (`caixas[1].itens`), porque
    /// `.` tem precedência maior que `*` prefixo em Rust:
    /// `*array_get_mut(&mut caixas, 1).itens` desreferenciava o **campo**
    /// (`Vec<i64>` → `[i64]`, incompatível com `array_set`/parâmetro de
    /// função) em vez do resultado da chamada (`Caixa` → `.itens`). Cobre
    /// também o caso simétrico do parâmetro (`Var` em `ctx`): escrever num
    /// campo de um parâmetro composto (`p.x = ..` com `p: Ponto`) e passar
    /// o campo array de um elemento indexado como argumento `&mut` de outra
    /// função.
    #[test]
    fn campo_de_elemento_indexado_e_campo_de_parametro_resolvem_lugar_correto() {
        let source = r#"record Ponto
    x: integer
    y: integer
end

record Caixa
    itens: {integer}
end

function move(p: Ponto): nil
    p.x = p.x + 1
end

function dobra_primeiro(xs: {integer}): nil
    xs[1] = xs[1] * 2
end

function main(args: {string}): integer
    local caixas: {Caixa} = {{itens = {1, 2}}, {itens = {3, 4}}}
    caixas[1].itens[1] = 100
    print("c1i1: " .. caixas[1].itens[1])

    dobra_primeiro(caixas[2].itens)
    print("c2i1: " .. caixas[2].itens[1])

    local p: Ponto = {x = 1, y = 2}
    move(p)
    print("p.x: " .. p.x)

    return 0
end"#;
        let rust = generate_source(source);
        let (avisos, output) = compila_e_executa(&rust, "t30-campo-de-indexado");

        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );

        let esperado = "c1i1: 100\nc2i1: 6\np.x: 2\n";
        assert_eq!(String::from_utf8_lossy(&output.stdout), esperado);
        assert_eq!(output.status.code(), Some(0));
    }

    // ---- T42: emissão de chamada qualificada e de método ------------------
    //
    // Estes testes checam só o Rust **emitido** (`generate_source`), não a
    // compilação real — `compila_e_executa` linka apenas `titan-runtime`, e
    // `titan_data::*` puxaria `polars` (custo de build alto, PRD.md T41) só
    // para provar texto que já é conferível estaticamente.

    #[test]
    fn chamada_de_modulo_emite_caminho_qualificado_do_runtime() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    return 0
end"#;
        let rust = generate_source(source);

        assert!(
            rust.contains(r#"titan_data::read_csv(&"v.csv".to_string())"#),
            "esperava chamada qualificada de módulo no Rust gerado:\n{rust}"
        );
        // `Opaque` mapeado para o `rust_path` da capability, não o nome
        // Titan cru (`rust_type_name`, T42).
        assert!(
            rust.contains("let df: titan_data::DataFrame = titan_data::read_csv"),
            "esperava tipo opaco mapeado para titan_data::DataFrame:\n{rust}"
        );
    }

    #[test]
    fn chamada_de_metodo_emite_receptor_por_referencia_mutavel() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df.soma("valor")
    return 0
end"#;
        let rust = generate_source(source);

        // Receptor (`df`, variável local dona de um `Opaque`) por
        // `emit_place_mut` — `Opaque` é composto (T42), então o lugar é
        // `&mut df` (não `df` cru: só parâmetro composto já é `&mut T`).
        assert!(
            rust.contains(r#"titan_data::soma(&mut df, &"valor".to_string())"#),
            "esperava método emitido com receptor por &mut e argumento string:\n{rust}"
        );
    }

    #[test]
    fn variavel_de_tipo_opaco_como_parametro_e_mut_por_referencia() {
        // `Opaque` entra em `is_composite` (T42, decisão 8 do PRD.md):
        // receber um `data.DataFrame` como parâmetro de função Titan segue
        // a mesma ABI `&mut T` de array/map/record (`rust_param_type_name`).
        let source = r#"import data

function processa(df: data.DataFrame): nil
    local total: float = df.soma("valor")
end

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    processa(df)
    return 0
end"#;
        let rust = generate_source(source);

        assert!(
            rust.contains("fn titan_processa(df: &mut titan_data::DataFrame)"),
            "esperava parâmetro opaco por &mut titan_data::DataFrame:\n{rust}"
        );
        // Argumento de chamada Titan (não builtin/módulo/método) para
        // parâmetro composto sai por `emit_place_mut` também — `df` é
        // variável local **dona** (não um parâmetro já `&mut T`), então o
        // lugar é `&mut df` (mesma regra de qualquer array/map/record local
        // passado a outra função, T30).
        assert!(
            rust.contains("titan_processa(&mut df)"),
            "esperava argumento de chamada Titan emprestado por &mut df:\n{rust}"
        );
    }

    /// A ABI de argumentos por-parâmetro (risco 3 do PRD.md, T42): antes da
    /// generalização, `emit_call` passava *todos* os argumentos de builtin
    /// por `borrow_runtime_str`, o que só estava correto porque `print`
    /// (único builtin) recebe exclusivamente `string`. Prova diretamente em
    /// [`emit_args_by_param`] — sem depender de a stdlib ganhar um builtin
    /// de assinatura mista de verdade — que um `integer` na assinatura sai
    /// pela posição delimitada normal (`42`), não por `&42.to_string()`
    /// (que só é correto para os builtins de hoje, todos `&str`).
    #[test]
    fn t130_campo_string_lido_para_um_slot_e_clonado() {
        let rust = generate_source(
            "record P\n    nome: string\nend\n\
             function copia(p: P): P\n    local q: P = {nome = p.nome}\n    local s = p.nome\n    q.nome = s\n    return q\nend\n\
             function main(args: {string}): integer\n    return 0\nend\n",
        );
        assert!(rust.contains("P { nome: p.nome.clone() }"), "{rust}");
        assert!(rust.contains("let s: String = p.nome.clone();"), "{rust}");
    }

    #[test]
    fn t133_opcional_com_buffer_lido_de_um_lugar_e_clonado() {
        let rust = generate_source(
            "enum Cor\n    Azul\nend\n\
             record R\n    nome: string?\n    cor: Cor?\n    n: integer?\nend\n\
             function f(r: R): integer\n    local a? = r.nome\n    local c? = r.cor\n    local b? = a\n    local k? = r.n\n    return 0\nend\n\
             function main(args: {string}): integer\n    return 0\nend\n",
        );
        for trecho in [
            "= r.nome.clone();",
            "= r.cor.clone();",
            "= a.clone();",
        ] {
            assert!(rust.contains(trecho), "faltou '{trecho}':\n{rust}");
        }
        // `integer?` é `Copy`: nada de clone.
        assert!(rust.contains("= r.n;"), "{rust}");
    }

    #[test]
    fn t137_rota_web_que_devolve_componente_desenha_dentro_da_protecao() {
        let rust = generate_source(
            "componente Pagina\n    prop n: integer\n    visao \"p.html\"\nend\n\
             function titan_render_pagina(props: Pagina, titan_filhos: string): string\n    return \"\" .. props.n\nend\n\
             function p(): Pagina\n    return {n = 1}\nend\n\
             function q(n: integer): Pagina?\n    return nil\nend\n\
             rotas web\n    get \"/p\" -> p\n    get \"/q/{n}\" -> q\nend\n",
        );
        for trecho in [
            "titan_web::protegido(async move { { let mut v_titan = super::titan_p(); Ok::<_, titan_runtime::Erro>(super::titan_titan_render_pagina(&mut v_titan, String::new())) } }).await",
            "titan_web::responde(&id_titan, resultado, |v: String| titan_web::pagina(&v, &crate::TITAN_CLIENTE))",
            "v_titan.map(|mut p| super::titan_titan_render_pagina(&mut p, String::new()))",
            "|v: Option<String>| match v { Some(h) => titan_web::pagina(&h, &crate::TITAN_CLIENTE), None => titan_web::nao_encontrado() }",
        ] {
            assert!(rust.contains(trecho), "faltou '{trecho}':\n{rust}");
        }
    }

    #[test]
    fn t139_tela_responde_props_ou_pagina_e_serve_o_cliente() {
        let rust = generate_source(
            "componente Pagina\n    prop n: integer\n    visao \"p.html\"\nend\n\
             function titan_render_pagina(props: Pagina, titan_filhos: string): string\n    return \"\" .. props.n\nend\n\
             function p(): Pagina\n    return {n = 1}\nend\n\
             function q(n: integer): Pagina?\n    return nil\nend\n\
             function s(): string\n    return \"s\"\nend\n\
             rotas web\n    get \"/p\" -> p como tela\n    get \"/q/{n}\" -> q como tela\n    get \"/s\" -> s\nend\n",
        );
        for trecho in [
            "let quer_props_titan = pedido.quer_props();",
            "let h_titan = if quer_props_titan { None } else { Some(super::titan_titan_render_pagina(&mut v_titan, String::new())) }; (v_titan, h_titan)",
            "|r| titan_web::tela(r, \"app.js\", \"Pagina\", &crate::TITAN_CLIENTE)",
            "|r| titan_web::tela_opcional(r, \"app.js\", \"Pagina\", &crate::TITAN_CLIENTE)",
            "if pedido.quer_props() {\n            return titan_web::navegacao_completa();",
            "let rotas = titan_web::com_cliente(rotas, &crate::TITAN_CLIENTE);",
        ] {
            assert!(rust.contains(trecho), "faltou '{trecho}':\n{rust}");
        }
    }

    #[test]
    fn t130_programa_com_rotas_gera_o_servidor_e_nao_o_shim() {
        let rust = generate_source(
            "import web\n\
             local n: integer = 0\n\
             function conta(passo: integer?): integer\n    if passo ~= nil then\n        n = n + passo\n    end\n    return n\nend\n\
             function pagina(nome: string, req: web.Requisicao): string\n    return nome .. req.metodo()\nend\n\
             rotas api\n    post \"/conta\" -> conta\nend\n\
             rotas web\n    get \"/p/{nome}\" -> pagina\nend\n",
        );
        for trecho in [
            "mod titan_servidor {",
            ".route(\"/conta\", titan_web::axum::routing::post(rota_0))",
            ".route(\"/p/{nome}\", titan_web::axum::routing::get(rota_1))",
            ".with_state(titan_web::compartilhar(crate::Estado::novo()))",
            "let mut p_passo: Option<i64> = pedido.query(\"passo\", &mut erros);",
            "titan_web::com_estado(&estado, async move |estado_titan: &mut crate::Estado| { Ok::<_, titan_runtime::Erro>(super::titan_conta(p_passo, estado_titan)) }).await",
            "let mut p_nome: String = match pedido.caminho_texto(\"nome\") { Ok(v) => v, Err(r) => return r };",
            "let mut p_req: titan_web::Requisicao = pedido.requisicao();",
            "titan_web::protegido(async move { Ok::<_, titan_runtime::Erro>(super::titan_pagina(p_nome, &mut p_req)) }).await",
            "|v: String| titan_web::html(&v)",
            "None | Some(\"servir\") => titan_web::iniciar(titan_servidor::app()),",
        ] {
            assert!(rust.contains(trecho), "falta {trecho:?} em:\n{rust}");
        }
        assert!(!rust.contains("titan_main"), "{rust}");
    }

    #[test]
    fn emit_args_by_param_usa_a_posicao_certa_por_tipo_do_parametro() {
        let loc = crate::ast::Loc { line: 0, col: 0 };
        let ctx = EmitCtx {
            qual: Qualificacao::default(),
            params: HashSet::new(),
            boxed: BoxedFields::new(),
            efeitos: Rc::new(TabelaDeEfeitos::default()),
            funcao: Inferido::default(),
            json: false,
            banco: false,
            validaveis: Rc::new(HashSet::new()),
            copia_estado: std::cell::Cell::new(false),
        };
        let args = vec![
            TypedExp {
                loc,
                ty: Type::Integer,
                kind: TypedExpKind::Integer(42),
            },
            TypedExp {
                loc,
                ty: Type::String,
                kind: TypedExpKind::String("oi".to_string()),
            },
        ];
        let params = [Type::Integer, Type::String];

        let rendered = emit_args_by_param(&args, &params, &ctx);

        assert_eq!(rendered, vec!["42", r#"&"oi".to_string()"#]);
    }

    // ---- T61: bitwise e `//` -------------------------------------------

    /// Os critérios de aceite da T61 em execução real: `7 // 2` → 3,
    /// **`-7 // 2` → -4** (piso, não truncagem), `5 & 3` → 1, `5 | 3` → 7,
    /// `5 ~ 3` → 6 (XOR), `1 << 10` → 1024, `~0` → -1. Um programa só,
    /// compilado com o rustc de verdade e conferido por stdout. Os
    /// parênteses em volta dos bitwise não são decoração: na cascata do
    /// Titan (T60, fiel a `parser.lua:369-395`) `..` liga **mais forte**
    /// que `&`/`|`/`~`/`<<`/`>>`, então `"and=" .. 5 & 3` seria
    /// `("and=" .. 5) & 3` — string num operando bitwise, erro de tipo.
    #[test]
    fn t61_bitwise_e_divisao_inteira_compilam_e_rodam_sem_warnings() {
        let source = r#"function main(args: {string}): integer
    print("7//2=" .. 7 // 2)
    print("-7//2=" .. -7 // 2)
    print("7//-2=" .. 7 // -2)
    print("-7//-2=" .. -7 // -2)
    print("7.0//2=" .. 7.0 // 2)
    print("-7.0//2=" .. -7.0 // 2)
    print("and=" .. (5 & 3))
    print("or=" .. (5 | 3))
    print("xor=" .. (5 ~ 3))
    print("shl=" .. (1 << 10))
    print("shr=" .. (1024 >> 10))
    print("not=" .. ~0)
    return 0
end"#;
        let rust = generate_source(source);

        let (avisos, output) = compila_e_executa(&rust, "t61_bitwise");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        let esperado = concat!(
            "7//2=3\n",
            // O critério que separa `//` do `/` do Rust, que daria -3.
            "-7//2=-4\n",
            "7//-2=-4\n",
            "-7//-2=3\n",
            "7.0//2=3\n",
            "-7.0//2=-4\n",
            "and=1\n",
            "or=7\n",
            "xor=6\n",
            "shl=1024\n",
            "shr=1\n",
            "not=-1\n",
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), esperado);
        assert_eq!(output.status.code(), Some(0));
    }

    /// Deslocamento com quantidade fora de `0..64` é legal no Titan (zera) e
    /// **overflow** no Rust — quando o rustc consegue provar, recusa a
    /// compilação com mensagem em inglês. Este teste é a prova de que o
    /// pipeline não deixa isso chegar ao rustc: a conta sai pelo runtime, e
    /// o programa roda.
    #[test]
    fn deslocamento_fora_da_faixa_roda_em_vez_de_quebrar_o_rustc() {
        let source = r#"function main(args: {string}): integer
    local n: integer = 64
    local m: integer = -10
    print("shl64=" .. (1 << n))
    print("shr64=" .. (1 >> n))
    print("negativo=" .. (1024 << m))
    print("logico=" .. (-1 >> 63))
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("titan_runtime::shl(1, n)"),
            "shift deveria sair pelo runtime:\n{rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t61_shift_faixa");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "shl64=0\nshr64=0\nnegativo=1\nlogico=1\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    /// `//` inteiro sai por `titan_runtime::idiv`, nunca pelo `/` cru do
    /// Rust; `//` float sai por `f64::floor` sobre a divisão comum.
    #[test]
    fn divisao_inteira_emite_idiv_do_runtime_e_floor_para_float() {
        let source = r#"function main(args: {string}): integer
    local a: integer = 7 // 2
    local b: float = 7.0 // 2.0
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let a: i64 = titan_runtime::idiv(7, 2);"),
            "esperava chamada a idiv, obteve:\n{rust}"
        );
        assert!(
            rust.contains("let b: f64 = f64::floor(7.0 / 2.0);"),
            "esperava floor para float, obteve:\n{rust}"
        );
    }

    /// `%` inteiro sai por `titan_runtime::imod` (resto por zero em
    /// português, sem `panic!`); `%` float segue o `%` do Rust (T124).
    #[test]
    fn resto_inteiro_emite_imod_do_runtime_e_float_fica_cru() {
        let source = r#"function main(args: {string}): integer
    local z: integer = 0
    local a: integer = 7 % z
    local b: float = 7.5 % 2.0
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("let a: i64 = titan_runtime::imod(7, z);"),
            "esperava chamada a imod, obteve:\n{rust}"
        );
        assert!(
            rust.contains("let b: f64 = 7.5 % 2.0;"),
            "esperava % cru para float, obteve:\n{rust}"
        );
    }

    /// O cruzamento de símbolos que a T61 precisa acertar: Titan `~`
    /// binário (XOR) vira `^` do Rust, Titan `^` (potência) vira `.powf`, e
    /// Titan `~` unário (NOT) vira `!`.
    #[test]
    fn til_e_circunflexo_nao_se_confundem_na_emissao() {
        let source = r#"function main(args: {string}): integer
    local xor: integer = 5 ~ 3
    local pot: float = 5.0 ^ 3.0
    local nao: integer = ~0
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let xor: i64 = 5 ^ 3;"), "{rust}");
        assert!(
            rust.contains("let pot: f64 = (5.0 as f64).powf(3.0 as f64);"),
            "{rust}"
        );
        assert!(rust.contains("let nao: i64 = !0;"), "{rust}");
    }

    /// Bitwise em posição de operando continua parentetizado — a
    /// precedência do Titan (`|` mais frouxo que `&`, que é mais frouxo que
    /// os shifts) fica explícita no Rust gerado, sem depender de coincidir
    /// com a do Rust.
    #[test]
    fn precedencia_de_bitwise_sai_explicita_em_parenteses() {
        let source = r#"function main(args: {string}): integer
    local a: integer = 1 | 2 & 3
    local b: integer = 1 << 2 + 3
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("let a: i64 = 1 | (2 & 3);"), "{rust}");
        // O shift vira chamada, e a precedência aparece no argumento: o
        // `+` já foi agrupado pelo parser antes de virar operando.
        assert!(
            rust.contains("let b: i64 = titan_runtime::shl(1, 2 + 3);"),
            "{rust}"
        );
    }

    /// T63: `continue` do Titan emite literalmente `continue;` do Rust, sem
    /// label e sem laço auxiliar — e, dentro do `for`, o `continue;` aparece
    /// **depois** do incremento no texto, que é o que garante que voltar ao
    /// topo avance a variável de controle (ADR 0022).
    #[test]
    fn continue_emite_continue_do_rust_depois_do_incremento() {
        let source = r#"function main(args: {string}): integer
    for i = 1, 5 do
        if i == 2 then
            continue
        end
        print("corpo")
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("continue;"), "{rust}");
        let incremento = rust
            .find("i += titan_for_inc;")
            .expect("incremento emitido");
        let cont = rust.find("continue;").expect("continue emitido");
        assert!(incremento < cont, "incremento deve preceder o continue:\n{rust}");
    }

    /// No `while` o `continue;` também sai sem label: o `while` do Rust
    /// reavalia a condição ao voltar ao topo, igual ao do Titan.
    #[test]
    fn continue_em_while_emite_continue_sem_label() {
        let source = r#"function main(args: {string}): integer
    local i: integer = 0
    while i < 5 do
        i = i + 1
        continue
    end
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("continue;"), "{rust}");
        assert!(!rust.contains("'titan"), "sem label:\n{rust}");
    }

    /// T64: `repeat corpo until cond` vira `loop { corpo; if cond { break; }
    /// }` — o `loop` do Rust é o único laço sem teste no topo, que é
    /// exatamente a semântica do `repeat`.
    #[test]
    fn repeat_emite_loop_com_teste_no_fim() {
        let source = r#"function main(args: {string}): integer
    local n: integer = 0
    repeat
        n = n + 1
    until n > 3
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("loop {"), "{rust}");
        // O teste sai **depois** do corpo, e não antes: é isso que faz o
        // laço rodar ao menos uma vez.
        let corpo = rust.find("n = n + 1;").expect("corpo emitido");
        let teste = rust.find("if n > 3 {").expect("teste do until emitido");
        assert!(corpo < teste, "corpo deve preceder o teste:\n{rust}");
        assert!(rust.contains("break;"), "{rust}");
        // Sem `while` nem flag de primeira iteração: o `loop` já dá isso de
        // graça, diferente do `for` (ADR 0022).
        assert!(!rust.contains("titan_for_primeira"), "{rust}");
    }

    /// Corpo e condição saem dentro das **mesmas** chaves, e não em blocos
    /// separados: um `local` do corpo referenciado pelo `until` precisa
    /// estar em escopo no Rust gerado, ou o `rustc` rejeitaria o programa.
    #[test]
    fn local_do_corpo_fica_visivel_para_o_teste_do_until() {
        let source = r#"function main(args: {string}): integer
    local n: integer = 0
    repeat
        local x: integer = n
        n = n + 1
    until x > 3
    return 0
end"#;
        let rust = generate_source(source);
        let decl = rust.find("let x: i64 = n;").expect("local emitido");
        let teste = rust.find("if x > 3 {").expect("teste do until emitido");
        assert!(decl < teste, "declaração deve preceder o teste:\n{rust}");
        // Mesma indentação = mesmo bloco: se o corpo saísse num `{ ... }`
        // próprio, o teste do `until` estaria um nível acima e `x` teria
        // saído de escopo no Rust gerado.
        assert!(
            rust.contains("        let x: i64 = n;") && rust.contains("        if x > 3 {"),
            "corpo e teste em níveis distintos:\n{rust}"
        );
    }

    /// `break` e `continue` do usuário dentro de `repeat` saem sem label,
    /// como em qualquer outro laço (ADR 0023) — o `loop` do Rust os aceita
    /// sem caso especial.
    #[test]
    fn break_e_continue_dentro_de_repeat_saem_sem_label() {
        let source = r#"function main(args: {string}): integer
    local n: integer = 0
    repeat
        n = n + 1
        if n == 1 then
            continue
        end
        break
    until false
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("continue;"), "{rust}");
        assert!(!rust.contains("'titan"), "sem label:\n{rust}");
    }

    /// Critério de aceite da T66 no nível do texto emitido: a assinatura com
    /// dois retornos vira `-> (i64, i64)` e o `return a, b` vira uma tupla
    /// só. Os dois lados têm que casar — é justamente o par que a T65 deixou
    /// aberto, com o `.0` do ajuste apontando para uma tupla que ninguém
    /// produzia.
    #[test]
    fn dois_retornos_viram_tupla_na_assinatura_e_no_return() {
        let source = r#"function divmod(a: integer, b: integer): integer, integer
    return a // b, a % b
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("pub fn titan_divmod(a: i64, b: i64) -> (i64, i64) {"),
            "assinatura sem tupla:\n{rust}"
        );
        assert!(
            rust.contains("return (titan_runtime::idiv(a, b), titan_runtime::imod(a, b));"),
            "return sem tupla:\n{rust}"
        );
    }

    /// O outro lado da regra: **um** retorno continua exatamente como antes
    /// da T66. Rust tem tupla de um elemento (`(i64,)`), e emiti-la aqui
    /// seria uma mudança silenciosa em todo programa já existente — todo o
    /// resto da suíte de codegen depende de `-> i64` e `return 0;` crus.
    #[test]
    fn um_retorno_so_nao_vira_tupla_de_um() {
        let source = r#"function dobro(a: integer): integer
    return a * 2
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("pub fn titan_dobro(a: i64) -> i64 {"),
            "{rust}"
        );
        assert!(rust.contains("return a * 2;"), "{rust}");
        assert!(!rust.contains("(i64,)"), "tupla de um elemento:\n{rust}");
    }

    /// `nil` continua `()`: sem `->` na assinatura (escrevê-lo faria o lint
    /// `unused_unit` do rustc reclamar) e `return ();` no corpo, o mesmo de
    /// antes da T66.
    #[test]
    fn retorno_nil_continua_sem_seta_na_assinatura() {
        let source = r#"function nada(a: integer): nil
    print("x" .. a)
    return nil
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("pub fn titan_nada(a: i64) {"), "{rust}");
        assert!(!rust.contains("-> ()"), "seta para unit:\n{rust}");
        assert!(rust.contains("return ();"), "{rust}");
    }

    /// Composto dentro da tupla segue as regras do ADR 0006/0007: por
    /// **valor** na assinatura (`Vec<i64>`, nunca `&mut Vec<i64>` — o `&mut`
    /// é regra de parâmetro, e devolver referência a um local não
    /// compilaria) e com `.clone()` no componente cuja fonte é um lugar que
    /// sobrevive ao `return`. `string` na tupla sai dona, pela mesma regra
    /// de slot do retorno único (T24).
    #[test]
    fn composto_e_string_na_tupla_seguem_as_regras_de_slot() {
        let source = r#"function par(): {integer}, string
    local v: {integer} = {1, 2}
    local s: string = "a"
    return v, s
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("pub fn titan_par() -> (Vec<i64>, String) {"),
            "composto na tupla deveria sair por valor:\n{rust}"
        );
        assert!(
            !rust.contains("&mut Vec<i64>)"),
            "`&mut` é regra de parâmetro, não de retorno:\n{rust}"
        );
        assert!(
            rust.contains("return (v.clone(), s.clone());"),
            "componentes sem a regra de clone:\n{rust}"
        );
    }

    /// O canto do ADR 0007 dentro da tupla: devolver um **parâmetro**
    /// composto. No corpo, `xs` é `&mut Vec<i64>`; como componente de um
    /// retorno por valor ele precisa virar dono, e é `precisa_clone` (ADR
    /// 0006) que já cuida disso — sem o `.clone()`, o rustc recusaria
    /// devolver um `&mut` emprestado como `Vec<i64>`.
    #[test]
    fn parametro_composto_devolvido_na_tupla_vira_dono() {
        let source = r#"function eco(xs: {integer}): {integer}, integer
    return xs, #xs
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(
            rust.contains("pub fn titan_eco(xs: &mut Vec<i64>) -> (Vec<i64>, i64) {"),
            "parâmetro por `&mut`, retorno por valor:\n{rust}"
        );
        assert!(
            rust.contains("return (xs.clone(), titan_runtime::array_len(xs));"),
            "parâmetro composto na tupla sem `.clone()`:\n{rust}"
        );
    }

    /// `nil` **dentro** da tupla é o único ponto onde os dois braços de
    /// `rust_rettype_name` se encostam: `: nil` sozinho apaga a seta da
    /// assinatura, mas `: integer, nil` é uma lista de dois, e o `nil` vira
    /// um componente `()` como qualquer outro tipo. O rustc aceita `(i64,
    /// ())` sem reclamar — é `-> ()` sozinho que dispararia `unused_unit`.
    #[test]
    fn nil_dentro_da_tupla_vira_componente_unit() {
        let source = r#"function f(): integer, nil
    return 1, nil
end
function main(args: {string}): integer
    return 0
end"#;
        let rust = generate_source(source);
        assert!(rust.contains("pub fn titan_f() -> (i64, ()) {"), "{rust}");
        assert!(rust.contains("return (1, ());"), "{rust}");
    }

    /// O ajuste da T65 (`Adjust`) e o enésimo valor (`Extra`) indexam a
    /// tupla que a T66 passou a produzir. `Extra` ainda não tem sintaxe de
    /// fonte — só a multi-atribuição da T67 o produzirá —, então o nó é
    /// trocado à mão sobre a árvore já tipada, o mesmo recurso que o teste
    /// de `ExpExtra` no checker (T65) usa.
    #[test]
    fn ajuste_e_extra_indexam_a_tupla_do_retorno() {
        let source = r#"function divmod(a: integer, b: integer): integer, integer
    return a // b, a % b
end
function main(args: {string}): integer
    local q: integer = divmod(7, 2)
    return q
end"#;
        let tokens = lex(source).expect("erro léxico inesperado");
        let program = parse(&tokens).expect("erro sintático inesperado");
        let mut typed = check(&program).expect("erro de tipo inesperado");

        let rust = generate(&typed.program).expect("erro de geração inesperado");
        assert!(
            rust.contains("let q: i64 = titan_divmod(7, 2).0;"),
            "ajuste não indexou a tupla:\n{rust}"
        );

        // Troca o `Adjust` do inicializador de `q` por um `Extra` de índice
        // 1: o segundo valor de retorno, o que a T67 vai desestruturar.
        let TypedTopLevel::Func { body, .. } = &mut typed.program[1] else {
            panic!("esperava `main` como segunda declaração");
        };
        let TypedStat::Block { stats, .. } = body.as_mut() else {
            panic!("esperava bloco no corpo de `main`");
        };
        let TypedStat::Decl { value, .. } = &mut stats[0] else {
            panic!("esperava a declaração de `q` como primeiro comando");
        };
        let TypedExpKind::Adjust(chamada) = &value.kind else {
            panic!("esperava `Adjust`, obteve {:?}", value.kind);
        };
        value.kind = TypedExpKind::Extra {
            exp: chamada.clone(),
            index: 1,
        };

        let rust = generate(&typed.program).expect("erro de geração inesperado");
        assert!(
            rust.contains("let q: i64 = titan_divmod(7, 2).1;"),
            "`Extra` não indexou o segundo valor da tupla:\n{rust}"
        );
    }
    // ---- T67: multi-assign e declaração múltipla -----------------------

    /// A armadilha central da tarefa, no texto emitido: `a, b = b, a`
    /// precisa avaliar **todo** o lado direito antes de escrever em
    /// qualquer alvo. Emitir `a = b; b = a;` — a tradução ingênua — daria
    /// `a == b`, um bug silencioso que nenhuma checagem de tipo pegaria.
    #[test]
    fn swap_passa_por_temporarios_antes_de_qualquer_escrita() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local a: integer = 1\n\
             \x20   local b: integer = 2\n\
             \x20   a, b = b, a\n\
             \x20   return 0\n\
             end",
        );
        let esperado = "let titan_multi_0 = b;\n    \
                        let titan_multi_1 = a;\n    \
                        a = titan_multi_0;\n    \
                        b = titan_multi_1;";
        assert!(
            rust.contains(esperado),
            "o swap não passou por temporários:\n{rust}"
        );
    }

    /// A desestruturação da tupla da T66 sai num `let` de padrão só, e cada
    /// alvo recebe o seu componente.
    #[test]
    fn declaracao_multipla_desestrutura_a_tupla_num_let_so() {
        let rust = generate_source(
            "function divmod(a: integer, b: integer): integer, integer\n\
             \x20   return a // b, a % b\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local q, r = divmod(7, 2)\n\
             \x20   return q + r\n\
             end",
        );
        assert!(
            rust.contains("let (titan_multi_0, titan_multi_1) = titan_divmod(7, 2);"),
            "tupla não desestruturada:\n{rust}"
        );
        assert!(rust.contains("let q: i64 = titan_multi_0;"), "{rust}");
        assert!(rust.contains("let r: i64 = titan_multi_1;"), "{rust}");
    }

    /// Só o alvo reatribuído sai `let mut` — o fix-up marca cada alvo por
    /// si, e `unused_mut` no Rust gerado seria warning.
    #[test]
    fn so_o_alvo_reatribuido_sai_mutavel() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local a: integer, b: integer = 1, 2\n\
             \x20   a = a + b\n\
             \x20   return a\n\
             end",
        );
        assert!(rust.contains("let mut a: i64 = titan_multi_0;"), "{rust}");
        assert!(rust.contains("let b: i64 = titan_multi_1;"), "{rust}");
    }

    /// Alvos compostos entram pelo mesmo caminho do single-target:
    /// `array_set` para `v[i]` e escrita direta para `p.campo` — com os
    /// valores já nos temporários, de modo que o swap também vale ali.
    #[test]
    fn alvos_compostos_da_atribuicao_multipla_usam_o_caminho_de_sempre() {
        let rust = generate_source(
            "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer} = {10, 20}\n\
             \x20   v[1], v[2] = v[2], v[1]\n\
             \x20   local p: Ponto = {x = 1, y = 2}\n\
             \x20   p.x, p.y = p.y, p.x\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("let titan_val = titan_multi_0;")
                && rust.contains("titan_runtime::array_set(&mut v, titan_idx, titan_val);"),
            "`v[i]` não passou por array_set:\n{rust}"
        );
        assert!(
            rust.contains("(&mut p).x = titan_multi_0;")
                && rust.contains("(&mut p).y = titan_multi_1;"),
            "`p.campo` não recebeu dos temporários:\n{rust}"
        );
    }

    /// `string` e composto desestruturados de uma chamada chegam **donos**
    /// aos alvos: a tupla devolvida já é dona dos componentes, então nada
    /// de `.clone()` extra na desestruturação.
    #[test]
    fn desestruturacao_de_string_e_composto_nao_reclona() {
        let rust = generate_source(
            "function rotula(n: integer): string, {integer}\n\
             \x20   return \"rot\", {n, n + 1}\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local s, w = rotula(5)\n\
             \x20   return #w\n\
             end",
        );
        assert!(
            rust.contains("let (titan_multi_0, titan_multi_1) = titan_rotula(5);"),
            "{rust}"
        );
        assert!(rust.contains("let s: String = titan_multi_0;"), "{rust}");
        assert!(rust.contains("let w: Vec<i64> = titan_multi_1;"), "{rust}");
    }

    /// O critério de aceite da T67 em execução real, com o rustc de
    /// verdade: o swap troca, `divmod` dá 3 e 1, e nada disso gera warning.
    #[test]
    fn t67_multi_assign_compila_e_roda_sem_warnings() {
        let rust = generate_source(
            "function divmod(a: integer, b: integer): integer, integer\n\
             \x20   return a // b, a % b\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local a: integer = 1\n\
             \x20   local b: integer = 2\n\
             \x20   a, b = b, a\n\
             \x20   print(\"swap-\" .. a .. \"-\" .. b)\n\
             \x20   local q, r = divmod(7, 2)\n\
             \x20   print(\"divmod-\" .. q .. \"-\" .. r)\n\
             \x20   local s: string = \"um\"\n\
             \x20   local t: string = \"dois\"\n\
             \x20   s, t = t, s\n\
             \x20   print(\"str-\" .. s .. \"-\" .. t)\n\
             \x20   local v: {integer} = {10, 20}\n\
             \x20   v[1], v[2] = v[2], v[1]\n\
             \x20   print(\"vetor-\" .. v[1] .. \"-\" .. v[2])\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "multi_assign");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "swap-2-1\ndivmod-3-1\nstr-dois-um\nvetor-20-10\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    /// T78: o lado **esquerdo** também é resolvido antes de qualquer
    /// escrita. Em `i, w[i] = 2, 999` o `w[i]` é o `i` de antes — mas as
    /// escritas são sequenciais, e ler o índice na hora da segunda pegaria o
    /// `i` que a primeira acabou de mudar, escrevendo em `w[2]` em vez de
    /// `w[1]`. Divergência silenciosa de Lua: compila, roda e dá outro
    /// resultado.
    #[test]
    fn t78_indice_do_alvo_e_calculado_antes_das_escritas() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local i: integer = 1\n\
             \x20   local w: {integer} = {100, 200}\n\
             \x20   i, w[i] = 2, 999\n\
             \x20   print(\"w-\" .. w[1] .. \"-\" .. w[2] .. \"-i\" .. i)\n\
             \x20   return 0\n\
             end",
        );
        // O índice vai para um temporário **antes** da escrita em `i`.
        let lugar = rust
            .find("let titan_lugar_1 = i;")
            .expect("índice pré-calculado");
        let escrita = rust.find("i = titan_multi_0;").expect("escrita em i");
        assert!(lugar < escrita, "índice deve preceder a escrita:\n{rust}");

        let (avisos, output) = compila_e_executa(&rust, "t78_lugar_indice");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "w-999-200-i2\n");
    }

    /// A mesma garantia quando o alvo é um **campo** sobre base indexada:
    /// `k, ps[k].x = 2, 99` escreve em `ps[1].x`, com o `k` de antes.
    #[test]
    fn t78_indice_da_base_do_campo_e_calculado_antes_das_escritas() {
        let rust = generate_source(
            "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local k: integer = 1\n\
             \x20   local ps: {Ponto} = {{x = 1, y = 1}, {x = 2, y = 2}}\n\
             \x20   k, ps[k].x = 2, 99\n\
             \x20   print(\"p-\" .. ps[1].x .. \"-\" .. ps[2].x .. \"-k\" .. k)\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("titan_runtime::array_get_mut(&mut ps, titan_lugar_1)"),
            "a base indexada deve usar o índice pré-calculado:\n{rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t78_lugar_campo");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "p-99-2-k2\n");
    }

    /// T78: palavra-chave do Rust que é identificador legítimo em Titan
    /// (`mod`, `let`, `type`, `ref`, ..) sai como identificador cru
    /// (`r#mod`) em vez de quebrar o rustc com um erro em inglês sobre
    /// código que o usuário não escreveu. Cobre de uma vez os lugares onde
    /// um nome do usuário é emitido: campo de record, local, parâmetro,
    /// variável de `for`, nome ligado por `match` e alvo de atribuição.
    #[test]
    fn t78_palavra_chave_do_rust_vira_identificador_cru() {
        let rust = generate_source(
            "record Caixa\n\
             \x20   type: integer\n\
             end\n\
             enum Coisa\n\
             \x20   Uma(integer)\n\
             end\n\
             function soma(mod: integer, let: integer): integer\n\
             \x20   return mod + let\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Caixa = { type = 1 }\n\
             \x20   c.type = 2\n\
             \x20   local struct: integer = soma(1, 2)\n\
             \x20   for loop = 1, 1 do\n\
             \x20       struct = struct + loop\n\
             \x20   end\n\
             \x20   local box: Coisa = Uma(9)\n\
             \x20   match box with\n\
             \x20       Uma(unsafe) then struct = struct + unsafe\n\
             \x20   end\n\
             \x20   print(\"kw-\" .. c.type .. \"-\" .. struct)\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("pub r#type: i64,"), "campo: {rust}");
        assert!(rust.contains("r#mod: i64"), "parâmetro: {rust}");
        assert!(rust.contains("let mut r#struct: i64"), "local: {rust}");
        assert!(rust.contains("let mut r#loop: i64"), "var do for: {rust}");
        assert!(rust.contains("r#unsafe"), "ligado do match: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t78_palavras_chave");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "kw-2-13\n");
    }

    /// Os quatro que o Rust proíbe **até** como identificador cru
    /// (`r#self` não existe) ganham sufixo em vez do prefixo.
    #[test]
    fn t78_nomes_sem_forma_crua_ganham_sufixo() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local self: integer = 1\n\
             \x20   local crate: integer = 2\n\
             \x20   local super: integer = 3\n\
             \x20   print(\"s-\" .. self .. crate .. super)\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("let self_titan: i64"), "{rust}");
        assert!(rust.contains("let crate_titan: i64"), "{rust}");
        assert!(rust.contains("let super_titan: i64"), "{rust}");

        let (avisos, output) = compila_e_executa(&rust, "t78_sem_forma_crua");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "s-123\n");
    }

    // ---- T69: `Option` no Rust gerado ---------------------------------

    #[test]
    fn t69_tipo_opcional_vira_option() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = nil\n\
             \x20   if x ~= nil then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("let x: Option<i64> = None;"), "{rust}");
    }

    /// `nil` só vira `None` quando o destino é opcional — o `nil` do tipo
    /// `nil` continua `()`, que é o que a função sem retorno devolve.
    #[test]
    fn t69_valor_do_tipo_base_vira_some() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 10\n\
             \x20   if x ~= nil then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("let x: Option<i64> = Some(10);"), "{rust}");
    }

    /// `Some(...)` é um slot como outro qualquer: a `string` de dentro sai
    /// dona, senão o valor de fora sairia movido.
    #[test]
    fn t69_some_de_string_clona_o_valor_de_dentro() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local t: string = \"oi\"\n\
             \x20   local s: string? = t\n\
             \x20   if s ~= nil then\n\
             \x20       print(s)\n\
             \x20   end\n\
             \x20   print(t)\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("let s: Option<String> = Some(t.clone());"),
            "{rust}"
        );
    }

    /// O teste de presença vira método sobre o opcional — `x != ()` nem
    /// compilaria.
    #[test]
    fn t69_teste_de_presenca_vira_is_some_e_is_none() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   if x == nil then\n\
             \x20       print(\"vazio\")\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("if x.is_some() {"), "{rust}");
        assert!(rust.contains("if x.is_none() {"), "{rust}");
        assert!(!rust.contains("x != ()"), "{rust}");
    }

    /// O lado direito do `and` lê o nome que a esquerda estreitou (T68): em
    /// Rust ele é desembrulhado num bloco, como no ramo. Achado na T168
    /// (`p ~= nil and not ja_avaliou(p.id, ...)` não compilava).
    #[test]
    fn t168_estreitamento_no_and_desembrulha_no_lado_direito() {
        let rust = generate_source(
            "record P\n    id: integer\nend\n\
             function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   local p: P? = {id = 3}\n\
             \x20   if x ~= nil and p ~= nil and p.id > x then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   if x ~= nil and x > 0 and x < 9 then\n\
             \x20       print(\"ok\")\n\
             \x20   end\n\
             \x20   if x ~= nil and true then\n\
             \x20       print(\"sem leitura\")\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("if ((x.is_some()) && (p.is_some())) && ({ let x: i64 = x.clone().unwrap(); let p: P = \
                           p.clone().unwrap(); p.id > x }) {"),
            "{rust}"
        );
        assert!(
            rust.contains("if ((x.is_some()) && ({ let x: i64 = x.clone().unwrap(); x > 0 })) && ({ let x: i64 = \
                           x.clone().unwrap(); x < 9 }) {"),
            "{rust}"
        );
        assert!(rust.contains("if (x.is_some()) && true {"), "{rust}");
    }

    /// `nil ~= x` estreita igual — a ordem dos operandos não muda a emissão.
    #[test]
    fn t69_teste_de_presenca_com_nil_do_lado_esquerdo() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   if nil ~= x then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("if x.is_some() {"), "{rust}");
    }

    /// Ramo que só **lê** o nome estreitado: ligação simples, sem `mut`,
    /// sem alias e sem write-back.
    #[test]
    fn t69_ramo_que_so_le_abre_ligacao_simples() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       print(\"\" .. x)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("let x: i64 = x.clone().unwrap();"), "{rust}");
        assert!(!rust.contains("titan_opt_x"), "{rust}");
    }

    /// A armadilha que a T68 registrou: atribuir dentro do ramo estreitado
    /// precisa alcançar a variável de fora, não a ligação nova.
    #[test]
    fn t69_atribuicao_no_ramo_estreitado_volta_para_a_variavel_externa() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       x = x + 10\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("let titan_opt_x: &mut Option<i64> = &mut x;"),
            "{rust}"
        );
        assert!(
            rust.contains("let mut x: i64 = titan_opt_x.clone().unwrap();"),
            "{rust}"
        );
        assert!(rust.contains("*titan_opt_x = Some(x);"), "{rust}");
    }

    /// Nome estreitado que o corpo nunca menciona não abre ligação nenhuma
    /// — um `let` não lido seria `unused_variables` no Rust gerado.
    #[test]
    fn t69_nome_estreitado_sem_uso_nao_abre_ligacao() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       print(\"presente\")\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(!rust.contains("let x: i64"), "{rust}");
    }

    /// Composto dentro de `Option` segue o ADR 0006/0007: o `Vec`/`HashMap`
    /// entra em `Option<...>` e o retorno sai por valor.
    #[test]
    fn t69_composto_dentro_de_opcional() {
        let rust = generate_source(
            "function f(): {integer}?\n\
             \x20   return nil\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer}? = f()\n\
             \x20   if v ~= nil then\n\
             \x20       print(\"\" .. #v)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains("pub fn titan_f() -> Option<Vec<i64>> {"),
            "{rust}"
        );
        assert!(
            rust.contains("let v: Vec<i64> = v.clone().unwrap();"),
            "{rust}"
        );
    }

    /// O critério de aceite da T69 em execução real: uma função que devolve
    /// `integer?`, um chamador que testa, e Rust gerado **sem warnings**.
    #[test]
    fn t69_opcional_compila_e_roda_sem_warnings() {
        let rust = generate_source(
            "function busca(v: {integer}, alvo: integer): integer?\n\
             \x20   local i: integer = 1\n\
             \x20   while i <= #v do\n\
             \x20       if v[i] == alvo then\n\
             \x20           return i\n\
             \x20       end\n\
             \x20       i = i + 1\n\
             \x20   end\n\
             \x20   return nil\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer} = {10, 20, 30}\n\
             \x20   local achou: integer? = busca(v, 20)\n\
             \x20   if achou ~= nil then\n\
             \x20       print(\"achou-\" .. achou)\n\
             \x20   end\n\
             \x20   local nao: integer? = busca(v, 99)\n\
             \x20   if nao == nil then\n\
             \x20       print(\"nao-achou\")\n\
             \x20   end\n\
             \x20   local s: string? = \"oi\"\n\
             \x20   if s ~= nil then\n\
             \x20       print(\"str-\" .. s)\n\
             \x20   end\n\
             \x20   local acc: integer? = 0\n\
             \x20   local i: integer = 1\n\
             \x20   while i <= 3 do\n\
             \x20       if acc ~= nil then\n\
             \x20           acc = acc + i\n\
             \x20       end\n\
             \x20       i = i + 1\n\
             \x20   end\n\
             \x20   if acc ~= nil then\n\
             \x20       print(\"acc-\" .. acc)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t69_opcional");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "achou-2\nnao-achou\nstr-oi\nacc-6\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    // ---- T70: cast `as` --------------------------------------------------

    /// O critério de aceite da T70, por **execução real**: `1 as float` é
    /// 1.0, `3.9 as integer` é 3 e `-3.9 as integer` é -3 — truncagem em
    /// direção a zero, não piso. O `//` da T61 daria -4 para o mesmo número,
    /// e é justamente essa diferença que o README documenta.
    #[test]
    fn t70_cast_numerico_executa_e_trunca_em_direcao_a_zero() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local a: float = 1 as float\n\
             \x20   local b: integer = 3.9 as integer\n\
             \x20   local c: integer = -3.9 as integer\n\
             \x20   local d: integer = -3 // 2\n\
             \x20   print(\"a-\" .. a)\n\
             \x20   print(\"b-\" .. b)\n\
             \x20   print(\"c-\" .. c)\n\
             \x20   print(\"d-\" .. d)\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t70_numerico");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        // `c` trunca (-3) enquanto `d`, que é o `//`, faz piso (-2 seria
        // truncagem; -2 é o piso de -1.5). Os dois lado a lado provam que as
        // duas operações não são a mesma.
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "a-1\nb-3\nc--3\nd--2\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    /// Subida e descida de `value` com primitivas, ponta a ponta.
    #[test]
    fn t70_value_sobe_e_desce_com_primitivas() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local i: value = 42 as value\n\
             \x20   local s: value = \"oi\" as value\n\
             \x20   local f: value = 2.5 as value\n\
             \x20   local b: value = true as value\n\
             \x20   print(\"i-\" .. (i as integer))\n\
             \x20   print(\"s-\" .. (s as string))\n\
             \x20   print(\"f-\" .. (f as float))\n\
             \x20   if (b as boolean) then\n\
             \x20       print(\"b-sim\")\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t70_value_primitivas");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "i-42\ns-oi\nf-2.5\nb-sim\n"
        );
        assert_eq!(output.status.code(), Some(0));
    }

    /// Composto e record sobem para `value` copiando elemento a elemento — e
    /// o original continua utilizável depois (ADR 0006: converter copia).
    #[test]
    fn t70_composto_e_record_sobem_para_value() {
        let rust = generate_source(
            "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function usa(v: value): integer\n\
             \x20   return 1\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local a: {integer} = {1, 2, 3}\n\
             \x20   local m: {string: integer} = {[\"a\"] = 1}\n\
             \x20   local p: Ponto = {x = 1, y = 2}\n\
             \x20   local n: integer = usa(a as value) + usa(m as value) + usa(p as value)\n\
             \x20   print(\"n-\" .. n)\n\
             \x20   print(\"a-\" .. a[1])\n\
             \x20   print(\"p-\" .. p.x)\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t70_value_composto");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "n-3\na-1\np-1\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// Descer para o tipo errado aborta em português, com código 1 e **sem**
    /// `panic!` cru do Rust vazando para o usuário.
    #[test]
    fn t70_descida_de_value_errada_aborta_em_portugues() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local s: value = \"oi\" as value\n\
             \x20   print(\"n-\" .. (s as integer))\n\
             \x20   return 0\n\
             end",
        );

        let (_, output) = compila_e_executa(&rust, "t70_value_descida_errada");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("`value` não guarda um integer: guarda um string"),
            "stderr inesperado: {stderr}"
        );
        assert!(!stderr.contains("panicked"), "vazou panic do Rust: {stderr}");
        assert_eq!(output.status.code(), Some(1));
    }

    /// `value` atravessa parâmetro e retorno, e o cast encadeia sem
    /// parênteses.
    #[test]
    fn t70_value_atravessa_funcao_e_cast_encadeia() {
        let rust = generate_source(
            "function embrulha(n: integer): value\n\
             \x20   return n as value\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local r: integer = embrulha(9) as integer\n\
             \x20   local e: value = 3 as float as value\n\
             \x20   print(\"r-\" .. r)\n\
             \x20   print(\"e-\" .. (e as float))\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t70_value_funcao");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "r-9\ne-3\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// `T?` sobe para `value` nos dois estados: preenchido vira
    /// `Value::Option`, vazio vira `Value::Nil` — `value` tem um "ausente" só.
    #[test]
    fn t70_opcional_sobe_para_value_nos_dois_estados() {
        let rust = generate_source(
            "function usa(v: value): integer\n\
             \x20   return 1\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local cheio: integer? = 7\n\
             \x20   local vazio: integer? = nil\n\
             \x20   local n: integer = usa(cheio as value) + usa(vazio as value)\n\
             \x20   print(\"n-\" .. n)\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t70_value_opcional");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "n-2\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// O cast de identidade não emite conversão nenhuma — nem `as i64`, nem
    /// chamada de runtime.
    #[test]
    fn t70_cast_de_identidade_nao_emite_conversao() {
        let rust = generate_source(
            "function main(args: {string}): integer\n\
             \x20   local x: integer = 5 as integer\n\
             \x20   return x\n\
             end",
        );
        assert!(rust.contains("let x: i64 = 5;"), "{rust}");
    }

    // ---- T73: `foreign function` -----------------------------------------

    #[test]
    fn t73_foreign_function_emite_bloco_extern_c() {
        let rust = generate_source(
            "foreign function abs(n: integer): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   return abs(-7)\n\
             end",
        );
        assert!(
            rust.contains("unsafe extern \"C\" {\n    fn abs(n: i64) -> i64;\n}"),
            "{rust}"
        );
    }

    /// O nome externo **não** passa pelo mangling: é o símbolo que o linker
    /// procura em libc. O `titan_` só vale para funções escritas em Titan.
    #[test]
    fn t73_foreign_function_nao_sofre_mangling() {
        let rust = generate_source(
            "foreign function abs(n: integer): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   return abs(-7)\n\
             end",
        );
        assert!(rust.contains("fn abs(n: i64) -> i64;"), "{rust}");
        assert!(!rust.contains("titan_abs"), "{rust}");
        // A função Titan ao lado continua manglada, para o contraste ficar
        // registrado em vez de subentendido.
        assert!(rust.contains("pub fn titan_main"), "{rust}");
    }

    #[test]
    fn t73_chamada_a_foreign_function_sai_dentro_de_unsafe() {
        let rust = generate_source(
            "foreign function abs(n: integer): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   return abs(-7)\n\
             end",
        );
        assert!(rust.contains("unsafe { abs(-7) }"), "{rust}");
    }

    /// Sem argumento `string`, nenhuma ligação temporária aparece — o
    /// `unsafe { ... }` sai limpo.
    #[test]
    fn t73_chamada_sem_string_nao_gera_ligacao_temporaria() {
        let rust = generate_source(
            "foreign function abs(n: integer): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   return abs(-7)\n\
             end",
        );
        assert!(!rust.contains("__titan_ffi_"), "{rust}");
    }

    /// `string` na fronteira vira `*const c_char` no `extern`, e a `CString`
    /// que o alimenta fica presa a uma ligação `let` — um `.as_ptr()` sobre
    /// temporário seria ponteiro pendurado.
    #[test]
    fn t73_string_na_fronteira_vira_c_char_com_cstring_viva() {
        let rust = generate_source(
            "foreign function strlen(s: string): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   return strlen(\"titan\")\n\
             end",
        );
        assert!(
            rust.contains("fn strlen(s: *const std::os::raw::c_char) -> i64;"),
            "{rust}"
        );
        assert!(
            rust.contains("let __titan_ffi_0 = titan_runtime::ffi_cstring("),
            "{rust}"
        );
        assert!(rust.contains("strlen(__titan_ffi_0.as_ptr())"), "{rust}");
    }

    /// Retorno `string` volta como ponteiro e é convertido dentro do mesmo
    /// `unsafe` — `ffi_string` checa o nulo e aborta em português.
    #[test]
    fn t73_retorno_string_passa_por_ffi_string() {
        let rust = generate_source(
            "foreign function getenv(nome: string): string\n\n\
             function main(args: {string}): integer\n\
             \x20   print(getenv(\"PATH\"))\n\
             \x20   return 0\n\
             end",
        );
        assert!(
            rust.contains(
                "fn getenv(nome: *const std::os::raw::c_char) -> *const std::os::raw::c_char;"
            ),
            "{rust}"
        );
        assert!(rust.contains("titan_runtime::ffi_string(getenv("), "{rust}");
    }

    /// Retorno omitido é o `void` do C: nenhum `->` no `extern`.
    #[test]
    fn t73_foreign_function_sem_retorno_nao_emite_seta() {
        let rust = generate_source(
            "foreign function sync()\n\n\
             function main(args: {string}): integer\n\
             \x20   sync()\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("fn sync();"), "{rust}");
    }

    /// O critério de aceite da T73: um `.titan` que chama a libc compila com
    /// `rustc` de verdade e imprime o valor certo. `abs(-7)` é `7`.
    #[test]
    fn t73_chamada_a_libc_compila_e_roda_com_o_valor_correto() {
        let rust = generate_source(
            "foreign function abs(n: integer): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   print(\"abs=\" .. abs(-7))\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t73_abs");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "abs=7\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// A ponta `string` da fronteira, ida e volta, também contra a libc de
    /// verdade: `strlen("titan")` é `5`.
    #[test]
    fn t73_string_na_fronteira_compila_e_roda_contra_a_libc() {
        let rust = generate_source(
            "foreign function strlen(s: string): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   print(\"n=\" .. strlen(\"titan\"))\n\
             \x20   return 0\n\
             end",
        );

        let (avisos, output) = compila_e_executa(&rust, "t73_strlen");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "n=5\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// `float` na fronteira é o `double` do C — `sqrt` da libm prova os dois
    /// sentidos de uma vez (argumento e retorno).
    #[test]
    fn t73_float_na_fronteira_compila_e_roda_contra_a_libm() {
        let rust = generate_source(
            "foreign function sqrt(x: float): float\n\n\
             function main(args: {string}): integer\n\
             \x20   print(\"r=\" .. sqrt(9.0))\n\
             \x20   return 0\n\
             end",
        );
        assert!(rust.contains("fn sqrt(x: f64) -> f64;"), "{rust}");

        let (avisos, output) = compila_e_executa(&rust, "t73_sqrt");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "r=3\n");
        assert_eq!(output.status.code(), Some(0));
    }

    /// Chamadas aninhadas, as duas com argumento `string`: os dois blocos
    /// nomeiam a ligação `__titan_ffi_0`, e isso é correto — a ligação
    /// interna vive só dentro do bloco que é o inicializador da externa, e
    /// morre antes de a externa nascer. O caso existe como teste porque a
    /// colisão *parece* um problema à primeira leitura.
    #[test]
    fn t73_chamadas_aninhadas_com_string_compilam_e_rodam() {
        let rust = generate_source(
            "foreign function strlen(s: string): integer\n\
             foreign function getenv(nome: string): string\n\n\
             function main(args: {string}): integer\n\
             \x20   print(\"n=\" .. strlen(getenv(\"PATH\")))\n\
             \x20   return 0\n\
             end",
        );

        let (_, output) = compila_e_executa(&rust, "t73_aninhada");
        assert_eq!(output.status.code(), Some(0));
        assert!(
            String::from_utf8_lossy(&output.stdout).starts_with("n="),
            "obteve: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    /// Uma chamada em posição de statement (valor descartado) com argumento
    /// `string`: é o caso que os parênteses em volta do bloco protegem — sem
    /// eles o `{ ... };` seria lido como bloco-statement seguido de statement
    /// vazio.
    #[test]
    fn t73_chamada_com_string_em_posicao_de_statement_compila() {
        let rust = generate_source(
            "foreign function strlen(s: string): integer\n\n\
             function main(args: {string}): integer\n\
             \x20   strlen(\"titan\")\n\
             \x20   return 0\n\
             end",
        );

        let (_, output) = compila_e_executa(&rust, "t73_strlen_stmt");
        assert_eq!(output.status.code(), Some(0));
    }

    /// O ciclo mais longo que a travessia de [`campos_boxeados`] tem de
    /// fechar: record → record → enum → record. Nenhum ciclo só de records
    /// chega aqui (o checker o rejeita), então é sempre um `enum` que fecha a
    /// volta — e é o `visitados` do braço `Sum` que faz a busca terminar.
    ///
    /// Sem a guarda, este fonte faria o codegen girar para sempre; com ela,
    /// os dois campos de variante saem encaixotados e os `struct` ficam com
    /// tamanho finito, o que o `rustc` confirma ao compilar.
    #[test]
    fn t77_ciclo_por_dois_records_termina_e_encaixota() {
        let rust = generate_source(
            "record A\n\
             \x20   e: E\n\
             end\n\
             record B\n\
             \x20   a: A\n\
             end\n\
             enum E\n\
             \x20   ENil\n\
             \x20   EB(B)\n\
             \x20   EA(A)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("EB(Box<B>)"), "gerado: {rust}");
        assert!(rust.contains("EA(Box<A>)"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_ciclo_longo");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(output.status.code(), Some(0));
    }

    /// **O critério de aceite da Parte A** (PRD.md, T77): uma mini-AST
    /// recursiva construída e avaliada por `match` recursivo imprime o
    /// resultado correto, e o Rust gerado compila **sem warnings**.
    ///
    /// É o caso que justifica a fase inteira: `ExpBinop(string, Exp, Exp)`
    /// só existe em Rust porque a emissão encaixota os dois campos
    /// recursivos.
    #[test]
    fn t77_mini_ast_recursiva_avalia_pelo_match_e_imprime_o_resultado() {
        let rust = generate_source(
            "enum Exp\n\
             \x20   ExpInteger(integer)\n\
             \x20   ExpBinop(string, Exp, Exp)\n\
             end\n\
             function aplica(op: string, a: integer, b: integer): integer\n\
             \x20   if op == \"+\" then\n\
             \x20       return a + b\n\
             \x20   end\n\
             \x20   if op == \"*\" then\n\
             \x20       return a * b\n\
             \x20   end\n\
             \x20   return 0\n\
             end\n\
             function avalia(e: Exp): integer\n\
             \x20   local r: integer = match e with\n\
             \x20       ExpInteger(n) then\n\
             \x20           n\n\
             \x20       ExpBinop(op, l, r) then\n\
             \x20           aplica(op, avalia(l), avalia(r))\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpBinop(\"+\", ExpInteger(2), ExpBinop(\"*\", ExpInteger(3), ExpInteger(4)))\n\
             \x20   print(\"resultado: \" .. avalia(e))\n\
             \x20   return 0\n\
             end",
        );

        // O `Box` só nos dois campos recursivos: a `string` do operador
        // continua `String`.
        assert!(
            rust.contains("ExpBinop(String, Box<Exp>, Box<Exp>)"),
            "gerado: {rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t77_mini_ast");
        assert!(
            avisos.is_empty(),
            "warnings no Rust gerado:\n{avisos}\n{rust}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "resultado: 14\n",
            "gerado: {rust}"
        );
    }

    /// O ciclo **indireto** que a checagem de record não vê (`checker.rs` só
    /// olha record → record): `enum Exp ExpNo(Caixa) end` com
    /// `record Caixa e: Exp end` é um tamanho infinito em Rust tanto quanto
    /// o ciclo direto, e é o campo da **variante** que ganha o `Box` —
    /// encaixotar o campo do record mudaria o tipo que todo `c.e` do
    /// programa enxerga.
    #[test]
    fn t77_ciclo_indireto_por_record_encaixota_o_campo_da_variante() {
        let rust = generate_source(
            "record Caixa\n\
             \x20   e: Exp\n\
             \x20   peso: integer\n\
             end\n\
             enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpNo(Caixa)\n\
             end\n\
             function peso(e: Exp): integer\n\
             \x20   local r: integer = match e with\n\
             \x20       ExpNil then\n\
             \x20           0\n\
             \x20       ExpNo(c) then\n\
             \x20           c.peso + peso(c.e)\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local cf: Caixa = {e = ExpNil, peso = 5}\n\
             \x20   local folha: Exp = ExpNo(cf)\n\
             \x20   local cr: Caixa = {e = folha, peso = 7}\n\
             \x20   local raiz: Exp = ExpNo(cr)\n\
             \x20   print(\"peso: \" .. peso(raiz))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("ExpNo(Box<Caixa>)"), "gerado: {rust}");
        // O campo do record **não** é encaixotado: `Box` no lado do enum
        // basta para o tamanho fechar, e o record segue com o tipo que o
        // resto do programa lê em `c.e`.
        assert!(rust.contains("pub e: Exp,"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_ciclo_indireto");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "peso: 12\n");
    }

    /// Recursão **mútua** entre dois enums: o `Sum` aninhado chega do checker
    /// como placeholder de variantes vazias, então só a tabela do programa
    /// mostra que `A` volta a `A` passando por `B` — é a razão de
    /// [`campos_boxeados`] atravessar `Sum` pelo nome, e não pelas variantes
    /// embutidas no tipo.
    #[test]
    fn t77_recursao_mutua_entre_enums_encaixota_os_dois_lados() {
        let rust = generate_source(
            "enum A\n\
             \x20   ANil\n\
             \x20   AB(B)\n\
             end\n\
             enum B\n\
             \x20   BNil\n\
             \x20   BA(A)\n\
             end\n\
             function fundo(a: A): integer\n\
             \x20   local r: integer = match a with\n\
             \x20       ANil then\n\
             \x20           0\n\
             \x20       AB(b) then\n\
             \x20           1 + fundo_b(b)\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function fundo_b(b: B): integer\n\
             \x20   local r: integer = match b with\n\
             \x20       BNil then\n\
             \x20           0\n\
             \x20       BA(a) then\n\
             \x20           1 + fundo(a)\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local folha: B = BA(ANil)\n\
             \x20   print(\"fundo: \" .. fundo(AB(folha)))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("AB(Box<B>)"), "gerado: {rust}");
        assert!(rust.contains("BA(Box<A>)"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_mutua");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "fundo: 2\n");
    }

    /// O outro lado da armadilha: `{Exp}` **não** leva `Box`. `Vec<Exp>` já
    /// põe os elementos no heap, então o tamanho de `Exp` não depende do
    /// deles — encaixotar compilaria e só acrescentaria uma alocação por
    /// elemento.
    #[test]
    fn t77_recursao_por_array_nao_leva_box() {
        let rust = generate_source(
            "enum Exp\n\
             \x20   ExpFolha(integer)\n\
             \x20   ExpNo({Exp})\n\
             end\n\
             function soma(e: Exp): integer\n\
             \x20   local total: integer = 0\n\
             \x20   match e with\n\
             \x20       ExpFolha(n) then\n\
             \x20           total = n\n\
             \x20       ExpNo(filhos) then\n\
             \x20           for filho in filhos do\n\
             \x20               total = total + soma(filho)\n\
             \x20           end\n\
             \x20   end\n\
             \x20   return total\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local filhos: {Exp} = {ExpFolha(2), ExpFolha(3)}\n\
             \x20   print(\"soma: \" .. soma(ExpNo(filhos)))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("ExpNo(Vec<Exp>)"), "gerado: {rust}");
        assert!(!rust.contains("Box<"), "não deveria encaixotar: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_array");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "soma: 5\n");
    }

    /// `T?` fica do lado do `Box`, e não do lado do `{T}`: `Option<T>` do
    /// Rust **embute** o `T` em vez de apontar para ele, então
    /// `Proximo(Cadeia?)` sem encaixotar dá "recursive type has infinite
    /// size" (E0072) — um erro do rustc, em inglês, sobre código que o
    /// usuário não escreveu. O campo inteiro é que é encaixotado
    /// (`Box<Option<Cadeia>>`), porque quem alcança o enum é o campo.
    #[test]
    fn t77_recursao_por_opcional_leva_box() {
        let rust = generate_source(
            "enum Cadeia\n\
             \x20   Fim(boolean)\n\
             \x20   Proximo(Cadeia?)\n\
             end\n\
             function conta(c: Cadeia): integer\n\
             \x20   return match c with\n\
             \x20       Fim(b) then 0\n\
             \x20       Proximo(p) then 1\n\
             \x20   end\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local vazio: Cadeia = Proximo(nil)\n\
             \x20   print(\"conta: \" .. conta(vazio))\n\
             \x20   return 0\n\
             end",
        );

        assert!(
            rust.contains("Proximo(Box<Option<Cadeia>>)"),
            "gerado: {rust}"
        );
        // A construção acompanha a declaração: `Box::new` por fora do `None`.
        assert!(
            rust.contains("Cadeia::Proximo(Box::new(None))"),
            "gerado: {rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t77_opcional");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "conta: 1\n");
    }

    /// Semântica de valor (ADR 0006) valendo para tipo soma: o escrutinado
    /// sai emprestado (`match &e`) e a atribuição clona, então `local b = a`
    /// seguido de `match a` compila — com `match a` por valor, o padrão que
    /// liga campos moveria `a` e o rustc recusaria em inglês.
    #[test]
    fn t77_escrutinado_emprestado_mantem_o_valor_vivo_depois_do_match() {
        let rust = generate_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpTexto(string)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local a: Exp = ExpTexto(\"oi\")\n\
             \x20   local b: Exp = a\n\
             \x20   local vezes: integer = 0\n\
             \x20   match a with\n\
             \x20       ExpNil then\n\
             \x20           vezes = vezes - 1\n\
             \x20       ExpTexto(s) then\n\
             \x20           print(s)\n\
             \x20           vezes = vezes + 1\n\
             \x20   end\n\
             \x20   match b with\n\
             \x20       ExpNil then\n\
             \x20           vezes = vezes - 1\n\
             \x20       ExpTexto(s) then\n\
             \x20           print(s)\n\
             \x20           vezes = vezes + 1\n\
             \x20   end\n\
             \x20   print(\"vezes: \" .. vezes)\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("match &a {"), "gerado: {rust}");
        assert!(rust.contains("let b: Exp = a.clone();"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_valor");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "oi\noi\nvezes: 2\n"
        );
    }

    /// Um argumento de tipo soma é dono de buffer próprio como record, mas
    /// segue por **valor** como escalar (não entra em `is_composite`, ADR
    /// 0007) — então a chamada tem de clonar a fonte que sobrevive a ela.
    /// Sem o clone, `tinge(c) + tinge(c)` moveria `c` na primeira chamada.
    #[test]
    fn t77_argumento_de_tipo_soma_clona_a_fonte_que_sobrevive_a_chamada() {
        let rust = generate_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             end\n\
             function tinge(c: Cor): integer\n\
             \x20   local r: integer = match c with\n\
             \x20       Vermelho then\n\
             \x20           1\n\
             \x20       Verde then\n\
             \x20           2\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Verde\n\
             \x20   print(\"dobro: \" .. tinge(c) + tinge(c))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("titan_tinge(c.clone())"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_arg_clone");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "dobro: 4\n");
    }

    /// `_` é o `_` do Rust, e um campo que o corpo nunca usa sai como `_` no
    /// padrão: o escrutinado é emprestado, então a ligação não é descartável
    /// de graça — um nome ligado sem uso dispararia `unused_variables`, e o
    /// critério da tarefa é Rust sem warnings.
    #[test]
    fn t77_curinga_e_campo_sem_uso_saem_como_underscore() {
        let rust = generate_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             \x20   ExpTexto(string)\n\
             end\n\
             function classifica(e: Exp): integer\n\
             \x20   local r: integer = match e with\n\
             \x20       ExpInteger(n) then\n\
             \x20           n\n\
             \x20       _ then\n\
             \x20           0\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function ignora(e: Exp): integer\n\
             \x20   local r: integer = match e with\n\
             \x20       ExpTexto(s) then\n\
             \x20           1\n\
             \x20       _ then\n\
             \x20           0\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   print(\"soma: \" .. classifica(ExpInteger(7)) + ignora(ExpNil))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("_ => { 0 }"), "gerado: {rust}");
        // `s` não é lido no corpo do braço: sai `_` no padrão, e sem `let`.
        assert!(rust.contains("Exp::ExpTexto(_) =>"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_curinga");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "soma: 7\n");
    }

    /// Campo composto ligado por um padrão é **mutável dentro do braço**: o
    /// checker o trata como parâmetro (não dá para atribuir ao nome inteiro),
    /// mas `c.peso = 9` é permitido — e escreve na cópia do braço, não no
    /// escrutinado, que o `match &e` manteve intocado.
    #[test]
    fn t77_campo_composto_ligado_e_mutavel_dentro_do_braco() {
        let rust = generate_source(
            "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             enum Forma\n\
             \x20   Vazia\n\
             \x20   Um(Ponto)\n\
             end\n\
             function desloca(f: Forma): integer\n\
             \x20   local r: integer = -1\n\
             \x20   match f with\n\
             \x20       Vazia then\n\
             \x20           r = r + 1\n\
             \x20       Um(p) then\n\
             \x20           p.x = p.x + 10\n\
             \x20           r = p.x\n\
             \x20   end\n\
             \x20   return r\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1}\n\
             \x20   local f: Forma = Um(p)\n\
             \x20   print(\"x: \" .. desloca(f) .. \"/\" .. desloca(f))\n\
             \x20   return 0\n\
             end",
        );

        assert!(rust.contains("let mut p: Ponto ="), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_mut_ligado");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        // O segundo `desloca(f)` vê o mesmo `1` do primeiro: a escrita ficou
        // na cópia do braço.
        assert_eq!(String::from_utf8_lossy(&output.stdout), "x: 11/11\n");
    }

    /// `match` como expressão em posição de **operando** precisa dos
    /// parênteses (`1 + (match ..)` — o rustc recusa o `match` cru ali), e em
    /// posição já delimitada precisa ficar **sem** eles (`unused_parens`). A
    /// divisão é a mesma que binop, unop e `as` já seguiam.
    #[test]
    fn t77_match_expressao_parentetiza_so_em_posicao_de_operando() {
        let rust = generate_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Verde\n\
             \x20   local delimitado: integer = match c with\n\
             \x20       Vermelho then\n\
             \x20           1\n\
             \x20       Verde then\n\
             \x20           2\n\
             \x20   end\n\
             \x20   local operando: integer = 10 + match c with\n\
             \x20       Vermelho then\n\
             \x20           1\n\
             \x20       Verde then\n\
             \x20           2\n\
             \x20   end\n\
             \x20   print(\"soma: \" .. delimitado + operando)\n\
             \x20   return 0\n\
             end",
        );

        assert!(
            rust.contains("let delimitado: i64 = match &c {"),
            "gerado: {rust}"
        );
        assert!(rust.contains("10 + (match &c {"), "gerado: {rust}");

        let (avisos, output) = compila_e_executa(&rust, "t77_parens");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "soma: 14\n");
    }

    // ------------------------------------------------------------------
    // T82 — um `mod` Rust por módulo Titan
    // ------------------------------------------------------------------

    /// Checa uma lista de módulos na ordem dada — a ordem topológica que o
    /// grafo (T80) entrega ao driver — e emite o `main.rs` multi-módulo.
    /// O último da lista é o principal, como no grafo.
    fn gera_modulos(fontes: &[(&str, &str)]) -> String {
        gera_modulos_com(fontes, None)
    }

    /// [`gera_modulos`], com o módulo de sementes (T154).
    fn gera_modulos_com(fontes: &[(&str, &str)], sementes: Option<&str>) -> String {
        let asts: Vec<_> = fontes
            .iter()
            .map(|(nome, fonte)| {
                let tokens = lex(fonte).unwrap_or_else(|e| panic!("erro léxico em '{nome}': {e}"));
                let programa =
                    parse(&tokens).unwrap_or_else(|e| panic!("erro sintático em '{nome}': {e}"));
                (*nome, programa)
            })
            .collect();

        let mut exports = crate::checker::Exportacoes::new();
        let mut checados = Vec::with_capacity(asts.len());
        for (i, (nome, programa)) in asts.iter().enumerate() {
            let contexto = if i + 1 == asts.len() {
                crate::checker::Contexto::principal(exports.clone())
            } else {
                crate::checker::Contexto::importado(exports.clone())
            };
            let (checado, exportado) = crate::checker::check_com(programa, contexto)
                .unwrap_or_else(|errs| {
                    panic!(
                        "erro de tipo em '{nome}': {}",
                        errs.iter()
                            .map(|e| e.to_string())
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                });
            exports.insert((*nome).to_string(), exportado);
            checados.push(checado);
        }

        let modulos: Vec<Modulo<'_>> = asts
            .iter()
            .zip(&checados)
            .map(|((nome, _), checado)| Modulo {
                nome,
                programa: &checado.program,
            })
            .collect();
        generate_modulos(&modulos, modulos.len() - 1, OpcoesDoServidor { sementes, ..OpcoesDoServidor::default() })
            .unwrap_or_else(|e| panic!("erro de geração multi-módulo: {e}"))
    }

    #[test]
    fn t154_semear_no_main() {
        let dados = "modelo Categoria\n    nome: string\nend\n\
                     function conta(): integer\n    return Categoria.contar()\nend\n";
        let sementes = "import dados\nlocal plantadas = 0\n\
                        function semear()\n    dados.Categoria.criar({nome = \"Casa\"})\n    plantadas = plantadas + 1\nend\n";
        let app = "import dados\nrotas api\n    get \"/conta\" -> dados.conta\nend\n";
        let rust = gera_modulos_com(&[("dados", dados), ("sementes", sementes), ("app", app)], Some("sementes"));
        for trecho in [
            // Abre o banco, confere as migrações e roda a `semear` como um
            // controlador que escreve: protegida, numa transação, com o
            // estado do programa.
            "Some(\"semear\") => std::process::exit(titan_web::semear(async {\n            \
             titan_db::abre().await.map_err(|e| e.to_string())?;\n            \
             titan_db::confere_migracoes(crate::TITAN_MIGRACOES).await?;\n            \
             titan_web::prontidao::define(|| Box::pin(titan_db::responde()));\n            \
             let estado = titan_web::compartilhar(crate::Estado::novo());\n            \
             titan_web::resultado_das_sementes(titan_web::com_estado(&estado, async move |estado_titan: &mut crate::Estado| \
             { titan_db::transacao(async move { crate::sementes::titan_semear(estado_titan).await }).await }).await)\n        })),",
            "comando desconhecido '{outro}': use `servir` (o padrão), `rotas`, `openapi`, `saude`, `migracao` ou `semear`.",
        ] {
            assert!(rust.contains(trecho), "falta {trecho:?} em:\n{rust}");
        }
        // Sem sementes, nada de `semear`.
        let sem = gera_modulos(&[("dados", dados), ("app", app)]);
        assert!(!sem.contains("semear"), "{sem}");
    }

    #[test]
    fn t82_qualificacao_vazia_devolve_o_nome_nu() {
        // O invariante que sustenta o byte-a-byte do arquivo único: sem
        // módulo nenhum, `caminho` é a identidade.
        let vazia = Qualificacao::default();
        assert_eq!(vazia.caminho("Token"), "Token");
        assert_eq!(rust_type_name(&Type::Integer, &vazia), "i64");
    }

    #[test]
    fn t82_qualificacao_nao_qualifica_dentro_do_proprio_modulo() {
        let mut origens = HashMap::new();
        origens.insert("Token".to_string(), "lexer".to_string());
        let qual = Qualificacao {
            origens,
            atual: None,
        };

        // De dentro de `lexer`, o nome é nu; de qualquer outro lugar,
        // absoluto a partir da raiz.
        assert_eq!(qual.em("lexer").caminho("Token"), "Token");
        assert_eq!(qual.em("parser").caminho("Token"), "crate::lexer::Token");
        assert_eq!(qual.caminho("Token"), "crate::lexer::Token");
        // Nome que não é de módulo nenhum (um record do próprio arquivo
        // único) segue nu em qualquer posição.
        assert_eq!(qual.em("parser").caminho("Outro"), "Outro");
    }

    #[test]
    fn t82_dois_modulos_viram_dois_mods_com_o_shim_na_raiz() {
        let rust = gera_modulos(&[
            (
                "lexer",
                "record Token\n    linha: integer\nend\n\
                 function novo(linha: integer): Token\n\
                 \x20   local t: Token = {linha = linha}\n    return t\nend",
            ),
            (
                "p",
                "import lexer\n\
                 function main(args: {string}): integer\n\
                 \x20   local t: lexer.Token = lexer.novo(7)\n\
                 \x20   print(\"linha: \" .. t.linha)\n    return 0\nend",
            ),
        ]);

        assert!(rust.contains("pub mod lexer {\n"), "gerado:\n{rust}");
        assert!(rust.contains("pub mod p {\n"), "gerado:\n{rust}");
        // O `struct` sai **dentro** do `mod`, indentado um nível.
        assert!(
            rust.contains("    pub struct Token {\n"),
            "gerado:\n{rust}"
        );
        // O shim fica na raiz, fora de qualquer `mod`, e chama a `main` do
        // principal pelo caminho absoluto.
        assert!(
            rust.contains("\nfn main() {\n") && rust.contains("crate::p::titan_main(&mut args)"),
            "gerado:\n{rust}"
        );
        // Nenhuma linha em branco entre o fim do corpo e o `}` do `mod`.
        assert!(!rust.contains("\n\n}\n"), "gerado:\n{rust}");

        let (avisos, output) = compila_e_executa(&rust, "t82_dois_mods");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "linha: 7\n");
    }

    #[test]
    fn t82_enum_recursivo_de_outro_modulo_constroi_e_casa_qualificado() {
        // Junta o que a fase tem de mais delicado: um `enum` recursivo
        // (T77, com `Box`) declarado num módulo e percorrido por `match` de
        // outro. A declaração, a construção e o padrão têm de concordar no
        // caminho qualificado **e** no encaixotamento.
        let rust = gera_modulos(&[
            (
                "ast",
                "enum Exp\n    ExpInteger(integer)\n    ExpSoma(Exp, Exp)\nend\n\
                 function folha(n: integer): Exp\n    return ExpInteger(n)\nend\n\
                 function soma(a: Exp, b: Exp): Exp\n    return ExpSoma(a, b)\nend",
            ),
            (
                "p",
                "import ast\n\
                 function avalia(e: ast.Exp): integer\n\
                 \x20   local r: integer = match e with\n\
                 \x20       ExpInteger(n) then\n\
                 \x20           n\n\
                 \x20       ExpSoma(a, b) then\n\
                 \x20           avalia(a) + avalia(b)\n\
                 \x20   end\n\
                 \x20   return r\nend\n\
                 function main(args: {string}): integer\n\
                 \x20   local e: ast.Exp = ast.soma(ast.folha(2), ast.folha(40))\n\
                 \x20   print(\"total: \" .. avalia(e))\n    return 0\nend",
            ),
        ]);

        // O `Box` continua decidido pela declaração, dentro do módulo dono.
        assert!(
            rust.contains("ExpSoma(Box<Exp>, Box<Exp>)"),
            "gerado:\n{rust}"
        );
        // O padrão do `match`, do outro lado da fronteira, sai qualificado.
        assert!(
            rust.contains("crate::ast::Exp::ExpSoma("),
            "gerado:\n{rust}"
        );
        // E a assinatura que recebe o tipo também.
        assert!(
            rust.contains("titan_avalia(e: crate::ast::Exp)"),
            "gerado:\n{rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t82_enum_recursivo");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "total: 42\n");
    }

    #[test]
    fn t82_array_e_map_de_tipo_de_outro_modulo_saem_qualificados_por_dentro() {
        // `rust_type_name` desce recursivamente em `Vec`/`HashMap`/`Option`:
        // o que atravessa a fronteira pode estar **dentro** de um composto,
        // e não só em posição de tipo nu.
        let rust = gera_modulos(&[
            (
                "lexer",
                "record Token\n    linha: integer\nend\n\
                 function novo(linha: integer): Token\n\
                 \x20   local t: Token = {linha = linha}\n    return t\nend",
            ),
            (
                "p",
                "import lexer\n\
                 function main(args: {string}): integer\n\
                 \x20   local ts: {lexer.Token} = {lexer.novo(1), lexer.novo(2)}\n\
                 \x20   print(\"n: \" .. #ts)\n    return 0\nend",
            ),
        ]);

        assert!(
            rust.contains("Vec<crate::lexer::Token>"),
            "gerado:\n{rust}"
        );

        let (avisos, output) = compila_e_executa(&rust, "t82_array_qualificado");
        assert!(avisos.is_empty(), "warnings:\n{avisos}\n{rust}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "n: 2\n");
    }

    #[test]
    fn t82_arquivo_unico_emite_exatamente_o_que_emitia_antes() {
        // O critério de aceite mais estreito da T82, no nível do codegen:
        // um programa sem módulos passa por `generate` e sai sem `mod`, sem
        // `crate::` e com o shim chamando `titan_main` na raiz — que é a
        // forma exata que os testes desta fase toda vêm conferindo.
        let rust = generate_source(
            "record Ponto\n    x: integer\nend\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1}\n\
             \x20   print(\"x: \" .. p.x)\n    return 0\nend",
        );

        assert!(!rust.contains("mod "), "gerado:\n{rust}");
        assert!(!rust.contains("crate::"), "gerado:\n{rust}");
        assert!(rust.contains("pub struct Ponto {\n"), "gerado:\n{rust}");
        assert!(rust.contains("let p: Ponto = Ponto { x: 1 };"), "gerado:\n{rust}");
        assert!(
            rust.ends_with(
                "fn main() {\n\
                 \x20   let mut args: Vec<String> = std::env::args().skip(1).collect();\n\
                 \x20   std::process::exit(titan_main(&mut args) as i32);\n\
                 }\n"
            ),
            "gerado:\n{rust}"
        );
    }

    // ---- T115: métodos de record -------------------------------------

    #[test]
    fn t115_metodos_saem_num_impl_como_funcoes_associadas() {
        let rust = generate_source(concat!(
            "record Conta\n    saldo: integer\nend\n",
            "function Conta.nova(): Conta\n    return {saldo = 0}\nend\n",
            "function Conta:depositar(v: integer)\n    self.saldo = self.saldo + v\nend\n",
            "function main(args: {string}): integer\n",
            "    local c = Conta.nova()\n",
            "    c.depositar(5)\n",
            "    c:depositar(1)\n",
            "    return c.saldo\n",
            "end",
        ));
        assert!(rust.contains("impl Conta {"), "{rust}");
        assert!(rust.contains("pub fn titan_nova() -> Conta"), "{rust}");
        assert!(
            rust.contains("pub fn titan_depositar(self_titan: &mut Conta, v: i64)"),
            "{rust}"
        );
        assert!(rust.contains("(self_titan).saldo = self_titan.saldo + v;"), "{rust}");
        assert!(rust.contains("let mut c: Conta = Conta::titan_nova();"), "{rust}");
        assert_eq!(
            rust.matches("Conta::titan_depositar(&mut c, ").count(),
            2,
            "`.` e `:` geram a mesma chamada: {rust}"
        );
    }

    #[test]
    fn t115_record_sem_metodos_nao_ganha_impl() {
        let rust = generate_source(concat!(
            "record P\n    x: integer\nend\n",
            "function main(args: {string}): integer\n    local p: P = {x = 1}\n    return p.x\nend",
        ));
        assert!(!rust.contains("impl P"), "{rust}");
    }

    #[test]
    fn t115_composto_temporario_como_argumento_nao_entra_em_panic() {
        // Até a T115 isto caía no `unreachable!` de `emit_place_expr`.
        let rust = generate_source(concat!(
            "record P\n    x: integer\nend\n",
            "function mk(): P\n    return {x = 3}\nend\n",
            "function dobra(p: P): integer\n    return p.x * 2\nend\n",
            "function main(args: {string}): integer\n    return dobra(mk())\nend",
        ));
        assert!(rust.contains("titan_dobra(&mut (titan_mk()))"), "{rust}");
    }

    #[test]
    fn t115_parametro_composto_com_nome_de_palavra_do_rust_sai_escapado() {
        let rust = generate_source(concat!(
            "record P\n    x: integer\nend\n",
            "function zera(type: P)\n    type.x = 0\nend\n",
            "function main(args: {string}): integer\n    local p: P = {x = 1}\n    zera(p)\n    return p.x\nend",
        ));
        assert!(rust.contains("(r#type).x = 0;"), "{rust}");
    }

    // ---- T116: efeitos inferidos -------------------------------------

    #[test]
    fn t116_funcao_assincrona_e_falivel_vira_async_result() {
        let rust = generate_source(concat!(
            "import tempo\n",
            "function pausa(ms: integer)\n    tempo.esperar(ms)\nend\n",
            "function main(args: {string}): integer\n    pausa(1)\n    return 0\nend",
        ));
        assert!(
            rust.contains("pub async fn titan_pausa(ms: i64) -> Result<(), titan_runtime::Erro> {"),
            "{rust}"
        );
        assert!(rust.contains("    titan_tempo::esperar(ms).await?;\n    Ok(())\n}"), "{rust}");
        assert!(rust.contains("titan_pausa(1).await?;"), "{rust}");
        assert!(rust.contains("return Ok(0);"), "{rust}");
        assert!(
            rust.contains(
                "std::process::exit(titan_runtime::encerrar(titan_runtime::executar(titan_main(&mut args))) as i32);"
            ),
            "{rust}"
        );
    }

    #[test]
    fn t116_so_falivel_nao_usa_executor() {
        let rust = generate_source(concat!(
            "import tempo\n",
            "function main(args: {string}): integer\n    return tempo.duracao_ms(\"1s\")\nend",
        ));
        assert!(!rust.contains("async"), "{rust}");
        assert!(!rust.contains(".await"), "{rust}");
        assert!(rust.contains("return Ok(titan_tempo::duracao_ms("), "{rust}");
        assert!(
            rust.contains("std::process::exit(titan_runtime::encerrar(titan_main(&mut args)) as i32);"),
            "{rust}"
        );
    }

    #[test]
    fn t116_recursao_assincrona_leva_box_pin_so_dentro_do_ciclo() {
        let rust = generate_source(concat!(
            "import tempo\n",
            "function conta(n: integer): integer\n",
            "    if n == 0 then\n        return 0\n    end\n",
            "    tempo.esperar(0)\n    return 1 + conta(n - 1)\nend\n",
            "function main(args: {string}): integer\n    return conta(3)\nend",
        ));
        assert!(rust.contains("return Ok(1 + Box::pin(titan_conta(n - 1)).await?);"), "{rust}");
        // De fora do ciclo, a chamada não precisa de caixa.
        assert!(rust.contains("return Ok(titan_conta(3).await?);"), "{rust}");
    }

    #[test]
    fn t116_recursao_pura_e_return_sem_valor_ficam_como_antes() {
        let rust = generate_source(concat!(
            "function fat(n: integer): integer\n",
            "    if n == 0 then\n        return 1\n    end\n    return n * fat(n - 1)\nend\n",
            "function main(args: {string}): integer\n    return fat(3)\nend",
        ));
        assert!(!rust.contains("Box::pin"), "{rust}");
        assert!(!rust.contains("Result<"), "{rust}");
        assert!(rust.contains("return n * titan_fat(n - 1);"), "{rust}");
    }

    #[test]
    fn t116_funcao_falivel_que_termina_em_return_nao_ganha_ok_extra() {
        let rust = generate_source(concat!(
            "import tempo\n",
            "function f(x: integer)\n",
            "    if x > 0 then\n        tempo.esperar(x)\n        return nil\n    else\n        return nil\n    end\nend\n",
            "function main(args: {string}): integer\n    f(1)\n    return 0\nend",
        ));
        assert_eq!(rust.matches("return Ok(());").count(), 2, "{rust}");
        assert!(!rust.contains("    Ok(())\n}"), "{rust}");
    }

    #[test]
    fn t116_metodo_assincrono_no_impl() {
        let rust = generate_source(concat!(
            "import tempo\n",
            "record C\n    n: integer\nend\n",
            "function C:tique()\n    tempo.esperar(1)\n    self.n = self.n + 1\nend\n",
            "function main(args: {string}): integer\n",
            "    local c: C = {n = 0}\n    c.tique()\n    return c.n\nend",
        ));
        assert!(
            rust.contains("pub async fn titan_tique(self_titan: &mut C) -> Result<(), titan_runtime::Erro> {"),
            "{rust}"
        );
        assert!(rust.contains("C::titan_tique(&mut c).await?;"), "{rust}");
    }

    // ---- T117: JSON --------------------------------------------------

    #[test]
    fn t117_derives_do_serde_so_com_json() {
        let com = generate_source(concat!(
            "import json\n",
            "enum Cor\n    Azul\n    Cinza(integer)\nend\n",
            "record P\n    self: string\n    type: string\n    cor: Cor\nend\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {self = \"a\", type = \"b\", cor = Azul}\n",
            "    print(json.codifica(p))\n",
            "    local q = json.decodifica(\"{}\") as P\n",
            "    return 0\n",
            "end",
        ));
        assert!(
            com.contains(
                "#[derive(Clone, Debug, PartialEq, titan_json::serde::Serialize, titan_json::serde::Deserialize)]\n#[serde(crate = \"titan_json::serde\")]\npub struct P {"
            ),
            "{com}"
        );
        assert!(com.contains("#[serde(tag = \"tipo\", content = \"dados\")]\npub enum Cor {"), "{com}");
        // `self` vira `self_titan` no Rust e volta a `self` no JSON; `type`
        // sai `r#type`, que o serde já entende.
        assert!(com.contains("    #[serde(rename = \"self\")]\n    pub self_titan: String,"), "{com}");
        assert!(!com.contains("rename = \"type\""), "{com}");
        assert!(com.contains("titan_json::codifica(&p)"), "{com}");
        assert!(com.contains("titan_json::decodifica::<P>(&\"{}\".to_string())?"), "{com}");

        let sem = generate_source(concat!(
            "import json\n",
            "record P\n    x: integer\nend\n",
            "function main(args: {string}): integer\n    local p: P = {x = 1}\n    return p.x\nend",
        ));
        assert!(!sem.contains("serde"), "importar sem chamar não muda o Rust: {sem}");
    }

    #[test]
    fn t117_codifica_de_parametro_composto_nao_reempresta() {
        let rust = generate_source(concat!(
            "import json\n",
            "record P\n    x: integer\nend\n",
            "function mostra(p: P): string\n    return json.codifica(p)\nend\n",
            "function main(args: {string}): integer\n    local p: P = {x = 1}\n    print(mostra(p))\n    return 0\nend",
        ));
        assert!(rust.contains("return titan_json::codifica(p);"), "{rust}");
    }

    // ---- T118: regras de validação -----------------------------------

    #[test]
    fn t118_validar_chama_o_runtime_por_regra_e_desce_nos_aninhados() {
        let rust = generate_source(concat!(
            "record Item\n    preco: float minimo 0\nend\n",
            "record P\n",
            "    nome: string tamanho 1..3\n",
            "    email: string? formato email\n",
            "    itens: {Item} tamanho 1..2\n",
            "    por_nome: {string: Item}\n",
            "    n: integer um_de(1, 2), padrao 1\n",
            "end\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {nome = \"a\", email = nil, itens = {}, por_nome = {}}\n",
            "    return #p.validar()\n",
            "end",
        ));
        for trecho in [
            "pub fn titan_validar(self_titan: &mut P) -> std::collections::HashMap<String, String> {",
            "titan_runtime::validacao::tamanho_texto(&mut erros, \"nome\", self_titan.nome.as_str(), 1, 3);",
            "if let Some(v1) = &mut self_titan.email {",
            "titan_runtime::validacao::email(&mut erros, \"email\", (*v1).as_str());",
            "titan_runtime::validacao::tamanho_itens(&mut erros, \"itens\", self_titan.itens.len(), 1, 2, \"item\", \"itens\");",
            "let c2 = format!(\"{}[{}]\", \"itens\", i2 + 1);",
            "titan_runtime::validacao::aninhado(&mut erros, c2.as_str(), Item::titan_validar(&mut (*e2)));",
            "let c3 = format!(\"{}.{}\", \"por_nome\", k3);",
            "titan_runtime::validacao::um_de_inteiro(&mut erros, \"n\", self_titan.n, &[1, 2]);",
            "titan_runtime::validacao::minimo_float(&mut erros, \"preco\", self_titan.preco, 0.0);",
            "return titan_runtime::map_len(&P::titan_validar(&mut p));",
            "n: 1 }",
        ] {
            assert!(rust.contains(trecho), "faltou {trecho}:\n{rust}");
        }
    }

    #[test]
    fn t118_padrao_vira_default_do_serde_com_json() {
        let rust = generate_source(concat!(
            "import json\n",
            "record P\n    n: integer padrao 2\n    f: float padrao 1\n    o: string? padrao \"x\"\nend\n",
            "function main(args: {string}): integer\n",
            "    local p = json.decodifica(\"{}\") as P\n",
            "    return p.n\n",
            "end",
        ));
        for trecho in [
            "#[serde(default = \"P::titan_padrao_n\")]\n    pub n: i64,",
            "pub fn titan_padrao_n() -> i64 {\n        2\n    }",
            "pub fn titan_padrao_f() -> f64 {\n        1.0\n    }",
            "pub fn titan_padrao_o() -> Option<String> {\n        Some(\"x\".to_string())\n    }",
        ] {
            assert!(rust.contains(trecho), "faltou {trecho}:\n{rust}");
        }
        // Sem JSON, o `padrao` não gera nada no tipo.
        let sem = generate_source(concat!(
            "record P\n    n: integer padrao 2\nend\n",
            "function main(args: {string}): integer\n    local p: P = {}\n    return p.n\nend",
        ));
        assert!(!sem.contains("impl P"), "{sem}");
        assert!(sem.contains("P { n: 2 }"), "{sem}");
    }

    // ------------------------------------------------------------------
    // T126 — variáveis de módulo
    // ------------------------------------------------------------------

    #[test]
    fn t126_estado_vira_struct_parametro_e_campo() {
        let rust = generate_source(
            "local n = 0\nlocal nomes: {string} = {}\n\
             function poe(s: string)\n    n = n + 1\n    nomes[#nomes + 1] = s\nend\n\
             function pura(x: integer): integer\n    return x * 2\nend\n\
             function main(args: {string}): integer\n    poe(\"a\")\n    for s in nomes do\n        print(s)\n    end\n    return pura(n)\nend",
        );
        assert!(rust.contains("#[derive(Clone)]\npub struct EstadoDoModulo {\n    pub n: i64,\n    pub nomes: Vec<String>,\n}"), "{rust}");
        assert!(rust.contains("            n: 0,\n            nomes: vec![],\n"), "{rust}");
        assert!(rust.contains("pub fn titan_poe(s: String, estado_titan: &mut crate::Estado) {"), "{rust}");
        assert!(rust.contains("    estado_titan.n = estado_titan.n + 1;"), "{rust}");
        assert!(rust.contains("pub fn titan_pura(x: i64) -> i64 {"), "função sem estado fica igual: {rust}");
        assert!(rust.contains("    titan_poe(\"a\".to_string(), estado_titan);"), "{rust}");
        assert!(rust.contains("in estado_titan.nomes.clone().iter()"), "o for-in percorre uma cópia: {rust}");
        assert!(rust.contains("return titan_pura(estado_titan.n);"), "{rust}");
        assert!(rust.contains("pub type Estado = EstadoDoModulo;"), "{rust}");
        assert!(
            rust.contains("    let mut estado = crate::Estado::novo();\n    std::process::exit(titan_main(&mut args, &mut estado) as i32);"),
            "{rust}"
        );
    }

    #[test]
    fn t126_programa_sem_variavel_de_modulo_nao_ganha_estado() {
        let rust = generate_source("function main(args: {string}): integer\n    return 0\nend");
        assert!(!rust.contains("Estado"), "{rust}");
        assert!(!rust.contains("estado"), "{rust}");
    }

    #[test]
    fn t126_estado_multi_modulo_tem_um_campo_por_modulo() {
        let rust = gera_modulos(&[
            ("contador", "local n = 0\nfunction conta(): integer\n    n = n + 1\n    return n\nend\n"),
            (
                "app",
                "import contador\nfunction main(args: {string}): integer\n    return contador.conta()\nend\n",
            ),
        ]);
        assert!(rust.contains("estado_titan.contador.n = estado_titan.contador.n + 1;"), "{rust}");
        assert!(rust.contains("crate::contador::titan_conta(estado_titan)"), "{rust}");
        assert!(rust.contains("pub struct Estado {\n    pub contador: crate::contador::EstadoDoModulo,\n}"), "{rust}");
        assert!(rust.contains("contador: crate::contador::EstadoDoModulo::novo(),"), "{rust}");
        assert!(rust.contains("crate::app::titan_main(&mut args, &mut estado)"), "{rust}");
    }

    #[test]
    fn t148_modelo_vira_struct_com_relacao_e_privado() {
        let modelos = concat!(
            "modelo Categoria\n    nome: string\n    gastos: {Gasto}\nend\n",
            "modelo Gasto\n    categoria: Categoria\n    nota: string?  privado\nend\n",
        );
        let com = generate_source(&format!(
            "import json\n{modelos}function main(args: {{string}}): integer\n\
             \x20   local g: Gasto = {{categoria_id = 1, nota = nil}}\n    print(json.codifica(g))\n\
             \x20   print(\"\" .. g.categoria.nome)\n    return 0\nend"
        ));
        let relacao = "#[serde(default, skip_serializing_if = \"titan_runtime::Relacao::nao_esta_carregada\")]";
        assert!(com.contains(&format!("    {relacao}\n    pub categoria: titan_runtime::Relacao<Categoria>,")), "{com}");
        assert!(com.contains(&format!("    {relacao}\n    pub gastos: titan_runtime::Relacao<Vec<Gasto>>,")), "{com}");
        assert!(com.contains("    #[serde(skip_serializing)]\n    pub nota: Option<String>,"), "{com}");
        assert!(com.contains("    pub categoria_id: i64,"), "{com}");
        assert!(com.contains("categoria: titan_runtime::Relacao::nao_carregada()"), "{com}");
        assert!(com.contains("(*g.categoria.le(\"Gasto\", \"categoria\")).nome"), "{com}");
        // Sem JSON, nenhum atributo do serde.
        let sem = generate_source(&format!(
            "{modelos}function main(args: {{string}}): integer\n    return 0\nend"
        ));
        assert!(sem.contains("    pub categoria: titan_runtime::Relacao<Categoria>,\n    pub nota: Option<String>,"), "{sem}");
        assert!(!sem.contains("serde"), "{sem}");
    }

    #[test]
    fn t150_consulta_vira_titan_db_com_await_e_selecionar_monta_o_record() {
        let rust = generate_source(concat!(
            "import tempo\nenum Forma\n    Pix\n    Cartao\nend\n",
            "modelo Gasto\n    descricao: string\n    valor: decimal\n    dia: data\n    forma: Forma\n    nota: string?\nend\n",
            "record Mes\n    mes: integer\n    total: decimal\nend\n",
            "function main(args: {string}): integer\n",
            "    local busca = \"luz\"\n",
            "    local c = Gasto.onde(descricao.contem(busca) and nota == nil).ordenar_desc(dia).limite(3)\n",
            "    local n = c.contar()\n",
            "    local ms: {Mes} = Gasto.onde(forma.em({Pix})).agrupar(tempo.mes(dia)).selecionar({mes = tempo.mes(dia), total = soma(valor)})\n",
            "    return n\nend",
        ));
        // O modelo sabe virar linha, e o enum vai ao banco como texto.
        assert!(rust.contains("impl titan_db::Modelo for Gasto {"), "{rust}");
        assert!(rust.contains("titan_db::Coluna { nome: \"nota\", tipo: titan_db::TipoDb::Texto { maximo: None }, nulo: true },"), "{rust}");
        assert!(rust.contains("impl titan_db::ParaValor for Forma {"), "{rust}");
        assert!(rust.contains("outro => Err(titan_db::variante_desconhecida(\"Forma\", outro)),"), "{rust}");
        // Os passos encadeiam sobre a consulta; o valor do programa vai como parâmetro.
        assert!(rust.contains(
            "let c: titan_db::Consulta = titan_db::Consulta::de(<Gasto as titan_db::Modelo>::tabela())\
             .onde(titan_db::Expr::E(vec![titan_db::Expr::Contem(Box::new(titan_db::Expr::Coluna(\"descricao\")), busca.clone()), \
             titan_db::Expr::Nulo(Box::new(titan_db::Expr::Coluna(\"nota\")))]))\
             .ordenar(titan_db::Alvo::Coluna(\"dia\"), true).limite(3);"
        ), "{rust}");
        // O fim vai ao banco, sem parênteses a mais em volta do `.await?`.
        assert!(rust.contains("let n: i64 = titan_db::contar(c.clone()).await?;"), "{rust}");
        assert!(rust.contains(".agrupar(vec![titan_db::Expr::Parte(titan_db::Parte::Mes, Box::new(titan_db::Expr::Coluna(\"dia\")))])"), "{rust}");
        assert!(rust.contains(
            "|mut v: std::vec::IntoIter<titan_db::Valor>| -> Result<Mes, titan_db::ErroDeBanco> { Ok(Mes { \
             mes: titan_db::DeValor::de_valor(titan_db::proximo(&mut v)?)?, total: titan_db::DeValor::de_valor(titan_db::proximo(&mut v)?)? }) }).await?;"
        ), "{rust}");
        // Sem modelo, nada do banco.
        let sem = generate_source("function main(args: {string}): integer\n    return 0\nend");
        assert!(!sem.contains("titan_db"), "{sem}");
    }

    #[test]
    fn t151_active_record_vira_chamadas_ao_titan_db() {
        let rust = generate_source(concat!(
            "modelo Categoria\n    nome: string  tamanho 1..60, unico\n    gastos: {Gasto}\nend\n",
            "modelo Tag\n    nome: string\n    gastos: {Gasto}\nend\n",
            "modelo Gasto\n    descricao: string  tamanho 1..200\n    pago: boolean\n    categoria: Categoria?\n",
            "    tags: {Tag}\n    criado_em: data_hora  automatico\nend\n",
            "function main(args: {string}): integer\n",
            "    local g = Gasto.criar({descricao = \"Luz\", pago = false, categoria_id = nil})\n",
            "    g.pago = true\n    g:salvar()\n",
            "    for x in Gasto.com(categoria, tags).todos() do\n        x:salvar()\n    end\n",
            "    local um? = Gasto.buscar(g.id)\n",
            "    local n = Gasto.onde(pago).atualizar({descricao = \"pago\"})\n",
            "    g:excluir()\n",
            "    return n + Gasto.onde(pago == false).excluir()\nend",
        ));
        // O modelo diz o nome, o id, as colunas a gravar (sem o id), as
        // regras e o `automatico`.
        assert!(rust.contains("fn nome() -> &'static str {\n        \"Gasto\"\n    }"), "{rust}");
        assert!(rust.contains("fn define_id(&mut self, id: i64) {\n        self.id = id;\n    }"), "{rust}");
        assert!(rust.contains(
            "vec![\n            (\"descricao\", titan_db::ParaValor::para_valor(&self.descricao)),\n            (\"pago\", titan_db::ParaValor::para_valor(&self.pago)),\n            (\"categoria_id\""
        ), "{rust}");
        assert!(rust.contains("        Gasto::titan_validar(self)\n"), "{rust}");
        assert!(rust.contains("if self.criado_em == titan_runtime::DataHora::lit(0) {\n            self.criado_em = agora;"), "{rust}");
        // Cada relação carrega pelo nome; a ligação é uma tabela estática.
        assert!(rust.contains(
            "\"categoria\" => titan_db::carrega_pertence_a::<Gasto, Categoria>(b, linhas, |r| titan_db::Chave::chave(&r.categoria_id), |r, v| r.categoria = titan_runtime::Relacao::carregada(v)).await,"
        ), "{rust}");
        assert!(rust.contains(
            "\"gastos\" => titan_db::carrega_tem_muitos::<Categoria, Gasto>(b, linhas, \"categoria_id\", |o| titan_db::Chave::chave(&o.categoria_id), |r, v| r.gastos = titan_runtime::Relacao::carregada(v)).await,"
        ), "{rust}");
        assert!(rust.contains("static TITAN_LIGACAO_GASTO_TAGS: titan_db::Tabela = titan_db::Tabela {\n    nome: \"gasto_tag\","), "{rust}");
        assert!(rust.contains("_ => Err(titan_db::ErroDeBanco::Valor(format!(\"'Gasto' não tem a relação '{relacao}'.\"))),"), "{rust}");
        // As operações.
        assert!(rust.contains("let mut g: Gasto = titan_db::criar::<Gasto>(Gasto { id: 0, "), "{rust}");
        assert!(rust.contains("    titan_db::salvar(&mut g).await?;\n"), "{rust}");
        assert!(rust.contains(".com(&[\"categoria\", \"tags\"])).await?.iter() {\n        let mut x: Gasto = "), "{rust}");
        assert!(rust.contains("        titan_db::salvar(&mut x).await?;\n"), "{rust}");
        assert!(rust.contains("titan_db::buscar::<Gasto>(titan_db::Consulta::de(<Gasto as titan_db::Modelo>::tabela()), g.id).await?"), "{rust}");
        // O `atualizar` em massa confere as regras do campo antes de gravar.
        assert!(rust.contains(
            "let n: i64 = { #[allow(unused_mut)] let mut titan_campo_0: String = \"pago\".to_string(); \
             let mut erros: std::collections::HashMap<String, String> = std::collections::HashMap::new(); \
             titan_runtime::validacao::tamanho_texto(&mut erros, \"descricao\", titan_campo_0.as_str(), 1, 200); \
             if !erros.is_empty() { return Err(titan_runtime::Erro::invalido(\"Gasto\", erros)); } \
             titan_db::atualizar::<Gasto>("
        ), "{rust}");
        assert!(rust.contains("vec![(\"descricao\", titan_db::ParaValor::para_valor(&titan_campo_0))]).await? };"), "{rust}");
        assert!(rust.contains("    titan_db::excluir(&g).await?;\n"), "{rust}");
        assert!(rust.contains("titan_db::excluir_todos::<Gasto>("), "{rust}");
    }

    #[test]
    fn t152_transacao_abertura_e_ligacoes() {
        let rust = generate_source(concat!(
            "import web\n",
            "modelo Categoria\n    nome: string\n    gastos: {Gasto}\nend\n",
            "modelo Tag\n    nome: string\n    gastos: {Gasto}\nend\n",
            "modelo Gasto\n    descricao: string\n    categoria: Categoria?\n    tags: {Tag}\nend\n",
            "record Par\n    gasto: integer\n    tag: integer\nend\n",
            "local ligados = 0\n",
            "function liga(par: Par): integer\n",
            "    local g? = Gasto.buscar(par.gasto)\n    local t? = Tag.buscar(par.tag)\n",
            "    if g ~= nil then\n        if t ~= nil then\n            g:ligar(tags, t)\n            ligados = ligados + 1\n        end\n    end\n",
            "    return ligados\nend\n",
            "function apaga(g: Gasto, t: Tag)\n    g:desligar(tags, t)\n    g:excluir()\nend\n",
            "function conta(): integer\n    return Gasto.contar()\nend\n",
            "rotas api\n    post \"/ligar\" -> liga\n    get \"/conta\" -> conta\nend\n",
        ));
        for trecho in [
            // A ligação é uma `static` do módulo, usada pelo `carrega` e
            // pelas `ligacoes`.
            "static TITAN_LIGACAO_GASTO_TAGS: titan_db::Tabela = titan_db::Tabela {\n    nome: \"gasto_tag\",",
            "titan_db::Ligacao { relacao: \"tags\", tabela: &TITAN_LIGACAO_GASTO_TAGS, coluna_daqui: \"gasto_id\", coluna_de_la: \"tag_id\" },",
            "titan_db::Ligacao { relacao: \"gastos\", tabela: &TITAN_LIGACAO_TAG_GASTOS, coluna_daqui: \"tag_id\", coluna_de_la: \"gasto_id\" },",
            "titan_db::carrega_muitos_para_muitos::<Gasto, Tag>(b, linhas, &TITAN_LIGACAO_GASTO_TAGS, \"gasto_id\", \"tag_id\",",
            "titan_db::ChaveEstrangeira { coluna: \"categoria_id\", modelo: \"Categoria\", tabela: <Categoria as titan_db::Modelo>::tabela() },",
            // `ligar` empresta os dois; o parâmetro composto já é `&mut T`.
            "titan_db::ligar(&g, \"tags\", &t).await?;",
            "titan_db::desligar(&*g, \"tags\", &*t).await?;",
            "titan_db::excluir(&*g).await?;",
            // Quem escreve roda numa transação, dentro do lock do estado; quem
            // só lê, não.
            "titan_web::com_estado(&estado, async move |estado_titan: &mut crate::Estado| { titan_db::transacao(async move { super::titan_liga(&mut p_par, estado_titan).await }).await }).await",
            "titan_web::protegido(async move { super::titan_conta().await }).await",
            // O banco abre ao subir, e as migrações do binário têm de estar
            // aplicadas (T153); `migracao` é um subcomando.
            "None | Some(\"servir\") => titan_web::iniciar_com(titan_servidor::app(), async {\n            \
             titan_db::abre().await.map_err(|e| e.to_string())?;\n            \
             titan_db::confere_migracoes(crate::TITAN_MIGRACOES).await?;\n            \
             titan_web::prontidao::define(|| Box::pin(titan_db::responde()));\n            Ok(())\n        }),",
            "Some(\"migracao\") => std::process::exit(titan_db::comando_de_migracao(crate::TITAN_MIGRACOES, &args[1..])),",
            "comando desconhecido '{outro}': use `servir` (o padrão), `rotas`, `openapi`, `saude` ou `migracao`.",
            "pub const TABELA: &str = \"POST    /ligar  liga  [escreve]\\nGET     /conta  conta\\n\";",
        ] {
            assert!(rust.contains(trecho), "falta {trecho:?} em:\n{rust}");
        }
    }
}
