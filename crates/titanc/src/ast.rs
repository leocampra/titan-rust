//! Estruturas da AST do Titan.
//!
//! Espelha `titan/titan-compiler/ast.lua`: mesmos nós, mesmos nomes de campo,
//! para que o Titan original continue servindo de referência viva. Todos os
//! enums são definidos por completo mesmo que parser/checker das fases
//! iniciais só produzam/aceitem um subconjunto.

/// Posição de um nó no código-fonte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loc {
    pub line: usize,
    pub col: usize,
}

/// Um programa Titan é uma lista de declarações de topo — o Titan original
/// também não tem um nó `Program`.
pub type Program = Vec<TopLevel>;

/// Anotações de tipo escritas no código-fonte (`ast.lua`: `Type`).
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    TypeNil {
        loc: Loc,
    },
    TypeBoolean {
        loc: Loc,
    },
    TypeInteger {
        loc: Loc,
    },
    TypeFloat {
        loc: Loc,
    },
    TypeString {
        loc: Loc,
    },
    TypeValue {
        loc: Loc,
    },
    TypeQualName {
        loc: Loc,
        module: String,
        name: String,
    },
    TypeName {
        loc: Loc,
        name: String,
    },
    TypeArray {
        loc: Loc,
        subtype: Box<Type>,
    },
    TypeMap {
        loc: Loc,
        keystype: Box<Type>,
        valuestype: Box<Type>,
    },
    TypeFunction {
        loc: Loc,
        argtypes: Vec<Type>,
        rettypes: Vec<Type>,
    },
    TypeOption {
        loc: Loc,
        basetype: Box<Type>,
    },
    /// O campo de relação de um modelo (T148), que o parser nunca produz:
    /// só a expansão do `modelo` no checker (`checker::modelo`) o escreve.
    /// Não é uma aresta de recursão: o valor fica numa `Box`.
    TypeRelacao {
        loc: Loc,
        basetype: Box<Type>,
    },
}

