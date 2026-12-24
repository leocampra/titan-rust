//! Análise semântica e verificação de tipos do Titan.
//!
//! Espelha a estratégia de `titan/titan-compiler/checker.lua` (1662 linhas),
//! reduzida ao subconjunto das Fases 0 e 1 (T5, T12 e T13 do PRD.md):
//!
//! - **Duas passadas**, como o Titan: (1) coleta as assinaturas top-level,
//!   permitindo chamada antes da declaração; (2) verifica os corpos,
//!   produzindo uma AST anotada com o tipo resolvido de cada `Exp`.
//! - Símbolos com escopo em pilha, espelhando `titan/titan-compiler/symtab.lua`.
//! - `print` é registrado no escopo global como
//!   `Function{params:[String], rettypes:[Nil]}`, originado do runtime — não é
//!   palavra-chave.
//! - A assinatura de `main` é validada: `main(args: {string}): integer`
//!   (`checker.lua:1593-1607`, `checker.has_main`).
//! - Statements da Fase 1: `if`/`while` com condição `boolean`
//!   (`checker.lua:365-368` e `447-457`), `for` numérico espelhando
//!   `checkfor` (`checker.lua:239-288`) e atribuição single-target
//!   (`checker.lua:378-410`).
//! - Operadores (T13, completados na T61): regras de tipo espelhando
//!   `checker.lua:910-1122` (sem gradual typing), com a coerção int→float
//!   centralizada em `numeric_result`. O checker **não** emite nó de cast:
//!   o codegen decide o `as f64` comparando o tipo do operando com o tipo
//!   do resultado. Bitwise (`& | ~ << >>`) exige `integer` estrito, sem
//!   coerção de float — divergência deliberada do original, ADR 0021; `//`
//!   segue a regra aritmética de `+ - * %`.
//! - **Rastreio de mutabilidade** (decisão 6 da Fase 1): cada `local` recebe
//!   um id; atribuições registram o id do símbolo resolvido (mesmo espírito
//!   do `var._decl._assigned = true` do original) e um fix-up ao final do
//!   corpo da função seta `mutable` nos `TypedStat::Decl` correspondentes —
//!   o codegen (T14) emite `let mut` só quando há reatribuição.
//!
//! Como `ast::Exp` é um valor imutável (ao contrário do Lua, que anexa
//! `_type` dinamicamente ao nó), o checker produz uma **AST tipada paralela**
//! (`TypedProgram` e companhia) em vez de mutar a árvore original — é o que
//! `codegen.rs` (T6) vai consumir.
//!
//! - **Retornos múltiplos** (T65): a assinatura aceita lista de tipos
//!   (`: integer, integer`) e o `return` lista de valores, conferidos por
//!   aridade e por posição. Uma chamada com N>1 retornos usada em posição de
//!   expressão ajusta para o primeiro valor (`TypedExpKind::Adjust`); o
//!   enésimo valor é `TypedExpKind::Extra`.
//!
//! - **Tipos opcionais** (T68): `T?` entra no sistema de tipos, com a
//!   injeção `T → T?` nos pontos em que o destino está escrito
//!   ([`Checker::widen_to_option`]), a recusa de usar um `T?` sem testar
//!   ([`Checker::reject_option`]) e o **estreitamento de fluxo** de
//!   `if x ~= nil then` ([`Checker::check_if_condition`]), que vale só
//!   dentro do ramo. `T?` é invariante em `compatible` (ADR 0008) e
//!   continua sendo: o que a T68 acrescenta é injeção, não variância.
//!
//! A T73 acrescenta `foreign function`: a assinatura de uma função externa é
//! resolvida como a de qualquer função top-level, e o que é próprio dela é a
//! **fronteira** — só escalares e `string` atravessam
//! ([`Checker::check_foreign_boundary_type`]), e o nome vai para
//! `Checker::foreigns`, de onde `resolve_callee` o converte em
//! [`Callee::Foreign`] para o codegen emitir `unsafe extern "C"` (ADR 0025).
//!
//! Tudo fora do subconjunto (métodos de `record`, módulos de usuário)
//! produz um erro semântico claro — nunca panic.

use std::collections::{HashMap, HashSet};

mod consulta;
mod registro;
mod modelo;
pub use modelo::snake_case;
mod rotas;
mod formulario;
mod tarefas;
mod traducao;

pub use formulario::{
    CelulaDoFormulario, FormularioResolvido, ParteDoFormulario, RecordsDoPrograma, UsoDeFormulario,
    confere_formularios,
};
pub use consulta::{
    Agregacao, Comparacao, ExpDeColuna, FINS, FimDeConsulta, KindDeColuna, PASSOS, ParteDaData, PassoDeConsulta,
};
pub use registro::MetodoDeRegistro;
pub use modelo::{AlvoDeModelo, Coluna, MetaModelo, RelacaoDeModelo, TipoDeColuna};
pub use rotas::{
    Alvo, ArgDeMiddleware, CaminhoDaRota, Middleware, Origem, PaginaDeErro, ParametroDeRota, ParteDaRota,
    ProvedorDeUsuario, RetornoDeRota, RotaChecada, UsoDoUsuario,
    UsoDeRota,
    confere_usos_de_rota, parametros_do_caminho,
};
pub use tarefas::{TarefaChecada, UsoDeTarefa, confere_usos_de_tarefa};
pub use traducao::{CelulaDaTraducao, UsoDeTraducao, confere_usos_de_traducao, formata_nao_conhece};

use crate::ast::{self, Args, Decl, Exp, FieldName, Loc, Program, Stat, TopLevel, Var};
use crate::types::Type;
use crate::efeitos::{Efeitos, Inferido};

/// Erro semântico com posição (no espírito de `checker.typeerror`).
#[derive(Debug, Clone, PartialEq)]
pub struct CheckError {
    pub message: String,
    pub loc: Loc,
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "erro de tipo (linha {}, coluna {}): {}",
            self.loc.line, self.loc.col, self.message
        )
    }
}

impl std::error::Error for CheckError {}

// ---- Símbolos em pilha (`symtab.lua`) ----------------------------------

/// Identificador único de uma declaração `local`, usado pelo rastreio de
/// mutabilidade (decisão 6 da Fase 1).
type DeclId = usize;

/// Como um nome foi introduzido no escopo — decide o que uma atribuição a
/// ele significa.
#[derive(Debug, Clone, PartialEq)]
enum SymbolKind {
    /// Função top-level ou do runtime (`print`). Atribuição é rejeitada
    /// ("trying to assign to a function", `checker.lua:401`).
    Global,
    /// Parâmetro de função. O original permite atribuir, mas aqui não há
    /// rastreio de `mut` para parâmetros (o fix-up só alcança
    /// `TypedStat::Decl`), e o Rust gerado não compilaria — rejeitado com
    /// erro claro até uma fase futura rastrear parâmetros também.
    Param,
    /// Variável de controle de `for` (numérico, T15) ou nome ligado por um
    /// `for`-in (T71). Atribuição é permitida sem rastreio, mas por razões
    /// diferentes nos dois casos: no `for` numérico ela é sempre `mut` no
    /// template desaçucarado do T15; no `for`-in o codegen decide a
    /// mutabilidade da ligação ao emiti-la, porque ela não é um
    /// `TypedStat::Decl` e não passa por `fixup_mutability`. Quem mexer
    /// nisso tem de olhar `emit_forin_binding`, e não só este ponto: passar
    /// o nome a uma função que recebe composto também exige `mut`, e é o
    /// que `passa_como_composto` responde lá.
    ForVar,
    /// Local declarada com `local`; atribuições registram o `DeclId` para o
    /// fix-up de mutabilidade ao final do corpo da função.
    Local { decl_id: DeclId },
    /// Variável de módulo (T126): `local nome: T = exp` no topo do arquivo.
    /// Vive o programa inteiro, é privada ao módulo e quem a usa ganha o
    /// efeito `estado` (`efeitos.rs`).
    ModVar,
    /// Módulo trazido por `import` (T38). Não é um `Type` (decisão 7 da
    /// Fase 3): não pode ser anotação de variável nem alvo de atribuição —
    /// só existe para `data.f(...)`/`data.DataFrame` resolverem contra a
    /// tabela de capabilities (`capabilities.rs`, T37).
    Module { name: String },
}

/// Entrada da tabela de símbolos: o tipo, a origem do nome e onde foi
/// declarado (T49 — go-to-definition precisa do local da declaração, que a
/// symtab descartava antes de existir um consumidor).
#[derive(Debug, Clone, PartialEq)]
struct Symbol {
    ty: Type,
    kind: SymbolKind,
    def_loc: Loc,
}

/// Pilha de escopos léxicos. `blocks` guarda, por bloco aberto, os nomes
/// declarados nele — só para `close_block` saber o que desempilhar de
/// `by_name`. `by_name` é o índice de verdade: cada nome mapeia à pilha dos
/// símbolos declarados com esse nome, do mais externo ao mais interno, então
/// o topo é sempre o que está em escopo agora (shadowing).
struct SymTab {
    blocks: Vec<Vec<String>>,
    by_name: HashMap<String, Vec<Symbol>>,
}

impl SymTab {
    fn new() -> Self {
        SymTab {
            blocks: vec![Vec::new()],
            by_name: HashMap::new(),
        }
    }

    fn open_block(&mut self) {
        self.blocks.push(Vec::new());
    }

    fn close_block(&mut self) {
        let declared = self.blocks.pop().expect("symtab sempre tem pelo menos um bloco");
        for name in declared {
            if let Some(stack) = self.by_name.get_mut(&name) {
                stack.pop();
                if stack.is_empty() {
                    self.by_name.remove(&name);
                }
            }
        }
    }

    fn add_symbol(&mut self, name: &str, ty: Type, kind: SymbolKind, def_loc: Loc) {
        self.blocks
            .last_mut()
            .expect("symtab sempre tem pelo menos um bloco")
            .push(name.to_string());
        self.by_name.entry(name.to_string()).or_default().push(Symbol {
            ty,
            kind,
            def_loc,
        });
    }

    fn find_symbol(&self, name: &str) -> Option<&Symbol> {
        self.by_name.get(name).and_then(|stack| stack.last())
    }

    /// Os nomes declarados nos blocos abertos, do mais interno para fora, e
    /// sem os do topo do arquivo, que são os mesmos em todos: um snapshot
    /// deles por bloco custaria mais que a checagem num módulo grande (T191).
    /// O snapshot do arquivo (o último de [`CheckedProgram::scopes`]) os tem.
    fn dos_blocos(&self) -> impl Iterator<Item = (&String, &Symbol)> {
        let mut vistos = HashSet::new();
        let nomes = self.blocks.iter().skip(1).rev().flat_map(|b| b.iter().rev());
        nomes
            .filter(move |nome| vistos.insert(*nome))
            .filter_map(|nome| Some((nome, self.by_name.get(nome)?.last()?)))
    }

    /// Os nomes do topo do arquivo, na ordem em que entraram.
    fn do_arquivo(&self) -> impl Iterator<Item = (&String, &Symbol)> {
        let nomes = self.blocks.first().into_iter().flatten();
        nomes.filter_map(|nome| Some((nome, self.by_name.get(nome)?.first()?)))
    }
}

// ---- AST tipada ---------------------------------------------------------

/// Programa já verificado: cada função top-level com seu tipo resolvido.
pub type TypedProgram = Vec<TypedTopLevel>;

#[derive(Debug, Clone, PartialEq)]
pub enum TypedTopLevel {
    /// A tabela de rotas do programa (T129), já plana: uma entrada por
    /// rota, com os prefixos somados e os controladores resolvidos.
    Rotas {
        loc: Loc,
        rotas: Vec<RotaChecada>,
        /// `erro -> f` (T166), se declarado.
        pagina_de_erro: Option<PaginaDeErro>,
        /// Os prefixos dos blocos de `rotas api` (T166): o caminho que não
        /// existe debaixo deles responde o erro em JSON.
        prefixos_api: Vec<String>,
        /// `usuario -> f` (T172), se declarado.
        usuario: Option<ProvedorDeUsuario>,
    },
    /// O bloco `tarefas` (T178), com as funções resolvidas.
    Tarefas {
        loc: Loc,
        tarefas: Vec<TarefaChecada>,
    },
    /// Os metadados de um `modelo` (T148): tabela, colunas e relações. O
    /// record do modelo é um `Record` à parte, que vem antes deste nó.
    Modelo {
        loc: Loc,
        meta: MetaModelo,
    },
    Func {
        loc: Loc,
        islocal: bool,
        name: String,
        params: Vec<(String, Type)>,
        rettypes: Vec<Type>,
        /// `Box` para a variante não inflar `TypedTopLevel` inteiro (clippy
        /// `large_enum_variant`) — mesmo espírito do `Box` em
        /// `TypedStat::For.inc`.
        body: Box<TypedStat>,
        /// Efeitos e ciclo de chamadas (T116), calculados por
        /// [`crate::efeitos::inferir`] depois de todo o módulo checado.
        inferido: Inferido,
    },
    /// Declaração de `record` (T25 — estrutural: T26 é quem passa a aceitar
    /// `record` na passada 1; até lá, `collect_signature` continua
    /// rejeitando-o com erro claro, e esta variante nunca é construída).
    Record {
        loc: Loc,
        name: String,
        fields: Vec<(String, Type)>,
        /// Regras de validação de cada campo (T118), na ordem de `fields`.
        regras: Vec<Vec<ast::Regra>>,
        /// O record tem `validar()`: regra própria ou record validável
        /// aninhado.
        validavel: bool,
    },
    /// Declaração de `enum` (T76) — o análogo de [`TypedTopLevel::Record`]
    /// para os tipos soma. Carrega as variantes já com os tipos dos campos
    /// resolvidos, na **ordem escrita**, porque é ela que o codegen (T77)
    /// usa para emitir o `enum` do Rust e que a mensagem de exaustividade
    /// usa para listar o que falta.
    Enum {
        loc: Loc,
        name: String,
        variants: Vec<(String, Vec<Type>)>,
    },
    /// Método (`function Produto:total()`) ou função associada
    /// (`function Produto.novo()`) de um record (T115).
    ///
    /// `params` **não** inclui o `self`: ele é implícito e só existe quando
    /// `estatico` é `false`. O codegen o acrescenta na frente, como
    /// `self_titan: &mut Produto` — composto por `&mut`, como qualquer outro
    /// parâmetro composto (ADR 0007).
    Method {
        loc: Loc,
        record: String,
        name: String,
        estatico: bool,
        params: Vec<(String, Type)>,
        rettypes: Vec<Type>,
        body: Box<TypedStat>,
        /// Efeitos e ciclo de chamadas (T116), calculados por
        /// [`crate::efeitos::inferir`] depois de todo o módulo checado.
        inferido: Inferido,
    },
    /// `foreign function abs(n: integer): integer` (T73) — vira um bloco
    /// `unsafe extern "C"` no Rust gerado. Não tem corpo, e por isso não
    /// carrega `body` nem `islocal`: o símbolo vem do linker.
    ForeignFunc {
        loc: Loc,
        name: String,
        params: Vec<(String, Type)>,
        rettypes: Vec<Type>,
    },
    /// Variável de módulo (T126): `local nome: T = exp` no topo. O valor
    /// inicial não tem efeito nenhum (conferido em `efeitos::conferir`).
    Var {
        loc: Loc,
        name: String,
        ty: Type,
        value: TypedExp,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedStat {
    Block {
        loc: Loc,
        stats: Vec<TypedStat>,
    },
    Decl {
        loc: Loc,
        name: String,
        ty: Type,
        value: TypedExp,
        /// Id interno da declaração, usado só pelo fix-up de mutabilidade —
        /// torna a correspondência atribuição → declaração explícita (e
        /// robusta a shadowing) em vez de depender da ordem de travessia.
        decl_id: usize,
        /// `true` quando alguma atribuição alcança esta declaração; o
        /// codegen (T14) emite `let mut` somente nesse caso.
        mutable: bool,
    },
    /// `local a, b = ...` (T67) — N>1 declarações de uma vez. Cada alvo é
    /// uma `Decl` completa (nome, tipo, `decl_id`, mutabilidade), então o
    /// fix-up de mutabilidade alcança **todos** eles, e `values` já vem no
    /// formato que o codegen precisa emitir (ver [`TypedMultiValues`]).
    DeclMulti {
        loc: Loc,
        targets: Vec<TypedDeclTarget>,
        values: TypedMultiValues,
    },
    /// `a, b = ...` (T67) — N>1 alvos de uma vez. A semântica do Lua exige
    /// que **todo** o lado direito seja avaliado antes de qualquer escrita
    /// (`a, b = b, a` troca de verdade), o que o codegen resolve com `let`
    /// temporários; ver [`TypedMultiValues`].
    AssignMulti {
        loc: Loc,
        targets: Vec<TypedLValue>,
        values: TypedMultiValues,
    },
    Call {
        loc: Loc,
        call: TypedExp,
    },
    Return {
        loc: Loc,
        exps: Vec<TypedExp>,
    },
    If {
        loc: Loc,
        thens: Vec<TypedThen>,
        elsestat: Option<Box<TypedStat>>,
    },
    While {
        loc: Loc,
        condition: TypedExp,
        block: Box<TypedStat>,
    },
    /// `repeat` (Fase 5, T64) — o laço que testa no fim. `block` é sempre um
    /// [`TypedStat::Block`], mas o escopo que ele representa engloba também
    /// `condition`: o `until` enxerga os `local` do corpo (semântica do Lua),
    /// e é por isso que `check_repeat` só fecha o escopo depois de tipar a
    /// condição. O codegen (`loop { corpo; if cond { break; } }`) emite os
    /// dois dentro das mesmas chaves, preservando a visibilidade.
    Repeat {
        loc: Loc,
        block: Box<TypedStat>,
        condition: TypedExp,
    },
    For {
        loc: Loc,
        name: String,
        ty: Type,
        start: TypedExp,
        finish: TypedExp,
        /// Sempre presente: quando omitido no fonte, vira `1`/`1.0` conforme
        /// o tipo da variável (como `checkfor`, `checker.lua:258-268`).
        /// `Box` para a variante não inflar o `TypedStat` inteiro
        /// (clippy `large_enum_variant`).
        inc: Box<TypedExp>,
        block: Box<TypedStat>,
    },
    /// `for`-in (Fase 5, T71) sobre array ou map, já resolvido para uma das
    /// duas formas por [`TypedForInKind`]. O container vem como
    /// [`TypedExp`] e não como nome porque `for x in f() do` é tão válido
    /// quanto `for x in v do`; o que o checker garante é que **nenhuma**
    /// mutação do container acontece dentro do corpo, o que é o que permite
    /// ao codegen emitir um `for` nativo do Rust sobre `.iter()` sem esbarrar
    /// no borrow checker.
    ForIn {
        loc: Loc,
        kind: TypedForInKind,
        /// O container iterado, já tipado (`{T}` ou `{K: V}`).
        container: TypedExp,
        block: Box<TypedStat>,
    },
    Assign {
        loc: Loc,
        target: TypedLValue,
        value: TypedExp,
    },
    /// `break` (Fase 4, T55) — só produzido dentro de `while`/`for`;
    /// `check_stat` rejeita fora de laço antes de chegar aqui.
    Break {
        loc: Loc,
    },
    /// `continue` (Fase 5, T63) — mesma disciplina de `Break`: só produzido
    /// dentro de laço, com a **mesma** checagem de `loop_depth`.
    Continue {
        loc: Loc,
    },
    /// `match e with ... end` em posição de comando (T76). O escrutinado já
    /// está tipado como [`Type::Sum`] — `check_match` recusa qualquer outra
    /// coisa —, e os braços já passaram pela checagem de exaustividade,
    /// então o codegen (T77) emite um `match` do Rust sem ter de reconferir
    /// nada.
    Match {
        loc: Loc,
        exp: TypedExp,
        arms: Vec<TypedMatchArm<TypedStat>>,
    },
}

/// Um braço de `match` já verificado (T76), genérico no corpo pela mesma
/// razão que [`ast::MatchArm`] é: um [`TypedStat`] no comando, um
/// [`TypedExp`] na expressão.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedMatchArm<T> {
    pub loc: Loc,
    pub pattern: TypedPattern,
    pub body: T,
}

/// Padrão de um braço já resolvido contra a declaração do `enum` (T76).
///
/// Ao contrário de [`ast::Pattern`], os campos ligados aqui já vêm com o
/// **tipo** que a declaração da variante lhes dá — o parser só viu nomes. É
/// isso que permite ao codegen emitir o padrão do Rust e decidir o deref dos
/// campos encaixotados sem consultar a tabela de enums.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedPattern {
    Variant {
        loc: Loc,
        /// Nome do `enum` a que a variante pertence — o codegen precisa dele
        /// para escrever o caminho `Enum::Variante` do padrão.
        enum_name: String,
        name: String,
        /// Nome e tipo de cada campo ligado, na ordem posicional da
        /// declaração.
        fields: Vec<(String, Type)>,
    },
    Wildcard {
        loc: Loc,
    },
}

/// Alvo de uma atribuição já verificado (T25 — estrutural; T29/T30 são quem
/// passam a construir `Index`/`Field`). `Name` é o único alvo que a passada 2
/// constrói nesta fase — `v[i] = x` e `p.campo = x` seguem rejeitados em
/// `check_assign` até essas tarefas.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedLValue {
    Name(String),
    /// Atribuição a uma variável de módulo inteira (T126).
    ModVar(String),
    Index {
        base: Box<TypedExp>,
        index: Box<TypedExp>,
    },
    Field {
        base: Box<TypedExp>,
        name: String,
    },
}

/// As duas formas de `for`-in (T71), separadas depois que o checker
/// conheceu o tipo do container — o parser só viu "um ou mais nomes".
///
/// Cada variante já carrega o tipo do que é ligado por volta, porque o
/// codegen precisa dele para decidir se o valor vindo do iterador entra
/// clonado (compostos e `String`, ADR 0006) ou copiado (escalares).
#[derive(Debug, Clone, PartialEq)]
pub enum TypedForInKind {
    /// `for x in v do` sobre `{T}` — `elem_ty` é o `T`.
    Array { name: String, elem_ty: Type },
    /// `for k, v in m do` sobre `{K: V}`.
    Map {
        key_name: String,
        key_ty: Type,
        value_name: String,
        value_ty: Type,
    },
}

/// Um alvo de `local a, b = ...` (T67), já verificado. É o mesmo conteúdo
/// que `TypedStat::Decl` carrega para uma declaração simples — menos o
/// valor, que na forma múltipla é comum a todos os alvos.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedDeclTarget {
    pub loc: Loc,
    pub name: String,
    pub ty: Type,
    /// Ver `TypedStat::Decl::decl_id`.
    pub decl_id: usize,
    /// Ver `TypedStat::Decl::mutable`; preenchido por `fixup_mutability`.
    pub mutable: bool,
}

/// O lado direito de uma declaração/atribuição múltipla (T67), nas duas
/// formas que a fonte permite — a distinção é do checker, não do codegen,
/// porque é ela que decide a aridade.
#[derive(Debug, Clone, PartialEq)]
pub enum TypedMultiValues {
    /// `local a, b = f()` / `a, b = f()`: **uma** chamada cuja assinatura
    /// declara exatamente tantos retornos quantos são os alvos. O codegen
    /// desestrutura a tupla da T66 num único `let`.
    Call(TypedExp),
    /// `a, b = b, a`: uma expressão por alvo, na ordem. O codegen avalia
    /// **todas** em `let` temporários antes de escrever em qualquer alvo —
    /// é o que faz o swap trocar de verdade (armadilha da T67).
    List(Vec<TypedExp>),
}

/// Lado esquerdo de uma atribuição já resolvido (T67): o que
/// `check_assign_target` apurou sobre um alvo antes de o valor ser tipado.
/// Existe para a atribuição múltipla poder validar **todos** os alvos com a
/// mesma máquina que a single-target sempre usou.
struct AssignTarget {
    lvalue: TypedLValue,
    /// Tipo que o alvo aceita — também o contexto passado a `check_exp`.
    ty: Type,
    /// `Some` quando o alvo (ou a raiz da cadeia) é uma local; é este id
    /// que `fixup_mutability` procura para emitir `let mut`.
    decl_id: Option<DeclId>,
    /// `Some` só para o alvo que é um nome simples — a mensagem de tipo
    /// incompatível o cita, e a de `v[i]`/`p.campo` não.
    name: Option<String>,
}

/// Ramo `then` já verificado de um `TypedStat::If`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedThen {
    pub loc: Loc,
    pub condition: TypedExp,
    pub block: TypedStat,
    /// Nomes que a condição deste ramo estreitou de `T?` para `T` (T68), na
    /// ordem em que aparecem na condição. Dentro de `block` cada um deles
    /// **já** tem o tipo base — é o que faz `if x ~= nil then print(x) end`
    /// tipar sem o usuário escrever desembrulho nenhum.
    ///
    /// O codegen (T69) lê esta lista para emitir `if let Some(x) = x` em vez
    /// de comparar com `None` e desembrulhar dentro do corpo; enquanto ela
    /// estiver vazia — o caso de toda condição que não testa opcional —
    /// nada muda na emissão.
    ///
    /// **Armadilha para a T69:** um `if let Some(x) = x` liga um `x` novo,
    /// então uma atribuição a `x` dentro do ramo escreveria na ligação e
    /// não na variável de fora. O checker não proíbe essa atribuição (ela é
    /// válida e tipa contra o **tipo base**, o que aliás impede
    /// `x = nil` lá dentro), então quem emitir precisa escrever de volta —
    /// `if let Some(x) = x` sobre uma referência, ou o `match` equivalente.
    pub narrowed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedExp {
    pub loc: Loc,
    pub ty: Type,
    pub kind: TypedExpKind,
}

/// A quem uma chamada (`TypedExpKind::Call`) resolve (T39). Três formas —
/// `f(x)`/`print(x)` direto, `data.read_csv(x)` qualificado por módulo
/// (T39) e `df.soma(x)` método sobre um tipo opaco (T40) — que o codegen
/// (T42) emite de três jeitos distintos.
#[derive(Debug, Clone, PartialEq)]
pub enum Callee {
    Direct(String),
    /// Chamada a uma função declarada por `foreign function` (T73). Só o
    /// codegen diferencia de [`Callee::Direct`] — a tipagem dos argumentos é
    /// a mesma —, e a diferença é toda de emissão: sem mangling (o nome é do
    /// símbolo do linker), envolta em `unsafe`, e com `string` convertida
    /// para `CString` na chamada.
    Foreign(String),
    Module {
        module: String,
        name: String,
    },
    Method {
        recv: Box<TypedExp>,
        module: String,
        name: String,
    },
    /// `p.total()` ou `p:total()` com `p` de um record que declara
    /// `function Produto:total()` (T115). O receptor vira o primeiro
    /// argumento, por `&mut`, como em [`Callee::Method`].
    RecordMethod {
        recv: Box<TypedExp>,
        record: String,
        name: String,
    },
    /// `Produto.novo(...)` — função associada de record, sem receptor
    /// (T115).
    Static { record: String, name: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedExpKind {
    Nil,
    Bool(bool),
    Integer(i64),
    Float(f64),
    /// Um literal `decimal` (T146), no texto canônico (`"32.90"`: as casas
    /// escritas ficam).
    Decimal(String),
    /// Um literal `data` (T147): os dias desde 1970-01-01, já conferidos.
    Data(i64),
    /// Um literal `data_hora` (T147): os milissegundos desde a época.
    DataHora(i64),
    /// A leitura do campo de relação de um modelo (T148): `exp` é o `Field`,
    /// de tipo `Relacao`, e o valor só sai se a consulta carregou a relação.
    LeRelacao {
        exp: Box<TypedExp>,
        modelo: String,
        campo: String,
    },
    /// A relação ainda não carregada, no literal de um modelo (T148).
    RelacaoVazia,
    /// A consulta de um modelo, sem passos (T150): `Produto.onde(...)`
    /// começa aqui.
    ConsultaDe { modelo: String },
    /// Um passo de consulta (`c.onde(...)`): outra consulta, sem banco.
    PassoDeConsulta {
        base: Box<TypedExp>,
        passo: Box<PassoDeConsulta>,
    },
    /// O fim de uma consulta (`c.todos()`): vai ao banco.
    FimDeConsulta {
        base: Box<TypedExp>,
        fim: Box<FimDeConsulta>,
    },
    /// `p:salvar()` ou `p:excluir()` (T151): vai ao banco. `alvo` é o
    /// registro; no `salvar`, um lugar que muda (o `id`, o `automatico`).
    MetodoDeRegistro {
        alvo: Box<TypedExp>,
        modelo: String,
        metodo: MetodoDeRegistro,
    },
    /// `rota("produtos.mostra", p.id)` (T158): o caminho de uma rota pelo
    /// nome. Os argumentos são os `{param}` do caminho, na ordem. O
    /// `caminho` é preenchido pelo driver, que confere o uso contra as
    /// rotas do módulo principal, checado por último.
    Rota {
        nome: String,
        args: Vec<TypedExp>,
        caminho: CaminhoDaRota,
    },
    /// `tarefa("avisa", p.id)` (T178): põe uma tarefa na fila do banco. O
    /// driver confere o uso contra o bloco `tarefas`.
    Tarefa {
        nome: String,
        args: Vec<TypedExp>,
    },
    /// `t("carrinho.itens", {n = total})` (T184): a mensagem no idioma da
    /// requisição. O driver a põe na `celula`, uma por idioma.
    Traducao {
        chave: String,
        valores: Vec<(String, TypedExp)>,
        celula: CelulaDaTraducao,
    },
    /// Uma parte de um `<form acao>` de template (T163): `args[0]` é a
    /// `acao` (o caminho) e, no `Valor`, `args[1]` é o `value` do autor.
    /// `texto` é o valor literal da caixa ou da `<option>`. A `celula` é
    /// preenchida pelo driver, como o caminho do `Rota`.
    Formulario {
        parte: ParteDoFormulario,
        campo: String,
        texto: String,
        args: Vec<TypedExp>,
        celula: CelulaDoFormulario,
    },
    String(String),
    Var(String),
    /// Leitura de uma variável de módulo (T126). Separada de `Var` porque
    /// uma local pode ter o mesmo nome e escondê-la, e os dois backends a
    /// emitem de outro jeito (`estado.nome` no Rust).
    ModVar(String),
    Call {
        callee: Callee,
        args: Vec<TypedExp>,
    },
    Concat(Vec<TypedExp>),
    Binop {
        op: BinOp,
        lhs: Box<TypedExp>,
        rhs: Box<TypedExp>,
    },
    Unop {
        op: UnOp,
        exp: Box<TypedExp>,
    },
    /// `v[i]` (T25 — estrutural; T29 é quem passa a construir este nó em
    /// `check_var`, que hoje rejeita `VarBracket` com erro claro).
    Index {
        base: Box<TypedExp>,
        index: Box<TypedExp>,
    },
    /// `p.campo` (T25 — estrutural; T30 é quem passa a construir este nó em
    /// `check_var`, que hoje rejeita `VarDot` com erro claro).
    Field {
        base: Box<TypedExp>,
        name: String,
    },
    /// `{1, 2, 3}` desambiguado como array pelo checker (T25 — estrutural;
    /// T31 constrói). Três nós de literal distintos, não um `InitList`
    /// genérico, porque a desambiguação já aconteceu aqui — o codegen ganha
    /// `match` exaustivo em vez de reinspecionar os campos.
    ArrayLit(Vec<TypedExp>),
    /// `Nome{x = 1, y = 2}` desambiguado como record (T25 — estrutural; T32
    /// constrói).
    RecordLit {
        type_name: String,
        fields: Vec<(String, TypedExp)>,
    },
    /// `{["a"] = 1}` desambiguado como map (T25 — estrutural; T33 constrói).
    MapLit(Vec<(TypedExp, TypedExp)>),
    /// Ajuste de uma chamada com N>1 retornos usada em posição escalar
    /// (T65 — o `ExpAdjust` de `ast.rs`): a chamada produz uma tupla e só o
    /// primeiro valor interessa. O `ty` do `TypedExp` que envolve este nó já
    /// é o do primeiro retorno; `exp` é sempre um `Call`.
    Adjust(Box<TypedExp>),
    /// `index`-ésimo (base 0) valor de retorno de uma chamada com N>1
    /// retornos (T65 — o `ExpExtra` de `ast.rs`). `exp` é sempre um `Call`.
    Extra {
        exp: Box<TypedExp>,
        index: usize,
    },
    /// Injeção `T → T?` (T68): um valor do tipo base entregue onde o destino
    /// declara `T?`. O `ty` do `TypedExp` que envolve este nó é o `Option`;
    /// `exp` é o valor original, com o tipo base.
    ///
    /// É um nó explícito, e não um `ty` reescrito em silêncio, porque é
    /// exatamente aqui que o codegen (T69) emite o `Some(...)` — decidir
    /// isso no checker, onde o tipo do destino é conhecido, evita o backend
    /// ter de reinferir contexto. O `nil` entregue a um `T?` **não** passa
    /// por aqui: continua `TypedExpKind::Nil`, só que com `ty` opcional, e
    /// vira `None`.
    SomeOf(Box<TypedExp>),
    /// Cast `as` (T70). O `ty` do `TypedExp` que envolve este nó já é o tipo
    /// **de destino**; `exp` carrega o de origem, que o codegen ainda precisa
    /// para saber o que empacotar ao subir para `value`.
    ///
    /// O cast de identidade não chega aqui: `check_cast` devolve o operando
    /// intacto, então o backend nunca emite conversão à toa.
    Cast {
        kind: CastKind,
        exp: Box<TypedExp>,
    },
    /// Construção de variante de `enum` (T76): `ExpInteger(42)`, ou
    /// `ExpNil` sem payload.
    ///
    /// O parser não distingue isto de uma chamada de função — as duas formas
    /// se escrevem igual (decisão da T75) —, então é `check_call` quem
    /// decide, consultando a tabela de enums, e é aqui que a decisão fica
    /// registrada: o codegen emite `Enum::Variante(args)` sem reinspecionar
    /// nome nenhum.
    VariantLit {
        enum_name: String,
        variant: String,
        args: Vec<TypedExp>,
    },
    /// `match e with ... end` em posição de expressão (T76). O `ty` do
    /// [`TypedExp`] que envolve este nó é o tipo **comum** a todos os
    /// braços, que `check_match_exp` já exigiu.
    Match {
        exp: Box<TypedExp>,
        arms: Vec<TypedMatchArm<TypedExp>>,
    },
}

/// Qual das conversões de [`TypedExpKind::Cast`] o backend deve emitir (T70).
///
/// Enum, e não um par de tipos que o codegen reinspecionaria: a decisão já foi
/// tomada em `check_cast`, com os tipos em mãos, e reduzi-la a quatro casos
/// deixa o `match` da emissão exaustivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastKind {
    /// `integer as float` — sempre exato para as magnitudes que um `i64`
    /// representa em `f64` sem perda, e arredondado para o `f64` mais próximo
    /// acima disso, que é o comportamento do `as` do Rust.
    IntToFloat,
    /// `float as integer` — **trunca** em direção a zero (`3.9` → `3`,
    /// `-3.9` → `-3`), não arredonda para baixo como o `//` da T61.
    FloatToInt,
    /// `integer as decimal` (T146) — exato.
    IntToDecimal,
    /// `decimal as float` (T146) — o float mais próximo.
    DecimalToFloat,
    /// `x as value` — empacota no `titan_runtime::Value` correspondente.
    ToValue,
    /// `v as T` com `v: value` — desempacota, abortando em tempo de execução
    /// se o `value` guardar outro tipo.
    FromValue,
}

/// Operador binário já resolvido (T13). Enum, não `String`, para o `match`
/// do codegen ser exaustivo; a conversão a partir da grafia do fonte
/// acontece uma única vez, em `check_binop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    /// `//` — divisão com piso (T61). Não é o `/` do Rust: para inteiros o
    /// Rust trunca em direção a zero e o Titan/Lua arredonda para baixo.
    IDiv,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    /// `&` — bitwise AND (T61).
    BAnd,
    /// `|` — bitwise OR (T61).
    BOr,
    /// `~` **binário** — XOR no Titan (o `~` unário é NOT, e o `^` do Titan
    /// é potência, não XOR). Vira `^` na emissão (T61).
    BXor,
    /// `<<` — deslocamento à esquerda (T61).
    Shl,
    /// `>>` — deslocamento à direita (T61).
    Shr,
}

impl BinOp {
    /// Grafia do operador no fonte Titan — as mesmas strings que o parser
    /// coloca em `ExpBinop.op`. Desde a T61 cobre todos os operadores
    /// binários que o parser produz (bitwise e `//` inclusive); `None`
    /// sobra só para AST montada à mão, que vira erro claro no chamador.
    fn from_source(op: &str) -> Option<BinOp> {
        Some(match op {
            "+" => BinOp::Add,
            "-" => BinOp::Sub,
            "*" => BinOp::Mul,
            "/" => BinOp::Div,
            "%" => BinOp::Mod,
            "^" => BinOp::Pow,
            "==" => BinOp::Eq,
            "~=" => BinOp::Ne,
            "<" => BinOp::Lt,
            ">" => BinOp::Gt,
            "<=" => BinOp::Le,
            ">=" => BinOp::Ge,
            "and" => BinOp::And,
            "or" => BinOp::Or,
            "//" => BinOp::IDiv,
            "&" => BinOp::BAnd,
            "|" => BinOp::BOr,
            // Titan `~` binário é XOR (o `^` é potência) — ver `BinOp::BXor`.
            "~" => BinOp::BXor,
            "<<" => BinOp::Shl,
            ">>" => BinOp::Shr,
            _ => return None,
        })
    }
}

/// Uma ocorrência de nome resolvida com sucesso pela passada 2 — índice
/// colateral para hover e go-to-definition (PRD.md, T49). Não influencia a
/// checagem de tipos: só registra, no momento em que já é conhecido, o que
/// a symtab (uma pilha de `HashMap` que some ao fechar o bloco) descartaria.
///
/// `use_loc`/`name` dão o range clicável no LSP (`use_loc` até
/// `use_loc + name.chars().count()`); `def_loc` é para onde
/// go-to-definition salta; `type_name` é o texto pronto para hover, já
/// formatado por [`type_name`] — a mesma função que o checker usa nas
/// mensagens de erro.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolUse {
    pub use_loc: Loc,
    /// [`SEM_DEFINICAO`] no que é da linguagem: `print`, `texto.maiusculas`.
    pub def_loc: Loc,
    /// O módulo do programa em que a declaração está (T191); `None` neste.
    pub modulo: Option<String>,
    pub name: String,
    pub type_name: String,
}

/// Um símbolo em escopo — o que o autocomplete de posição de expressão
/// oferece (T50): nome, tipo formatado (para o `detail` do item) e, quando
/// é módulo (`import data`, sem membro `.` de valor — completado à parte),
/// o **nome real** do módulo.
///
/// `module` guarda esse nome real em vez de um simples `is_module: bool`
/// porque desde a T72 o nome do símbolo pode ser um alias (`d` em `import
/// data as d`) — e é o nome real que resolve contra
/// `capabilities::lookup_module`. `None` para tudo que não é módulo.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopedSymbol {
    pub name: String,
    pub type_name: String,
    pub module: Option<String>,
}

impl ScopedSymbol {
    fn de((name, symbol): (&String, &Symbol)) -> ScopedSymbol {
        let module = match &symbol.kind {
            SymbolKind::Module { name } => Some(name.clone()),
            _ => None,
        };
        ScopedSymbol { name: name.clone(), type_name: texto_do_tipo(&symbol.ty), module }
    }
}

/// Os símbolos declarados nos blocos em volta de um ponto do programa —
/// snapshot tirado ao fechar cada bloco léxico (T50); os do topo do arquivo
/// estão no último snapshot, que é o dele. Como `ast::Stat` não guarda a `Loc` de
/// fechamento do bloco, o intervalo é aproximado pela `Loc` de abertura
/// (`start`) até a última `Loc` vista dentro dele (`end`); blocos aninhados
/// produzem snapshots aninhados, e o autocomplete escolhe o de intervalo mais
/// estreito que contém o cursor (o mais interno).
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeSnapshot {
    pub start: Loc,
    pub end: Loc,
    pub symbols: Vec<ScopedSymbol>,
}

/// Saída completa de [`check`]: a AST tipada (o que `codegen` consome) mais
/// os índices que o LSP consome — usos (T49) e escopos (T50). Separados de
/// `TypedProgram` para não obrigar `codegen`, que não precisa deles, a lidar
/// com eles.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedProgram {
    pub program: TypedProgram,
    pub uses: Vec<SymbolUse>,
    pub scopes: Vec<ScopeSnapshot>,
    /// Diagnósticos que **não** impedem a compilação (T76) — hoje só o
    /// braço curinga `_` de um `match` que já cobre todas as variantes.
    ///
    /// Lista separada de `errors`, e não uma `CheckError` com um campo de
    /// severidade, porque quem consome as duas as trata de forma oposta: um
    /// erro aborta a compilação, um aviso é impresso e o programa segue. O
    /// tipo é o mesmo ([`CheckError`]) porque a *forma* do diagnóstico —
    /// mensagem em português mais posição — é a mesma.
    pub warnings: Vec<CheckError>,
    /// Métodos e funções associadas dos records do programa (T115) — o que
    /// o autocomplete oferece depois de `p.` e de `Produto.`.
    pub metodos: MetodosDeRecord,
    /// Os `rota(nome, ...)` do módulo (T158), que o driver confere depois
    /// do módulo principal, onde as rotas são declaradas.
    pub rotas_usadas: Vec<UsoDeRota>,
    /// Os `tarefa(...)` do módulo (T178), idem.
    pub tarefas_usadas: Vec<UsoDeTarefa>,
    /// Os `t(...)` do módulo (T184), idem.
    pub traducoes_usadas: Vec<UsoDeTraducao>,
    /// Os provedores escritos em `oidc.inicia("nome", ...)` (T185), que o
    /// driver confere contra o titan.toml.
    pub provedores_usados: Vec<(Loc, String)>,
    /// As partes dos `<form acao>` dos templates do módulo (T163), que o
    /// driver confere junto.
    pub formularios_usados: Vec<UsoDeFormulario>,
}

/// O que um módulo de usuário oferece a quem o importa (T81).
///
/// **Visibilidade:** `local function` **não** entra em `funcs` — entra em
/// [`ModuloExportado::locais`], que existe só para a mensagem de erro poder
/// dizer *por que* o nome não está disponível em vez de um "não tem função
/// 'f'" que mandaria o usuário procurar um erro de digitação. Record e
/// `enum` não têm forma local nesta fase e são sempre exportados.
///
/// **Limite conhecido, que a T82 fecha:** [`Type::Record`] e [`Type::Sum`]
/// são nominais **pelo nome nu** (`Type::equals`), sem o módulo de origem.
/// Dois módulos que declarem, cada um, um `record Token` produzem tipos que
/// `equals` considera iguais, e o checker aceitaria passar um onde o outro é
/// esperado. Qualificar o nome aqui não resolveria: o nome também é o da
/// `struct` emitida, e reescrevê-lo mudaria o Rust gerado para o programa de
/// arquivo único, que a T80 exige preservar byte-a-byte. O lugar de resolver
/// é a T82, que já precisa dar ao tipo nominal o seu módulo de origem
/// (`rust_type_name` qualificado, `lexer::Token`) para emitir os `mod` —
/// e é o mesmo dado que faltaria aqui. Até lá o risco é real, mas estreito:
/// exige dois módulos com um tipo de mesmo nome e uma passagem entre eles.
///
/// **Por que um resumo e não o `Checker` inteiro:** quem importa precisa das
/// assinaturas e dos tipos nomeados, não das locais, dos escopos nem do
/// corpo tipado do outro módulo. Guardar só o que atravessa a fronteira é o
/// que impede um módulo de alcançar o que o outro não exportou — a mesma
/// disciplina de [`crate::capabilities::Capability`], que descreve uma
/// capability sem carregar o crate dela.
/// Um método ou função associada de record (T115), como a tabela do checker
/// o guarda: a assinatura **sem** o `self`.
#[derive(Debug, Clone, PartialEq)]
pub struct Metodo {
    pub params: Vec<Type>,
    pub rettypes: Vec<Type>,
    /// `true` para `function Produto.novo()` (sem `self`), `false` para
    /// `function Produto:total()`.
    pub estatico: bool,
    pub def_loc: Loc,
    /// Efeitos inferidos (T116). `NENHUM` até `efeitos::inferir` rodar no
    /// fim da checagem do módulo — e é esse valor final que os importadores
    /// leem dos exports.
    pub efeitos: Efeitos,
}

/// Métodos por record: nome do record → nome do método → [`Metodo`].
pub type MetodosDeRecord = HashMap<String, HashMap<String, Metodo>>;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModuloExportado {
    /// Funções não-locais: nome → [`Type::Function`].
    pub funcs: HashMap<String, Type>,
    /// Records declarados no módulo: nome → [`Type::Record`].
    pub records: HashMap<String, Type>,
    /// Enums declarados no módulo: nome → [`Type::Sum`].
    pub enums: HashMap<String, Type>,
    /// Nomes de `local function` — não chamáveis de fora, guardados só para
    /// a mensagem de erro.
    pub locais: HashSet<String>,
    /// Métodos e funções associadas dos records do módulo (T115). Vão junto
    /// com o record: quem recebe um `Produto` de outro módulo chama
    /// `p.total()` como se o record fosse local.
    pub metodos: MetodosDeRecord,
    /// Efeitos de cada função exportada (T116), pelo nome — os dos métodos
    /// ficam em [`Metodo::efeitos`], dentro de `metodos`.
    pub efeitos: HashMap<String, Efeitos>,
    /// Regras de validação dos records exportados (T118): o importador
    /// precisa do `padrao` para preencher um literal de record.
    pub regras: HashMap<String, Vec<Vec<ast::Regra>>>,
    /// Os nomes dos parâmetros de cada função exportada (T129): o
    /// `{id}` de uma rota casa pelo nome com o parâmetro do controlador.
    pub parametros: HashMap<String, Vec<String>>,
    /// Os modelos do módulo (T148): o importador precisa deles para a
    /// relação, o literal e o `privado`.
    pub modelos: HashMap<String, MetaModelo>,
    /// Onde cada nome foi declarado (T191), para o ir para a definição.
    pub onde: Posicoes,
}

/// As posições das declarações de um módulo.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Posicoes {
    /// Funções, records, enums, modelos e componentes.
    pub nomes: HashMap<String, Loc>,
    /// Os campos, por record e campo.
    pub campos: HashMap<(String, String), Loc>,
}

impl ModuloExportado {
    /// A função exportada de nome `name`, se houver.
    pub fn func(&self, name: &str) -> Option<&Type> {
        self.funcs.get(name)
    }

    /// O tipo nominal (record ou `enum`) de nome `name`, se houver.
    ///
    /// Record e `enum` dividem o mesmo espaço de nomes dentro de um módulo
    /// (`collect_record_names` recusa a colisão), então a ordem da consulta
    /// não decide nada — é a mesma razão de `resolve_type` consultar as duas
    /// tabelas em sequência.
    pub fn tipo(&self, name: &str) -> Option<&Type> {
        self.records.get(name).or_else(|| self.enums.get(name))
    }

    /// Os nomes exportados, em ordem alfabética — para as mensagens de erro
    /// listarem o que o módulo *tem*, no mesmo molde de
    /// [`crate::capabilities::Capability`].
    pub fn nomes(&self) -> Vec<&str> {
        let mut nomes: Vec<&str> = self
            .funcs
            .keys()
            .chain(self.records.keys())
            .chain(self.enums.keys())
            .map(String::as_str)
            .collect();
        nomes.sort_unstable();
        nomes
    }
}

/// Os módulos de usuário já checados, pelo nome com que os outros os
/// importam — o que o driver acumula ao descer a ordem topológica (T81).
pub type Exportacoes = HashMap<String, ModuloExportado>;

/// A que um nome importado resolve: uma capability do compilador
/// (`import data`, T38) ou um módulo de usuário do manifesto
/// (`import lexer`, T81).
///
/// As duas formas convivem na mesma tabela (`Checker::modules`) porque
/// resolvem no **mesmo ponto** — `data.f(...)` e `lexer.f(...)` são a mesma
/// sintaxe, e separá-las em duas tabelas obrigaria todo consumidor
/// (`resolve_callee`, `resolve_type`, `check_assign`, o snapshot de escopo)
/// a consultar as duas e a decidir a precedência de novo, cada um por conta
/// própria. Com uma tabela só, a precedência é decidida uma vez, em
/// `collect_signature`: capability primeiro, módulo de usuário depois.
#[derive(Clone)]
pub enum ModuleRef {
    /// `import data` — resolve contra `capabilities.rs` (T37).
    Capability(&'static crate::capabilities::Capability),
    /// `import lexer` — resolve contra os símbolos exportados pelo módulo de
    /// mesmo nome no grafo (T81). Carrega o nome **real** do módulo (o do
    /// manifesto), nunca o alias local: é ele que o codegen (T82) usa para
    /// nomear o `mod` do Rust gerado.
    Usuario(String),
}

/// `Debug` e `PartialEq` à mão porque [`crate::capabilities::Capability`]
/// não os deriva (é uma tabela de constantes, não um valor que se compara) —
/// e porque a identidade de um módulo é o **nome**, não a estrutura: duas
/// referências ao mesmo módulo são a mesma coisa, tenham ou não vindo do
/// mesmo ponteiro `'static`.
impl std::fmt::Debug for ModuleRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModuleRef::Capability(c) => write!(f, "Capability({})", c.titan_name),
            ModuleRef::Usuario(nome) => write!(f, "Usuario({nome})"),
        }
    }
}

impl PartialEq for ModuleRef {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ModuleRef::Capability(a), ModuleRef::Capability(b)) => a.titan_name == b.titan_name,
            (ModuleRef::Usuario(a), ModuleRef::Usuario(b)) => a == b,
            _ => false,
        }
    }
}

/// Operador unário já resolvido (T13; `Len` acrescentado estruturalmente na
/// T25 — `#v`/`#s`, sem produtor ainda: `check_unop` só mapeia `-`/`not` do
/// parser).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Len,
    /// `~` **unário** — bitwise NOT sobre inteiro (T61). Vira `!` no Rust,
    /// o mesmo operador de `Not`, mas sobre `i64` em vez de `bool`.
    BNot,
}

// ---- Checker -------------------------------------------------------------

struct Checker {
    st: SymTab,
    errors: Vec<CheckError>,
    /// Diagnósticos que não impedem a compilação (T76) — ver
    /// [`CheckedProgram::warnings`].
    warnings: Vec<CheckError>,
    /// Próximo id de declaração `local` — os ids são globais e únicos, então
    /// não precisam de reset entre funções.
    next_decl_id: DeclId,
    /// Ids das declarações que receberam alguma atribuição (mesmo espírito
    /// do `var._decl._assigned = true` do original, `checker.lua:404`).
    assigned: HashSet<DeclId>,
    /// Tabela de tipos nomeados (T25 — estrutural; T26 é quem passa a
    /// popular isto em `collect_signature`, que hoje rejeita `record` com
    /// erro claro antes de chegar aqui). Não há tabela de tipos nomeados
    /// hoje — só primitivas e compostos estruturais são resolvidos em
    /// `resolve_type`.
    records: HashMap<String, Type>,
    /// Os metadados dos modelos deste módulo (T148), por nome do record.
    modelos: HashMap<String, MetaModelo>,
    /// Os nomes dos `modelo` deste módulo, antes de os metadados existirem.
    modelos_declarados: HashSet<String>,
    /// O componente cujas funções ou cujo template estão sendo checados
    /// (T148): ler um campo `privado` ali é erro, porque o navegador não o
    /// teria.
    em_componente: Option<String>,
    /// Módulos importados (`import data`, T38), no molde de `records`:
    /// **nome local** → entrada da tabela de capabilities
    /// (`capabilities.rs`, T37), consultada por `resolve_type`
    /// (`data.DataFrame`) e por `check_call`/`check_var` (T39/T40) para
    /// membros do módulo.
    ///
    /// A chave é o nome *local* porque é ele que o programa escreve à
    /// esquerda do `.` — com `import data as d` (T72) a chave é `d`. O nome
    /// real do módulo, que o codegen precisa para achar o caminho Rust, sai
    /// de `Capability::titan_name`, nunca desta chave.
    modules: HashMap<String, ModuleRef>,
    /// Os módulos de usuário que este pode importar (T81): o que o driver
    /// acumulou ao checar as dependências, na ordem topológica do grafo.
    ///
    /// Vazio no caminho de arquivo único e no LSP, e é exatamente isso que
    /// mantém o comportamento da T80 intacto: sem nenhuma entrada aqui, todo
    /// `import` que não é capability volta a cair na mensagem de sempre.
    exports: Exportacoes,
    /// Efeitos das funções deste módulo (T116), preenchidos no fim de `run`.
    efeitos_funcs: HashMap<String, Efeitos>,
    /// Regras de validação como escritas (T118), por record.
    regras_brutas: HashMap<String, Vec<Vec<ast::Regra>>>,
    /// Regras conferidas contra os tipos, por record e na ordem dos campos.
    regras: HashMap<String, Vec<Vec<ast::Regra>>>,
    /// Records deste módulo com `validar()` (regra própria ou aninhada).
    validaveis: HashSet<String>,
    /// Se este é o módulo **principal** do programa (T81) — o único de quem
    /// se exige uma `main`. Um módulo importado não tem ponto de entrada, e
    /// cobrá-la dele seria cobrar uma função que nunca seria chamada.
    principal: bool,
    /// Se é um módulo de `testes/` (T188).
    de_teste: bool,
    /// Índice colateral de usos resolvidos, para hover e go-to-definition
    /// (T49) — ver [`SymbolUse`].
    uses: Vec<SymbolUse>,
    /// Índice colateral de escopos, para autocomplete em posição de
    /// expressão (T50) — ver [`ScopeSnapshot`].
    scopes: Vec<ScopeSnapshot>,
    /// Última `Loc` vista durante a passada 2 — aproxima o fim de um bloco
    /// (que `ast::Stat` não guarda) para fechar o intervalo de um
    /// [`ScopeSnapshot`] quando o bloco fecha.
    last_loc: Loc,
    /// Tabela de tipos soma (T76), no molde exato de `records`: nome do
    /// `enum` → [`Type::Sum`] com os campos de cada variante já resolvidos.
    ///
    /// Separada de `records` — e não uma única tabela de "tipos nomeados" —
    /// porque as duas respondem a perguntas diferentes: `records` diz se
    /// `Nome{...}` é um literal de record, `enums` diz se `Variante(...)` é
    /// construção em vez de chamada de função. Unificá-las obrigaria todo
    /// consumidor a reinspecionar o `Type` para saber qual dos dois casos
    /// está olhando.
    enums: HashMap<String, Type>,
    /// Nome do `enum` a que cada variante pertence — `"ExpInteger"` →
    /// `"Exp"` —, o índice que desambigua construção de variante × chamada
    /// de função em `check_call` sem varrer `enums` inteira a cada nome.
    ///
    /// Uma variante pertence a **um** enum: dois enums com uma variante de
    /// mesmo nome são recusados em `collect_enums`, porque `ExpInteger(42)`
    /// não teria como escolher entre eles (não há contexto na sintaxe de
    /// construção).
    variant_owner: HashMap<String, String>,
    /// Local de declaração do *nome* de cada enum, pela mesma razão de
    /// `record_def_locs`: `Type::Sum` não carrega `Loc`, e o
    /// go-to-definition (T49) sobre `x: Exp` precisa dela.
    enum_def_locs: HashMap<String, Loc>,
    /// Local de declaração do *nome* de cada record (a chave do `record ...
    /// end`), separado de `records` porque `Type::Record` não carrega `Loc`.
    record_def_locs: HashMap<String, Loc>,
    /// Local de declaração de cada campo de record — `(nome do record, nome
    /// do campo) -> Loc`, pela mesma razão de `record_def_locs`.
    field_def_locs: HashMap<(String, String), Loc>,
    /// Profundidade de `while`/`for` aninhados (Fase 4, T55) — `break` só é
    /// válido quando `> 0`, e `continue` (T63) usa exatamente a mesma
    /// checagem. Incrementada/decrementada em `check_stat` ao entrar/sair do
    /// bloco do laço.
    loop_depth: usize,
    /// Nomes declarados por `foreign function` (T73), no molde de `modules`.
    ///
    /// Um símbolo externo é, para escopo e atribuição, idêntico a uma função
    /// top-level — daí continuar sendo [`SymbolKind::Global`] em vez de
    /// ganhar uma variante que forçaria um braço a mais em todo `match` de
    /// `SymbolKind` sem dizer nada de novo. O que **é** diferente é só a
    /// emissão (`unsafe`, `extern "C"`, `CString`), e é isso que este
    /// conjunto carrega até `resolve_callee`, que o converte em
    /// [`Callee::Foreign`].
    foreigns: HashSet<String>,
    /// Métodos e funções associadas dos records **deste** módulo (T115),
    /// preenchidos na passada 1. Os de records importados vêm de
    /// `exports` — ver [`Checker::metodo_de`].
    metodos: MetodosDeRecord,
    /// As variáveis de módulo já tipadas (T126), na ordem do fonte. São
    /// checadas depois das assinaturas (o valor inicial pode chamar uma
    /// função declarada adiante) e antes dos corpos (que as leem).
    vars_modulo: Vec<TypedTopLevel>,
    /// `true` enquanto o valor inicial de uma variável de módulo é checado:
    /// ali não se lê outra variável de módulo.
    em_inicializador: bool,
    /// Os `rota(nome, ...)` do módulo (T158).
    rotas_usadas: Vec<UsoDeRota>,
    tarefas_usadas: Vec<UsoDeTarefa>,
    traducoes_usadas: Vec<UsoDeTraducao>,
    provedores_usados: Vec<(Loc, String)>,
    /// As partes dos `<form acao>` (T163).
    formularios_usados: Vec<UsoDeFormulario>,
}

/// Loc sentinela para símbolos sem declaração em arquivo Titan (builtins da
/// stdlib, módulos `import`ados): não há para onde saltar no fonte do
/// usuário, então go-to-definition sobre eles é ignorado pelo LSP em vez de
/// apontar para um local sem sentido.
pub const SEM_DEFINICAO: Loc = Loc { line: 0, col: 0 };

impl Checker {
    fn new() -> Self {
        let mut st = SymTab::new();
        // Funções da stdlib vêm do runtime, registradas no escopo global —
        // não são palavras-chave (PRD.md, T5; tabela unificada na T25).
        for b in crate::builtins::BUILTINS {
            st.add_symbol(
                b.titan_name,
                Type::Function {
                    params: (b.params)(),
                    rettypes: vec![b.rettype.clone()],
                },
                SymbolKind::Global,
                SEM_DEFINICAO,
            );
        }
        Checker {
            st,
            errors: Vec::new(),
            warnings: Vec::new(),
            next_decl_id: 0,
            assigned: HashSet::new(),
            records: HashMap::new(),
            modelos: HashMap::new(),
            modelos_declarados: HashSet::new(),
            em_componente: None,
            enums: HashMap::new(),
            variant_owner: HashMap::new(),
            enum_def_locs: HashMap::new(),
            modules: HashMap::new(),
            exports: Exportacoes::new(),
            efeitos_funcs: HashMap::new(),
            regras_brutas: HashMap::new(),
            regras: HashMap::new(),
            validaveis: HashSet::new(),
            principal: true,
            de_teste: false,
            foreigns: HashSet::new(),
            metodos: MetodosDeRecord::new(),
            uses: Vec::new(),
            scopes: Vec::new(),
            last_loc: Loc { line: 0, col: 0 },
            record_def_locs: HashMap::new(),
            field_def_locs: HashMap::new(),
            loop_depth: 0,
            vars_modulo: Vec::new(),
            rotas_usadas: Vec::new(),
            tarefas_usadas: Vec::new(),
            traducoes_usadas: Vec::new(),
            provedores_usados: Vec::new(),
            formularios_usados: Vec::new(),
            em_inicializador: false,
        }
    }

    /// Atualiza a última `Loc` vista (T50) — chamado de todo ponto que já
    /// tinha uma `Loc` de statement/expressão em mãos, para o fim de um
    /// [`ScopeSnapshot`] acompanhar o quão longe no arquivo o bloco chegou.
    fn touch_loc(&mut self, loc: Loc) {
        if (loc.line, loc.col) > (self.last_loc.line, self.last_loc.col) {
            self.last_loc = loc;
        }
    }

    /// Fecha o bloco atual da symtab e grava o snapshot dos símbolos que
    /// estavam visíveis dentro dele (T50) — chamado em todo `close_block`
    /// exceto o do escopo global (sem `open_block` correspondente).
    fn close_scope(&mut self, start: Loc) {
        let symbols = self.st.dos_blocos().map(ScopedSymbol::de).collect();
        let end = self.last_loc;
        self.st.close_block();
        self.scopes.push(ScopeSnapshot { start, end, symbols });
    }

    /// Registra um uso resolvido (T49) — chamado do único lugar onde um nome
    /// vira `TypedExpKind::Var`/`Callee`/`Field`, sempre com a `Loc` de
    /// declaração já em mãos.
    fn record_use(&mut self, use_loc: Loc, def_loc: Loc, name: &str, ty: &Type) {
        self.registra_uso(use_loc, (None, def_loc), name, texto_do_tipo(ty));
    }

    fn registra_uso(&mut self, use_loc: Loc, (modulo, def_loc): (Option<String>, Loc), name: &str, type_name: String) {
        // O que o compilador escreve (os templates, a tabela de rotas) não
        // está no fonte.
        if !name.starts_with("titan_") {
            self.uses.push(SymbolUse { use_loc, def_loc, modulo, name: name.to_string(), type_name });
        }
    }

    /// O uso de um nome de outro módulo do programa (T191).
    fn usa_de_fora(&mut self, use_loc: Loc, modulo: &str, name: &str, ty: &Type) {
        if let Some(&onde) = self.exports.get(modulo).and_then(|e| e.onde.nomes.get(name)) {
            self.registra_uso(use_loc, (Some(modulo.to_string()), onde), name, texto_do_tipo(ty));
        }
    }

    /// O uso do nome de um módulo, em `modulo.x` (T191).
    fn usa_modulo(&mut self, use_loc: Loc, local: &str) {
        match self.modules.get(local) {
            Some(ModuleRef::Usuario(real)) => {
                let real = real.clone();
                self.registra_uso(use_loc, (Some(real), Loc { line: 1, col: 1 }), local, "módulo".to_string());
            }
            Some(ModuleRef::Capability(_)) => {
                self.registra_uso(use_loc, (None, SEM_DEFINICAO), local, "capability".to_string());
            }
            None => {}
        }
    }

    /// Onde o tipo `nome` foi declarado: aqui, ou num dos importados.
    fn onde_do_tipo(&self, nome: &str) -> Option<(Option<String>, Loc)> {
        if let Some(&aqui) = self.record_def_locs.get(nome).or_else(|| self.enum_def_locs.get(nome)) {
            return Some((None, aqui));
        }
        self.exports
            .iter()
            .find(|(_, e)| e.tipo(nome).is_some())
            .and_then(|(m, e)| Some((Some(m.clone()), *e.onde.nomes.get(nome)?)))
    }

    /// Onde o campo `campo` do record `record` foi declarado.
    fn onde_do_campo(&self, record: &str, campo: &str) -> Option<(Option<String>, Loc)> {
        let chave = (record.to_string(), campo.to_string());
        if let Some(&aqui) = self.field_def_locs.get(&chave) {
            return Some((None, aqui));
        }
        self.exports.iter().find_map(|(m, e)| Some((Some(m.clone()), *e.onde.campos.get(&chave)?)))
    }

    /// O uso de um método ou de uma função associada do `record`.
    fn usa_metodo(&mut self, use_loc: Loc, record: &str, name: &str, metodo: &Metodo) {
        let assinatura = Type::Function { params: metodo.params.clone(), rettypes: metodo.rettypes.clone() };
        let onde = (self.modulo_do_metodo(record, name), metodo.def_loc);
        self.registra_uso(use_loc, onde, name, texto_do_tipo(&assinatura));
    }

    /// O módulo de fora que declara o método, ou `None` se é deste.
    fn modulo_do_metodo(&self, record: &str, name: &str) -> Option<String> {
        if self.metodos.get(record).is_some_and(|ms| ms.contains_key(name)) {
            return None;
        }
        self.exports
            .iter()
            .find(|(_, e)| e.metodos.get(record).is_some_and(|ms| ms.contains_key(name)))
            .map(|(m, _)| m.clone())
    }

    fn error(&mut self, loc: Loc, message: impl Into<String>) {
        self.errors.push(CheckError {
            message: message.into(),
            loc,
        });
    }

    /// Mensagem do `import` que não resolveu contra fonte nenhuma (T81).
    ///
    /// O erro lista as **duas** fontes de módulo — as capabilities do
    /// compilador e os módulos do manifesto — porque quem escreveu
    /// `import lexer` não sabe (nem precisa saber) em qual das duas o
    /// compilador procurou; dizer só uma manda procurar o erro no lugar
    /// errado.
    ///
    /// **Sem módulo de usuário nenhum a mensagem é a de sempre**, palavra
    /// por palavra: num programa de arquivo único não há `[modulos]` para
    /// citar, e apontar para uma seção de um arquivo que não existe seria
    /// pior do que o silêncio. É a mesma distinção que
    /// `grafo::dependencias_de` faz com `multi_modulo`.
    fn erro_de_import_desconhecido(&self, modname: &str) -> String {
        let capabilities = crate::capabilities::available_module_names().join(", ");
        if self.exports.is_empty() {
            return format!("capability '{modname}' não existe; disponíveis: {capabilities}.");
        }
        let mut declarados: Vec<&str> = self.exports.keys().map(String::as_str).collect();
        declarados.sort_unstable();
        format!(
            "o módulo '{modname}' não existe; capabilities: {capabilities}; \
             declarados no manifesto: {}.",
            declarados.join(", ")
        )
    }

    /// Recusa um nome novo que colida com uma variante de `enum` (T76).
    ///
    /// Uma variante é construída escrevendo seu nome nu (`ExpNil`) ou
    /// chamando-o (`ExpInteger(42)`), e a desambiguação é pelo nome: uma
    /// local ou um parâmetro homônimo tornaria a construção inalcançável
    /// dentro daquele escopo — em silêncio, e só ali. Recusar a declaração
    /// é o que mantém `ExpNil` querendo dizer a mesma coisa no arquivo
    /// inteiro. É a mesma regra que `collect_signature` aplica às funções.
    fn reject_variant_name(&mut self, loc: Loc, name: &str) -> bool {
        let Some(dono) = self.variant_owner.get(name).cloned() else {
            return false;
        };
        self.error(
            loc,
            format!(
                "'{name}' é uma variante do enum '{dono}': escolha outro nome, \
                 ou a construção de '{name}' ficaria inacessível aqui."
            ),
        );
        true
    }

    /// Diagnóstico que não impede a compilação (T76) — ver
    /// [`CheckedProgram::warnings`].
    fn warning(&mut self, loc: Loc, message: impl Into<String>) {
        self.warnings.push(CheckError {
            message: message.into(),
            loc,
        });
    }

    // ---- Passada 1: assinaturas top-level ------------------------------

    /// Nomes que colidiriam com tipos do prelúdio do Rust se virassem o nome
    /// de uma `struct` gerada — lista fechada dada pelo PRD.md (T29).
    const RESERVED_RUST_NAMES: [&'static str; 5] = ["String", "Vec", "Option", "Box", "Result"];

    /// Registra o nome e os campos **brutos** de todos os records do
    /// programa (sem resolver tipos ainda) — passo 1 da checagem de records
    /// (T29). Rejeita nome duplicado, nome reservado do Rust e campo sem
    /// tipo/duplicado. Devolve `false` se algum desses erros ocorreu (o
    /// chamador então pula a detecção de ciclo e a resolução de tipos, que
    /// pressupõem uma lista limpa).
    fn collect_record_names(&mut self, program: &Program) -> HashMap<String, Vec<ast::Decl>> {
        let mut raw: HashMap<String, Vec<ast::Decl>> = HashMap::new();
        for node in program {
            let TopLevel::TopLevelRecord {
                loc,
                name,
                fields,
                regras,
            } = node
            else {
                continue;
            };
            self.regras_brutas.insert(name.clone(), regras.clone());
            // `self.enums` já está preenchido com os nomes (T76):
            // `record`/`enum` disputam o mesmo espaço de nomes de tipo.
            if raw.contains_key(name) || self.enums.contains_key(name) {
                self.error(*loc, format!("'{name}' já foi declarado antes."));
                continue;
            }
            if Self::RESERVED_RUST_NAMES.contains(&name.as_str()) {
                self.error(
                    *loc,
                    format!(
                        "'{name}' é um nome reservado do Rust; escolha outro nome de record."
                    ),
                );
                continue;
            }
            if TIPOS_DA_LINGUAGEM.contains(&name.as_str()) {
                self.error(*loc, nome_de_tipo_da_linguagem(name, "record"));
                continue;
            }
            let mut seen = HashSet::new();
            let mut ok = true;
            for field in fields {
                if !seen.insert(field.name.clone()) {
                    self.error(
                        field.loc,
                        format!("campo '{}' duplicado no record '{name}'.", field.name),
                    );
                    ok = false;
                }
                if field.r#type.is_none() {
                    self.error(
                        field.loc,
                        format!("campo '{}' precisa de um tipo explícito.", field.name),
                    );
                    ok = false;
                }
            }
            if ok {
                // Go-to-definition (T49): local do nome do record e de cada
                // campo, perdido depois que `Type::Record` guarda só nomes.
                self.record_def_locs.insert(name.clone(), *loc);
                for field in fields {
                    self.field_def_locs
                        .insert((name.clone(), field.name.clone()), field.loc);
                }
                raw.insert(name.clone(), fields.clone());
            }
        }
        raw
    }

    /// Detecta recursão direta ou indireta no grafo de dependência de
    /// records (um campo `TypeName` de um record para outro é uma aresta) —
    /// um record recursivo seria infinitamente grande em Rust sem `Box`
    /// (PRD.md, T29). DFS com três cores; devolve o nome do primeiro record
    /// já registrado envolvido em um ciclo, se houver.
    fn find_recursive_record(raw: &HashMap<String, Vec<ast::Decl>>) -> Option<String> {
        #[derive(Clone, Copy, PartialEq)]
        enum Color {
            White,
            Gray,
            Black,
        }
        fn dependencies(fields: &[ast::Decl]) -> Vec<&str> {
            fields
                .iter()
                .filter_map(|f| match &f.r#type {
                    Some(ast::Type::TypeName { name, .. }) => Some(name.as_str()),
                    _ => None,
                })
                .collect()
        }
        fn visit(
            name: &str,
            raw: &HashMap<String, Vec<ast::Decl>>,
            colors: &mut HashMap<String, Color>,
        ) -> bool {
            match colors.get(name).copied().unwrap_or(Color::White) {
                Color::Black => return false,
                Color::Gray => return true,
                Color::White => {}
            }
            colors.insert(name.to_string(), Color::Gray);
            if let Some(fields) = raw.get(name) {
                for dep in dependencies(fields) {
                    if raw.contains_key(dep) && visit(dep, raw, colors) {
                        return true;
                    }
                }
            }
            colors.insert(name.to_string(), Color::Black);
            false
        }

        let mut colors = HashMap::new();
        for name in raw.keys() {
            if visit(name, raw, &mut colors) {
                return Some(name.clone());
            }
        }
        None
    }

    /// Records primeiro, funções depois (T29): uma função pode receber um
    /// record declarado mais adiante no arquivo. `self.records` precisa
    /// estar completo antes de `resolve_param_types`/`resolve_types`
    /// resolverem qualquer `TypeName`.
    fn collect_records(&mut self, program: &Program) {
        // Enums primeiro, e em duas etapas (T76): os **nomes** entram já
        // aqui, como placeholders de variantes vazias, para que um record
        // possa ter um campo do tipo de um `enum` declarado adiante; os
        // campos das variantes só são resolvidos depois dos records, quando
        // `self.records` está completo e a referência inversa (uma variante
        // que carrega um record) resolve. É a mesma dança de placeholders
        // que os records já faziam entre si, esticada por um tipo.
        let raw_enums = self.collect_enum_names(program);

        let raw = self.collect_record_names(program);

        if let Some(cycle_name) = Self::find_recursive_record(&raw) {
            let loc = program
                .iter()
                .find_map(|node| match node {
                    TopLevel::TopLevelRecord { loc, name, .. } if name == &cycle_name => {
                        Some(*loc)
                    }
                    _ => None,
                })
                .unwrap_or(Loc { line: 1, col: 1 });
            self.error(
                loc,
                format!(
                    "o record '{cycle_name}' é recursivo (direta ou indiretamente); \
                     esta fase não suporta indireção para quebrar o ciclo."
                ),
            );
            // Os enums seguem sendo resolvidos: o programa já não compila,
            // mas resolvê-los evita uma cascata de "tipo 'Exp' desconhecido"
            // sobre um `enum` que não tem defeito nenhum.
            self.resolve_enum_fields(raw_enums);
            return;
        }

        // Placeholders (campos ainda vazios) para todo record, **antes** de
        // resolver qualquer campo: um record que se referencia só através de
        // um composto (`filhos: {No}`) não é recursão real (`Vec<No>` tem
        // tamanho finito, diferente de um campo `No` direto, já rejeitado
        // acima) — mas sem o nome já presente em `self.records`,
        // `resolve_type` não teria como resolver o `TypeName("No")` dentro
        // do `{No}` enquanto o próprio `No` ainda está sendo processado.
        for name in raw.keys() {
            self.records.insert(
                name.clone(),
                Type::Record {
                    name: name.clone(),
                    fields: Vec::new(),
                },
            );
        }

        // Ordem topológica (dependências diretas antes de quem as usa) só
        // para achar uma ordem de resolução estável; não é mais estritamente
        // necessária para correção (os placeholders acima já cobrem
        // qualquer ordem), mas mantém a mensagem de erro determinística.
        for name in Self::topological_order(&raw) {
            let fields = &raw[&name];
            let mut typed_fields = Vec::with_capacity(fields.len());
            let mut ok = true;
            for field in fields {
                // `unwrap`: `collect_record_names` já garantiu que todo
                // campo aqui tem `r#type: Some(..)`.
                let annotated = field.r#type.as_ref().unwrap();
                match self.resolve_type(annotated) {
                    Some(ty) => typed_fields.push((field.name.clone(), ty)),
                    None => ok = false,
                }
            }
            if ok {
                let record_ty = Type::Record {
                    name: name.clone(),
                    fields: typed_fields,
                };
                // Hover sobre o próprio nome do record e sobre cada campo na
                // declaração `record ... end` (T49) — só dá para registrar
                // aqui, depois que os campos têm `Type` resolvido.
                if let Some(&def_loc) = self.record_def_locs.get(&name) {
                    self.record_use(def_loc, def_loc, &name, &record_ty);
                }
                if let Type::Record { fields, .. } = &record_ty {
                    for (fname, fty) in fields {
                        if let Some(&floc) =
                            self.field_def_locs.get(&(name.clone(), fname.clone()))
                        {
                            self.record_use(floc, floc, fname, fty);
                        }
                    }
                }
                self.records.insert(name.clone(), record_ty);
            } else {
                // Resolução falhou (erro já reportado por `resolve_type`) —
                // remove o placeholder para não deixar um record "fantasma"
                // com campos vazios disponível ao resto do checker.
                self.records.remove(&name);
            }
        }

        // Campos das variantes por último (T76): agora `self.records` está
        // completo, então uma variante que carrega um record resolve.
        self.resolve_enum_fields(raw_enums);

        // Regras de validação (T118): só com os tipos dos campos resolvidos.
        self.conferir_regras();
    }

    /// Confere as regras de cada campo contra o tipo dele (T118), guarda as
    /// válidas em `self.regras`, decide quais records têm `validar()` —
    /// regra própria ou record validável aninhado, deste módulo ou de outro
    /// — e registra o método.
    fn conferir_regras(&mut self) {
        let mut nomes: Vec<String> = self.regras_brutas.keys().cloned().collect();
        nomes.sort();
        for nome in &nomes {
            let Some(Type::Record { fields, .. }) = self.records.get(nome).cloned() else {
                continue;
            };
            let brutas = self.regras_brutas[nome].clone();
            let mut tipadas = Vec::with_capacity(fields.len());
            for ((campo, ty), regras) in fields.iter().zip(&brutas) {
                let erros = crate::regras::conferir(nome, campo, ty, regras);
                if erros.is_empty() {
                    tipadas.push(regras.clone());
                } else {
                    for (loc, msg) in erros {
                        self.error(loc, msg);
                    }
                    tipadas.push(Vec::new());
                }
            }
            self.regras.insert(nome.clone(), tipadas);
        }

        // Validável: ponto fixo sobre "tem regra própria ou alcança um
        // record validável".
        loop {
            let mut mudou = false;
            for nome in &nomes {
                if self.validaveis.contains(nome) {
                    continue;
                }
                let Some(Type::Record { fields, .. }) = self.records.get(nome) else {
                    continue;
                };
                let propria = self
                    .regras
                    .get(nome)
                    .is_some_and(|rs| rs.iter().any(|r| crate::regras::valida_algo(r)));
                let mut alcancados = Vec::new();
                for (_, ty) in fields {
                    crate::regras::records_alcancados(ty, &mut alcancados);
                }
                let aninhada = alcancados.iter().any(|r| {
                    self.validaveis.contains(r)
                        || (!self.records.contains_key(r)
                            && self
                                .exports
                                .values()
                                .any(|m| m.metodos.get(r).is_some_and(|ms| ms.contains_key("validar"))))
                });
                if propria || aninhada {
                    self.validaveis.insert(nome.clone());
                    mudou = true;
                }
            }
            if !mudou {
                break;
            }
        }

        let erros_ty = Type::Map {
            keys: Box::new(Type::String),
            values: Box::new(Type::String),
        };
        for nome in nomes.iter().filter(|n| self.validaveis.contains(*n)) {
            let def_loc = self
                .record_def_locs
                .get(nome)
                .copied()
                .unwrap_or(Loc { line: 1, col: 1 });
            self.metodos.entry(nome.clone()).or_default().insert(
                "validar".to_string(),
                Metodo {
                    params: Vec::new(),
                    rettypes: vec![erros_ty.clone()],
                    estatico: false,
                    def_loc,
                    efeitos: Efeitos::NENHUM,
                },
            );
        }
    }

    /// As regras (já conferidas) de um record deste módulo ou de um
    /// importado (T118), na ordem dos campos.
    fn regras_do_record(&self, name: &str) -> Option<Vec<Vec<ast::Regra>>> {
        self.regras
            .get(name)
            .cloned()
            .or_else(|| self.exports.values().find_map(|m| m.regras.get(name).cloned()))
    }

    /// Registra o nome de cada `enum` e os campos **brutos** de suas
    /// variantes (T76) — o análogo de [`Checker::collect_record_names`],
    /// com três recusas próprias do tipo soma.
    ///
    /// Deixa em `self.enums` um placeholder de variantes vazias por enum
    /// aceito: é ele que faz `resolve_type` reconhecer `x: Exp` enquanto os
    /// campos das variantes ainda não foram resolvidos — e é o que permite
    /// a **recursão** (`ExpBinop(string, Exp, Exp)`), o motivo de ser da
    /// fase (decisão técnica 6 do PRD.md). Nenhuma detecção de ciclo roda
    /// sobre enums: o `Box` da emissão (T77) é quem quebra o ciclo, ao
    /// contrário do record, que o `checker.rs` rejeita.
    fn collect_enum_names(&mut self, program: &Program) -> Vec<(String, Vec<ast::Variant>)> {
        let mut raw: Vec<(String, Vec<ast::Variant>)> = Vec::new();
        for node in program {
            let TopLevel::TopLevelEnum {
                loc,
                name,
                variants,
            } = node
            else {
                continue;
            };
            // Um `enum` disputa o mesmo espaço de nomes que um record: os
            // dois viram um tipo nomeado e uma declaração de item no Rust
            // gerado.
            if self.enums.contains_key(name) || self.records.contains_key(name) {
                self.error(*loc, format!("'{name}' já foi declarado antes."));
                continue;
            }
            if Self::RESERVED_RUST_NAMES.contains(&name.as_str()) {
                self.error(
                    *loc,
                    format!("'{name}' é um nome reservado do Rust; escolha outro nome de enum."),
                );
                continue;
            }
            if TIPOS_DA_LINGUAGEM.contains(&name.as_str()) {
                self.error(*loc, nome_de_tipo_da_linguagem(name, "enum"));
                continue;
            }
            let mut ok = true;
            let mut seen = HashSet::new();
            for variant in variants {
                if !seen.insert(variant.name.clone()) {
                    self.error(
                        variant.loc,
                        format!("variante '{}' duplicada no enum '{name}'.", variant.name),
                    );
                    ok = false;
                    continue;
                }
                // Construção de variante se escreve `ExpInteger(42)`, sem
                // dizer de que enum ela vem (T75) — então o nome tem de ser
                // único no programa inteiro, ou `check_call` não teria como
                // escolher. Pela mesma razão, uma variante não pode se
                // chamar como uma função já declarada.
                if let Some(dono) = self.variant_owner.get(&variant.name) {
                    self.error(
                        variant.loc,
                        format!(
                            "a variante '{}' já existe no enum '{dono}': \
                             nomes de variante são únicos no programa, porque \
                             a construção '{}(...)' não diz de que enum ela vem.",
                            variant.name, variant.name
                        ),
                    );
                    ok = false;
                    continue;
                }
                self.variant_owner
                    .insert(variant.name.clone(), name.clone());
            }
            if ok {
                self.enum_def_locs.insert(name.clone(), *loc);
                self.enums.insert(
                    name.clone(),
                    Type::Sum {
                        name: name.clone(),
                        variants: Vec::new(),
                    },
                );
                raw.push((name.clone(), variants.clone()));
            } else {
                // Enum recusado: as variantes que já entraram em
                // `variant_owner` sairiam roubando o nome de uma construção
                // que nunca vai existir.
                for variant in variants {
                    if self.variant_owner.get(&variant.name) == Some(name) {
                        self.variant_owner.remove(&variant.name);
                    }
                }
            }
        }
        raw
    }

    /// Segunda etapa da coleta de enums (T76): resolve o tipo de cada campo
    /// de cada variante, trocando os placeholders de
    /// [`Checker::collect_enum_names`] pelo [`Type::Sum`] definitivo.
    ///
    /// Roda **depois** dos records, e só então, porque uma variante pode
    /// carregar um record (`No(Ponto)`) — e um record pode carregar um enum,
    /// que os placeholders já cobriram.
    ///
    /// Os tipos definitivos só entram em `self.enums` no fim: dentro de uma
    /// variante, um enum é sempre o placeholder, com o nome e sem as
    /// variantes (quem precisa delas as busca pelo nome, em
    /// [`Checker::enum_declarado`]). Publicar cada um assim que resolvido
    /// embutia nele a expansão dos anteriores, que por sua vez embutia a
    /// dos anteriores a eles: com uma dúzia de enums que se citam, como os
    /// da AST do selfhost, o tipo tinha milhões de nós, copiados a cada uso.
    fn resolve_enum_fields(&mut self, raw: Vec<(String, Vec<ast::Variant>)>) {
        let mut resolvidos = Vec::with_capacity(raw.len());
        for (name, variants) in raw {
            let mut typed_variants = Vec::with_capacity(variants.len());
            let mut ok = true;
            for variant in &variants {
                let mut fields = Vec::with_capacity(variant.fields.len());
                for field in &variant.fields {
                    match self.resolve_type(field) {
                        Some(ty) => fields.push(ty),
                        None => ok = false,
                    }
                }
                typed_variants.push((variant.name.clone(), fields));
            }
            if ok {
                let enum_ty = Type::Sum {
                    name: name.clone(),
                    variants: typed_variants,
                };
                // Hover sobre o próprio nome do enum na declaração (T49),
                // como o record já fazia.
                if let Some(&def_loc) = self.enum_def_locs.get(&name) {
                    self.record_use(def_loc, def_loc, &name, &enum_ty);
                }
                resolvidos.push((name, enum_ty));
            } else {
                // Mesma disciplina do record: nada de tipo fantasma de
                // variantes vazias sobrando para o resto do checker.
                self.enums.remove(&name);
                for variant in &variants {
                    self.variant_owner.remove(&variant.name);
                }
            }
        }
        self.enums.extend(resolvidos);
    }

    /// Ordem pós-ordem de uma DFS sobre o grafo de dependência de records —
    /// garante que um record só é resolvido depois de todo record que ele
    /// referencia por `TypeName` (só é chamada quando já não há ciclo).
    fn topological_order(raw: &HashMap<String, Vec<ast::Decl>>) -> Vec<String> {
        fn visit(name: &str, raw: &HashMap<String, Vec<ast::Decl>>, visited: &mut HashSet<String>, order: &mut Vec<String>) {
            if !visited.insert(name.to_string()) {
                return;
            }
            if let Some(fields) = raw.get(name) {
                for field in fields {
                    let mut deps = Vec::new();
                    if let Some(ty) = &field.r#type {
                        nomes_no_tipo(ty, &mut deps);
                    }
                    for dep in deps {
                        if raw.contains_key(&dep) {
                            visit(&dep, raw, visited, order);
                        }
                    }
                }
            }
            order.push(name.to_string());
        }

        // Os nomes que um tipo anotado alcança — também **dentro** de
        // composto (`{Item}`, `{string: Item}`, `Item?`). Até a T117 só o
        // campo `Item` direto contava, e `itens: {Item}` podia ser resolvido
        // antes de `Item`, ficando com o placeholder sem campos — conforme a
        // ordem de um `HashMap`.
        fn nomes_no_tipo(ty: &ast::Type, out: &mut Vec<String>) {
            match ty {
                ast::Type::TypeName { name, .. } => out.push(name.clone()),
                ast::Type::TypeArray { subtype, .. } => nomes_no_tipo(subtype, out),
                ast::Type::TypeOption { basetype, .. } => nomes_no_tipo(basetype, out),
                ast::Type::TypeMap {
                    keystype,
                    valuestype,
                    ..
                } => {
                    nomes_no_tipo(keystype, out);
                    nomes_no_tipo(valuestype, out);
                }
                _ => {}
            }
        }

        let mut visited = HashSet::new();
        let mut order = Vec::with_capacity(raw.len());
        // Ordem determinística: a de um `HashMap` mudaria a cada execução.
        let mut nomes: Vec<&String> = raw.keys().collect();
        nomes.sort();
        for name in nomes {
            visit(name, raw, &mut visited, &mut order);
        }
        order
    }

    fn collect_signature(&mut self, node: &TopLevel) {
        match node {
            TopLevel::TopLevelFunc {
                loc,
                name,
                params,
                rettypes,
                ..
            } => {
                if self.st.find_symbol(name).is_some() {
                    self.error(*loc, format!("'{name}' já foi declarado antes."));
                    return;
                }
                // Uma função com nome de variante tornaria `Nome(...)`
                // ambíguo em `check_call`, que decide pelo nome (T76).
                if let Some(dono) = self.variant_owner.get(name) {
                    self.error(
                        *loc,
                        format!(
                            "'{name}' é uma variante do enum '{dono}': \
                             uma função não pode ter o mesmo nome, porque \
                             '{name}(...)' ficaria ambíguo."
                        ),
                    );
                    return;
                }
                let param_types = match self.resolve_param_types(params) {
                    Some(types) => types,
                    None => return,
                };
                let ret_types = match self.resolve_types(rettypes) {
                    Some(types) => types,
                    None => return,
                };
                let fn_ty = Type::Function {
                    params: param_types,
                    rettypes: ret_types,
                };
                self.st
                    .add_symbol(name, fn_ty.clone(), SymbolKind::Global, *loc);
                // A própria declaração conta como "uso" de si mesma (T49):
                // hover sobre o nome no `function nome(...)` também funciona,
                // não só sobre as chamadas.
                self.record_use(*loc, *loc, name, &fn_ty);
            }
            // Coletada à parte, por `collect_module_var`, depois de todas
            // as assinaturas (T126).
            TopLevel::TopLevelVar { .. } => {}
            // `rotas` (T128) não declara nome: é checada depois das
            // assinaturas, quando os controladores já são conhecidos (T129).
            TopLevel::TopLevelRotas(_)
            | TopLevel::TopLevelTarefas(_)
            | TopLevel::TopLevelComponente(_)
            | TopLevel::TopLevelModelo(_) => {}
            // Já processado por `collect_records`, que roda antes (T29 —
            // duas sub-passadas: records primeiro, funções depois).
            TopLevel::TopLevelRecord { .. } => {}
            // Já processado por `collect_enum_names`/`resolve_enum_fields`
            // (T76), que rodam dentro de `collect_records` — antes de
            // qualquer função, porque uma assinatura pode citar um `enum`
            // declarado adiante no arquivo.
            TopLevel::TopLevelEnum { .. } => {}
            // `import data` e `import data as d` (T72), `import lexer`
            // (T81). O nome que colide, que vira símbolo e que chaveia
            // `self.modules` é sempre o **local** (`localname`); `modname`
            // só serve para achar o módulo. Sem alias os dois são iguais, e
            // o comportamento da T38 fica idêntico.
            //
            // **A capability vem primeiro** e o módulo de usuário depois —
            // a mesma ordem que `grafo::dependencias_de` (T80) usa ao montar
            // as arestas, e a única que faz `import texto` querer dizer a
            // mesma coisa em todo programa. A ordem nunca decide um empate
            // de verdade: a T79 recusa no `titan.toml` todo nome de módulo
            // que colida com capability, então não existe manifesto em que
            // as duas fontes respondam ao mesmo nome. Ela é aqui a garantia
            // de que, se um dia essa recusa falhar, o programa segue vendo a
            // capability — e não um módulo que a sombreou em silêncio.
            TopLevel::TopLevelImport {
                loc,
                localname,
                modname,
            } => {
                if self.st.find_symbol(localname).is_some()
                    || self.modules.contains_key(localname)
                {
                    self.error(*loc, format!("'{localname}' já foi declarado antes."));
                    return;
                }
                if modname == crate::capabilities::TESTE && !self.de_teste {
                    self.error(
                        *loc,
                        "a capability 'teste' é dos testes: só um módulo da pasta testes/ a importa, e \
                         `titan testar` o roda."
                            .to_string(),
                    );
                    return;
                }
                let referencia = match crate::capabilities::lookup_module(modname) {
                    Some(capability) => Some(ModuleRef::Capability(capability)),
                    None if self.exports.contains_key(modname) => {
                        Some(ModuleRef::Usuario(modname.clone()))
                    }
                    None => None,
                };
                match referencia {
                    Some(referencia) => {
                        self.modules.insert(localname.clone(), referencia);
                        self.st.add_symbol(
                            localname,
                            Type::Invalid,
                            SymbolKind::Module {
                                name: modname.clone(),
                            },
                            SEM_DEFINICAO,
                        );
                    }
                    None => self.error(*loc, self.erro_de_import_desconhecido(modname)),
                }
            }
            // `foreign function abs(n: integer): integer` (T73). A
            // assinatura é resolvida como a de qualquer função top-level —
            // a diferença toda está na **fronteira**: só escalares e
            // `string` atravessam (ADR 0025), e cada violação sai com erro
            // em português aqui, antes de o rustc ver o `extern "C"`.
            TopLevel::TopLevelForeignFunc {
                loc,
                name,
                params,
                rettypes,
            } => {
                if self.st.find_symbol(name).is_some() {
                    self.error(*loc, format!("'{name}' já foi declarado antes."));
                    return;
                }
                let param_types = match self.resolve_param_types(params) {
                    Some(types) => types,
                    None => return,
                };
                let ret_types = match self.resolve_types(rettypes) {
                    Some(types) => types,
                    None => return,
                };

                // Erros de fronteira são acumulados, não abortam no
                // primeiro: uma assinatura com dois tipos inválidos deve
                // apontar os dois, como o resto do checker faz.
                let mut ok = true;
                for (param, ty) in params.iter().zip(param_types.iter()) {
                    if !self.check_foreign_boundary_type(
                        param.loc,
                        ty,
                        &format!("o parâmetro '{}' de `foreign function {name}`", param.name),
                    ) {
                        ok = false;
                    }
                }
                // Retorno `nil` é a função externa sem valor de retorno
                // (`void` em C) — vale, e só nessa posição.
                if ret_types.len() > 1 {
                    self.error(
                        *loc,
                        format!(
                            "`foreign function {name}` não pode ter mais de um retorno: \
                             a fronteira C devolve um valor só."
                        ),
                    );
                    ok = false;
                } else if let Some(ret) = ret_types.first()
                    && *ret != Type::Nil
                    && !self.check_foreign_boundary_type(
                        *loc,
                        ret,
                        &format!("o retorno de `foreign function {name}`"),
                    )
                {
                    ok = false;
                }
                if !ok {
                    return;
                }

                let fn_ty = Type::Function {
                    params: param_types,
                    rettypes: ret_types,
                };
                self.st
                    .add_symbol(name, fn_ty.clone(), SymbolKind::Global, *loc);
                self.foreigns.insert(name.clone());
                self.record_use(*loc, *loc, name, &fn_ty);
            }
            TopLevel::TopLevelMethod {
                loc,
                class,
                name,
                params,
                rettypes,
                ..
            } => self.collect_metodo(*loc, class, name, params, rettypes, false),
            TopLevel::TopLevelStatic {
                loc,
                class,
                name,
                params,
                rettypes,
                ..
            } => self.collect_metodo(*loc, class, name, params, rettypes, true),
        }
    }

    /// Passada 1 de um método ou função associada de record (T115).
    ///
    /// O record tem de ser **deste** módulo: espalhar os métodos de um tipo
    /// por vários módulos faria a lista do que `Produto` sabe fazer depender
    /// de quais módulos alguém importou. Pela mesma razão não há método em
    /// `enum` nem em tipo opaco de capability — o opaco já tem os dele, na
    /// tabela da capability.
    fn collect_metodo(
        &mut self,
        loc: Loc,
        class: &str,
        name: &str,
        params: &[ast::Decl],
        rettypes: &[ast::Type],
        estatico: bool,
    ) {
        let forma = if estatico { "." } else { ":" };
        let Some(Type::Record { fields, .. }) = self.records.get(class).cloned() else {
            let mensagem = if self.enums.contains_key(class) {
                format!(
                    "'{class}' é um enum: só record tem métodos nesta fase \
                     ('function {class}{forma}{name}')."
                )
            } else if self.exports.values().any(|m| m.records.contains_key(class)) {
                format!(
                    "o record '{class}' é de outro módulo: declare \
                     'function {class}{forma}{name}' no módulo que declara '{class}'."
                )
            } else {
                format!("record '{class}' não foi declarado neste módulo.")
            };
            self.error(loc, mensagem);
            return;
        };
        if fields.iter().any(|(campo, _)| campo == name) {
            self.error(
                loc,
                format!(
                    "'{class}' já tem um campo '{name}': um método não pode ter o \
                     mesmo nome de um campo."
                ),
            );
            return;
        }
        if name == "validar" && self.validaveis.contains(class) {
            self.error(
                loc,
                format!(
                    "o record '{class}' tem regras de validação, e 'validar' é gerado pelo \
                     compilador; dê outro nome ao método."
                ),
            );
            return;
        }
        if self
            .metodos
            .get(class)
            .is_some_and(|ms| ms.contains_key(name))
        {
            self.error(
                loc,
                format!("'{class}' já tem um método '{name}' declarado antes."),
            );
            return;
        }
        if let Some(p) = params.iter().find(|p| p.name == "self") {
            self.error(
                p.loc,
                "'self' é o nome do receptor de um método e não pode ser \
                 declarado como parâmetro.",
            );
            return;
        }
        let Some(param_types) = self.resolve_param_types(params) else {
            return;
        };
        let Some(ret_types) = self.resolve_types(rettypes) else {
            return;
        };
        let fn_ty = Type::Function {
            params: param_types.clone(),
            rettypes: ret_types.clone(),
        };
        self.metodos.entry(class.to_string()).or_default().insert(
            name.to_string(),
            Metodo {
                params: param_types,
                rettypes: ret_types,
                estatico,
                def_loc: loc,
                efeitos: Efeitos::NENHUM,
            },
        );
        self.record_use(loc, loc, name, &fn_ty);
    }

    /// O método `name` do record `record`, deste módulo ou de um importado
    /// (T115). Records são nominais pelo nome nu (limite já registrado em
    /// [`ModuloExportado`]), então a busca nos importados também é pelo nome.
    fn metodo_de(&self, record: &str, name: &str) -> Option<Metodo> {
        if let Some(m) = self.metodos.get(record).and_then(|ms| ms.get(name)) {
            return Some(m.clone());
        }
        self.exports
            .values()
            .find_map(|exp| exp.metodos.get(record).and_then(|ms| ms.get(name)))
            .cloned()
    }

    /// Se `exp` designa um **record** em posição de base de chamada —
    /// `Produto` em `Produto.novo(...)`, ou `modelos.Produto` em
    /// `modelos.Produto.novo(...)` —, devolve o nome do record (T115).
    ///
    /// Um nome em escopo vence: com `local Produto = ...` (um valor), o
    /// `Produto.x(...)` que se segue é chamada de método sobre o valor, como
    /// sempre foi, e não sobre o tipo.
    fn base_de_record(&self, exp: &Exp) -> Option<String> {
        let Exp::ExpVar { var, .. } = exp else {
            return None;
        };
        match var.as_ref() {
            Var::VarName { name, .. } => {
                if self.st.find_symbol(name).is_some() {
                    return None;
                }
                self.records.contains_key(name).then(|| name.clone())
            }
            Var::VarDot { exp: base, name, .. } => {
                let modulo = self.dot_base_module(base)?;
                let ModuleRef::Usuario(real) = self.modules.get(&modulo)? else {
                    return None;
                };
                self.exports
                    .get(real)?
                    .records
                    .contains_key(name)
                    .then(|| name.clone())
            }
            Var::VarBracket { .. } => None,
        }
    }

    /// Tipos que atravessam a fronteira de FFI (T73, ADR 0025): escalares
    /// (`integer`, `float`, `boolean`) e `string`. Devolve `true` quando o
    /// tipo passa; senão registra o erro e devolve `false`.
    ///
    /// A lista é curta de propósito. `{T}`, `{K:V}` e `record` têm layout
    /// escolhido pelo Rust (`Vec`, `HashMap`, `struct` sem `#[repr(C)]`),
    /// que nenhuma função C sabe ler; `value` é um enum boxado do runtime;
    /// `T?` é `Option<T>`, cujo layout só é garantido em casos que não vale
    /// a pena enumerar aqui; `nil` só faz sentido como "sem retorno". Passar
    /// qualquer um deles compilaria e leria memória errada — por isso a
    /// recusa é do checker, com mensagem em português, e não do rustc.
    fn check_foreign_boundary_type(&mut self, loc: Loc, ty: &Type, onde: &str) -> bool {
        if matches!(
            ty,
            Type::Integer | Type::Float | Type::Boolean | Type::String
        ) {
            return true;
        }
        self.error(
            loc,
            format!(
                "{onde} é {}, que não atravessa a fronteira de FFI; \
                 só integer, float, boolean e string atravessam.",
                type_name(ty)
            ),
        );
        false
    }

    fn resolve_param_types(&mut self, params: &[ast::Decl]) -> Option<Vec<Type>> {
        let mut result = Vec::with_capacity(params.len());
        for param in params {
            let Some(annotated) = &param.r#type else {
                self.error(
                    param.loc,
                    format!("parâmetro '{}' precisa de um tipo explícito.", param.name),
                );
                return None;
            };
            result.push(self.resolve_type(annotated)?);
        }
        Some(result)
    }

    fn resolve_types(&mut self, types: &[ast::Type]) -> Option<Vec<Type>> {
        let mut result = Vec::with_capacity(types.len());
        for t in types {
            result.push(self.resolve_type(t)?);
        }
        Some(result)
    }

    /// Converte uma anotação de tipo escrita no código-fonte (`ast::Type`) no
    /// tipo semântico correspondente (`types::Type`).
    fn resolve_type(&mut self, t: &ast::Type) -> Option<Type> {
        match t {
            ast::Type::TypeNil { .. } => Some(Type::Nil),
            ast::Type::TypeBoolean { .. } => Some(Type::Boolean),
            ast::Type::TypeInteger { .. } => Some(Type::Integer),
            ast::Type::TypeFloat { .. } => Some(Type::Float),
            ast::Type::TypeString { .. } => Some(Type::String),
            // `value`, o topo do gradual typing (T70). A T25 o rejeitava
            // aqui porque o codegen não sabia emiti-lo; desde a T70 ele tem
            // representação de verdade (`titan_runtime::Value`, um enum
            // boxado), então `rust_type_name` o emite como qualquer outro
            // tipo e a rejeição deixa de existir.
            ast::Type::TypeValue { .. } => Some(Type::Value),
            ast::Type::TypeArray { subtype, .. } => {
                let elem = self.resolve_type(subtype)?;
                Some(Type::Array {
                    elem: Box::new(elem),
                })
            }
            ast::Type::TypeMap {
                loc,
                keystype,
                valuestype,
            } => {
                let keys = self.resolve_type(keystype)?;
                if !matches!(keys, Type::Integer | Type::String | Type::Boolean) {
                    // O `HashMap` do Rust exige `Eq + Hash`, que `f64` não
                    // tem e que `Vec`/struct não derivam nesta fase (T29).
                    self.error(
                        *loc,
                        format!(
                            "chave de `map` precisa ser integer, string ou boolean, encontrado {}.",
                            type_name(&keys)
                        ),
                    );
                    return None;
                }
                let values = self.resolve_type(valuestype)?;
                Some(Type::Map {
                    keys: Box::new(keys),
                    values: Box::new(values),
                })
            }
            ast::Type::TypeFunction { loc, .. } => {
                self.error(
                    *loc,
                    "tipo de função como anotação não é suportado nesta fase.",
                );
                None
            }
            // Só a expansão do `modelo` (T148) escreve este tipo.
            ast::Type::TypeRelacao { basetype, .. } => Some(Type::Relacao {
                base: Box::new(self.resolve_type(basetype)?),
            }),
            // `T?` (T68) — o tipo que o ADR 0008 adiou desde a Fase 2.
            //
            // Duas bases não fazem sentido e saem aqui, cada uma com sua
            // mensagem: `nil?` (o "ausente" já é o próprio `nil`) e `value?`
            // (`value` do gradual typing já aceita `nil`, então o `?` não
            // acrescentaria estado nenhum). `T??` nem chega — o parser
            // recusa o segundo `?`.
            ast::Type::TypeOption { loc, basetype } => {
                let base = self.resolve_type(basetype)?;
                match base {
                    Type::Nil => {
                        self.error(
                            *loc,
                            "`nil?` não faz sentido: `nil` já é a ausência de valor.",
                        );
                        None
                    }
                    Type::Value => {
                        self.error(
                            *loc,
                            "`value?` não faz sentido: `value` já aceita `nil`.",
                        );
                        None
                    }
                    base => Some(Type::Option {
                        base: Box::new(base),
                    }),
                }
            }
            // Um `TypeName` é um record ou um `enum` (T76) — os dois
            // ocupam o mesmo espaço de nomes, e `collect_enum_names`/
            // `collect_record_names` já recusaram qualquer colisão, então a
            // ordem da consulta não decide nada.
            ast::Type::TypeName { loc, name } => {
                if let Some(ty) = self.records.get(name).cloned() {
                    // Go-to-definition (T49): anotação `x: Nome` salta para
                    // o `record Nome ... end`.
                    if let Some(&def_loc) = self.record_def_locs.get(name) {
                        self.record_use(*loc, def_loc, name, &ty);
                    }
                    return Some(ty);
                }
                if let Some(ty) = self.enums.get(name).cloned() {
                    // Idem para o `enum Nome ... end`.
                    if let Some(&def_loc) = self.enum_def_locs.get(name) {
                        self.record_use(*loc, def_loc, name, &ty);
                    }
                    return Some(ty);
                }
                // Os tipos da linguagem que não são palavra reservada
                // (T146): um nome de tipo comum, que nenhum record ou enum
                // pode tomar (`TIPOS_DA_LINGUAGEM`).
                match name.as_str() {
                    "decimal" => return Some(Type::Decimal),
                    "data" => return Some(Type::Data),
                    "data_hora" => return Some(Type::DataHora),
                    _ => {}
                }
                self.error(*loc, format!("tipo '{name}' desconhecido."));
                None
            }
            // `module` aqui é o nome **local** escrito no programa (`d` em
            // `import data as d`, T72); `Type::Opaque::module` guarda o nome
            // real do módulo, que é o que o codegen resolve contra
            // `capabilities::lookup_module`.
            ast::Type::TypeQualName { loc, module, name } => {
                self.usa_modulo(*loc, module);
                let Some(referencia) = self.modules.get(module).cloned() else {
                    self.error(*loc, format!("módulo '{module}' não foi importado."));
                    return None;
                };
                match referencia {
                    ModuleRef::Capability(capability) => match (
                        capability.find_opaque(name),
                        capability.records().find(|r| r.titan_name == name),
                    ) {
                        (Some(opaque), _) => Some(Type::Opaque {
                            module: capability.titan_name.to_string(),
                            name: name.clone(),
                            rust_path: opaque.rust_path.to_string(),
                        }),
                        // T177: `m: email.Mensagem`.
                        (None, Some(record)) => Some(record.tipo()),
                        (None, None) => {
                            self.error(
                                *loc,
                                format!("o módulo '{module}' não tem o tipo '{name}'."),
                            );
                            None
                        }
                    },
                    // `x: lexer.Token` (T81). O `Type::Record`/`Type::Sum`
                    // atravessa a fronteira **como é**, sem virar opaco: um
                    // record de outro módulo é o mesmo record, com os mesmos
                    // campos acessíveis, e transformá-lo aqui criaria um
                    // segundo tipo para a mesma declaração.
                    ModuleRef::Usuario(nome_do_modulo) => {
                        let exportado = self
                            .exports
                            .get(&nome_do_modulo)
                            .expect("ModuleRef::Usuario só nasce de um módulo exportado");
                        match exportado.tipo(name).cloned() {
                            Some(ty) => {
                                self.usa_de_fora(depois_do_ponto(*loc, module), &nome_do_modulo, name, &ty);
                                Some(ty)
                            }
                            None => {
                                let mensagem = erro_de_membro(exportado, module, name);
                                self.error(*loc, mensagem);
                                None
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- Validação de `main` -------------------------------------------

    /// Só o módulo **principal** precisa de uma `main` (T81): um módulo
    /// importado não é ponto de entrada, e exigir dele uma função que nunca
    /// seria chamada tornaria impossível escrever `lexer.titan`.
    ///
    /// Um módulo importado **pode** ter uma função chamada `main` — ela é
    /// uma função comum, sem nada de especial, e o shim de entrada (T82)
    /// chama a do principal. Recusá-la seria reservar um nome que o Titan
    /// não reserva.
    /// `local nome: T = exp` no topo do arquivo (T126). O valor inicial é
    /// tipado como o de uma declaração de local (com a mesma inferência e
    /// as mesmas mensagens), e o nome entra como variável de módulo.
    fn collect_module_var(&mut self, node: &TopLevel) {
        let TopLevel::TopLevelVar {
            loc, decl, value, ..
        } = node
        else {
            return;
        };
        if self.st.find_symbol(&decl.name).is_some() {
            self.error(decl.loc, format!("'{}' já foi declarado antes.", decl.name));
            return;
        }
        let stat = Stat::StatDecl {
            loc: *loc,
            decls: vec![decl.clone()],
            exps: vec![value.clone()],
        };
        self.em_inicializador = true;
        let typed = self.check_stat(&stat, &[]);
        self.em_inicializador = false;
        let Some(TypedStat::Decl {
            name, ty, value, ..
        }) = typed
        else {
            // Valor inicial com erro: o nome ainda entra, com o tipo escrito,
            // para que os usos não repitam o erro como "não foi declarado".
            // O tipo já foi resolvido (e o erro dele, se havia, já saiu).
            let ja_relatados = self.errors.len();
            let ty = decl.r#type.as_ref().and_then(|t| self.resolve_type(t));
            self.errors.truncate(ja_relatados);
            if let Some(ty) = ty {
                self.st.add_symbol(&decl.name, ty, SymbolKind::ModVar, decl.loc);
            }
            return;
        };
        // `check_stat` registrou o nome como local do bloco global.
        if let Some(simbolo) = self
            .st
            .by_name
            .get_mut(&name)
            .and_then(|pilha| pilha.last_mut())
        {
            simbolo.kind = SymbolKind::ModVar;
        }
        if let Some(motivo) = fora_do_estado(&ty) {
            self.error(
                decl.loc,
                format!("a variável de módulo '{name}' não pode guardar {motivo}."),
            );
            return;
        }
        self.vars_modulo.push(TypedTopLevel::Var {
            loc: *loc,
            name,
            ty,
            value,
        });
    }

    fn check_has_main(&mut self, program: &Program) {
        if !self.principal {
            return;
        }
        // Um programa com `rotas` (T129) é um servidor: o ponto de entrada é
        // gerado, e uma `main` escrita à mão nunca rodaria.
        if rotas::tem_rotas(program) {
            for node in program {
                if let TopLevel::TopLevelFunc { name, loc, .. } = node
                    && name == "main"
                {
                    self.error(
                        *loc,
                        "um programa com 'rotas' não declara 'main': o servidor gerado é o \
                         ponto de entrada.",
                    );
                }
            }
            return;
        }
        let has_valid_main = program.iter().any(|node| match node {
            TopLevel::TopLevelFunc {
                name,
                params,
                rettypes,
                ..
            } if name == "main" => {
                params.len() == 1
                    && matches!(&params[0].r#type, Some(ast::Type::TypeArray { subtype, .. })
                        if matches!(**subtype, ast::Type::TypeString { .. }))
                    && rettypes.len() == 1
                    && matches!(rettypes[0], ast::Type::TypeInteger { .. })
            }
            _ => false,
        });

        if !has_valid_main {
            let loc = program
                .iter()
                .find_map(|node| match node {
                    TopLevel::TopLevelFunc { name, loc, .. } if name == "main" => Some(*loc),
                    _ => None,
                })
                .unwrap_or(Loc { line: 1, col: 1 });
            self.error(
                loc,
                "função 'main' precisa ter a assinatura main(args: {string}): integer.",
            );
        }
    }

    // ---- Passada 2: corpos ----------------------------------------------

    fn check_toplevel(&mut self, node: &TopLevel) -> Option<TypedTopLevel> {
        match node {
            TopLevel::TopLevelFunc {
                loc,
                islocal,
                name,
                params,
                block,
                ..
            } => {
                let Some(Symbol {
                    ty:
                        Type::Function {
                            params: param_types,
                            rettypes: ret_types,
                        },
                    ..
                }) = self.st.find_symbol(name).cloned()
                else {
                    // Assinatura já rejeitada na passada 1.
                    return None;
                };

                self.st.open_block();
                for (param, ty) in params.iter().zip(param_types.iter()) {
                    if self.reject_variant_name(param.loc, &param.name) {
                        continue;
                    }
                    self.st.add_symbol(
                        &param.name,
                        ty.clone(),
                        SymbolKind::Param,
                        param.loc,
                    );
                    // Hover sobre o próprio parâmetro na assinatura (T49).
                    self.record_use(param.loc, param.loc, &param.name, ty);
                }

                let body = self.check_stat(block, &ret_types);

                self.close_scope(*loc);

                let mut body = body?;
                // Fix-up de mutabilidade (decisão 6): agora que todas as
                // atribuições do corpo foram vistas, marca as declarações
                // reatribuídas.
                fixup_mutability(&mut body, &self.assigned);
                let named_params = params
                    .iter()
                    .zip(param_types)
                    .map(|(p, t)| (p.name.clone(), t))
                    .collect();

                Some(TypedTopLevel::Func {
                    loc: *loc,
                    islocal: *islocal,
                    name: name.clone(),
                    params: named_params,
                    rettypes: ret_types,
                    body: Box::new(body),
                    // Preenchido por `efeitos::inferir`, no fim de `run`.
                    inferido: Inferido::default(),
                })
            }
            TopLevel::TopLevelRecord { loc, name, .. } => {
                // A resolução de verdade já aconteceu em `collect_records`
                // (passada 1); aqui só reaproveitamos o resultado — se o
                // record não está em `self.records`, ele já foi rejeitado
                // com erro claro lá (nome duplicado, campo inválido, ciclo).
                let Some(Type::Record { fields, .. }) = self.records.get(name).cloned() else {
                    return None;
                };
                let regras = self
                    .regras
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| vec![Vec::new(); fields.len()]);
                Some(TypedTopLevel::Record {
                    loc: *loc,
                    name: name.clone(),
                    fields,
                    regras,
                    validavel: self.validaveis.contains(name),
                })
            }
            // `enum` (T76): mesma estrutura do braço de `TopLevelRecord`
            // acima — a resolução aconteceu na passada 1, e um enum ausente
            // de `self.enums` já saiu de lá com erro claro.
            TopLevel::TopLevelEnum { loc, name, .. } => {
                let Some(Type::Sum { variants, .. }) = self.enums.get(name).cloned() else {
                    return None;
                };
                Some(TypedTopLevel::Enum {
                    loc: *loc,
                    name: name.clone(),
                    variants,
                })
            }
            // `foreign function` (T73): a passada 1 já resolveu e validou
            // a assinatura inteira (inclusive a fronteira de FFI). Não há
            // corpo para checar, então aqui só reaproveitamos o símbolo —
            // se ele não está em `self.foreigns`, já foi rejeitado lá.
            TopLevel::TopLevelForeignFunc {
                loc, name, params, ..
            } => {
                if !self.foreigns.contains(name) {
                    return None;
                }
                let Some(Symbol {
                    ty:
                        Type::Function {
                            params: param_types,
                            rettypes: ret_types,
                        },
                    ..
                }) = self.st.find_symbol(name).cloned()
                else {
                    return None;
                };
                let named_params = params
                    .iter()
                    .zip(param_types)
                    .map(|(p, t)| (p.name.clone(), t))
                    .collect();
                Some(TypedTopLevel::ForeignFunc {
                    loc: *loc,
                    name: name.clone(),
                    params: named_params,
                    rettypes: ret_types,
                })
            }
            TopLevel::TopLevelMethod {
                loc,
                class,
                name,
                params,
                block,
                ..
            } => self.check_metodo(*loc, class, name, params, block, false),
            TopLevel::TopLevelStatic {
                loc,
                class,
                name,
                params,
                block,
                ..
            } => self.check_metodo(*loc, class, name, params, block, true),
            TopLevel::TopLevelVar { decl, .. } => self
                .vars_modulo
                .iter()
                .find(|v| matches!(v, TypedTopLevel::Var { name, .. } if *name == decl.name))
                .cloned(),
            // T148: os metadados já saíram de `conferir_modelos`; o modelo
            // que não está lá teve erro.
            TopLevel::TopLevelModelo(m) => self.modelos.get(&m.nome).map(|meta| TypedTopLevel::Modelo {
                loc: m.loc,
                meta: meta.clone(),
            }),
            // Já reportado como erro na passada 1.
            _ => None,
        }
    }

    /// Passada 2 de um método ou função associada (T115): o corpo, com
    /// `self` em escopo quando há receptor.
    ///
    /// `self` entra como [`SymbolKind::Param`] do tipo do record: atribuir a
    /// ele inteiro é recusado e escrever num campo (`self.x = 1`) é aceito —
    /// exatamente a regra de todo parâmetro composto (ADR 0007), que é o que
    /// faz a mutação aparecer para quem chamou.
    fn check_metodo(
        &mut self,
        loc: Loc,
        class: &str,
        name: &str,
        params: &[ast::Decl],
        block: &Stat,
        estatico: bool,
    ) -> Option<TypedTopLevel> {
        // Ausente da tabela = recusado na passada 1, com erro claro lá. Uma
        // entrada de **outra** declaração (a primeira de um nome repetido)
        // também não é desta: o erro de duplicata já saiu, e checar este
        // corpo contra a assinatura da outra só somaria ruído.
        let metodo = self.metodos.get(class).and_then(|ms| ms.get(name)).cloned()?;
        if metodo.def_loc != loc || metodo.estatico != estatico {
            return None;
        }
        let record_ty = self.records.get(class).cloned()?;

        self.st.open_block();
        if !estatico {
            self.st
                .add_symbol("self", record_ty.clone(), SymbolKind::Param, loc);
        }
        for (param, ty) in params.iter().zip(metodo.params.iter()) {
            if self.reject_variant_name(param.loc, &param.name) {
                continue;
            }
            self.st
                .add_symbol(&param.name, ty.clone(), SymbolKind::Param, param.loc);
            self.record_use(param.loc, param.loc, &param.name, ty);
        }

        let body = self.check_stat(block, &metodo.rettypes);
        self.close_scope(loc);

        let mut body = body?;
        fixup_mutability(&mut body, &self.assigned);
        let named_params = params
            .iter()
            .zip(metodo.params)
            .map(|(p, t)| (p.name.clone(), t))
            .collect();
        Some(TypedTopLevel::Method {
            loc,
            record: class.to_string(),
            name: name.to_string(),
            estatico,
            params: named_params,
            rettypes: metodo.rettypes,
            body: Box::new(body),
            inferido: Inferido::default(),
        })
    }

    fn check_stat(&mut self, stat: &Stat, rettypes: &[Type]) -> Option<TypedStat> {
        self.touch_loc(stat_loc(stat));
        match stat {
            Stat::StatBlock { loc, stats } => {
                self.st.open_block();
                let mut typed_stats = Vec::with_capacity(stats.len());
                let mut ok = true;
                for s in stats {
                    match self.check_stat(s, rettypes) {
                        Some(typed) => typed_stats.push(typed),
                        None => ok = false,
                    }
                }
                self.close_scope(*loc);
                if ok {
                    Some(TypedStat::Block {
                        loc: *loc,
                        stats: typed_stats,
                    })
                } else {
                    None
                }
            }
            Stat::StatDecl { loc, decls, exps } => {
                // `local a, b = ...` (T67) tem caminho próprio: a aridade
                // entre alvos e valores é sua, e a declaração simples —
                // o caso comum de todo programa — segue exatamente como era.
                if decls.len() != 1 || exps.len() != 1 {
                    return self.check_decl_multi(*loc, decls, exps);
                }
                let decl = &decls[0];
                // Resolvido antes de tipar o valor (T29): `{...}` precisa do
                // tipo anotado como contexto para se desambiguar.
                let declared = match &decl.r#type {
                    Some(annotated) => Some(self.resolve_type(annotated)?),
                    None => None,
                };
                let value = self.check_exp(&exps[0], declared.as_ref())?;

                let (ty, value) = match declared {
                    Some(declared) => {
                        // `T → T?` e `nil → T?` (T68) antes da conferência:
                        // é a única injeção que `compatible` não faz, e
                        // fazê-la aqui é o que permite
                        // `local x: integer? = 10` e `... = nil`.
                        let value = Self::widen_to_option(&declared, value);
                        if !declared.compatible(&value.ty) {
                            // `T?` num destino `T` (T68): a mensagem que
                            // ensina o teste, não a genérica de tipos.
                            if self.reject_option_where_base_expected(&declared, &value) {
                                return None;
                            }
                            self.error(
                                decl.loc,
                                format!(
                                    "tipos incompatíveis na declaração de '{}': esperado {}, encontrado {}.",
                                    decl.name,
                                    type_name(&declared),
                                    type_name(&value.ty)
                                ),
                            );
                            return None;
                        }
                        (declared, value)
                    }
                    // `local x? = exp` (T68, `Decl.option`): o tipo é o do
                    // valor **envolvido** no opcional, e não o do valor —
                    // é a forma de declarar `T?` sem repetir o `T`. Um
                    // `local x? = nil` não tem base para inferir: erro
                    // claro, com a saída escrita (anotar o tipo).
                    None if decl.option => {
                        if matches!(value.ty, Type::Nil) {
                            self.error(
                                decl.loc,
                                format!(
                                    "não dá para inferir o tipo de '{}?' a partir de `nil`: escreva o tipo (`local {}: T? = nil`).",
                                    decl.name, decl.name
                                ),
                            );
                            return None;
                        }
                        // Um valor que já é `T?` (`local h? = req.cabecalho(...)`,
                        // como a mensagem do `local h = ...` sugere) dá `T?`, e
                        // não `T??` — que nenhum `~= nil` estreitaria a `T`.
                        let optional = match &value.ty {
                            Type::Option { .. } => value.ty.clone(),
                            outro => Type::Option {
                                base: Box::new(outro.clone()),
                            },
                        };
                        let value = Self::widen_to_option(&optional, value);
                        (optional, value)
                    }
                    // Sem anotação e sem `?`: o tipo é o do valor, e um
                    // valor opcional **não** é inferido como opcional por
                    // acidente — `local y = x` com `x: integer?` seria
                    // propagar a ausência sem o usuário ter pedido. O
                    // original faz o mesmo, forçando o valor
                    // (`tryforce`/"never infer option type",
                    // `checker.lua:322`); aqui, sem cast implícito, a
                    // forma honesta é recusar e apontar as duas saídas.
                    None => {
                        if matches!(value.ty, Type::Option { .. }) {
                            self.error(
                                decl.loc,
                                format!(
                                    "tipo opcional não é inferido: escreva `local {}? = ...` para declarar {} ou teste com `if ... ~= nil then` antes.",
                                    decl.name,
                                    type_name(&value.ty)
                                ),
                            );
                            return None;
                        }
                        (value.ty.clone(), value)
                    }
                };

                if self.reject_variant_name(decl.loc, &decl.name) {
                    return None;
                }
                let decl_id = self.next_decl_id;
                self.next_decl_id += 1;
                self.st.add_symbol(
                    &decl.name,
                    ty.clone(),
                    SymbolKind::Local { decl_id },
                    decl.loc,
                );
                // Hover sobre o próprio `local nome: tipo = ...` (T49).
                self.record_use(decl.loc, decl.loc, &decl.name, &ty);

                Some(TypedStat::Decl {
                    loc: *loc,
                    name: decl.name.clone(),
                    ty,
                    value,
                    decl_id,
                    mutable: false,
                })
            }
            Stat::StatCall { loc, callexp } => {
                // Chamada como statement descarta todos os retornos — não
                // passa por `adjust_to_one` (T65), que é para posição de
                // expressão.
                let call = match callexp {
                    Exp::ExpCall { loc, exp, args } => self.check_call(loc, exp, args, None)?.0,
                    other => self.check_exp(other, None)?,
                };
                Some(TypedStat::Call { loc: *loc, call })
            }
            Stat::StatReturn { loc, exps } => {
                let mut typed_exps = Vec::with_capacity(exps.len());
                let mut ok = true;
                for (i, e) in exps.iter().enumerate() {
                    match self.check_exp(e, rettypes.get(i)) {
                        Some(typed) => typed_exps.push(typed),
                        None => ok = false,
                    }
                }
                if !ok {
                    return None;
                }

                if typed_exps.len() != rettypes.len() {
                    self.error(
                        *loc,
                        format!(
                            "retornou {} valor(es), mas a função espera {}.",
                            typed_exps.len(),
                            rettypes.len()
                        ),
                    );
                    return None;
                }

                // `return nil` / `return 10` numa função `: integer?`
                // (T68) — mesma injeção, com o destino escrito na
                // assinatura.
                let typed_exps: Vec<TypedExp> = typed_exps
                    .into_iter()
                    .zip(rettypes)
                    .map(|(exp, expected)| Self::widen_to_option(expected, exp))
                    .collect();

                for (found, expected) in typed_exps.iter().zip(rettypes) {
                    if !expected.compatible(&found.ty) {
                        if self.reject_option_where_base_expected(expected, found) {
                            return None;
                        }
                        self.error(
                            found.loc,
                            format!(
                                "retorno incompatível: esperado {}, encontrado {}.",
                                type_name(expected),
                                type_name(&found.ty)
                            ),
                        );
                        return None;
                    }
                }

                Some(TypedStat::Return {
                    loc: *loc,
                    exps: typed_exps,
                })
            }
            Stat::StatIf {
                loc,
                thens,
                elsestat,
            } => {
                // Defensivo: o parser (T11) sempre produz ao menos um ramo.
                if thens.is_empty() {
                    self.error(*loc, "um `if` precisa de ao menos uma condição.");
                    return None;
                }
                let mut typed_thens = Vec::with_capacity(thens.len());
                let mut ok = true;
                for then in thens {
                    // Estreitamento de fluxo (T68): a condição pode tornar
                    // um `T?` um `T` **dentro** do seu ramo. O bloco aberto
                    // aqui é o que hospeda os símbolos estreitados, e é
                    // fechá-lo logo depois do corpo que garante que o
                    // estreitamento não vaza — nem para o `elseif`/`else`
                    // seguintes, nem para depois do `if`.
                    self.st.open_block();
                    let (condition, narrowed) = self.check_if_condition(&then.condition);
                    let block = self.check_stat(&then.block, rettypes);
                    self.st.close_block();
                    match (condition, block) {
                        (Some(condition), Some(block)) => typed_thens.push(TypedThen {
                            loc: then.loc,
                            condition,
                            block,
                            narrowed,
                        }),
                        _ => ok = false,
                    }
                }
                let typed_else = match elsestat {
                    Some(stat) => match self.check_stat(stat, rettypes) {
                        Some(typed) => Some(Box::new(typed)),
                        None => {
                            ok = false;
                            None
                        }
                    },
                    None => None,
                };
                if !ok {
                    return None;
                }
                Some(TypedStat::If {
                    loc: *loc,
                    thens: typed_thens,
                    elsestat: typed_else,
                })
            }
            Stat::StatWhile {
                loc,
                condition,
                block,
            } => {
                let condition = self.check_condition(condition, "while");
                self.loop_depth += 1;
                let block = self.check_stat(block, rettypes);
                self.loop_depth -= 1;
                Some(TypedStat::While {
                    loc: *loc,
                    condition: condition?,
                    block: Box::new(block?),
                })
            }
            Stat::StatRepeat {
                loc,
                block,
                condition,
            } => self.check_repeat(*loc, block, condition, rettypes),
            Stat::StatFor {
                loc,
                decl,
                start,
                finish,
                inc,
                block,
            } => self.check_for(*loc, decl, start, finish, inc.as_deref(), block, rettypes),
            Stat::StatForIn {
                loc,
                decls,
                exp,
                block,
            } => self.check_for_in(*loc, decls, exp, block, rettypes),
            Stat::StatAssign { loc, vars, exps } => {
                // `a, b = ...` (T67), pelo mesmo motivo de `StatDecl`.
                if vars.len() != 1 || exps.len() != 1 {
                    return self.check_assign_multi(*loc, vars, exps);
                }
                self.check_assign(*loc, &vars[0], &exps[0])
            }
            Stat::StatBreak { loc } => {
                if self.loop_depth == 0 {
                    self.error(*loc, "`break` fora de um laço (`while`/`for`).");
                    return None;
                }
                Some(TypedStat::Break { loc: *loc })
            }
            // `continue` (T63): a **mesma** checagem de `break`, palavra por
            // palavra — `loop_depth` já é incrementado por `while` e por
            // `check_for`, então não há nada a acrescentar ao rastreamento.
            Stat::StatContinue { loc } => {
                if self.loop_depth == 0 {
                    self.error(*loc, "`continue` fora de um laço (`while`/`for`).");
                    return None;
                }
                Some(TypedStat::Continue { loc: *loc })
            }
            // `match` como comando (T76).
            Stat::StatMatch { loc, exp, arms } => {
                let scrutinee = self.check_match_scrutinee(exp)?;
                let Type::Sum {
                    name: enum_name, ..
                } = scrutinee.ty.clone()
                else {
                    unreachable!("`check_match_scrutinee` só devolve `Type::Sum`")
                };
                let mut typed_arms = Vec::with_capacity(arms.len());
                let mut ok = true;
                for arm in arms {
                    // Cada braço abre bloco próprio: os campos ligados pelo
                    // padrão só existem dentro dele, e fechar aqui é o que
                    // impede que vazem para o braço seguinte.
                    let Some((pattern, bindings)) = self.resolve_pattern(&enum_name, &arm.pattern)
                    else {
                        ok = false;
                        continue;
                    };
                    self.st.open_block();
                    for (name, ty, loc) in &bindings {
                        self.st
                            .add_symbol(name, ty.clone(), SymbolKind::Param, *loc);
                        self.record_use(*loc, *loc, name, ty);
                    }
                    let body = self.check_stat(&arm.body, rettypes);
                    self.close_scope(arm.loc);
                    match body {
                        Some(body) => typed_arms.push(TypedMatchArm {
                            loc: arm.loc,
                            pattern,
                            body,
                        }),
                        None => ok = false,
                    }
                }
                // A exaustividade é conferida mesmo quando algum braço não
                // tipou: são erros independentes, e reportar os dois de uma
                // vez poupa uma rodada de compilação ao usuário.
                if !self.check_exhaustiveness(*loc, &enum_name, arms) {
                    ok = false;
                }
                if !ok {
                    return None;
                }
                Some(TypedStat::Match {
                    loc: *loc,
                    exp: scrutinee,
                    arms: typed_arms,
                })
            }
        }
    }

    /// Condição de `if`/`elseif`/`while`: precisa ser `Boolean` (ou `Value`,
    /// via `compatible` — gradual typing), como o `checkexp(cond, ...,
    /// types.Boolean())` do original.
    fn check_condition(&mut self, exp: &Exp, contexto: &str) -> Option<TypedExp> {
        let typed = self.check_exp(exp, Some(&Type::Boolean))?;
        // `if x then` com `x: boolean?` (T68): Titan não tem truthy/falsy
        // (decisão 7 da Fase 1), então a condição precisa do valor presente
        // — e a mensagem que ensina o teste vale mais que "precisa ser
        // boolean, encontrado boolean?".
        if self.reject_option(&typed) {
            return None;
        }
        if !Type::Boolean.compatible(&typed.ty) {
            self.error(
                typed.loc,
                format!(
                    "a condição do `{contexto}` precisa ser boolean, encontrado {}.",
                    type_name(&typed.ty)
                ),
            );
            return None;
        }
        Some(typed)
    }

    /// A condição de um ramo `if`/`elseif`, com o estreitamento de fluxo da
    /// T68 aplicado à medida que ela é lida.
    ///
    /// Só uma forma estreita, e é a que o Titan precisa ter: `x ~= nil`
    /// (nas duas ordens), com `x` sendo um nome de tipo `T?`. O símbolo
    /// estreitado é acrescentado ao bloco que o chamador **já abriu**, o
    /// que faz o estreitamento valer do ponto da condição em diante e
    /// morrer quando esse bloco fecha.
    ///
    /// Ler a condição em ordem importa por causa do `and`: em
    /// `x ~= nil and x > 0`, o lado direito precisa enxergar o `x` já
    /// estreitado, senão o próprio idioma canônico do teste não tiparia.
    /// Por isso este método desce pelo `and` em vez de tipar a condição
    /// inteira de uma vez — e desce **só** pelo `and`: num `or`, nenhum dos
    /// lados sabe o que o outro testou, e num `not` o estreitamento se
    /// inverteria.
    ///
    /// Divergência deliberada do Titan original, que não estreita nada: lá
    /// (`checker.lua:183`, `tryforce`) um `T?` usado como `T` ganha um cast
    /// implícito, sem que o fluxo tenha provado coisa alguma. Um cast que o
    /// usuário não escreveu e que pode falhar é exatamente o que a
    /// convenção deste projeto — erro claro em português, nunca panic —
    /// existe para evitar.
    ///
    /// `while`/`repeat` ficam de fora de propósito, e não por falta de
    /// oportunidade: o corpo do laço pode atribuir `nil` ao nome e a volta
    /// seguinte entraria com ele ausente. Provar que não atribui é análise
    /// de fluxo de verdade, que este checker não faz — e um estreitamento
    /// que às vezes mente é pior que nenhum. No `if` a pergunta não se
    /// coloca: o ramo executa uma vez, e uma atribuição lá dentro tipa
    /// contra o tipo **base** (o que, de quebra, recusa `x = nil` dentro do
    /// ramo que acabou de provar que `x` não é nil).
    ///
    /// Devolve a condição tipada (`None` quando ela não tipa) e os nomes
    /// estreitados, que o `TypedThen` carrega para o codegen (T69).
    fn check_if_condition(&mut self, exp: &Exp) -> (Option<TypedExp>, Vec<String>) {
        if let Exp::ExpBinop { loc, lhs, op, rhs } = exp
            && op == "and"
        {
            let (typed_lhs, mut narrowed) = self.check_if_condition(lhs);
            let (typed_rhs, narrowed_rhs) = self.check_if_condition(rhs);
            narrowed.extend(narrowed_rhs);
            let (Some(typed_lhs), Some(typed_rhs)) = (typed_lhs, typed_rhs) else {
                return (None, narrowed);
            };
            // Os dois lados de um `and` são boolean estrito (decisão 7 da
            // Fase 1) — a mesma exigência que `check_binop` faz, repetida
            // aqui porque a condição não passa mais por ele.
            let mut ok = true;
            for side in [&typed_lhs, &typed_rhs] {
                if !side.ty.equals(&Type::Boolean) {
                    self.error(
                        side.loc,
                        format!(
                            "operando de `and` precisa ser boolean, encontrado {}.",
                            type_name(&side.ty)
                        ),
                    );
                    ok = false;
                }
            }
            if !ok {
                return (None, narrowed);
            }
            return (
                Some(TypedExp {
                    loc: *loc,
                    ty: Type::Boolean,
                    kind: TypedExpKind::Binop {
                        op: BinOp::And,
                        lhs: Box::new(typed_lhs),
                        rhs: Box::new(typed_rhs),
                    },
                }),
                narrowed,
            );
        }

        let nome_testado = presence_test_name(exp);
        let condition = self.check_condition(exp, "if");
        let mut narrowed = Vec::new();
        if condition.is_some()
            && let Some(nome) = nome_testado
            && let Some(symbol) = self.st.find_symbol(&nome).cloned()
            && let Type::Option { base } = &symbol.ty
            // Variável de módulo não estreita (T126): uma chamada no meio do
            // ramo pode trocá-la por `nil`. A mensagem de `reject_option`
            // pede para guardá-la numa local antes do teste.
            && symbol.kind != SymbolKind::ModVar
        {
            // O símbolo estreitado guarda o **mesmo** `kind` e `def_loc` do
            // original: atribuir ao nome dentro do ramo continua alcançando
            // a mesma declaração (e o mesmo `let mut` no fix-up), e
            // go-to-definition continua saltando para onde ele foi
            // declarado. Só o tipo muda.
            self.st.add_symbol(
                &nome,
                base.as_ref().clone(),
                symbol.kind.clone(),
                symbol.def_loc,
            );
            narrowed.push(nome);
        }
        (condition, narrowed)
    }

    /// `repeat block until cond` (T64).
    ///
    /// A armadilha da tarefa é de **escopo**, não de tipos: em Lua a
    /// condição do `until` enxerga os `local` declarados no corpo
    /// (`repeat local x = f() until x > 10` é válido), o que inverte a ordem
    /// natural de abrir/fechar bloco. Por isso este método **não** delega o
    /// corpo a `check_stat` — que abriria e fecharia o escopo antes de a
    /// condição ser vista — e sim repete aqui o que o braço `StatBlock` faz,
    /// intercalando a condição entre o último statement e o `close_scope`.
    ///
    /// Fora isso é um laço como os outros: `loop_depth` sobe pelo corpo, e
    /// `break`/`continue` (T63) entram sem caso especial (ADR 0023).
    fn check_repeat(
        &mut self,
        loc: Loc,
        block: &Stat,
        condition: &Exp,
        rettypes: &[Type],
    ) -> Option<TypedStat> {
        let Stat::StatBlock {
            loc: block_loc,
            stats,
        } = block
        else {
            // Defensivo: `parse_stat_repeat` só produz `StatBlock` como corpo.
            self.error(loc, "corpo de `repeat` precisa ser um bloco.");
            return None;
        };

        self.touch_loc(*block_loc);
        self.st.open_block();
        let mut typed_stats = Vec::with_capacity(stats.len());
        let mut ok = true;
        self.loop_depth += 1;
        for stat in stats {
            match self.check_stat(stat, rettypes) {
                Some(typed) => typed_stats.push(typed),
                None => ok = false,
            }
        }
        self.loop_depth -= 1;
        // Aqui está o ponto da tarefa: a condição é tipada com o escopo do
        // corpo ainda aberto.
        let typed_condition = self.check_condition(condition, "until");
        self.close_scope(*block_loc);

        if !ok {
            return None;
        }
        Some(TypedStat::Repeat {
            loc,
            block: Box::new(TypedStat::Block {
                loc: *block_loc,
                stats: typed_stats,
            }),
            condition: typed_condition?,
        })
    }

    /// `for` numérico, espelhando `checkfor` (`checker.lua:239-288`):
    /// expressões verificadas **antes** de declarar a variável (elas não
    /// podem referenciá-la), tipo da variável vindo da anotação ou inferido
    /// de `start`, e — decisão 5 da Fase 1 — `start`/`finish`/`inc` com tipo
    /// **idêntico** ao da variável (sem coerção int→float).
    #[allow(clippy::too_many_arguments)]
    fn check_for(
        &mut self,
        loc: Loc,
        decl: &ast::Decl,
        start: &Exp,
        finish: &Exp,
        inc: Option<&Exp>,
        block: &Stat,
        rettypes: &[Type],
    ) -> Option<TypedStat> {
        let typed_start = self.check_exp(start, None)?;
        let typed_finish = self.check_exp(finish, None)?;
        let typed_inc = match inc {
            Some(exp) => Some(self.check_exp(exp, None)?),
            None => None,
        };

        // `for i? = 1, 10` (T68): a variável de controle recebe um valor a
        // cada volta, nunca a ausência de um — o `?` do lado do nome, que o
        // `local` usa para inferir `T?`, não tem leitura aqui.
        if decl.option {
            self.error(
                decl.loc,
                "a variável de controle do `for` não pode ser opcional (`?`).",
            );
            return None;
        }

        let var_ty = match &decl.r#type {
            Some(annotated) => self.resolve_type(annotated)?,
            None => typed_start.ty.clone(),
        };

        if !matches!(var_ty, Type::Integer | Type::Float) {
            self.error(
                decl.loc,
                format!(
                    "a variável de controle do `for` precisa ser integer ou float, encontrado {}.",
                    type_name(&var_ty)
                ),
            );
            return None;
        }

        let mut ok = true;
        for (typed, papel) in [(&typed_start, "valor inicial"), (&typed_finish, "limite")]
            .into_iter()
            .chain(typed_inc.iter().map(|t| (t, "passo")))
        {
            if !typed.ty.equals(&var_ty) {
                self.error(
                    typed.loc,
                    format!(
                        "o {papel} do `for` precisa ter o mesmo tipo da variável de controle ({}), encontrado {}.",
                        type_name(&var_ty),
                        type_name(&typed.ty)
                    ),
                );
                ok = false;
            }
        }
        if !ok {
            return None;
        }

        // `inc` omitido vira `1`/`1.0` conforme o tipo, com o `loc` do
        // limite (como `ast.ExpInteger(node.finish.loc, 1)` no original).
        let typed_inc = typed_inc.unwrap_or_else(|| TypedExp {
            loc: typed_finish.loc,
            ty: var_ty.clone(),
            kind: match var_ty {
                Type::Integer => TypedExpKind::Integer(1),
                _ => TypedExpKind::Float(1.0),
            },
        });

        if self.reject_variant_name(decl.loc, &decl.name) {
            return None;
        }

        // A variável de controle vive num bloco próprio que não vaza para
        // fora do laço (o corpo `StatBlock` abre o seu por cima).
        self.st.open_block();
        self.st.add_symbol(
            &decl.name,
            var_ty.clone(),
            SymbolKind::ForVar,
            decl.loc,
        );
        // Hover sobre a própria variável de controle no `for nome: tipo =
        // ...` (T49).
        self.record_use(decl.loc, decl.loc, &decl.name, &var_ty);
        self.loop_depth += 1;
        let typed_block = self.check_stat(block, rettypes);
        self.loop_depth -= 1;
        self.close_scope(decl.loc);

        Some(TypedStat::For {
            loc,
            name: decl.name.clone(),
            ty: var_ty,
            start: typed_start,
            finish: typed_finish,
            inc: Box::new(typed_inc),
            block: Box::new(typed_block?),
        })
    }

    /// `for`-in (T71) sobre `{T}` e `{K: V}`.
    ///
    /// A ordem aqui importa: o container é tipado **antes** de qualquer nome
    /// entrar em escopo, porque `for v in v do` deve ver o `v` de fora, não a
    /// variável que o próprio laço está declarando.
    ///
    /// Três coisas são decididas neste ponto e em nenhum outro:
    ///
    /// 1. **Qual forma é** — `{T}` liga um nome, `{K: V}` liga dois. Um
    ///    número errado de nomes é erro aqui e não no parser, que não conhece
    ///    o tipo (ver [`Parser::parse_stat_for_in`]).
    /// 2. **Que tipos as variáveis têm** — inferidos do container, ou
    ///    conferidos contra a anotação quando o programa escreveu uma.
    /// 3. **Que o corpo não muta o container** — a checagem que o PRD pede em
    ///    português e que, de quebra, é o que torna seguro o `for` nativo do
    ///    Rust sobre `.iter()` que o codegen emite. Sem ela o `rustc`
    ///    recusaria o programa em inglês, quebrando a convenção do projeto.
    fn check_for_in(
        &mut self,
        loc: Loc,
        decls: &[ast::Decl],
        exp: &Exp,
        block: &Stat,
        rettypes: &[Type],
    ) -> Option<TypedStat> {
        let container = self.check_exp(exp, None)?;

        // `{T}?` / `{K: V}?` (T68): iterar exige o container presente, e a
        // mensagem que ensina o teste vale mais que "esperava array ou map".
        if self.reject_option(&container) {
            return None;
        }

        // Cada `Decl` do `for`-in é ligada a um valor por volta, nunca à
        // ausência de um — mesmo motivo do `for` numérico.
        for decl in decls {
            if decl.option {
                self.error(
                    decl.loc,
                    "a variável do `for`-in não pode ser opcional (`?`).",
                );
                return None;
            }
        }

        // `for k, k in m do`: as duas variáveis são ligadas pelo **mesmo**
        // padrão do `for` do Rust, e repetir um nome ali é
        // `identifier bound more than once` — erro do `rustc`, em inglês.
        // Recusado aqui, e não só porque o Rust recusaria: sombrear a chave
        // com o valor na mesma linha não tem leitura útil nenhuma.
        if let [primeira, segunda] = decls
            && primeira.name == segunda.name
        {
            self.error(
                segunda.loc,
                format!(
                    "'{}' aparece duas vezes nas variáveis do `for`-in; chave e \
valor precisam de nomes diferentes.",
                    segunda.name
                ),
            );
            return None;
        }

        let kind = match &container.ty {
            Type::Array { elem } => {
                if decls.len() != 1 {
                    self.error(
                        loc,
                        format!(
                            "iterar sobre {} liga um nome (o elemento); \
                             encontrei {}. Escreva `for x in ... do`.",
                            type_name(&container.ty),
                            decls.len()
                        ),
                    );
                    return None;
                }
                let elem_ty = (**elem).clone();
                let ty = self.for_in_var_type(&decls[0], &elem_ty, "o elemento")?;
                TypedForInKind::Array {
                    name: decls[0].name.clone(),
                    elem_ty: ty,
                }
            }
            Type::Map { keys, values } => {
                if decls.len() != 2 {
                    self.error(
                        loc,
                        format!(
                            "iterar sobre {} liga dois nomes (chave e valor); \
                             encontrei {}. Escreva `for k, v in ... do`.",
                            type_name(&container.ty),
                            decls.len()
                        ),
                    );
                    return None;
                }
                // Num template (T138), a página tem de sair igual no
                // servidor e no navegador, e a ordem de um map não sai: o
                // `HashMap` do Rust não tem ordem, o `Map` do JS segue a da
                // inserção.
                if crate::visao::posicao_no_template(loc).is_some() {
                    self.error(
                        loc,
                        "`{#para k, v em ...}` percorre um map, e a ordem de um map não é a \
                         mesma no servidor e no navegador: a página mudaria ao ser montada. \
                         Percorra uma lista (`{T}`), na ordem em que a página deve mostrar."
                            .to_string(),
                    );
                    return None;
                }
                let key_ty_esperado = (**keys).clone();
                let value_ty_esperado = (**values).clone();
                let key_ty = self.for_in_var_type(&decls[0], &key_ty_esperado, "a chave")?;
                let value_ty = self.for_in_var_type(&decls[1], &value_ty_esperado, "o valor")?;
                TypedForInKind::Map {
                    key_name: decls[0].name.clone(),
                    key_ty,
                    value_name: decls[1].name.clone(),
                    value_ty,
                }
            }
            outro => {
                self.error(
                    container.loc,
                    format!(
                        "o `for`-in itera sobre array (`{{T}}`) ou map (`{{K: V}}`), \
                         encontrado {}.",
                        type_name(outro)
                    ),
                );
                return None;
            }
        };

        // Mutar o container durante a iteração: erro claro do checker, em
        // português, e não `cannot borrow as mutable` do `rustc` (PRD T71).
        // Só é detectável quando o container é uma variável — `for x in f()
        // do` itera um temporário que o corpo não tem como alcançar.
        if let Some(nome) = root_exp_var_name(exp) {
            self.reject_mutacao_durante_iteracao(block, &nome);
        }

        for decl in decls {
            if self.reject_variant_name(decl.loc, &decl.name) {
                return None;
            }
        }

        // As variáveis do laço vivem num bloco próprio que não vaza para fora
        // (o corpo `StatBlock` abre o seu por cima), como no `for` numérico.
        self.st.open_block();
        match &kind {
            TypedForInKind::Array { name, elem_ty } => {
                self.st
                    .add_symbol(name, elem_ty.clone(), SymbolKind::ForVar, decls[0].loc);
                self.record_use(decls[0].loc, decls[0].loc, name, elem_ty);
            }
            TypedForInKind::Map {
                key_name,
                key_ty,
                value_name,
                value_ty,
            } => {
                self.st
                    .add_symbol(key_name, key_ty.clone(), SymbolKind::ForVar, decls[0].loc);
                self.record_use(decls[0].loc, decls[0].loc, key_name, key_ty);
                self.st.add_symbol(
                    value_name,
                    value_ty.clone(),
                    SymbolKind::ForVar,
                    decls[1].loc,
                );
                self.record_use(decls[1].loc, decls[1].loc, value_name, value_ty);
            }
        }
        self.loop_depth += 1;
        let typed_block = self.check_stat(block, rettypes);
        self.loop_depth -= 1;
        self.close_scope(loc);

        Some(TypedStat::ForIn {
            loc,
            kind,
            container,
            block: Box::new(typed_block?),
        })
    }

    /// Tipo de uma variável de `for`-in: o que o container oferece, ou a
    /// anotação do programa **se** ela disser a mesma coisa.
    ///
    /// Não há coerção aqui — nem a de `integer`→`float` que a atribuição
    /// permite. `for x: float in {1, 2} do` é um engano sobre o que o array
    /// contém, e dizer isso é mais útil que converter em silêncio.
    fn for_in_var_type(&mut self, decl: &ast::Decl, oferecido: &Type, papel: &str) -> Option<Type> {
        let Some(anotado) = &decl.r#type else {
            return Some(oferecido.clone());
        };
        let anotado = self.resolve_type(anotado)?;
        if !anotado.equals(oferecido) {
            self.error(
                decl.loc,
                format!(
                    "{papel} iterado tem tipo {}, mas '{}' foi declarado como {}.",
                    type_name(oferecido),
                    decl.name,
                    type_name(&anotado)
                ),
            );
            return None;
        }
        Some(anotado)
    }

    /// Recusa mutação do container **durante** a iteração (PRD T71).
    ///
    /// Duas formas contam como mutação, e são exatamente as duas que o ADR
    /// 0007 já identifica como uso mutável de um composto:
    ///
    /// - escrever no container ou dentro dele — `v = ...`, `v[i] = ...`,
    ///   `v.campo = ...`, inclusive como um dos alvos de uma atribuição
    ///   múltipla (T67);
    /// - passá-lo como argumento de função, porque o codegen emite `&mut`
    ///   no call site independentemente do corpo do callee.
    ///
    /// A varredura é sintática e roda sobre a AST **antes** de o corpo ser
    /// tipado, de propósito: o nome do container ainda designa, em todo o
    /// corpo, o mesmo símbolo de fora do laço — as variáveis do laço só
    /// entram em escopo depois. O preço é que a varredura não tem escopo: um
    /// `local v = ...` que **sombreie** o container é aceito (declarar não é
    /// mutar), mas escrever no `v` novo depois disso é reportado como se
    /// fosse o container. Conservador na direção segura — recusa um programa
    /// válido em vez de aceitar um que o `rustc` recusaria —, e trocar o nome
    /// resolve.
    fn reject_mutacao_durante_iteracao(&mut self, block: &Stat, container: &str) {
        let mut ofensas = Vec::new();
        coleta_mutacoes(block, container, &mut ofensas);
        for loc in ofensas {
            self.error(
                loc,
                format!(
                    "não é possível modificar '{container}' dentro do `for`-in que \
                     itera sobre ele; itere sobre uma cópia ou colete as mudanças \
                     e aplique-as depois do laço."
                ),
            );
        }
    }

    /// Atribuição single-target `nome = exp` | `v[i] = exp` | `p.campo = exp`
    /// (`checker.lua:378-410`, estendido na T29 para `Index`/`Field`).
    ///
    /// A resolução do **alvo** — quem pode receber e com que tipo — mora em
    /// [`Self::check_assign_target`] desde a T67, porque a atribuição
    /// múltipla precisa exatamente dela, alvo por alvo.
    fn check_assign(&mut self, loc: Loc, var: &Var, exp: &Exp) -> Option<TypedStat> {
        let alvo = self.check_assign_target(loc, var)?;
        let value = self.check_exp(exp, Some(&alvo.ty))?;
        let value = self.coerce_assign_value(&alvo, value)?;
        self.mark_assigned(&alvo);
        Some(TypedStat::Assign {
            loc,
            target: alvo.lvalue,
            value,
        })
    }

    /// Resolve o lado esquerdo de uma atribuição: valida que o alvo pode
    /// receber (função/módulo/parâmetro são rejeitados, cada um com sua
    /// mensagem), devolve o `TypedLValue`, o tipo esperado do valor e o
    /// `DeclId` da local a marcar como mutável.
    fn check_assign_target(&mut self, loc: Loc, var: &Var) -> Option<AssignTarget> {
        match var {
            Var::VarName {
                loc: var_loc, name, ..
            } => {
                let Some(symbol) = self.st.find_symbol(name).cloned() else {
                    self.error(*var_loc, format!("'{name}' não foi declarado."));
                    return None;
                };

                match symbol.kind {
                    // Globais nesta fase são sempre funções (`print` e as
                    // top-level) — "trying to assign to a function"
                    // (`checker.lua:401`).
                    SymbolKind::Global => {
                        self.error(*var_loc, "não é possível atribuir a uma função.");
                        return None;
                    }
                    // Módulo (T38): `data = 1` não faz sentido — o nome
                    // designa o módulo importado, não um valor.
                    SymbolKind::Module { .. } => {
                        self.error(
                            *var_loc,
                            format!("não é possível atribuir ao módulo '{name}'."),
                        );
                        return None;
                    }
                    SymbolKind::Param if is_composite(&symbol.ty) => {
                        // T29: parâmetro composto aceita `xs[i] = v` (via o
                        // braço `VarBracket`/`VarDot` abaixo — `check_assign`
                        // só é chamado com o `Var` inteiro, então esta rota
                        // (`VarName`) é sempre a atribuição ao parâmetro
                        // **inteiro**, que segue proibida mesmo composto.
                        self.error(
                            *var_loc,
                            format!(
                                "não é possível atribuir ao parâmetro composto '{name}' inteiro; modifique seus elementos/campos."
                            ),
                        );
                        return None;
                    }
                    SymbolKind::Param => {
                        self.error(
                            *var_loc,
                            format!("não é possível atribuir ao parâmetro '{name}' nesta fase."),
                        );
                        return None;
                    }
                    // `ForVar` não entra no rastreio: no `for` numérico é
                    // sempre `mut` (template do T15), e no `for`-in a
                    // ligação é emitida pelo codegen, que decide o `mut`
                    // por conta própria. `Local` é registrada mais abaixo,
                    // após a atribuição validar. Variável de módulo (T126)
                    // é sempre atribuível: vive no `Estado`.
                    SymbolKind::ForVar | SymbolKind::Local { .. } | SymbolKind::ModVar => {}
                }

                let decl_id = match symbol.kind {
                    SymbolKind::Local { decl_id } => Some(decl_id),
                    _ => None,
                };
                let lvalue = match symbol.kind {
                    SymbolKind::ModVar => TypedLValue::ModVar(name.clone()),
                    _ => TypedLValue::Name(name.clone()),
                };
                Some(AssignTarget {
                    lvalue,
                    ty: symbol.ty,
                    decl_id,
                    name: Some(name.clone()),
                })
            }
            Var::VarBracket { .. } | Var::VarDot { .. } => {
                // A variável-raiz da cadeia de índices/campos precisa ser um
                // parâmetro composto ou uma local — nunca uma função nem um
                // parâmetro escalar.
                let Some(root_name) = root_var_name(var) else {
                    // Defensivo: `VarBracket`/`VarDot` sempre têm uma
                    // `VarName` na raiz da cadeia (o parser só produz `[`/`.`
                    // como sufixo de uma expressão primária).
                    self.error(loc, "alvo de atribuição inválido.");
                    return None;
                };
                let Some(root_symbol) = self.st.find_symbol(&root_name).cloned() else {
                    self.error(loc, format!("'{root_name}' não foi declarado."));
                    return None;
                };
                match root_symbol.kind {
                    SymbolKind::Global => {
                        self.error(loc, "não é possível atribuir a uma função.");
                        return None;
                    }
                    SymbolKind::Module { .. } => {
                        self.error(
                            loc,
                            format!("não é possível atribuir ao módulo '{root_name}'."),
                        );
                        return None;
                    }
                    SymbolKind::Param if !is_composite(&root_symbol.ty) => {
                        self.error(
                            loc,
                            format!(
                                "não é possível atribuir através do parâmetro escalar '{root_name}' nesta fase."
                            ),
                        );
                        return None;
                    }
                    SymbolKind::Param
                    | SymbolKind::ForVar
                    | SymbolKind::Local { .. }
                    | SymbolKind::ModVar => {}
                }

                let target = self.check_var(&loc, var)?;
                // T148: a relação é da consulta; o programa muda a coluna.
                if let Some((modelo, campo)) = modelo::relacao_no_caminho(&target) {
                    let dica = self
                        .modelo_do_record(&modelo)
                        .and_then(|m| {
                            m.relacoes.iter().find_map(|r| match r {
                                RelacaoDeModelo::PertenceA { campo: c, coluna, .. } if *c == campo => {
                                    Some(format!(" Para trocar, atribua '{coluna}'."))
                                }
                                _ => None,
                            })
                        })
                        .unwrap_or_default();
                    self.error(
                        loc,
                        format!(
                            "não é possível atribuir através da relação '{campo}' de \
                             '{modelo}': quem a preenche é a consulta.{dica}"
                        ),
                    );
                    return None;
                }
                let target_ty = target.ty.clone();
                let lvalue = match target.kind {
                    TypedExpKind::Index { base, index } => TypedLValue::Index { base, index },
                    TypedExpKind::Field { base, name } => TypedLValue::Field { base, name },
                    // Inatingível: `check_var` só produz `Index`/`Field` para
                    // `VarBracket`/`VarDot`, os únicos braços deste `match`.
                    _ => unreachable!("check_var produziu um TypedExpKind inesperado"),
                };
                let decl_id = match root_symbol.kind {
                    SymbolKind::Local { decl_id } => Some(decl_id),
                    _ => None,
                };
                Some(AssignTarget {
                    lvalue,
                    ty: target_ty,
                    decl_id,
                    name: None,
                })
            }
        }
    }

    /// Confere a compatibilidade do valor com o alvo já resolvido. A
    /// mensagem nomeia a variável quando o alvo é um nome — as duas grafias
    /// que existiam antes da T67, preservadas palavra por palavra.
    fn coerce_assign_value(&mut self, alvo: &AssignTarget, value: TypedExp) -> Option<TypedExp> {
        // `x = 10` e `x = nil` com `x: integer?` (T68): mesma injeção da
        // declaração, no outro ponto em que o destino está escrito.
        let value = Self::widen_to_option(&alvo.ty, value);
        if alvo.ty.compatible(&value.ty) {
            return Some(value);
        }
        if self.reject_option_where_base_expected(&alvo.ty, &value) {
            return None;
        }
        let mensagem = match &alvo.name {
            Some(name) => format!(
                "atribuição incompatível para '{name}': esperado {}, encontrado {}.",
                type_name(&alvo.ty),
                type_name(&value.ty)
            ),
            None => format!(
                "atribuição incompatível: esperado {}, encontrado {}.",
                type_name(&alvo.ty),
                type_name(&value.ty)
            ),
        };
        self.error(value.loc, mensagem);
        None
    }

    // ---- `Option`/`?` (T68) ---------------------------------------------

    /// Ajusta um valor ao destino quando o destino é `T?` — a injeção
    /// `T → T?` e `nil → T?` (T68).
    ///
    /// `compatible` **não** faz esse trabalho de propósito: `Option` é
    /// invariante lá (ADR 0008), e tem de continuar sendo, senão
    /// `{integer}?` aceitaria `{value}?`. O que falta não é variância, é a
    /// **injeção** do tipo base no opcional, que só é válida num sentido e
    /// só num ponto conhecido: onde o destino está escrito. É o mesmo lugar
    /// em que o Titan original insere seu `trycoerce`
    /// (`checker.lua:926-930`), e é por isso que a marcação vira um nó
    /// (`SomeOf`) em vez de uma reescrita silenciosa de `ty`: o codegen
    /// (T69) emite o `Some(...)` exatamente aqui.
    ///
    /// Valores que já são do tipo do destino passam intactos, e isso inclui
    /// um `T?` entregue a um `T?` — a injeção não se aplica duas vezes.
    fn widen_to_option(expected: &Type, value: TypedExp) -> TypedExp {
        let Type::Option { base } = expected else {
            return value;
        };
        match &value.ty {
            // `nil` não vira `Some(nil)`: vira `None`, e o nó continua
            // sendo o literal — só o tipo passa a ser o opcional.
            Type::Nil => TypedExp {
                ty: expected.clone(),
                ..value
            },
            // `T?` já é o destino (ou é incompatível com ele, e quem chama
            // reporta): nada a injetar.
            Type::Option { .. } => value,
            found if base.compatible(found) => TypedExp {
                loc: value.loc,
                ty: expected.clone(),
                kind: TypedExpKind::SomeOf(Box::new(value)),
            },
            _ => value,
        }
    }

    /// Recusa um valor opcional usado onde o tipo base é exigido — a regra
    /// "usar um `T?` sem testar é erro claro" da T68.
    ///
    /// A mensagem nomeia a variável quando dá (o caso que importa, porque é
    /// o nome que o usuário vai escrever no teste) e sempre aponta a saída:
    /// o `if ... ~= nil`, que é o único desembrulho que a linguagem tem.
    ///
    /// Devolve `true` quando recusou, para o chamador encadear com os `ok`
    /// que já acumula.
    fn reject_option(&mut self, exp: &TypedExp) -> bool {
        let Type::Option { base } = &exp.ty else {
            return false;
        };
        let base = type_name(base);
        let mensagem = match &exp.kind {
            TypedExpKind::Var(name) => format!(
                "'{name}' é {base}? e pode ser nil: teste com `if {name} ~= nil then` antes de usar como {base}."
            ),
            _ => format!(
                "este valor é {base}? e pode ser nil: guarde-o num `local` e teste com `if nome ~= nil then` antes de usar como {base}."
            ),
        };
        self.error(exp.loc, mensagem);
        true
    }

    /// Recusa opcional em cada operando de uma vez, sem curto-circuito: os
    /// dois lados de `a + b` com ambos opcionais rendem os dois erros, como
    /// em toda checagem de operando deste arquivo.
    fn reject_option_operands(&mut self, sides: [&TypedExp; 2]) -> bool {
        // `|` e não `||`: os dois lados precisam ser avaliados.
        self.reject_option(sides[0]) | self.reject_option(sides[1])
    }

    /// O mesmo erro, mas na checagem de compatibilidade com um destino
    /// escrito (declaração, atribuição, argumento, retorno): entregar um
    /// `T?` onde se pede `T` é o caso principal de "usar sem testar", e
    /// "esperado integer, encontrado integer?" não diz o que fazer.
    ///
    /// Só fala quando o destino **não** é opcional: entre dois opcionais de
    /// bases diferentes o problema é de tipo, não de ausência, e aí a
    /// mensagem genérica do chamador é a certa.
    ///
    /// Devolve `true` quando recusou.
    fn reject_option_where_base_expected(
        &mut self,
        expected: &Type,
        found: &TypedExp,
    ) -> bool {
        if matches!(expected, Type::Option { .. } | Type::Value) {
            return false;
        }
        self.reject_option(found)
    }

    /// Registra o `DeclId` do alvo em `self.assigned` — é o que faz
    /// `fixup_mutability` emitir `let mut` na declaração correspondente.
    fn mark_assigned(&mut self, alvo: &AssignTarget) {
        if let Some(decl_id) = alvo.decl_id {
            self.assigned.insert(decl_id);
        }
    }

    /// `local a, b = ...` (T67). Duas formas, e só duas: **uma** chamada que
    /// devolve tantos valores quantos são os alvos (`local q, r =
    /// divmod(7, 2)` — a desestruturação da tupla da T66), ou **uma
    /// expressão por alvo** (`local a, b = 1, 2`). Qualquer outra combinação
    /// de aridade é erro claro — Titan não tem o preenchimento silencioso
    /// com `nil` do Lua.
    fn check_decl_multi(&mut self, loc: Loc, decls: &[Decl], exps: &[Exp]) -> Option<TypedStat> {
        // Os tipos anotados valem de contexto para os valores (mesma razão
        // da T29 na declaração simples), então são resolvidos antes.
        let mut anotados = Vec::with_capacity(decls.len());
        for decl in decls {
            let anotado = match &decl.r#type {
                Some(annotated) => Some(self.resolve_type(annotated)?),
                None => None,
            };
            anotados.push(anotado);
        }

        // `local a?, b = ...` (T68): o `?` do lado do nome infere o tipo do
        // valor, e a forma múltipla não tem como fazer isso — o tipo do
        // alvo entra em `check_multi_values` **antes** de o valor ser
        // tipado. Em vez de inferir errado, erro claro com a saída escrita.
        for decl in decls {
            if decl.option {
                self.error(
                    decl.loc,
                    format!(
                        "`{}?` não vale em declaração múltipla: escreva o tipo (`local {}: T?, ...`).",
                        decl.name, decl.name
                    ),
                );
                return None;
            }
        }

        let (values, tipos): (TypedMultiValues, Vec<Type>) =
            self.check_multi_values(loc, &anotados, exps, "declaração")?;

        // Só depois de tudo tipado os nomes entram no escopo: em Titan,
        // como em Lua, o lado direito de um `local` enxerga o escopo de
        // **fora** da declaração (`local x = x` lê o `x` externo).
        let mut targets = Vec::with_capacity(decls.len());
        for (i, decl) in decls.iter().enumerate() {
            if self.reject_variant_name(decl.loc, &decl.name) {
                return None;
            }
            let ty = tipos[i].clone();
            let decl_id = self.next_decl_id;
            self.next_decl_id += 1;
            self.st.add_symbol(
                &decl.name,
                ty.clone(),
                SymbolKind::Local { decl_id },
                decl.loc,
            );
            // Hover sobre o próprio nome declarado (T49), como na simples.
            self.record_use(decl.loc, decl.loc, &decl.name, &ty);
            targets.push(TypedDeclTarget {
                loc: decl.loc,
                name: decl.name.clone(),
                ty,
                decl_id,
                mutable: false,
            });
        }

        Some(TypedStat::DeclMulti {
            loc,
            targets,
            values,
        })
    }

    /// `a, b = ...` (T67). Mesmas duas formas de aridade da declaração
    /// múltipla; a diferença é que os alvos já existem, então cada um passa
    /// por [`Self::check_assign_target`] — o que mantém intactas as
    /// rejeições de atribuir a função, módulo ou parâmetro — e **todos**
    /// entram em `self.assigned`, para o fix-up marcar cada declaração
    /// correspondente como `mut` (exigência explícita da tarefa).
    fn check_assign_multi(&mut self, loc: Loc, vars: &[Var], exps: &[Exp]) -> Option<TypedStat> {
        let mut alvos = Vec::with_capacity(vars.len());
        let mut ok = true;
        for var in vars {
            match self.check_assign_target(loc, var) {
                Some(alvo) => alvos.push(alvo),
                None => ok = false,
            }
        }
        if !ok {
            return None;
        }

        let esperados: Vec<Option<Type>> = alvos.iter().map(|a| Some(a.ty.clone())).collect();
        let (values, _) = self.check_multi_values(loc, &esperados, exps, "atribuição")?;

        // A compatibilidade de cada valor com o seu alvo já foi conferida
        // dentro de `check_multi_values` (que recebeu os tipos esperados);
        // aqui só resta registrar a mutabilidade — de todos.
        for alvo in &alvos {
            self.mark_assigned(alvo);
        }

        Some(TypedStat::AssignMulti {
            loc,
            targets: alvos.into_iter().map(|a| a.lvalue).collect(),
            values,
        })
    }

    /// O lado direito comum a `local a, b = ...` e a `a, b = ...` (T67).
    ///
    /// `esperados` traz, por posição, o tipo que aquele alvo exige (o
    /// anotado da declaração ou o da variável já existente) ou `None`
    /// quando o tipo vem do próprio valor. Devolve os valores tipados e o
    /// tipo final de cada posição.
    ///
    /// `contexto` só nomeia a construção nas mensagens de erro
    /// ("declaração"/"atribuição").
    fn check_multi_values(
        &mut self,
        loc: Loc,
        esperados: &[Option<Type>],
        exps: &[Exp],
        contexto: &str,
    ) -> Option<(TypedMultiValues, Vec<Type>)> {
        let alvos = esperados.len();

        // Forma 1: uma chamada só, desestruturada. Reconhecida pela forma
        // do fonte (`ExpCall` sozinho), e é a aridade **declarada** da
        // função que precisa bater com a dos alvos.
        if exps.len() == 1
            && alvos > 1
            && let Exp::ExpCall {
                loc: call_loc,
                exp,
                args,
            } = &exps[0]
        {
            // Chamada crua, sem `adjust_to_one`: é a aridade completa
            // que interessa, como em `check_extra` (T65).
            let (call, rettypes) = self.check_call(call_loc, exp, args, None)?;
            if rettypes.len() != alvos {
                self.error(
                    loc,
                    format!(
                        "{contexto} múltipla com {alvos} alvo(s), mas a chamada produz {} valor(es) de retorno.",
                        rettypes.len()
                    ),
                );
                return None;
            }
            // Cada componente da tupla precisa caber no seu alvo.
            //
            // Aqui **não** cabe a injeção `T → T?` da T68: a tupla é
            // desestruturada num `let` só, e não há expressão por alvo onde
            // pendurar o `Some(...)`. Quem quiser um `T?` a partir de uma
            // função que devolve `T` declara o retorno como `T?`; o caso
            // contrário cai na mensagem de tipos incompatíveis logo abaixo,
            // que já nomeia os dois tipos.
            let mut tipos = Vec::with_capacity(alvos);
            for (i, rettype) in rettypes.iter().enumerate() {
                match &esperados[i] {
                    Some(esperado) => {
                        if !esperado.compatible(rettype) {
                            self.error(
                                loc,
                                format!(
                                    "tipos incompatíveis no {}º alvo da {contexto} múltipla: esperado {}, encontrado {}.",
                                    i + 1,
                                    type_name(esperado),
                                    type_name(rettype)
                                ),
                            );
                            return None;
                        }
                        tipos.push(esperado.clone());
                    }
                    None => tipos.push(rettype.clone()),
                }
            }
            return Some((TypedMultiValues::Call(call), tipos));
        }

        // Forma 2: uma expressão por alvo.
        if exps.len() != alvos {
            self.error(
                loc,
                format!(
                    "{contexto} múltipla com {alvos} alvo(s), mas {} valor(es) à direita.",
                    exps.len()
                ),
            );
            return None;
        }

        let mut typed = Vec::with_capacity(alvos);
        let mut tipos = Vec::with_capacity(alvos);
        for (i, exp) in exps.iter().enumerate() {
            let esperado = esperados[i].as_ref();
            let value = self.check_exp(exp, esperado)?;
            // `T → T?` / `nil → T?` (T68), igual à forma single-target.
            let value = match esperado {
                Some(esperado) => Self::widen_to_option(esperado, value),
                None => value,
            };
            match esperado {
                Some(esperado) => {
                    if !esperado.compatible(&value.ty) {
                        if self.reject_option_where_base_expected(esperado, &value) {
                            return None;
                        }
                        self.error(
                            value.loc,
                            format!(
                                "tipos incompatíveis no {}º alvo da {contexto} múltipla: esperado {}, encontrado {}.",
                                i + 1,
                                type_name(esperado),
                                type_name(&value.ty)
                            ),
                        );
                        return None;
                    }
                    tipos.push(esperado.clone());
                }
                None => tipos.push(value.ty.clone()),
            }
            typed.push(value);
        }
        Some((TypedMultiValues::List(typed), tipos))
    }

    /// Tipa uma expressão. `context`, acrescentado na T29 (PRD.md), é o tipo
    /// esperado nesta posição quando conhecido de antemão (anotação de
    /// `local`, tipo de parâmetro/retorno, elemento de array/map, campo de
    /// record) — só `ExpInitList` o consome (a desambiguação de `{...}`
    /// depende dele), mas ele precisa atravessar todo `check_exp` para
    /// chegar até um `{...}` aninhado em qualquer posição.
    fn check_exp(&mut self, exp: &Exp, context: Option<&Type>) -> Option<TypedExp> {
        self.touch_loc(exp_loc(exp));
        match exp {
            Exp::ExpNil { loc } => Some(TypedExp {
                loc: *loc,
                ty: Type::Nil,
                kind: TypedExpKind::Nil,
            }),
            Exp::ExpBool { loc, value } => Some(TypedExp {
                loc: *loc,
                ty: Type::Boolean,
                kind: TypedExpKind::Bool(*value),
            }),
            // Um literal num lugar que espera `decimal` (T146) é lido do
            // texto, sem passar pelo float: `32.90` é exatamente 32,90.
            Exp::ExpInteger { loc, value } if espera_decimal(context) => {
                self.literal_decimal(*loc, &value.to_string())
            }
            Exp::ExpFloat { loc, texto, .. } if espera_decimal(context) => {
                self.literal_decimal(*loc, texto)
            }
            Exp::ExpInteger { loc, value } => Some(TypedExp {
                loc: *loc,
                ty: Type::Integer,
                kind: TypedExpKind::Integer(*value),
            }),
            Exp::ExpFloat { loc, value, .. } => Some(TypedExp {
                loc: *loc,
                ty: Type::Float,
                kind: TypedExpKind::Float(*value),
            }),
            // Uma string num lugar que espera `data` ou `data_hora` (T147) é
            // um literal de data, conferido aqui: `"2026-12-11"`.
            Exp::ExpString { loc, value } if espera_data(context).is_some() => {
                let tipo = espera_data(context).expect("conferido no guarda");
                self.literal_data(*loc, value, tipo)
            }
            Exp::ExpString { loc, value } => Some(TypedExp {
                loc: *loc,
                ty: Type::String,
                kind: TypedExpKind::String(value.clone()),
            }),
            Exp::ExpVar { loc, var } => self.check_var(loc, var),
            Exp::ExpConcat { loc, exps } => {
                let mut typed_exps = Vec::with_capacity(exps.len());
                let mut ok = true;
                // T190: `{x}` num template aceita `T?`, e o `nil` não
                // escreve nada. O desaçúcar da `visao` escreve `x .. ""`
                // com as duas partes na mesma posição, o que nenhum fonte
                // consegue.
                let do_template = matches!(
                    exps.as_slice(),
                    [_, Exp::ExpString { loc: l, value }] if value.is_empty() && l == loc
                );
                for e in exps {
                    match self.check_exp(e, None) {
                        Some(typed) => {
                            let mostrado = match &typed.ty {
                                Type::Option { base } if do_template => base.as_ref(),
                                ty => ty,
                            };
                            // `T?` concatenado tem a mensagem da T68, não a
                            // genérica de operando de `..`.
                            if !do_template && self.reject_option(&typed) {
                                ok = false;
                                typed_exps.push(typed);
                                continue;
                            }
                            // Decisão 4 da Fase 1: `..` coage número→string
                            // (espírito do `trytostr` do original) — a
                            // conversão em si fica no codegen. `Boolean` e
                            // `Nil` seguem rejeitados.
                            if !matches!(
                                mostrado,
                                Type::String
                                    | Type::Integer
                                    | Type::Float
                                    | Type::Decimal
                                    | Type::Data
                                    | Type::DataHora
                                    | Type::Value
                            ) {
                                self.error(
                                    typed.loc,
                                    format!(
                                        "operando de `..` precisa ser string, integer, float, decimal, data ou data_hora, encontrado {}.",
                                        type_name(&typed.ty)
                                    ),
                                );
                                ok = false;
                            }
                            typed_exps.push(typed);
                        }
                        None => ok = false,
                    }
                }
                if !ok {
                    return None;
                }
                Some(TypedExp {
                    loc: *loc,
                    ty: Type::String,
                    kind: TypedExpKind::Concat(typed_exps),
                })
            }
            // Chamada em posição de expressão: com N>1 retornos, ajusta
            // para o primeiro valor (T65).
            Exp::ExpCall { loc, exp, args } => {
                let (call, rettypes) = self.check_call(loc, exp, args, context)?;
                Some(self.adjust_to_one(call, &rettypes))
            }
            Exp::ExpInitList { loc, fields } => self.check_init_list(*loc, fields, context),
            Exp::ExpUnop { loc, op, exp } => self.check_unop(*loc, op, exp, context),
            Exp::ExpBinop { loc, lhs, op, rhs } => self.check_binop(*loc, op, lhs, rhs),
            Exp::ExpCast { loc, exp, target } => self.check_cast(*loc, exp, target),
            // `ExpAdjust`/`ExpExtra` (T65): nós de ajuste de retorno
            // múltiplo. O parser não os produz a partir do fonte — quem
            // monta o `Adjust` é o próprio `check_exp` no braço de
            // `ExpCall` —, mas a AST os expõe e o checker os tipa de
            // verdade em vez de rejeitá-los.
            Exp::ExpAdjust { exp, .. } => match exp.as_ref() {
                Exp::ExpCall {
                    loc: call_loc,
                    exp,
                    args,
                } => {
                    let (call, rettypes) = self.check_call(call_loc, exp, args, context)?;
                    Some(self.adjust_to_one(call, &rettypes))
                }
                // Ajustar o que já é escalar não muda nada.
                other => self.check_exp(other, context),
            },
            Exp::ExpExtra {
                loc, exp, index, ..
            } => self.check_extra(*loc, exp, *index),
            // `match` como expressão (T76) — tudo que o comando exige,
            // mais a exigência que só faz sentido aqui: um tipo comum a
            // todos os braços, porque o `match` inteiro é um valor.
            Exp::ExpMatch { loc, exp, arms } => self.check_match_exp(*loc, exp, arms, context),
        }
    }

    /// Desambigua e tipa `{...}` (T29), espelhando `checker.lua:646-662`:
    /// contexto primeiro, senão a forma do primeiro campo decide.
    fn check_init_list(
        &mut self,
        loc: Loc,
        fields: &[ast::Field],
        context: Option<&Type>,
    ) -> Option<TypedExp> {
        // Contexto explícito manda, senão a forma do primeiro campo decide
        // (checker.lua:646-662). `{}` vazio sem contexto não tem como
        // decidir — erro claro.
        match context {
            // `local xs: {integer}? = {1, 2}` (T68): num destino opcional,
            // quem desambigua o `{...}` é o tipo **base** — o `?` diz o que
            // o destino aceita além do valor, não que forma o valor tem. A
            // injeção `T → T?` acontece depois, em `widen_to_option`, no
            // ponto onde o destino está escrito.
            Some(Type::Option { base }) => self.check_init_list(loc, fields, Some(base.as_ref())),
            Some(Type::Array { elem }) => self.check_array_lit(loc, fields, Some(elem.as_ref())),
            Some(Type::Map { keys, values }) => {
                self.check_map_lit(loc, fields, Some((keys.as_ref(), values.as_ref())))
            }
            Some(Type::Record {
                name: rname,
                fields: rfields,
            }) => {
                let rfields = self.campos_do_record(rname, rfields);
                self.check_record_lit(loc, fields, rname, &rfields)
            }
            Some(other) => {
                self.error(
                    loc,
                    format!(
                        "não é possível usar `{{...}}` onde se espera {}.",
                        type_name(other)
                    ),
                );
                None
            }
            None => match fields.first() {
                None => {
                    self.error(
                        loc,
                        "não é possível inferir o tipo de `{}` vazio; anote o tipo.",
                    );
                    None
                }
                Some(field) => match &field.name {
                    ast::FieldName::Key(_) => self.check_map_lit(loc, fields, None),
                    ast::FieldName::Name(_) => {
                        self.error(
                            loc,
                            "não é possível inferir o tipo do record; anote o tipo.",
                        );
                        None
                    }
                    ast::FieldName::None => self.check_array_lit(loc, fields, None),
                },
            },
        }
    }

    /// `{1, 2, 3}` como array (T29), espelhando `checker.lua:664-700`.
    fn check_array_lit(
        &mut self,
        loc: Loc,
        fields: &[ast::Field],
        econtext: Option<&Type>,
    ) -> Option<TypedExp> {
        let mut typed_elems = Vec::with_capacity(fields.len());
        let mut ok = true;
        for field in fields {
            if !matches!(field.name, ast::FieldName::None) {
                self.error(
                    field.loc,
                    "campo nomeado não é válido dentro de um literal de array.",
                );
                ok = false;
                continue;
            }
            match self.check_exp(&field.exp, econtext) {
                Some(typed) => typed_elems.push(typed),
                None => ok = false,
            }
        }
        if !ok {
            return None;
        }

        let elem_ty = match econtext {
            Some(ty) => ty.clone(),
            None => match typed_elems.first() {
                Some(first) => first.ty.clone(),
                // `fields` vazio só chega aqui vindo de `check_init_list`
                // com `econtext` `None`, que já rejeitou `{}` antes de
                // chamar este método — mantido por robustez.
                None => Type::Integer,
            },
        };

        for elem in &typed_elems {
            if !elem_ty.compatible(&elem.ty) {
                self.error(
                    elem.loc,
                    format!(
                        "elemento do array incompatível: esperado {}, encontrado {}.",
                        type_name(&elem_ty),
                        type_name(&elem.ty)
                    ),
                );
                return None;
            }
        }

        Some(TypedExp {
            loc,
            ty: Type::Array {
                elem: Box::new(elem_ty),
            },
            kind: TypedExpKind::ArrayLit(typed_elems),
        })
    }

    /// `{["a"] = 1}` como map (T29), espelhando `checker.lua:701-737`.
    fn check_map_lit(
        &mut self,
        loc: Loc,
        fields: &[ast::Field],
        context: Option<(&Type, &Type)>,
    ) -> Option<TypedExp> {
        let (kcontext, vcontext) = match context {
            Some((k, v)) => (Some(k), Some(v)),
            None => (None, None),
        };

        let mut typed_entries = Vec::with_capacity(fields.len());
        let mut ok = true;
        for field in fields {
            let ast::FieldName::Key(key_exp) = &field.name else {
                self.error(
                    field.loc,
                    "campo posicional ou nomeado não é válido dentro de um literal de map; use `[chave] = valor`.",
                );
                ok = false;
                continue;
            };
            let typed_key = self.check_exp(key_exp, kcontext);
            let typed_value = self.check_exp(&field.exp, vcontext);
            match (typed_key, typed_value) {
                (Some(k), Some(v)) => typed_entries.push((k, v)),
                _ => ok = false,
            }
        }
        if !ok {
            return None;
        }

        let key_ty = match kcontext {
            Some(ty) => ty.clone(),
            None => match typed_entries.first() {
                Some((k, _)) => k.ty.clone(),
                None => Type::Integer,
            },
        };
        let value_ty = match vcontext {
            Some(ty) => ty.clone(),
            None => match typed_entries.first() {
                Some((_, v)) => v.ty.clone(),
                None => Type::Integer,
            },
        };

        for (k, v) in &typed_entries {
            if !key_ty.compatible(&k.ty) {
                self.error(
                    k.loc,
                    format!(
                        "chave de map incompatível: esperado {}, encontrado {}.",
                        type_name(&key_ty),
                        type_name(&k.ty)
                    ),
                );
                return None;
            }
            if !value_ty.compatible(&v.ty) {
                self.error(
                    v.loc,
                    format!(
                        "valor de map incompatível: esperado {}, encontrado {}.",
                        type_name(&value_ty),
                        type_name(&v.ty)
                    ),
                );
                return None;
            }
        }

        Some(TypedExp {
            loc,
            ty: Type::Map {
                keys: Box::new(key_ty),
                values: Box::new(value_ty),
            },
            kind: TypedExpKind::MapLit(typed_entries),
        })
    }

    /// `Nome{x = 1, y = 2}` como record (T29), espelhando
    /// `checker.lua:738-794`. Exaustivo: todo campo presente, nenhum extra,
    /// nenhum posicional.
    fn check_record_lit(
        &mut self,
        loc: Loc,
        fields: &[ast::Field],
        rname: &str,
        rfields: &[(String, Type)],
    ) -> Option<TypedExp> {
        let mut seen = HashSet::new();
        let mut typed_by_name: Vec<(String, TypedExp)> = Vec::with_capacity(fields.len());
        let mut ok = true;
        for field in fields {
            let fname = match &field.name {
                ast::FieldName::Name(n) => n,
                ast::FieldName::None => {
                    self.error(
                        field.loc,
                        format!(
                            "record '{rname}' não aceita campo posicional; use `nome = valor`."
                        ),
                    );
                    ok = false;
                    continue;
                }
                ast::FieldName::Key(_) => {
                    self.error(
                        field.loc,
                        format!("record '{rname}' não aceita chave-expressão (`[...] = ...`)."),
                    );
                    ok = false;
                    continue;
                }
            };
            let Some((_, expected_ty)) = rfields.iter().find(|(n, _)| n == fname) else {
                self.error(
                    field.loc,
                    format!("campo '{fname}' não existe no record '{rname}'."),
                );
                ok = false;
                continue;
            };
            if !seen.insert(fname.clone()) {
                self.error(
                    field.loc,
                    format!("campo '{fname}' duplicado no construtor de '{rname}'."),
                );
                ok = false;
                continue;
            }
            // T148: a relação não entra no literal.
            if let Type::Relacao { .. } = expected_ty {
                let coluna = format!("{fname}_id");
                let dica = if rfields.iter().any(|(n, _)| *n == coluna) {
                    format!("; dê o '{coluna}'")
                } else {
                    String::new()
                };
                self.error(
                    field.loc,
                    format!(
                        "'{fname}' é uma relação de '{rname}' e não entra no literal: quem a \
                         preenche é a consulta{dica}."
                    ),
                );
                ok = false;
                continue;
            }
            // Go-to-definition (T49): `nome = valor` num construtor de
            // record também é um uso do campo, não só `p.campo`.
            if let Some(onde) = self.onde_do_campo(rname, fname) {
                self.registra_uso(field.loc, onde, fname, texto_do_tipo(expected_ty));
            }
            match self.check_exp(&field.exp, Some(expected_ty)) {
                Some(typed) => {
                    // `obs = nil` e `obs = "x"` num campo `string?`: a mesma
                    // injeção `T → T?` da declaração e do argumento (T68).
                    let typed = Self::widen_to_option(expected_ty, typed);
                    if !expected_ty.compatible(&typed.ty) {
                        self.error(
                            typed.loc,
                            format!(
                                "campo '{fname}' incompatível: esperado {}, encontrado {}.",
                                type_name(expected_ty),
                                type_name(&typed.ty)
                            ),
                        );
                        ok = false;
                    } else {
                        typed_by_name.push((fname.clone(), typed));
                    }
                }
                None => ok = false,
            }
        }

        // Campo omitido com `padrao` (T118) recebe o valor padrão.
        let regras = self.regras_do_record(rname);
        for (i, (fname, fty)) in rfields.iter().enumerate() {
            if seen.contains(fname) {
                continue;
            }
            let padrao = regras
                .as_ref()
                .and_then(|rs| rs.get(i))
                .and_then(|r| crate::regras::padrao(r));
            if let Some(valor) = padrao {
                let typed = crate::regras::padrao_tipado(loc, valor, fty);
                typed_by_name.push((fname.clone(), Self::widen_to_option(fty, typed)));
                continue;
            }
            // T148: a relação omitida é a não carregada, e o `automatico`
            // omitido fica com a época: quem o preenche é o `cria`.
            if let Type::Relacao { .. } = fty {
                typed_by_name.push((
                    fname.clone(),
                    TypedExp { loc, ty: fty.clone(), kind: TypedExpKind::RelacaoVazia },
                ));
                continue;
            }
            let automatico = self
                .modelo_do_record(rname)
                .and_then(|m| m.coluna(fname))
                .is_some_and(|c| c.automatico);
            if automatico {
                let base = match fty {
                    Type::Option { base } => (**base).clone(),
                    t => t.clone(),
                };
                let kind = match base {
                    Type::DataHora => TypedExpKind::DataHora(0),
                    _ => TypedExpKind::Data(0),
                };
                let typed = TypedExp { loc, ty: base, kind };
                typed_by_name.push((fname.clone(), Self::widen_to_option(fty, typed)));
                continue;
            }
            // T177: o campo opcional do record de uma capability.
            if matches!(fty, Type::Option { .. }) && crate::capabilities::record_pelo_nome(rname).is_some() {
                let nada = TypedExp { loc, ty: Type::Nil, kind: TypedExpKind::Nil };
                typed_by_name.push((fname.clone(), Self::widen_to_option(fty, nada)));
                continue;
            }
            self.error(
                loc,
                format!("falta o campo '{fname}' no construtor de '{rname}'."),
            );
            ok = false;
        }

        if !ok {
            return None;
        }

        // Ordem canônica dos campos do record, não a ordem escrita no
        // construtor — o codegen (T32) emite os campos na ordem da
        // declaração do `record`.
        let ordered_fields = rfields
            .iter()
            .map(|(n, _)| {
                let typed = typed_by_name
                    .iter()
                    .find(|(name, _)| name == n)
                    .map(|(_, t)| t.clone())
                    .expect("exaustividade já garantida acima");
                (n.clone(), typed)
            })
            .collect();

        Some(TypedExp {
            loc,
            ty: Type::Record {
                name: rname.to_string(),
                fields: rfields.to_vec(),
            },
            kind: TypedExpKind::RecordLit {
                type_name: rname.to_string(),
                fields: ordered_fields,
            },
        })
    }

    /// Regras de tipo dos operadores binários (T13/T61), espelhando
    /// `checker.lua:910-1122` sem gradual typing.
    fn check_binop(&mut self, loc: Loc, op_str: &str, lhs: &Exp, rhs: &Exp) -> Option<TypedExp> {
        let Some(op) = BinOp::from_source(op_str) else {
            self.error(
                loc,
                format!("operador `{op_str}` não é suportado nesta fase."),
            );
            return None;
        };

        let mut lhs_t = self.check_exp(lhs, None)?;
        let mut rhs_t = self.check_exp(rhs, None)?;
        // Um literal ao lado de um `decimal` (T146) é decimal, lido do
        // texto: `preco + 0.10` não passa pelo float.
        if lhs_t.ty == Type::Decimal && eh_literal_numerico(rhs) {
            rhs_t = self.check_exp(rhs, Some(&Type::Decimal))?;
        }
        if rhs_t.ty == Type::Decimal && eh_literal_numerico(lhs) {
            lhs_t = self.check_exp(lhs, Some(&Type::Decimal))?;
        }
        // E uma string ao lado de uma data (T147) é um literal de data:
        // `vencimento < "2026-12-31"`.
        if matches!(lhs_t.ty, Type::Data | Type::DataHora) && matches!(rhs, Exp::ExpString { .. }) {
            rhs_t = self.check_exp(rhs, Some(&lhs_t.ty.clone()))?;
        }
        if matches!(rhs_t.ty, Type::Data | Type::DataHora) && matches!(lhs, Exp::ExpString { .. }) {
            lhs_t = self.check_exp(lhs, Some(&rhs_t.ty.clone()))?;
        }
        let (lhs, rhs) = (lhs_t, rhs_t);

        // Um `T?` só é operando legítimo de `==`/`~=` (o teste de presença);
        // em qualquer outro operador é o erro "pode ser nil" da T68, e é
        // melhor dá-lo aqui, uma vez, do que deixar cada regra abaixo
        // reclamar que o operando "não é numérico" — o problema não é o
        // tipo base, é a ausência possível.
        if !matches!(op, BinOp::Eq | BinOp::Ne) && self.reject_option_operands([&lhs, &rhs]) {
            return None;
        }
        let datas = [&lhs.ty, &rhs.ty]
            .into_iter()
            .find(|t| matches!(t, Type::Data | Type::DataHora))
            .cloned();
        if let Some(tipo) = datas
            && let Some(resultado) = self.check_binop_datas(loc, op, op_str, &tipo, &lhs, &rhs)
        {
            let ty = resultado?;
            return Some(TypedExp {
                loc,
                ty,
                kind: TypedExpKind::Binop {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            });
        }
        if (lhs.ty == Type::Decimal || rhs.ty == Type::Decimal)
            && let Some(resultado) = self.check_binop_decimal(loc, op, op_str, &lhs, &rhs)
        {
            let ty = resultado?;
            return Some(TypedExp {
                loc,
                ty,
                kind: TypedExpKind::Binop {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            });
        }

        let ty = match op {
            // Ambos numéricos; int/int → int, qualquer float promove a float.
            // `//` entra aqui: no original é o mesmo braço de `+ - * %`
            // (`checker.lua:988`) — int/int → int, qualquer float promove.
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Mod | BinOp::IDiv => {
                if !self.check_numeric_operands(op_str, &lhs, &rhs) {
                    return None;
                }
                numeric_result(&lhs.ty, &rhs.ty)
            }
            // `/` e `^` sempre coagem ambos para float — mesmo int/int
            // (`checker.lua:975-994`).
            BinOp::Div | BinOp::Pow => {
                if !self.check_numeric_operands(op_str, &lhs, &rhs) {
                    return None;
                }
                Type::Float
            }
            // Igualdade: número com número (com coerção int→float),
            // string/string ou boolean/boolean — mais o teste de presença
            // `T? == nil` / `T? ~= nil` (T68), o **único** desembrulho que
            // a linguagem oferece e a porta de entrada do estreitamento.
            //
            // `T == nil` com `T` não-opcional segue sendo erro: a resposta
            // seria constante, e a pergunta quase sempre denuncia um tipo
            // escrito errado.
            BinOp::Eq | BinOp::Ne => {
                let testa_presenca = (matches!(lhs.ty, Type::Option { .. })
                    && matches!(rhs.ty, Type::Nil))
                    || (matches!(lhs.ty, Type::Nil) && matches!(rhs.ty, Type::Option { .. }));
                let both_numeric = is_numeric(&lhs.ty) && is_numeric(&rhs.ty);
                let same_primitive =
                    lhs.ty.equals(&rhs.ty) && matches!(lhs.ty, Type::String | Type::Boolean);
                if !(testa_presenca || both_numeric || same_primitive) {
                    // Um opcional comparado com algo que não é `nil`
                    // (`x == 10`) é o erro de "usar sem testar", não o de
                    // tipos incomparáveis: a mensagem que ensina a saída
                    // vale mais aqui.
                    if self.reject_option_operands([&lhs, &rhs]) {
                        return None;
                    }
                    self.error(
                        loc,
                        format!(
                            "não é possível comparar {} com {} usando `{op_str}`.",
                            type_name(&lhs.ty),
                            type_name(&rhs.ty)
                        ),
                    );
                    return None;
                }
                Type::Boolean
            }
            // Ordem: número com número (com coerção) ou string com string —
            // nunca boolean (`checker.lua:1010-1043`).
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let both_numeric = is_numeric(&lhs.ty) && is_numeric(&rhs.ty);
                let both_string = lhs.ty.equals(&Type::String) && rhs.ty.equals(&Type::String);
                if !(both_numeric || both_string) {
                    self.error(
                        loc,
                        format!(
                            "`{op_str}` compara número com número ou string com string, encontrado {} e {}.",
                            type_name(&lhs.ty),
                            type_name(&rhs.ty)
                        ),
                    );
                    return None;
                }
                Type::Boolean
            }
            // Decisão 7 da Fase 1: `and`/`or` boolean estrito nos dois lados,
            // resultado boolean (viram `&&`/`||` no codegen). Divergência
            // deliberada do truthy/falsy do original (`checker.lua:996-1008`):
            // sem `Value`/`Option` em uso nesta fase, o tipo-união que o Lua
            // devolveria não tem representação útil aqui.
            BinOp::And | BinOp::Or => {
                let mut ok = true;
                for side in [&lhs, &rhs] {
                    if !side.ty.equals(&Type::Boolean) {
                        self.error(
                            side.loc,
                            format!(
                                "operando de `{op_str}` precisa ser boolean, encontrado {}.",
                                type_name(&side.ty)
                            ),
                        );
                        ok = false;
                    }
                }
                if !ok {
                    return None;
                }
                Type::Boolean
            }
            // Bitwise exige `Integer` dos dois lados, resultado `Integer`.
            // Divergência deliberada de `checker.lua:1097-1109`, que coage
            // float para integer (ADR 0021): aqui `1.5 & 2` é erro claro em
            // português, e não uma truncagem silenciosa — quem quiser
            // truncar escreve o cast (T71). Nenhuma promoção int→float
            // acontece, então o resultado é sempre `Integer`.
            BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::Shl | BinOp::Shr => {
                if !self.check_integer_operands(op_str, &lhs, &rhs) {
                    return None;
                }
                Type::Integer
            }
        };

        Some(TypedExp {
            loc,
            ty,
            kind: TypedExpKind::Binop {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
        })
    }

    /// Os operadores com um `decimal` (T146). `None` deixa o operador para
    /// as regras gerais (`and`, `or` e os bit a bit, que já recusam o
    /// decimal com a mensagem de sempre); `Some(None)` é um erro já
    /// reportado.
    fn check_binop_decimal(
        &mut self,
        loc: Loc,
        op: BinOp,
        op_str: &str,
        lhs: &TypedExp,
        rhs: &TypedExp,
    ) -> Option<Option<Type>> {
        let resultado = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => Type::Decimal,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                Type::Boolean
            }
            BinOp::Div => {
                self.error(
                    loc,
                    "`/` não divide decimais: use `decimal.divide(a, b, casas)`, que diz \
                     quantas casas o resultado tem e arredonda meio para o par.",
                );
                return Some(None);
            }
            BinOp::IDiv | BinOp::Mod | BinOp::Pow => {
                self.error(
                    loc,
                    format!(
                        "`{op_str}` não vale para decimal: arredonde com \
                         `decimal.arredonda(x, casas)` ou divida com `decimal.divide(a, b, casas)`."
                    ),
                );
                return Some(None);
            }
            _ => return None,
        };
        let mut ok = true;
        for lado in [lhs, rhs] {
            match lado.ty {
                Type::Decimal | Type::Integer => {}
                Type::Float => {
                    self.error(
                        lado.loc,
                        format!(
                            "`{op_str}` não mistura decimal com float: o float já perdeu a \
                             exatidão. Escreva o número como literal (ele vira decimal) ou \
                             converta o decimal com `as float`, se a conta pode ser aproximada."
                        ),
                    );
                    ok = false;
                }
                ref outro => {
                    self.error(
                        lado.loc,
                        format!(
                            "operando de `{op_str}` com decimal precisa ser decimal ou integer, \
                             encontrado {}.",
                            type_name(outro)
                        ),
                    );
                    ok = false;
                }
            }
        }
        Some(ok.then_some(resultado))
    }

    /// Os operadores com `data` ou `data_hora` (T147): só a comparação, entre
    /// dois valores do mesmo tipo. A conta é por função, que diz a unidade
    /// (`tempo.soma_dias`, `tempo.dias_entre`). `None` deixa o operador para
    /// as regras gerais (`and`, `or`, bit a bit), que já o recusam.
    fn check_binop_datas(
        &mut self,
        loc: Loc,
        op: BinOp,
        op_str: &str,
        tipo: &Type,
        lhs: &TypedExp,
        rhs: &TypedExp,
    ) -> Option<Option<Type>> {
        let nome = type_name(tipo);
        match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {}
            BinOp::Add | BinOp::Sub => {
                let dica = if *tipo == Type::Data {
                    "`tempo.soma_dias(d, n)`, `tempo.soma_meses(d, n)` ou `tempo.dias_entre(a, b)`"
                } else {
                    "`tempo.soma_segundos(t, n)` ou `tempo.segundos_entre(a, b)`"
                };
                self.error(loc, format!("`{op_str}` não faz conta com {nome}: use {dica}, que dizem a unidade."));
                return Some(None);
            }
            BinOp::Mul | BinOp::Div | BinOp::IDiv | BinOp::Mod | BinOp::Pow => {
                self.error(loc, format!("`{op_str}` não vale para {nome}."));
                return Some(None);
            }
            _ => return None,
        }
        let mut ok = true;
        for lado in [lhs, rhs] {
            if !lado.ty.equals(tipo) {
                self.error(
                    lado.loc,
                    format!(
                        "operando de `{op_str}` com {nome} precisa ser {nome}, encontrado {}.",
                        type_name(&lado.ty)
                    ),
                );
                ok = false;
            }
        }
        Some(ok.then_some(Type::Boolean))
    }

    /// Um literal `data` (`"2026-12-11"`) ou `data_hora` (RFC 3339,
    /// `"2026-12-11T13:45:00Z"`), conferido na compilação (T147).
    fn literal_data(&mut self, loc: Loc, texto: &str, tipo: Type) -> Option<TypedExp> {
        let kind = if tipo == Type::Data {
            titan_runtime::Data::de_texto(texto).map(|d| TypedExpKind::Data(d.dias()))
        } else {
            titan_runtime::DataHora::de_texto(texto).map(|t| TypedExpKind::DataHora(t.ms()))
        };
        match kind {
            Some(kind) => Some(TypedExp { loc, ty: tipo, kind }),
            None => {
                let forma = if tipo == Type::Data {
                    "uma data é \"AAAA-MM-DD\", entre os anos 1 e 9999"
                } else {
                    "uma data_hora é RFC 3339, com o fuso: \"2026-12-11T13:45:00Z\" ou \"2026-12-11T10:45:00-03:00\""
                };
                self.error(loc, format!("literal {} inválido: {texto:?}; {forma}.", type_name(&tipo)));
                None
            }
        }
    }

    /// Um literal `decimal` (T146): o texto como foi escrito, conferido.
    fn literal_decimal(&mut self, loc: Loc, texto: &str) -> Option<TypedExp> {
        match titan_runtime::Decimal::de_texto(texto) {
            Ok(d) => Some(TypedExp {
                loc,
                ty: Type::Decimal,
                kind: TypedExpKind::Decimal(d.to_string()),
            }),
            Err(e) => {
                self.error(loc, format!("literal decimal inválido: {e}"));
                None
            }
        }
    }

    /// Reporta um erro por lado não-numérico de um operador aritmético,
    /// apontando o `loc` do operando culpado.
    fn check_numeric_operands(&mut self, op_str: &str, lhs: &TypedExp, rhs: &TypedExp) -> bool {
        let mut ok = true;
        for side in [lhs, rhs] {
            if !is_numeric(&side.ty) {
                self.error(
                    side.loc,
                    format!(
                        "operando de `{op_str}` precisa ser numérico (integer ou float), encontrado {}.",
                        type_name(&side.ty)
                    ),
                );
                ok = false;
            }
        }
        ok
    }

    /// Reporta um erro por lado não-inteiro de um operador bitwise,
    /// apontando o `loc` do operando culpado. Separado de
    /// [`Checker::check_numeric_operands`] porque bitwise **não** aceita
    /// float: a mensagem precisa dizer `integer`, não "numérico".
    fn check_integer_operands(&mut self, op_str: &str, lhs: &TypedExp, rhs: &TypedExp) -> bool {
        let mut ok = true;
        for side in [lhs, rhs] {
            if !side.ty.equals(&Type::Integer) {
                self.error(
                    side.loc,
                    format!(
                        "operando de `{op_str}` precisa ser integer, encontrado {}.",
                        type_name(&side.ty)
                    ),
                );
                ok = false;
            }
        }
        ok
    }

    /// Regras de tipo do cast `as` (T70).
    ///
    /// **Cast não é parsing.** Só três famílias de conversão passam:
    ///
    /// - `integer ↔ float` — numérica, a única que muda a representação de um
    ///   primitivo. `3.9 as integer` **trunca** para `3` (e `-3.9` para `-3`),
    ///   porque é o `as` do Rust por baixo; isso difere do `//` da T61, que
    ///   arredonda para baixo e daria `-4`. A divergência é deliberada e está
    ///   documentada no README.
    /// - **qualquer tipo → `value`** — a subida ao topo do gradual typing,
    ///   sempre permitida.
    /// - **`value` → qualquer tipo** — a descida, checada em tempo de
    ///   execução: se o `value` não guardar aquele tipo, o programa aborta com
    ///   mensagem em português, como toda falha de runtime do Titan.
    ///
    /// Tudo o mais é erro de compilação com mensagem que diz o que o `as`
    /// **não** faz: `"a" as integer` não parseia a string, e quem quer isso
    /// está pedindo outra operação, não um cast.
    ///
    /// O cast para o próprio tipo (`x as integer` com `x: integer`) é aceito e
    /// vira identidade — recusá-lo só criaria atrito em código genérico sem
    /// proteger nada.
    fn check_cast(&mut self, loc: Loc, exp: &Exp, target: &ast::Type) -> Option<TypedExp> {
        // `json.decodifica(s) as T` (T117): o `as` não converte, ele diz ao
        // decodificador o tipo que o JSON deve ter.
        if let Some((call_loc, args)) = self.chamada_json_decodifica(exp) {
            let target_ty = self.resolve_type(target)?;
            return self
                .check_json(call_loc, "decodifica", args, Some(target_ty))
                .map(|(typed, _)| typed);
        }
        // O alvo é resolvido **antes** do operando para que `x as {inexistente}`
        // reclame do tipo, que é o erro mais próximo do que o programador
        // escreveu.
        let target_ty = self.resolve_type(target)?;
        let typed = self.check_exp(exp, Some(&target_ty))?;
        let origem = typed.ty.clone();

        let kind = match (&origem, &target_ty) {
            // Identidade: o operando já é do tipo pedido.
            (o, t) if o.equals(t) => return Some(typed),
            // Numérica, nos dois sentidos.
            (Type::Integer, Type::Float) => CastKind::IntToFloat,
            (Type::Float, Type::Integer) => CastKind::FloatToInt,
            // `decimal` (T146): de integer, exato; para float, aproximado.
            (Type::Integer, Type::Decimal) => CastKind::IntToDecimal,
            (Type::Decimal, Type::Float) => CastKind::DecimalToFloat,
            (Type::Float, Type::Decimal) => {
                self.error(
                    loc,
                    "float não vira decimal por `as`: o float já perdeu a exatidão. Escreva o \
                     número como literal ou leia do texto com `decimal.de_texto(s)`.",
                );
                return None;
            }
            (Type::Decimal, Type::Integer) => {
                self.error(
                    loc,
                    "decimal não vira integer por `as`: diga como arredondar com \
                     `decimal.arredonda(x, 0)` e, se precisar do integer, \
                     `decimal.para_inteiro(x)`.",
                );
                return None;
            }
            (origem, Type::Value) if let Some(nome) = tipo_sem_value(origem) => {
                self.error(
                    loc,
                    format!(
                        "{nome} não sobe para `value`: o `value` guarda as primitivas de \
                         sempre; converta o {nome} para string (`x .. \"\"`) antes."
                    ),
                );
                return None;
            }
            // Tipo soma → `value` é a única subida que **não** vale (T77):
            // `titan_runtime::Value` tem um braço por forma de valor do Titan
            // — `Nil`, `Boolean`, `Integer`, `Float`, `String`, `Array`,
            // `Map`, `Record`, `Option` — e nenhum para um `enum` do usuário.
            // A recusa vale para o tipo soma **dentro** de um composto
            // (`{Cor}`, um record com campo `Cor`) tanto quanto para ele
            // sozinho, porque `emit_to_value` converte elemento a elemento e
            // acabaria no mesmo lugar sem braço para escrever. Dizê-lo aqui,
            // em português e sobre o `as` que o usuário escreveu, é o que
            // evita o backend ter de recusar um programa que já tipou.
            (origem, Type::Value) if tipo_soma_alcancado(origem).is_some() => {
                // `unwrap`: a guarda acima acabou de confirmar o `Some`.
                let enum_name = tipo_soma_alcancado(origem).unwrap();
                self.error(
                    loc,
                    format!(
                        "o enum '{enum_name}' não sobe para `value`: `value` guarda \
                         primitiva, array, map, record e opcional, não tipo soma; use \
                         `match` para extrair o que vai no `value`."
                    ),
                );
                return None;
            }
            // Subida ao topo do gradual typing.
            (_, Type::Value) => CastKind::ToValue,
            // Descida do topo, checada em tempo de execução. Só primitiva:
            // `v as {integer}` teria de converter elemento a elemento e
            // poderia falhar no meio, com metade do array já construído —
            // um ponto de falha por cast é o contrato mais simples de
            // explicar, e quem precisa do composto desce campo a campo.
            (Type::Value, Type::Boolean | Type::Integer | Type::Float | Type::String) => {
                CastKind::FromValue
            }
            (Type::Value, alvo) => {
                self.error(
                    loc,
                    format!(
                        "`value` só desce para tipo primitivo (`boolean`, `integer`, \
                         `float`, `string`), não para {}.",
                        type_name(alvo)
                    ),
                );
                return None;
            }
            _ => {
                self.error(
                    loc,
                    format!(
                        "não existe cast de {} para {}: `as` converte entre números \
                         (`integer`/`float`) e de/para `value`, não interpreta texto \
                         nem reinterpreta compostos.",
                        type_name(&origem),
                        type_name(&target_ty)
                    ),
                );
                return None;
            }
        };

        Some(TypedExp {
            loc,
            ty: target_ty,
            kind: TypedExpKind::Cast {
                kind,
                exp: Box::new(typed),
            },
        })
    }

    /// Regras de tipo dos operadores unários (T13/T29): `-` numérico preserva
    /// o tipo do operando; `not` é boolean → boolean (`checker.lua:1100-1122`);
    /// `#` (`checker.lua:852-859`) sobre `Array`/`String` resulta `Integer` —
    /// `parser::parse_unary_exp` produz `#` como prefixo de expressão desde a
    /// T30 (lacuna do parser fechada ali; `check_unop` já sabia mapear `"#"`
    /// desde a T29). `~` (bitwise NOT) entrou na T61: `Integer` → `Integer`,
    /// sem coerção de float.
    fn check_unop(
        &mut self,
        loc: Loc,
        op_str: &str,
        exp: &Exp,
        context: Option<&Type>,
    ) -> Option<TypedExp> {
        let op = match op_str {
            "-" => UnOp::Neg,
            "not" => UnOp::Not,
            "#" => UnOp::Len,
            // `~` unário é bitwise NOT (T61) — o XOR é o `~` binário.
            "~" => UnOp::BNot,
            // Defensivo para AST montada à mão: o parser (T60) só produz
            // `-`, `not`, `#` e `~` como prefixo.
            _ => {
                self.error(
                    loc,
                    format!("operador unário `{op_str}` não é suportado nesta fase."),
                );
                return None;
            }
        };

        // `-32.90` num lugar que espera `decimal` (T146): o literal também.
        let contexto = if op == UnOp::Neg && espera_decimal(context) {
            context
        } else {
            None
        };
        let exp = self.check_exp(exp, contexto)?;
        // Mesma regra do binário: `-x`, `not x`, `#x` e `~x` exigem o valor
        // presente (T68).
        if self.reject_option(&exp) {
            return None;
        }
        let ty = match op {
            UnOp::Neg => {
                if !is_numeric(&exp.ty) && exp.ty != Type::Decimal {
                    self.error(
                        exp.loc,
                        format!(
                            "operando de `-` unário precisa ser numérico (integer, float ou decimal), encontrado {}.",
                            type_name(&exp.ty)
                        ),
                    );
                    return None;
                }
                exp.ty.clone()
            }
            UnOp::Not => {
                if !exp.ty.equals(&Type::Boolean) {
                    self.error(
                        exp.loc,
                        format!(
                            "operando de `not` precisa ser boolean, encontrado {}.",
                            type_name(&exp.ty)
                        ),
                    );
                    return None;
                }
                Type::Boolean
            }
            // Mesma exigência do bitwise binário: `Integer` estrito, sem
            // coerção de float (ADR 0021 — divergência deliberada de
            // `checker.lua:870-881`).
            UnOp::BNot => {
                if !exp.ty.equals(&Type::Integer) {
                    self.error(
                        exp.loc,
                        format!(
                            "operando de `~` precisa ser integer, encontrado {}.",
                            type_name(&exp.ty)
                        ),
                    );
                    return None;
                }
                Type::Integer
            }
            UnOp::Len => {
                // Map entra na T118: `#p.validar() == 0` é como se pergunta
                // se não há erro.
                if !matches!(exp.ty, Type::Array { .. } | Type::String | Type::Map { .. }) {
                    self.error(
                        exp.loc,
                        format!(
                            "`#` espera um array, string ou map, encontrado {}.",
                            type_name(&exp.ty)
                        ),
                    );
                    return None;
                }
                Type::Integer
            }
        };

        Some(TypedExp {
            loc,
            ty,
            kind: TypedExpKind::Unop {
                op,
                exp: Box::new(exp),
            },
        })
    }

    /// Tipa um `Var` em posição de leitura (`ExpVar`) — `VarBracket`/`VarDot`
    /// espelham `checker.lua:541-564` e `:482-539` (T29). Chamada/acesso
    /// qualificados a membro de módulo (`data.f(...)`, `df.f(...)`) seguem
    /// fora de escopo até T39/T40.
    fn check_var(&mut self, _loc: &Loc, var: &Var) -> Option<TypedExp> {
        match var {
            // Variante sem payload usada como valor (T76): `ExpNil` se
            // escreve como um nome nu, e não como chamada — parênteses
            // vazios já são erro na declaração e no padrão (T75), e seriam
            // aqui também.
            //
            // Vem antes da symtab, e a ordem não esconde nada: nenhuma
            // declaração pode tomar o nome de uma variante
            // (`reject_variant_name`), então não há símbolo com este nome
            // para consultar.
            Var::VarName { loc, name } if self.variant_owner.contains_key(name) => {
                let enum_name = self.variant_owner[name].clone();
                self.check_variant_construction(*loc, &enum_name, name, &[])
            }
            Var::VarName { loc, name } => match self.st.find_symbol(name).cloned() {
                // Módulo (T38): só existe para `data.f(...)`/`data.Tipo`
                // (T39/T40) resolverem contra a tabela de capabilities — não
                // é um valor, então usá-lo sozinho (`local x = data`) é
                // erro claro em vez de vazar `Type::Invalid`.
                Some(Symbol {
                    kind: SymbolKind::Module { .. },
                    ..
                }) => {
                    self.error(*loc, format!("'{name}' é um módulo, não um valor."));
                    None
                }
                Some(Symbol {
                    kind: SymbolKind::ModVar,
                    ..
                }) if self.em_inicializador => {
                    self.error(
                        *loc,
                        format!(
                            "o valor inicial de uma variável de módulo não pode ler outra variável de módulo ('{name}'): ele roda antes do programa, e a ordem entre elas não é parte do contrato."
                        ),
                    );
                    None
                }
                Some(symbol) => {
                    self.record_use(*loc, symbol.def_loc, name, &symbol.ty);
                    let kind = match symbol.kind {
                        SymbolKind::ModVar => TypedExpKind::ModVar(name.clone()),
                        _ => TypedExpKind::Var(name.clone()),
                    };
                    Some(TypedExp {
                        loc: *loc,
                        ty: symbol.ty,
                        kind,
                    })
                }
                None => {
                    self.error(*loc, format!("'{name}' não foi declarado."));
                    None
                }
            },
            Var::VarBracket { loc, exp1, exp2 } => {
                let base = self.check_exp(exp1, None)?;
                // `xs[i]` com `xs: {integer}?` (T68): indexar um possível
                // `nil` é o erro de "usar sem testar", não "não é possível
                // indexar".
                if self.reject_option(&base) {
                    return None;
                }
                let (keys_ty, result_ty) = match &base.ty {
                    Type::Array { elem } => (Type::Integer, elem.as_ref().clone()),
                    Type::Map { keys, values } => (keys.as_ref().clone(), values.as_ref().clone()),
                    Type::String => {
                        self.error(
                            base.loc,
                            "não é possível indexar uma string com `[]` nesta fase.",
                        );
                        return None;
                    }
                    other => {
                        self.error(
                            base.loc,
                            format!("não é possível indexar {}.", type_name(other)),
                        );
                        return None;
                    }
                };
                let index = self.check_exp(exp2, Some(&keys_ty))?;
                if self.reject_option(&index) {
                    return None;
                }
                if !keys_ty.compatible(&index.ty) {
                    self.error(
                        index.loc,
                        format!(
                            "índice incompatível: esperado {}, encontrado {}.",
                            type_name(&keys_ty),
                            type_name(&index.ty)
                        ),
                    );
                    return None;
                }
                Some(TypedExp {
                    loc: *loc,
                    // Decisão 3 do PRD.md (T29): o resultado é `T`, não `T?`
                    // — sem `Option` nesta fase.
                    ty: result_ty,
                    kind: TypedExpKind::Index {
                        base: Box::new(base),
                        index: Box::new(index),
                    },
                })
            }
            // `contas.AdministrarContas` (T174): a variante sem payload de um
            // enum de outro módulo, pelo nome do módulo.
            Var::VarDot { loc, exp, name } if self.variante_de_modulo(exp, name).is_some() => {
                let enum_name = self.variante_de_modulo(exp, name).expect("conferido na guarda");
                self.check_variant_construction(*loc, &enum_name, name, &[])
            }
            Var::VarDot { loc, exp, name } if self.membro_que_falta(exp, name).is_some() => {
                let mensagem = self.membro_que_falta(exp, name).expect("conferido na guarda");
                self.error(*loc, mensagem);
                None
            }
            Var::VarDot { loc, exp, name } => {
                let base = self.check_exp(exp, None)?;
                // `p.x` com `p: Ponto?` (T68), pelo mesmo motivo da
                // indexação.
                if self.reject_option(&base) {
                    return None;
                }
                if let Type::Opaque { .. } = &base.ty {
                    self.error(
                        base.loc,
                        format!(
                            "'{}' não tem campos acessíveis: é um tipo opaco, só é \
                             possível chamar métodos sobre ele.",
                            type_name(&base.ty)
                        ),
                    );
                    return None;
                }
                let Type::Record { name: rname, fields } = &base.ty else {
                    self.error(
                        base.loc,
                        format!(
                            "só é possível acessar campo de um record, encontrado {}.",
                            type_name(&base.ty)
                        ),
                    );
                    return None;
                };
                let rname = &rname.clone();
                let fields = self.campos_do_record(rname, fields);
                let Some((_, field_ty)) = fields.iter().find(|(fname, _)| fname == name) else {
                    self.error(
                        *loc,
                        format!("o record '{rname}' não tem campo '{name}'."),
                    );
                    return None;
                };
                let field_ty = field_ty.clone();
                // Go-to-definition (T49): salta para a declaração do campo
                // dentro do `record ... end`, não para o record inteiro.
                if let Some(onde) = self.onde_do_campo(rname, name) {
                    self.registra_uso(*loc, onde, name, texto_do_tipo(&field_ty));
                }
                // T148: o campo `privado` não chega ao navegador.
                if let Some(componente) = self.em_componente.clone()
                    && self.modelo_do_record(rname).is_some_and(|m| m.privado(name))
                {
                    self.error(
                        *loc,
                        format!(
                            "o campo '{name}' de '{rname}' é `privado` e não chega ao \
                             navegador: o componente '{componente}' não pode lê-lo."
                        ),
                    );
                    return None;
                }
                let campo = TypedExp {
                    loc: *loc,
                    ty: field_ty.clone(),
                    kind: TypedExpKind::Field {
                        base: Box::new(base),
                        name: name.clone(),
                    },
                };
                // T148: ler a relação dá o valor de lá, se a consulta o
                // carregou.
                if let Type::Relacao { base: alvo } = field_ty {
                    return Some(TypedExp {
                        loc: *loc,
                        ty: *alvo,
                        kind: TypedExpKind::LeRelacao {
                            exp: Box::new(campo),
                            modelo: rname.clone(),
                            campo: name.clone(),
                        },
                    });
                }
                Some(campo)
            }
        }
    }

    /// Resolve a quem uma chamada se refere — extraído de `check_call` (T39)
    /// antes de acrescentar o segundo braço (`VarDot` de módulo), no
    /// espírito do risco 4 do PRD.md: a função já tinha ~120 linhas.
    /// Devolve o `Callee` já resolvido, um nome para mensagens de erro, e a
    /// assinatura (`params`/`rettypes`) contra a qual tipar os argumentos.
    fn resolve_callee(
        &mut self,
        loc: &Loc,
        callee: &Exp,
    ) -> Option<(Callee, String, Vec<Type>, Vec<Type>)> {
        let Exp::ExpVar { var, .. } = callee else {
            self.error(
                *loc,
                "só é possível chamar um nome de função diretamente nesta fase.",
            );
            return None;
        };
        match var.as_ref() {
            Var::VarName { loc: name_loc, name } => {
                let Some(symbol) = self.st.find_symbol(name).cloned() else {
                    self.error(*loc, format!("função '{name}' não foi declarada."));
                    return None;
                };
                let def_loc = symbol.def_loc;
                let Type::Function { params, rettypes } = symbol.ty else {
                    self.error(*loc, format!("'{name}' não é uma função."));
                    return None;
                };
                // `*name_loc` (posição do nome), não `*loc` (posição de toda
                // a expressão de chamada, `f(...)` — T49 precisa do range do
                // identificador, não do parêntese em diante).
                self.record_use(
                    *name_loc,
                    def_loc,
                    name,
                    &Type::Function {
                        params: params.clone(),
                        rettypes: rettypes.clone(),
                    },
                );
                let callee = if self.foreigns.contains(name) {
                    Callee::Foreign(name.clone())
                } else {
                    Callee::Direct(name.clone())
                };
                Some((callee, name.clone(), params, rettypes))
            }
            // `data.read_csv(...)` (T39): base é o símbolo de um módulo
            // importado — resolve contra a tabela de capabilities em vez da
            // pilha de escopos.
            //
            // `local_name` é o que o programa escreveu (`d` em `import data
            // as d`, T72) e é o que aparece nas mensagens de erro; o
            // `Callee::Module` carrega o nome real do módulo, que é o que o
            // codegen resolve contra `capabilities::lookup_module`.
            Var::VarDot { exp, name, loc: name_loc } if self.dot_base_module(exp).is_some() => {
                let local_name = self.dot_base_module(exp).expect("checado acima");
                self.usa_modulo(exp_loc(exp), &local_name);
                let referencia = self
                    .modules
                    .get(&local_name)
                    .expect("dot_base_module só devolve módulo importado")
                    .clone();
                match referencia {
                    ModuleRef::Capability(capability) => {
                        let Some(function) = capability.find_function(name) else {
                            self.error(
                                *loc,
                                format!("o módulo '{local_name}' não tem função '{name}'."),
                            );
                            return None;
                        };
                        let module = capability.titan_name.to_string();
                        let assinatura = Type::Function {
                            params: function.params.to_vec(),
                            rettypes: vec![requalify_rettype(&function.rettype, &module)],
                        };
                        self.record_use(*name_loc, SEM_DEFINICAO, name, &assinatura);
                        Some((
                            Callee::Module {
                                module: module.clone(),
                                name: name.clone(),
                            },
                            format!("{local_name}.{name}"),
                            function.params.to_vec(),
                            vec![requalify_rettype(&function.rettype, &module)],
                        ))
                    }
                    // `lexer.proximo_token(e)` (T81): mesmo ponto de
                    // resolução, mesmo `Callee::Module` — o que muda é só a
                    // tabela consultada. O codegen (T82) distingue as duas
                    // pelo `module`, como já distingue as capabilities entre
                    // si.
                    ModuleRef::Usuario(module) => {
                        let exportado = self
                            .exports
                            .get(&module)
                            .expect("ModuleRef::Usuario só nasce de um módulo exportado")
                            .clone();
                        let Some(Type::Function { params, rettypes }) =
                            exportado.func(name).cloned()
                        else {
                            self.error(*loc, erro_de_membro(&exportado, &local_name, name));
                            return None;
                        };
                        let assinatura = Type::Function { params: params.clone(), rettypes: rettypes.clone() };
                        self.usa_de_fora(*name_loc, &module, name, &assinatura);
                        Some((
                            Callee::Module {
                                module,
                                name: name.clone(),
                            },
                            format!("{local_name}.{name}"),
                            params,
                            rettypes,
                        ))
                    }
                }
            }
            // `Produto.novo(...)` e `modelos.Produto.novo(...)` (T115):
            // função associada, sem receptor.
            Var::VarDot {
                exp,
                name,
                loc: name_loc,
            } if self.base_de_record(exp).is_some() => {
                let record = self.base_de_record(exp).expect("checado acima");
                let Some(metodo) = self.metodo_de(&record, name) else {
                    self.error(
                        *loc,
                        format!("o record '{record}' não tem função associada '{name}'."),
                    );
                    return None;
                };
                if !metodo.estatico {
                    self.error(
                        *loc,
                        format!(
                            "'{name}' é método de '{record}' e precisa de um valor: \
                             chame como 'valor.{name}(...)'."
                        ),
                    );
                    return None;
                }
                self.usa_metodo(*name_loc, &record, name, &metodo);
                Some((
                    Callee::Static {
                        record: record.clone(),
                        name: name.clone(),
                    },
                    format!("{record}.{name}"),
                    metodo.params,
                    metodo.rettypes,
                ))
            }
            // `df.soma(...)` (T40) — delegado a `resolve_method_callee`,
            // que a forma com dois-pontos (`df:soma(...)`, T72) também usa.
            Var::VarDot {
                exp,
                name,
                loc: name_loc,
            } => self.resolve_method_callee(loc, exp, name, Some(*name_loc)),
            _ => {
                self.error(
                    *loc,
                    "só é possível chamar um nome de função diretamente nesta fase.",
                );
                None
            }
        }
    }

    /// Resolve a chamada de método sobre um receptor de tipo `Opaque` — o
    /// ponto em que `df.soma(...)` (T40) e `df:soma(...)` (T72) se
    /// encontram. As duas formas diferem só em **onde o parser guarda o
    /// nome do método** (`Var::VarDot` versus `Args::ArgsMethod`); daqui
    /// para baixo são a mesma coisa, e produzem o mesmo `Callee::Method`.
    ///
    /// O método é resolvido contra a capability do módulo que originou o
    /// opaco (`Type::Opaque::module`, preenchido por `requalify_rettype` em
    /// T39). O receptor conta como uso mutável pela mesma regra de
    /// `check_assign` (`is_composite` inclui `Opaque`).
    fn resolve_method_callee(
        &mut self,
        loc: &Loc,
        recv_exp: &Exp,
        name: &str,
        name_loc: Option<Loc>,
    ) -> Option<(Callee, String, Vec<Type>, Vec<Type>)> {
        let receiver = self.check_exp(recv_exp, None)?;
        if matches!(receiver.ty, Type::Record { .. }) {
            return self.resolve_record_method(loc, recv_exp, receiver, name, name_loc);
        }
        let Type::Opaque {
            module,
            name: type_name_,
            ..
        } = &receiver.ty
        else {
            self.error(
                *loc,
                format!(
                    "só é possível chamar um nome de função diretamente nesta fase, \
                     encontrado {}.",
                    type_name(&receiver.ty)
                ),
            );
            return None;
        };
        let capability = crate::capabilities::lookup_module(module)
            .expect("Opaque só é construído com módulo de capability existente");
        let Some(method) = capability.find_method(type_name_, name) else {
            self.error(
                *loc,
                format!("o tipo '{module}.{type_name_}' não tem método '{name}'."),
            );
            return None;
        };
        let module = module.clone();
        let recv_name = format!("{module}.{type_name_}");
        if let Some(name_loc) = name_loc {
            let assinatura = Type::Function {
                params: method.params.to_vec(),
                rettypes: vec![requalify_rettype(&method.rettype, &module)],
            };
            self.record_use(name_loc, SEM_DEFINICAO, name, &assinatura);
        }
        if let Exp::ExpVar { var, .. } = recv_exp
            && let Some(root_name) = root_var_name(var)
            && let Some(Symbol {
                kind: SymbolKind::Local { decl_id },
                ..
            }) = self.st.find_symbol(&root_name)
        {
            self.assigned.insert(*decl_id);
        }
        Some((
            Callee::Method {
                recv: Box::new(receiver),
                module: module.clone(),
                name: name.to_string(),
            },
            format!("{recv_name}.{name}"),
            method.params.to_vec(),
            vec![requalify_rettype(&method.rettype, &module)],
        ))
    }

    /// `p.total()`/`p:total()` com `p` de um record (T115) — o braço de
    /// [`Self::resolve_method_callee`] para receptor `Record`.
    ///
    /// O receptor sai por `&mut` (o `self` é parâmetro composto), então ele
    /// conta como uso mutável, como o receptor de um opaco.
    fn resolve_record_method(
        &mut self,
        loc: &Loc,
        recv_exp: &Exp,
        receiver: TypedExp,
        name: &str,
        name_loc: Option<Loc>,
    ) -> Option<(Callee, String, Vec<Type>, Vec<Type>)> {
        let Type::Record {
            name: record,
            fields,
        } = receiver.ty.clone()
        else {
            unreachable!("só chamado com receptor de tipo Record");
        };
        let record = record.as_str();
        let Some(metodo) = self.metodo_de(record, name) else {
            let mensagem = if fields.iter().any(|(campo, _)| campo == name) {
                format!("'{name}' é um campo de '{record}', não um método.")
            } else {
                format!("o record '{record}' não tem método '{name}'.")
            };
            self.error(*loc, mensagem);
            return None;
        };
        if metodo.estatico {
            self.error(
                *loc,
                format!(
                    "'{name}' é função associada de '{record}', sem receptor: \
                     chame como '{record}.{name}(...)'."
                ),
            );
            return None;
        }
        if let Exp::ExpVar { var, .. } = recv_exp
            && let Some(root_name) = root_var_name(var)
            && let Some(Symbol {
                kind: SymbolKind::Local { decl_id },
                ..
            }) = self.st.find_symbol(&root_name)
        {
            self.assigned.insert(*decl_id);
        }
        if let Some(name_loc) = name_loc {
            self.usa_metodo(name_loc, record, name, &metodo);
        }
        Some((
            Callee::RecordMethod {
                recv: Box::new(receiver),
                record: record.to_string(),
                name: name.to_string(),
            },
            format!("{record}.{name}"),
            metodo.params,
            metodo.rettypes,
        ))
    }

    /// Se `exp` é `ExpVar(VarName(nome))` e `nome` está registrado como
    /// módulo importado, devolve o nome do módulo — usado por
    /// `resolve_callee` para reconhecer a base de `data.read_csv(...)`
    /// (T39) e, mais adiante, distingui-la da base opaca de `df.soma(...)`
    /// (T40).
    /// `json.decodifica(args)` (ou `j.decodifica` com `import json as j`):
    /// a posição e os argumentos da chamada.
    fn chamada_json_decodifica<'e>(&self, exp: &'e Exp) -> Option<(Loc, &'e [Exp])> {
        let Exp::ExpCall {
            loc,
            exp: callee,
            args: Args::ArgsFunc { args, .. },
        } = exp
        else {
            return None;
        };
        let Exp::ExpVar { var, .. } = callee.as_ref() else {
            return None;
        };
        let Var::VarDot { exp: base, name, .. } = var.as_ref() else {
            return None;
        };
        let local = self.dot_base_module(base)?;
        match self.modules.get(&local) {
            Some(ModuleRef::Capability(c)) if c.titan_name == "json" && name == "decodifica" => {
                Some((*loc, args.as_slice()))
            }
            _ => None,
        }
    }

    /// As duas funções da capability `json` (T117). `alvo` é o tipo do `as`
    /// em `json.decodifica(s) as T`; sem ele, `decodifica` não sabe o que
    /// produzir.
    fn check_json(
        &mut self,
        loc: Loc,
        funcao: &str,
        args: &[Exp],
        alvo: Option<Type>,
    ) -> Option<(TypedExp, Vec<Type>)> {
        let callee = Callee::Module {
            module: "json".to_string(),
            name: funcao.to_string(),
        };
        if funcao == "decodifica" && alvo.is_none() {
            self.error(
                loc,
                "json.decodifica precisa do tipo de destino: escreva \
                 'json.decodifica(texto) as T', com T o tipo que o JSON deve ter."
                    .to_string(),
            );
            return None;
        }
        let [arg] = args else {
            self.error(
                loc,
                format!(
                    "'json.{funcao}' espera 1 argumento(s), mas recebeu {}.",
                    args.len()
                ),
            );
            return None;
        };
        match alvo {
            None => {
                let typed = self.check_exp(arg, None)?;
                if let Some(motivo) = self.motivo_sem_json(&typed.ty) {
                    self.error(
                        typed.loc,
                        format!(
                            "json.codifica não aceita {}: {motivo}.",
                            type_name(&typed.ty)
                        ),
                    );
                    return None;
                }
                Some((
                    TypedExp {
                        loc,
                        ty: Type::String,
                        kind: TypedExpKind::Call {
                            callee,
                            args: vec![typed],
                        },
                    },
                    vec![Type::String],
                ))
            }
            Some(alvo) => {
                let typed = self.check_exp(arg, Some(&Type::String))?;
                if !Type::String.compatible(&typed.ty) {
                    self.error(
                        typed.loc,
                        format!(
                            "argumento incompatível em chamada de 'json.decodifica': \
                             esperado string, encontrado {}.",
                            type_name(&typed.ty)
                        ),
                    );
                    return None;
                }
                if let Some(motivo) = self
                    .motivo_sem_json(&alvo)
                    .or_else(|| self.motivo_modelo_de_fora(&alvo))
                {
                    self.error(
                        loc,
                        format!(
                            "json.decodifica não produz {}: {motivo}.",
                            type_name(&alvo)
                        ),
                    );
                    return None;
                }
                Some((
                    TypedExp {
                        loc,
                        ty: alvo.clone(),
                        kind: TypedExpKind::Call {
                            callee,
                            args: vec![typed],
                        },
                    },
                    vec![alvo],
                ))
            }
        }
    }

    /// As conferências da capability `teste` (T188) que não cabem numa
    /// assinatura: `igual`, de qualquer tipo com forma JSON (é ela que se
    /// mostra quando os dois diferem), e `confere`, com a mensagem opcional.
    fn check_teste(&mut self, loc: Loc, funcao: &str, args: &[Exp]) -> Option<(TypedExp, Vec<Type>)> {
        let typed_args = match (funcao, args) {
            ("igual", [obtido, esperado]) => {
                let obtido = self.check_exp(obtido, None)?;
                if let Some(motivo) = self.motivo_sem_json(&obtido.ty) {
                    self.error(
                        obtido.loc,
                        format!("teste.igual não compara {}: {motivo}.", type_name(&obtido.ty)),
                    );
                    return None;
                }
                let esperado = self.check_exp(esperado, Some(&obtido.ty))?;
                let esperado = Self::widen_to_option(&obtido.ty, esperado);
                if !obtido.ty.compatible(&esperado.ty) {
                    self.error(
                        esperado.loc,
                        format!(
                            "teste.igual compara dois valores do mesmo tipo: o obtido é {}, e o esperado, {}.",
                            type_name(&obtido.ty),
                            type_name(&esperado.ty)
                        ),
                    );
                    return None;
                }
                vec![obtido, esperado]
            }
            ("confere", [condicao, resto @ ..]) if resto.len() <= 1 => {
                let condicao = self.check_exp(condicao, Some(&Type::Boolean))?;
                if condicao.ty != Type::Boolean {
                    self.error(
                        condicao.loc,
                        format!("teste.confere espera uma condição boolean, e recebeu {}.", type_name(&condicao.ty)),
                    );
                    return None;
                }
                let mut typed = vec![condicao];
                if let Some(mensagem) = resto.first() {
                    let mensagem = self.check_exp(mensagem, Some(&Type::String))?;
                    if !Type::String.compatible(&mensagem.ty) {
                        self.error(
                            mensagem.loc,
                            format!("a mensagem do teste.confere é uma string, e não {}.", type_name(&mensagem.ty)),
                        );
                        return None;
                    }
                    typed.push(mensagem);
                }
                typed
            }
            _ => {
                let espera = if funcao == "igual" { "2 argumentos: teste.igual(obtido, esperado)" } else {
                    "a condição e, se quiser, a mensagem: teste.confere(condicao, \"o porquê\")"
                };
                self.error(loc, format!("'teste.{funcao}' espera {espera}."));
                return None;
            }
        };
        let callee = Callee::Module { module: crate::capabilities::TESTE.to_string(), name: funcao.to_string() };
        Some((TypedExp { loc, ty: Type::Nil, kind: TypedExpKind::Call { callee, args: typed_args } }, vec![Type::Nil]))
    }

    /// Por que `ty` não tem forma JSON, ou `None` se tem (T117).
    fn motivo_sem_json(&self, ty: &Type) -> Option<String> {
        self.motivo_sem_json_em(ty, &mut HashSet::new())
    }

    fn motivo_sem_json_em(&self, ty: &Type, vistos: &mut HashSet<String>) -> Option<String> {
        match ty {
            Type::Invalid
            | Type::Nil
            | Type::Boolean
            | Type::Integer
            | Type::Float
            | Type::Decimal
            | Type::Data
            | Type::DataHora
            | Type::String => None,
            Type::Value => Some(
                "`value` não tem forma JSON fixa; converta para um tipo concreto antes".to_string(),
            ),
            Type::Function { .. } => Some("uma função não tem forma JSON".to_string()),
            Type::Opaque { module, name, .. } => {
                Some(format!("o tipo opaco '{module}.{name}' não tem forma JSON"))
            }
            Type::Consulta { .. } => Some(
                "uma consulta não tem forma JSON; termine-a com `todos()` ou `selecionar(...)`"
                    .to_string(),
            ),
            Type::Array { elem } => self.motivo_sem_json_em(elem, vistos),
            Type::Option { base } | Type::Relacao { base } => self.motivo_sem_json_em(base, vistos),
            Type::Map { keys, values } => {
                if !matches!(**keys, Type::String | Type::Integer) {
                    return Some(format!(
                        "em JSON a chave de um map tem de ser string ou integer, e {} tem \
                         chave {}",
                        type_name(ty),
                        type_name(keys)
                    ));
                }
                self.motivo_sem_json_em(values, vistos)
            }
            Type::Record { name, .. } if crate::capabilities::record_pelo_nome(name).is_some() => {
                Some(format!("o record '{name}', de uma capability, não tem forma JSON"))
            }
            Type::Record { name, fields } => {
                if !vistos.insert(name.clone()) {
                    return None;
                }
                let completo = self.tipo_nominal_completo(name);
                let campos = match (&completo, fields.is_empty()) {
                    (Some(Type::Record { fields, .. }), true) => fields.clone(),
                    _ => fields.clone(),
                };
                campos.iter().find_map(|(campo, t)| {
                    self.motivo_sem_json_em(t, vistos)
                        .map(|m| format!("o campo '{campo}' de '{name}': {m}"))
                })
            }
            Type::Sum { name, variants } => {
                if !vistos.insert(name.clone()) {
                    return None;
                }
                let completo = self.tipo_nominal_completo(name);
                let variantes = match (&completo, variants.is_empty()) {
                    (Some(Type::Sum { variants, .. }), true) => variants.clone(),
                    _ => variants.clone(),
                };
                variantes.iter().find_map(|(variante, tipos)| {
                    tipos.iter().find_map(|t| {
                        self.motivo_sem_json_em(t, vistos)
                            .map(|m| format!("a variante '{variante}' de '{name}': {m}"))
                    })
                })
            }
        }
    }

    /// Os campos de um record. Um `Type::Record` embutido num composto pode
    /// ser o placeholder sem campos da resolução (recursão por composto:
    /// `filhos: {No}`); como o tipo é nominal, o record declarado com esse
    /// nome é a fonte da verdade.
    fn campos_do_record(&self, name: &str, fields: &[(String, Type)]) -> Vec<(String, Type)> {
        if !fields.is_empty() {
            return fields.to_vec();
        }
        match self.tipo_nominal_completo(name) {
            Some(Type::Record { fields, .. }) => fields,
            _ => Vec::new(),
        }
    }

    /// O `Type` completo de um record ou enum pelo nome, deste módulo ou de
    /// um importado.
    fn tipo_nominal_completo(&self, name: &str) -> Option<Type> {
        self.records
            .get(name)
            .or_else(|| self.enums.get(name))
            .cloned()
            .or_else(|| self.exports.values().find_map(|m| m.tipo(name).cloned()))
    }

    /// O enum de `modulo.Variante` (T174): `exp` é um módulo do programa
    /// importado, e `name` é variante de um enum que ele exporta. Dentro de
    /// um módulo, o nome da variante é único (`variant_owner`).
    fn variante_de_modulo(&self, exp: &Exp, name: &str) -> Option<String> {
        let (_, exportado) = self.modulo_do_programa(exp)?;
        let mut donos: Vec<&String> = exportado
            .enums
            .iter()
            .filter(|(_, ty)| matches!(ty, Type::Sum { variants, .. } if variants.iter().any(|(v, _)| v == name)))
            .map(|(dono, _)| dono)
            .collect();
        donos.sort();
        donos.first().map(|d| (*d).clone())
    }

    /// `exp` é o nome de um módulo do programa importado: o nome local e o
    /// que ele exporta.
    fn modulo_do_programa(&self, exp: &Exp) -> Option<(String, &ModuloExportado)> {
        let Exp::ExpVar { var, .. } = exp else {
            return None;
        };
        let Var::VarName { name: local, .. } = var.as_ref() else {
            return None;
        };
        let Some(Symbol { kind: SymbolKind::Module { name: modulo }, .. }) = self.st.find_symbol(local) else {
            return None;
        };
        Some((local.clone(), self.exports.get(modulo)?))
    }

    /// `modulo.Nome` em que o módulo do programa não tem `Nome` (nem função,
    /// nem tipo, nem variante): o que ele exporta, com as variantes.
    fn membro_que_falta(&self, exp: &Exp, name: &str) -> Option<String> {
        let (local, exportado) = self.modulo_do_programa(exp)?;
        if exportado.nomes().contains(&name) {
            return None;
        }
        let mut variantes: Vec<&str> = exportado
            .enums
            .values()
            .flat_map(|ty| match ty {
                Type::Sum { variants, .. } => variants.iter().map(|(v, _)| v.as_str()).collect(),
                _ => Vec::new(),
            })
            .collect();
        variantes.sort_unstable();
        let mensagem = erro_de_membro(exportado, &local, name);
        Some(if variantes.is_empty() {
            mensagem
        } else {
            format!("{mensagem} Variantes dos enums dele: {}.", variantes.join(", "))
        })
    }

    fn dot_base_module(&self, exp: &Exp) -> Option<String> {
        let Exp::ExpVar { var, .. } = exp else {
            return None;
        };
        let Var::VarName { name, .. } = var.as_ref() else {
            return None;
        };
        match self.st.find_symbol(name) {
            Some(Symbol {
                kind: SymbolKind::Module { .. },
                ..
            }) => Some(name.clone()),
            _ => None,
        }
    }

    /// Tipa uma chamada **crua**: devolve o `TypedExp` da chamada (cujo `ty`
    /// é o do primeiro retorno) junto da lista completa de tipos de retorno
    /// da assinatura. Quem chama decide o que fazer com os valores além do
    /// primeiro — [`Self::adjust_to_one`] em posição de expressão, descarte
    /// em posição de comando (T65).
    fn check_call(
        &mut self,
        loc: &Loc,
        callee: &Exp,
        args: &Args,
        context: Option<&Type>,
    ) -> Option<(TypedExp, Vec<Type>)> {
        // As consultas de um modelo (T150): `Produto.onde(...)`,
        // `c.todos()`. O contexto diz o record de `selecionar`.
        if let Some(consulta) = self.talvez_consulta(loc, callee, args, context) {
            return consulta;
        }
        // `p:salvar()` e `p:excluir()` (T151).
        if let Some(metodo) = self.talvez_metodo_de_registro(loc, callee, args) {
            return metodo;
        }
        // `rota("nome", args)` (T158), quando o programa não tem outro
        // `rota` à vista.
        if let (Exp::ExpVar { var, .. }, Args::ArgsFunc { args: arg_exps, .. }) = (callee, args)
            && let Var::VarName { name, loc: nome_loc } = var.as_ref()
            && name == "rota"
            && self.st.find_symbol("rota").is_none()
        {
            let typed = self.check_uso_de_rota(*nome_loc, arg_exps)?;
            return Some((typed, vec![Type::String]));
        }
        // `tarefa("nome", args)` (T178), idem.
        if let (Exp::ExpVar { var, .. }, Args::ArgsFunc { args: arg_exps, .. }) = (callee, args)
            && let Var::VarName { name, loc: nome_loc } = var.as_ref()
            && name == "tarefa"
            && self.st.find_symbol("tarefa").is_none()
        {
            let typed = self.check_uso_de_tarefa(*nome_loc, arg_exps)?;
            return Some((typed, vec![Type::Nil]));
        }
        // `t("chave", {nome = x})` (T184), idem.
        if let (Exp::ExpVar { var, .. }, Args::ArgsFunc { args: arg_exps, .. }) = (callee, args)
            && let Var::VarName { name, loc: nome_loc } = var.as_ref()
            && name == "t"
            && self.st.find_symbol("t").is_none()
        {
            let typed = self.check_uso_de_traducao(*nome_loc, arg_exps)?;
            return Some((typed, vec![Type::String]));
        }
        // As partes de um `<form acao>` de template (T163).
        if let (Exp::ExpVar { var, .. }, Args::ArgsFunc { args: arg_exps, .. }) = (callee, args)
            && let Var::VarName { name, loc: nome_loc } = var.as_ref()
            && name == "titan_formulario"
            && self.st.find_symbol("titan_formulario").is_none()
        {
            return self.check_formulario(*nome_loc, arg_exps);
        }
        // As duas formas de chamada (T72). `ArgsFunc` é `f(x)`,
        // `data.f(x)` e `df.f(x)` — quem é chamado está todo em `callee`.
        // `ArgsMethod` é `df:f(x)`: o receptor é o `callee` e o nome do
        // método vem nos argumentos, então a resolução vai direto ao braço
        // de método, sem passar por `resolve_callee`.
        // Construção de variante de `enum` (T76), antes de tudo: o parser
        // produz `ExpCall` tanto para `f(1)` quanto para `ExpInteger(1)`
        // (decisão da T75), e quem decide é a tabela de variantes. É o mesmo
        // espírito de `check_init_list`, que desambigua `{...}` por contexto
        // em vez de pedir ao parser um lookahead que ele não tem.
        if let Args::ArgsFunc { args: arg_exps, .. } = args
            && let Exp::ExpVar { var, .. } = callee
            && let Var::VarName { name, .. } = var.as_ref()
            && let Some(enum_name) = self.variant_owner.get(name).cloned()
        {
            let typed = self.check_variant_construction(*loc, &enum_name, name, arg_exps)?;
            let ty = typed.ty.clone();
            return Some((typed, vec![ty]));
        }
        // `modulo.Variante(...)` (T174), com payload.
        if let Args::ArgsFunc { args: arg_exps, .. } = args
            && let Exp::ExpVar { var, .. } = callee
            && let Var::VarDot { exp: base, name, .. } = var.as_ref()
            && let Some(enum_name) = self.variante_de_modulo(base, name)
        {
            let typed = self.check_variant_construction(*loc, &enum_name, name, arg_exps)?;
            let ty = typed.ty.clone();
            return Some((typed, vec![ty]));
        }

        let (callee, name, params, rettypes, arg_exps) = match args {
            Args::ArgsFunc { args: arg_exps, .. } => {
                let (callee, name, params, rettypes) = self.resolve_callee(loc, callee)?;
                (callee, name, params, rettypes, arg_exps)
            }
            Args::ArgsMethod {
                method,
                args: arg_exps,
                ..
            } => {
                let (callee, name, params, rettypes) =
                    self.resolve_method_callee(loc, callee, method, None)?;
                (callee, name, params, rettypes, arg_exps)
            }
        };

        // T185: o provedor escrito no código está no titan.toml?
        if let Callee::Module { module, name } = &callee
            && (module.as_str(), name.as_str()) == ("oidc", "inicia")
            && let Some(Exp::ExpString { loc, value }) = arg_exps.first()
        {
            self.provedores_usados.push((*loc, value.clone()));
        }

        // T184: antes do programa não há requisição, e o idioma seria sempre
        // o pt-BR.
        if self.em_inicializador
            && let Callee::Module { module, name } = &callee
            && (module == "formata" || module == "idioma")
        {
            self.congela_o_idioma(*loc, &format!("{module}.{name}"));
            return None;
        }

        // `json.codifica(x)` e `json.decodifica(s)` (T117) são genéricas:
        // não passam pela conferência por assinatura.
        if let Callee::Module {
            module,
            name: funcao,
        } = &callee
            && module == "json"
        {
            let funcao = funcao.clone();
            return self.check_json(*loc, &funcao, arg_exps, None);
        }
        // `teste.igual(a, b)` e `teste.confere(c[, mensagem])` (T188).
        if let Callee::Module { module, name: funcao } = &callee
            && module == crate::capabilities::TESTE
            && matches!(funcao.as_str(), "igual" | "confere")
        {
            let funcao = funcao.clone();
            return self.check_teste(*loc, &funcao, arg_exps);
        }

        let mut typed_args = Vec::with_capacity(arg_exps.len());
        let mut ok = true;
        for (i, arg) in arg_exps.iter().enumerate() {
            match self.check_exp(arg, params.get(i)) {
                Some(typed) => typed_args.push(typed),
                None => ok = false,
            }
        }
        if !ok {
            return None;
        }

        // Duplo empréstimo mutável (T29): passar a mesma variável composta
        // duas vezes na mesma chamada (`f(xs, xs)`) geraria `cannot borrow
        // as mutable more than once` no Rust gerado — rejeitado aqui com
        // mensagem em português em vez de deixar o `rustc` recusar. Também
        // marca cada raiz composta como usada mutavelmente (mesmo
        // espírito de `check_assign`): passar um array/map/record a uma
        // função é uso mutável sob `&mut`.
        let mut seen_composite_roots: Vec<String> = Vec::new();
        // O receptor de um método de record (T115) também sai por `&mut`:
        // `p.combina(p)` é o mesmo empréstimo duplo de `f(p, p)`.
        if let Callee::RecordMethod { recv, .. } = &callee
            && let Some(raiz) = raiz_tipada(recv)
        {
            seen_composite_roots.push(raiz);
        }
        for (arg_exp, typed_arg) in arg_exps.iter().zip(&typed_args) {
            if !is_composite(&typed_arg.ty) {
                continue;
            }
            let Exp::ExpVar { var, .. } = arg_exp else {
                continue;
            };
            let Some(root_name) = root_var_name(var) else {
                continue;
            };
            if seen_composite_roots.contains(&root_name) {
                self.error(
                    typed_arg.loc,
                    format!(
                        "não é possível passar '{root_name}' duas vezes na mesma chamada: \
                         empréstimo mutável duplicado."
                    ),
                );
                return None;
            }
            if let Some(Symbol {
                kind: SymbolKind::Local { decl_id },
                ..
            }) = self.st.find_symbol(&root_name)
            {
                self.assigned.insert(*decl_id);
            }
            seen_composite_roots.push(root_name);
        }

        if typed_args.len() != params.len() {
            self.error(
                *loc,
                format!(
                    "'{name}' espera {} argumento(s), mas recebeu {}.",
                    params.len(),
                    typed_args.len()
                ),
            );
            return None;
        }

        // `f(10)` com `f(x: integer?)` (T68): a injeção `T → T?` vale no
        // argumento como vale na declaração — o tipo do destino está
        // escrito, é o do parâmetro.
        let typed_args: Vec<TypedExp> = typed_args
            .into_iter()
            .zip(&params)
            .map(|(arg, expected)| Self::widen_to_option(expected, arg))
            .collect();

        for (arg, expected) in typed_args.iter().zip(&params) {
            if !expected.compatible(&arg.ty) {
                if self.reject_option_where_base_expected(expected, arg) {
                    return None;
                }
                self.error(
                    arg.loc,
                    format!(
                        "argumento incompatível em chamada de '{name}': esperado {}, encontrado {}.",
                        type_name(expected),
                        type_name(&arg.ty)
                    ),
                );
                return None;
            }
        }

        // `rettypes[0]` sempre existe porque toda assinatura coletada tem ao
        // menos um tipo de retorno (`TypeNil` quando omitido). Com N>1
        // retornos (T65) o tipo da chamada crua é o do primeiro valor.
        let ty = rettypes.first().cloned().unwrap_or(Type::Nil);

        Some((
            TypedExp {
                loc: *loc,
                ty,
                kind: TypedExpKind::Call {
                    callee,
                    args: typed_args,
                },
            },
            rettypes,
        ))
    }

    // ---- `match` (T76) -------------------------------------------------

    /// Tipa o escrutinado de um `match` e exige que ele seja um tipo soma.
    ///
    /// Não há `match` sobre inteiro nem sobre string nesta fase: o `match`
    /// existe para desmontar um `enum`, e um `if`/`elseif` já cobre o resto
    /// — aceitar outros tipos aqui exigiria um segundo conceito de
    /// exaustividade (intervalos, literais) que nada mais usa.
    fn check_match_scrutinee(&mut self, exp: &Exp) -> Option<TypedExp> {
        let typed = self.check_exp(exp, None)?;
        // `match x with` com `x: Exp?` (T68): o mesmo erro de "usar sem
        // testar" que a indexação e a condição dão, e não "precisa ser um
        // enum, encontrado Exp?".
        if self.reject_option(&typed) {
            return None;
        }
        if !matches!(typed.ty, Type::Sum { .. }) {
            self.error(
                typed.loc,
                format!(
                    "`match` só funciona sobre um `enum`, encontrado {}.",
                    type_name(&typed.ty)
                ),
            );
            return None;
        }
        Some(typed)
    }

    /// A declaração do `enum` de nome `nome` — a deste módulo, ou a de um
    /// módulo importado (T82).
    ///
    /// `self.enums` só tem os `enum` declarados **aqui**; um
    /// `match c with ... end` sobre um `c: tipos.Cor` precisa das variantes
    /// que estão do outro lado da fronteira. Sem o segundo olhar, o `match`
    /// de um enum importado desistia em silêncio — os nomes ligados pelos
    /// braços jamais eram declarados, e o erro que o usuário via era um
    /// "'n' não foi declarado" na linha seguinte, longe da causa.
    ///
    /// A busca nos exports não escolhe entre módulos homônimos: enums de
    /// dois módulos com o mesmo nome são o limite nominal que o checker
    /// (T81) já registrou, e fechá-lo exige o módulo de origem dentro do
    /// próprio `Type`. Aqui o `Type::Sum` já veio do escrutinado, então o
    /// pior caso é ler as variantes do enum errado — o mesmo que
    /// `Type::equals` já fazia.
    fn enum_declarado(&self, nome: &str) -> Option<Type> {
        if let Some(ty) = self.enums.get(nome) {
            return Some(ty.clone());
        }
        self.exports
            .values()
            .find_map(|exportado| exportado.enums.get(nome))
            .cloned()
    }

    /// Resolve um padrão de braço contra a declaração do `enum` escrutinado
    /// (T76), devolvendo o padrão tipado e os nomes que ele liga.
    ///
    /// Os três erros que um padrão pode ter — variante inexistente, variante
    /// de outro enum e aridade errada — saem **distintos**, porque levam a
    /// correções distintas: escrever outro nome, trocar o escrutinado, ou
    /// acertar a lista de campos.
    #[allow(clippy::type_complexity)]
    fn resolve_pattern(
        &mut self,
        enum_name: &str,
        pattern: &ast::Pattern,
    ) -> Option<(TypedPattern, Vec<(String, Type, Loc)>)> {
        let ast::Pattern::Variant { loc, name, fields } = pattern else {
            let ast::Pattern::Wildcard { loc } = pattern else {
                unreachable!("`ast::Pattern` só tem duas formas")
            };
            return Some((TypedPattern::Wildcard { loc: *loc }, Vec::new()));
        };

        let Some(Type::Sum { variants, .. }) = self.enum_declarado(enum_name) else {
            return None;
        };
        let Some((_, field_types)) = variants.iter().find(|(n, _)| n == name) else {
            // A variante existe, mas em outro enum: dizer *qual* poupa a
            // caçada, e o conserto é quase sempre o escrutinado, não o nome.
            if let Some(dono) = self.variant_owner.get(name) {
                self.error(
                    *loc,
                    format!("'{name}' é uma variante do enum '{dono}', não de '{enum_name}'."),
                );
            } else {
                self.error(
                    *loc,
                    format!("o enum '{enum_name}' não tem variante '{name}'."),
                );
            }
            return None;
        };

        if fields.len() != field_types.len() {
            self.error(
                *loc,
                match field_types.len() {
                    0 => format!(
                        "a variante '{name}' não tem campos: escreva '{name}', sem parênteses."
                    ),
                    n => format!(
                        "a variante '{name}' tem {n} campo(s), mas o padrão liga {}.",
                        fields.len()
                    ),
                },
            );
            return None;
        }

        let mut bindings = Vec::with_capacity(fields.len());
        let mut typed_fields = Vec::with_capacity(fields.len());
        let mut seen = HashSet::new();
        for (decl, ty) in fields.iter().zip(field_types) {
            if !seen.insert(decl.name.clone()) {
                self.error(
                    decl.loc,
                    format!("o nome '{}' é ligado duas vezes neste padrão.", decl.name),
                );
                return None;
            }
            typed_fields.push((decl.name.clone(), ty.clone()));
            bindings.push((decl.name.clone(), ty.clone(), decl.loc));
        }

        Some((
            TypedPattern::Variant {
                loc: *loc,
                enum_name: enum_name.to_string(),
                name: name.clone(),
                fields: typed_fields,
            },
            bindings,
        ))
    }

    /// A garantia que dá nome à tarefa (decisão técnica 7 do PRD.md): todo
    /// `match` cobre todas as variantes do `enum`, e quando não cobre, a
    /// mensagem diz **quais** faltam — em português, sobre o código que o
    /// usuário escreveu, e não em inglês sobre o Rust gerado.
    ///
    /// Devolve `false` se algum erro foi reportado. Percorre os braços na
    /// ordem escrita porque é ela que decide o que é duplicado e o que é
    /// inalcançável: um braço só é redundante em relação ao que veio
    /// **antes** dele.
    fn check_exhaustiveness<T>(
        &mut self,
        loc: Loc,
        enum_name: &str,
        arms: &[ast::MatchArm<T>],
    ) -> bool {
        let Some(Type::Sum { variants, .. }) = self.enum_declarado(enum_name) else {
            return false;
        };

        let mut ok = true;
        let mut cobertas: Vec<String> = Vec::new();
        let mut curinga: Option<Loc> = None;

        for arm in arms {
            match &arm.pattern {
                ast::Pattern::Variant { loc, name, .. } => {
                    // Um braço depois do `_` nunca é alcançado — e, ao
                    // contrário do `_` redundante, isto é erro: o usuário
                    // escreveu um caso que o programa jamais executa.
                    if let Some(curinga_loc) = curinga {
                        self.error(
                            *loc,
                            format!(
                                "o braço '{name}' vem depois do braço curinga `_` \
                                 (linha {}) e nunca é alcançado.",
                                curinga_loc.line
                            ),
                        );
                        ok = false;
                        continue;
                    }
                    if cobertas.contains(name) {
                        self.error(*loc, format!("a variante '{name}' já tem um braço."));
                        ok = false;
                        continue;
                    }
                    // Variante inexistente já saiu por `resolve_pattern`, com
                    // a mensagem que distingue "não existe" de "é de outro
                    // enum"; aqui ela só não conta como cobertura.
                    if variants.iter().any(|(n, _)| n == name) {
                        cobertas.push(name.clone());
                    }
                }
                ast::Pattern::Wildcard { loc } => {
                    if let Some(anterior) = curinga {
                        self.error(
                            *loc,
                            format!(
                                "este `match` já tem um braço curinga `_` (linha {}).",
                                anterior.line
                            ),
                        );
                        ok = false;
                        continue;
                    }
                    curinga = Some(*loc);
                }
            }
        }

        let faltando: Vec<&str> = variants
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| !cobertas.iter().any(|c| c == n))
            .collect();

        match curinga {
            // `_` inalcançável (todas as variantes já cobertas antes dele) é
            // **aviso**, não erro: o código está correto, e vira código
            // morto se o `enum` não mudar — mas ele pode mudar, e então o
            // `_` é justamente o que se quer. Aviso, e não erro, é o que o
            // PRD.md fixa.
            Some(curinga_loc) if faltando.is_empty() => {
                self.warning(
                    curinga_loc,
                    format!(
                        "o braço curinga `_` nunca é alcançado: todas as variantes \
                         de '{enum_name}' já têm braço."
                    ),
                );
            }
            Some(_) => {}
            None if !faltando.is_empty() => {
                self.error(
                    loc,
                    format!(
                        "`match` não cobre todas as variantes de '{enum_name}': \
                         falta(m) {}. Acrescente um braço para cada uma, ou um `_`.",
                        faltando.join(", ")
                    ),
                );
                ok = false;
            }
            None => {}
        }

        ok
    }

    /// `match` como expressão (T76): o comando inteiro, mais a exigência de
    /// um tipo comum.
    ///
    /// O tipo do `match` é o do **primeiro** braço que tipou, e os demais
    /// são conferidos contra ele. O `context` — o tipo que o destino
    /// declara, quando há um — é passado a cada corpo, o que faz
    /// `local x: integer? = match ... with ... end` funcionar pela mesma
    /// injeção `T → T?` de qualquer outro valor.
    fn check_match_exp(
        &mut self,
        loc: Loc,
        exp: &Exp,
        arms: &[ast::MatchArm<Exp>],
        context: Option<&Type>,
    ) -> Option<TypedExp> {
        let scrutinee = self.check_match_scrutinee(exp)?;
        let Type::Sum {
            name: enum_name, ..
        } = scrutinee.ty.clone()
        else {
            unreachable!("`check_match_scrutinee` só devolve `Type::Sum`")
        };

        let mut typed_arms: Vec<TypedMatchArm<TypedExp>> = Vec::with_capacity(arms.len());
        let mut ok = true;
        for arm in arms {
            let Some((pattern, bindings)) = self.resolve_pattern(&enum_name, &arm.pattern) else {
                ok = false;
                continue;
            };
            self.st.open_block();
            for (name, ty, loc) in &bindings {
                self.st
                    .add_symbol(name, ty.clone(), SymbolKind::Param, *loc);
                self.record_use(*loc, *loc, name, ty);
            }
            let body = self.check_exp(&arm.body, context);
            self.close_scope(arm.loc);
            match body {
                Some(body) => typed_arms.push(TypedMatchArm {
                    loc: arm.loc,
                    pattern,
                    body,
                }),
                None => ok = false,
            }
        }

        if !self.check_exhaustiveness(loc, &enum_name, arms) {
            ok = false;
        }
        if !ok {
            return None;
        }

        // Todos os braços com o mesmo tipo. O primeiro braço fixa o tipo
        // porque é o que a leitura de cima para baixo sugere — e citar os
        // dois tipos e a linha do primeiro braço é o que torna a correção
        // óbvia sem o usuário ter de contar braços.
        let Some(primeiro) = typed_arms.first() else {
            // O parser já exige ao menos um braço (T75); se todos falharam
            // ao tipar, o `ok` acima já devolveu.
            self.error(loc, "um `match` precisa de ao menos um braço.");
            return None;
        };
        let ty = primeiro.body.ty.clone();
        let primeiro_loc = primeiro.loc;
        for arm in &typed_arms[1..] {
            if !ty.compatible(&arm.body.ty) {
                self.error(
                    arm.body.loc,
                    format!(
                        "os braços do `match` têm tipos diferentes: o braço da linha {} \
                         produz {}, e este produz {}.",
                        primeiro_loc.line,
                        type_name(&ty),
                        type_name(&arm.body.ty)
                    ),
                );
                return None;
            }
        }

        Some(TypedExp {
            loc,
            ty,
            kind: TypedExpKind::Match {
                exp: Box::new(scrutinee),
                arms: typed_arms,
            },
        })
    }

    /// Construção de variante de `enum` (T76): `ExpInteger(42)`, ou
    /// `ExpNil` sem payload.
    ///
    /// Chamada dos dois lugares onde a forma escrita pode ser uma
    /// construção — `check_call` (com payload, que o parser viu como
    /// `ExpCall`) e `check_var` (sem payload, um nome nu) —, para que a
    /// aridade e os tipos dos campos sejam conferidos por **um** código só.
    fn check_variant_construction(
        &mut self,
        loc: Loc,
        enum_name: &str,
        variant: &str,
        args: &[Exp],
    ) -> Option<TypedExp> {
        // O enum deste módulo ou, com `modulo.Variante` (T174), o de um
        // importado.
        let Some(enum_ty @ Type::Sum { .. }) = self.enum_declarado(enum_name) else {
            // `variant_owner` só aponta para enum aceito; se ele sumiu, o
            // erro que o tirou de lá já foi reportado.
            return None;
        };
        let Type::Sum { variants, .. } = &enum_ty else {
            unreachable!("conferido acima")
        };
        let (_, fields) = variants.iter().find(|(n, _)| n == variant)?;
        let fields = fields.clone();

        if args.len() != fields.len() {
            self.error(
                loc,
                match fields.len() {
                    0 => format!(
                        "a variante '{variant}' do enum '{enum_name}' não tem campos: \
                         escreva '{variant}', sem parênteses."
                    ),
                    n => format!(
                        "a variante '{variant}' do enum '{enum_name}' tem {n} campo(s), \
                         mas recebeu {}.",
                        args.len()
                    ),
                },
            );
            return None;
        }

        let mut typed_args = Vec::with_capacity(args.len());
        for (arg, expected) in args.iter().zip(&fields) {
            // O tipo do campo é o contexto, como o do parâmetro numa
            // chamada: é ele que desambigua um `{...}` passado a
            // `No({1, 2})`.
            let typed = self.check_exp(arg, Some(expected))?;
            // `T → T?` (T68) vale no campo como vale no argumento: o tipo do
            // destino está escrito na declaração da variante.
            typed_args.push(Self::widen_to_option(expected, typed));
        }
        for (arg, expected) in typed_args.iter().zip(&fields) {
            if !expected.compatible(&arg.ty) {
                if self.reject_option_where_base_expected(expected, arg) {
                    return None;
                }
                self.error(
                    arg.loc,
                    format!(
                        "campo incompatível na construção de '{variant}': esperado {}, encontrado {}.",
                        type_name(expected),
                        type_name(&arg.ty)
                    ),
                );
                return None;
            }
        }

        // Go-to-definition (T49) sobre a construção salta para o `enum`, que
        // é onde a variante está escrita.
        if let Some(onde) = self.onde_do_tipo(enum_name) {
            self.registra_uso(loc, onde, variant, type_name(&enum_ty));
        }

        Some(TypedExp {
            loc,
            ty: enum_ty.clone(),
            kind: TypedExpKind::VariantLit {
                enum_name: enum_name.to_string(),
                variant: variant.to_string(),
                args: typed_args,
            },
        })
    }

    /// `ExpExtra` (T65): o `index`-ésimo (base 0) valor de retorno de uma
    /// chamada. Só faz sentido sobre uma chamada, e o índice precisa existir
    /// na assinatura.
    fn check_extra(&mut self, loc: Loc, exp: &Exp, index: usize) -> Option<TypedExp> {
        let Exp::ExpCall {
            loc: call_loc,
            exp,
            args,
        } = exp
        else {
            self.error(
                loc,
                "só uma chamada de função produz valores de retorno extras.",
            );
            return None;
        };
        // Chamada crua, sem passar por `adjust_to_one` — é justamente a
        // aridade completa que interessa aqui.
        let (inner, rettypes) = self.check_call(call_loc, exp, args, None)?;
        let Some(ty) = rettypes.get(index).cloned() else {
            self.error(
                loc,
                format!(
                    "a chamada produz {} valor(es) de retorno, mas foi pedido o {}º.",
                    rettypes.len(),
                    index + 1
                ),
            );
            return None;
        };
        Some(TypedExp {
            loc,
            ty,
            kind: TypedExpKind::Extra {
                exp: Box::new(inner),
                index,
            },
        })
    }

    /// Envolve uma chamada com N>1 retornos num `Adjust` — posição escalar
    /// fica com o primeiro valor (T65). Uma chamada de retorno único passa
    /// intacta, e o caso comum do programa continua exatamente como era.
    fn adjust_to_one(&self, call: TypedExp, rettypes: &[Type]) -> TypedExp {
        if rettypes.len() <= 1 {
            return call;
        }
        TypedExp {
            loc: call.loc,
            ty: call.ty.clone(),
            kind: TypedExpKind::Adjust(Box::new(call)),
        }
    }
}

/// Fix-up de mutabilidade (decisão 6 da Fase 1): percorre o corpo tipado da
/// função marcando `mutable = true` nas declarações cujo `decl_id` recebeu
/// alguma atribuição. Shadowing é respeitado naturalmente — o id registrado
/// veio do símbolo resolvido na pilha de escopos.
fn fixup_mutability(stat: &mut TypedStat, assigned: &HashSet<DeclId>) {
    match stat {
        TypedStat::Block { stats, .. } => {
            for s in stats {
                fixup_mutability(s, assigned);
            }
        }
        TypedStat::Decl {
            decl_id, mutable, ..
        } => {
            *mutable = assigned.contains(decl_id);
        }
        // T67: **todos** os alvos da declaração múltipla são marcados, não
        // só o primeiro — `local a, b = f()` seguido de `a = 1` precisa
        // sair com `a` mutável e `b` não.
        TypedStat::DeclMulti { targets, .. } => {
            for target in targets {
                target.mutable = assigned.contains(&target.decl_id);
            }
        }
        TypedStat::If {
            thens, elsestat, ..
        } => {
            for then in thens {
                fixup_mutability(&mut then.block, assigned);
            }
            if let Some(stat) = elsestat {
                fixup_mutability(stat, assigned);
            }
        }
        TypedStat::While { block, .. }
        | TypedStat::Repeat { block, .. }
        | TypedStat::For { block, .. }
        | TypedStat::ForIn { block, .. } => {
            fixup_mutability(block, assigned);
        }
        // `match` (T76): o corpo de cada braço é um bloco como o de um
        // ramo do `if`, e declara locais como qualquer outro. Os campos
        // ligados pelo padrão não passam por aqui — não são `Decl`, e o
        // codegen não lhes emite `let mut`.
        TypedStat::Match { arms, .. } => {
            for arm in arms {
                fixup_mutability(&mut arm.body, assigned);
            }
        }
        TypedStat::Call { .. }
        | TypedStat::Return { .. }
        | TypedStat::Assign { .. }
        | TypedStat::AssignMulti { .. }
        | TypedStat::Break { .. }
        | TypedStat::Continue { .. } => {}
    }
}

/// `true` para os tipos que participam da aritmética e da coerção int→float.
fn is_numeric(ty: &Type) -> bool {
    matches!(ty, Type::Integer | Type::Float)
}

/// Os nomes de tipo da linguagem que não são palavra reservada (T146): um
/// record ou enum com um deles esconderia o tipo.
const TIPOS_DA_LINGUAGEM: &[&str] = &["decimal", "data", "data_hora"];

fn nome_de_tipo_da_linguagem(nome: &str, declaracao: &str) -> String {
    format!("'{nome}' é o nome de um tipo da linguagem; escolha outro nome de {declaracao}.")
}

/// O lugar espera um `decimal` (ou `decimal?`): um literal ali é decimal.
fn espera_decimal(context: Option<&Type>) -> bool {
    match context {
        Some(Type::Decimal) => true,
        Some(Type::Option { base }) => **base == Type::Decimal,
        _ => false,
    }
}

/// `1`, `2.5` ou `-2.5`, como escritos no fonte.
fn eh_literal_numerico(exp: &Exp) -> bool {
    match exp {
        Exp::ExpInteger { .. } | Exp::ExpFloat { .. } => true,
        Exp::ExpUnop { op, exp, .. } => op == "-" && eh_literal_numerico(exp),
        _ => false,
    }
}

/// O lugar espera `data` ou `data_hora` (ou o opcional): uma string ali é
/// um literal de data (T147).
fn espera_data(context: Option<&Type>) -> Option<Type> {
    match context {
        Some(t @ (Type::Data | Type::DataHora)) => Some(t.clone()),
        Some(Type::Option { base }) if matches!(**base, Type::Data | Type::DataHora) => {
            Some((**base).clone())
        }
        _ => None,
    }
}

/// O primeiro tipo sem braço no `value` que aparece em `ty`, mesmo dentro de
/// composto: `decimal` (T146), `data` e `data_hora` (T147).
fn tipo_sem_value(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Decimal => Some("decimal"),
        Type::Data => Some("data"),
        Type::DataHora => Some("data_hora"),
        Type::Array { elem } => tipo_sem_value(elem),
        Type::Map { keys, values } => tipo_sem_value(keys).or_else(|| tipo_sem_value(values)),
        Type::Option { base } => tipo_sem_value(base),
        Type::Record { fields, .. } => fields.iter().find_map(|(_, t)| tipo_sem_value(t)),
        _ => None,
    }
}

/// `true` para os tipos passados por `&mut` no Rust gerado (T29): um
/// parâmetro composto aceita `xs[i] = v`, e passá-lo a outra função é uso
/// mutável (`check_call` insere seu `DeclId` em `assigned`). Consulta apenas
/// o tipo, sem inflar `SymbolKind` com mais uma variante. `Opaque` entra na
/// T40: o receptor de `df.soma(...)` é `&mut` pelo mesmo motivo.
/// O nome testado por `nome ~= nil` (ou `nil ~= nome`) — o gatilho do
/// estreitamento de fluxo da T68.
///
/// Reconhece **só** a variável nua, nas duas ordens. `p.campo ~= nil` e
/// `xs[i] ~= nil` ficam de fora de propósito: estreitar um lugar exigiria
/// provar que nada entre o teste e o uso o reescreveu, e não há nada no
/// checker que prove isso hoje. `==` também fica de fora: ele estreitaria o
/// ramo `else`, e este método só responde pelo ramo `then`.
fn presence_test_name(exp: &Exp) -> Option<String> {
    let Exp::ExpBinop { lhs, op, rhs, .. } = exp else {
        return None;
    };
    if op != "~=" {
        return None;
    }
    match (lhs.as_ref(), rhs.as_ref()) {
        (Exp::ExpVar { var, .. }, Exp::ExpNil { .. })
        | (Exp::ExpNil { .. }, Exp::ExpVar { var, .. }) => match var.as_ref() {
            Var::VarName { name, .. } => Some(name.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn is_composite(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Array { .. } | Type::Map { .. } | Type::Record { .. } | Type::Opaque { .. }
    )
}

/// Nome do primeiro tipo soma que `ty` alcança — nele mesmo ou dentro de um
/// composto/opcional —, ou `None` se não alcança nenhum (T77).
///
/// Existe por causa de uma assimetria só: `value` (`titan_runtime::Value`)
/// tem um braço por forma de valor do Titan, e nenhum para `enum` do usuário,
/// então `check_cast` recusa a subida — e precisa recusá-la também para
/// `{Cor}` e para o record com um campo `Cor`, que `emit_to_value` converteria
/// elemento a elemento até chegar ao mesmo lugar sem braço.
///
/// Um `Sum` aninhado chega como placeholder de variantes vazias
/// (`collect_enum_names`), então a busca **não** entra nas variantes: um
/// `enum` que carrega outro `enum` já é recusado pelo primeiro que aparece, e
/// descer pelas variantes só acharia o mesmo tipo soma outra vez.
fn tipo_soma_alcancado(ty: &Type) -> Option<&str> {
    match ty {
        Type::Sum { name, .. } => Some(name),
        Type::Array { elem } => tipo_soma_alcancado(elem),
        Type::Map { keys, values } => {
            tipo_soma_alcancado(keys).or_else(|| tipo_soma_alcancado(values))
        }
        Type::Option { base } => tipo_soma_alcancado(base),
        Type::Record { fields, .. } => fields.iter().find_map(|(_, fty)| tipo_soma_alcancado(fty)),
        _ => None,
    }
}

/// Preenche o placeholder `Type::Opaque` vazio de `CapabilityFn::rettype`
/// (`capabilities.rs`, T39: uma declaração `const` não constrói `String`
/// não-vazia) com o `module` real da chamada — `name`/`rust_path` vêm do
/// tipo opaco correspondente na mesma capability. Tipos não-opacos (`Float`
/// em `soma`, por exemplo) passam adiante sem mudança.
/// Mensagem para um nome que um módulo de usuário não oferece (T81).
///
/// Uma `local function` ganha mensagem **própria**, e não o "não tem função
/// 'f'" genérico: o nome existe, está escrito no outro arquivo e o usuário
/// acabou de lê-lo ali — mandá-lo procurar um erro de digitação seria mandar
/// procurar o que não há. A regra de visibilidade é o que ele precisa ler, e
/// é ela que a mensagem diz.
///
/// `local_name` é o nome que o programa escreveu à esquerda do ponto (o
/// alias da T72, quando há um), porque é o que ele vê no próprio arquivo.
fn erro_de_membro(exportado: &ModuloExportado, local_name: &str, name: &str) -> String {
    if exportado.locais.contains(name) {
        return format!(
            "'{name}' é uma `local function` do módulo '{local_name}': \
             funções locais não são exportadas, remova o `local` na \
             declaração para poder chamá-la de fora."
        );
    }
    let nomes = exportado.nomes();
    if nomes.is_empty() {
        return format!("o módulo '{local_name}' não exporta nada, e não tem '{name}'.");
    }
    format!(
        "o módulo '{local_name}' não tem '{name}'; exporta: {}.",
        nomes.join(", ")
    )
}

fn requalify_rettype(rettype: &Type, module: &str) -> Type {
    let Type::Opaque { name, rust_path, .. } = rettype else {
        return rettype.clone();
    };
    // T176: já completo, é o tipo de outra capability
    // (`arquivos.serve(...): web.Resposta`).
    if !rust_path.is_empty() {
        return rettype.clone();
    }
    let capability =
        crate::capabilities::lookup_module(module).expect("módulo já resolvido pelo chamador");
    let opaque = capability
        .find_opaque(name)
        .or_else(|| capability.opaque_types.first())
        .expect("capability com rettype opaco precisa expor ao menos um tipo opaco");
    Type::Opaque {
        module: module.to_string(),
        name: opaque.titan_name.to_string(),
        rust_path: opaque.rust_path.to_string(),
    }
}

/// Por que um tipo não cabe numa variável de módulo (T126), ou `None` se
/// cabe. O estado do programa é copiado antes de cada requisição que o usa
/// (para voltar atrás se ela falhar, F2), e um tipo opaco (um `DataFrame`)
/// nem sempre tem cópia; função não é valor nesta fase (D7).
fn fora_do_estado(ty: &Type) -> Option<String> {
    match ty {
        Type::Function { .. } => Some("uma função".to_string()),
        Type::Opaque { .. } => Some(format!("um {} (tipo opaco)", type_name(ty))),
        Type::Array { elem } | Type::Option { base: elem } => fora_do_estado(elem),
        Type::Map { keys, values } => fora_do_estado(keys).or_else(|| fora_do_estado(values)),
        _ => None,
    }
}

/// A variável na raiz de uma expressão-lugar já tipada — `p` em
/// `p.itens[1]`. `None` quando a expressão não nasce de um nome (uma
/// chamada, um literal): aí o `&mut` recai sobre um temporário (T115).
fn raiz_tipada(exp: &TypedExp) -> Option<String> {
    match &exp.kind {
        TypedExpKind::Var(nome) | TypedExpKind::ModVar(nome) => Some(nome.clone()),
        TypedExpKind::Field { base, .. } | TypedExpKind::Index { base, .. } => raiz_tipada(base),
        TypedExpKind::LeRelacao { exp, .. } => raiz_tipada(exp),
        _ => None,
    }
}

/// Desce a cadeia de `VarBracket`/`VarDot` (`v[i]`, `p.campo`,
/// `m[i].campo[j]`) até achar o `VarName` raiz — usado por `check_assign`
/// para descobrir qual variável-raiz uma atribuição indexada/de campo
/// alcança (T29, decisão de mutabilidade composta: `v[i]=x` e `p.campo=x`
/// marcam a variável-raiz como mutável, cobrindo aninhamento).
fn root_var_name(var: &Var) -> Option<String> {
    match var {
        Var::VarName { name, .. } => Some(name.clone()),
        Var::VarBracket { exp1, .. } => root_exp_var_name(exp1),
        Var::VarDot { exp, .. } => root_exp_var_name(exp),
    }
}

fn root_exp_var_name(exp: &Exp) -> Option<String> {
    match exp {
        Exp::ExpVar { var, .. } => root_var_name(var),
        _ => None,
    }
}

/// Acumula em `ofensas` cada `Loc` do bloco em que `container` é mutado
/// (T71) — ver [`Checker::reject_mutacao_durante_iteracao`], onde a política
/// está explicada; aqui está só a travessia.
///
/// A travessia é a da AST inteira, laços aninhados inclusive: `for x in v do
/// for y in w do v[1] = 0 end end` muta `v` durante a iteração de `v`
/// exatamente como se estivesse um nível acima.
fn coleta_mutacoes(stat: &Stat, container: &str, ofensas: &mut Vec<Loc>) {
    match stat {
        Stat::StatBlock { stats, .. } => {
            for stat in stats {
                coleta_mutacoes(stat, container, ofensas);
            }
        }
        Stat::StatWhile {
            condition, block, ..
        } => {
            coleta_mutacoes_exp(condition, container, ofensas);
            coleta_mutacoes(block, container, ofensas);
        }
        Stat::StatRepeat {
            block, condition, ..
        } => {
            coleta_mutacoes(block, container, ofensas);
            coleta_mutacoes_exp(condition, container, ofensas);
        }
        Stat::StatIf {
            thens, elsestat, ..
        } => {
            for then in thens {
                coleta_mutacoes_exp(&then.condition, container, ofensas);
                coleta_mutacoes(&then.block, container, ofensas);
            }
            if let Some(elsestat) = elsestat {
                coleta_mutacoes(elsestat, container, ofensas);
            }
        }
        Stat::StatFor {
            start,
            finish,
            inc,
            block,
            ..
        } => {
            coleta_mutacoes_exp(start, container, ofensas);
            coleta_mutacoes_exp(finish, container, ofensas);
            if let Some(inc) = inc {
                coleta_mutacoes_exp(inc, container, ofensas);
            }
            coleta_mutacoes(block, container, ofensas);
        }
        Stat::StatForIn { exp, block, .. } => {
            coleta_mutacoes_exp(exp, container, ofensas);
            coleta_mutacoes(block, container, ofensas);
        }
        Stat::StatAssign { vars, exps, .. } => {
            for var in vars {
                if root_var_name(var).as_deref() == Some(container) {
                    ofensas.push(var_loc(var));
                }
            }
            for exp in exps {
                coleta_mutacoes_exp(exp, container, ofensas);
            }
        }
        // `local v = ...` dentro do corpo: o nome passa a designar outra
        // coisa, mas a varredura é anterior à tipagem e não tem escopo — o
        // conservadorismo é declarado em `reject_mutacao_durante_iteracao`.
        // O que interessa aqui são os **valores**, que podem conter chamadas.
        Stat::StatDecl { exps, .. } => {
            for exp in exps {
                coleta_mutacoes_exp(exp, container, ofensas);
            }
        }
        Stat::StatCall { callexp, .. } => coleta_mutacoes_exp(callexp, container, ofensas),
        Stat::StatReturn { exps, .. } => {
            for exp in exps {
                coleta_mutacoes_exp(exp, container, ofensas);
            }
        }
        Stat::StatBreak { .. } | Stat::StatContinue { .. } => {}
        // `match` (T75): o escrutinado e o bloco de cada braço são código
        // como qualquer outro, e podem muito bem mutar o container.
        Stat::StatMatch { exp, arms, .. } => {
            coleta_mutacoes_exp(exp, container, ofensas);
            for arm in arms {
                coleta_mutacoes(&arm.body, container, ofensas);
            }
        }
    }
}

/// A metade de [`coleta_mutacoes`] que percorre expressões. Só uma forma de
/// expressão muta um composto: passá-lo como argumento, porque o codegen
/// emite `&mut` no call site (ADR 0007). Ler `v[i]` não muta nada.
fn coleta_mutacoes_exp(exp: &Exp, container: &str, ofensas: &mut Vec<Loc>) {
    match exp {
        Exp::ExpCall { exp, args, .. } => {
            coleta_mutacoes_exp(exp, container, ofensas);
            let args = match args {
                Args::ArgsFunc { args, .. } => args,
                Args::ArgsMethod { args, .. } => args,
            };
            for arg in args {
                if root_exp_var_name(arg).as_deref() == Some(container) {
                    ofensas.push(exp_loc(arg));
                }
                coleta_mutacoes_exp(arg, container, ofensas);
            }
        }
        Exp::ExpVar { var, .. } => coleta_mutacoes_var(var, container, ofensas),
        Exp::ExpUnop { exp, .. }
        | Exp::ExpCast { exp, .. }
        | Exp::ExpAdjust { exp, .. }
        | Exp::ExpExtra { exp, .. } => coleta_mutacoes_exp(exp, container, ofensas),
        Exp::ExpMatch { exp, arms, .. } => {
            coleta_mutacoes_exp(exp, container, ofensas);
            for arm in arms {
                coleta_mutacoes_exp(&arm.body, container, ofensas);
            }
        }
        Exp::ExpBinop { lhs, rhs, .. } => {
            coleta_mutacoes_exp(lhs, container, ofensas);
            coleta_mutacoes_exp(rhs, container, ofensas);
        }
        Exp::ExpConcat { exps, .. } => {
            for exp in exps {
                coleta_mutacoes_exp(exp, container, ofensas);
            }
        }
        Exp::ExpInitList { fields, .. } => {
            for field in fields {
                if let FieldName::Key(key) = &field.name {
                    coleta_mutacoes_exp(key, container, ofensas);
                }
                coleta_mutacoes_exp(&field.exp, container, ofensas);
            }
        }
        Exp::ExpNil { .. }
        | Exp::ExpBool { .. }
        | Exp::ExpInteger { .. }
        | Exp::ExpFloat { .. }
        | Exp::ExpString { .. } => {}
    }
}

/// `v[f(w)]` e `p.campo` também carregam expressões dentro.
fn coleta_mutacoes_var(var: &Var, container: &str, ofensas: &mut Vec<Loc>) {
    match var {
        Var::VarName { .. } => {}
        Var::VarBracket { exp1, exp2, .. } => {
            coleta_mutacoes_exp(exp1, container, ofensas);
            coleta_mutacoes_exp(exp2, container, ofensas);
        }
        Var::VarDot { exp, .. } => coleta_mutacoes_exp(exp, container, ofensas),
    }
}

/// Coerção numérica int→float centralizada (T13): o tipo resultante de
/// combinar dois operandos **já validados** como numéricos — `Integer` só
/// quando os dois lados são `Integer`; qualquer `Float` promove o resultado
/// a `Float`. O checker não emite nó de cast: o codegen compara o tipo do
/// operando com o do resultado para decidir o `as f64`.
fn numeric_result(lhs: &Type, rhs: &Type) -> Type {
    if lhs.equals(&Type::Integer) && rhs.equals(&Type::Integer) {
        Type::Integer
    } else {
        Type::Float
    }
}

/// `Loc` de um statement — todo braço de `ast::Stat` tem `loc` como primeiro
/// campo; usado por `touch_loc` (T50) para aproximar o fim de um bloco.
fn stat_loc(stat: &Stat) -> Loc {
    match stat {
        Stat::StatBlock { loc, .. }
        | Stat::StatWhile { loc, .. }
        | Stat::StatRepeat { loc, .. }
        | Stat::StatIf { loc, .. }
        | Stat::StatFor { loc, .. }
        | Stat::StatForIn { loc, .. }
        | Stat::StatAssign { loc, .. }
        | Stat::StatDecl { loc, .. }
        | Stat::StatCall { loc, .. }
        | Stat::StatReturn { loc, .. }
        | Stat::StatBreak { loc, .. }
        | Stat::StatContinue { loc, .. }
        | Stat::StatMatch { loc, .. } => *loc,
    }
}

/// `Loc` de um alvo de atribuição (T71) — o que a mensagem de "mutou o
/// container durante a iteração" aponta.
fn var_loc(var: &Var) -> Loc {
    match var {
        Var::VarName { loc, .. } | Var::VarBracket { loc, .. } | Var::VarDot { loc, .. } => *loc,
    }
}

/// `Loc` de uma expressão — mesma ideia de [`stat_loc`], para `ast::Exp`.
fn exp_loc(exp: &Exp) -> Loc {
    match exp {
        Exp::ExpNil { loc }
        | Exp::ExpBool { loc, .. }
        | Exp::ExpInteger { loc, .. }
        | Exp::ExpFloat { loc, .. }
        | Exp::ExpString { loc, .. }
        | Exp::ExpInitList { loc, .. }
        | Exp::ExpCall { loc, .. }
        | Exp::ExpVar { loc, .. }
        | Exp::ExpUnop { loc, .. }
        | Exp::ExpConcat { loc, .. }
        | Exp::ExpBinop { loc, .. }
        | Exp::ExpCast { loc, .. }
        | Exp::ExpAdjust { loc, .. }
        | Exp::ExpExtra { loc, .. }
        | Exp::ExpMatch { loc, .. } => *loc,
    }
}

/// Formata um tipo para mensagem de erro — e, desde a T49, para hover do
/// LSP, que quer exatamente o mesmo texto que o checker já usa.
pub fn type_name(ty: &Type) -> String {
    match ty {
        Type::Invalid => "<inválido>".to_string(),
        Type::Nil => "nil".to_string(),
        Type::Boolean => "boolean".to_string(),
        Type::Integer => "integer".to_string(),
        Type::Float => "float".to_string(),
        Type::Decimal => "decimal".to_string(),
        Type::Data => "data".to_string(),
        Type::DataHora => "data_hora".to_string(),
        Type::String => "string".to_string(),
        Type::Value => "value".to_string(),
        Type::Function { .. } => "function".to_string(),
        Type::Array { elem } => format!("{{{}}}", type_name(elem)),
        Type::Map { keys, values } => format!("map {{{}: {}}}", type_name(keys), type_name(values)),
        Type::Record { name, .. } => name.clone(),
        // Nome nu, como `Record` (T74): a mensagem de erro fala do tipo
        // `Exp`, não da lista de variantes que o usuário já escreveu.
        Type::Sum { name, .. } => name.clone(),
        Type::Option { base } => format!("{}?", type_name(base)),
        Type::Relacao { base } => type_name(base),
        Type::Consulta { modelo, grupos } if grupos.is_empty() => format!("consulta de {modelo}"),
        Type::Consulta { modelo, grupos } => {
            format!("consulta de {modelo} agrupada por {}", grupos.join(", "))
        }
        Type::Opaque { module, name, .. } => format!("{}.{}", module, name),
    }
}

/// O tipo como o editor o mostra: [`type_name`], e a assinatura inteira de
/// uma função.
pub fn texto_do_tipo(ty: &Type) -> String {
    let Type::Function { params, rettypes } = ty else {
        return type_name(ty);
    };
    let lista = |tipos: &[Type]| tipos.iter().map(type_name).collect::<Vec<_>>().join(", ");
    match rettypes.as_slice() {
        [] | [Type::Nil] => format!("({})", lista(params)),
        [um] => format!("({}): {}", lista(params), type_name(um)),
        varios => format!("({}): ({})", lista(params), lista(varios)),
    }
}

/// A posição do `Nome` em `modulo.Nome`, a partir da do começo.
fn depois_do_ponto(loc: Loc, modulo: &str) -> Loc {
    Loc { line: loc.line, col: loc.col + modulo.chars().count() + 1 }
}

/// Roda as duas passadas sobre `program`, devolvendo o `Checker` já
/// preenchido (erros, `uses`, `scopes` e a AST tipada parcial) — [`check`] e
/// [`check_partial`] são as duas formas de consumir esse resultado.
fn run(program: &Program, contexto: Contexto) -> (Checker, TypedProgram, Program) {
    let mut checker = Checker::new();
    checker.exports = contexto.exports;
    checker.principal = contexto.principal;
    checker.de_teste = contexto.de_teste;

    // `modelo` (T148): o record de cada um entra no programa antes de tudo,
    // e o resto do checker o vê como qualquer record.
    let (expandido, erros) = modelo::expande(program, &checker.exports);
    for (loc, mensagem) in erros {
        checker.error(loc, mensagem);
    }
    let program = &expandido;

    // Imports antes de tudo (T118): o campo de um record pode ter o tipo de
    // um record de outro módulo (`itens: {modelos.Item}`), e os records são
    // resolvidos antes das assinaturas. Até a T117 o import vinha junto das
    // assinaturas, e esse campo dava "módulo não foi importado".
    let e_import = |node: &&TopLevel| matches!(node, TopLevel::TopLevelImport { .. });
    for node in program.iter().filter(e_import) {
        checker.collect_signature(node);
    }
    // Records depois (T29): uma função pode receber um record declarado
    // mais adiante no arquivo.
    checker.collect_records(program);
    // Os metadados dos modelos (T148), com os tipos dos campos resolvidos.
    checker.conferir_modelos(program);
    for node in program.iter().filter(|n| !e_import(n)) {
        checker.collect_signature(node);
    }
    // Variáveis de módulo (T126): o valor inicial pode chamar qualquer
    // função do módulo, e os corpos podem ler qualquer variável.
    for node in program {
        checker.collect_module_var(node);
    }

    checker.check_has_main(program);

    // As funções e o template de cada componente (T148): ali, um campo
    // `privado` de modelo não existe, porque o navegador não o recebe.
    let mut do_componente: HashMap<String, String> = HashMap::new();
    for node in program {
        if let TopLevel::TopLevelComponente(c) = node {
            do_componente.insert(c.instancia.clone(), c.nome.clone());
            do_componente.insert(ast::Componente::nome_do_render(&c.nome), c.nome.clone());
        }
    }
    let mut typed_program = Vec::with_capacity(program.len());
    for node in program {
        checker.em_componente = match node {
            TopLevel::TopLevelFunc { name, .. } => do_componente.get(name).cloned(),
            TopLevel::TopLevelMethod { class, .. } | TopLevel::TopLevelStatic { class, .. } => {
                do_componente.get(class).cloned()
            }
            _ => None,
        };
        if let Some(typed) = checker.check_toplevel(node) {
            typed_program.push(typed);
        }
        checker.em_componente = None;
    }
    // As rotas (T129) só precisam das assinaturas, mas vão no fim: o
    // codegen as emite depois das funções.
    if let Some(rotas) = checker.check_rotas(program) {
        typed_program.push(rotas);
    }
    if let Some(tarefas) = checker.check_tarefas(program) {
        typed_program.push(tarefas);
    }

    // Efeitos (T116): só dá para calcular com o módulo inteiro tipado — uma
    // função pode chamar outra declarada mais adiante.
    let inferidos = crate::efeitos::inferir(&mut typed_program, &checker.exports);
    for ((record, nome), efeitos) in inferidos.metodos {
        if let Some(metodo) = checker
            .metodos
            .get_mut(&record)
            .and_then(|ms| ms.get_mut(&nome))
        {
            metodo.efeitos = efeitos;
        }
    }
    checker.efeitos_funcs = inferidos.funcs;
    // As rotas que escrevem no banco (T152): só com os efeitos prontos.
    checker.confere_escritas(&mut typed_program);
    // A página de erro (T166) roda fora da requisição: só com os efeitos.
    checker.confere_pagina_de_erro(&typed_program);
    checker.confere_usuario(&typed_program);
    checker.confere_tarefas(&typed_program);
    // As regras do estado (T126), que só se conferem com os efeitos prontos.
    for recusa in crate::efeitos::conferir(&typed_program, &checker.exports) {
        checker.error(recusa.loc, recusa.mensagem);
    }
    // Componentes (T135): as funções rodam no navegador, a cada evento, e o
    // construtor roda no render — nenhum dos dois pode esperar, falhar ou
    // mexer no estado do módulo do servidor.
    for node in program {
        let TopLevel::TopLevelComponente(componente) = node else {
            continue;
        };
        for top in &typed_program {
            if let TypedTopLevel::Method { loc, record, name, estatico, inferido, .. } = top
                && *record == componente.instancia
                && let Some(predicado) = inferido.efeitos.predicado()
            {
                let o_que = if *estatico {
                    "o valor inicial de um estado".to_string()
                } else {
                    format!("a função '{name}'")
                };
                checker.error(
                    *loc,
                    format!(
                        "no componente '{}', {o_que} {predicado}: um componente só calcula e \
                         desenha. Busque os dados no controlador e passe-os como props.",
                        componente.nome
                    ),
                );
            }
        }
    }

    // Snapshot do escopo global (T50) — funções top-level, módulos
    // importados e `BUILTINS`, sem `close_block` correspondente porque este
    // bloco nunca fecha de verdade (vive por todo o arquivo).
    let global_scope = ScopeSnapshot {
        start: Loc { line: 1, col: 1 },
        end: checker.last_loc,
        symbols: checker.st.do_arquivo().map(ScopedSymbol::de).collect(),
    };
    checker.scopes.push(global_scope);

    (checker, typed_program, expandido)
}

/// O que um módulo de usuário oferece a quem o importa, extraído do
/// `Checker` que acabou de checá-lo (T81).
///
/// A leitura é do **`Checker` já preenchido**, e não da `TypedProgram`,
/// porque é ele que tem os tipos já resolvidos (`records`, `enums`) e as
/// assinaturas na tabela de símbolos — refazer isso a partir da AST tipada
/// seria reimplementar `resolve_type` num segundo lugar.
///
/// `foreign function` **não** é exportada: o símbolo vem do linker e é
/// visível a todo o crate gerado, mas expô-la entre módulos faria a
/// fronteira C (ADR 0025) atravessar duas vezes sem que a T81 tenha dito
/// como. Fica local ao módulo que a declarou, como a `local function`.
fn exportacoes_de(checker: &Checker, program: &Program) -> ModuloExportado {
    let nomes = checker.record_def_locs.iter().chain(&checker.enum_def_locs).map(|(n, l)| (n.clone(), *l));
    let mut exportado = ModuloExportado {
        onde: Posicoes { nomes: nomes.collect(), campos: checker.field_def_locs.clone() },
        metodos: checker.metodos.clone(),
        efeitos: checker.efeitos_funcs.clone(),
        regras: checker.regras.clone(),
        modelos: checker.modelos.clone(),
        ..ModuloExportado::default()
    };

    for node in program {
        match node {
            TopLevel::TopLevelFunc {
                islocal,
                name,
                params,
                ..
            } => {
                if *islocal {
                    exportado.locais.insert(name.clone());
                    continue;
                }
                // Um nome sem símbolo é um que `collect_signature` recusou
                // (duplicado, tipo desconhecido): o módulo já não compila, e
                // exportar o nome faria o erro ressurgir no importador como
                // se fosse dele.
                if let Some(Symbol {
                    ty: ty @ Type::Function { .. },
                    def_loc,
                    ..
                }) = checker.st.find_symbol(name)
                {
                    exportado.onde.nomes.insert(name.clone(), *def_loc);
                    exportado.funcs.insert(name.clone(), ty.clone());
                    exportado
                        .parametros
                        .insert(name.clone(), params.iter().map(|p| p.name.clone()).collect());
                }
            }
            TopLevel::TopLevelForeignFunc { name, .. } => {
                exportado.locais.insert(name.clone());
            }
            TopLevel::TopLevelRecord { name, .. } => {
                if let Some(ty) = checker.records.get(name) {
                    exportado.records.insert(name.clone(), ty.clone());
                }
            }
            TopLevel::TopLevelEnum { name, .. } => {
                if let Some(ty) = checker.enums.get(name) {
                    exportado.enums.insert(name.clone(), ty.clone());
                }
            }
            // Nada a exportar: `import` é do escopo de quem importa, e as
            // três restantes `collect_signature` recusa com erro claro — um
            // módulo que as tenha não chega a exportar coisa alguma, porque
            // `check_com` só coleta quando não há erro.
            TopLevel::TopLevelImport { .. }
            | TopLevel::TopLevelVar { .. }
            | TopLevel::TopLevelMethod { .. }
            | TopLevel::TopLevelStatic { .. }
            | TopLevel::TopLevelRotas(_)
            | TopLevel::TopLevelTarefas(_)
            | TopLevel::TopLevelComponente(_)
            | TopLevel::TopLevelModelo(_) => {}
        }
    }

    exportado
}

/// O que um módulo precisa saber do resto do programa para ser checado
/// (T81): quem ele pode importar, e se é o ponto de entrada.
///
/// `Default` é o arquivo único e o LSP — nenhum módulo de usuário à vista e
/// `main` exigida —, que é exatamente o comportamento de antes da T81.
#[derive(Debug, Clone)]
pub struct Contexto {
    /// Os módulos de usuário já checados, pelo nome com que se importam.
    pub exports: Exportacoes,
    /// Se este módulo é o principal do programa — o único de quem se exige
    /// uma `main`.
    pub principal: bool,
    /// Se é um módulo de `testes/` (T188): só ele importa a capability
    /// `teste`.
    pub de_teste: bool,
}

impl Contexto {
    /// O contexto do módulo principal de um programa multi-módulo.
    pub fn principal(exports: Exportacoes) -> Self {
        Contexto {
            exports,
            principal: true,
            de_teste: false,
        }
    }

    /// O contexto de um módulo importado: mesmos módulos à vista, sem
    /// exigência de `main`.
    pub fn importado(exports: Exportacoes) -> Self {
        Contexto {
            exports,
            principal: false,
            de_teste: false,
        }
    }

    /// O contexto de um módulo de `testes/` (T188).
    pub fn de_teste(exports: Exportacoes) -> Self {
        Contexto {
            de_teste: true,
            ..Contexto::importado(exports)
        }
    }
}

impl Default for Contexto {
    fn default() -> Self {
        Contexto {
            exports: Exportacoes::new(),
            principal: true,
            de_teste: false,
        }
    }
}

/// Verifica o programa por completo, produzindo a AST tipada (mais o índice
/// de usos da T49, em [`CheckedProgram::uses`]) em caso de sucesso.
///
/// Nunca panic: qualquer construção fora do subconjunto suportado, ou erro de
/// tipo, vira uma entrada em `Err`.
pub fn check(program: &Program) -> Result<CheckedProgram, Vec<CheckError>> {
    check_com(program, Contexto::default()).map(|(checado, _)| checado)
}

/// Como [`check`], mas num programa que tem **módulos** (T81): recebe o que
/// as dependências já checadas exportam e devolve, junto do programa
/// checado, o que este módulo por sua vez exporta.
///
/// É a forma que o driver usa ao descer a ordem topológica do grafo (T80);
/// [`check`] é ela com um contexto vazio, que é o arquivo único de sempre.
/// Os exports saem **mesmo** que o módulo só interesse a si próprio (um
/// principal, um órfão): quem não é importado por ninguém simplesmente não
/// tem quem os leia, e devolvê-los evita um segundo caminho de saída.
pub fn check_com(
    program: &Program,
    contexto: Contexto,
) -> Result<(CheckedProgram, ModuloExportado), Vec<CheckError>> {
    let (checado, exportado, erros) = check_tudo(program, contexto);
    if erros.is_empty() { Ok((checado, exportado)) } else { Err(erros) }
}

/// [`check_com`] que devolve o que deu para tipar junto dos erros: o editor
/// (T191) mostra os tipos e completa num programa que ainda não compila.
pub fn check_tudo(program: &Program, contexto: Contexto) -> (CheckedProgram, ModuloExportado, Vec<CheckError>) {
    let (checker, typed_program, expandido) = run(program, contexto);
    let exportado = exportacoes_de(&checker, &expandido);
    let checado = CheckedProgram {
        program: typed_program,
        uses: checker.uses,
        scopes: checker.scopes,
        warnings: checker.warnings,
        metodos: checker.metodos,
        rotas_usadas: checker.rotas_usadas,
        tarefas_usadas: checker.tarefas_usadas,
        traducoes_usadas: checker.traducoes_usadas,
        provedores_usados: checker.provedores_usados,
        formularios_usados: checker.formularios_usados,
    };
    (checado, exportado, checker.errors)
}

/// Mesma análise de [`check`], mas devolve os índices colaterais (`uses`,
/// `scopes`) **mesmo quando o programa tem erro de tipo** — o autocomplete
/// de membro (T50) precisa resolver o tipo de um receptor (`df` em `df.`)
/// justamente quando o buffer remendado ainda não tipa por completo (ex.:
/// `data.titan_lsp_cursor()` não existe no módulo, um erro esperado).
pub fn check_partial(program: &Program) -> CheckedProgram {
    check_tudo(program, Contexto::default()).0
}

/// Módulos importados por `import` no programa (T43), na ordem em que
/// aparecem — usado pelo driver para montar as dependências do `Cargo.toml`
/// gerado. Só é chamado depois de `check` ter aceitado o programa (nenhum
/// erro de import), então cada `modname` resolve contra
/// [`crate::capabilities::lookup_module`]; duplicatas (rejeitadas pelo
/// checker) não se repetem aqui.
pub fn imported_capabilities(program: &Program) -> Vec<&'static crate::capabilities::Capability> {
    let mut seen = std::collections::HashSet::new();
    program
        .iter()
        .filter_map(|node| match node {
            TopLevel::TopLevelImport { modname, .. } => {
                if !seen.insert(modname.clone()) {
                    return None;
                }
                crate::capabilities::lookup_module(modname)
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Decl;
    use crate::lexer::lex;
    use crate::parser::parse;

    #[test]
    fn t135_componente_e_um_tipo_e_suas_funcoes_nao_tem_efeitos() {
        // As props tipam o literal como um record; o estado não entra nele.
        let ok = "componente Cartao\n    prop titulo: string\n    prop n: integer  padrao 0\n    estado aberto: boolean = false\n    function alterna()\n        aberto = not aberto\n    end\nend\n\
                  function pagina(): Cartao\n    return {titulo = \"x\"}\nend\n\
                  function main(args: {string}): integer\n    local c = pagina()\n    print(c.titulo)\n    return 0\nend\n";
        check_source(ok).unwrap_or_else(|e| panic!("esperava sucesso: {e:?}"));

        let errado = "componente Cartao\n    prop titulo: string\nend\n\
                      function pagina(): Cartao\n    return {titulo = 1, aberto = true}\nend\n\
                      function main(args: {string}): integer\n    return 0\nend\n";
        let erros = check_source(errado).expect_err("props erradas");
        let textos: Vec<&str> = erros.iter().map(|e| e.message.as_str()).collect();
        assert!(textos.iter().any(|m| m.contains("titulo")), "{textos:?}");
        assert!(textos.iter().any(|m| m.contains("aberto")), "{textos:?}");

        let com_efeito = "import tempo\nlocal total: integer = 0\n\
                          componente Relogio\n    estado n: integer = tempo.duracao_ms(\"1s\")\n\
                          \x20   function conta()\n        total = total + 1\n    end\n\
                          \x20   function espera()\n        tempo.esperar(1)\n    end\nend\n\
                          function main(args: {string}): integer\n    return 0\nend\n";
        let erros = check_source(com_efeito).expect_err("efeitos");
        let textos: Vec<String> = erros.iter().map(|e| format!("{}:{} {}", e.loc.line, e.loc.col, e.message)).collect();
        for esperado in [
            "o valor inicial de um estado é falível",
            "a função 'conta' usa o estado do módulo",
            "a função 'espera' é assíncrona",
        ] {
            assert!(textos.iter().any(|m| m.contains(esperado)), "faltou {esperado}: {textos:?}");
        }
    }

    fn check_source(source: &str) -> Result<TypedProgram, Vec<CheckError>> {
        let tokens =
            lex(source).unwrap_or_else(|e| panic!("fonte não deveria ter erro léxico: {e}"));
        let program =
            parse(&tokens).unwrap_or_else(|e| panic!("fonte não deveria ter erro sintático: {e}"));
        check(&program).map(|checked| checked.program)
    }

    /// Como [`check_source`], mas devolve os avisos (T76) — o `_`
    /// inalcançável é o único diagnóstico do checker que **não** impede a
    /// compilação, e testá-lo exige olhar para a lista que `check_source`
    /// descarta.
    fn check_source_warnings(source: &str) -> Vec<CheckError> {
        let tokens =
            lex(source).unwrap_or_else(|e| panic!("fonte não deveria ter erro léxico: {e}"));
        let program =
            parse(&tokens).unwrap_or_else(|e| panic!("fonte não deveria ter erro sintático: {e}"));
        check(&program)
            .unwrap_or_else(|errs| panic!("fonte não deveria ter erro de tipo: {errs:?}"))
            .warnings
    }

    #[test]
    fn type_name_de_opaco_e_qualificado_por_modulo() {
        let df = Type::Opaque {
            module: "data".to_string(),
            name: "DataFrame".to_string(),
            rust_path: "titan_data::DataFrame".to_string(),
        };
        assert_eq!(type_name(&df), "data.DataFrame");
    }

    #[test]
    fn type_name_de_enum_e_o_nome_nu() {
        // T74: a mensagem de erro fala de `Exp`, não da lista de variantes —
        // e não desce na recursão, que aqui já está fechada em `ExpBinop`.
        let exp = Type::Sum {
            name: "Exp".to_string(),
            variants: vec![
                ("ExpNil".to_string(), vec![]),
                ("ExpInteger".to_string(), vec![Type::Integer]),
            ],
        };
        assert_eq!(type_name(&exp), "Exp");

        // E compostos sobre um `enum` se descrevem normalmente.
        assert_eq!(
            type_name(&Type::Array {
                elem: Box::new(exp.clone())
            }),
            "{Exp}"
        );
        assert_eq!(
            type_name(&Type::Option {
                base: Box::new(exp)
            }),
            "Exp?"
        );
    }

    #[test]
    fn aceita_hello_titan() {
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/hello.titan"
        ))
        .expect("examples/hello.titan deve existir");

        let typed = check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });

        assert_eq!(typed.len(), 1);
        let TypedTopLevel::Func {
            name,
            params,
            rettypes,
            ..
        } = &typed[0]
        else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        assert_eq!(name, "main");
        assert_eq!(params.len(), 1);
        assert_eq!(
            params[0].1,
            Type::Array {
                elem: Box::new(Type::String)
            }
        );
        assert_eq!(rettypes, &vec![Type::Integer]);
    }

    #[test]
    fn print_com_argumento_incompativel_produz_erro() {
        let source = "function main(args: {string}): integer\n    print(42)\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("incompatível")));
    }

    #[test]
    fn chamada_a_funcao_nao_declarada_produz_erro() {
        let source =
            "function main(args: {string}): integer\n    funcao_inexistente()\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("não foi declarada")));
    }

    #[test]
    fn main_retornando_string_produz_erro_de_retorno_incompativel() {
        let source = "function main(args: {string}): integer\n    return \"oi\"\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("retorno incompatível"))
        );
    }

    #[test]
    fn assinatura_de_main_invalida_produz_erro() {
        let source = "function main(): integer\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("main")));
    }

    #[test]
    fn atribuicao_multipla_montada_a_mao_tipa_desde_a_t67() {
        // Este teste nasceu (T12) como prova da rejeição defensiva de
        // multi-assign, montando a AST à mão porque o parser de então nunca
        // a produzia. Na T67 o parser passou a produzi-la e o checker a
        // aceitá-la — a AST montada à mão continua útil como prova de que a
        // aceitação vale para o **nó**, não só para a grafia que o parser
        // gera. `a` e `b` são declarados antes, como o fonte exigiria.
        let loc = Loc { line: 1, col: 1 };
        let decl = |nome: &str, valor: i64| Stat::StatDecl {
            loc,
            decls: vec![Decl {
                loc,
                name: nome.to_string(),
                r#type: Some(ast::Type::TypeInteger { loc }),
                option: false,
            }],
            exps: vec![Exp::ExpInteger { loc, value: valor }],
        };
        let program: Program = vec![TopLevel::TopLevelFunc {
            loc,
            islocal: false,
            name: "main".to_string(),
            params: vec![Decl {
                loc,
                name: "args".to_string(),
                r#type: Some(ast::Type::TypeArray {
                    loc,
                    subtype: Box::new(ast::Type::TypeString { loc }),
                }),
                option: false,
            }],
            rettypes: vec![ast::Type::TypeInteger { loc }],
            block: Stat::StatBlock {
                loc,
                stats: vec![
                    decl("a", 0),
                    decl("b", 0),
                    Stat::StatAssign {
                        loc,
                        vars: vec![
                            Var::VarName {
                                loc,
                                name: "a".to_string(),
                            },
                            Var::VarName {
                                loc,
                                name: "b".to_string(),
                            },
                        ],
                        exps: vec![
                            Exp::ExpInteger { loc, value: 1 },
                            Exp::ExpInteger { loc, value: 2 },
                        ],
                    },
                    Stat::StatReturn {
                        loc,
                        exps: vec![Exp::ExpInteger { loc, value: 0 }],
                    },
                ],
            },
        }];

        let typed = check(&program).expect("multi-assign tipa desde a T67");
        let TypedTopLevel::Func { body, .. } = &typed.program[0] else {
            panic!("esperava a função `main`");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava um bloco");
        };
        assert!(matches!(stats[2], TypedStat::AssignMulti { .. }));
        // As duas declarações atingidas pela atribuição saem mutáveis.
        for (i, stat) in stats.iter().take(2).enumerate() {
            let TypedStat::Decl { mutable, .. } = stat else {
                panic!("esperava uma declaração");
            };
            assert!(mutable, "a declaração {i} devia sair mutável");
        }
    }

    // ---- T73: `foreign function` ------------------------------------------

    /// Junta as mensagens de erro num texto só, para os `assert!(contains)`
    /// abaixo não dependerem de qual erro saiu primeiro.
    fn mensagens(errs: &[CheckError]) -> String {
        errs.iter()
            .map(|e| e.message.clone())
            .collect::<Vec<_>>()
            .join(" | ")
    }

    #[test]
    fn foreign_function_registra_o_simbolo_e_a_chamada_tipa() {
        let source = "foreign function abs(n: integer): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return abs(-7)\n\
                      end";
        let typed = check_source(source)
            .unwrap_or_else(|errs| panic!("esperava sucesso, obteve: {}", mensagens(&errs)));

        // A declaração externa sobrevive até a AST tipada — é dela que o
        // codegen tira o bloco `extern "C"`.
        let foreign = typed
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::ForeignFunc {
                    name,
                    params,
                    rettypes,
                    ..
                } => Some((name, params, rettypes)),
                _ => None,
            })
            .expect("esperava um TypedTopLevel::ForeignFunc");
        assert_eq!(foreign.0, "abs");
        assert_eq!(foreign.1, &vec![("n".to_string(), Type::Integer)]);
        assert_eq!(foreign.2, &vec![Type::Integer]);
    }

    #[test]
    fn chamada_a_foreign_function_produz_callee_foreign() {
        // O que separa `Callee::Foreign` de `Callee::Direct` é só a emissão
        // (`unsafe`, sem mangling) — mas a distinção tem de chegar ao
        // codegen, e é isso que este teste fixa.
        let source = "foreign function abs(n: integer): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return abs(-7)\n\
                      end";
        let typed = check_source(source)
            .unwrap_or_else(|errs| panic!("esperava sucesso, obteve: {}", mensagens(&errs)));

        let mut achou = false;
        for top in &typed {
            let TypedTopLevel::Func { body, .. } = top else {
                continue;
            };
            let TypedStat::Block { stats, .. } = body.as_ref() else {
                continue;
            };
            for stat in stats {
                let TypedStat::Return { exps, .. } = stat else {
                    continue;
                };
                let TypedExpKind::Call { callee, .. } = &exps[0].kind else {
                    continue;
                };
                assert_eq!(*callee, Callee::Foreign("abs".to_string()));
                achou = true;
            }
        }
        assert!(achou, "esperava encontrar a chamada a `abs` no corpo de main");
    }

    #[test]
    fn foreign_function_sem_retorno_e_aceita() {
        // Retorno omitido é `nil`, o `void` do C — a única posição em que
        // `nil` atravessa a fronteira.
        let source = "foreign function sync()\n\n\
                      function main(args: {string}): integer\n\
                      \x20   sync()\n\
                      \x20   return 0\n\
                      end";
        check_source(source)
            .unwrap_or_else(|errs| panic!("esperava sucesso, obteve: {}", mensagens(&errs)));
    }

    #[test]
    fn foreign_function_com_string_na_fronteira_e_aceita() {
        let source = "foreign function strlen(s: string): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return strlen(\"abc\")\n\
                      end";
        check_source(source)
            .unwrap_or_else(|errs| panic!("esperava sucesso, obteve: {}", mensagens(&errs)));
    }

    #[test]
    fn foreign_function_com_array_na_fronteira_da_erro_claro() {
        let source = "foreign function soma(xs: {integer}): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        let msg = mensagens(&errs);
        assert!(
            msg.contains("fronteira de FFI") && msg.contains("{integer}"),
            "mensagem devia citar a fronteira e o tipo recusado: {msg}"
        );
    }

    #[test]
    fn foreign_function_com_record_na_fronteira_da_erro_claro() {
        // O caso do critério de aceite: "tipo composto na fronteira dá erro
        // claro". `record` é o composto mais tentador, porque em C existe
        // `struct` — mas o layout do Rust não é o do C sem `#[repr(C)]`.
        let source = "record Ponto\n\x20   x: integer\n\x20   y: integer\nend\n\n\
                      foreign function dist(p: Ponto): float\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        let msg = mensagens(&errs);
        assert!(
            msg.contains("fronteira de FFI") && msg.contains("Ponto"),
            "mensagem devia citar a fronteira e o record recusado: {msg}"
        );
    }

    #[test]
    fn foreign_function_com_retorno_composto_da_erro_claro() {
        let source = "foreign function nomes(): {string}\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        let msg = mensagens(&errs);
        assert!(
            msg.contains("fronteira de FFI") && msg.contains("o retorno"),
            "mensagem devia citar o retorno: {msg}"
        );
    }

    #[test]
    fn foreign_function_com_value_na_fronteira_da_erro_claro() {
        // `value` compila e tem representação (T70), mas é um enum boxado do
        // runtime — nenhuma função C sabe lê-lo.
        let source = "foreign function f(v: value): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        assert!(mensagens(&errs).contains("fronteira de FFI"));
    }

    #[test]
    fn foreign_function_com_opcional_na_fronteira_da_erro_claro() {
        let source = "foreign function f(n: integer?): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        assert!(mensagens(&errs).contains("fronteira de FFI"));
    }

    #[test]
    fn foreign_function_com_dois_retornos_da_erro_claro() {
        // A ABI C devolve um valor só; retorno múltiplo (T66) para no
        // checker, não no rustc.
        let source = "foreign function divmod(a: integer, b: integer): integer, integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        assert!(
            mensagens(&errs).contains("não pode ter mais de um retorno"),
            "obteve: {}",
            mensagens(&errs)
        );
    }

    #[test]
    fn foreign_function_acumula_os_erros_de_fronteira() {
        // Dois parâmetros inválidos devem render dois erros, não parar no
        // primeiro — é o que o resto do checker faz.
        let source = "foreign function f(xs: {integer}, ys: {string}): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        let fronteira = errs
            .iter()
            .filter(|e| e.message.contains("fronteira de FFI"))
            .count();
        assert_eq!(fronteira, 2, "obteve: {}", mensagens(&errs));
    }

    #[test]
    fn foreign_function_colidindo_com_funcao_titan_da_erro_claro() {
        let source = "foreign function abs(n: integer): integer\n\n\
                      function abs(n: integer): integer\n\
                      \x20   return n\n\
                      end\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let errs = check_source(source).unwrap_err();
        assert!(mensagens(&errs).contains("já foi declarado antes"));
    }

    #[test]
    fn chamada_a_foreign_function_com_argumento_de_tipo_errado_da_erro_claro() {
        // A fronteira não relaxa a tipagem: os argumentos são checados
        // contra a assinatura como os de qualquer função Titan.
        let source = "foreign function abs(n: integer): integer\n\n\
                      function main(args: {string}): integer\n\
                      \x20   return abs(\"x\")\n\
                      end";
        let errs = check_source(source).unwrap_err();
        assert!(!errs.is_empty(), "esperava erro de tipo no argumento");
    }

    // ---- T38: `import data` registra o módulo -----------------------------

    #[test]
    fn import_data_e_aceito_e_registra_o_simbolo() {
        let source =
            "import data\n\nfunction main(args: {string}): integer\n    return 0\nend";
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        assert_eq!(typed.len(), 1);
    }

    #[test]
    fn parametro_com_tipo_qualificado_do_modulo_importado_resolve() {
        // A T38 só cobre a resolução do tipo `data.DataFrame` em anotações —
        // construir um valor desse tipo (`data.read_csv(...)`) é a T39. Um
        // parâmetro tipado exercita `resolve_type`/`TypeQualName` sem
        // precisar de um valor atribuível ainda.
        let source = r#"import data

function usa(df: data.DataFrame): integer
    return 0
end

function main(args: {string}): integer
    return 0
end"#;
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { params, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        assert_eq!(
            params[0].1,
            Type::Opaque {
                module: "data".to_string(),
                name: "DataFrame".to_string(),
                rust_path: "titan_data::DataFrame".to_string(),
            }
        );
    }

    #[test]
    fn import_de_capability_inexistente_produz_erro_com_lista_de_disponiveis() {
        let source =
            "import inexistente\n\nfunction main(args: {string}): integer\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| {
            e.message.contains("capability 'inexistente' não existe")
                && e.message.contains("disponíveis")
                && e.message.contains("data")
        }));
    }

    #[test]
    fn import_duplicado_produz_erro_claro() {
        let source =
            "import data\nimport data\n\nfunction main(args: {string}): integer\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'data' já foi declarado antes"))
        );
    }

    #[test]
    fn tipo_qualificado_de_modulo_nao_importado_produz_erro_claro() {
        let source = r#"function main(args: {string}): integer
    local df: data.DataFrame = nil
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("módulo 'data' não foi importado"))
        );
    }

    #[test]
    fn tipo_inexistente_no_modulo_importado_produz_erro_distinto() {
        let source = r#"import data

function main(args: {string}): integer
    local s: data.Series = nil
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("o módulo 'data' não tem o tipo 'Series'"))
        );
    }

    #[test]
    fn atribuir_a_um_modulo_importado_produz_erro_claro() {
        let source = r#"import data

function main(args: {string}): integer
    data = 1
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("não é possível atribuir ao módulo 'data'"))
        );
    }

    #[test]
    fn usar_modulo_importado_como_valor_produz_erro_claro() {
        let source = r#"import data

function main(args: {string}): integer
    local x = data
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'data' é um módulo, não um valor"))
        );
    }

    // ---- T39: chamada qualificada `data.f(...)` ---------------------------

    #[test]
    fn chamada_qualificada_de_funcao_de_modulo_e_aceita_e_tipa_o_opaco() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    return 0
end"#;
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava TypedStat::Block, obteve {body:?}");
        };
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            value.ty,
            Type::Opaque {
                module: "data".to_string(),
                name: "DataFrame".to_string(),
                rust_path: "titan_data::DataFrame".to_string(),
            }
        );
        assert!(matches!(
            &value.kind,
            TypedExpKind::Call {
                callee: Callee::Module { module, name },
                ..
            } if module == "data" && name == "read_csv"
        ));
    }

    #[test]
    fn funcao_inexistente_no_modulo_produz_erro_claro() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.foo("v.csv")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("o módulo 'data' não tem função 'foo'"))
        );
    }

    #[test]
    fn chamada_qualificada_com_aridade_errada_produz_erro() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv", "extra")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("espera")));
    }

    #[test]
    fn chamada_qualificada_com_argumento_de_tipo_errado_produz_erro() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv(42)
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("incompatível")));
    }

    // ---- T40: método sobre tipo opaco `df.f(...)` -------------------------

    #[test]
    fn metodo_sobre_opaco_e_aceito_e_tipa_float() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df.soma("valor")
    return 0
end"#;
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava TypedStat::Block, obteve {body:?}");
        };
        let TypedStat::Decl { value, .. } = &stats[1] else {
            panic!("esperava TypedStat::Decl, obteve {:?}", stats[1]);
        };
        assert_eq!(value.ty, Type::Float);
        assert!(matches!(
            &value.kind,
            TypedExpKind::Call {
                callee: Callee::Method { module, name, .. },
                ..
            } if module == "data" && name == "soma"
        ));
    }

    #[test]
    fn metodo_inexistente_no_opaco_produz_erro_distinto_de_funcao_de_modulo() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df.foo("valor")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'data.DataFrame' não tem método 'foo'"))
        );
        // Mensagem distinta da de função de módulo inexistente (T39).
        assert!(
            errs.iter()
                .all(|e| !e.message.contains("não tem função"))
        );
    }

    #[test]
    fn acessar_campo_de_opaco_e_rejeitado_com_mensagem_especifica() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local x = df.campo
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| {
            e.message.contains("não tem campos acessíveis") && e.message.contains("tipo opaco")
        }));
    }

    #[test]
    fn metodo_com_argumento_de_tipo_errado_produz_erro() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df.soma(42)
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("incompatível")));
    }

    // ---- T72: `import` com alias e `df:metodo()` --------------------------

    /// O alias entra na symtab e resolve tipo qualificado e chamada de
    /// módulo pelo nome local — mas o `Type::Opaque` e o `Callee::Module`
    /// carregam o nome **real** do módulo, que é o que o codegen resolve.
    #[test]
    fn import_com_alias_resolve_tipo_e_chamada_pelo_nome_local() {
        let source = r#"import data as d

function main(args: {string}): integer
    local df: d.DataFrame = d.read_csv("v.csv")
    return 0
end"#;
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava TypedStat::Block, obteve {body:?}");
        };
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            value.ty,
            Type::Opaque {
                module: "data".to_string(),
                name: "DataFrame".to_string(),
                rust_path: "titan_data::DataFrame".to_string(),
            }
        );
        assert!(matches!(
            &value.kind,
            TypedExpKind::Call {
                callee: Callee::Module { module, name },
                ..
            } if module == "data" && name == "read_csv"
        ));
    }

    /// Com alias, o nome do módulo **real** deixa de estar em escopo — quem
    /// escreveu `as d` escolheu `d`.
    #[test]
    fn import_com_alias_nao_deixa_o_nome_do_modulo_em_escopo() {
        let source = r#"import data as d

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("módulo 'data' não foi importado"))
        );
    }

    /// Mensagem de erro de membro inexistente cita o nome **local**, que é
    /// o que o programa escreveu.
    #[test]
    fn funcao_inexistente_sob_alias_cita_o_nome_local() {
        let source = r#"import data as d

function main(args: {string}): integer
    local df: d.DataFrame = d.foo("v.csv")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("o módulo 'd' não tem função 'foo'")),
            "obteve: {:?}",
            errs.iter().map(|e| e.to_string()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn alias_colidindo_com_nome_ja_declarado_produz_erro_claro() {
        let source = r#"import data as soma

function soma(): integer
    return 0
end

function main(args: {string}): integer
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'soma' já foi declarado antes")),
            "obteve: {:?}",
            errs.iter().map(|e| e.to_string()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn dois_aliases_para_o_mesmo_modulo_convivem() {
        let source = r#"import data as a
import data as b

function main(args: {string}): integer
    local df: a.DataFrame = b.read_csv("v.csv")
    return 0
end"#;
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// O critério central da T72: `df:soma(...)` produz **o mesmo**
    /// `TypedExp` que `df.soma(...)` — mesmo `Callee::Method`, mesmo tipo.
    #[test]
    fn metodo_com_dois_pontos_produz_o_mesmo_typedexp_que_com_ponto() {
        let com_ponto = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df.soma("valor")
    return 0
end"#;
        let com_dois_pontos = com_ponto.replace("df.soma", "df:soma");

        let typed_ponto = check_source(com_ponto).expect("forma com ponto deve tipar");
        let typed_dois = check_source(&com_dois_pontos).expect("forma com dois-pontos deve tipar");

        let valor = |typed: &[TypedTopLevel]| {
            let TypedTopLevel::Func { body, .. } = &typed[0] else {
                panic!("esperava TypedTopLevel::Func");
            };
            let TypedStat::Block { stats, .. } = body.as_ref() else {
                panic!("esperava TypedStat::Block");
            };
            let TypedStat::Decl { value, .. } = &stats[1] else {
                panic!("esperava TypedStat::Decl");
            };
            value.clone()
        };

        let (ponto, dois) = (valor(&typed_ponto), valor(&typed_dois));
        // `loc` difere de propósito — as duas formas escrevem a chamada em
        // colunas diferentes (`(` versus `:`), e é isso que o LSP deve
        // apontar em cada uma. O que a T72 exige idêntico é o resto: mesmo
        // tipo e mesmo `Callee::Method` com o mesmo receptor e argumentos.
        assert_eq!(ponto.ty, dois.ty);
        assert_eq!(ponto.kind, dois.kind);
    }

    #[test]
    fn metodo_com_dois_pontos_sobre_nao_opaco_produz_erro_claro() {
        let source = r#"function main(args: {string}): integer
    local x: integer = 1
    local y: integer = x:soma(2)
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("só é possível chamar um nome de função")),
            "obteve: {:?}",
            errs.iter().map(|e| e.to_string()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn metodo_inexistente_com_dois_pontos_produz_o_mesmo_erro_que_com_ponto() {
        let source = r#"import data

function main(args: {string}): integer
    local df: data.DataFrame = data.read_csv("v.csv")
    local total: float = df:foo("valor")
    return 0
end"#;
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'data.DataFrame' não tem método 'foo'"))
        );
    }

    /// As duas formas convivem inclusive sob alias.
    #[test]
    fn dois_pontos_funciona_sob_alias() {
        let source = r#"import data as d

function main(args: {string}): integer
    local df: d.DataFrame = d.read_csv("v.csv")
    local total: float = df:soma("valor")
    return 0
end"#;
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn chamada_antes_da_declaracao_e_permitida() {
        let source = r#"function chamador(): integer
    return chamado()
end

function chamado(): integer
    return 1
end"#;
        // `chamador` está definido antes de `chamado`, mas a passada 1 já
        // coletou todas as assinaturas — não deve haver erro de "main"
        // fora daqui, então filtramos essa mensagem específica.
        let result = check_source(source);
        match result {
            Ok(_) => panic!("esperava erro só por falta de 'main' válida"),
            Err(errs) => {
                assert!(errs.iter().all(|e| e.message.contains("main")));
            }
        }
    }

    // ---- Fase 1 (T12): if / while / for / atribuição --------------------

    /// Verifica `source` e devolve os statements tipados do corpo da
    /// primeira função.
    fn typed_body_stats(source: &str) -> Vec<TypedStat> {
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func, obteve {:?}", typed[0]);
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava TypedStat::Block como corpo");
        };
        stats.clone()
    }

    #[test]
    fn aceita_if_while_for_e_atribuicao() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local x: integer = 0\n\
             \x20   if true then\n\
             \x20       x = 1\n\
             \x20   else\n\
             \x20       x = 2\n\
             \x20   end\n\
             \x20   while false do\n\
             \x20       x = 3\n\
             \x20   end\n\
             \x20   for i = 1, 10 do\n\
             \x20       x = 4\n\
             \x20   end\n\
             \x20   return x\n\
             end",
        );

        let TypedStat::If {
            thens, elsestat, ..
        } = &stats[1]
        else {
            panic!("esperava TypedStat::If, obteve {:?}", stats[1]);
        };
        assert_eq!(thens.len(), 1);
        assert_eq!(thens[0].condition.ty, Type::Boolean);
        assert!(elsestat.is_some());

        let TypedStat::While { condition, .. } = &stats[2] else {
            panic!("esperava TypedStat::While, obteve {:?}", stats[2]);
        };
        assert_eq!(condition.ty, Type::Boolean);

        let TypedStat::For { ty, inc, .. } = &stats[3] else {
            panic!("esperava TypedStat::For, obteve {:?}", stats[3]);
        };
        assert_eq!(*ty, Type::Integer);
        assert!(matches!(inc.kind, TypedExpKind::Integer(1)));
    }

    #[test]
    fn condicao_de_if_nao_boolean_produz_erro() {
        let source =
            "function main(args: {string}): integer\n    if 42 then\n    end\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("condição") && e.message.contains("boolean"))
        );
    }

    #[test]
    fn condicao_de_while_nao_boolean_produz_erro() {
        let source = "function main(args: {string}): integer\n    while \"oi\" do\n    end\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("condição") && e.message.contains("boolean"))
        );
    }

    #[test]
    fn for_com_variavel_nao_numerica_produz_erro() {
        let source = "function main(args: {string}): integer\n    for x = \"a\", 10 do\n    end\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("integer ou float")));
    }

    #[test]
    fn for_com_tipos_nao_identicos_produz_erro() {
        // Decisão 5 da Fase 1: sem coerção int→float no `for`.
        let source = "function main(args: {string}): integer\n    for x = 1, 10.0 do\n    end\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("mesmo tipo")));
    }

    #[test]
    fn for_float_ganha_inc_default_float() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   for f = 1.5, 2.5 do\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::For { ty, inc, .. } = &stats[0] else {
            panic!("esperava TypedStat::For");
        };
        assert_eq!(*ty, Type::Float);
        assert_eq!(inc.ty, Type::Float);
        assert!(matches!(inc.kind, TypedExpKind::Float(v) if v == 1.0));
    }

    #[test]
    fn variavel_do_for_nao_vaza_do_laco() {
        let source = "function main(args: {string}): integer\n\
             \x20   for i = 1, 10 do\n\
             \x20   end\n\
             \x20   i = 5\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'i' não foi declarado"))
        );
    }

    #[test]
    fn atribuir_a_variavel_de_controle_do_for_e_permitido() {
        // O original também permite (a variável é uma declaração comum);
        // no template do T15 ela é sempre `mut`, sem rastreio.
        let source = "function main(args: {string}): integer\n\
             \x20   for i = 1, 10 do\n\
             \x20       i = 5\n\
             \x20   end\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn atribuicao_sem_declaracao_produz_erro() {
        let source = "function main(args: {string}): integer\n    x = 10\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'x' não foi declarado"))
        );
    }

    #[test]
    fn atribuir_a_funcao_produz_erro() {
        let source = "function main(args: {string}): integer\n    print = 1\n    return 0\nend";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("não é possível atribuir a uma função"))
        );
    }

    #[test]
    fn atribuir_a_parametro_produz_erro_nesta_fase() {
        // Divergência documentada do original (que permite): parâmetros não
        // têm rastreio de `mut`, e o Rust gerado não compilaria.
        let source = "function f(x: integer): integer\n\
             \x20   x = 1\n\
             \x20   return x\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("parâmetro")));
    }

    #[test]
    fn atribuicao_com_tipo_incompativel_produz_erro() {
        let source = "function main(args: {string}): integer\n\
             \x20   local x: integer = 0\n\
             \x20   x = \"oi\"\n\
             \x20   return x\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("atribuição incompatível"))
        );
    }

    #[test]
    fn mutabilidade_marca_somente_locais_reatribuidos() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local x: integer = 0\n\
             \x20   local y: integer = 1\n\
             \x20   while true do\n\
             \x20       x = 2\n\
             \x20   end\n\
             \x20   return y\n\
             end",
        );
        let TypedStat::Decl { name, mutable, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl");
        };
        assert_eq!(name, "x");
        assert!(*mutable, "x é reatribuída dentro do while → mutable");

        let TypedStat::Decl { name, mutable, .. } = &stats[1] else {
            panic!("esperava TypedStat::Decl");
        };
        assert_eq!(name, "y");
        assert!(!*mutable, "y nunca é reatribuída → imutável");
    }

    #[test]
    fn shadowing_marca_somente_a_declaracao_interna() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local x: integer = 1\n\
             \x20   if true then\n\
             \x20       local x: integer = 2\n\
             \x20       x = 3\n\
             \x20   end\n\
             \x20   return x\n\
             end",
        );
        let TypedStat::Decl { mutable, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl externa");
        };
        assert!(
            !*mutable,
            "a externa nunca é atingida — o `x = 3` resolve para a interna"
        );

        let TypedStat::If { thens, .. } = &stats[1] else {
            panic!("esperava TypedStat::If");
        };
        let TypedStat::Block { stats: inner, .. } = &thens[0].block else {
            panic!("esperava TypedStat::Block no ramo then");
        };
        let TypedStat::Decl { mutable, .. } = &inner[0] else {
            panic!("esperava TypedStat::Decl interna");
        };
        assert!(*mutable, "a interna é a atingida pelo `x = 3`");
    }

    // ---- Fase 1 (T13): operadores binários/unários e coerção ------------

    /// Verifica `local r = <exp_src>` e devolve a expressão tipada.
    fn typed_value_of(exp_src: &str) -> TypedExp {
        let source = format!(
            "function main(args: {{string}}): integer\n    local r = {exp_src}\n    return 0\nend"
        );
        let stats = typed_body_stats(&source);
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl, obteve {:?}", stats[0]);
        };
        value.clone()
    }

    /// Verifica `local r = <exp_src>` esperando falha e devolve os erros.
    fn exp_errors_of(exp_src: &str) -> Vec<CheckError> {
        let source = format!(
            "function main(args: {{string}}): integer\n    local r = {exp_src}\n    return 0\nend"
        );
        check_source(&source).unwrap_err()
    }

    #[test]
    fn aritmetica_int_int_resulta_integer() {
        for exp in ["1 + 2", "5 - 1", "3 * 4", "7 % 3"] {
            let typed = typed_value_of(exp);
            assert_eq!(typed.ty, Type::Integer, "tipo de `{exp}`");
            assert!(
                matches!(typed.kind, TypedExpKind::Binop { .. }),
                "esperava Binop para `{exp}`"
            );
        }
        let typed = typed_value_of("1 + 2");
        assert!(matches!(
            typed.kind,
            TypedExpKind::Binop { op: BinOp::Add, .. }
        ));
    }

    #[test]
    fn aritmetica_com_um_lado_float_coage_para_float() {
        for exp in ["1 + 2.0", "2.0 * 3", "1.5 - 0.5", "7.0 % 3"] {
            assert_eq!(typed_value_of(exp).ty, Type::Float, "tipo de `{exp}`");
        }
    }

    #[test]
    fn divisao_e_potencia_resultam_sempre_float() {
        // `/` e `^` coagem ambos os lados mesmo quando int/int.
        for exp in ["10 / 3", "2 ^ 10", "1.5 / 0.5"] {
            assert_eq!(typed_value_of(exp).ty, Type::Float, "tipo de `{exp}`");
        }
        assert!(matches!(
            typed_value_of("2 ^ 10").kind,
            TypedExpKind::Binop { op: BinOp::Pow, .. }
        ));
    }

    #[test]
    fn aritmetica_com_operando_nao_numerico_produz_erro() {
        let errs = exp_errors_of("1 + \"a\"");
        assert!(errs.iter().any(|e| e.message.contains("numérico")));

        // Os dois lados errados → um erro por lado.
        let errs = exp_errors_of("true + false");
        assert_eq!(
            errs.iter()
                .filter(|e| e.message.contains("numérico"))
                .count(),
            2
        );
    }

    #[test]
    fn igualdade_de_tipos_comparaveis_resulta_boolean() {
        for exp in ["1 == 1.0", "\"a\" ~= \"b\"", "true == false"] {
            assert_eq!(typed_value_of(exp).ty, Type::Boolean, "tipo de `{exp}`");
        }
        assert!(matches!(
            typed_value_of("1 ~= 2").kind,
            TypedExpKind::Binop { op: BinOp::Ne, .. }
        ));
    }

    #[test]
    fn igualdade_entre_tipos_diferentes_produz_erro() {
        let errs = exp_errors_of("1 == \"a\"");
        assert!(errs.iter().any(|e| {
            e.message
                .contains("não é possível comparar integer com string")
        }));
    }

    #[test]
    fn ordem_aceita_numeros_com_coercao_e_strings() {
        for exp in ["1 < 2.0", "2 >= 2", "\"a\" < \"b\""] {
            assert_eq!(typed_value_of(exp).ty, Type::Boolean, "tipo de `{exp}`");
        }
    }

    #[test]
    fn ordem_com_boolean_ou_tipos_misturados_produz_erro() {
        for exp in ["true < false", "\"a\" < 1"] {
            let errs = exp_errors_of(exp);
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("número com número ou string com string")),
                "esperava erro de ordem para `{exp}`"
            );
        }
    }

    #[test]
    fn and_or_boolean_estrito() {
        // Decisão 7: os dois lados boolean, resultado boolean.
        for exp in ["true and false", "true or false", "1 < 2 and 3 < 4"] {
            assert_eq!(typed_value_of(exp).ty, Type::Boolean, "tipo de `{exp}`");
        }

        let errs = exp_errors_of("1 and 2");
        assert_eq!(
            errs.iter()
                .filter(|e| e.message.contains("precisa ser boolean"))
                .count(),
            2,
            "um erro por lado não-boolean"
        );
        let errs = exp_errors_of("true or 1");
        assert!(
            errs.iter()
                .any(|e| e.message.contains("precisa ser boolean"))
        );
    }

    #[test]
    fn menos_unario_preserva_o_tipo_do_operando() {
        assert_eq!(typed_value_of("-1").ty, Type::Integer);
        assert_eq!(typed_value_of("-1.5").ty, Type::Float);
        // `- -1` aninhado segue integer.
        let typed = typed_value_of("- -1");
        assert_eq!(typed.ty, Type::Integer);
        assert!(matches!(
            typed.kind,
            TypedExpKind::Unop { op: UnOp::Neg, .. }
        ));
    }

    #[test]
    fn not_e_boolean_para_boolean() {
        assert_eq!(typed_value_of("not true").ty, Type::Boolean);
        assert_eq!(typed_value_of("not not false").ty, Type::Boolean);
    }

    #[test]
    fn unario_com_tipo_errado_produz_erro() {
        let errs = exp_errors_of("-\"a\"");
        assert!(errs.iter().any(|e| e.message.contains("numérico")));

        let errs = exp_errors_of("not 1");
        assert!(
            errs.iter()
                .any(|e| e.message.contains("precisa ser boolean"))
        );
    }

    #[test]
    fn concat_coage_numeros_para_string() {
        // Decisão 4: `"x: " .. 42` funciona — o número vira string no codegen.
        for exp in ["\"x: \" .. 42", "\"y: \" .. 1.5", "1 .. \"!\""] {
            let typed = typed_value_of(exp);
            assert_eq!(typed.ty, Type::String, "tipo de `{exp}`");
            assert!(matches!(typed.kind, TypedExpKind::Concat(_)));
        }
    }

    #[test]
    fn concat_com_boolean_ou_nil_produz_erro() {
        for exp in ["true .. \"x\"", "\"x\" .. nil"] {
            let errs = exp_errors_of(exp);
            assert!(
                errs.iter().any(|e| e.message.contains("operando de `..`")),
                "esperava erro de concat para `{exp}`"
            );
        }
    }

    #[test]
    fn binop_relacional_serve_de_condicao_de_if_e_while() {
        // Integração T12+T13: o resultado Boolean dos relacionais satisfaz
        // a checagem de condição.
        check_source(
            "function main(args: {string}): integer\n\
             \x20   if 1 < 2 then\n\
             \x20       return 1\n\
             \x20   end\n\
             \x20   while 1 > 2 do\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn operadores_fora_do_subconjunto_montados_a_mao_produzem_erro() {
        // AST montada à mão para exercitar o braço defensivo `_` da
        // conversão String → BinOp/UnOp, que só é alcançável assim: o
        // parser nunca produz estas grafias. `#` deixou de ser exemplo aqui
        // na T29 e `//`/`~` na T61 — os três passaram a ser suportados —,
        // então o que resta são grafias inventadas.
        let loc = Loc { line: 1, col: 1 };
        let program: Program = vec![TopLevel::TopLevelFunc {
            loc,
            islocal: false,
            name: "main".to_string(),
            params: vec![Decl {
                loc,
                name: "args".to_string(),
                r#type: Some(ast::Type::TypeArray {
                    loc,
                    subtype: Box::new(ast::Type::TypeString { loc }),
                }),
                option: false,
            }],
            rettypes: vec![ast::Type::TypeInteger { loc }],
            block: Stat::StatBlock {
                loc,
                stats: vec![Stat::StatReturn {
                    loc,
                    exps: vec![
                        Exp::ExpBinop {
                            loc,
                            lhs: Box::new(Exp::ExpInteger { loc, value: 1 }),
                            op: "<=>".to_string(),
                            rhs: Box::new(Exp::ExpInteger { loc, value: 2 }),
                        },
                        Exp::ExpUnop {
                            loc,
                            op: "++".to_string(),
                            exp: Box::new(Exp::ExpInteger { loc, value: 1 }),
                        },
                    ],
                }],
            },
        }];

        let errs = check(&program).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("operador `<=>` não é suportado"))
        );
        assert!(
            errs.iter()
                .any(|e| e.message.contains("operador unário `++` não é suportado"))
        );
    }

    // ---- T29: records, arrays, maps, indexação, campos ------------------

    #[test]
    fn record_vazio_e_aceito_pelo_checker() {
        let loc = Loc { line: 1, col: 1 };
        let program: Program = vec![
            TopLevel::TopLevelRecord {
                loc,
                name: "Ponto".to_string(),
                fields: vec![],
                regras: vec![],
            },
            TopLevel::TopLevelFunc {
                loc,
                islocal: false,
                name: "main".to_string(),
                params: vec![Decl {
                    loc,
                    name: "args".to_string(),
                    r#type: Some(ast::Type::TypeArray {
                        loc,
                        subtype: Box::new(ast::Type::TypeString { loc }),
                    }),
                    option: false,
                }],
                rettypes: vec![ast::Type::TypeInteger { loc }],
                block: Stat::StatBlock {
                    loc,
                    stats: vec![Stat::StatReturn {
                        loc,
                        exps: vec![Exp::ExpInteger { loc, value: 0 }],
                    }],
                },
            },
        ];

        let typed = check(&program).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        assert!(
            typed
                .program
                .iter()
                .any(|t| matches!(t, TypedTopLevel::Record { name, .. } if name == "Ponto"))
        );
    }

    #[test]
    fn array_literal_com_contexto_e_aceito() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local t: {integer} = {1, 2, 3}\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl");
        };
        assert_eq!(
            value.ty,
            Type::Array {
                elem: Box::new(Type::Integer)
            }
        );
        assert!(matches!(value.kind, TypedExpKind::ArrayLit(ref v) if v.len() == 3));
    }

    #[test]
    fn array_literal_sem_contexto_infere_do_primeiro_elemento() {
        let typed = typed_value_of("{1, 2, 3}");
        assert_eq!(
            typed.ty,
            Type::Array {
                elem: Box::new(Type::Integer)
            }
        );
    }

    #[test]
    fn array_aninhado_e_aceito() {
        let typed = typed_value_of("{{1, 2}, {3, 4}}");
        assert_eq!(
            typed.ty,
            Type::Array {
                elem: Box::new(Type::Array {
                    elem: Box::new(Type::Integer)
                })
            }
        );
    }

    #[test]
    fn init_list_vazio_sem_contexto_produz_erro() {
        let errs = exp_errors_of("{}");
        assert!(
            errs.iter()
                .any(|e| e.message.contains("inferir o tipo de `{}` vazio"))
        );
    }

    #[test]
    fn map_literal_e_aceito() {
        let typed = typed_value_of(r#"{["a"] = 1, ["b"] = 2}"#);
        assert_eq!(
            typed.ty,
            Type::Map {
                keys: Box::new(Type::String),
                values: Box::new(Type::Integer),
            }
        );
        assert!(matches!(typed.kind, TypedExpKind::MapLit(ref v) if v.len() == 2));
    }

    #[test]
    fn map_com_chave_float_produz_erro() {
        let source = "function main(args: {string}): integer\n\
             \x20   local m: {float: integer} = {}\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("chave de `map`") && e.message.contains("float"))
        );
    }

    #[test]
    fn record_completo_e_aceito_com_contexto() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1, y = 2}\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    // ---- T71: `for`-in sobre array e map --------------------------------

    /// Monta um `main` com `corpo` no meio — o formato de quase todo caso
    /// desta seção, onde só o corpo do laço muda.
    fn fonte_main(corpo: &str) -> String {
        format!("function main(args: {{string}}): integer\n{corpo}\n    return 0\nend")
    }

    fn erros_de(corpo: &str) -> Vec<CheckError> {
        check_source(&fonte_main(corpo)).unwrap_err()
    }

    fn contem_erro(corpo: &str, trecho: &str) {
        let errs = erros_de(corpo);
        assert!(
            errs.iter().any(|e| e.message.contains(trecho)),
            "esperava um erro contendo {trecho:?}, obtive: {}",
            errs.iter()
                .map(|e| e.message.clone())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }

    /// O tipo do elemento vem do container, sem anotação nenhuma no fonte.
    #[test]
    fn for_in_infere_o_tipo_do_elemento_do_array() {
        let source = fonte_main(
            "    local v: {integer} = {1, 2}\n\
             \x20   local s: integer = 0\n\
             \x20   for x in v do\n\
             \x20       s = s + x\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// Sobre um map, os dois nomes recebem tipos **diferentes** — chave e
    /// valor —, e é a ordem das declarações que decide qual é qual.
    #[test]
    fn for_in_liga_chave_e_valor_com_os_tipos_do_map() {
        let source = fonte_main(
            "    local m: {string: integer} = {[\"a\"] = 1}\n\
             \x20   local s: integer = 0\n\
             \x20   local t: string = \"\"\n\
             \x20   for k, n in m do\n\
             \x20       s = s + n\n\
             \x20       t = k\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// As variáveis do laço não vazam para fora dele — mesmo escopo do `for`
    /// numérico.
    #[test]
    fn variavel_do_for_in_nao_vaza_para_fora_do_laco() {
        contem_erro(
            "    local v: {integer} = {1}\n\
             \x20   for x in v do\n\
             \x20   end\n\
             \x20   local y: integer = x",
            "'x' não foi declarado",
        );
    }

    /// `for v in v do` enxerga o `v` **de fora**: o container é tipado antes
    /// de qualquer nome do laço entrar em escopo.
    #[test]
    fn container_e_tipado_antes_de_a_variavel_entrar_em_escopo() {
        let source = fonte_main(
            "    local v: {integer} = {1}\n\
             \x20   local s: integer = 0\n\
             \x20   for v in v do\n\
             \x20       s = s + v\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn for_in_sobre_array_com_dois_nomes_produz_erro() {
        contem_erro(
            "    local v: {integer} = {1}\n\
             \x20   for k, x in v do\n\
             \x20   end",
            "liga um nome (o elemento)",
        );
    }

    #[test]
    fn for_in_sobre_map_com_um_nome_produz_erro() {
        contem_erro(
            "    local m: {string: integer} = {[\"a\"] = 1}\n\
             \x20   for x in m do\n\
             \x20   end",
            "liga dois nomes (chave e valor)",
        );
    }

    #[test]
    fn for_in_sobre_escalar_produz_erro() {
        contem_erro(
            "    local n: integer = 3\n\
             \x20   for x in n do\n\
             \x20   end",
            "itera sobre array (`{T}`) ou map (`{K: V}`), encontrado integer",
        );
    }

    /// Anotar a variável com outro tipo é um engano sobre o que o container
    /// contém — e não há coerção aqui, nem a de `integer`→`float`.
    #[test]
    fn anotacao_divergente_na_variavel_do_for_in_produz_erro() {
        contem_erro(
            "    local v: {integer} = {1}\n\
             \x20   for x: float in v do\n\
             \x20   end",
            "o elemento iterado tem tipo integer, mas 'x' foi declarado como float",
        );
    }

    /// `for k, k in m do` liga os dois nomes pelo **mesmo** padrão do `for`
    /// do Rust, onde repetir um nome é `identifier bound more than once` —
    /// erro do `rustc`, em inglês. Recusado aqui antes disso.
    #[test]
    fn nomes_repetidos_no_for_in_produzem_erro() {
        contem_erro(
            "    local m: {string: integer} = {[\"a\"] = 1}\n\
             \x20   for k, k in m do\n\
             \x20   end",
            "'k' aparece duas vezes nas variáveis do `for`-in",
        );
    }

    #[test]
    fn variavel_opcional_no_for_in_produz_erro() {
        contem_erro(
            "    local v: {integer} = {1}\n\
             \x20   for x? in v do\n\
             \x20   end",
            "não pode ser opcional",
        );
    }

    /// Iterar um `{T}?` exige o container presente (T68).
    #[test]
    fn for_in_sobre_opcional_produz_erro_que_ensina_o_teste() {
        let errs = erros_de(
            "    local v: {integer}? = nil\n\
             \x20   for x in v do\n\
             \x20   end",
        );
        assert!(!errs.is_empty(), "esperava erro ao iterar sobre opcional");
    }

    /// `break`/`continue` (T63) contam o `for`-in como laço: `loop_depth`
    /// sobe pelo corpo como em qualquer outro.
    #[test]
    fn break_e_continue_valem_dentro_do_for_in() {
        let source = fonte_main(
            "    local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       if x == 1 then\n\
             \x20           continue\n\
             \x20       end\n\
             \x20       break\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// Iterar sobre uma **chamada** não passa pela checagem de mutação: o
    /// temporário não tem nome que o corpo possa alcançar.
    #[test]
    fn iterar_sobre_chamada_permite_mutar_outros_containers() {
        let source = "function nums(): {integer}\n\
             \x20   return {1, 2}\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer} = {9}\n\
             \x20   for x in nums() do\n\
             \x20       v[1] = x\n\
             \x20   end\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// Sombrear o nome do container é aceito — declarar não é mutar. Fixa o
    /// lado permissivo da varredura sem escopo (ADR 0024).
    #[test]
    fn sombrear_o_nome_do_container_e_permitido() {
        let source = fonte_main(
            "    local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       local v: integer = x\n\
             \x20       print(\"v: \" .. v)\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    /// E o lado conservador do mesmo desenho: escrever no `v` **sombreado**
    /// é recusado como se fosse o container, porque a varredura roda antes da
    /// tipagem e não tem escopo. Documentado no ADR 0024 — o teste existe
    /// para que a troca por uma varredura com escopo seja uma mudança
    /// **visível**, e não um efeito colateral silencioso.
    #[test]
    fn escrever_no_container_sombreado_e_recusado_conservadoramente() {
        contem_erro(
            "    local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       local v: {integer} = {9}\n\
             \x20       v[1] = x\n\
             \x20   end",
            "não é possível modificar 'v' dentro do `for`-in",
        );
    }

    /// Mutar **outro** container dentro do laço é legítimo — a checagem é
    /// sobre o container iterado, não sobre escrita em geral.
    #[test]
    fn mutar_outro_container_dentro_do_for_in_e_permitido() {
        let source = fonte_main(
            "    local v: {integer} = {1, 2}\n\
             \x20   local w: {integer} = {0, 0}\n\
             \x20   for x in v do\n\
             \x20       w[1] = x\n\
             \x20   end",
        );
        check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn record_incompleto_produz_erro() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1}\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("falta o campo 'y'"))
        );
    }

    #[test]
    fn record_com_campo_extra_produz_erro() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1, z = 2}\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("campo 'z' não existe"))
        );
    }

    #[test]
    fn record_sem_contexto_produz_erro() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p = {x = 1}\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("inferir o tipo do record"))
        );
    }

    #[test]
    fn record_com_nome_reservado_do_rust_produz_erro() {
        let source = "record String\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("nome reservado")));
    }

    #[test]
    fn record_recursivo_direto_produz_erro() {
        let source = "record No\n\
             \x20   valor: integer\n\
             \x20   prox: No\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("recursivo")));
    }

    #[test]
    fn record_recursivo_indireto_produz_erro() {
        let source = "record A\n\
             \x20   b: B\n\
             end\n\
             record B\n\
             \x20   a: A\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("recursivo")));
    }

    #[test]
    fn record_com_array_do_proprio_tipo_e_aceito() {
        // Diferente de `prox: No` (campo direto, recursão real — rejeitada
        // acima), `filhos: {No}` é indireção via `Vec<No>`, que tem tamanho
        // finito: não é recursão infinita e precisa ser aceito.
        let source = "record No\n\
             \x20   valor: integer\n\
             \x20   filhos: {No}\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn record_contendo_campo_array_e_aceito() {
        let source = "record Lista\n\
             \x20   itens: {integer}\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local l: Lista = {itens = {1, 2, 3}}\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn indexacao_de_array_e_aceita() {
        let typed = typed_value_of("({1, 2, 3})[1]");
        assert_eq!(typed.ty, Type::Integer);
        assert!(matches!(typed.kind, TypedExpKind::Index { .. }));
    }

    #[test]
    fn indice_de_array_nao_integer_produz_erro() {
        let errs = exp_errors_of(r#"({1, 2, 3})["a"]"#);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("índice incompatível"))
        );
    }

    #[test]
    fn acesso_a_campo_de_record_e_aceito() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1, y = 2}\n\
             \x20   return p.x\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn acesso_a_campo_inexistente_produz_erro() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1}\n\
             \x20   return p.z\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("não tem campo 'z'"))
        );
    }

    #[test]
    fn hash_de_array_e_de_string_resulta_integer() {
        // O parser ainda não produz `#` como prefixo de expressão nesta
        // fase (PRD.md, T29) — AST montada à mão, como o restante da suíte
        // "montada à mão" já faz para construções que o parser não emite.
        let loc = Loc { line: 1, col: 1 };
        for operand in [
            Exp::ExpInitList {
                loc,
                fields: vec![
                    ast::Field {
                        loc,
                        name: ast::FieldName::None,
                        exp: Exp::ExpInteger { loc, value: 1 },
                    },
                    ast::Field {
                        loc,
                        name: ast::FieldName::None,
                        exp: Exp::ExpInteger { loc, value: 2 },
                    },
                ],
            },
            Exp::ExpString {
                loc,
                value: "abc".to_string(),
            },
        ] {
            let program: Program = vec![TopLevel::TopLevelFunc {
                loc,
                islocal: false,
                name: "main".to_string(),
                params: vec![Decl {
                    loc,
                    name: "args".to_string(),
                    r#type: Some(ast::Type::TypeArray {
                        loc,
                        subtype: Box::new(ast::Type::TypeString { loc }),
                    }),
                    option: false,
                }],
                rettypes: vec![ast::Type::TypeInteger { loc }],
                block: Stat::StatBlock {
                    loc,
                    stats: vec![Stat::StatReturn {
                        loc,
                        exps: vec![Exp::ExpUnop {
                            loc,
                            op: "#".to_string(),
                            exp: Box::new(operand),
                        }],
                    }],
                },
            }];
            check(&program).unwrap_or_else(|errs| {
                panic!(
                    "esperava sucesso, obteve erros: {}",
                    errs.iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            });
        }
    }

    #[test]
    fn hash_de_map_da_o_numero_de_entradas() {
        // Até a T117 era erro; desde a T118 `#m` é integer.
        let loc = Loc { line: 1, col: 1 };
        let program: Program = vec![TopLevel::TopLevelFunc {
            loc,
            islocal: false,
            name: "main".to_string(),
            params: vec![Decl {
                loc,
                name: "args".to_string(),
                r#type: Some(ast::Type::TypeArray {
                    loc,
                    subtype: Box::new(ast::Type::TypeString { loc }),
                }),
                option: false,
            }],
            rettypes: vec![ast::Type::TypeInteger { loc }],
            block: Stat::StatBlock {
                loc,
                stats: vec![
                    Stat::StatDecl {
                        loc,
                        decls: vec![Decl {
                            loc,
                            name: "m".to_string(),
                            r#type: Some(ast::Type::TypeMap {
                                loc,
                                keystype: Box::new(ast::Type::TypeString { loc }),
                                valuestype: Box::new(ast::Type::TypeInteger { loc }),
                            }),
                            option: false,
                        }],
                        exps: vec![Exp::ExpInitList {
                            loc,
                            fields: vec![],
                        }],
                    },
                    Stat::StatReturn {
                        loc,
                        exps: vec![Exp::ExpUnop {
                            loc,
                            op: "#".to_string(),
                            exp: Box::new(Exp::ExpVar {
                                loc,
                                var: Box::new(Var::VarName {
                                    loc,
                                    name: "m".to_string(),
                                }),
                            }),
                        }],
                    },
                ],
            },
        }];
        let checked = check(&program).expect("`#` sobre map tipa desde a T118");
        let TypedTopLevel::Func { body, .. } = &checked.program[0] else {
            panic!("esperava a função main");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava bloco");
        };
        let TypedStat::Return { exps, .. } = &stats[1] else {
            panic!("esperava return");
        };
        assert_eq!(exps[0].ty, Type::Integer);
    }

    #[test]
    fn atribuicao_a_indice_de_array_e_aceita() {
        let source = "record Caixa\n\
             \x20   itens: {integer}\n\
             end\n\
             function altera(c: Caixa): integer\n\
             \x20   c.itens[1] = 9\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn atribuicao_a_campo_de_record_e_aceita() {
        let source = "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto = {x = 1}\n\
             \x20   p.x = 2\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn parametro_composto_aceita_atribuicao_indexada() {
        let source = "function altera(xs: {integer}): integer\n\
             \x20   xs[1] = 9\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
    }

    #[test]
    fn atribuicao_ao_parametro_composto_inteiro_produz_erro() {
        let source = "function troca(xs: {integer}): integer\n\
             \x20   xs = {1, 2}\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("parâmetro composto"))
        );
    }

    #[test]
    fn atribuicao_a_parametro_escalar_continua_rejeitada() {
        let source = "function f(x: integer): integer\n\
             \x20   x = 1\n\
             \x20   return x\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(errs.iter().any(|e| e.message.contains("parâmetro")));
    }

    #[test]
    fn passar_mesma_variavel_composta_duas_vezes_produz_erro() {
        let source = "function f(xs: {integer}, ys: {integer}): integer\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local xs: {integer} = {1, 2}\n\
             \x20   return f(xs, xs)\n\
             end";
        let errs = check_source(source).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("empréstimo mutável duplicado"))
        );
    }

    #[test]
    fn passar_array_composto_a_funcao_marca_variavel_como_mutavel() {
        let source = "function main(args: {string}): integer\n\
             \x20   local xs: {integer} = {1, 2}\n\
             \x20   local descartado: integer = usa(xs)\n\
             \x20   return 0\n\
             end\n\
             function usa(xs: {integer}): integer\n\
             \x20   return 0\n\
             end";
        let stats = typed_body_stats(source);
        let TypedStat::Decl { name, mutable, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl");
        };
        assert_eq!(name, "xs");
        assert!(
            *mutable,
            "xs é passada por valor composto a `usa` → marcada mutável (uso sob &mut)"
        );
    }

    // ---- T61: tipos de bitwise e `//` -----------------------------------

    /// Tipo da expressão do primeiro `local` do corpo de `main` — atalho
    /// para afirmar sobre o resultado de um operador sem desmontar a AST
    /// tipada inteira.
    fn tipo_do_primeiro_local(source: &str) -> Type {
        let stats = typed_body_stats(source);
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava TypedStat::Decl, obteve {:?}", stats[0]);
        };
        value.ty.clone()
    }

    fn fonte_com_local(exp: &str) -> String {
        format!("function main(args: {{string}}): integer\n    local a = {exp}\n    return 0\nend")
    }

    #[test]
    fn bitwise_entre_inteiros_resulta_integer() {
        for exp in ["1 & 2", "1 | 2", "1 ~ 2", "1 << 2", "1 >> 2", "~1"] {
            assert_eq!(
                tipo_do_primeiro_local(&fonte_com_local(exp)),
                Type::Integer,
                "`{exp}` deveria resultar integer"
            );
        }
    }

    /// Divergência deliberada de `checker.lua:1097-1109`, que coage float
    /// para integer: aqui o erro chega em português, em vez de truncar em
    /// silêncio (PRD.md, T61).
    #[test]
    fn bitwise_com_float_produz_erro_em_portugues() {
        for exp in ["1.5 & 2", "2 | 1.5", "1.5 ~ 2", "1.5 << 2", "1 >> 1.5"] {
            let errs = check_source(&fonte_com_local(exp)).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("precisa ser integer")),
                "`{exp}` deveria acusar operando não-integer, obteve {errs:?}"
            );
        }
    }

    #[test]
    fn bitwise_not_unario_com_float_produz_erro() {
        let errs = check_source(&fonte_com_local("~1.5")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("`~` precisa ser integer"))
        );
    }

    #[test]
    fn bitwise_com_string_produz_erro() {
        let errs = check_source(&fonte_com_local("\"a\" & 1")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("precisa ser integer"))
        );
    }

    #[test]
    fn divisao_inteira_segue_a_regra_aritmetica_dos_demais() {
        assert_eq!(
            tipo_do_primeiro_local(&fonte_com_local("7 // 2")),
            Type::Integer
        );
        for exp in ["7.0 // 2", "7 // 2.0", "7.0 // 2.0"] {
            assert_eq!(
                tipo_do_primeiro_local(&fonte_com_local(exp)),
                Type::Float,
                "`{exp}` deveria promover a float"
            );
        }
    }

    #[test]
    fn divisao_inteira_com_string_produz_erro_de_operando_numerico() {
        let errs = check_source(&fonte_com_local("\"a\" // 2")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("precisa ser numérico"))
        );
    }

    /// `~` desambigua pelo número de operandos: binário é XOR, prefixo é NOT
    /// — os dois no mesmo programa, para provar que o checker não confunde.
    #[test]
    fn til_binario_e_unario_convivem_no_mesmo_programa() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local x = 5 ~ 3\n\
             \x20   local y = ~0\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::Decl { value: x, .. } = &stats[0] else {
            panic!("esperava Decl");
        };
        assert!(matches!(
            x.kind,
            TypedExpKind::Binop {
                op: BinOp::BXor,
                ..
            }
        ));
        let TypedStat::Decl { value: y, .. } = &stats[1] else {
            panic!("esperava Decl");
        };
        assert!(matches!(
            y.kind,
            TypedExpKind::Unop { op: UnOp::BNot, .. }
        ));
    }

    /// T63: dentro de laço, `continue` vira `TypedStat::Continue` — em
    /// `while` e em `for`, que é onde `loop_depth` é incrementado.
    #[test]
    fn continue_dentro_de_laco_e_aceito() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   while true do\n\
             \x20       continue\n\
             \x20   end\n\
             \x20   for i = 1, 3 do\n\
             \x20       continue\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::While { block, .. } = &stats[0] else {
            panic!("esperava While");
        };
        let TypedStat::Block { stats: corpo, .. } = block.as_ref() else {
            panic!("esperava Block");
        };
        assert!(matches!(corpo[0], TypedStat::Continue { .. }));
        let TypedStat::For { block, .. } = &stats[1] else {
            panic!("esperava For");
        };
        let TypedStat::Block { stats: corpo, .. } = block.as_ref() else {
            panic!("esperava Block");
        };
        assert!(matches!(corpo[0], TypedStat::Continue { .. }));
    }

    /// Fora de laço é erro claro em português, com a mesma forma da mensagem
    /// de `break` — a checagem é literalmente a mesma.
    #[test]
    fn continue_fora_de_laco_e_erro_claro() {
        let erros = check_source(
            "function main(args: {string}): integer\n\
             \x20   continue\n\
             \x20   return 0\n\
             end",
        )
        .expect_err("esperava erro");
        assert!(
            erros
                .iter()
                .any(|e| e.to_string().contains("`continue` fora de um laço")),
            "{erros:?}"
        );
    }

    /// T64: `repeat` deixou de ser rejeitado ("não é suportado nesta fase")
    /// e passou a produzir `TypedStat::Repeat`, com a condição tipada como
    /// `Boolean` — a mesma exigência do `while` (ADR 0005: sem truthy).
    #[test]
    fn repeat_produz_typed_repeat_com_condicao_boolean() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local n: integer = 0\n\
             \x20   repeat\n\
             \x20       n = n + 1\n\
             \x20   until n > 3\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::Repeat {
            block, condition, ..
        } = &stats[1]
        else {
            panic!("esperava TypedStat::Repeat, obteve {:?}", stats[1]);
        };
        assert_eq!(condition.ty, Type::Boolean);
        let TypedStat::Block { stats: corpo, .. } = block.as_ref() else {
            panic!("esperava Block");
        };
        assert_eq!(corpo.len(), 1);
    }

    /// A armadilha da T64: em Lua a condição do `until` enxerga os `local`
    /// declarados no corpo, o que obriga o escopo do bloco a fechar
    /// **depois** de a condição ser tipada. Se `check_repeat` delegasse o
    /// corpo a `check_stat` (que fecha o escopo ao sair do `StatBlock`),
    /// este caso falharia com "nome não declarado".
    #[test]
    fn until_enxerga_local_declarado_no_corpo() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local n: integer = 0\n\
             \x20   repeat\n\
             \x20       local x: integer = n * 2\n\
             \x20       n = n + 1\n\
             \x20   until x > 10\n\
             \x20   return 0\n\
             end",
        );
        assert!(matches!(stats[1], TypedStat::Repeat { .. }), "{stats:?}");
    }

    /// O outro lado da mesma moeda: o escopo **fecha**. O `local` do corpo
    /// não vaza para depois do laço, senão o `repeat` estaria declarando no
    /// escopo de fora.
    #[test]
    fn local_do_corpo_nao_vaza_para_depois_do_repeat() {
        let erros = check_source(
            "function main(args: {string}): integer\n\
             \x20   repeat\n\
             \x20       local x: integer = 1\n\
             \x20   until true\n\
             \x20   return x\n\
             end",
        )
        .expect_err("esperava erro");
        assert!(
            erros
                .iter()
                .any(|e| e.to_string().contains("'x' não foi declarado")),
            "{erros:?}"
        );
    }

    /// Condição não-boolean é erro claro em português, nomeando `until` —
    /// não `repeat` — porque é a palavra que o usuário escreveu antes dela.
    #[test]
    fn until_com_condicao_nao_boolean_e_erro_claro() {
        let erros = check_source(
            "function main(args: {string}): integer\n\
             \x20   repeat\n\
             \x20   until 1\n\
             \x20   return 0\n\
             end",
        )
        .expect_err("esperava erro");
        assert!(
            erros
                .iter()
                .any(|e| e.to_string().contains("condição do `until`")),
            "{erros:?}"
        );
    }

    /// O corpo do `repeat` é laço para efeito de `loop_depth`: `break` e
    /// `continue` dentro dele são aceitos sem caso especial (ADR 0023).
    #[test]
    fn break_e_continue_dentro_de_repeat_sao_aceitos() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local n: integer = 0\n\
             \x20   repeat\n\
             \x20       n = n + 1\n\
             \x20       if n == 1 then\n\
             \x20           continue\n\
             \x20       end\n\
             \x20       break\n\
             \x20   until true\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::Repeat { block, .. } = &stats[1] else {
            panic!("esperava Repeat");
        };
        let TypedStat::Block { stats: corpo, .. } = block.as_ref() else {
            panic!("esperava Block");
        };
        assert!(matches!(corpo[2], TypedStat::Break { .. }), "{corpo:?}");
    }

    /// Depois do laço fechado `loop_depth` voltou a zero: um `continue` ali
    /// é erro, mesmo havendo um laço antes no mesmo corpo.
    #[test]
    fn continue_depois_do_laco_e_erro_claro() {
        let erros = check_source(
            "function main(args: {string}): integer\n\
             \x20   while false do\n\
             \x20   end\n\
             \x20   continue\n\
             \x20   return 0\n\
             end",
        )
        .expect_err("esperava erro");
        assert!(
            erros
                .iter()
                .any(|e| e.to_string().contains("`continue` fora de um laço")),
            "{erros:?}"
        );
    }

    // ---- T65: retornos múltiplos ----------------------------------------

    /// Os comandos do corpo da função de nome `name` — `typed_body_stats`
    /// assume a primeira função do programa, e os testes de retorno múltiplo
    /// precisam olhar a `main` de um programa que declara `divmod` antes.
    fn typed_stats_da_funcao(source: &str, name: &str) -> Vec<TypedStat> {
        let typed = check_source(source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let body = typed
            .iter()
            .find_map(|top| match top {
                TypedTopLevel::Func { name: n, body, .. } if n == name => Some(body.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("esperava a função '{name}' no programa tipado"));
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava TypedStat::Block como corpo");
        };
        stats.clone()
    }

    const DIVMOD: &str = "function divmod(a: integer, b: integer): integer, integer\n\
                          \x20   return a // b, a % b\n\
                          end\n";

    /// O caso central da T65: uma assinatura com dois retornos tipa, e os
    /// dois tipos chegam ao programa tipado.
    #[test]
    fn funcao_com_dois_retornos_tipa() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   return 0\n\
             end"
        );
        let typed = check_source(&source).unwrap_or_else(|errs| {
            panic!(
                "esperava sucesso, obteve erros: {}",
                errs.iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        let TypedTopLevel::Func { name, rettypes, .. } = &typed[0] else {
            panic!("esperava TypedTopLevel::Func");
        };
        assert_eq!(name, "divmod");
        assert_eq!(rettypes, &vec![Type::Integer, Type::Integer]);
    }

    /// `return` com menos valores que a assinatura reusa, sem mudança, a
    /// checagem de aridade que já existia.
    #[test]
    fn return_com_aridade_menor_produz_erro_claro() {
        let source = "function divmod(a: integer, b: integer): integer, integer\n\
                      \x20   return a // b\n\
                      end\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let erros = check_source(source).expect_err("esperava erro");
        assert!(
            erros.iter().any(|e| e
                .to_string()
                .contains("retornou 1 valor(es), mas a função espera 2")),
            "{erros:?}"
        );
    }

    /// E com valores demais, idem.
    #[test]
    fn return_com_aridade_maior_produz_erro_claro() {
        let source = "function f(): integer\n\
                      \x20   return 1, 2\n\
                      end\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let erros = check_source(source).expect_err("esperava erro");
        assert!(
            erros.iter().any(|e| e
                .to_string()
                .contains("retornou 2 valor(es), mas a função espera 1")),
            "{erros:?}"
        );
    }

    /// Cada valor é conferido contra o tipo na sua posição, não só o
    /// primeiro.
    #[test]
    fn tipo_incompativel_no_segundo_retorno_produz_erro_claro() {
        let source = "function f(): integer, string\n\
                      \x20   return 1, 2\n\
                      end\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let erros = check_source(source).expect_err("esperava erro");
        assert!(
            erros.iter().any(|e| e
                .to_string()
                .contains("retorno incompatível: esperado string, encontrado integer")),
            "{erros:?}"
        );
    }

    /// Chamada de dois retornos em posição escalar ajusta para o primeiro
    /// valor: o tipo é o do primeiro retorno e o nó vira um `Adjust`.
    #[test]
    fn chamada_de_dois_retornos_em_posicao_escalar_ajusta_para_o_primeiro() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   local q: integer = divmod(7, 2)\n\
             \x20   return q\n\
             end"
        );
        let stats = typed_stats_da_funcao(&source, "main");
        let TypedStat::Decl { ty, value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(ty, &Type::Integer);
        assert_eq!(value.ty, Type::Integer);
        let TypedExpKind::Adjust(inner) = &value.kind else {
            panic!("esperava Adjust, obteve {:?}", value.kind);
        };
        assert!(
            matches!(&inner.kind, TypedExpKind::Call { .. }),
            "{:?}",
            inner.kind
        );
    }

    /// Chamada de retorno único não ganha envelope nenhum — o caso comum
    /// continua exatamente como era.
    #[test]
    fn chamada_de_retorno_unico_nao_ganha_ajuste() {
        let source = "function f(): integer\n\
                      \x20   return 1\n\
                      end\n\
                      function main(args: {string}): integer\n\
                      \x20   local x: integer = f()\n\
                      \x20   return x\n\
                      end";
        let stats = typed_stats_da_funcao(source, "main");
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava Decl");
        };
        assert!(
            matches!(&value.kind, TypedExpKind::Call { .. }),
            "{:?}",
            value.kind
        );
    }

    /// Chamada como comando descarta os dois retornos e não passa pelo
    /// ajuste — quem ajusta é a posição de expressão.
    #[test]
    fn chamada_de_dois_retornos_como_comando_nao_ganha_ajuste() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   divmod(7, 2)\n\
             \x20   return 0\n\
             end"
        );
        let stats = typed_stats_da_funcao(&source, "main");
        let TypedStat::Call { call, .. } = &stats[0] else {
            panic!("esperava Call, obteve {:?}", stats[0]);
        };
        assert!(
            matches!(&call.kind, TypedExpKind::Call { .. }),
            "{:?}",
            call.kind
        );
    }

    /// O ajuste vale em qualquer posição de expressão, não só no `local`:
    /// dentro de um operador o valor usado é o primeiro retorno.
    #[test]
    fn ajuste_vale_dentro_de_expressao() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   return divmod(7, 2) + 1\n\
             end"
        );
        let stats = typed_stats_da_funcao(&source, "main");
        let TypedStat::Return { exps, .. } = &stats[0] else {
            panic!("esperava Return");
        };
        let TypedExpKind::Binop { lhs, .. } = &exps[0].kind else {
            panic!("esperava Binop");
        };
        assert!(
            matches!(&lhs.kind, TypedExpKind::Adjust(_)),
            "{:?}",
            lhs.kind
        );
    }

    /// `ExpExtra` — o nó que a AST expõe desde a Fase 0 — deixa de ser
    /// rejeitado e passa a ser tipado pelo tipo do enésimo retorno.
    #[test]
    fn exp_extra_tipa_pelo_enesimo_retorno() {
        let source = "function f(): integer, string\n\
                      \x20   return 1, \"a\"\n\
                      end\n\
                      function main(args: {string}): integer\n\
                      \x20   return 0\n\
                      end";
        let typed = check_source(source).expect("esperava sucesso");
        assert_eq!(typed.len(), 2);

        // O parser não produz `ExpExtra` a partir do fonte; o nó é montado
        // aqui para exercitar o braço do checker.
        let loc = Loc { line: 1, col: 1 };
        let chamada = ast::Exp::ExpCall {
            loc,
            exp: Box::new(ast::Exp::ExpVar {
                loc,
                var: Box::new(ast::Var::VarName {
                    loc,
                    name: "f".to_string(),
                }),
            }),
            args: ast::Args::ArgsFunc { loc, args: vec![] },
        };
        let fonte = ast::Exp::ExpExtra {
            loc,
            exp: Box::new(chamada),
            index: 1,
            r#type: None,
        };

        let mut checker = Checker::new();
        checker.st.add_symbol(
            "f",
            Type::Function {
                params: vec![],
                rettypes: vec![Type::Integer, Type::String],
            },
            SymbolKind::Global,
            loc,
        );
        let typed_exp = checker.check_exp(&fonte, None).expect("esperava sucesso");
        assert_eq!(typed_exp.ty, Type::String);
        assert!(
            matches!(&typed_exp.kind, TypedExpKind::Extra { index: 1, .. }),
            "{:?}",
            typed_exp.kind
        );
    }

    /// Repassar uma chamada de dois retornos num `return` de dois retornos
    /// **não** expande a lista: a chamada em posição de expressão ajusta
    /// para o primeiro valor (a regra desta tarefa), e a aridade acusa a
    /// diferença com erro claro. A expansão do Lua fica fora do escopo da
    /// T65 — o que importa aqui é que o caso não passa em silêncio nem
    /// panica.
    #[test]
    fn repassar_chamada_de_dois_retornos_no_return_produz_erro_claro() {
        let source = format!(
            "{DIVMOD}\
             function repassa(a: integer, b: integer): integer, integer\n\
             \x20   return divmod(a, b)\n\
             end\n\
             function main(args: {{string}}): integer\n\
             \x20   return 0\n\
             end"
        );
        let erros = check_source(&source).expect_err("esperava erro");
        assert!(
            erros.iter().any(|e| e
                .to_string()
                .contains("retornou 1 valor(es), mas a função espera 2")),
            "{erros:?}"
        );
    }

    /// Índice além da assinatura é erro claro, não `panic` nem silêncio.
    #[test]
    fn exp_extra_com_indice_alem_da_assinatura_produz_erro_claro() {
        let loc = Loc { line: 1, col: 1 };
        let chamada = ast::Exp::ExpCall {
            loc,
            exp: Box::new(ast::Exp::ExpVar {
                loc,
                var: Box::new(ast::Var::VarName {
                    loc,
                    name: "f".to_string(),
                }),
            }),
            args: ast::Args::ArgsFunc { loc, args: vec![] },
        };
        let fonte = ast::Exp::ExpExtra {
            loc,
            exp: Box::new(chamada),
            index: 5,
            r#type: None,
        };

        let mut checker = Checker::new();
        checker.st.add_symbol(
            "f",
            Type::Function {
                params: vec![],
                rettypes: vec![Type::Integer, Type::String],
            },
            SymbolKind::Global,
            loc,
        );
        assert!(checker.check_exp(&fonte, None).is_none());
        assert!(
            checker
                .errors
                .iter()
                .any(|e| e.to_string().contains("valor(es) de retorno")),
            "{:?}",
            checker.errors
        );
    }
    // ---- T67: multi-assign e declaração múltipla -----------------------

    /// O caso central da tarefa: `local q, r = divmod(7, 2)` desestrutura a
    /// tupla da T66 — dois alvos, tipados pelos dois retornos da assinatura.
    #[test]
    fn declaracao_multipla_desestrutura_chamada_de_dois_retornos() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   local q, r = divmod(7, 2)\n\
             \x20   return q + r\n\
             end"
        );
        let stats = typed_stats_da_funcao(&source, "main");
        let TypedStat::DeclMulti {
            targets, values, ..
        } = &stats[0]
        else {
            panic!("esperava DeclMulti, obteve {:?}", stats[0]);
        };
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].name, "q");
        assert_eq!(targets[0].ty, Type::Integer);
        assert_eq!(targets[1].name, "r");
        assert_eq!(targets[1].ty, Type::Integer);
        // Os dois alvos ganham `decl_id` distintos — é o que permite o
        // fix-up marcar um como `mut` sem marcar o outro.
        assert_ne!(targets[0].decl_id, targets[1].decl_id);
        // A chamada entra crua, sem `Adjust`: é a tupla inteira que é
        // desestruturada, não o primeiro valor.
        let TypedMultiValues::Call(call) = values else {
            panic!("esperava desestruturação de chamada, obteve {values:?}");
        };
        assert!(matches!(call.kind, TypedExpKind::Call { .. }));
    }

    /// A outra forma: uma expressão por alvo.
    #[test]
    fn declaracao_multipla_por_lista_de_valores() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local a: integer, b: string = 1, \"x\"\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::DeclMulti {
            targets, values, ..
        } = &stats[0]
        else {
            panic!("esperava DeclMulti, obteve {:?}", stats[0]);
        };
        assert_eq!(targets[0].ty, Type::Integer);
        assert_eq!(targets[1].ty, Type::String);
        let TypedMultiValues::List(exps) = values else {
            panic!("esperava lista de valores, obteve {values:?}");
        };
        assert_eq!(exps.len(), 2);
    }

    /// Sem anotação, o tipo de cada alvo vem do valor correspondente — não
    /// do primeiro nem de uma unificação entre eles.
    #[test]
    fn declaracao_multipla_sem_anotacao_infere_cada_alvo_do_seu_valor() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local a, b = 1, \"x\"\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::DeclMulti { targets, .. } = &stats[0] else {
            panic!("esperava DeclMulti, obteve {:?}", stats[0]);
        };
        assert_eq!(targets[0].ty, Type::Integer);
        assert_eq!(targets[1].ty, Type::String);
    }

    /// `a, b = b, a` tipa e produz dois alvos. A ordem de avaliação é
    /// responsabilidade do codegen; aqui o que importa é o nó.
    #[test]
    fn atribuicao_multipla_tipa_o_swap() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local a: integer = 1\n\
             \x20   local b: integer = 2\n\
             \x20   a, b = b, a\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::AssignMulti { targets, .. } = &stats[2] else {
            panic!("esperava AssignMulti, obteve {:?}", stats[2]);
        };
        assert_eq!(
            targets,
            &vec![
                TypedLValue::Name("a".to_string()),
                TypedLValue::Name("b".to_string())
            ]
        );
    }

    /// A exigência explícita da tarefa: o fix-up marca **todos** os alvos
    /// da atribuição múltipla, não só o primeiro.
    #[test]
    fn atribuicao_multipla_marca_todos_os_alvos_como_mutaveis() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local a: integer = 1\n\
             \x20   local b: integer = 2\n\
             \x20   local c: integer = 3\n\
             \x20   a, b = b, a\n\
             \x20   return 0\n\
             end",
        );
        for (i, esperado) in [true, true, false].iter().enumerate() {
            let TypedStat::Decl { mutable, name, .. } = &stats[i] else {
                panic!("esperava Decl, obteve {:?}", stats[i]);
            };
            assert_eq!(mutable, esperado, "mutabilidade errada em '{name}'");
        }
    }

    /// O mesmo para os alvos de uma **declaração** múltipla: quem é
    /// reatribuído depois sai mutável, quem não é não sai.
    #[test]
    fn declaracao_multipla_marca_so_o_alvo_reatribuido() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local a: integer, b: integer = 1, 2\n\
             \x20   a = 3\n\
             \x20   return b\n\
             end",
        );
        let TypedStat::DeclMulti { targets, .. } = &stats[0] else {
            panic!("esperava DeclMulti, obteve {:?}", stats[0]);
        };
        assert!(targets[0].mutable, "'a' é reatribuído e devia sair mutável");
        assert!(!targets[1].mutable, "'b' nunca é reatribuído");
    }

    /// Aridade incompatível entre alvos e a chamada dá erro claro — Titan
    /// não preenche o que falta com `nil` como o Lua faz.
    #[test]
    fn aridade_incompativel_com_a_chamada_produz_erro_claro() {
        let source = format!(
            "{DIVMOD}\
             function main(args: {{string}}): integer\n\
             \x20   local a, b, c = divmod(7, 2)\n\
             \x20   return 0\n\
             end"
        );
        let errs = check_source(&source).unwrap_err();
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("3 alvo(s), mas a chamada produz 2 valor(es)")),
            "{errs:?}"
        );
    }

    /// Aridade incompatível na forma de lista, nos dois sentidos.
    #[test]
    fn aridade_incompativel_na_lista_produz_erro_claro() {
        for (fonte, trecho) in [
            (
                "function main(args: {string}): integer\n\
                 \x20   local a: integer = 1\n\
                 \x20   local b: integer = 2\n\
                 \x20   a, b = 1\n\
                 \x20   return 0\n\
                 end",
                "2 alvo(s), mas 1 valor(es)",
            ),
            (
                "function main(args: {string}): integer\n\
                 \x20   local a, b = 1, 2, 3\n\
                 \x20   return 0\n\
                 end",
                "2 alvo(s), mas 3 valor(es)",
            ),
        ] {
            let errs = check_source(fonte).unwrap_err();
            assert!(
                errs.iter().any(|e| e.message.contains(trecho)),
                "esperava '{trecho}', obteve {errs:?}"
            );
        }
    }

    /// Tipo incompatível num alvo específico nomeia **qual** alvo é.
    #[test]
    fn tipo_incompativel_em_alvo_da_declaracao_multipla_nomeia_a_posicao() {
        let errs = check_source(
            "function main(args: {string}): integer\n\
             \x20   local a: integer, b: string = 1, 2\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("2º alvo") && e.message.contains("esperado string")),
            "{errs:?}"
        );
    }

    /// As rejeições de alvo do single-target continuam valendo para cada
    /// alvo da lista — atribuir a uma função não passa a ser permitido por
    /// estar acompanhado.
    #[test]
    fn alvo_invalido_na_atribuicao_multipla_continua_rejeitado() {
        let errs = check_source(
            "function f(): integer\n\
             \x20   return 1\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local a: integer = 1\n\
             \x20   a, f = 1, 2\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("atribuir a uma função")),
            "{errs:?}"
        );
    }

    /// O lado direito de um `local` múltiplo enxerga o escopo de **fora**
    /// da declaração, como em Lua: `local x, y = y, x` lê os homônimos
    /// externos, não os que estão sendo declarados.
    #[test]
    fn lado_direito_do_local_multiplo_enxerga_o_escopo_externo() {
        let stats = typed_body_stats(
            "function main(args: {string}): integer\n\
             \x20   local x: integer = 1\n\
             \x20   local y: string = \"s\"\n\
             \x20   local x: string, y: integer = y, x\n\
             \x20   return 0\n\
             end",
        );
        let TypedStat::DeclMulti { targets, .. } = &stats[2] else {
            panic!("esperava DeclMulti, obteve {:?}", stats[2]);
        };
        assert_eq!(targets[0].ty, Type::String);
        assert_eq!(targets[1].ty, Type::Integer);
    }

    /// Uma chamada de retorno **único** não vira desestruturação: com dois
    /// alvos, a aridade não bate e o erro é claro.
    #[test]
    fn chamada_de_retorno_unico_nao_preenche_dois_alvos() {
        let errs = check_source(
            "function f(): integer\n\
             \x20   return 1\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local a, b = f()\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("2 alvo(s), mas a chamada produz 1 valor(es)")),
            "{errs:?}"
        );
    }

    // ---- T68: `Option`/`?` e narrowing de fluxo -------------------------

    /// Envolve `corpo` num `main` válido — o critério de aceite da T68 é
    /// todo sobre statements dentro de uma função.
    fn em_main(corpo: &str) -> String {
        format!("function main(args: {{string}}): integer\n{corpo}\n    return 0\nend")
    }

    #[test]
    fn t68_local_com_tipo_opcional_e_nil_tipa() {
        let stats = typed_body_stats(&em_main("    local x: integer? = nil"));
        let TypedStat::Decl { ty, value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            *ty,
            Type::Option {
                base: Box::new(Type::Integer)
            }
        );
        // `nil` no destino opcional continua sendo o literal (vira `None` na
        // T69), com o tipo do destino — não um `SomeOf`.
        assert_eq!(value.kind, TypedExpKind::Nil);
        assert_eq!(*ty, value.ty);
    }

    #[test]
    fn t68_valor_do_tipo_base_e_injetado_no_opcional() {
        let stats = typed_body_stats(&em_main("    local x: integer? = 10"));
        let TypedStat::Decl { ty, value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            *ty,
            Type::Option {
                base: Box::new(Type::Integer)
            }
        );
        let TypedExpKind::SomeOf(inner) = &value.kind else {
            panic!("esperava SomeOf, obteve {:?}", value.kind);
        };
        assert_eq!(inner.ty, Type::Integer);
        assert_eq!(inner.kind, TypedExpKind::Integer(10));
    }

    #[test]
    fn t68_usar_opcional_direto_da_erro_claro_sobre_nil() {
        let errs = check_source(&em_main(
            "    local x: integer? = 10\n    local y: integer = x + 1",
        ))
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("'x' é integer? e pode ser nil")
                    && e.message.contains("if x ~= nil then")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_opcional_como_condicao_da_erro_claro() {
        let errs =
            check_source(&em_main("    local b: boolean? = true\n    if b then\n    end"))
                .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_narrowing_dentro_do_if_da_o_tipo_base() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 10\n\
             \x20   if x ~= nil then\n\
             \x20       local y: integer = x + 1\n\
             \x20   end",
        ));
        let TypedStat::If { thens, .. } = &stats[1] else {
            panic!("esperava If, obteve {:?}", stats[1]);
        };
        assert_eq!(thens[0].narrowed, vec!["x".to_string()]);
    }

    /// `nil ~= x` estreita igual a `x ~= nil` — a ordem dos operandos não é
    /// parte da regra.
    #[test]
    fn t68_narrowing_funciona_com_nil_do_lado_esquerdo() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 10\n\
             \x20   if nil ~= x then\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ));
        let TypedStat::If { thens, .. } = &stats[1] else {
            panic!("esperava If, obteve {:?}", stats[1]);
        };
        assert_eq!(thens[0].narrowed, vec!["x".to_string()]);
    }

    /// O critério de aceite em uma linha: o estreitamento **não** vaza para
    /// depois do `if`.
    #[test]
    fn t68_narrowing_nao_vaza_para_depois_do_if() {
        let errs = check_source(&em_main(
            "    local x: integer? = 10\n\
             \x20   if x ~= nil then\n\
             \x20       local dentro: integer = x\n\
             \x20   end\n\
             \x20   local fora: integer = x",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
        // E só o uso de **fora** reclama: o de dentro tipou.
        assert_eq!(errs.len(), 1, "{errs:?}");
    }

    /// Nem para o `else` do mesmo `if`: lá o valor continua podendo ser nil.
    #[test]
    fn t68_narrowing_nao_vaza_para_o_else() {
        let errs = check_source(&em_main(
            "    local x: integer? = 10\n\
             \x20   if x ~= nil then\n\
             \x20   else\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    /// Nem para o ramo `elseif` seguinte, que é um bloco irmão.
    #[test]
    fn t68_narrowing_nao_vaza_para_o_elseif_seguinte() {
        let errs = check_source(&em_main(
            "    local x: integer? = 10\n\
             \x20   if x ~= nil then\n\
             \x20   elseif 1 == 1 then\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    /// O lado direito de um `and` enxerga o que o lado esquerdo estreitou —
    /// senão o idioma mais natural do teste (`x ~= nil and x > 0`) não
    /// tiparia.
    #[test]
    fn t68_narrowing_atravessa_o_and_da_esquerda_para_a_direita() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 10\n\
             \x20   if x ~= nil and x > 0 then\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ));
        let TypedStat::If { thens, .. } = &stats[1] else {
            panic!("esperava If, obteve {:?}", stats[1]);
        };
        assert_eq!(thens[0].narrowed, vec!["x".to_string()]);
    }

    /// Dois opcionais testados no mesmo `and` estreitam os dois.
    #[test]
    fn t68_and_estreita_os_dois_nomes_testados() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 1\n\
             \x20   local y: integer? = 2\n\
             \x20   if x ~= nil and y ~= nil then\n\
             \x20       local s: integer = x + y\n\
             \x20   end",
        ));
        let TypedStat::If { thens, .. } = &stats[2] else {
            panic!("esperava If, obteve {:?}", stats[2]);
        };
        assert_eq!(thens[0].narrowed, vec!["x".to_string(), "y".to_string()]);
    }

    /// `or` não estreita: nenhum dos lados sabe o que o outro testou.
    #[test]
    fn t68_or_nao_estreita() {
        let errs = check_source(&em_main(
            "    local x: integer? = 1\n\
             \x20   if x ~= nil or 1 == 1 then\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    /// Estreitar não impede atribuir: dentro do ramo o nome continua sendo
    /// a mesma declaração, e o fix-up de mutabilidade a alcança.
    #[test]
    fn t68_atribuicao_dentro_do_ramo_estreitado_alcanca_a_declaracao() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       x = 2\n\
             \x20   end",
        ));
        let TypedStat::Decl { mutable, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert!(mutable, "a declaração estreitada deveria sair `mut`");
    }

    #[test]
    fn t68_comparar_opcional_com_nil_e_boolean() {
        let stats = typed_body_stats(&em_main(
            "    local x: integer? = 1\n    local b: boolean = x ~= nil",
        ));
        let TypedStat::Decl { ty, .. } = &stats[1] else {
            panic!("esperava Decl, obteve {:?}", stats[1]);
        };
        assert_eq!(*ty, Type::Boolean);
    }

    /// Comparar um opcional com um valor que não é `nil` é o erro de "usar
    /// sem testar", não o de tipos incomparáveis.
    #[test]
    fn t68_comparar_opcional_com_valor_pede_o_teste() {
        let errs =
            check_source(&em_main("    local x: integer? = 1\n    local b: boolean = x == 10"))
                .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_local_com_interrogacao_no_nome_infere_o_opcional() {
        let stats = typed_body_stats(&em_main("    local x? = 10"));
        let TypedStat::Decl { ty, value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            *ty,
            Type::Option {
                base: Box::new(Type::Integer)
            }
        );
        assert!(matches!(value.kind, TypedExpKind::SomeOf(_)));
    }

    #[test]
    fn t68_local_com_interrogacao_a_partir_de_nil_nao_infere() {
        let errs = check_source(&em_main("    local x? = nil")).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("não dá para inferir")),
            "{errs:?}"
        );
    }

    /// Um `T?` não é inferido por acidente: `local y = x` com `x: integer?`
    /// propagaria a ausência sem o usuário ter pedido.
    #[test]
    fn t68_tipo_opcional_nao_e_inferido_sem_pedir() {
        let errs =
            check_source(&em_main("    local x: integer? = 1\n    local y = x")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("tipo opcional não é inferido")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_parametro_e_retorno_opcionais_tipam() {
        let typed = check_source(
            "function primeiro(xs: {integer}): integer?\n\
             \x20   if #xs == 0 then\n\
             \x20       return nil\n\
             \x20   end\n\
             \x20   return xs[1]\n\
             end\n\
             function usa(x: integer?): integer\n\
             \x20   if x ~= nil then\n\
             \x20       return x\n\
             \x20   end\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local xs: {integer} = {1, 2}\n\
             \x20   return usa(primeiro(xs))\n\
             end",
        );
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    /// A injeção `T → T?` também vale em argumento e em `return`.
    #[test]
    fn t68_injecao_vale_em_argumento_e_em_retorno() {
        let typed = check_source(
            "function f(x: integer?): integer\n\
             \x20   return 0\n\
             end\n\
             function g(): integer?\n\
             \x20   return 7\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return f(10)\n\
             end",
        );
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    #[test]
    fn t68_atribuicao_de_nil_e_de_valor_a_local_opcional() {
        let typed = check_source(&em_main(
            "    local x: integer? = nil\n    x = 10\n    x = nil",
        ));
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    #[test]
    fn t68_indexar_array_opcional_pede_o_teste() {
        let errs =
            check_source(&em_main("    local xs: {integer}? = nil\n    local y: integer = xs[1]"))
                .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_concatenar_opcional_pede_o_teste() {
        let errs =
            check_source(&em_main("    local s: string? = \"a\"\n    local t: string = s .. \"b\""))
                .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    /// `nil?` não faz sentido: o "ausente" já é o próprio `nil`.
    /// (`value?` tem o mesmo destino, mas ainda não chega até lá: `value`
    /// segue rejeitado antes, desde a T22.)
    #[test]
    fn t68_nil_opcional_e_recusado() {
        let errs = check_source(&em_main("    local x: nil? = nil")).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("`nil?`")),
            "{errs:?}"
        );
    }

    /// `Option` continua invariante em `compatible` (ADR 0008): a injeção
    /// que a T68 acrescentou é `T → T?`, não variância entre opcionais.
    #[test]
    fn t68_opcionais_de_bases_diferentes_nao_se_misturam() {
        let errs = check_source(&em_main(
            "    local x: integer? = 1\n    local y: float? = x",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("incompatíveis")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_variavel_de_controle_do_for_nao_pode_ser_opcional() {
        let errs = check_source(&em_main("    for i? = 1, 3 do\n    end")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("variável de controle do `for` não pode ser opcional")),
            "{errs:?}"
        );
    }

    #[test]
    fn t68_interrogacao_no_nome_nao_vale_em_declaracao_multipla() {
        let errs = check_source(&em_main("    local a?, b = 1, 2")).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("não vale em declaração múltipla")),
            "{errs:?}"
        );
    }

    /// Num destino `{T}?`/`{K: V}?`/`Nome?`, quem desambigua o `{...}` é o
    /// tipo base: o `?` fala do destino, não da forma do valor.
    #[test]
    fn t68_literal_composto_se_desambigua_pelo_tipo_base_do_opcional() {
        let stats = typed_body_stats(&em_main("    local xs: {integer}? = {1, 2}"));
        let TypedStat::Decl { ty, value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        assert_eq!(
            *ty,
            Type::Option {
                base: Box::new(Type::Array {
                    elem: Box::new(Type::Integer)
                })
            }
        );
        let TypedExpKind::SomeOf(inner) = &value.kind else {
            panic!("esperava SomeOf, obteve {:?}", value.kind);
        };
        assert!(matches!(inner.kind, TypedExpKind::ArrayLit(_)));
    }

    /// Record, map e string opcionais tipam e estreitam pelo mesmo caminho
    /// dos arrays — `p.x`, `m["a"]` e `print(s)` dentro do ramo.
    #[test]
    fn t68_record_map_e_string_opcionais_tipam_e_estreitam() {
        let typed = check_source(
            "record Ponto\n\
             \x20   x: integer\n\
             \x20   y: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Ponto? = {x = 1, y = 2}\n\
             \x20   local m: {string: integer}? = {[\"a\"] = 1}\n\
             \x20   local s: string? = \"oi\"\n\
             \x20   if p ~= nil then\n\
             \x20       print(\"x=\" .. p.x)\n\
             \x20   end\n\
             \x20   if m ~= nil then\n\
             \x20       print(\"a=\" .. m[\"a\"])\n\
             \x20   end\n\
             \x20   if s ~= nil then\n\
             \x20       print(s)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    /// Um composto estreitado entra numa chamada como o composto que é —
    /// o estreitamento vale para tudo que o tipo base vale.
    #[test]
    fn t68_composto_estreitado_pode_ser_passado_a_funcao() {
        let typed = check_source(
            "function soma(xs: {integer}): integer\n\
             \x20   return #xs\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local xs: {integer}? = {1, 2}\n\
             \x20   if xs ~= nil then\n\
             \x20       print(\"n=\" .. soma(xs))\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    /// O `while` **não** estreita: o corpo do laço poderia atribuir `nil` e
    /// a volta seguinte entraria com o valor ausente.
    #[test]
    fn t68_while_nao_estreita() {
        let errs = check_source(&em_main(
            "    local x: integer? = 1\n\
             \x20   while x ~= nil do\n\
             \x20       local y: integer = x\n\
             \x20   end",
        ))
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("pode ser nil")),
            "{errs:?}"
        );
    }

    /// Dentro do ramo estreitado o nome tem o tipo **base**, então atribuir
    /// `nil` ali é recusado — o estreitamento não vira uma janela por onde
    /// a ausência volta a entrar.
    #[test]
    fn t68_atribuir_nil_dentro_do_ramo_estreitado_e_recusado() {
        let errs = check_source(&em_main(
            "    local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       x = nil\n\
             \x20   end",
        ))
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("atribuição incompatível para 'x'")),
            "{errs:?}"
        );
    }

    /// Um `local` interno de mesmo nome sombreia o estreitado, e o
    /// estreitamento volta ao normal quando o `if` fecha — as duas coisas
    /// saem da mesma pilha de escopos, sem caso especial.
    #[test]
    fn t68_sombreamento_dentro_do_ramo_estreitado() {
        let typed = check_source(&em_main(
            "    local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       local x: string = \"sombra\"\n\
             \x20       print(x)\n\
             \x20   end\n\
             \x20   local depois: integer? = x",
        ));
        assert!(typed.is_ok(), "{:?}", typed.unwrap_err());
    }

    /// Testar com `~= nil` um valor que **não** é opcional segue sendo erro:
    /// a resposta seria constante, e a pergunta denuncia um tipo escrito
    /// errado. Vale também para um nome já estreitado, testado de novo.
    #[test]
    fn t68_testar_nao_opcional_contra_nil_continua_erro() {
        for corpo in [
            "    local x: integer = 1\n    if x ~= nil then\n    end",
            "    local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       if x ~= nil then\n\
             \x20       end\n\
             \x20   end",
        ] {
            let errs = check_source(&em_main(corpo)).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("não é possível comparar integer com nil")),
                "{corpo}: {errs:?}"
            );
        }
    }

    /// Hover/autocomplete (T49/T50) enxergam o tipo estreitado dentro do
    /// ramo: o estreitamento é um símbolo de verdade na symtab, não um
    /// truque local do `check_exp`.
    #[test]
    fn t68_escopo_do_ramo_estreitado_reporta_o_tipo_base() {
        let source = em_main(
            "    local x: integer? = 1\n\
             \x20   if x ~= nil then\n\
             \x20       local y: integer = x\n\
             \x20   end",
        );
        let tokens = lex(&source).expect("fonte válida");
        let program = parse(&tokens).expect("fonte válida");
        let checked = check(&program).expect("fonte válida");
        assert!(
            checked.scopes.iter().any(|escopo| escopo
                .symbols
                .iter()
                .any(|s| s.name == "x" && s.type_name == "integer")),
            "nenhum escopo reportou `x: integer`"
        );
    }

    // ---- T70: cast `as` --------------------------------------------------

    /// Extrai o `TypedExp` do `local x = ...` do corpo.
    fn t70_valor_do_decl(source: &str) -> TypedExp {
        let stats = typed_body_stats(source);
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava Decl, obteve {:?}", stats[0]);
        };
        value.clone()
    }

    #[test]
    fn t70_cast_numerico_tipa_nos_dois_sentidos() {
        let v = t70_valor_do_decl(&em_main("    local x: float = 1 as float"));
        assert!(v.ty.equals(&Type::Float));
        assert!(matches!(
            v.kind,
            TypedExpKind::Cast {
                kind: CastKind::IntToFloat,
                ..
            }
        ));

        let v = t70_valor_do_decl(&em_main("    local x: integer = 3.9 as integer"));
        assert!(v.ty.equals(&Type::Integer));
        assert!(matches!(
            v.kind,
            TypedExpKind::Cast {
                kind: CastKind::FloatToInt,
                ..
            }
        ));
    }

    /// Qualquer tipo sobe para `value` — inclusive composto e record.
    #[test]
    fn t70_qualquer_tipo_sobe_para_value() {
        for corpo in [
            "    local x: value = 1 as value",
            "    local x: value = \"a\" as value",
            "    local x: value = true as value",
            "    local x: value = nil as value",
        ] {
            let v = t70_valor_do_decl(&em_main(corpo));
            assert!(v.ty.equals(&Type::Value), "{corpo}");
            assert!(
                matches!(
                    v.kind,
                    TypedExpKind::Cast {
                        kind: CastKind::ToValue,
                        ..
                    }
                ),
                "{corpo}"
            );
        }
    }

    /// A exceção que a T77 abriu no "qualquer tipo sobe para `value`":
    /// `titan_runtime::Value` tem um braço por forma de valor do Titan e
    /// nenhum para `enum` do usuário, então a subida é recusada — e recusada
    /// também para o tipo soma **dentro** de um composto, que
    /// `emit_to_value` converteria elemento a elemento até chegar ao mesmo
    /// lugar sem braço para escrever.
    #[test]
    fn t77_tipo_soma_nao_sobe_para_value_nem_dentro_de_composto() {
        for corpo in [
            "    local c: Cor = Vermelho\n    local v: value = c as value",
            "    local xs: {Cor} = {Vermelho}\n    local v: value = xs as value",
            "    local m: {string: Cor} = {[\"a\"] = Vermelho}\n    local v: value = m as value",
            "    local o: Cor? = Vermelho\n    local v: value = o as value",
            "    local k: Caixa = {c = Vermelho}\n    local v: value = k as value",
        ] {
            let fonte = format!(
                "enum Cor\n\
                 \x20   Vermelho\n\
                 \x20   Verde\n\
                 end\n\
                 record Caixa\n\
                 \x20   c: Cor\n\
                 end\n\
                 function main(args: {{string}}): integer\n{corpo}\n    return 0\nend"
            );
            let errs = check_source(&fonte).expect_err(&format!("deveria recusar: {corpo}"));
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("não sobe para `value`")),
                "corpo {corpo:?}, erros: {}",
                errs.iter()
                    .map(|e| e.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
    }

    #[test]
    fn t70_value_desce_para_primitiva() {
        let stats = typed_body_stats(&em_main(
            "    local v: value = 1 as value\n\
             \x20   local x: integer = v as integer",
        ));
        let TypedStat::Decl { value, .. } = &stats[1] else {
            panic!("esperava Decl, obteve {:?}", stats[1]);
        };
        assert!(value.ty.equals(&Type::Integer));
        assert!(matches!(
            value.kind,
            TypedExpKind::Cast {
                kind: CastKind::FromValue,
                ..
            }
        ));
    }

    /// O critério de aceite da T70: `"a" as integer` é erro claro — cast não
    /// é parsing.
    #[test]
    fn t70_cast_de_string_para_integer_e_erro_claro() {
        let errs = check_source(&em_main("    local x: integer = \"a\" as integer")).unwrap_err();
        let msg = errs[0].to_string();
        assert!(msg.contains("não existe cast de string para integer"), "{msg}");
        assert!(msg.contains("não interpreta texto"), "{msg}");
    }

    /// Cast entre compostos não existe: nem por elemento, nem por
    /// reinterpretação.
    #[test]
    fn t70_cast_entre_compostos_e_erro() {
        let errs = check_source(&em_main(
            "    local a: {integer} = {1}\n\
             \x20   local b: {float} = a as {float}",
        ))
        .unwrap_err();
        assert!(
            errs[0].to_string().contains("não existe cast"),
            "{}",
            errs[0]
        );
    }

    /// A descida de `value` só vai a primitiva: para composto, a conversão
    /// falharia no meio do caminho.
    #[test]
    fn t70_value_nao_desce_para_composto() {
        let errs = check_source(&em_main(
            "    local v: value = 1 as value\n\
             \x20   local a: {integer} = v as {integer}",
        ))
        .unwrap_err();
        assert!(
            errs[0].to_string().contains("só desce para tipo primitivo"),
            "{}",
            errs[0]
        );
    }

    /// Cast para o próprio tipo é identidade: passa, e sem nó de conversão.
    #[test]
    fn t70_cast_de_identidade_nao_gera_no() {
        let v = t70_valor_do_decl(&em_main("    local x: integer = 5 as integer"));
        assert!(v.ty.equals(&Type::Integer));
        assert!(
            matches!(v.kind, TypedExpKind::Integer(5)),
            "esperava o literal intacto, obteve {:?}",
            v.kind
        );
    }

    /// `value` deixou de ser rejeitado como anotação (a T25 o recusava porque
    /// o codegen não sabia emiti-lo).
    #[test]
    fn t70_value_e_tipo_valido_em_anotacao_parametro_e_retorno() {
        check_source(
            "function f(v: value): value\n\
             \x20   return v\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .expect("`value` deveria ser tipo válido em parâmetro e retorno");
    }

    /// `value?` continua sem sentido — `value` já aceita `nil` (regra que a
    /// T68 escreveu e a T70 não afrouxa).
    #[test]
    fn t70_value_opcional_continua_recusado() {
        let errs = check_source(&em_main("    local x: value? = nil")).unwrap_err();
        assert!(errs[0].to_string().contains("`value?` não faz sentido"), "{}", errs[0]);
    }

    // ---- T75: `enum` e `match` chegam do parser -------------------------

    /// A declaração de `enum` já atravessa o checker sem erro desde a T74 —
    /// a diferença da T75 é que agora ela chega mesmo, escrita pelo usuário.
    /// Virar `Type::Sum` coletado em `self.enums` é a T76.
    #[test]
    fn t75_declaracao_de_enum_nao_produz_erro() {
        check_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .expect("declarar um `enum` não deveria ser erro de checagem");
    }

    // ---- T76: tipagem de `enum`/`match` com exaustividade --------------

    /// O `enum` que a fase inteira existe para permitir: recursivo, e
    /// **aceito** — a checagem de ciclo de `collect_records`, que rejeita
    /// record recursivo, não se aplica ao tipo soma (decisão técnica 6 do
    /// PRD.md), porque o `Box` da emissão (T77) é quem quebra o ciclo.
    #[test]
    fn t76_enum_recursivo_tipa_sem_disparar_a_checagem_de_ciclo() {
        let typed = check_source(
            "enum Exp\n\
             \x20   ExpInteger(integer)\n\
             \x20   ExpBinop(string, Exp, Exp)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpBinop(\"+\", ExpInteger(1), ExpInteger(2))\n\
             \x20   return 0\n\
             end",
        )
        .expect("um `enum` recursivo deveria tipar");
        let Some(TypedTopLevel::Enum { name, variants, .. }) = typed
            .iter()
            .find(|t| matches!(t, TypedTopLevel::Enum { .. }))
        else {
            panic!("esperava um `TypedTopLevel::Enum`, obteve {typed:?}");
        };
        assert_eq!(name, "Exp");
        assert_eq!(variants.len(), 2);
        // O campo recursivo é o próprio `Type::Sum`, e não um placeholder de
        // variantes vazias: é nominal, então guardá-lo não estoura.
        let (_, campos) = &variants[1];
        assert_eq!(campos[0], Type::String);
        assert!(
            matches!(&campos[1], Type::Sum { name, .. } if name == "Exp"),
            "campo recursivo deveria ser o próprio enum, obteve {:?}",
            campos[1]
        );
    }

    /// A exigência que dá nome à tarefa: a mensagem diz **quais** variantes
    /// faltam, não só que o `match` é não exaustivo.
    #[test]
    fn t76_match_nao_exaustivo_nomeia_as_variantes_que_faltam() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             \x20   Azul\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       Vermelho then\n\
             \x20           return 0\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        let msg = &errs[0].message;
        assert!(
            msg.contains("não cobre todas as variantes"),
            "erros: {errs:?}"
        );
        assert!(
            msg.contains("Verde"),
            "a mensagem deveria nomear 'Verde': {msg}"
        );
        assert!(
            msg.contains("Azul"),
            "a mensagem deveria nomear 'Azul': {msg}"
        );
        assert!(
            !msg.contains("Vermelho"),
            "a mensagem não deveria citar a variante coberta: {msg}"
        );
    }

    /// `_` satisfaz a exaustividade — é o que o torna útil.
    #[test]
    fn t76_curinga_satisfaz_a_exaustividade() {
        check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             \x20   Azul\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       Vermelho then\n\
             \x20           return 0\n\
             \x20       _ then\n\
             \x20           return 1\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .expect("um `_` deveria cobrir o que sobrou");
    }

    /// `_` depois de todas as variantes é **aviso**, não erro (PRD.md, T76):
    /// o código está certo, e o `_` volta a ser útil se o `enum` crescer.
    #[test]
    fn t76_curinga_inalcancavel_e_aviso_nao_erro() {
        let warnings = check_source_warnings(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       Vermelho then\n\
             \x20           return 0\n\
             \x20       Verde then\n\
             \x20           return 1\n\
             \x20       _ then\n\
             \x20           return 2\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        );
        assert_eq!(warnings.len(), 1, "avisos: {warnings:?}");
        assert!(
            warnings[0].message.contains("nunca é alcançado"),
            "aviso: {}",
            warnings[0].message
        );
    }

    /// Braço duplicado, variante inexistente e aridade errada dão erros
    /// **distintos** (PRD.md, T76) — cada um leva a uma correção diferente.
    #[test]
    fn t76_braco_duplicado_variante_inexistente_e_aridade_dao_erros_distintos() {
        let fonte = |bracos: &str| {
            format!(
                "enum Exp
                     ExpNil
                     ExpInteger(integer)
                 end
                 function main(args: {{string}}): integer
                     local e: Exp = ExpNil
                     match e with
                 {bracos}                     end
                     return 0
                 end"
            )
        };

        let duplicado = check_source(&fonte(
            "        ExpNil then
                         return 0
                     ExpNil then
                         return 1
                     ExpInteger(n) then
                         return n
",
        ))
        .unwrap_err();
        assert!(
            duplicado
                .iter()
                .any(|e| e.message == "a variante 'ExpNil' já tem um braço."),
            "erros: {duplicado:?}"
        );

        let inexistente = check_source(&fonte(
            "        ExpNil then
                         return 0
                     ExpFloat(f) then
                         return 1
                     ExpInteger(n) then
                         return n
",
        ))
        .unwrap_err();
        assert!(
            inexistente
                .iter()
                .any(|e| e.message == "o enum 'Exp' não tem variante 'ExpFloat'."),
            "erros: {inexistente:?}"
        );

        let aridade = check_source(&fonte(
            "        ExpNil then
                         return 0
                     ExpInteger(a, b) then
                         return a
",
        ))
        .unwrap_err();
        assert!(
            aridade
                .iter()
                .any(|e| e.message.contains("tem 1 campo(s), mas o padrão liga 2")),
            "erros: {aridade:?}"
        );
    }

    /// Uma variante do enum errado tem mensagem própria: o conserto quase
    /// sempre é o escrutinado, não o nome do braço.
    #[test]
    fn t76_variante_de_outro_enum_diz_a_qual_enum_ela_pertence() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             enum Forma\n\
             \x20   Circulo\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       Circulo then\n\
             \x20           return 0\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message == "'Circulo' é uma variante do enum 'Forma', não de 'Cor'."),
            "erros: {errs:?}"
        );
    }

    /// `match` como expressão com braços de tipos diferentes dá erro claro,
    /// citando os dois tipos e a linha do braço que fixou o primeiro.
    #[test]
    fn t76_match_expressao_com_bracos_de_tipos_diferentes_da_erro_claro() {
        let errs = check_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpNil\n\
             \x20   local x: integer = match e with\n\
             \x20       ExpNil then 0\n\
             \x20       ExpInteger(n) then \"texto\"\n\
             \x20   end\n\
             \x20   return x\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter().any(|e| {
                e.message
                    .contains("os braços do `match` têm tipos diferentes")
                    && e.message.contains("integer")
                    && e.message.contains("string")
            }),
            "erros: {errs:?}"
        );
    }

    /// `match` como expressão, no caso que funciona: todos os braços com o
    /// mesmo tipo, e é esse o tipo do `match`.
    #[test]
    fn t76_match_expressao_com_bracos_do_mesmo_tipo_tipa() {
        check_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpInteger(7)\n\
             \x20   local x: integer = match e with\n\
             \x20       ExpNil then 0\n\
             \x20       ExpInteger(n) then n\n\
             \x20   end\n\
             \x20   return x\n\
             end",
        )
        .expect("braços de mesmo tipo deveriam tipar");
    }

    /// Construção de variante × chamada de função: o parser produz `ExpCall`
    /// para as duas (T75), e é a tabela de variantes que decide (T76). O
    /// tipo do resultado é o do `enum`, não o de um retorno de função.
    #[test]
    fn t76_construcao_de_variante_e_desambiguada_de_chamada_de_funcao() {
        check_source(
            "enum Exp\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function dobro(n: integer): integer\n\
             \x20   return n * 2\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpInteger(dobro(21))\n\
             \x20   return 0\n\
             end",
        )
        .expect("`ExpInteger(dobro(21))` deveria construir a variante");
    }

    /// Aridade e tipo dos campos são conferidos como os de uma chamada.
    #[test]
    fn t76_construcao_de_variante_confere_aridade_e_tipos() {
        let aridade = check_source(
            "enum Exp\n\
             \x20   ExpBinop(string, integer, integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpBinop(\"+\", 1)\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            aridade
                .iter()
                .any(|e| e.message.contains("tem 3 campo(s), mas recebeu 2")),
            "erros: {aridade:?}"
        );

        let tipo = check_source(
            "enum Exp\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpInteger(\"texto\")\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            tipo.iter().any(|e| {
                e.message
                    .contains("campo incompatível na construção de 'ExpInteger'")
                    && e.message.contains("esperado integer")
            }),
            "erros: {tipo:?}"
        );
    }

    /// Variante sem payload é um nome nu — `ExpNil()` é erro na declaração e
    /// no padrão (T75), e escrever `ExpNil` como valor é o que a T76 aceita.
    #[test]
    fn t76_variante_sem_payload_e_um_nome_nu() {
        check_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpNil\n\
             \x20   return 0\n\
             end",
        )
        .expect("`ExpNil` deveria construir a variante sem payload");
    }

    /// Os campos ligados pelo padrão têm o tipo da declaração da variante, e
    /// só existem dentro do braço.
    #[test]
    fn t76_campos_ligados_tem_o_tipo_da_declaracao_e_nao_vazam() {
        let errs = check_source(
            "enum Exp\n\
             \x20   ExpNil\n\
             \x20   ExpInteger(integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpNil\n\
             \x20   match e with\n\
             \x20       ExpNil then\n\
             \x20           return 0\n\
             \x20       ExpInteger(n) then\n\
             \x20           return n\n\
             \x20   end\n\
             \x20   return n\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message == "'n' não foi declarado."),
            "o campo ligado não deveria existir fora do braço: {errs:?}"
        );
    }

    /// O campo ligado é usado com o tipo que a declaração lhe deu: somar uma
    /// `string` com `1` é erro, e a mensagem é a de tipo, não a de escopo.
    #[test]
    fn t76_campo_ligado_carrega_o_tipo_da_variante() {
        let errs = check_source(
            "enum Exp\n\
             \x20   ExpTexto(string)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local e: Exp = ExpTexto(\"oi\")\n\
             \x20   match e with\n\
             \x20       ExpTexto(s) then\n\
             \x20           return s + 1\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("string")),
            "erros: {errs:?}"
        );
    }

    /// `match` sobre o que não é `enum` é recusado — não há exaustividade a
    /// verificar sobre um `integer`, e um `if` já cobre o caso.
    #[test]
    fn t76_match_sobre_o_que_nao_e_enum_e_recusado() {
        let errs = check_source(
            "function main(args: {string}): integer\n\
             \x20   local n: integer = 0\n\
             \x20   match n with\n\
             \x20       _ then\n\
             \x20           return 0\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message == "`match` só funciona sobre um `enum`, encontrado integer."),
            "erros: {errs:?}"
        );
    }

    /// Duas variantes de mesmo nome em enums diferentes são recusadas na
    /// declaração: `Vermelho(...)` não teria como escolher entre elas, e a
    /// sintaxe de construção não diz de que enum a variante vem (T75).
    #[test]
    fn t76_variante_de_nome_repetido_entre_enums_e_recusada() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             enum Tinta\n\
             \x20   Vermelho\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("já existe no enum 'Cor'")),
            "erros: {errs:?}"
        );
    }

    /// Uma função com nome de variante tornaria `Nome(...)` ambíguo: a
    /// desambiguação de `check_call` é pelo nome, e não há contexto que
    /// desempate.
    #[test]
    fn t76_funcao_com_nome_de_variante_e_recusada() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             function Vermelho(): integer\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("é uma variante do enum 'Cor'")),
            "erros: {errs:?}"
        );
    }

    /// `enum` e `record` disputam o mesmo espaço de nomes de tipo, nas duas
    /// ordens de declaração.
    #[test]
    fn t76_enum_e_record_nao_podem_ter_o_mesmo_nome() {
        for fonte in [
            "enum Ponto\n\
             \x20   Origem\n\
             end\n\
             record Ponto\n\
             \x20   x: integer\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
            "record Ponto\n\
             \x20   x: integer\n\
             end\n\
             enum Ponto\n\
             \x20   Origem\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        ] {
            let errs = check_source(fonte).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.message == "'Ponto' já foi declarado antes."),
                "erros: {errs:?}"
            );
        }
    }

    /// Um `enum` pode carregar um record, e um record pode carregar um
    /// `enum` — o que exige que os nomes dos enums entrem antes dos records
    /// e os campos das variantes depois deles.
    #[test]
    fn t76_enum_e_record_se_referenciam_nos_dois_sentidos() {
        check_source(
            "record Ponto\n\
             \x20   x: integer\n\
             \x20   forma: Forma\n\
             end\n\
             enum Forma\n\
             \x20   Vazia\n\
             \x20   Circulo(Ponto)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .expect("enum e record deveriam poder se referenciar");
    }

    /// Um `enum` é um tipo como outro qualquer: atravessa assinatura de
    /// função, e um valor de outro enum não é compatível com ele
    /// (nominalidade de `Type::Sum`, T74).
    #[test]
    fn t76_enum_atravessa_assinatura_e_e_nominal() {
        check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             function pinta(c: Cor): integer\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return pinta(Vermelho)\n\
             end",
        )
        .expect("um `enum` deveria atravessar assinatura de função");

        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             enum Forma\n\
             \x20   Circulo\n\
             end\n\
             function pinta(c: Cor): integer\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return pinta(Circulo)\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("argumento incompatível")),
            "erros: {errs:?}"
        );
    }

    /// Um braço depois do `_` nunca roda: é erro, e não aviso, porque o
    /// usuário escreveu um caso que o programa jamais executa.
    #[test]
    fn t76_braco_depois_do_curinga_e_erro() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       _ then\n\
             \x20           return 0\n\
             \x20       Verde then\n\
             \x20           return 1\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("nunca é alcançado")),
            "erros: {errs:?}"
        );
    }

    /// Dois braços curingas: o segundo é erro (o primeiro já cobriu tudo o
    /// que sobrou), com mensagem própria.
    #[test]
    fn t76_dois_curingas_dao_erro() {
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             \x20   Verde\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local c: Cor = Vermelho\n\
             \x20   match c with\n\
             \x20       _ then\n\
             \x20           return 0\n\
             \x20       _ then\n\
             \x20           return 1\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("já tem um braço curinga")),
            "erros: {errs:?}"
        );
    }

    /// Uma local, um parâmetro ou uma variável de laço com nome de variante
    /// tornaria a construção inalcançável naquele escopo, em silêncio: a
    /// declaração é recusada, como a da função homônima.
    #[test]
    fn t76_local_parametro_e_variavel_de_laco_com_nome_de_variante_sao_recusados() {
        let fontes = [
            // local simples
            "\x20   local Vermelho: integer = 0\n",
            // local múltipla
            "\x20   local Vermelho, outro: integer = 0, 1\n",
            // `for` numérico
            "\x20   for Vermelho = 1, 2 do\n\x20   end\n",
            // `for`-in
            "\x20   local v: {integer} = {1}\n\x20   for Vermelho in v do\n\x20   end\n",
        ];
        for corpo in fontes {
            let fonte = format!(
                "enum Cor\n\
                 \x20   Vermelho\n\
                 end\n\
                 function main(args: {{string}}): integer\n\
                 {corpo}\
                 \x20   return 0\n\
                 end"
            );
            let errs = check_source(&fonte).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.message.contains("é uma variante do enum 'Cor'")),
                "fonte:\n{fonte}\nerros: {errs:?}"
            );
        }

        // Parâmetro, que precisa de uma função à parte.
        let errs = check_source(
            "enum Cor\n\
             \x20   Vermelho\n\
             end\n\
             function f(Vermelho: integer): integer\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message.contains("é uma variante do enum 'Cor'")),
            "erros: {errs:?}"
        );
    }

    /// O mesmo nome ligado duas vezes num padrão sombrearia o primeiro campo
    /// em silêncio: recusado com a razão.
    #[test]
    fn t76_nome_ligado_duas_vezes_no_mesmo_padrao_e_recusado() {
        let errs = check_source(
            "enum Par\n\
             \x20   Dois(integer, integer)\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local p: Par = Dois(1, 2)\n\
             \x20   match p with\n\
             \x20       Dois(a, a) then\n\
             \x20           return a\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.message == "o nome 'a' é ligado duas vezes neste padrão."),
            "erros: {errs:?}"
        );
    }

    // ---- T81: módulos de usuário -------------------------------------

    /// Checa um módulo **importado** (sem exigência de `main`) e devolve o
    /// que ele exporta — o que o driver faz ao descer a ordem topológica.
    fn exportar(nome: &str, source: &str, exports: &Exportacoes) -> (String, ModuloExportado) {
        let tokens = lex(source).unwrap_or_else(|e| panic!("'{nome}' tem erro léxico: {e}"));
        let program = parse(&tokens).unwrap_or_else(|e| panic!("'{nome}' tem erro sintático: {e}"));
        let (_, exportado) = check_com(&program, Contexto::importado(exports.clone()))
            .unwrap_or_else(|errs| panic!("'{nome}' não deveria ter erro de tipo: {errs:?}"));
        (nome.to_string(), exportado)
    }

    /// A tabela de exports de um programa de vários módulos, montada na
    /// ordem em que os módulos são dados (que é a topológica).
    fn exports_de(modulos: &[(&str, &str)]) -> Exportacoes {
        let mut exports = Exportacoes::new();
        for (nome, source) in modulos {
            let (nome, exportado) = exportar(nome, source, &exports);
            exports.insert(nome, exportado);
        }
        exports
    }

    /// Checa o módulo **principal** contra os exports dados.
    fn check_principal(
        source: &str,
        exports: Exportacoes,
    ) -> Result<TypedProgram, Vec<CheckError>> {
        let tokens =
            lex(source).unwrap_or_else(|e| panic!("fonte não deveria ter erro léxico: {e}"));
        let program =
            parse(&tokens).unwrap_or_else(|e| panic!("fonte não deveria ter erro sintático: {e}"));
        check_com(&program, Contexto::principal(exports)).map(|(checado, _)| checado.program)
    }

    /// Um `main` mínimo em volta do corpo dado.
    fn com_main(imports: &str, corpo: &str) -> String {
        format!("{imports}\nfunction main(args: {{string}}): integer\n{corpo}\n    return 0\nend\n")
    }

    #[test]
    fn chamada_a_funcao_de_outro_modulo_tipa() {
        // O critério de aceite do PRD: `lexer.proximo_token(e)` tipa entre
        // arquivos.
        let exports = exports_de(&[(
            "lexer",
            "function proximo_token(entrada: string): integer\n    return 0\nend\n",
        )]);

        let typed = check_principal(
            &com_main(
                "import lexer",
                "    local t: integer = lexer.proximo_token(\"oi\")",
            ),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));

        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava a main");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava um bloco");
        };
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava a declaração de 't'");
        };
        assert_eq!(value.ty, Type::Integer);
        // Módulo de usuário e capability resolvem no mesmo ponto e produzem
        // o **mesmo** nó — é o que a T82 vai emitir como `lexer::...`.
        let TypedExpKind::Call {
            callee: Callee::Module { module, name },
            ..
        } = &value.kind
        else {
            panic!("esperava Callee::Module, obteve {:?}", value.kind);
        };
        assert_eq!(module, "lexer");
        assert_eq!(name, "proximo_token");
    }

    #[test]
    fn argumento_de_tipo_errado_para_funcao_de_outro_modulo_da_erro() {
        // A assinatura atravessa a fronteira de verdade: tipar contra ela é
        // o que distingue importar de simplesmente confiar.
        let exports = exports_de(&[(
            "lexer",
            "function proximo_token(entrada: string): integer\n    return 0\nend\n",
        )]);

        let errs = check_principal(
            &com_main(
                "import lexer",
                "    local t: integer = lexer.proximo_token(42)",
            ),
            exports,
        )
        .expect_err("integer não é string");

        assert!(
            errs.iter()
                .any(|e| e.message.contains("lexer.proximo_token")),
            "erros: {errs:?}"
        );
    }

    #[test]
    fn record_de_outro_modulo_tipa() {
        let exports = exports_de(&[(
            "lexer",
            "record Token\n    linha: integer\nend\n\
             function novo(linha: integer): Token\n             local t: Token = {linha = linha}\n    return t\nend\n",
        )]);

        let typed = check_principal(
            &com_main(
                "import lexer",
                "    local t: lexer.Token = lexer.novo(7)\n    local l: integer = t.linha",
            ),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));

        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava a main");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava um bloco");
        };
        let TypedStat::Decl { ty, .. } = &stats[0] else {
            panic!("esperava a declaração de 't'");
        };
        // O record atravessa **como é**: mesmo nome, mesmos campos — e é por
        // isso que `t.linha` logo abaixo tipa.
        assert_eq!(
            *ty,
            Type::Record {
                name: "Token".to_string(),
                fields: vec![("linha".to_string(), Type::Integer)],
            }
        );
    }

    #[test]
    fn enum_de_outro_modulo_tipa() {
        let exports = exports_de(&[(
            "ast",
            "enum Exp\n    ExpNil\n    ExpInteger(integer)\nend\n\
             function zero(): Exp\n    return ExpInteger(0)\nend\n",
        )]);

        let typed = check_principal(
            &com_main("import ast", "    local e: ast.Exp = ast.zero()"),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));

        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava a main");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava um bloco");
        };
        let TypedStat::Decl { ty, .. } = &stats[0] else {
            panic!("esperava a declaração de 'e'");
        };
        assert!(
            matches!(ty, Type::Sum { name, variants } if name == "Exp" && variants.len() == 2),
            "tipo inesperado: {ty:?}"
        );
    }

    #[test]
    fn chamar_local_function_de_outro_modulo_da_erro_claro() {
        let exports = exports_de(&[(
            "lexer",
            "local function interna(): integer\n    return 1\nend\n\
             function publica(): integer\n    return interna()\nend\n",
        )]);

        let errs = check_principal(
            &com_main("import lexer", "    local x: integer = lexer.interna()"),
            exports,
        )
        .expect_err("`local function` não é exportada");

        assert_eq!(
            errs[0].message,
            "'interna' é uma `local function` do módulo 'lexer': funções locais \
             não são exportadas, remova o `local` na declaração para poder \
             chamá-la de fora."
        );
    }

    #[test]
    fn local_function_nao_entra_nos_exports() {
        // A contraparte do teste acima, vista do outro lado: o nome está em
        // `locais`, não em `funcs` — é isso que a mensagem lê.
        let exports = exports_de(&[(
            "lexer",
            "local function interna(): integer\n    return 1\nend\n\
             function publica(): integer\n    return interna()\nend\n",
        )]);
        let lexer = &exports["lexer"];

        assert!(lexer.func("interna").is_none());
        assert!(lexer.locais.contains("interna"));
        assert!(lexer.func("publica").is_some());
        assert_eq!(lexer.nomes(), vec!["publica"]);
    }

    #[test]
    fn nome_inexistente_em_modulo_de_usuario_lista_o_que_ele_exporta() {
        let exports = exports_de(&[(
            "lexer",
            "record Token\n    linha: integer\nend\n\
             function novo(): integer\n    return 0\nend\n",
        )]);

        let errs = check_principal(
            &com_main("import lexer", "    local x: integer = lexer.sumido()"),
            exports,
        )
        .expect_err("'sumido' não existe");

        assert_eq!(
            errs[0].message,
            "o módulo 'lexer' não tem 'sumido'; exporta: Token, novo."
        );
    }

    #[test]
    fn import_desconhecido_lista_as_duas_fontes() {
        // O critério de aceite: o erro nomeia as capabilities **e** os
        // módulos do manifesto, porque quem escreveu o `import` não sabe em
        // qual das duas o compilador procurou.
        let exports = exports_de(&[("lexer", "function f(): integer\n    return 0\nend\n")]);

        let errs = check_principal(&com_main("import sumido", ""), exports)
            .expect_err("'sumido' não é capability nem módulo");

        assert_eq!(
            errs[0].message,
            "o módulo 'sumido' não existe; capabilities: data, texto, io, tempo, decimal, json, web, sessao, senha, token, limite, arquivos, email, cache, idioma, formata, oidc; \
             declarados no manifesto: lexer."
        );
    }

    #[test]
    fn sem_manifesto_o_import_desconhecido_mantem_a_mensagem_de_sempre() {
        // Byte-a-byte a mensagem da T38: num arquivo único não há
        // `[modulos]` a citar, e apontar para uma seção de um arquivo que
        // não existe mandaria procurar no lugar errado.
        let errs =
            check_source(&com_main("import sumido", "")).expect_err("'sumido' não é capability");

        assert_eq!(
            errs[0].message,
            "capability 'sumido' não existe; disponíveis: data, texto, io, tempo, decimal, json, web, sessao, senha, token, limite, arquivos, email, cache, idioma, formata, oidc."
        );
    }

    #[test]
    fn capability_tem_precedencia_sobre_modulo_de_usuario_homonimo() {
        // A T79 recusa no `titan.toml` todo nome que colida com capability,
        // então este caso não nasce de um manifesto válido. O teste fixa o
        // que acontece **se** ele chegar aqui: vence a capability, e o
        // módulo de usuário não a sombreia em silêncio.
        let mut exports = Exportacoes::new();
        exports.insert(
            "texto".to_string(),
            ModuloExportado {
                funcs: HashMap::from([(
                    "tamanho".to_string(),
                    Type::Function {
                        params: vec![Type::Integer],
                        rettypes: vec![Type::Integer],
                    },
                )]),
                ..ModuloExportado::default()
            },
        );

        // `texto.tamanho` da capability recebe `string`, não `integer` —
        // passar um inteiro só dá erro se a capability tiver vencido; o
        // módulo de usuário forjado acima o aceitaria.
        let errs = check_principal(
            &com_main("import texto", "    local x: integer = texto.tamanho(1)"),
            exports,
        )
        .expect_err("a capability 'texto' recebe string");

        assert!(
            errs.iter().any(|e| e.message.contains("texto.tamanho")),
            "erros: {errs:?}"
        );
    }

    #[test]
    fn modulo_importado_nao_precisa_de_main() {
        // `Contexto::importado` é o que permite existir um `lexer.titan`:
        // exigir dele uma `main` seria exigir uma função que nunca seria
        // chamada.
        let source = "function f(): integer\n    return 0\nend\n";
        let tokens = lex(source).unwrap();
        let program = parse(&tokens).unwrap();

        assert!(check_com(&program, Contexto::importado(Exportacoes::new())).is_ok());
        assert!(
            check_com(&program, Contexto::principal(Exportacoes::new())).is_err(),
            "o principal continua precisando de main"
        );
    }

    #[test]
    fn alias_de_import_vale_para_modulo_de_usuario() {
        // T72 sobre T81: o alias é do escopo de quem importa; o
        // `Callee::Module` carrega o nome **real**, que é o que a T82 emite.
        let exports = exports_de(&[("lexer", "function f(): integer\n    return 0\nend\n")]);

        let typed = check_principal(
            &com_main("import lexer as lx", "    local x: integer = lx.f()"),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));

        let TypedTopLevel::Func { body, .. } = &typed[0] else {
            panic!("esperava a main");
        };
        let TypedStat::Block { stats, .. } = body.as_ref() else {
            panic!("esperava um bloco");
        };
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("esperava a declaração de 'x'");
        };
        let TypedExpKind::Call {
            callee: Callee::Module { module, .. },
            ..
        } = &value.kind
        else {
            panic!("esperava Callee::Module, obteve {:?}", value.kind);
        };
        assert_eq!(module, "lexer", "o alias não vaza para o nó tipado");
    }

    #[test]
    fn alias_com_nome_de_capability_nomeia_o_modulo_aliasado() {
        // `import lexer as texto` é legítimo: a precedência decide o que
        // `modname` resolve, e o alias é só o nome local de quem importa —
        // exatamente como a T72 já permitia com capabilities. Quem escreveu
        // isso mandou `texto.` falar com `lexer`, e é o que acontece.
        let exports = exports_de(&[("lexer", "function proprio(): integer\n    return 0\nend\n")]);

        check_principal(
            &com_main(
                "import lexer as texto",
                "    local x: integer = texto.proprio()",
            ),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));
    }

    #[test]
    fn erro_de_alias_nomeia_o_alias_e_nao_o_modulo() {
        // A mensagem fala do nome que o programa escreveu no próprio
        // arquivo — `lx`, não `lexer`, que ele pode nem ter digitado.
        let exports = exports_de(&[("lexer", "function f(): integer\n    return 0\nend\n")]);

        let errs = check_principal(
            &com_main("import lexer as lx", "    local x: integer = lx.sumido()"),
            exports,
        )
        .expect_err("'sumido' não existe");

        assert!(
            errs[0]
                .message
                .starts_with("o módulo 'lx' não tem 'sumido'")
        );
    }

    #[test]
    fn tipo_inexistente_em_modulo_de_usuario_da_erro_claro() {
        let exports = exports_de(&[(
            "lexer",
            "record Token\n    linha: integer\nend\n\
             function f(): integer\n    return 0\nend\n",
        )]);

        let errs = check_principal(
            &com_main("import lexer", "    local t: lexer.Simbolo = lexer.f()"),
            exports,
        )
        .expect_err("'Simbolo' não existe em 'lexer'");

        assert_eq!(
            errs[0].message,
            "o módulo 'lexer' não tem 'Simbolo'; exporta: Token, f."
        );
    }

    #[test]
    fn cadeia_de_tres_modulos_tipa() {
        // O critério de aceite do programa de três módulos, visto do
        // checker: `parser` importa `lexer`, `main` importa `parser`, e o
        // tipo declarado em `lexer` atravessa os dois saltos.
        let exports = exports_de(&[
            (
                "lexer",
                "record Token\n    linha: integer\nend\n\
                 function novo(linha: integer): Token\n             local t: Token = {linha = linha}\n    return t\nend\n",
            ),
            (
                "parser",
                "import lexer\n\
                 function primeiro(): lexer.Token\n    return lexer.novo(1)\nend\n",
            ),
        ]);

        let typed = check_principal(
            &com_main(
                "import parser",
                "    local t: integer = parser.primeiro().linha",
            ),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));

        assert!(matches!(&typed[0], TypedTopLevel::Func { name, .. } if name == "main"));
    }

    #[test]
    fn modulo_nao_ve_o_que_o_outro_importou() {
        // Importar `lexer` não é importar o que `lexer` importa: o `import`
        // é do escopo de quem o escreve. Sem isso, `parser` alcançaria
        // `lexer` sem jamais tê-lo declarado, e o grafo do driver (T80)
        // deixaria de descrever as dependências de verdade.
        let exports = exports_de(&[
            ("lexer", "function f(): integer\n    return 0\nend\n"),
            (
                "parser",
                "import lexer\nfunction g(): integer\n    return lexer.f()\nend\n",
            ),
        ]);

        let errs = check_principal(
            &com_main("import parser", "    local x: integer = lexer.f()"),
            exports,
        )
        .expect_err("'lexer' não foi importado aqui");

        assert!(
            errs.iter()
                .any(|e| e.message.contains("'lexer' não foi declarado.")),
            "erros: {errs:?}"
        );
    }

    #[test]
    fn modulo_importado_pode_usar_capability() {
        // Um módulo interno importa `texto` como qualquer programa. Quem o
        // importa **não** herda esse `import` (ver o teste acima), mas o
        // `titan-texto` precisa chegar ao `Cargo.toml` gerado — e é disso
        // que a T83 vai cuidar, unindo as capabilities de todo o grafo.
        let exports = exports_de(&[(
            "util",
            "import texto
             function tamanho(s: string): integer
    return texto.tamanho(s)
end
",
        )]);

        check_principal(
            &com_main("import util", "    local n: integer = util.tamanho(\"oi\")"),
            exports,
        )
        .unwrap_or_else(|errs| panic!("deveria tipar: {errs:?}"));
    }

    #[test]
    fn foreign_function_nao_e_exportada() {
        // A fronteira C (ADR 0025) é do módulo que a declarou: a T81 não
        // disse como ela atravessaria um segundo limite, então ela fica
        // onde está, como a `local function`.
        let exports = exports_de(&[(
            "sistema",
            "foreign function abs(n: integer): integer\n\
             function modulo(n: integer): integer\n    return abs(n)\nend\n",
        )]);
        let sistema = &exports["sistema"];

        assert!(sistema.func("abs").is_none());
        assert!(sistema.locais.contains("abs"));
        assert!(sistema.func("modulo").is_some());
    }

    // ---- T115: métodos de record -------------------------------------

    const T115_CONTA: &str = concat!(
        "record Conta\n    saldo: integer\nend\n",
        "function Conta.nova(): Conta\n    return {saldo = 0}\nend\n",
        "function Conta:depositar(v: integer)\n    self.saldo = self.saldo + v\nend\n",
    );

    fn t115_erros(corpo_extra: &str) -> String {
        let fonte = format!(
            "{T115_CONTA}{corpo_extra}\nfunction main(args: {{string}}): integer\n    return 0\nend"
        );
        mensagens(&check_source(&fonte).expect_err("esperava erro de tipo"))
    }

    fn t115_erros_no_main(corpo_main: &str) -> String {
        let fonte = format!(
            "{T115_CONTA}function main(args: {{string}}): integer\n{corpo_main}\n    return 0\nend"
        );
        mensagens(&check_source(&fonte).expect_err("esperava erro de tipo"))
    }

    #[test]
    fn t115_metodo_e_funcao_associada_viram_typed_method() {
        let fonte = format!(
            "{T115_CONTA}function main(args: {{string}}): integer\n\
             \x20   local c = Conta.nova()\n    c.depositar(3)\n    return c.saldo\nend"
        );
        let programa = check_source(&fonte).expect("deveria tipar");
        let metodos: Vec<(&str, bool, usize)> = programa
            .iter()
            .filter_map(|t| match t {
                TypedTopLevel::Method {
                    name,
                    estatico,
                    params,
                    ..
                } => Some((name.as_str(), *estatico, params.len())),
                _ => None,
            })
            .collect();
        assert_eq!(metodos, vec![("nova", true, 0), ("depositar", false, 1)]);
    }

    #[test]
    fn t115_chamada_de_metodo_resolve_para_record_method() {
        let fonte = format!(
            "{T115_CONTA}function main(args: {{string}}): integer\n\
             \x20   local c = Conta.nova()\n    c:depositar(3)\n    return 0\nend"
        );
        let programa = check_source(&fonte).expect("deveria tipar");
        let main = programa
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Func { name, body, .. } if name == "main" => Some(body),
                _ => None,
            })
            .expect("main");
        let texto = format!("{main:?}");
        assert!(texto.contains("Static { record: \"Conta\", name: \"nova\" }"), "{texto}");
        assert!(texto.contains("RecordMethod"), "{texto}");
    }

    #[test]
    fn t115_record_inexistente_enum_e_campo_dao_erros_distintos() {
        assert!(t115_erros("function X:f()\nend").contains("record 'X' não foi declarado"));
        assert!(
            t115_erros("enum Cor\n    Azul\nend\nfunction Cor:f()\nend")
                .contains("'Cor' é um enum")
        );
        assert!(
            t115_erros("function Conta:saldo(): integer\n    return 1\nend")
                .contains("já tem um campo 'saldo'")
        );
    }

    #[test]
    fn t115_metodo_duplicado_e_self_como_parametro_sao_erro() {
        assert!(
            t115_erros("function Conta.depositar()\nend").contains("já tem um método 'depositar'")
        );
        assert!(
            t115_erros("function Conta:f(self: integer)\nend")
                .contains("'self' é o nome do receptor")
        );
    }

    #[test]
    fn t115_forma_de_chamada_errada_aponta_a_certa() {
        assert!(
            t115_erros_no_main("    local c = Conta.nova()\n    c.nova()")
                .contains("chame como 'Conta.nova(...)'")
        );
        assert!(
            t115_erros_no_main("    Conta.depositar(1)").contains("chame como 'valor.depositar(...)'")
        );
        assert!(
            t115_erros_no_main("    local c = Conta.nova()\n    c.sacar(1)")
                .contains("o record 'Conta' não tem método 'sacar'")
        );
        assert!(
            t115_erros_no_main("    local c = Conta.nova()\n    c.saldo()")
                .contains("'saldo' é um campo de 'Conta', não um método")
        );
    }

    #[test]
    fn t115_receptor_conta_no_emprestimo_duplo() {
        let fonte = concat!(
            "record P\n    x: integer\nend\n",
            "function P:soma(o: P): integer\n    return self.x + o.x\nend\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {x = 1}\n    return p.soma(p)\nend",
        );
        let erros = mensagens(&check_source(fonte).expect_err("esperava erro"));
        assert!(erros.contains("duas vezes na mesma chamada"), "{erros}");
    }

    #[test]
    fn t115_atribuir_self_inteiro_e_erro_e_campo_e_aceito() {
        assert!(
            t115_erros("function Conta:zera()\n    self = {saldo = 0}\nend")
                .contains("parâmetro composto 'self' inteiro")
        );
        let fonte = format!(
            "{T115_CONTA}function main(args: {{string}}): integer\n    return 0\nend"
        );
        assert!(check_source(&fonte).is_ok());
    }

    #[test]
    fn t115_hover_sobre_o_nome_do_metodo_na_chamada() {
        let fonte = format!(
            "{T115_CONTA}function main(args: {{string}}): integer\n\
             \x20   local c = Conta.nova()\n    c.depositar(3)\n    return 0\nend"
        );
        let tokens = lex(&fonte).unwrap();
        let program = parse(&tokens).unwrap();
        let checado = check(&program).expect("deveria tipar");
        let usos: Vec<&SymbolUse> = checado
            .uses
            .iter()
            .filter(|u| u.name == "depositar")
            .collect();
        // A declaração e a chamada, ambas apontando para a declaração.
        assert_eq!(usos.len(), 2, "{usos:?}");
        assert!(usos.iter().all(|u| u.def_loc == usos[0].def_loc));
        assert_eq!(usos[0].type_name, "(integer)");
    }

    #[test]
    fn t115_metodos_entram_nos_exports_do_modulo() {
        let tokens = lex(T115_CONTA).unwrap();
        let program = parse(&tokens).unwrap();
        let (_, exportado) =
            check_com(&program, Contexto::importado(Exportacoes::new())).expect("deveria tipar");
        let metodos = exportado.metodos.get("Conta").expect("métodos de Conta");
        assert!(metodos["nova"].estatico);
        assert!(!metodos["depositar"].estatico);
    }

    // ---- T117: JSON --------------------------------------------------

    fn t117_erros(corpo_main: &str, extra: &str) -> String {
        let fonte = format!(
            "import json\nimport data\n{extra}function main(args: {{string}}): integer\n{corpo_main}\n    return 0\nend"
        );
        mensagens(&check_source(&fonte).expect_err("esperava erro de tipo"))
    }

    #[test]
    fn t117_codifica_e_decodifica_tipam() {
        let fonte = concat!(
            "import json\n",
            "enum Cor\n    Azul\n    Rgb(integer, integer, integer)\nend\n",
            "record P\n    nome: string\n    cores: {Cor}\n    extra: {string: integer}\n    obs: string?\nend\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {nome = \"a\", cores = {Azul}, extra = {}, obs = nil}\n",
            "    local s: string = json.codifica(p)\n",
            "    local q = json.decodifica(s) as P\n",
            "    local v = json.decodifica(\"[1]\") as {integer}\n",
            "    return #q.nome + #v\n",
            "end",
        );
        let programa = check_source(fonte).expect("deveria tipar");
        let main = programa
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Func {
                    name, inferido, ..
                } if name == "main" => Some(*inferido),
                _ => None,
            })
            .unwrap();
        // `decodifica` é falível, `codifica` não.
        assert_eq!(main.efeitos, crate::efeitos::Efeitos::FALIVEL);
    }

    #[test]
    fn t117_decodifica_sem_as_pede_o_tipo() {
        assert!(
            t117_erros("    local x = json.decodifica(\"1\")", "").contains(
                "json.decodifica precisa do tipo de destino: escreva \
                 'json.decodifica(texto) as T', com T o tipo que o JSON deve ter."
            )
        );
    }

    #[test]
    fn t117_tipos_sem_forma_json_sao_recusados_com_o_motivo() {
        let erros = t117_erros("    local v: value = 1 as value\n    print(json.codifica(v))", "");
        assert!(erros.contains("json.codifica não aceita value"), "{erros}");
        let erros = t117_erros(
            "    local df = data.read_csv(\"x.csv\")\n    print(json.codifica(df))",
            "",
        );
        assert!(erros.contains("tipo opaco 'data.DataFrame'"), "{erros}");
        let erros = t117_erros(
            "    local m: {boolean: integer} = {}\n    print(json.codifica(m))",
            "",
        );
        assert!(erros.contains("chave de um map tem de ser string ou integer"), "{erros}");
        let erros = t117_erros(
            "    local r = json.decodifica(\"{}\") as R",
            "record R\n    v: value\nend\n",
        );
        assert!(
            erros.contains("json.decodifica não produz R: o campo 'v' de 'R'"),
            "{erros}"
        );
    }

    #[test]
    fn t117_decodifica_exige_string_e_um_argumento() {
        assert!(
            t117_erros("    local x = json.decodifica(1) as integer", "")
                .contains("esperado string, encontrado integer")
        );
        assert!(
            t117_erros("    print(json.codifica(1, 2))", "")
                .contains("'json.codifica' espera 1 argumento(s), mas recebeu 2")
        );
    }

    // ---- correções encontradas na T117 -------------------------------

    #[test]
    fn record_com_array_de_record_enxerga_os_campos_em_qualquer_ordem() {
        // Até a T117, `itens: {Item}` podia ser resolvido antes de `Item`
        // (só o campo `Item` direto entrava na ordem topológica), e o
        // resultado mudava com a ordem de um `HashMap`.
        for _ in 0..8 {
            let fonte = concat!(
                "record Item\n    nome: string\nend\n",
                "record Pedido\n    itens: {Item}\n    porNome: {string: Item}\n    principal: Item?\nend\n",
                "function main(args: {string}): integer\n",
                "    local p: Pedido = {itens = {{nome = \"a\"}}, porNome = {}, principal = nil}\n",
                "    return #p.itens[1].nome\n",
                "end",
            );
            check_source(fonte).expect("deveria tipar");
        }
    }

    #[test]
    fn campo_de_record_recursivo_por_composto_e_acessivel() {
        let fonte = concat!(
            "record No\n    valor: integer\n    filhos: {No}\nend\n",
            "function main(args: {string}): integer\n",
            "    local n: No = {valor = 1, filhos = {{valor = 2, filhos = {}}}}\n",
            "    return n.filhos[1].valor\n",
            "end",
        );
        check_source(fonte).expect("deveria tipar");
    }

    #[test]
    fn nil_e_valor_puro_entram_em_campo_opcional_do_literal() {
        let fonte = concat!(
            "record P\n    obs: string?\n    n: integer?\nend\n",
            "function main(args: {string}): integer\n",
            "    local a: P = {obs = nil, n = 3}\n",
            "    local b: P = {obs = \"x\", n = nil}\n",
            "    return 0\n",
            "end",
        );
        check_source(fonte).expect("deveria tipar");
    }

    // ---- T118: regras de validação -----------------------------------

    fn t118_erro(record: &str) -> String {
        let fonte = format!("{record}\nfunction main(args: {{string}}): integer\n    return 0\nend");
        mensagens(&check_source(&fonte).expect_err("esperava erro de tipo"))
    }

    #[test]
    fn t118_regra_incompativel_com_o_tipo_e_erro_de_compilacao() {
        let casos = [
            ("n: integer tamanho 1..3", "a regra 'tamanho' vale para string, array e map, e o campo 'n' de 'P' é integer."),
            ("s: string tamanho 5..2", "'tamanho 5..2' no campo 's' de 'P': o mínimo passa do máximo."),
            ("s: string minimo 1", "a regra 'minimo' vale para integer, float e decimal, e o campo 's' de 'P' é string."),
            ("n: integer maximo 0.5", "o campo 'n' de 'P' é integer: 'maximo' tem de ser um inteiro."),
            ("n: integer formato email", "a regra 'formato' vale para string, e o campo 'n' de 'P' é integer."),
            ("s: string formato \"[a-\"", "a expressão regular \"[a-\" do campo 's' de 'P' não é válida."),
            ("s: string um_de(\"a\", 1)", "o campo 's' de 'P' é string: 'um_de' só aceita strings."),
            ("b: boolean um_de(true)", "a regra 'um_de' vale para string e integer, e o campo 'b' de 'P' é boolean."),
            ("n: integer padrao \"x\"", "o 'padrao' do campo 'n' de 'P' tem de ser integer."),
            ("n: integer padrao nil", "o 'padrao' do campo 'n' de 'P' tem de ser integer."),
            ("n: integer minimo 1, padrao 0", "o 'padrao' do campo 'n' de 'P' não passa na regra 'minimo' do mesmo campo."),
            ("s: string tamanho 2..3, padrao \"a\"", "o 'padrao' do campo 's' de 'P' não passa na regra 'tamanho' do mesmo campo."),
            ("s: string um_de(\"a\"), padrao \"b\"", "o 'padrao' do campo 's' de 'P' não passa na regra 'um_de' do mesmo campo."),
            ("v: {integer} padrao 1", "'padrao' vale para campo integer, float, decimal, string ou boolean (ou opcional deles), e o campo 'v' de 'P' é {integer}."),
            ("n: integer minimo 1, minimo 2", "a regra 'minimo' aparece duas vezes no campo 'n' de 'P'."),
        ];
        for (campo, esperado) in casos {
            let erros = t118_erro(&format!("record P\n    {campo}\nend\n"));
            assert!(erros.contains(esperado), "{campo}: {erros}");
        }
    }

    /// Enums que se citam não multiplicam o tamanho do tipo: antes, 14 deles
    /// em cadeia (menos do que a AST do selfhost) não terminavam.
    #[test]
    fn enums_em_cadeia_nao_multiplicam_o_tipo() {
        let mut fonte = String::from("enum E0\n    A0(integer)\nend\n");
        for i in 1..40 {
            let p = i - 1;
            fonte.push_str(&format!("enum E{i}\n    A{i}(E{p}, E{p}, E{p})\n    B{i}(E{i}, E{p})\n    C{i}\nend\n"));
            fonte.push_str(&format!("function f{i}(x: E{i}): E{p}\n    match x with\n        A{i}(a, b, c) then return b\n        B{i}(y, z) then return z\n        C{i} then return f{i}(x)\n    end\nend\n"));
        }
        fonte.push_str("function main(args: {string}): integer\n    return 0\nend\n");
        let tokens = crate::lexer::lex(&fonte).unwrap_or_else(|e| panic!("{e:?}"));
        let programa = crate::parser::parse(&tokens).unwrap_or_else(|e| panic!("{e:?}"));
        let inicio = std::time::Instant::now();
        let r = check(&programa);
        assert!(r.is_ok(), "{:?}", r.err());
        assert!(inicio.elapsed() < std::time::Duration::from_secs(5), "{:?}", inicio.elapsed());
    }

    /// T177: o record de uma capability no literal, no tipo escrito e na
    /// leitura; o campo opcional pode faltar, e o obrigatório, não.
    #[test]
    fn t177_record_de_capability() {
        let erro = |corpo: &str| {
            let fonte = format!(
                "import email\nrecord Mensagem\n    n: integer\nend\n{corpo}\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
            );
            let tokens = crate::lexer::lex(&fonte).unwrap_or_else(|e| panic!("{e:?}"));
            let programa = crate::parser::parse(&tokens).unwrap_or_else(|e| panic!("{e:?}"));
            check(&programa).err().map(|e| e.iter().map(|e| e.message.clone()).collect::<Vec<_>>().join("\n"))
        };
        for certo in [
            "function f(p: string): nil\n    email.envia({para = p, assunto = \"a\", texto = \"t\"})\nend",
            "function f(p: string): nil\n    email.envia({para = p, assunto = \"a\", texto = \"t\", html = \"<p>\", responder_para = nil})\nend",
            "function f(p: string): email.Mensagem\n    local m: email.Mensagem = {para = p, assunto = \"a\", texto = \"t\"}\n    m.assunto = \"b\" .. m.para\n    return m\nend\nfunction g(): nil\n    email.envia(f(\"x\"))\nend",
        ] {
            assert_eq!(erro(certo), None, "{certo}");
        }
        for (corpo, esperado) in [
            ("function f(): nil\n    email.envia({para = \"p\", texto = \"t\"})\nend", "falta o campo 'assunto' no construtor de 'email.Mensagem'."),
            ("function f(): nil\n    email.envia({para = \"p\", assunto = \"a\", texto = \"t\", cc = \"x\"})\nend", "campo 'cc' não existe no record 'email.Mensagem'."),
            ("function f(): nil\n    email.envia({para = {\"p\"}, assunto = \"a\", texto = \"t\"})\nend", "não é possível usar `{...}` onde se espera string."),
            ("function f(m: email.Carta): nil\nend", "o módulo 'email' não tem o tipo 'Carta'."),
        ] {
            assert_eq!(erro(corpo).as_deref(), Some(esperado), "{corpo}");
        }
        // O record do programa com o mesmo nome é outro tipo.
        assert!(erro("function f(m: Mensagem): nil\n    email.envia(m)\nend").is_some_and(|e| e.contains("email.Mensagem")));
    }

    #[test]
    fn t175_regras_de_arquivo_conferidas_na_compilacao() {
        let erro = |campo: &str| {
            let fonte =
                format!("import web\nrecord R\n    {campo}\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n");
            match crate::lexer::lex(&fonte).map(|t| crate::parser::parse(&t)) {
                Ok(Ok(p)) => check(&p).err().map(|e| e.iter().map(|e| e.message.clone()).collect::<Vec<_>>().join("\n")),
                outro => panic!("{outro:?}"),
            }
        };
        for certo in [
            "a: web.Arquivo   tamanho_maximo \"5 MB\", tipos \"image/png\", \"application/pdf\"",
            "a: web.Arquivo?  tamanho_maximo \"500 KB\"",
            "a: {web.Arquivo} tamanho 1..5, tipos \"text/plain\"",
        ] {
            assert_eq!(erro(certo), None, "{certo}");
        }
        for (campo, mensagem) in [
            ("a: string tamanho_maximo \"5 MB\"", "a regra 'tamanho_maximo' vale para web.Arquivo (ou `web.Arquivo?` e `{web.Arquivo}`), e o campo 'a' de 'R' é string."),
            ("a: integer tipos \"image/png\"", "a regra 'tipos' vale para web.Arquivo (ou `web.Arquivo?` e `{web.Arquivo}`), e o campo 'a' de 'R' é integer."),
            ("a: web.Arquivo tamanho_maximo \"5\"", "o 'tamanho_maximo' do campo 'a' de 'R' é um inteiro com a unidade (B, KB, MB ou GB), como \"5 MB\", e não \"5\"."),
            ("a: web.Arquivo tipos \"image/png\", \"image/png\"", "o tipo \"image/png\" aparece duas vezes em 'tipos' no campo 'a' de 'R'."),
            ("a: web.Arquivo tamanho 1..2", "a regra 'tamanho' vale para string, array e map, e o campo 'a' de 'R' é web.Arquivo."),
        ] {
            assert_eq!(erro(campo).as_deref(), Some(mensagem), "{campo}");
        }
        let html = erro("a: web.Arquivo tipos \"text/html\"").expect("text/html");
        assert!(html.starts_with("o tipo \"text/html\" em 'tipos' no campo 'a' de 'R' não é um dos que o servidor reconhece pelos bytes: image/png, "), "{html}");
    }

    #[test]
    fn t118_regras_validas_em_opcional_float_array_e_map() {
        let fonte = concat!(
            "record P\n",
            "    preco: float minimo 0, maximo 9.5, padrao 1\n",
            "    email: string? formato email, padrao nil\n",
            "    tags: {string} tamanho 0..3\n",
            "    m: {string: integer} tamanho 1..2\n",
            "    t: integer um_de(1, 2), padrao 2\n",
            "end\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {tags = {}, m = {}}\n",
            "    return #p.validar()\n",
            "end",
        );
        check_source(fonte).expect("deveria tipar");
    }

    #[test]
    fn t118_validar_e_gerado_e_vale_por_aninhamento() {
        let fonte = concat!(
            "record Item\n    nome: string tamanho 1..5\nend\n",
            "record Lista\n    itens: {Item}\nend\n",
            "record Caixa\n    lista: Lista?\nend\n",
            "record Solto\n    n: integer padrao 3\nend\n",
            "function main(args: {string}): integer\n",
            "    local c: Caixa = {lista = nil}\n",
            "    local s: Solto = {}\n",
            "    return #c.validar() + s.n\n",
            "end",
        );
        let programa = check_source(fonte).expect("deveria tipar");
        let validaveis: Vec<&str> = programa
            .iter()
            .filter_map(|t| match t {
                TypedTopLevel::Record {
                    name,
                    validavel: true,
                    ..
                } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(validaveis, vec!["Item", "Lista", "Caixa"]);
        // `padrao` sozinho não pede `validar()`.
        let erros = mensagens(
            &check_source(&fonte.replace("#c.validar() + s.n", "#s.validar()"))
                .expect_err("Solto não tem validar"),
        );
        assert!(erros.contains("não tem método 'validar'"), "{erros}");
    }

    #[test]
    fn t118_validar_do_usuario_so_conflita_com_regra() {
        let erros = t118_erro(
            "record P\n    n: integer minimo 1\nend\nfunction P:validar(): integer\n    return 1\nend\n",
        );
        assert!(
            erros.contains("o record 'P' tem regras de validação, e 'validar' é gerado pelo compilador"),
            "{erros}"
        );
        let fonte = "record P\n    n: integer\nend\nfunction P:validar(): integer\n    return 1\nend\nfunction main(args: {string}): integer\n    return 0\nend";
        check_source(fonte).expect("sem regra, 'validar' é do usuário");
    }

    #[test]
    fn t118_padrao_preenche_o_campo_omitido_no_literal() {
        let fonte = concat!(
            "record P\n    n: integer padrao 2\n    f: float padrao 1\n    o: string? padrao \"x\"\n    s: string\nend\n",
            "function main(args: {string}): integer\n",
            "    local p: P = {s = \"a\"}\n",
            "    return p.n\n",
            "end",
        );
        let programa = check_source(fonte).expect("deveria tipar");
        let texto = format!("{programa:?}");
        assert!(texto.contains("Integer(2)"), "{texto}");
        assert!(texto.contains("Float(1.0)"), "{texto}");
        assert!(texto.contains("SomeOf"), "o padrão de opcional vira Some: {texto}");
        let erros = t118_erro("record P\n    n: integer\nend\nfunction f(): P\n    return {}\nend\n");
        assert!(erros.contains("falta o campo 'n'"), "{erros}");
    }

    #[test]
    fn t118_tamanho_de_map_com_cerquilha() {
        let fonte = "function main(args: {string}): integer\n    local m: {string: integer} = {}\n    m[\"a\"] = 1\n    return #m\nend";
        check_source(fonte).expect("`#` vale sobre map desde a T118");
    }

    // ---- T126: variáveis de módulo -----------------------------------------

    #[test]
    fn t130_local_opcional_sobre_valor_ja_opcional_nao_vira_duplo() {
        // `local k? = x` com `x: string?` é `string?`: o `~= nil` estreita, e
        // a sugestão da mensagem de `local k = x` funciona como escrita.
        check_source(
            "function f(x: string?): integer\n    local k? = x\n    if k ~= nil then\n        \
             if k == \"a\" then\n            return 1\n        end\n        print(k)\n    end\n    \
             return 0\nend\nfunction main(args: {string}): integer\n    return f(nil)\nend\n",
        )
        .unwrap_or_else(|e| panic!("{}", mensagens(&e)));
    }

    #[test]
    fn t126_variavel_de_modulo_tipa_e_os_usos_viram_modvar() {
        let fonte = "local n = 1\n\
                     local xs: {integer} = {}\n\
                     local nome: string? = nil\n\
                     function soma(): integer\n    n = n + 1\n    xs[#xs + 1] = n\n    return #xs\nend\n\
                     function sombra(): integer\n    local n = 10\n    return n\nend\n\
                     function main(args: {string}): integer\n    return soma()\nend";
        let programa = check_source(fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let vars: Vec<(&str, String)> = programa
            .iter()
            .filter_map(|t| match t {
                TypedTopLevel::Var { name, ty, .. } => Some((name.as_str(), type_name(ty))),
                _ => None,
            })
            .collect();
        assert_eq!(
            vars,
            vec![("n", "integer".to_string()), ("xs", "{integer}".to_string()), ("nome", "string?".to_string())]
        );
        let corpo = |nome: &str| {
            programa
                .iter()
                .find_map(|t| match t {
                    TypedTopLevel::Func { name, body, .. } if name == nome => Some(format!("{body:?}")),
                    _ => None,
                })
                .unwrap()
        };
        assert!(corpo("soma").contains("ModVar(\"n\")"), "{}", corpo("soma"));
        assert!(corpo("soma").contains("ModVar(\"xs\")"));
        // A local `n` esconde a variável de módulo.
        assert!(!corpo("sombra").contains("ModVar"), "{}", corpo("sombra"));
    }

    #[test]
    fn t126_recusas_das_variaveis_de_modulo() {
        let erro = |fonte: &str| mensagens(&check_source(fonte).unwrap_err());
        let main = "function main(args: {string}): integer\n    return 0\nend\n";
        assert!(
            erro(&format!("local a = 1\nlocal b = a + 1\n{main}"))
                .contains("o valor inicial de uma variável de módulo não pode ler outra variável de módulo ('a')")
        );
        assert!(
            erro(&format!("import tempo\nlocal ms = tempo.duracao_ms(\"2s\")\n{main}")).contains(
                "o valor inicial de 'ms' chama 'tempo.duracao_ms', que é falível: o valor inicial de uma variável de módulo não pode ter efeitos."
            )
        );
        assert!(
            erro(&format!("local a = 1\nfunction le(): integer\n    return a\nend\nlocal b = le()\n{main}"))
                .contains("chama 'le', que usa o estado do módulo")
        );
        assert!(
            erro(&format!("import data\nlocal df: data.DataFrame? = nil\n{main}"))
                .contains("a variável de módulo 'df' não pode guardar um data.DataFrame (tipo opaco).")
        );
        assert!(
            erro(&format!("function x(): integer\n    return 1\nend\nlocal x = 2\n{main}"))
                .contains("'x' já foi declarado antes.")
        );
        // Ler como valor junto de uma chamada com estado é permitido (os
        // backends leem uma cópia); emprestar, não.
        let base = "local xs: {integer} = {}\n\
                    function soma(): integer\n    return #xs\nend\n\
                    function poe(v: {integer})\n    xs[1] = #v\nend\n\
                    function pura(v: {integer}, n: integer): integer\n    return #v + n\nend\n";
        let main = |corpo: &str| format!("{base}function main(args: {{string}}): integer\n{corpo}\n    return 0\nend");
        check_source(&main("    print(\"\" .. #xs .. soma() .. xs[1])")).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        check_source(&main("    print(\"\" .. pura(xs, 1))")).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let emprestimo = erro(&main("    print(\"\" .. pura(xs, soma()))"));
        assert!(
            emprestimo.contains("esta expressão passa a variável de módulo 'xs' por referência a 'pura' e chama 'soma', que usa o estado do módulo"),
            "{emprestimo}"
        );
        let proprio = erro(&main("    poe(xs)"));
        assert!(
            proprio.contains("'poe' usa o estado do módulo e recebe a variável de módulo 'xs' por referência"),
            "{proprio}"
        );
        // Opcional de módulo não estreita: a mensagem pede uma local.
        assert!(erro(
            "record P\n    nome: string\nend\nlocal p: P? = nil\n\
             function main(args: {string}): integer\n    if p ~= nil then\n        print(p.nome)\n    end\n    return 0\nend",
        )
        .contains("guarde-o num `local`"));
    }

    #[test]
    fn t126_alvo_inteiro_aceita_chamada_com_estado_e_indice_nao() {
        let base = "local xs: {integer} = {1}\nlocal n = 0\n\
                    function prox(): integer\n    n = n + 1\n    return n\nend\n";
        let main = |corpo: &str| format!("{base}function main(args: {{string}}): integer\n{corpo}\n    return 0\nend");
        check_source(&main("    n = prox()\n    xs[1] = prox()")).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        assert!(mensagens(&check_source(&main("    xs[prox()] = 5")).unwrap_err()).contains("chama 'prox'"));
    }

    // ---- T146: decimal -------------------------------------------------

    #[test]
    fn t146_decimal_tipa_literais_contas_comparacoes_e_casts() {
        let fonte = concat!(
            "import decimal\n",
            "record Gasto\n",
            "    valor: decimal minimo 0.01, padrao 1\n",
            "    gorjeta: decimal?\n",
            "end\n",
            "function f(g: Gasto, n: integer): decimal\n",
            "    local a: decimal = 32.90\n",
            "    local b: decimal? = -1.5\n",
            "    local c = g.valor * n + 0.10 - a\n",
            "    if c > 10 and c ~= 3 and 2 <= c then\n",
            "        return -c\n",
            "    end\n",
            "    local t = \"total: \" .. c\n",
            "    local x = (c as float) + 1.5\n",
            "    return decimal.divide((n as decimal) * 2, a, 2)\n",
            "end\n",
            "function main(args: {string}): integer\n",
            "    return 0\n",
            "end\n",
        );
        let programa = check_source(fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let corpo = programa
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Func { name, body, .. } if name == "f" => Some(body),
                _ => None,
            })
            .expect("f");
        // O literal guarda as casas escritas.
        let TypedStat::Block { stats, .. } = corpo.as_ref() else {
            panic!("{corpo:?}");
        };
        let TypedStat::Decl { value, .. } = &stats[0] else {
            panic!("{:?}", stats[0]);
        };
        assert_eq!(value.kind, TypedExpKind::Decimal("32.90".into()));
    }

    #[test]
    fn t146_erros_de_decimal_com_posicao() {
        let casos: &[(&str, &str, (usize, usize))] = &[
            (
                "    local a: decimal = 1\n    local b = a / 2",
                "`/` não divide decimais: use `decimal.divide(a, b, casas)`",
                (4, 17),
            ),
            (
                "    local a: decimal = 1\n    local x: float = 0.5\n    local b = a + x",
                "`+` não mistura decimal com float",
                (5, 19),
            ),
            (
                "    local a: decimal = 1\n    local b = a % 2",
                "`%` não vale para decimal",
                (4, 17),
            ),
            ("    local a: decimal = 1e3", "literal decimal inválido: '1e3' não é um decimal", (3, 24)),
            (
                "    local a: decimal = 1.12345678901234567890123456789",
                "tem 29 casas, e um decimal tem no máximo 28",
                (3, 24),
            ),
            ("    local x = 0.5 as decimal\n    local y = x", "", (0, 0)),
            ("    local x: float = 0.5\n    local y = x as decimal", "float não vira decimal por `as`", (4, 17)),
            ("    local a: decimal = 1\n    local n = a as integer", "decimal não vira integer por `as`", (4, 17)),
            ("    local a: decimal = 1\n    local v = a as value", "decimal não sobe para `value`", (4, 17)),
            ("    local n = 1\n    local a: decimal = n", "esperado decimal, encontrado integer", (4, 11)),
            ("    local a: decimal = 1\n    local b = a and true", "operando de `and` precisa ser boolean, encontrado decimal", (4, 15)),
            ("    local a: decimal = 1\n    local b = a == \"1\"", "operando de `==` com decimal precisa ser decimal ou integer, encontrado string", (4, 20)),
        ];
        for (corpo, esperado, (linha, coluna)) in casos {
            let fonte = format!("import decimal\nfunction main(args: {{string}}): integer\n{corpo}\n    return 0\nend\n");
            let resultado = check_source(&fonte);
            if esperado.is_empty() {
                resultado.unwrap_or_else(|e| panic!("{corpo}: {}", mensagens(&e)));
                continue;
            }
            let erros = resultado.expect_err(corpo);
            let erro = erros
                .iter()
                .find(|e| e.message.contains(esperado))
                .unwrap_or_else(|| panic!("{corpo}: {}", mensagens(&erros)));
            assert_eq!((erro.loc.line, erro.loc.col), (*linha, *coluna), "{corpo}: {}", erro.message);
        }
        let erros = check_source("record decimal\n    x: integer\nend\nfunction main(args: {string}): integer\n    return 0\nend\n")
            .expect_err("record decimal");
        assert!(mensagens(&erros).contains("'decimal' é o nome de um tipo da linguagem; escolha outro nome de record."));
    }

    #[test]
    fn t147_datas_tipam_literais_comparacoes_concat_e_tempo() {
        let fonte = "import tempo\n\
            record Recibo\n    dia: data\n    criado_em: data_hora\n    vence: data?\nend\n\
            function main(args: {string}): integer\n\
            \x20   local d: data = \"2026-12-11\"\n\
            \x20   local antes: data = \"1969-12-31\"\n\
            \x20   local t: data_hora = \"2026-12-11T10:45:00-03:00\"\n\
            \x20   local r: Recibo = {dia = d, criado_em = t, vence = \"2027-01-10\"}\n\
            \x20   local depois = tempo.soma_dias(d, 30)\n\
            \x20   local ok = d < \"2027-01-01\" and antes <= d and r.dia == d\n\
            \x20   local s = \"dia \" .. d .. \" às \" .. t\n\
            \x20   local n = tempo.dias_entre(antes, d) + tempo.ano(depois)\n\
            \x20   local talvez? = tempo.data_de_texto(\"2026-02-30\")\n\
            \x20   if talvez ~= nil and ok then\n        print(s .. n)\n    end\n\
            \x20   return 0\nend\n";
        let programa = check_source(fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let corpo = programa
            .iter()
            .find_map(|top| match top {
                TypedTopLevel::Func { name, body, .. } if name == "main" => Some(body),
                _ => None,
            })
            .expect("main");
        let TypedStat::Block { stats, .. } = corpo.as_ref() else {
            panic!("corpo do main");
        };
        let valores: Vec<&TypedExp> = stats
            .iter()
            .filter_map(|st| match st {
                TypedStat::Decl { value, .. } => Some(value),
                _ => None,
            })
            .collect();
        assert!(matches!(valores[0].kind, TypedExpKind::Data(20798)), "{:?}", valores[0].kind);
        assert!(matches!(valores[1].kind, TypedExpKind::Data(-1)), "{:?}", valores[1].kind);
        assert!(
            matches!(valores[2].kind, TypedExpKind::DataHora(1_796_996_700_000)),
            "{:?}",
            valores[2].kind
        );
        assert_eq!(valores[4].ty, Type::Data);
        assert_eq!(valores[5].ty, Type::Boolean);
        assert_eq!(valores[6].ty, Type::String);
        assert_eq!(valores[7].ty, Type::Integer);
        assert_eq!(valores[8].ty, Type::Option { base: Box::new(Type::Data) });
    }

    #[test]
    fn t147_erros_de_data_com_posicao() {
        let casos: &[(&str, &str, (usize, usize))] = &[
            ("    local d: data = \"2026-02-30\"", "literal data inválido: \"2026-02-30\"", (3, 21)),
            ("    local d: data = \"11/12/2026\"", "uma data é \"AAAA-MM-DD\"", (3, 21)),
            ("    local t: data_hora = \"2026-12-11T10:45:00\"", "literal data_hora inválido", (3, 26)),
            (
                "    local d: data = \"2026-12-11\"\n    local e = d + 1",
                "`+` não faz conta com data: use `tempo.soma_dias(d, n)`",
                (4, 17),
            ),
            (
                "    local t: data_hora = \"2026-12-11T00:00:00Z\"\n    local u = t - t",
                "`-` não faz conta com data_hora: use `tempo.soma_segundos(t, n)`",
                (4, 17),
            ),
            (
                "    local d: data = \"2026-12-11\"\n    local t: data_hora = \"2026-12-11T00:00:00Z\"\n    local b = d < t",
                "operando de `<` com data precisa ser data, encontrado data_hora",
                (5, 19),
            ),
            (
                "    local d: data = \"2026-12-11\"\n    local b = d == 20798",
                "operando de `==` com data precisa ser data, encontrado integer",
                (4, 20),
            ),
            ("    local d: data = \"2026-12-11\"\n    local v = d as value", "data não sobe para `value`", (4, 17)),
            ("    local s = \"2026-12-11\"\n    local d: data = s", "esperado data, encontrado string", (4, 11)),
            ("    local d = tempo.data(2026, 12, 11)\n    local m = d * 2", "`*` não vale para data", (4, 17)),
        ];
        for (corpo, esperado, (linha, coluna)) in casos {
            let fonte = format!("import tempo\nfunction main(args: {{string}}): integer\n{corpo}\n    return 0\nend\n");
            let erros = check_source(&fonte).expect_err(corpo);
            let erro = erros
                .iter()
                .find(|e| e.message.contains(esperado))
                .unwrap_or_else(|| panic!("{corpo}: {}", mensagens(&erros)));
            assert_eq!((erro.loc.line, erro.loc.col), (*linha, *coluna), "{corpo}: {}", erro.message);
        }
        for nome in ["data", "data_hora"] {
            let erros = check_source(&format!(
                "enum {nome}\n    A\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
            ))
            .expect_err(nome);
            assert!(
                mensagens(&erros).contains(&format!("'{nome}' é o nome de um tipo da linguagem")),
                "{}",
                mensagens(&erros)
            );
        }
    }

    #[test]
    fn t147_o_relogio_fica_fora_do_componente_e_do_valor_inicial() {
        let fonte = "import tempo\n\
            local inicio = tempo.agora()\n\
            function hoje_aqui(): data\n    return tempo.hoje(\"America/Sao_Paulo\")\nend\n\
            componente Calendario\n    prop dia: data\n\
            \x20   function eh_hoje(): boolean\n        return dia == hoje_aqui()\n    end\nend\n\
            function main(args: {string}): integer\n    return 0\nend\n";
        let erros = check_source(fonte).expect_err("relógio");
        let textos = mensagens(&erros);
        for esperado in [
            "o valor inicial de 'inicio' chama 'tempo.agora', que lê o relógio",
            "no componente 'Calendario', a função 'eh_hoje' lê o relógio",
        ] {
            assert!(textos.contains(esperado), "faltou {esperado}: {textos}");
        }
        // Fora do componente, o relógio é só uma função como as outras.
        let ok = "import tempo\nfunction main(args: {string}): integer\n    local t = tempo.agora()\n    print(\"\" .. tempo.data_local(t, \"UTC\"))\n    return 0\nend\n";
        check_source(ok).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
    }

    // ---- T148: modelo ------------------------------------------------------

    const T148_GASTOS: &str = "enum Forma\n    Pix\n    Cartao\nend\n\
        modelo Categoria\n    nome: string          tamanho 1..60, unico\n    gastos: {Gasto}\nend\n\
        modelo Gasto\n    descricao: string     tamanho 1..200\n    valor: decimal        casas 2, minimo 0.01\n\
        \x20   dia: data             indice\n    forma: Forma\n    categoria: Categoria\n\
        \x20   nota: string?         privado\n    criado_em: data_hora  automatico\nend\n";

    fn t148_modelo<'p>(programa: &'p TypedProgram, nome: &str) -> &'p MetaModelo {
        programa
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Modelo { meta, .. } if meta.nome == nome => Some(meta),
                _ => None,
            })
            .unwrap_or_else(|| panic!("sem o modelo {nome}"))
    }

    fn t148_campos(programa: &TypedProgram, nome: &str) -> Vec<(String, Type)> {
        programa
            .iter()
            .find_map(|t| match t {
                TypedTopLevel::Record { name, fields, .. } if name == nome => Some(fields.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("sem o record {nome}"))
    }

    #[test]
    fn t148_modelo_vira_record_com_metadados() {
        let fonte = format!("{T148_GASTOS}function main(args: {{string}}): integer\n    return 0\nend\n");
        let programa = check_source(&fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let campos = t148_campos(&programa, "Gasto");
        let nomes: Vec<&str> = campos.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            nomes,
            ["id", "descricao", "valor", "dia", "forma", "categoria_id", "categoria", "nota", "criado_em"]
        );
        assert_eq!(campos[0].1, Type::Integer);
        assert_eq!(campos[5].1, Type::Integer);
        assert!(
            matches!(&campos[6].1, Type::Relacao { base } if matches!(&**base, Type::Record { name, .. } if name == "Categoria")),
            "{:?}",
            campos[6].1
        );
        let gasto = t148_modelo(&programa, "Gasto");
        assert_eq!(gasto.tabela, "gasto");
        let colunas: Vec<&str> = gasto.colunas.iter().map(|c| c.campo.as_str()).collect();
        assert_eq!(colunas, ["id", "descricao", "valor", "dia", "forma", "categoria_id", "nota", "criado_em"]);
        let c = |n| gasto.coluna(n).unwrap();
        assert_eq!(c("id").tipo, TipoDeColuna::Id);
        assert_eq!(c("descricao").tipo, TipoDeColuna::Texto { maximo: Some(200) });
        assert_eq!(c("valor").tipo, TipoDeColuna::Decimal { casas: 2 });
        assert!(c("dia").indice && !c("dia").unico);
        assert_eq!(
            c("forma").tipo,
            TipoDeColuna::Enum { nome: "Forma".to_string(), variantes: vec!["Pix".to_string(), "Cartao".to_string()] }
        );
        let alvo = AlvoDeModelo { modulo: None, nome: "Categoria".to_string() };
        assert_eq!(c("categoria_id").referencia, Some(alvo.clone()));
        assert!(c("categoria_id").indice && !c("categoria_id").nulo);
        assert!(c("nota").nulo && c("nota").privado && gasto.privado("nota"));
        assert!(c("criado_em").automatico);
        assert_eq!(c("criado_em").tipo, TipoDeColuna::DataHora);
        assert_eq!(
            gasto.relacoes,
            [RelacaoDeModelo::PertenceA {
                campo: "categoria".to_string(),
                coluna: "categoria_id".to_string(),
                alvo,
                opcional: false,
            }]
        );
        let categoria = t148_modelo(&programa, "Categoria");
        assert!(categoria.coluna("nome").unwrap().unico);
        assert_eq!(categoria.coluna("nome").unwrap().tipo, TipoDeColuna::Texto { maximo: Some(60) });
        assert_eq!(
            categoria.relacoes,
            [RelacaoDeModelo::TemMuitos {
                campo: "gastos".to_string(),
                alvo: AlvoDeModelo { modulo: None, nome: "Gasto".to_string() },
                coluna_de_la: "categoria_id".to_string(),
            }]
        );
    }

    #[test]
    fn t148_tabela_por_e_muitos_para_muitos() {
        let fonte = "modelo ItemDoPedido\n    n: integer\nend\n\
            modelo Outro\n    tabela \"outros\"\n    n: integer\nend\n\
            modelo P\n    nome: string\n    chegadas: {T} por destino\nend\n\
            modelo T\n    origem: P\n    destino: P?\nend\n\
            modelo Aluno\n    nome: string\n    turmas: {Turma}\nend\n\
            modelo Turma\n    nome: string\n    alunos: {Aluno}\nend\n\
            function main(args: {string}): integer\n    return 0\nend\n";
        let programa = check_source(fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        assert_eq!(t148_modelo(&programa, "ItemDoPedido").tabela, "item_do_pedido");
        assert_eq!(t148_modelo(&programa, "Outro").tabela, "outros");
        assert!(matches!(
            &t148_modelo(&programa, "P").relacoes[..],
            [RelacaoDeModelo::TemMuitos { coluna_de_la, .. }] if coluna_de_la == "destino_id"
        ));
        let t = t148_modelo(&programa, "T");
        assert!(t.coluna("destino_id").unwrap().nulo && !t.coluna("origem_id").unwrap().nulo);
        assert!(matches!(&t148_campos(&programa, "T")[3].1, Type::Option { .. }));
        for (modelo, daqui, de_la) in [("Aluno", "aluno_id", "turma_id"), ("Turma", "turma_id", "aluno_id")] {
            match &t148_modelo(&programa, modelo).relacoes[..] {
                [RelacaoDeModelo::MuitosParaMuitos { tabela_de_ligacao, coluna_daqui, coluna_de_la, .. }] => {
                    assert_eq!(tabela_de_ligacao, "aluno_turma");
                    assert_eq!((coluna_daqui.as_str(), coluna_de_la.as_str()), (daqui, de_la));
                }
                outro => panic!("{modelo}: {outro:?}"),
            }
        }
    }

    #[test]
    fn t148_erros_do_modelo_com_posicao() {
        let cat = "modelo Categoria\n    nome: string  tamanho 1..60, unico\nend\n";
        let casos: &[(String, &str, (usize, usize))] = &[
            (format!("{cat}modelo G\n    id: integer\nend\n"), "o modelo 'G' já tem `id: integer`", (5, 5)),
            (
                format!("{cat}modelo G\n    categoria: Categoria\n    categoria_id: integer\nend\n"),
                "'categoria_id' é a coluna da relação 'categoria' de 'G', criada por ela",
                (6, 5),
            ),
            (format!("{cat}modelo G\n    nome: string  casas 2\nend\n"), "'casas' vale para decimal, e o campo 'nome' de 'G' é string.", (5, 19)),
            (format!("{cat}modelo G\n    v: decimal  casas 19\nend\n"), "'casas 19' no campo 'v': de 0 a 18 casas.", (5, 17)),
            (format!("{cat}modelo G\n    n: integer  automatico\nend\n"), "'automatico' vale para data e data_hora", (5, 17)),
            (format!("{cat}modelo G\n    tags: {{string}}\nend\n"), "o campo 'tags' de 'G': {string} não cabe numa coluna.", (5, 5)),
            (
                format!("record P\n    x: integer\nend\n{cat}modelo G\n    p: P\nend\n"),
                "'P' é um record, e não um modelo: declare-o como `modelo` para ter uma relação",
                (8, 5),
            ),
            (
                format!("enum E\n    A(integer)\n    B\nend\n{cat}modelo G\n    e: E\nend\n"),
                "o enum 'E' tem variante com dados",
                (9, 5),
            ),
            (
                format!("{cat}modelo G\n    cats: {{Categoria}}\nend\n"),
                "'cats: {Categoria}' de 'G' não tem o outro lado: 'Categoria' precisa de um campo 'G' (pertence a) ou '{G}' (muitos para muitos).",
                (5, 5),
            ),
            (
                "modelo P\n    nome: string\n    a: {T}\nend\nmodelo T\n    origem: P\n    destino: P\nend\n".to_string(),
                "'a: {T}' de 'P' é ambíguo: 'T' pertence a 'P' por origem e destino. Diga qual com `por campo`.",
                (3, 5),
            ),
            (
                "modelo P\n    nome: string\n    a: {T} por meio\nend\nmodelo T\n    origem: P\nend\n".to_string(),
                "'T' não tem o campo 'meio: P' para `por meio`.",
                (3, 16),
            ),
            (format!("{cat}modelo G\n    nome: string por x\nend\n"), "`por` só vale num campo `{Modelo}` (tem muitos)", (5, 22)),
            (
                format!("{cat}modelo G\n    categoria: Categoria  tamanho 1..2\nend\n"),
                "'categoria' é uma relação de 'G', e relação não tem regra de validação.",
                (5, 27),
            ),
            (
                format!("{cat}modelo G\n    categoria: Categoria  automatico\nend\n"),
                "'automatico' não vale na relação 'categoria' de 'G' (só `unico` e `indice`, na coluna dela).",
                (5, 27),
            ),
            (
                "modelo A\n    n: string\nend\nmodelo B\n    tabela \"a\"\n    n: string\nend\n".to_string(),
                "a tabela 'a' já é do modelo 'A'",
                (5, 5),
            ),
            ("modelo A\n    tabela \"Ab-c\"\n    n: string\nend\n".to_string(), "'Ab-c' não serve de nome de tabela", (2, 5)),
            ("modelo A\n    n: string  unico, unico\nend\n".to_string(), "o modificador 'unico' aparece duas vezes", (2, 23)),
            (
                "modelo P\n    nome: string\n    amigos: {P}\nend\n".to_string(),
                "muitos para muitos de um modelo com ele mesmo ainda não existe",
                (3, 5),
            ),
            (
                format!("{cat}modelo G\n    categoria: Categoria\nend\nfunction f()\n    local c: Categoria = {{nome = \"x\"}}\n    local g: G = {{categoria_id = 1, categoria = c}}\nend\n"),
                "'categoria' é uma relação de 'G' e não entra no literal: quem a preenche é a consulta; dê o 'categoria_id'.",
                (9, 37),
            ),
            (
                format!("{cat}modelo G\n    categoria: Categoria\nend\nfunction f()\n    local g: G = {{categoria_id = 1}}\n    g.categoria.nome = \"y\"\nend\n"),
                "não é possível atribuir através da relação 'categoria' de 'G': quem a preenche é a consulta. Para trocar, atribua 'categoria_id'.",
                (9, 5),
            ),
            (
                format!("import json\n{cat}function f()\n    local c = json.decodifica(\"{{}}\") as Categoria\nend\n"),
                "json.decodifica não produz Categoria: 'Categoria' é um modelo, e dado de fora chega num record declarado",
                (6, 30),
            ),
            (
                format!("import json\n{cat}record R\n    cs: {{Categoria}}\nend\nfunction f()\n    local r = json.decodifica(\"{{}}\") as R\nend\n"),
                "json.decodifica não produz R: 'Categoria' é um modelo",
                (9, 30),
            ),
            (
                format!("{cat}rotas api\n    post \"/c\" -> cria\nend\nfunction cria(c: Categoria): Categoria\n    return c\nend\n"),
                "o parâmetro 'c' de 'cria' é Categoria: 'Categoria' é um modelo",
                (5, 5),
            ),
        ];
        for (fonte, esperado, (linha, coluna)) in casos {
            let erros = check_source(fonte).expect_err(fonte);
            let erro = erros
                .iter()
                .find(|e| e.message.contains(esperado))
                .unwrap_or_else(|| panic!("{fonte}: {}", mensagens(&erros)));
            assert_eq!((erro.loc.line, erro.loc.col), (*linha, *coluna), "{fonte}: {}", erro.message);
        }
    }

    #[test]
    fn t153_indice_de_texto_pede_tamanho() {
        let casos: &[(&str, &str, (usize, usize))] = &[
            (
                "modelo A\n    n: string  unico\nend\n",
                "'unico' no campo 'n' de 'A': o índice de um texto precisa de limite (o MySQL não indexa \
                 texto sem tamanho). Dê um `tamanho a..b` ao campo, até 768.",
                (2, 16),
            ),
            ("modelo A\n    n: string?  indice\nend\n", "'indice' no campo 'n' de 'A': o índice de um texto", (2, 17)),
            (
                "modelo A\n    n: string  tamanho 1..800, indice\nend\n",
                "'indice' no campo 'n' de 'A': num índice, o texto vai até 768 caracteres, e o `tamanho` \
                 deste vai até 800.",
                (2, 32),
            ),
        ];
        for (fonte, esperado, (linha, coluna)) in casos {
            let erros = check_source(fonte).expect_err(fonte);
            let erro = erros
                .iter()
                .find(|e| e.message.contains(esperado))
                .unwrap_or_else(|| panic!("{fonte}: {}", mensagens(&erros)));
            assert_eq!((erro.loc.line, erro.loc.col), (*linha, *coluna), "{fonte}: {}", erro.message);
        }
        // Com limite até 768, e em quem não é texto, vale.
        check_source(
            "modelo A\n    n: string  tamanho 1..768, unico\n    d: data  indice\n    k: integer  unico\nend\n\
             function main(args: {string}): integer\n    return 0\nend\n",
        )
            .unwrap_or_else(|e| panic!("{}", mensagens(&e)));
    }

    #[test]
    fn t148_literal_omite_id_relacao_e_automatico() {
        let fonte = format!(
            "{T148_GASTOS}function f(g: Gasto): string\n    return g.categoria.nome\nend\n\
             function main(args: {{string}}): integer\n\
             \x20   local g: Gasto = {{descricao = \"x\", valor = 1.50, dia = \"2026-12-11\", forma = Pix, categoria_id = 1, nota = nil}}\n\
             \x20   local c: Categoria = {{nome = \"Casa\"}}\n    return 0\nend\n"
        );
        let programa = check_source(&fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        // Os valores das declarações e dos `return` do nível de cima.
        let mut exps = Vec::new();
        for top in &programa {
            if let TypedTopLevel::Func { body, .. } = top
                && let TypedStat::Block { stats, .. } = &**body
            {
                for s in stats {
                    match s {
                        TypedStat::Decl { value, .. } => exps.push(value.clone()),
                        TypedStat::Return { exps: es, .. } => exps.extend(es.iter().cloned()),
                        _ => {}
                    }
                }
            }
        }
        let mut literais = Vec::new();
        let mut leituras = Vec::new();
        for e in &exps {
            match &e.kind {
                TypedExpKind::RecordLit { type_name, fields } => literais.push((type_name.clone(), fields.clone())),
                // `g.categoria.nome`: o campo `nome` de uma leitura da relação.
                TypedExpKind::Field { base, .. } => {
                    if let TypedExpKind::LeRelacao { modelo, campo, .. } = &base.kind {
                        leituras.push((modelo.clone(), campo.clone(), base.ty.clone()));
                    }
                }
                _ => {}
            }
        }
        let gasto = &literais.iter().find(|(n, _)| n == "Gasto").unwrap().1;
        let valor = |n: &str| &gasto.iter().find(|(c, _)| c == n).unwrap().1.kind;
        assert_eq!(*valor("id"), TypedExpKind::Integer(0));
        assert_eq!(*valor("categoria"), TypedExpKind::RelacaoVazia);
        assert_eq!(*valor("criado_em"), TypedExpKind::DataHora(0));
        let categoria = &literais.iter().find(|(n, _)| n == "Categoria").unwrap().1;
        assert_eq!(categoria.iter().find(|(c, _)| c == "gastos").unwrap().1.kind, TypedExpKind::RelacaoVazia);
        assert!(
            matches!(&leituras[..], [(m, c, Type::Record { name, .. })] if m == "Gasto" && c == "categoria" && name == "Categoria"),
            "{leituras:?}"
        );
        // Sem um campo obrigatório comum, o literal continua errado.
        let sem = format!("{T148_GASTOS}function f()\n    local g: Gasto = {{valor = 1.50, dia = \"2026-12-11\", forma = Pix, categoria_id = 1, nota = nil}}\nend\n");
        assert!(mensagens(&check_source(&sem).expect_err("descricao")).contains("falta o campo 'descricao' no construtor de 'Gasto'."));
    }

    #[test]
    fn t148_privado_fica_fora_do_componente() {
        let fonte = format!(
            "{T148_GASTOS}componente Detalhe\n    prop g: Gasto\n\
             \x20   function resumo(): string\n        return g.descricao .. (g.nota or \"\")\n    end\nend\n\
             function servidor(g: Gasto): string\n    local n? = g.nota\n    return g.descricao\nend\n\
             function main(args: {{string}}): integer\n    return 0\nend\n"
        );
        let erros = check_source(&fonte).expect_err("privado");
        let textos = mensagens(&erros);
        assert!(
            textos.contains("o campo 'nota' de 'Gasto' é `privado` e não chega ao navegador: o componente 'Detalhe' não pode lê-lo."),
            "{textos}"
        );
        assert_eq!(erros.len(), 1, "{textos}");
    }

    // ---- T150: consultas ----------------------------------------------

    /// 22 linhas: a função dos casos começa na 23, e o corpo na 24.
    const T150_BASE: &str = "import tempo\nenum Forma\n    Pix\n    Cartao\nend\n\
        modelo Categoria\n    nome: string\nend\n\
        modelo Gasto\n    descricao: string\n    valor: decimal\n    dia: data\n    forma: Forma\n\
        \x20   pago: boolean\n    categoria: Categoria?\n    nota: string?\n    criado_em: data_hora  automatico\nend\n\
        record Total\n    categoria_id: integer?\n    total: decimal\nend\n";

    #[test]
    fn t150_consultas_tipam_e_tem_efeitos() {
        let fonte = format!(
            "{T150_BASE}function f(busca: string?, n: integer, formas: {{Forma}}): {{Total}}\n\
             \x20   local c = Gasto.ordenar(dia).ordenar_desc(valor, descricao)\n\
             \x20   if busca ~= nil then\n        c = c.onde(descricao.contem(busca) or nota.comeca_com(busca))\n    end\n\
             \x20   c = c.onde(forma.em(formas) and valor.entre(1, 10.5) and categoria_id ~= nil and not pago)\n\
             \x20   c = c.onde(tempo.mes(dia) == n and tempo.dia_da_semana(dia) >= 6 and dia < \"2027-01-01\")\n\
             \x20   local todos = c.pagina(n, 20).todos()\n\
             \x20   local um? = c.limite(1).primeiro()\n\
             \x20   local quantos = c.contar()\n\
             \x20   local tem = c.existe()\n\
             \x20   local total = c.soma(valor)\n\
             \x20   local media? = c.media(valor)\n\
             \x20   local ultimo? = c.maximo(dia)\n\
             \x20   local primeiro_nome? = c.minimo(descricao)\n\
             \x20   local g = Gasto.agrupar(categoria_id, tempo.mes(dia))\n\
             \x20   return g.ordenar_desc(soma(valor)).ordenar(categoria_id).selecionar({{total = soma(valor), categoria_id = categoria_id}})\n\
             end\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
        );
        let programa = check_source(&fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let Some(TypedTopLevel::Func { body, inferido, .. }) =
            programa.iter().find(|t| matches!(t, TypedTopLevel::Func { name, .. } if name == "f"))
        else {
            panic!("sem f")
        };
        assert!(inferido.efeitos.assincrono && inferido.efeitos.falivel);
        let TypedStat::Block { stats, .. } = &**body else { panic!() };
        let tipos: Vec<(String, String)> = stats
            .iter()
            .filter_map(|s| match s {
                TypedStat::Decl { name, ty, .. } => Some((name.clone(), type_name(ty))),
                _ => None,
            })
            .collect();
        let esperado = [
            ("c", "consulta de Gasto"),
            ("todos", "{Gasto}"),
            ("um", "Gasto?"),
            ("quantos", "integer"),
            ("tem", "boolean"),
            ("total", "decimal"),
            ("media", "float?"),
            ("ultimo", "data?"),
            ("primeiro_nome", "string?"),
            ("g", "consulta de Gasto agrupada por categoria_id, tempo.mes(dia)"),
        ];
        assert_eq!(
            tipos,
            esperado.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>()
        );
        // O `selecionar` sai na ordem do record, não na do literal.
        let Some(TypedStat::Return { exps, .. }) = stats.last() else { panic!() };
        let TypedExpKind::FimDeConsulta { fim, .. } = &exps[0].kind else { panic!("{:?}", exps[0].kind) };
        let FimDeConsulta::Selecionar { record, campos } = &**fim else { panic!() };
        assert_eq!(record, "Total");
        assert_eq!(campos.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["categoria_id", "total"]);
        // Sem fim de consulta, a função continua pura.
        let pura = format!("{T150_BASE}function main(args: {{string}}): integer\n    local c = Gasto.onde(pago)\n    return 0\nend\n");
        let programa = check_source(&pura).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        assert!(programa.iter().any(|t| matches!(t, TypedTopLevel::Func { inferido, .. } if inferido.efeitos == crate::efeitos::Efeitos::NENHUM)));
    }

    #[test]
    fn t150_erros_da_consulta_com_posicao() {
        let corpo = |linhas: &str| {
            format!("{T150_BASE}function f(busca: string, n: integer)\n{linhas}\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n")
        };
        let casos: &[(String, &str, (usize, usize))] = &[
            (corpo("    local c = Gasto.onde(valor + 1 > 2)"), "na consulta, a coluna 'valor' entra em comparações", (24, 32)),
            (
                corpo("    local descricao = \"x\"\n    local c = Gasto.onde(descricao == \"y\")"),
                "'descricao' é coluna de 'Gasto' e também uma variável aqui: dentro de `onde`, o nome é a coluna. Renomeie a variável.",
                (25, 26),
            ),
            // T181: um módulo com o nome da coluna (o `email`).
            (
                format!("import data as descricao\n{}", corpo("    local c = Gasto.onde(descricao == \"y\")")),
                "'descricao' é coluna de 'Gasto' e também um módulo importado aqui: dentro de `onde`, o nome é a coluna. Importe o módulo com outro nome: `import data as outro_nome`.",
                (25, 26),
            ),
            (corpo("    local c = Gasto.onde(busca == \"y\" and descricao == busca)"), "", (0, 0)),
            (corpo("    local c = Gasto.onde(categoria == nil)"), "'categoria' é relação de 'Gasto': na consulta, use a coluna 'categoria_id'.", (24, 26)),
            (corpo("    local c = Gasto.onde(valor)"), "o `onde` precisa de uma condição (boolean), e esta é decimal.", (24, 26)),
            (corpo("    local c = Gasto.onde(valor > n)"), "'valor' é decimal, e o outro lado de `>` é integer. Converta com `as decimal`.", (24, 32)),
            (corpo("    local c = Gasto.onde(dia == nil)"), "'dia' não aceita nil (data): `== nil` nunca muda.", (24, 30)),
            (corpo("    local c = Gasto.onde(forma < Pix)"), "`<` não ordena Forma.", (24, 32)),
            (corpo("    local c = Gasto.onde(soma(valor) > 10)"), "'soma(...)': uma agregação não entra no `onde`", (24, 30)),
            (corpo("    local c = Gasto.ordenar(soma(valor))"), "'soma(...)': ordenar por uma agregação pede `agrupar` antes.", (24, 33)),
            (
                corpo("    local c = Gasto.agrupar(categoria_id).ordenar(dia)"),
                "a consulta está agrupada por categoria_id: ordene por um grupo ou por uma agregação, e não por 'dia'.",
                (24, 51),
            ),
            (
                corpo("    local xs = Gasto.agrupar(categoria_id).todos()"),
                "a consulta está agrupada (categoria_id) e termina em `selecionar`, e não em `todos`.",
                (24, 49),
            ),
            (
                corpo("    local ts = Gasto.agrupar(categoria_id).selecionar({categoria_id = categoria_id, total = soma(valor)})"),
                "`selecionar` monta um record declarado, e daqui não se vê qual",
                (24, 54),
            ),
            (
                corpo("    local ts: {Total} = Gasto.agrupar(forma).selecionar({categoria_id = categoria_id, total = soma(valor)})"),
                "o campo 'categoria_id' é 'categoria_id', que não está no `agrupar` (forma): use uma agregação ou agrupe por ele.",
                (24, 73),
            ),
            (
                corpo("    local ts: {Total} = Gasto.selecionar({categoria_id = categoria_id, total = soma(valor)})"),
                "sem `agrupar`, `selecionar` leva só agregações (uma linha com os totais) ou só colunas (uma linha por registro).",
                (24, 42),
            ),
            (
                corpo("    local ts: {Total} = Gasto.agrupar(categoria_id).selecionar({categoria_id = categoria_id})"),
                "faltam campos de 'Total' no `selecionar`: total.",
                (24, 64),
            ),
            (
                corpo("    local ts: {Total} = Gasto.agrupar(categoria_id).selecionar({categoria_id = categoria_id, total = media(valor)})"),
                "o campo 'total' de 'Total' é decimal, e 'media(valor)' dá float? (declare 'total: float?').",
                (24, 107),
            ),
            (
                corpo("    local ts: {Categoria} = Gasto.agrupar(descricao).selecionar({nome = descricao})"),
                "`selecionar` monta um record declarado com o que a consulta calcula, e 'Categoria' é um modelo",
                (24, 64),
            ),
            (corpo("    local x = Gasto.soma(descricao)"), "'soma' vale para colunas numéricas (integer, float, decimal), e 'descricao' é string.", (24, 26)),
            (
                corpo("    local c = Gasto.onde(descricao.contem(nota))"),
                "o argumento de `contem` é um valor do programa, e esta expressão usa a coluna 'nota'.",
                (24, 43),
            ),
            (corpo("    local c = Gasto.onde(valor.contem(\"x\"))"), "`contem` vale para texto, e 'valor' é decimal.", (24, 26)),
            (
                corpo("    local ns: {integer} = {1, 2}\n    local c = Gasto.onde(descricao.em(ns))"),
                "`em` recebe {string}, e o valor é {integer}.",
                (25, 39),
            ),
            (
                corpo("    local c = Gasto.onde(tempo.dia(dia) == 1)"),
                "na consulta, de `tempo` entram `ano`, `mes` e `dia_da_semana` sobre uma coluna `data`, e não 'dia'.",
                (24, 35),
            ),
            (
                corpo("    local c = Gasto.onde(tempo.ano(criado_em) == 2026)"),
                "na consulta, `tempo.ano` recebe uma coluna `data` de 'Gasto', e 'criado_em' é data_hora.",
                (24, 36),
            ),
            (corpo("    local xs = Gasto.onde(pago):todos()"), "a consulta se encadeia com ponto: escreva '.todos(...)', e não ':todos(...)'.", (24, 32)),
            (
                corpo("    local c = Gasto.onde(pago)\n    local x = c.filtrar(1)"),
                "'filtrar' não é operação de consulta. Os passos são",
                (25, 24),
            ),
            (corpo("    local c = Gasto.onde(pago).limite(\"a\")"), "'limite' recebe integer, e o valor é string.", (24, 39)),
            (corpo("    local c = Gasto.onde(pago, pago)"), "'onde' espera 1 argumento(s), mas recebeu 2.", (24, 25)),
            (corpo("    local c = Gasto.agrupar(valor + 1)"), "na consulta, a coluna 'valor' entra em comparações", (24, 35)),
            (
                corpo("    local c = Gasto.onde(f(descricao, n) == nil)"),
                "na consulta, a coluna 'descricao' não passa por funções do programa",
                (24, 27),
            ),
            (
                format!("{T150_BASE}function soma(x: integer): integer\n    return x\nend\nfunction f()\n    local ts: {{Total}} = Gasto.agrupar(categoria_id).selecionar({{categoria_id = categoria_id, total = soma(valor)}})\nend\n"),
                "'soma' é agregação dentro de `selecionar` e também um nome deste programa: renomeie a função ou a variável.",
                (27, 106),
            ),
            (
                format!("{T150_BASE}local c = Gasto.onde(pago)\nfunction main(args: {{string}}): integer\n    return 0\nend\n"),
                "'c' guardaria uma consulta no módulo: a consulta vive numa local",
                (23, 21),
            ),
            (
                format!("{T150_BASE}local n: integer = Gasto.contar()\nfunction main(args: {{string}}): integer\n    return 0\nend\n"),
                "o valor inicial de 'n' consulta o banco: o valor inicial de uma variável de módulo não pode ter efeitos.",
                (23, 32),
            ),
        ];
        let mut errados = Vec::new();
        for (fonte, esperado, (linha, coluna)) in casos {
            if esperado.is_empty() {
                // Uma variável que não é coluna convive com elas.
                check_source(fonte).unwrap_or_else(|e| panic!("{fonte}: {}", mensagens(&e)));
                continue;
            }
            let erros = check_source(fonte).expect_err(fonte);
            let Some(erro) = erros.iter().find(|e| e.message.contains(esperado)) else {
                errados.push(format!("{esperado}\n  => {}", mensagens(&erros)));
                continue;
            };
            if (erro.loc.line, erro.loc.col) != (*linha, *coluna) {
                errados.push(format!("{esperado}: em {}:{}", erro.loc.line, erro.loc.col));
            }
        }
        assert!(errados.is_empty(), "{}", errados.join("\n"));
    }

    // ---- T151: Active Record --------------------------------------------

    /// 17 linhas: a função dos casos começa na 18, e o corpo na 19.
    const T151_BASE: &str = "modelo Categoria\n    nome: string  tamanho 1..60, unico\n    gastos: {Gasto}\nend\n\
        modelo Gasto\n    descricao: string\n    valor: decimal\n    pago: boolean\n    categoria: Categoria?\n\
        \x20   nota: string?  privado\n    criado_em: data_hora  automatico\nend\n\
        record Novo\n    descricao: string\n    valor: decimal\n    pago: boolean\nend\n";

    #[test]
    fn t151_active_record_tipa_e_tem_efeitos() {
        let fonte = format!(
            "{T151_BASE}function f(dados: Novo, id: integer): integer\n\
             \x20   local g = Gasto.criar(dados)\n\
             \x20   local h = Gasto.criar({{descricao = \"x\", valor = 1.00, pago = false, categoria_id = nil, nota = \"n\"}})\n\
             \x20   g.pago = true\n    g:salvar()\n    h:excluir()\n\
             \x20   local um? = Gasto.com(categoria).buscar(id)\n\
             \x20   local cs = Categoria.com(gastos).todos()\n\
             \x20   for c in cs do\n        for x in c.gastos do\n            x:salvar()\n        end\n    end\n\
             \x20   local n = Gasto.onde(pago == false).atualizar({{pago = true, nota = nil}})\n\
             \x20   return n + Gasto.onde(pago).excluir()\n\
             end\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
        );
        let programa = check_source(&fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let Some(TypedTopLevel::Func { body, inferido, .. }) =
            programa.iter().find(|t| matches!(t, TypedTopLevel::Func { name, .. } if name == "f"))
        else {
            panic!("sem f")
        };
        assert!(inferido.efeitos.assincrono && inferido.efeitos.falivel);
        let TypedStat::Block { stats, .. } = &**body else { panic!() };
        let tipos: Vec<(String, String)> = stats
            .iter()
            .filter_map(|s| match s {
                TypedStat::Decl { name, ty, .. } => Some((name.clone(), type_name(ty))),
                _ => None,
            })
            .collect();
        let esperado = [("g", "Gasto"), ("h", "Gasto"), ("um", "Gasto?"), ("cs", "{Categoria}"), ("n", "integer")];
        assert_eq!(tipos, esperado.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>());
        // `g:salvar()` muda `g`; `h:excluir()` não muda `h`.
        let mutavel = |nome: &str| {
            stats.iter().any(|s| matches!(s, TypedStat::Decl { name, mutable: true, .. } if name == nome))
        };
        assert!(mutavel("g") && !mutavel("h"));
        // `criar(dados)` monta o literal de `Gasto` com os campos de `Novo`
        // e o resto: a categoria e a nota nil, o `automatico` na época.
        let TypedStat::Decl { value, .. } = &stats[0] else { panic!() };
        let TypedExpKind::FimDeConsulta { fim, .. } = &value.kind else { panic!("{:?}", value.kind) };
        let FimDeConsulta::Criar(dados) = &**fim else { panic!() };
        let TypedExpKind::RecordLit { fields, .. } = &dados.kind else { panic!("{:?}", dados.kind) };
        let nomes: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(nomes, ["id", "descricao", "valor", "pago", "categoria_id", "categoria", "nota", "criado_em"]);
        assert!(matches!(fields[6].1.kind, TypedExpKind::Nil), "{:?}", fields[6].1.kind);
    }

    #[test]
    fn t151_erros_do_active_record_com_posicao() {
        let corpo = |linhas: &str| {
            format!(
                "{T151_BASE}function f(dados: Novo, g: Gasto)\n{linhas}\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
            )
        };
        let com_record = |campos: &str, linha: &str| {
            format!(
                "{T151_BASE}record X\n{campos}\nend\nfunction f(x: X)\n{linha}\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
            )
        };
        let casos: &[(String, &str, (usize, usize))] = &[
            (corpo("    local h = Gasto.onde(pago).criar(dados)"), "`criar` vale no modelo (`Gasto.criar(...)`), e não numa consulta.", (19, 37)),
            (corpo("    local h = Gasto.criar(1)"), "`criar` recebe um literal de 'Gasto', um 'Gasto' ou um record com os campos dele, e o valor é integer.", (19, 27)),
            (
                com_record("    descricao: string\n    nota: string?", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'nota' é `privado` em 'Gasto' e não vem em massa: preencha-o no programa.",
                (23, 27),
            ),
            (
                com_record("    descricao: string", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'X' não tem o campo 'valor', que 'Gasto' exige.",
                (22, 27),
            ),
            (
                com_record("    descricao: string\n    valor: decimal\n    pago: boolean\n    cor: string", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'Gasto' não tem o campo 'cor'.",
                (25, 27),
            ),
            (
                com_record("    descricao: string\n    valor: decimal\n    pago: boolean\n    criado_em: data_hora", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'criado_em' é `automatico` em 'Gasto' e não vem em massa.",
                (25, 27),
            ),
            (
                com_record("    descricao: string\n    valor: decimal\n    pago: boolean\n    id: integer", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': o `id` de 'Gasto' é do banco.",
                (25, 27),
            ),
            (
                com_record("    descricao: string\n    valor: decimal\n    pago: boolean\n    categoria: integer", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'categoria' é relação de 'Gasto': o record traz a coluna, 'categoria_id'.",
                (25, 27),
            ),
            (
                com_record("    descricao: string\n    valor: string\n    pago: boolean", "    local h = Gasto.criar(x)"),
                "`Gasto.criar` com 'X': 'valor' é string em 'X' e decimal em 'Gasto'.",
                (24, 27),
            ),
            (
                format!("{T151_BASE}function novo(): Novo\n    return {{descricao = \"a\", valor = 1.00, pago = true}}\nend\nfunction f()\n    local h = Gasto.criar(novo())\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n"),
                "guarde os dados num `local` antes de `criar`: cada campo de 'Novo' é lido dele.",
                (22, 31),
            ),
            (
                corpo("    local c: Categoria = {nome = \"a\"}\n    local h = Gasto.criar(c)"),
                "'Categoria' é outro modelo: `Gasto.criar` recebe dados de 'Gasto'.",
                (20, 27),
            ),
            (corpo("    local xs = Gasto.com(descricao).todos()"), "'descricao' é coluna de 'Gasto', e não relação: as relações de 'Gasto' são `categoria`.", (19, 26)),
            (corpo("    local xs = Gasto.com(tags).todos()"), "'Gasto' não tem a relação 'tags': as relações de 'Gasto' são `categoria`.", (19, 26)),
            (corpo("    local xs = Gasto.com().todos()"), "`com` precisa de ao menos uma relação: as relações de 'Gasto' são `categoria`.", (19, 25)),
            (corpo("    local xs = Gasto.com(categoria, categoria).todos()"), "a relação 'categoria' já está no `com`.", (19, 37)),
            (corpo("    local xs = Gasto.com(categoria.gastos).todos()"), "`com` recebe o nome de uma relação, um nível só", (19, 36)),
            (corpo("    local xs = Gasto.agrupar(pago).com(categoria)"), "`com` carrega as relações de registros inteiros, e a consulta está agrupada.", (19, 39)),
            (corpo("    local um? = Gasto.buscar(\"1\")"), "'buscar' recebe integer, e o valor é string.", (19, 30)),
            (corpo("    local n = Gasto.atualizar(1)"), "`atualizar` recebe os campos com os valores novos, como `atualizar({pago = true})`.", (19, 31)),
            (corpo("    local n = Gasto.atualizar({})"), "`atualizar` precisa de ao menos um campo.", (19, 31)),
            (corpo("    local n = Gasto.atualizar({id = 1})"), "o `id` de um registro não muda.", (19, 32)),
            (corpo("    local n = Gasto.atualizar({categoria = nil})"), "'categoria' é relação de 'Gasto': atualize a coluna 'categoria_id'.", (19, 32)),
            (corpo("    local n = Gasto.atualizar({cor = 1})"), "'Gasto' não tem o campo 'cor'.", (19, 32)),
            (corpo("    local n = Gasto.atualizar({valor = \"x\"})"), "o campo 'valor' de 'Gasto' é decimal, e o valor é string.", (19, 40)),
            (corpo("    local n = Gasto.atualizar({pago = true, pago = false})"), "o campo 'pago' aparece duas vezes no `atualizar`.", (19, 45)),
            (corpo("    local n = Gasto.agrupar(pago).atualizar({pago = true})"), "a consulta está agrupada (pago) e termina em `selecionar`, e não em `atualizar`.", (19, 44)),
            (corpo("    local n = Gasto.excluir(1)"), "'excluir' espera 0 argumento(s), mas recebeu 1.", (19, 28)),
            (
                corpo("    g:salvar()"),
                "`salvar` muda 'g' (o `id` e o `automatico` de um registro novo), e um parâmetro não muda: copie-o num `local` antes (`local copia = g`).",
                (19, 6),
            ),
            (corpo("    g.salvar()"), "o método de um registro de 'Gasto' vai com dois-pontos: escreva ':salvar()', e não '.salvar()'.", (19, 13)),
            (corpo("    local h? = Gasto.buscar(1)\n    h:excluir()"), "o valor é Gasto? e pode ser nil: teste com `if ... ~= nil then` antes de `:excluir()`.", (20, 6)),
            (corpo("    local h = g\n    h:salvar(1)"), "`salvar` não recebe argumentos.", (20, 6)),
        ];
        let mut errados = Vec::new();
        for (fonte, esperado, (linha, coluna)) in casos {
            let erros = check_source(fonte).expect_err(fonte);
            let Some(erro) = erros.iter().find(|e| e.message.contains(esperado)) else {
                errados.push(format!("{esperado}\n  => {}", mensagens(&erros)));
                continue;
            };
            if (erro.loc.line, erro.loc.col) != (*linha, *coluna) {
                errados.push(format!("{esperado}: em {}:{}", erro.loc.line, erro.loc.col));
            }
        }
        assert!(errados.is_empty(), "{}", errados.join("\n"));
    }

    // ---- T152: efeitos `le`/`escreve`, `ligar` e `desligar` ----------------

    /// 12 linhas: a função dos casos começa na 13, e o corpo na 14.
    const T152_BASE: &str = "modelo Categoria\n    nome: string\n    gastos: {Gasto}\nend\n\
        modelo Tag\n    nome: string\n    gastos: {Gasto}\nend\n\
        modelo Gasto\n    categoria: Categoria\n    tags: {Tag}\nend\n";

    #[test]
    fn t152_efeitos_le_e_escreve_pelo_grafo() {
        let fonte = format!(
            "{T152_BASE}function conta(): integer\n    return Gasto.contar()\nend\n\
             function grava(g: Gasto, t: Tag)\n    g:ligar(tags, t)\nend\n\
             function os_dois(g: Gasto, t: Tag): integer\n    grava(g, t)\n    return conta()\nend\n\
             function pura(): integer\n    return 1\nend\n\
             function main(args: {{string}}): integer\n    return pura()\nend\n"
        );
        let programa = check_source(&fonte).unwrap_or_else(|e| panic!("{}", mensagens(&e)));
        let efeitos = |nome: &str| {
            programa
                .iter()
                .find_map(|t| match t {
                    TypedTopLevel::Func { name, inferido, .. } if name == nome => Some(inferido.efeitos),
                    _ => None,
                })
                .unwrap()
        };
        let banco = |nome: &str| (efeitos(nome).le, efeitos(nome).escreve);
        assert_eq!(banco("conta"), (true, false));
        assert_eq!(banco("grava"), (false, true));
        assert_eq!(banco("os_dois"), (true, true));
        assert_eq!(banco("pura"), (false, false));
        assert!(efeitos("grava").assincrono && efeitos("grava").falivel);
        // O componente não toca no banco: a mensagem diz o que a função faz.
        let erros = check_source(&format!(
            "{T152_BASE}function conta(): integer\n    return Gasto.contar()\nend\n\
             componente Painel\n    prop n: integer\n    function total(): integer\n        return conta()\n    end\nend\n\
             function main(args: {{string}}): integer\n    return 0\nend\n"
        ))
        .expect_err("componente com banco");
        assert!(
            mensagens(&erros).contains("no componente 'Painel', a função 'total' é assíncrona e falível, e lê o banco"),
            "{}",
            mensagens(&erros)
        );
    }

    #[test]
    fn t152_erros_de_ligar_com_posicao() {
        let corpo = |linhas: &str| {
            format!(
                "{T152_BASE}function f(g: Gasto, t: Tag, c: Categoria)\n{linhas}\nend\nfunction main(args: {{string}}): integer\n    return 0\nend\n"
            )
        };
        let casos: &[(String, &str, (usize, usize))] = &[
            (corpo("    g:ligar(tags)"), "`ligar` recebe a relação muitos para muitos e o registro de lá, como `g:ligar(tags, x)`: as de 'Gasto' são `tags`.", (14, 6)),
            (corpo("    g:ligar(\"tags\", t)"), "o primeiro argumento de `ligar` é o nome de uma relação muitos para muitos: as de 'Gasto' são `tags`.", (14, 13)),
            (corpo("    g:ligar(cores, t)"), "'Gasto' não tem a relação 'cores': as de 'Gasto' são `tags`.", (14, 13)),
            (corpo("    g:ligar(categoria, c)"), "'categoria' é \"pertence a\", e não muitos para muitos: mude 'categoria_id' e salve.", (14, 13)),
            (corpo("    c:ligar(gastos, g)"), "'gastos' é \"tem muitos\", e não muitos para muitos: mude o 'categoria_id' do registro de 'Gasto' e salve-o.", (14, 13)),
            (corpo("    c:ligar(x, g)"), "'Categoria' não tem a relação 'x': 'Categoria' não tem relação muitos para muitos.", (14, 13)),
            (corpo("    g:desligar(tags, c)"), "`desligar(tags, ...)` recebe um registro de 'Tag', e o valor é Categoria.", (14, 22)),
            (corpo("    local u? = Tag.buscar(1)\n    g:ligar(tags, u)"), "o valor é Tag? e pode ser nil: teste com `if ... ~= nil then` antes de `:ligar(...)`.", (15, 19)),
            (corpo("    local h? = Gasto.buscar(1)\n    h:ligar(tags, t)"), "o valor é Gasto? e pode ser nil: teste com `if ... ~= nil then` antes de `:ligar(...)`.", (15, 6)),
            (corpo("    g.ligar(tags, t)"), "o método de um registro de 'Gasto' vai com dois-pontos: escreva ':ligar(...)', e não '.ligar(...)'.", (14, 12)),
        ];
        let mut errados = Vec::new();
        for (fonte, esperado, (linha, coluna)) in casos {
            let erros = check_source(fonte).expect_err(fonte);
            let Some(erro) = erros.iter().find(|e| e.message.contains(esperado)) else {
                errados.push(format!("{esperado}\n  => {}", mensagens(&erros)));
                continue;
            };
            if (erro.loc.line, erro.loc.col) != (*linha, *coluna) {
                errados.push(format!("{esperado}: em {}:{}", erro.loc.line, erro.loc.col));
            }
        }
        assert!(errados.is_empty(), "{}", errados.join("\n"));
        // Num parâmetro, `ligar` vale: não muda o registro.
        check_source(&corpo("    g:ligar(tags, t)\n    t:desligar(gastos, g)"))
            .unwrap_or_else(|e| panic!("{}", mensagens(&e)));
    }
}