/// Declarações de topo de arquivo (`ast.lua`: `TopLevel`).
#[derive(Debug, Clone, PartialEq)]
pub enum TopLevel {
    TopLevelMethod {
        loc: Loc,
        class: String,
        name: String,
        params: Vec<Decl>,
        rettypes: Vec<Type>,
        block: Stat,
    },
    TopLevelStatic {
        loc: Loc,
        class: String,
        name: String,
        params: Vec<Decl>,
        rettypes: Vec<Type>,
        block: Stat,
    },
    TopLevelFunc {
        loc: Loc,
        islocal: bool,
        name: String,
        params: Vec<Decl>,
        rettypes: Vec<Type>,
        block: Stat,
    },
    TopLevelVar {
        loc: Loc,
        islocal: bool,
        decl: Decl,
        value: Exp,
    },
    TopLevelRecord {
        loc: Loc,
        name: String,
        fields: Vec<Decl>,
        /// As regras de validação de cada campo (T118), na mesma ordem de
        /// `fields` — vazia para campo sem regra.
        regras: Vec<Vec<Regra>>,
    },
    TopLevelImport {
        loc: Loc,
        localname: String,
        modname: String,
    },
    /// `enum Exp ... end` (T74) — o tipo soma, item central da Fase 6.
    ///
    /// Diverge do Titan original, que **não tem** tipos soma
    /// (`titan/titan-compiler/ast.lua` só conhece `TopLevelRecord`): é o
    /// terceiro nó realmente novo do projeto, depois de [`Stat::StatBreak`]
    /// e [`Stat::StatContinue`].
    ///
    /// Ao contrário de [`TopLevel::TopLevelRecord`], cujos campos são
    /// [`Decl`] (nome **e** tipo), uma variante carrega uma lista
    /// **posicional** de tipos: `ExpBinop(string, Exp, Exp)` liga os campos a
    /// nomes só no braço do `match` (T75), nunca na declaração. Por isso
    /// [`Variant::fields`] é `Vec<Type>`, e não `Vec<Decl>`.
    ///
    /// Recursão é **permitida** aqui (decisão técnica 6 do PRD.md): a
    /// checagem de ciclo que rejeita record recursivo não se aplica a `enum`,
    /// porque o codegen resolve o ciclo com `Box` na emissão (T77).
    TopLevelEnum {
        loc: Loc,
        name: String,
        variants: Vec<Variant>,
    },
    /// `foreign function abs(n: integer): integer` (T73) — a porta de FFI.
    ///
    /// Diverge do `foreign import stdio "stdio.h"` do Titan original, que
    /// nomeava um **header C** e deixava as assinaturas implícitas: aqui a
    /// assinatura é escrita em Titan, uma função por declaração, e nenhum
    /// header é lido (ADR 0025). Não tem corpo — por isso nem `block` nem
    /// `end`, e por isso `islocal` não faz sentido: o símbolo externo é do
    /// linker, não do arquivo.
    TopLevelForeignFunc {
        loc: Loc,
        name: String,
        params: Vec<Decl>,
        rettypes: Vec<Type>,
    },
    /// `rotas web|api ["/prefixo"] [com m1, m2] ... end` (Titan Web, T128):
    /// a tabela de rotas do servidor. Não é Titan original: é a declaração
    /// do framework web, e só existe no módulo principal (T129).
    TopLevelRotas(Rotas),
    /// `tarefas ... end` (Titan Web, T178): o que roda em segundo plano.
    TopLevelTarefas(Tarefas),
    /// `componente Nome ... end` (Titan Web, T135), **depois** do desaçúcar
    /// do parser: as props viraram o `record Nome`, as props e o estado o
    /// `record <Nome>Instancia`, o construtor a função associada
    /// `<Nome>Instancia.novo(props)` e as funções, métodos da instância —
    /// nós comuns, que os dois alvos já compilam. Este nó só guarda o que
    /// o template e o build do cliente precisam saber.
    TopLevelComponente(Componente),
    /// `modelo Nome ... end` (Titan Web, T148): um record com os metadados
    /// de uma tabela. A expansão é do checker, e não do parser: só ele sabe
    /// se o tipo de um campo é outro modelo (relação), um enum (coluna de
    /// texto) ou um record (erro). Ela acrescenta o `record Nome` antes deste
    /// nó, que segue para os metadados (`TypedTopLevel::Modelo`).
    TopLevelModelo(Modelo),
}

/// Um `modelo` como o parser o leu (T148).
#[derive(Debug, Clone, PartialEq)]
pub struct Modelo {
    pub loc: Loc,
    pub nome: String,
    /// `tabela "nome"`: o nome da tabela, quando não é o do modelo.
    pub tabela: Option<(String, Loc)>,
    pub campos: Vec<CampoDeModelo>,
}

/// Um campo de `modelo`: a declaração, as regras de validação e os
/// modificadores de banco, na ordem em que vieram.
#[derive(Debug, Clone, PartialEq)]
pub struct CampoDeModelo {
    pub decl: Decl,
    pub regras: Vec<Regra>,
    pub modificadores: Vec<Modificador>,
    /// `gastos: {Gasto} por categoria`: qual "pertence a" do outro modelo
    /// esta relação inverte, quando ele tem mais de um.
    pub por: Option<(String, Loc)>,
}

/// Um modificador de banco num campo de `modelo` (T148).
#[derive(Debug, Clone, PartialEq)]
pub enum Modificador {
    Unico(Loc),
    Indice(Loc),
    Privado(Loc),
    Automatico(Loc),
    /// `casas N`: as casas de um `decimal` na coluna.
    Casas { loc: Loc, casas: i64 },
}

impl Modificador {
    pub fn nome(&self) -> &'static str {
        match self {
            Modificador::Unico(_) => "unico",
            Modificador::Indice(_) => "indice",
            Modificador::Privado(_) => "privado",
            Modificador::Automatico(_) => "automatico",
            Modificador::Casas { .. } => "casas",
        }
    }

    pub fn loc(&self) -> Loc {
        match self {
            Modificador::Unico(loc)
            | Modificador::Indice(loc)
            | Modificador::Privado(loc)
            | Modificador::Automatico(loc)
            | Modificador::Casas { loc, .. } => *loc,
        }
    }
}

/// O que sobra de um `componente` depois do desaçúcar (T135).
#[derive(Debug, Clone, PartialEq)]
pub struct Componente {
    pub loc: Loc,
    pub nome: String,
    /// O record interno com as props e o estado (`<Nome>Instancia`).
    pub instancia: String,
    pub props: Vec<Decl>,
    pub estados: Vec<Decl>,
    /// Os nomes das funções do componente (métodos da instância).
    pub funcoes: Vec<String>,
    /// Os parâmetros de cada função (T165): o evento sabe se ela recebe o
    /// valor do campo (`valor: string`) ou a caixa marcada (`marcada:
    /// boolean`).
    pub assinaturas: std::collections::BTreeMap<String, Vec<Decl>>,
    /// `visao "arquivo.html"`: o template, relativo ao `.titan`.
    pub visao: Option<ArquivoDoComponente>,
    /// `estilo "arquivo.css"`.
    pub estilo: Option<ArquivoDoComponente>,
    /// O template liga eventos (`onclick={f}`): dentro de outro template o
    /// componente só funciona como ilha (T140). Preenchido pela leitura do
    /// template.
    pub interativo: bool,
}

/// O caminho de um `visao` ou `estilo`, como foi escrito, com a posição.
#[derive(Debug, Clone, PartialEq)]
pub struct ArquivoDoComponente {
    pub loc: Loc,
    pub caminho: String,
}

impl Componente {
    /// O nome do record interno de um componente.
    pub fn nome_da_instancia(nome: &str) -> String {
        format!("{nome}Instancia")
    }

    /// A função que desenha o componente (T136): `ListaProdutos` →
    /// `titan_render_lista_produtos`, em snake_case como as outras funções.
    pub fn nome_do_render(nome: &str) -> String {
        let mut saida = String::from("titan_render_");
        for (i, c) in nome.chars().enumerate() {
            if c.is_ascii_uppercase() {
                if i > 0 {
                    saida.push('_');
                }
                saida.push(c.to_ascii_lowercase());
            } else {
                saida.push(c);
            }
        }
        saida
    }
}

/// Uma declaração `rotas` (T128).
#[derive(Debug, Clone, PartialEq)]
pub struct Rotas {
    pub loc: Loc,
    pub tipo: TipoDeRotas,
    /// O prefixo comum, `""` quando não escrito.
    pub prefixo: String,
    /// Os middlewares de `com ...`, na ordem: o primeiro roda primeiro.
    pub middlewares: Vec<Referencia>,
    pub itens: Vec<ItemDeRota>,
}

/// O bloco `tarefas` do módulo principal (T178, T179).
#[derive(Debug, Clone, PartialEq)]
pub struct Tarefas {
    pub loc: Loc,
    pub itens: Vec<ItemDeTarefa>,
}

/// `avisa -> contas.avisa`, `a_cada "1h" -> f` ou `todo_dia "03:00" -> f`.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDeTarefa {
    pub loc: Loc,
    /// O nome declarado ou, numa agendada, a repetição como foi escrita
    /// (`a_cada 1h`).
    pub nome: String,
    pub quando: QuandoRoda,
    pub destino: Referencia,
}

/// Quando uma tarefa roda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuandoRoda {
    /// Quando o programa a põe na fila, com `tarefa("nome", ...)`.
    NaFila,
    /// A cada tantos segundos.
    ACada(i64),
    /// Todo dia, na hora e no minuto.
    TodoDia(u8, u8),
}

/// `rotas web` (páginas e formulários, que respondem HTML e redirecionam)
/// ou `rotas api` (JSON, documentada no OpenAPI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeRotas {
    Web,
    Api,
}

impl TipoDeRotas {
    pub fn nome(self) -> &'static str {
        match self {
            TipoDeRotas::Web => "web",
            TipoDeRotas::Api => "api",
        }
    }
}

/// Uma função nomeada numa rota ou num `com`: `modulo.funcao`, ou só
/// `funcao` quando é do próprio módulo principal.
#[derive(Debug, Clone, PartialEq)]
pub struct Referencia {
    pub loc: Loc,
    pub modulo: Option<String>,
    pub nome: String,
}

impl std::fmt::Display for Referencia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.modulo {
            Some(m) => write!(f, "{m}.{}", self.nome),
            None => write!(f, "{}", self.nome),
        }
    }
}

/// O método HTTP de uma rota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Metodo {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Metodo {
    /// A palavra da declaração (`get`, ...), que é também o nome do método
    /// em minúsculas.
    pub fn palavra(self) -> &'static str {
        match self {
            Metodo::Get => "get",
            Metodo::Post => "post",
            Metodo::Put => "put",
            Metodo::Patch => "patch",
            Metodo::Delete => "delete",
        }
    }

    pub fn de_palavra(palavra: &str) -> Option<Metodo> {
        Some(match palavra {
            "get" => Metodo::Get,
            "post" => Metodo::Post,
            "put" => Metodo::Put,
            "patch" => Metodo::Patch,
            "delete" => Metodo::Delete,
            _ => return None,
        })
    }

    /// O método como o HTTP o escreve (`GET`, ...).
    pub fn http(self) -> &'static str {
        match self {
            Metodo::Get => "GET",
            Metodo::Post => "POST",
            Metodo::Put => "PUT",
            Metodo::Patch => "PATCH",
            Metodo::Delete => "DELETE",
        }
    }

    /// O corpo da requisição carrega o record do controlador (`post`,
    /// `put`, `patch`); nos outros, ele vem da query.
    pub fn tem_corpo(self) -> bool {
        matches!(self, Metodo::Post | Metodo::Put | Metodo::Patch)
    }
}

/// Um item dentro de `rotas` ou de `grupo`.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemDeRota {
    /// `get "/tarefas/{id}" -> tarefas.mostra [como tela] [permite escrita]`.
    Rota {
        loc: Loc,
        metodo: Metodo,
        caminho: String,
        destino: Referencia,
        /// `como tela`: a rota responde com um componente (F3). Aceito
        /// pela sintaxe desde já; o checker o recusa até a F3.
        como_tela: bool,
        /// `permite escrita` (T152): o `get` cujo controlador escreve no
        /// banco, dito na própria rota, que o `titan rotas` mostra.
        permite_escrita: bool,
    },
    /// `grupo "/admin" [com m] ... end`: prefixo e middlewares para os
    /// itens de dentro, que podem ter outros grupos.
    Grupo {
        loc: Loc,
        prefixo: String,
        middlewares: Vec<Referencia>,
        itens: Vec<ItemDeRota>,
    },
    /// `erro -> paginas.erro` (T166), só em `rotas web`: a página dos erros
    /// para quem pede HTML, um componente que a função devolve.
    Erro { loc: Loc, destino: Referencia },
    /// `usuario -> contas.atual` (T172), uma vez no programa: a função que
    /// diz quem fez a requisição. O parâmetro do tipo do usuário, num
    /// controlador ou middleware, recebe o que ela devolve.
    Usuario { loc: Loc, destino: Referencia },
    /// `admin "/admin" -> contas.e_admin` (T182): o admin dos modelos. O
    /// grafo o troca pelo grupo de rotas do módulo gerado
    /// ([`crate::admin`]); o checker nunca o vê num programa inteiro.
    Admin { loc: Loc, caminho: String, destino: Referencia },
    /// `recurso "/tarefas" -> tarefas [apenas a, b | exceto a, b]`: as
    /// rotas convencionais de um recurso, ligadas às funções do módulo.
    Recurso {
        loc: Loc,
        caminho: String,
        modulo: String,
        modulo_loc: Loc,
        filtro: Option<FiltroDeAcoes>,
    },
}

/// `apenas ...` ou `exceto ...` de um `recurso`, com a posição de cada ação
/// para o erro de uma ação que não existe.
#[derive(Debug, Clone, PartialEq)]
pub enum FiltroDeAcoes {
    Apenas(Vec<(String, Loc)>),
    Exceto(Vec<(String, Loc)>),
}

/// Declaração de nome tipado (`ast.lua`: `Decl.Decl`).
///
/// `type` é `None` quando o tipo não foi escrito explicitamente (inferência);
/// `option` marca uma declaração opcional sem tipo (`local x?`).
#[derive(Debug, Clone, PartialEq)]
pub struct Decl {
    pub loc: Loc,
    pub name: String,
    pub r#type: Option<Type>,
    pub option: bool,
}

/// Uma regra de validação escrita depois do tipo de um campo de record
/// (T118): `nome: string  tamanho 1..120, formato email`.
#[derive(Debug, Clone, PartialEq)]
pub enum Regra {
    /// `tamanho a..b` ou `tamanho n` (`a == b`): caracteres de uma
    /// `string`, itens de um array, entradas de um map.
    Tamanho { loc: Loc, min: i64, max: i64 },
    /// `minimo v`: número.
    Minimo { loc: Loc, valor: Literal },
    /// `maximo v`: número.
    Maximo { loc: Loc, valor: Literal },
    /// `formato email`, `formato url` ou `formato "regex"`.
    Formato { loc: Loc, formato: Formato },
    /// `um_de("a", "b")` ou `um_de(1, 2)`.
    UmDe { loc: Loc, valores: Vec<Literal> },
    /// `padrao v`: o valor do campo quando ele não vem (literal de record,
    /// JSON, formulário).
    Padrao { loc: Loc, valor: Literal },
    /// `tamanho_maximo "5 MB"` (T175): o tamanho de um `web.Arquivo`, como
    /// foi escrito ([`crate::regras::bytes_do_tamanho`] o lê).
    TamanhoMaximo { loc: Loc, escrito: String },
    /// `tipos "image/png", "image/jpeg"` (T175): os tipos aceitos de um
    /// `web.Arquivo`, conferidos pelos bytes.
    Tipos { loc: Loc, tipos: Vec<String> },
}

impl Regra {
    /// O nome da regra como se escreve no fonte.
    pub fn nome(&self) -> &'static str {
        match self {
            Regra::Tamanho { .. } => "tamanho",
            Regra::Minimo { .. } => "minimo",
            Regra::Maximo { .. } => "maximo",
            Regra::Formato { .. } => "formato",
            Regra::UmDe { .. } => "um_de",
            Regra::Padrao { .. } => "padrao",
            Regra::TamanhoMaximo { .. } => "tamanho_maximo",
            Regra::Tipos { .. } => "tipos",
        }
    }

    pub fn loc(&self) -> Loc {
        match self {
            Regra::Tamanho { loc, .. }
            | Regra::Minimo { loc, .. }
            | Regra::Maximo { loc, .. }
            | Regra::Formato { loc, .. }
            | Regra::UmDe { loc, .. }
            | Regra::Padrao { loc, .. }
            | Regra::TamanhoMaximo { loc, .. }
            | Regra::Tipos { loc, .. } => *loc,
        }
    }
}

/// O formato de `formato ...` (T118).
#[derive(Debug, Clone, PartialEq)]
pub enum Formato {
    Email,
    Url,
    /// Expressão regular que precisa casar com o valor **inteiro**.
    Regex(String),
}

/// Um literal dentro de uma regra (T118).
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Nil,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
}

/// Uma variante de [`TopLevel::TopLevelEnum`] (T74).
///
/// `fields` vazio é a variante **sem payload** (`ExpNil`), que na sintaxe
/// (T75) se escreve sem parênteses — parênteses vazios são erro, não sinônimo.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub loc: Loc,
    pub name: String,
    pub fields: Vec<Type>,
}

/// Comandos (`ast.lua`: `Stat`).
#[derive(Debug, Clone, PartialEq)]
pub enum Stat {
    StatBlock {
        loc: Loc,
        stats: Vec<Stat>,
    },
    StatWhile {
        loc: Loc,
        condition: Exp,
        block: Box<Stat>,
    },
    StatRepeat {
        loc: Loc,
        block: Box<Stat>,
        condition: Exp,
    },
    StatIf {
        loc: Loc,
        thens: Vec<Then>,
        elsestat: Option<Box<Stat>>,
    },
    StatFor {
        loc: Loc,
        decl: Box<Decl>,
        start: Box<Exp>,
        finish: Box<Exp>,
        inc: Option<Box<Exp>>,
        block: Box<Stat>,
    },
    /// `for x in v do ... end` / `for k, v in m do ... end` (Fase 5, T71) —
    /// o laço de iteração sobre um container, que a Fase 1 adiou por depender
    /// de `array`/`map`. Nó **próprio**, e não uma variante de
    /// [`Stat::StatFor`]: o `for` numérico tem início/limite/passo e uma
    /// variável de controle escalar, enquanto este tem um container e de uma
    /// a duas variáveis ligadas por volta — juntar os dois num só nó
    /// espalharia `Option` por todos os campos e obrigaria checker e codegen
    /// a decidir qual forma é, em cada braço, o que o PRD (T71) pede
    /// explicitamente para não fazer.
    ///
    /// `decls` tem 1 elemento sobre `{T}` (o elemento) e 2 sobre `{K: V}`
    /// (chave e valor); a aridade só é validada no checker, porque o parser
    /// não conhece o tipo de `exp`.
    StatForIn {
        loc: Loc,
        decls: Vec<Decl>,
        exp: Box<Exp>,
        block: Box<Stat>,
    },
    StatAssign {
        loc: Loc,
        vars: Vec<Var>,
        exps: Vec<Exp>,
    },
    StatDecl {
        loc: Loc,
        decls: Vec<Decl>,
        exps: Vec<Exp>,
    },
    StatCall {
        loc: Loc,
        callexp: Exp,
    },
    StatReturn {
        loc: Loc,
        exps: Vec<Exp>,
    },
    /// `break` (Fase 4, T55) — o primeiro nó de AST realmente novo do
    /// projeto (decisão técnica 8): o Titan original não tem `break`
    /// (`titan/titan-compiler/ast.lua:33-42`).
    StatBreak {
        loc: Loc,
    },
    /// `continue` (Fase 5, T63) — o segundo nó realmente novo do projeto,
    /// depois de `StatBreak`. O Titan original também não o tem; ele só foi
    /// possível depois que a T62 tirou o `for` do desaçucaramento com o
    /// incremento no fim do corpo (ADR 0022 supera o ADR 0004), o que
    /// derrubou o fundamento técnico do ADR 0017.
    StatContinue {
        loc: Loc,
    },
    /// `match e with ... end` em posição de comando (T75) — o terceiro nó de
    /// comando realmente novo do projeto, depois de [`Stat::StatBreak`] e
    /// [`Stat::StatContinue`]: o Titan original não tem tipos soma.
    ///
    /// Cada braço executa um **bloco**, ao contrário de [`Exp::ExpMatch`],
    /// em que cada braço é uma expressão. A exaustividade dos braços é
    /// verificada no checker (T76), não aqui: o parser não sabe quais
    /// variantes o `enum` tem.
    StatMatch {
        loc: Loc,
        exp: Box<Exp>,
        arms: Vec<MatchArm<Stat>>,
    },
}

/// Padrão de um braço de `match` (T75).
///
/// O parser não distingue variante existente de variante inventada — só a
/// forma escrita. Se `Variante` é mesmo uma variante do `enum` escrutinado, e
/// se a aridade de `fields` bate, é o checker que decide (T76).
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// `ExpBinop(op, l, r)` — variante com os campos ligados a nomes locais,
    /// **posicionalmente**. `fields` vazio é a variante sem payload
    /// (`ExpNil`), escrita sem parênteses: parênteses vazios são erro, como
    /// na declaração ([`Variant`]).
    Variant {
        loc: Loc,
        name: String,
        fields: Vec<Decl>,
    },
    /// `_` — o braço curinga, que casa o que sobrou.
    Wildcard { loc: Loc },
}

/// Um braço de `match` (T75), genérico no que ele produz: um [`Stat`] no
/// comando ([`Stat::StatMatch`]), uma [`Exp`] na expressão ([`Exp::ExpMatch`]).
///
/// É o análogo de [`Then`] para o `if` — com a diferença de que o que
/// seleciona o braço é um padrão, não uma condição booleana.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm<T> {
    pub loc: Loc,
    pub pattern: Pattern,
    pub body: T,
}

/// Ramo `then` de um `if` (`ast.lua`: `Then.Then`).
#[derive(Debug, Clone, PartialEq)]
pub struct Then {
    pub loc: Loc,
    pub condition: Exp,
    pub block: Stat,
}

/// Lugares atribuíveis (`ast.lua`: `Var`).
#[derive(Debug, Clone, PartialEq)]
pub enum Var {
    VarName {
        loc: Loc,
        name: String,
    },
    VarBracket {
        loc: Loc,
        exp1: Box<Exp>,
        exp2: Box<Exp>,
    },
    VarDot {
        loc: Loc,
        exp: Box<Exp>,
        name: String,
    },
}

/// Expressões (`ast.lua`: `Exp`).
#[derive(Debug, Clone, PartialEq)]
pub enum Exp {
    ExpNil {
        loc: Loc,
    },
    ExpBool {
        loc: Loc,
        value: bool,
    },
    ExpInteger {
        loc: Loc,
        value: i64,
    },
    ExpFloat {
        loc: Loc,
        value: f64,
        /// O literal como foi escrito (`32.90`), para o `decimal` (T146).
        texto: String,
    },
    ExpString {
        loc: Loc,
        value: String,
    },
    ExpInitList {
        loc: Loc,
        fields: Vec<Field>,
    },
    ExpCall {
        loc: Loc,
        exp: Box<Exp>,
        args: Args,
    },
    ExpVar {
        loc: Loc,
        var: Box<Var>,
    },
    ExpUnop {
        loc: Loc,
        op: String,
        exp: Box<Exp>,
    },
    ExpConcat {
        loc: Loc,
        exps: Vec<Exp>,
    },
    ExpBinop {
        loc: Loc,
        lhs: Box<Exp>,
        op: String,
        rhs: Box<Exp>,
    },
    ExpCast {
        loc: Loc,
        exp: Box<Exp>,
        target: Type,
    },
    /// Ajusta uma chamada para produzir apenas o primeiro valor de retorno.
    ExpAdjust {
        loc: Loc,
        exp: Box<Exp>,
    },
    /// index-ésimo (>1) valor de retorno de uma chamada.
    ExpExtra {
        loc: Loc,
        exp: Box<Exp>,
        index: usize,
        r#type: Option<Type>,
    },
    /// `match e with ... end` em posição de expressão (T75).
    ///
    /// Mesma sintaxe de [`Stat::StatMatch`]; o que muda é o corpo do braço,
    /// que aqui é uma expressão — e a exigência, imposta pelo checker (T76),
    /// de que todos os braços tenham o mesmo tipo.
    ExpMatch {
        loc: Loc,
        exp: Box<Exp>,
        arms: Vec<MatchArm<Exp>>,
    },
}

/// Argumentos de chamada (`ast.lua`: `Args`).
#[derive(Debug, Clone, PartialEq)]
pub enum Args {
    ArgsFunc {
        loc: Loc,
        args: Vec<Exp>,
    },
    ArgsMethod {
        loc: Loc,
        method: String,
        args: Vec<Exp>,
    },
}

/// Identidade de um campo de `ExpInitList` (`ast.lua`: `Field.name`, que é
/// polimórfico — `false | string | Exp`).
#[derive(Debug, Clone, PartialEq)]
pub enum FieldName {
    /// Sem chave: posicional, entra num array.
    None,
    /// Chave-nome: `x = 1`, campo de record.
    Name(String),
    /// Chave-expressão: `["a"] = 1`, entrada de map.
    Key(Box<Exp>),
}

/// Campo de record ou de `ExpInitList` (`ast.lua`: `Field.Field`).
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub loc: Loc,
    pub name: FieldName,
    pub exp: Exp,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `{1,2}`, `{x=1}` e `{["a"]=1}` produzem `FieldName` distintos e
    /// representáveis (critério de aceite do T27).
    #[test]
    fn field_name_distingue_posicional_nome_e_chave() {
        let loc = Loc { line: 1, col: 1 };

        let posicional = Field {
            loc,
            name: FieldName::None,
            exp: Exp::ExpInteger { loc, value: 1 },
        };
        assert_eq!(posicional.name, FieldName::None);

        let nomeado = Field {
            loc,
            name: FieldName::Name("x".to_string()),
            exp: Exp::ExpInteger { loc, value: 1 },
        };
        assert_eq!(nomeado.name, FieldName::Name("x".to_string()));

        let chave = Field {
            loc,
            name: FieldName::Key(Box::new(Exp::ExpString {
                loc,
                value: "a".to_string(),
            })),
            exp: Exp::ExpInteger { loc, value: 1 },
        };
        assert_eq!(
            chave.name,
            FieldName::Key(Box::new(Exp::ExpString {
                loc,
                value: "a".to_string(),
            }))
        );

        assert_ne!(posicional.name, nomeado.name);
        assert_ne!(nomeado.name, chave.name);
    }

    /// Monta o `enum Exp` do PRD (T74) — o caso central da fase, com variante
    /// sem payload, variante com payload primitivo e variante **recursiva**.
    #[test]
    fn monta_enum_exp_recursivo() {
        let loc = Loc { line: 1, col: 1 };

        let tipo_exp = || Type::TypeName {
            loc,
            name: "Exp".to_string(),
        };

        let decl = TopLevel::TopLevelEnum {
            loc,
            name: "Exp".to_string(),
            variants: vec![
                // Sem payload: `fields` vazio (e, na sintaxe, sem parênteses).
                Variant {
                    loc,
                    name: "ExpNil".to_string(),
                    fields: vec![],
                },
                Variant {
                    loc,
                    name: "ExpInteger".to_string(),
                    fields: vec![Type::TypeInteger { loc }],
                },
                // Recursiva: dois campos do próprio `Exp` — permitida aqui
                // (decisão técnica 6), com o `Box` ficando para a emissão.
                Variant {
                    loc,
                    name: "ExpBinop".to_string(),
                    fields: vec![Type::TypeString { loc }, tipo_exp(), tipo_exp()],
                },
            ],
        };

        let TopLevel::TopLevelEnum { name, variants, .. } = &decl else {
            panic!("esperava TopLevelEnum");
        };
        assert_eq!(name, "Exp");
        assert_eq!(variants.len(), 3);
        assert!(variants[0].fields.is_empty());
        assert_eq!(variants[1].fields, vec![Type::TypeInteger { loc }]);
        assert_eq!(variants[2].fields.len(), 3);
        assert_eq!(variants[2].fields[1], tipo_exp());
    }

    /// Monta a `Program` equivalente a `examples/hello.titan`, para provar que
    /// os enums cobrem o subconjunto que a Fase 0 precisa produzir.
    #[test]
    fn monta_ast_do_hello_world() {
        let loc = Loc { line: 1, col: 1 };

        let corpo = Stat::StatBlock {
            loc,
            stats: vec![
                Stat::StatCall {
                    loc,
                    callexp: Exp::ExpCall {
                        loc,
                        exp: Box::new(Exp::ExpVar {
                            loc,
                            var: Box::new(Var::VarName {
                                loc,
                                name: "print".to_string(),
                            }),
                        }),
                        args: Args::ArgsFunc {
                            loc,
                            args: vec![Exp::ExpString {
                                loc,
                                value: "Olá, mundo!".to_string(),
                            }],
                        },
                    },
                },
                Stat::StatReturn {
                    loc,
                    exps: vec![Exp::ExpInteger { loc, value: 0 }],
                },
            ],
        };

        let programa: Program = vec![TopLevel::TopLevelFunc {
            loc,
            islocal: false,
            name: "main".to_string(),
            params: vec![Decl {
                loc,
                name: "args".to_string(),
                r#type: Some(Type::TypeArray {
                    loc,
                    subtype: Box::new(Type::TypeString { loc }),
                }),
                option: false,
            }],
            rettypes: vec![Type::TypeInteger { loc }],
            block: corpo,
        }];

        assert_eq!(programa.len(), 1);
        match &programa[0] {
            TopLevel::TopLevelFunc { name, params, .. } => {
                assert_eq!(name, "main");
                assert_eq!(params.len(), 1);
            }
            _ => panic!("esperava TopLevelFunc"),
        }
    }
}
