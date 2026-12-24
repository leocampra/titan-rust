//! O admin automático (Titan Web, T182 e T183).
//!
//! ```text
//! rotas web
//!     usuario -> contas.atual
//!     admin "/admin" -> contas.e_admin      -- e_admin(u: Usuario): boolean
//! end
//! ```
//!
//! O item `admin` vira, antes de qualquer checagem, um módulo `titan_admin`
//! e um grupo de rotas para ele. O módulo é **Titan comum**, com templates
//! comuns, escrito a partir dos `modelo` do programa: passa pelo checker,
//! pelas regras dos formulários (T163), pelo CSRF e pela transação da
//! requisição como o código de qualquer um. Aqui não há nada que um programa
//! não pudesse escrever à mão; em `build/<nome>/titan_admin/` fica o que foi
//! gerado, para quem quiser ler.
//!
//! Por modelo:
//! - a lista, com páginas de 50, busca nos textos, filtros nos enums, nos
//!   booleanos e nas relações, e ordem por coluna. Tudo é um formulário GET:
//!   a ordem e a página são botões dele, e não há endereço montado à mão;
//! - o formulário de criar e de editar, com os campos e as regras do modelo;
//! - quem aponta para o registro, a exclusão (que se recusa enquanto houver
//!   alguém apontando) e as ligações de muitos para muitos.
//!
//! O que não aparece: o campo `privado`, em lugar nenhum (nem se edita), e
//! o `automatico` no formulário. O modelo com um `privado` obrigatório, sem
//! `padrao`, não se cria pelo admin: só o programa sabe preenchê-lo (a
//! senha de um usuário, por exemplo).
//!
//! **Os nomes.** Dentro de `onde`, o nome de uma coluna não pode ser também
//! o de uma variável, e as colunas são de quem escreveu o modelo: tudo o que
//! este módulo declara começa por `titan_`.

use std::collections::{BTreeMap, HashMap};

use crate::ast::{self, ItemDeRota, Literal, Loc, Modificador, Program, Regra, TipoDeRotas, TopLevel, Type};
use crate::checker::snake_case;

/// O nome do módulo gerado.
pub const MODULO: &str = "titan_admin";

/// Quantos registros cabem numa página da lista.
const POR_PAGINA: usize = 50;

/// Até quantos registros uma relação vira `<select>`; acima disso, o campo
/// é o número do registro.
const OPCOES: usize = 200;

/// Quantas colunas a lista mostra, além do número; os textos longos ficam
/// de fora.
const COLUNAS: usize = 8;

const CSS: &str = include_str!("admin/admin.css");
const MOLDURA: &str = include_str!("admin/moldura.html");
const TABELA: &str = include_str!("admin/tabela.html");

/// O módulo gerado.
pub struct Gerado {
    /// O `titan_admin.titan`.
    pub fonte: String,
    /// Os templates, pelo nome que o `visao` usa.
    pub templates: Vec<(String, String)>,
    /// O CSS, já com o prefixo de escopo (`.titan-admin`).
    pub css: String,
    /// As regras de cada record de formulário, campo a campo: entram na
    /// árvore depois do parse, iguais às do modelo.
    regras: BTreeMap<String, Vec<Vec<Regra>>>,
    /// O bloco `rotas web` que substitui o item `admin`.
    rotas: String,
    loc: Loc,
}

/// O que impede o admin de existir, com a posição no módulo principal.
#[derive(Debug)]
pub struct ErroDoAdmin {
    pub loc: Loc,
    pub mensagem: String,
}

/// Um módulo já lido: o nome e a árvore.
pub type Lido<'a> = (&'a str, &'a Program);

/// O tipo de um campo, como a tela precisa dele.
#[derive(Debug, Clone, PartialEq)]
pub enum Tipo {
    Inteiro,
    Float,
    Decimal,
    Texto { longo: bool },
    Booleano,
    Data,
    DataHora,
    Enum { tipo: Nome, variantes: Vec<String> },
    Relacao { alvo: Nome },
}

/// `(módulo, nome)` de um modelo ou enum.
pub type Nome = (String, String);

/// Um campo de um modelo que vira coluna.
#[derive(Debug, Clone, PartialEq)]
pub struct Campo {
    /// A coluna, que é também o campo do record (`categoria_id`).
    pub nome: String,
    /// A relação (`categoria`), quando o campo é uma.
    pub relacao: String,
    pub titulo: String,
    pub tipo: Tipo,
    pub opcional: bool,
    pub privado: bool,
    pub automatico: bool,
    pub padrao: Option<Literal>,
    pub regras: Vec<Regra>,
}

impl Campo {
    fn no_formulario(&self) -> bool {
        !self.privado && !self.automatico
    }

    /// O tipo como se escreve no record do formulário.
    fn escrito(&self) -> String {
        let base = match &self.tipo {
            Tipo::Inteiro | Tipo::Relacao { .. } => "integer".to_string(),
            Tipo::Float => "float".to_string(),
            Tipo::Decimal => "decimal".to_string(),
            Tipo::Texto { .. } => "string".to_string(),
            Tipo::Booleano => "boolean".to_string(),
            Tipo::Data => "data".to_string(),
            Tipo::DataHora => "data_hora".to_string(),
            Tipo::Enum { tipo, .. } => qualificado(tipo),
        };
        if self.opcional { format!("{base}?") } else { base }
    }
}

/// Um modelo do programa, com os campos que viram coluna.
#[derive(Debug, Clone, PartialEq)]
pub struct Modelo {
    pub nome: Nome,
    /// O nome da tabela, único no programa: é o caminho e o nome das
    /// funções.
    pub slug: String,
    pub titulo: String,
    pub campos: Vec<Campo>,
    /// `(campo, modelo do outro lado)` dos muitos para muitos.
    pub ligacoes: Vec<(String, Nome)>,
}

impl Modelo {
    fn tipo(&self) -> String {
        qualificado(&self.nome)
    }

    /// `ItemDoPedido`, para os nomes de record e de componente.
    fn camelo(&self) -> String {
        self.slug
            .split('_')
            .map(|p| {
                let mut c = p.chars();
                c.next().map(|a| a.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
            })
            .collect()
    }

    /// A coluna que diz qual registro é: a primeira de texto que não é
    /// privada.
    pub fn rotulo(&self) -> Option<&Campo> {
        self.campos.iter().find(|c| matches!(c.tipo, Tipo::Texto { .. }) && !c.privado)
    }

    /// Dá para criar um pelo admin?
    fn cria(&self) -> bool {
        !self.campos.iter().any(|c| c.privado && !c.opcional && !c.automatico && c.padrao.is_none())
            && self.campos.iter().any(Campo::no_formulario)
    }

    fn da_lista(&self) -> impl Iterator<Item = &Campo> {
        self.campos.iter().filter(|c| !c.privado && c.tipo != Tipo::Texto { longo: true }).take(COLUNAS)
    }

    fn do_formulario(&self) -> impl Iterator<Item = &Campo> {
        self.campos.iter().filter(|c| c.no_formulario())
    }

    fn filtros(&self) -> impl Iterator<Item = &Campo> {
        self.campos
            .iter()
            .filter(|c| !c.privado && matches!(c.tipo, Tipo::Enum { .. } | Tipo::Booleano | Tipo::Relacao { .. }))
    }

    fn textos(&self) -> impl Iterator<Item = &Campo> {
        self.campos.iter().filter(|c| !c.privado && matches!(c.tipo, Tipo::Texto { .. }))
    }
}

fn apelido(modulo: &str) -> String {
    format!("titan_m_{modulo}")
}

fn qualificado((modulo, nome): &Nome) -> String {
    format!("{}.{nome}", apelido(modulo))
}

/// O literal de texto do Titan.
fn aspas(texto: &str) -> String {
    let mut s = String::from("\"");
    for c in texto.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// `criado_em` → `Criado em`; `ItemDoPedido` → `Item do pedido`. Os nomes do
/// programa não têm acento, e a tela tem: os finais `-cao` e `-ao` e as
/// palavras mais comuns de um cadastro ganham o deles.
pub fn titulo(nome: &str) -> String {
    const PALAVRAS: &[(&str, &str)] = &[
        ("codigo", "código"),
        ("conteudo", "conteúdo"),
        ("credito", "crédito"),
        ("debito", "débito"),
        ("endereco", "endereço"),
        ("historico", "histórico"),
        ("inicio", "início"),
        ("mes", "mês"),
        ("nivel", "nível"),
        ("numero", "número"),
        ("orcamento", "orçamento"),
        ("pagina", "página"),
        ("periodo", "período"),
        ("preco", "preço"),
        ("relatorio", "relatório"),
        ("responsavel", "responsável"),
        ("servico", "serviço"),
        ("telefone", "telefone"),
        ("titulo", "título"),
        ("ultima", "última"),
        ("ultimo", "último"),
        ("usuario", "usuário"),
        ("usuarios", "usuários"),
        ("unico", "único"),
    ];
    let palavras: Vec<String> = snake_case(nome)
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            if let Some((_, com)) = PALAVRAS.iter().find(|(sem, _)| *sem == p) {
                (*com).to_string()
            } else if let Some(raiz) = p.strip_suffix("cao") {
                format!("{raiz}ção")
            } else if let Some(raiz) = p.strip_suffix("coes") {
                format!("{raiz}ções")
            } else if let Some(raiz) = p.strip_suffix("ao").filter(|r| !r.is_empty()) {
                format!("{raiz}ão")
            } else if let Some(raiz) = p.strip_suffix("oes") {
                format!("{raiz}ões")
            } else {
                p.to_string()
            }
        })
        .collect();
    let frase = palavras.join(" ");
    let mut c = frase.chars();
    c.next().map(|a| a.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// O que cada módulo declara, para resolver os tipos dos campos.
pub(crate) struct Programa<'a> {
    modulos: &'a [Lido<'a>],
    apelidos: HashMap<(&'a str, &'a str), &'a str>,
}

impl<'a> Programa<'a> {
    pub(crate) fn novo(modulos: &'a [Lido<'a>]) -> Programa<'a> {
        let mut apelidos = HashMap::new();
        for (modulo, programa) in modulos {
            for top in *programa {
                if let TopLevel::TopLevelImport { localname, modname, .. } = top {
                    apelidos.insert((*modulo, localname.as_str()), modname.as_str());
                }
            }
        }
        Programa { modulos, apelidos }
    }

    /// O nome de um tipo escrito no módulo `de`.
    pub(crate) fn nome(&self, de: &str, ty: &Type) -> Option<Nome> {
        match ty {
            Type::TypeName { name, .. } => Some((de.to_string(), name.clone())),
            Type::TypeQualName { module, name, .. } => {
                let modulo = self.apelidos.get(&(de, module.as_str())).copied().unwrap_or(module);
                Some((modulo.to_string(), name.clone()))
            }
            _ => None,
        }
    }

    /// O módulo que `escrito` nomeia no módulo `de`, pelos `import`.
    pub(crate) fn modulo<'b>(&self, de: &str, escrito: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.apelidos.get(&(de, escrito)).copied().unwrap_or(escrito)
    }

    pub(crate) fn declaracoes(&self, modulo: &str) -> impl Iterator<Item = &'a TopLevel> {
        self.modulos.iter().filter(move |(m, _)| *m == modulo).flat_map(|(_, p)| p.iter())
    }

    fn modelo(&self, (modulo, nome): &Nome) -> Option<&'a ast::Modelo> {
        self.declaracoes(modulo).find_map(|t| match t {
            TopLevel::TopLevelModelo(m) if m.nome == *nome => Some(m),
            _ => None,
        })
    }

    fn variantes(&self, (modulo, nome): &Nome) -> Option<Vec<String>> {
        self.declaracoes(modulo).find_map(|t| match t {
            TopLevel::TopLevelEnum { name, variants, .. } if name == nome => {
                Some(variants.iter().map(|v| v.name.clone()).collect())
            }
            _ => None,
        })
    }

    /// O modelo como o admin o vê. Um campo cujo tipo não é de coluna fica
    /// de fora: o checker já diz o que ele tem de errado.
    pub(crate) fn le(&self, modulo: &str, m: &ast::Modelo) -> Modelo {
        let nome = (modulo.to_string(), m.nome.clone());
        let mut campos = Vec::new();
        let mut ligacoes = Vec::new();
        for campo in &m.campos {
            let Some(ty) = &campo.decl.r#type else {
                continue;
            };
            let (ty, opcional) = match ty {
                Type::TypeOption { basetype, .. } => (basetype.as_ref(), true),
                outro => (outro, false),
            };
            let tem = |x: fn(&Modificador) -> bool| campo.modificadores.iter().any(x);
            let mut coluna = campo.decl.name.clone();
            let tipo = match ty {
                Type::TypeInteger { .. } => Tipo::Inteiro,
                Type::TypeFloat { .. } => Tipo::Float,
                Type::TypeBoolean { .. } => Tipo::Booleano,
                Type::TypeString { .. } => {
                    let maximo = campo.regras.iter().find_map(|r| match r {
                        Regra::Tamanho { max, .. } => Some(*max),
                        _ => None,
                    });
                    let formato = campo.regras.iter().any(|r| matches!(r, Regra::Formato { .. } | Regra::UmDe { .. }));
                    Tipo::Texto { longo: !formato && maximo.is_none_or(|m| m > 200) }
                }
                Type::TypeName { name, .. } if name == "decimal" => Tipo::Decimal,
                Type::TypeName { name, .. } if name == "data" => Tipo::Data,
                Type::TypeName { name, .. } if name == "data_hora" => Tipo::DataHora,
                Type::TypeArray { subtype, .. } => {
                    // `{Grupo}` sem um "pertence a" do outro lado é muitos
                    // para muitos; com ele, é o inverso, que não se edita
                    // daqui.
                    if let Some(alvo) = self.nome(modulo, subtype)
                        && let Some(de_la) = self.modelo(&alvo)
                        && !self.pertence_a(&alvo.0, de_la, &nome)
                    {
                        ligacoes.push((campo.decl.name.clone(), alvo));
                    }
                    continue;
                }
                outro => {
                    let Some(alvo) = self.nome(modulo, outro) else {
                        continue;
                    };
                    if self.modelo(&alvo).is_some() {
                        coluna.push_str("_id");
                        Tipo::Relacao { alvo }
                    } else if let Some(variantes) = self.variantes(&alvo) {
                        Tipo::Enum { tipo: alvo, variantes }
                    } else {
                        continue;
                    }
                }
            };
            campos.push(Campo {
                titulo: titulo(&campo.decl.name),
                relacao: campo.decl.name.clone(),
                nome: coluna,
                tipo,
                opcional,
                privado: tem(|x| matches!(x, Modificador::Privado(_))),
                automatico: tem(|x| matches!(x, Modificador::Automatico(_))),
                padrao: campo.regras.iter().find_map(|r| match r {
                    Regra::Padrao { valor, .. } => Some(valor.clone()),
                    _ => None,
                }),
                regras: campo.regras.iter().filter(|r| !matches!(r, Regra::Padrao { .. })).cloned().collect(),
            });
        }
        let slug = m.tabela.as_ref().map_or_else(|| snake_case(&m.nome), |(t, _)| t.clone());
        Modelo { titulo: titulo(&m.nome), nome, slug, campos, ligacoes }
    }

    /// O modelo `m` (do módulo `de`) tem um campo do tipo `alvo`?
    fn pertence_a(&self, de: &str, m: &ast::Modelo, alvo: &Nome) -> bool {
        m.campos.iter().any(|c| {
            let ty = match &c.decl.r#type {
                Some(Type::TypeOption { basetype, .. }) => basetype.as_ref(),
                Some(outro) => outro,
                None => return false,
            };
            self.nome(de, ty).as_ref() == Some(alvo)
        })
    }
}

/// O item `admin` de umas rotas, onde estiver.
fn acha<'a>(itens: &'a [ItemDeRota], achados: &mut Vec<(Loc, &'a str, &'a ast::Referencia)>) {
    for item in itens {
        match item {
            ItemDeRota::Admin { loc, caminho, destino } => achados.push((*loc, caminho, destino)),
            ItemDeRota::Grupo { itens, .. } => acha(itens, achados),
            _ => {}
        }
    }
}

/// O módulo do admin, se o principal o pede. `modulos` são todos os do
/// programa, com o principal (`principal` é o índice dele).
pub fn gera(modulos: &[Lido<'_>], principal: usize) -> Result<Option<Gerado>, ErroDoAdmin> {
    let mut achados = Vec::new();
    let mut tem_usuario = false;
    for top in modulos[principal].1 {
        if let TopLevel::TopLevelRotas(r) = top {
            let antes = achados.len();
            acha(&r.itens, &mut achados);
            if r.tipo == TipoDeRotas::Api
                && let Some((loc, ..)) = achados.get(antes)
            {
                return Err(ErroDoAdmin {
                    loc: *loc,
                    mensagem: "o `admin` é feito de páginas: declare-o em `rotas web`.".to_string(),
                });
            }
            tem_usuario |= r.itens.iter().any(|i| matches!(i, ItemDeRota::Usuario { .. }));
        }
    }
    let Some(&(loc, caminho, destino)) = achados.first() else {
        return Ok(None);
    };
    let erro = |loc, mensagem: String| Err(ErroDoAdmin { loc, mensagem });
    if let Some((outro, ..)) = achados.get(1) {
        return erro(*outro, format!("o programa já tem o `admin` da linha {}: declare-o uma vez só.", loc.line));
    }
    if !tem_usuario {
        return erro(
            loc,
            "o `admin` precisa saber quem fez a requisição: declare `usuario -> f` em `rotas web` (o \
             `titan gerar autenticacao` faz isso)."
                .to_string(),
        );
    }
    if modulos.iter().any(|(m, _)| *m == MODULO) {
        return erro(loc, format!("o módulo '{MODULO}' é o que o `admin` gera: dê outro nome ao do programa."));
    }
    let programa = Programa::novo(modulos);
    let nome_do_principal = modulos[principal].0;

    // Quem decide: `e_admin(u: Usuario): boolean`, num módulo que o gerado
    // possa importar.
    let Some(modulo_de_quem) = &destino.modulo else {
        return erro(
            destino.loc,
            format!(
                "a função do `admin` fica num módulo, e não no principal: o admin gerado a importa \
                 (`admin {caminho:?} -> contas.{}`).",
                destino.nome
            ),
        );
    };
    let modulo_de_quem = programa
        .apelidos
        .get(&(nome_do_principal, modulo_de_quem.as_str()))
        .copied()
        .unwrap_or(modulo_de_quem)
        .to_string();
    let usuario = programa.declaracoes(&modulo_de_quem).find_map(|t| match t {
        TopLevel::TopLevelFunc { name, params, rettypes, islocal: false, .. } if *name == destino.nome => {
            Some(match (params.as_slice(), rettypes.as_slice()) {
                ([p], [Type::TypeBoolean { .. }]) => {
                    p.r#type.as_ref().and_then(|t| programa.nome(&modulo_de_quem, t))
                }
                _ => None,
            })
        }
        _ => None,
    });
    let usuario = match usuario {
        Some(Some(u)) => u,
        achada => {
            return erro(
                destino.loc,
                format!(
                    "o `admin` pergunta a uma função quem pode entrar: `function {}(u: Usuario): boolean`, \
                     com o usuário do `usuario -> f`{}.",
                    destino.nome,
                    if achada.is_none() {
                        format!(", e o módulo '{modulo_de_quem}' não a tem")
                    } else {
                        String::new()
                    }
                ),
            );
        }
    };

    let mut modelos = Vec::new();
    for (modulo, arvore) in modulos {
        for top in *arvore {
            if let TopLevel::TopLevelModelo(m) = top {
                if *modulo == nome_do_principal {
                    return erro(
                        loc,
                        format!(
                            "o `admin` importa os modelos, e o principal não se importa: ponha o modelo '{}' num \
                             módulo do [modulos].",
                            m.nome
                        ),
                    );
                }
                modelos.push(programa.le(modulo, m));
            }
        }
    }
    if modelos.is_empty() {
        return erro(loc, "o `admin` é feito dos modelos, e o programa não tem nenhum `modelo`.".to_string());
    }
    modelos.sort_by(|a, b| a.titulo.cmp(&b.titulo));
    let mut g = Gerador { modelos: &modelos, fonte: String::new(), templates: Vec::new(), regras: BTreeMap::new() };
    g.tudo(&modulo_de_quem, &destino.nome, &usuario);
    let rotas = g.rotas(caminho);
    Ok(Some(Gerado {
        fonte: g.fonte,
        templates: g.templates,
        css: CSS.to_string(),
        regras: g.regras,
        rotas,
        loc,
    }))
}

impl Gerado {
    /// Põe as regras dos modelos nos records dos formulários.
    pub fn poe_regras(&self, programa: &mut Program) {
        for top in programa {
            if let TopLevel::TopLevelRecord { name, regras, .. } = top
                && let Some(do_modelo) = self.regras.get(name)
            {
                *regras = do_modelo.clone();
            }
        }
    }

    /// Troca o item `admin` do principal pelo grupo de rotas do módulo
    /// gerado, e o importa. As posições são todas a do item.
    pub fn troca(&self, principal: &mut Program) -> Result<(), crate::parser::ParseError> {
        let tokens = crate::lexer::lex(&self.rotas)
            .map_err(|e| crate::parser::ParseError { message: e.to_string(), loc: self.loc })?;
        let lidas = crate::parser::parse(&tokens)?;
        let Some(TopLevel::TopLevelRotas(lidas)) = lidas.into_iter().next() else {
            unreachable!("`rotas` escreve um bloco `rotas web`")
        };
        let mut itens = lidas.itens;
        poe_posicao(&mut itens, self.loc);
        let mut novo = itens.into_iter().next();
        for top in principal.iter_mut() {
            if let TopLevel::TopLevelRotas(r) = top {
                substitui(&mut r.itens, &mut novo);
            }
        }
        principal.insert(
            0,
            TopLevel::TopLevelImport { loc: self.loc, localname: MODULO.to_string(), modname: MODULO.to_string() },
        );
        Ok(())
    }
}

fn substitui(itens: &mut [ItemDeRota], novo: &mut Option<ItemDeRota>) {
    for item in itens {
        match item {
            ItemDeRota::Admin { .. } => {
                if let Some(n) = novo.take() {
                    *item = n;
                }
            }
            ItemDeRota::Grupo { itens, .. } => substitui(itens, novo),
            _ => {}
        }
    }
}

fn poe_posicao(itens: &mut [ItemDeRota], onde: Loc) {
    for item in itens {
        match item {
            ItemDeRota::Rota { loc, destino, .. } => {
                *loc = onde;
                destino.loc = onde;
            }
            ItemDeRota::Grupo { loc, middlewares, itens, .. } => {
                *loc = onde;
                middlewares.iter_mut().for_each(|m| m.loc = onde);
                poe_posicao(itens, onde);
            }
            _ => {}
        }
    }
}

struct Gerador<'a> {
    modelos: &'a [Modelo],
    fonte: String,
    templates: Vec<(String, String)>,
    regras: BTreeMap<String, Vec<Vec<Regra>>>,
}

/// O que não depende dos modelos.
const COMUM: &str = r#"
record TitanColuna
    titulo: string
    ordem: string
    sinal: string
end

record TitanLinha
    id: integer
    endereco: string
    celulas: {string}
end

record TitanOpcao
    valor: string
    texto: string
    marcada: boolean
end

record TitanLigado
    titulo: string
    total: integer
    endereco: string
end

record TitanIds
    ids: {integer}
end

componente TitanMoldura
    prop titulo: string
    prop aviso: string
    visao "moldura.html"
end

componente TitanTabela
    prop colunas: {TitanColuna}
    prop linhas: {TitanLinha}
    prop total: integer
    prop pagina: integer
    prop paginas: integer
    visao "tabela.html"
end

componente TitanInicio
    prop aviso: string
    visao "inicio.html"
end

local function titan_aviso(): string
    local titan_a? = titan_s.aviso()
    if titan_a ~= nil then
        return titan_a
    end
    return ""
end

local function titan_coluna(titan_titulo: string, titan_nome: string, titan_ordem: string): TitanColuna
    if titan_ordem == titan_nome then
        return {titulo = titan_titulo, ordem = "-" .. titan_nome, sinal = " ▲"}
    elseif titan_ordem == "-" .. titan_nome then
        return {titulo = titan_titulo, ordem = titan_nome, sinal = " ▼"}
    end
    return {titulo = titan_titulo, ordem = titan_nome, sinal = ""}
end

function inicio(): TitanInicio
    return {aviso = titan_aviso()}
end
"#;

/// As conversões, cada uma escrita só se o módulo a usa.
const AUXILIARES: &str = r#"local function titan_de_texto(titan_v: string?): string
    if titan_v ~= nil then
        return titan_v
    end
    return ""
end

local function titan_de_inteiro(titan_v: integer?): string
    if titan_v ~= nil then
        return titan_v .. ""
    end
    return ""
end

local function titan_de_float(titan_v: float?): string
    if titan_v ~= nil then
        return titan_v .. ""
    end
    return ""
end

local function titan_de_decimal(titan_v: decimal?): string
    if titan_v ~= nil then
        return titan_v .. ""
    end
    return ""
end

local function titan_de_booleano(titan_v: boolean?): string
    if titan_v ~= nil then
        if titan_v then
            return "true"
        end
        return "false"
    end
    return ""
end

local function titan_de_data(titan_v: data?): string
    if titan_v ~= nil then
        return titan_v .. ""
    end
    return ""
end

local function titan_de_data_hora(titan_v: data_hora?): string
    if titan_v ~= nil then
        return titan_v .. ""
    end
    return ""
end

local function titan_ve_booleano(titan_v: boolean?): string
    if titan_v ~= nil then
        if titan_v then
            return "sim"
        end
        return "não"
    end
    return ""
end

local function titan_ve_data(titan_v: data?): string
    if titan_v ~= nil then
        return titan_t.formata(titan_v, "dd/mm/aaaa")
    end
    return ""
end

local function titan_ve_data_hora(titan_v: data_hora?): string
    if titan_v ~= nil then
        return titan_t.formata_local(titan_v, "UTC", "dd/mm/aaaa hh:mi")
    end
    return ""
end

local function titan_tem(titan_lista: {integer}, titan_id: integer): boolean
    for titan_i in titan_lista do
        if titan_i == titan_id then
            return true
        end
    end
    return false
end
"#;

impl Gerador<'_> {
    fn l(&mut self, linha: &str) {
        self.fonte.push_str(linha);
        self.fonte.push('\n');
    }

    fn modelo(&self, nome: &Nome) -> &Modelo {
        self.modelos.iter().find(|m| m.nome == *nome).expect("`Programa::le` só guarda modelo que existe")
    }

    fn tudo(&mut self, modulo_de_quem: &str, funcao: &str, usuario: &Nome) {
        self.l("-- O admin, gerado pelo titanc a partir dos modelos do programa: não edite.");
        self.l("-- Os records `TitanDados...` têm também as regras do modelo.");
        for (modulo, com) in [("web", "titan_w"), ("sessao", "titan_s"), ("tempo", "titan_t"), ("texto", "titan_x")] {
            self.l(&format!("import {modulo} as {com}"));
        }
        let mut importados: Vec<&str> = vec![modulo_de_quem, &usuario.0];
        for m in self.modelos {
            importados.push(&m.nome.0);
            for c in &m.campos {
                if let Tipo::Enum { tipo, .. } = &c.tipo {
                    importados.push(&tipo.0);
                }
            }
        }
        importados.sort_unstable();
        importados.dedup();
        for m in importados {
            self.l(&format!("import {m} as {}", apelido(m)));
        }
        let cabeca = std::mem::take(&mut self.fonte);
        self.l(&format!(
            "\nfunction exige(titan_u: {}): titan_w.Resposta?\n    if {}.{funcao}(titan_u) then\n        \
             return nil\n    end\n    return titan_w.proibido()\nend",
            qualificado(usuario),
            apelido(modulo_de_quem)
        ));
        self.enums();
        for m in self.modelos {
            self.rotulo_e_opcoes(m);
        }
        for m in self.modelos {
            self.ligados(m);
            self.lista(m);
            self.formulario(m);
        }
        let itens: String = self
            .modelos
            .iter()
            .map(|m| format!("      <a href={{rota(\"{MODULO}.lista_{}\")}}>{}</a>\n", m.slug, m.titulo))
            .collect();
        let corpo = std::mem::replace(&mut self.fonte, cabeca);
        self.fonte.push_str(COMUM);
        for funcao in AUXILIARES.split("\n\n") {
            let nome = funcao.trim_start_matches("local function ").split('(').next().unwrap_or_default();
            if corpo.contains(&format!("{nome}(")) {
                self.fonte.push('\n');
                self.l(funcao.trim_end());
            }
        }
        self.fonte.push_str(&corpo);
        self.templates.push(("moldura.html".into(), MOLDURA.replace("<!-- modelos -->\n", &itens)));
        self.templates.push(("tabela.html".into(), TABELA.to_string()));
        let cartoes: String = self
            .modelos
            .iter()
            .map(|m| {
                let novo = if m.cria() {
                    format!(" <a class=\"botao\" href={{rota(\"{MODULO}.novo_{}\")}}>Novo</a>", m.slug)
                } else {
                    String::new()
                };
                format!(
                    "    <li><a href={{rota(\"{MODULO}.lista_{}\")}}>{}</a>{novo}</li>\n",
                    m.slug, m.titulo
                )
            })
            .collect();
        self.templates.push((
            "inicio.html".into(),
            format!(
                "<TitanMoldura titulo=\"Início\" aviso={{aviso}}>\n  <h1>Administração</h1>\n  <ul class=\"modelos\">\n\
                 {cartoes}  </ul>\n</TitanMoldura>\n"
            ),
        ));
    }

    /// O texto de cada enum que uma coluna usa.
    fn enums(&mut self) {
        let mut feitos: Vec<&Nome> = Vec::new();
        let mut fonte = String::new();
        for c in self.modelos.iter().flat_map(|m| &m.campos).filter(|c| !c.privado) {
            let Tipo::Enum { tipo, variantes } = &c.tipo else {
                continue;
            };
            if feitos.contains(&tipo) {
                continue;
            }
            feitos.push(tipo);
            let ramos: String = variantes
                .iter()
                .map(|v| format!("            {v} then\n                return {}\n", aspas(v)))
                .collect();
            fonte.push_str(&format!(
                "\nlocal function {}(titan_v: {}?): string\n    if titan_v ~= nil then\n        match titan_v with\n\
                 {ramos}        end\n    end\n    return \"\"\nend\n",
                funcao_do_enum(tipo),
                qualificado(tipo)
            ));
        }
        self.fonte.push_str(&fonte);
    }

    /// O nome de um registro e, para quem aponta para ele, as opções do
    /// `<select>` (vazias se são muitas).
    fn rotulo_e_opcoes(&mut self, m: &Modelo) {
        let slug = &m.slug;
        let tipo = m.tipo();
        let nome = match m.rotulo() {
            Some(c) if c.opcional => format!("\"{} \" .. titan_r.id .. \" \" .. titan_de_texto(titan_r.{})", m.titulo, c.nome),
            Some(c) => format!("titan_r.{}", c.nome),
            None => format!("\"{} \" .. titan_r.id", m.titulo),
        };
        self.l(&format!("\nlocal function titan_rotulo_{slug}(titan_r: {tipo}): string\n    return {nome}\nend"));
        let usado = self
            .modelos
            .iter()
            .any(|o| {
                o.campos.iter().any(|c| matches!(&c.tipo, Tipo::Relacao { alvo } if *alvo == m.nome))
                    || o.ligacoes.iter().any(|(_, alvo)| *alvo == m.nome)
            });
        if !usado {
            return;
        }
        let ordem = m.rotulo().map_or("id", |c| c.nome.as_str());
        self.l(&format!(
            "\nlocal function titan_opcoes_{slug}(): {{TitanOpcao}}\n    local titan_todos = {tipo}.ordenar({ordem})\
             .limite({}).todos()\n    local titan_o: {{TitanOpcao}} = {{}}\n    if #titan_todos <= {OPCOES} then\n        \
             for titan_r in titan_todos do\n            titan_o[#titan_o + 1] = {{valor = titan_r.id .. \"\", texto = \
             titan_rotulo_{slug}(titan_r), marcada = false}}\n        end\n    end\n    return titan_o\nend",
            OPCOES + 1
        ));
    }

    /// Quem aponta para um registro do modelo: o que impede a exclusão.
    fn ligados(&mut self, m: &Modelo) {
        let mut corpo = String::new();
        for outro in self.modelos {
            for c in &outro.campos {
                if !matches!(&c.tipo, Tipo::Relacao { alvo } if *alvo == m.nome) {
                    continue;
                }
                let titulo = if titulo(&m.nome.1) == c.titulo {
                    outro.titulo.clone()
                } else {
                    format!("{} ({})", outro.titulo, c.titulo)
                };
                corpo.push_str(&format!(
                    "    titan_l[#titan_l + 1] = {{titulo = {}, total = {}.onde({} == titan_id).contar(), endereco = \
                     rota(\"{MODULO}.lista_{}\") .. \"?f_{}=\" .. titan_id}}\n",
                    aspas(&titulo),
                    outro.tipo(),
                    c.nome,
                    outro.slug,
                    c.nome
                ));
            }
        }
        self.l(&format!(
            "\nlocal function titan_ligados_{}(titan_id: integer): {{TitanLigado}}\n    local titan_l: \
             {{TitanLigado}} = {{}}\n{corpo}    return titan_l\nend",
            m.slug
        ));
    }

    fn lista(&mut self, m: &Modelo) {
        let (slug, tipo, camelo) = (&m.slug, m.tipo(), m.camelo());
        // O record da query: os nomes dos filtros não passam pelo `onde`.
        let mut filtro = format!(
            "\nrecord TitanFiltro{camelo}\n    q: string?\n    pagina: integer?\n    ordem: string?\n    ordena: string?\n"
        );
        let mut props = format!(
            "\ncomponente TitanLista{camelo}\n    prop aviso: string\n    prop q: string\n    prop ordem: string\n    \
             prop colunas: {{TitanColuna}}\n    prop linhas: {{TitanLinha}}\n    prop total: integer\n    \
             prop pagina: integer\n    prop paginas: integer\n"
        );
        let mut passos = String::new();
        let mut valores = String::new();
        let mut campos = String::new();
        let textos: Vec<String> = m.textos().map(|c| format!("{}.procura(titan_q)", c.nome)).collect();
        if !textos.is_empty() {
            passos.push_str(&format!(
                "    if titan_q ~= \"\" then\n        titan_c = titan_c.onde({})\n    end\n",
                textos.join(" or ")
            ));
            campos.push_str("      <label>Busca <input name=\"q\" type=\"search\" value={q}></label>\n");
        }
        for (i, c) in m.filtros().enumerate() {
            let nome = format!("f_{}", c.nome);
            let tipo_do_filtro = c.escrito();
            let tipo_do_filtro = tipo_do_filtro.trim_end_matches('?');
            filtro.push_str(&format!("    {nome}: {tipo_do_filtro}?\n"));
            props.push_str(&format!("    prop {nome}: string\n"));
            passos.push_str(&format!(
                "    local titan_f{i}? = titan_f.{nome}\n    if titan_f{i} ~= nil then\n        titan_c = titan_c.onde({} == \
                 titan_f{i})\n    end\n",
                c.nome
            ));
            valores.push_str(&format!("        {nome} = {},\n", como_valor(c, &format!("titan_f.{nome}"))));
            if let Tipo::Relacao { alvo } = &c.tipo {
                let de = self.modelo(alvo).slug.clone();
                props.push_str(&format!("    prop op_{}: {{TitanOpcao}}\n", c.nome));
                valores.push_str(&format!("        op_{} = titan_opcoes_{de}(),\n", c.nome));
            }
            campos.push_str(&format!("      <label>{} {}</label>\n", c.titulo, seletor(c, &nome, &nome, "todos", "")));
        }
        filtro.push_str("end\n");
        props.push_str(&format!("    visao \"lista_{slug}.html\"\nend\n"));

        let mut ordens = String::new();
        let mut colunas = "titan_coluna(\"Nº\", \"id\", titan_ordem)".to_string();
        let ordenaveis = std::iter::once("id").chain(
            m.da_lista().filter(|c| !matches!(c.tipo, Tipo::Relacao { .. })).map(|c| c.nome.as_str()),
        );
        for (i, c) in ordenaveis.enumerate() {
            let se = if i == 0 { "if" } else { "elseif" };
            ordens.push_str(&format!(
                "    {se} titan_ordem == \"{c}\" then\n        titan_c = titan_c.ordenar({c})\n    elseif titan_ordem == \
                 \"-{c}\" then\n        titan_c = titan_c.ordenar_desc({c})\n"
            ));
        }
        let mut celulas = Vec::new();
        for c in m.da_lista() {
            colunas.push_str(", ");
            if let Tipo::Relacao { .. } = c.tipo {
                colunas.push_str(&format!("{{titulo = {}, ordem = \"\", sinal = \"\"}}", aspas(&c.titulo)));
            } else {
                colunas.push_str(&format!("titan_coluna({}, \"{}\", titan_ordem)", aspas(&c.titulo), c.nome));
            }
            celulas.push(self.celula(c));
        }
        let relacoes: Vec<&str> =
            m.da_lista().filter(|c| matches!(c.tipo, Tipo::Relacao { .. })).map(|c| c.relacao.as_str()).collect();
        let com = if relacoes.is_empty() { String::new() } else { format!(".com({})", relacoes.join(", ")) };
        // As células das relações opcionais vêm de uma local.
        let antes: String = m
            .da_lista()
            .filter_map(|c| match &c.tipo {
                Tipo::Relacao { alvo } if c.opcional => Some(format!(
                    "        local titan_v_{r} = \"\"\n        local titan_o_{r}? = titan_r.{r}\n        if titan_o_{r} ~= \
                     nil then\n            titan_v_{r} = titan_rotulo_{}(titan_o_{r})\n        end\n",
                    self.modelo(alvo).slug,
                    r = c.relacao
                )),
                _ => None,
            })
            .collect();
        self.fonte.push_str(&filtro);
        self.fonte.push_str(&props);
        self.fonte.push_str(&format!(
            "\nfunction lista_{slug}(titan_f: TitanFiltro{camelo}): TitanLista{camelo}\n    \
             local titan_q = titan_x.apara(titan_de_texto(titan_f.q))\n    \
             local titan_ordem = titan_de_texto(titan_f.ordena)\n    \
             if titan_ordem == \"\" then\n        titan_ordem = titan_de_texto(titan_f.ordem)\n    end\n    \
             local titan_c = {tipo}.onde(id > 0)\n{passos}    \
             local titan_total = titan_c.contar()\n    \
             local titan_paginas = (titan_total + {resto}) // {POR_PAGINA}\n    \
             if titan_paginas < 1 then\n        titan_paginas = 1\n    end\n    \
             local titan_pagina = 1\n    local titan_p? = titan_f.pagina\n    if titan_p ~= nil then\n        \
             titan_pagina = titan_p\n    end\n    \
             if titan_pagina < 1 then\n        titan_pagina = 1\n    elseif titan_pagina > titan_paginas then\n        \
             titan_pagina = titan_paginas\n    end\n\
             {ordens}    else\n        titan_ordem = \"\"\n    end\n    \
             titan_c = titan_c.ordenar_desc(id){com}.pagina(titan_pagina, {POR_PAGINA})\n    \
             local titan_l: {{TitanLinha}} = {{}}\n    \
             for titan_r in titan_c.todos() do\n{antes}        titan_l[#titan_l + 1] = {{id = titan_r.id, endereco = \
             rota(\"{MODULO}.edita_{slug}\", titan_r.id), celulas = {{{}}}}}\n    end\n    \
             return {{\n        aviso = titan_aviso(),\n        q = titan_q,\n        ordem = titan_ordem,\n        \
             colunas = {{{colunas}}},\n        linhas = titan_l,\n        total = titan_total,\n{valores}        \
             pagina = titan_pagina,\n        paginas = titan_paginas\n    }}\nend\n",
            celulas.join(", "),
            resto = POR_PAGINA - 1,
        ));
        let novo = if m.cria() {
            format!("<a class=\"botao\" href={{rota(\"{MODULO}.novo_{slug}\")}}>Novo</a>")
        } else {
            String::new()
        };
        let filtros = if campos.is_empty() {
            String::new()
        } else {
            format!(
                "    <div class=\"filtros\">\n{campos}      <button>Filtrar</button>\n      \
                 <a href={{rota(\"{MODULO}.lista_{slug}\")}}>Limpar</a>\n    </div>\n"
            )
        };
        self.templates.push((
            format!("lista_{slug}.html"),
            format!(
                "<TitanMoldura titulo=\"{t}\" aviso={{aviso}}>\n  <div class=\"topo\"><h1>{t}</h1>{novo}</div>\n  \
                 <form acao={{rota(\"{MODULO}.lista_{slug}\")}}>\n{filtros}    \
                 <input name=\"ordem\" type=\"hidden\" value={{ordem}}>\n    \
                 <TitanTabela colunas={{colunas}} linhas={{linhas}} total={{total}} pagina={{pagina}} paginas={{paginas}} />\n  \
                 </form>\n</TitanMoldura>\n",
                t = m.titulo
            ),
        ));
    }

    /// O texto de uma coluna na lista.
    fn celula(&self, c: &Campo) -> String {
        let v = format!("titan_r.{}", c.nome);
        match &c.tipo {
            Tipo::Booleano => format!("titan_ve_booleano({v})"),
            Tipo::Data => format!("titan_ve_data({v})"),
            Tipo::DataHora => format!("titan_ve_data_hora({v})"),
            Tipo::Relacao { .. } if c.opcional => format!("titan_v_{}", c.relacao),
            Tipo::Relacao { alvo } => format!("titan_rotulo_{}(titan_r.{})", self.modelo(alvo).slug, c.relacao),
            _ => como_valor(c, &v),
        }
    }

    fn formulario(&mut self, m: &Modelo) {
        let (slug, tipo, camelo) = (&m.slug, m.tipo(), m.camelo());
        let tem_campos = m.do_formulario().next().is_some();
        let mut dados = format!("\nrecord TitanDados{camelo}\n");
        let mut regras = Vec::new();
        let mut props = format!(
            "\ncomponente TitanForm{camelo}\n    prop aviso: string\n    prop id: integer\n    prop nome: string\n    \
             prop ligados: {{TitanLigado}}\n    prop presos: integer\n"
        );
        let (mut novos, mut gravados, mut opcoes) = (String::new(), String::new(), String::new());
        let mut html = String::new();
        let mut enviados = Vec::new();
        for c in m.do_formulario() {
            dados.push_str(&format!("    {}: {}\n", c.nome, c.escrito()));
            regras.push(c.regras.clone());
            let prop = format!("v_{}", c.nome);
            let caixa = c.tipo == Tipo::Booleano && !c.opcional;
            props.push_str(&format!("    prop {prop}: {}\n", if caixa { "boolean" } else { "string" }));
            novos.push_str(&format!("        {prop} = {},\n", padrao(c)));
            let de_la = format!("titan_r.{}", c.nome);
            gravados.push_str(&format!(
                "            {prop} = {},\n",
                if caixa { de_la.clone() } else { como_valor(c, &de_la) }
            ));
            if let Tipo::Relacao { alvo } = &c.tipo {
                props.push_str(&format!("    prop op_{}: {{TitanOpcao}}\n", c.nome));
                opcoes.push_str(&format!("op_{} = titan_opcoes_{}(),\n", c.nome, self.modelo(alvo).slug));
            }
            enviados.push(format!("{n} = titan_d.{n}", n = c.nome));
            html.push_str(&campo_html(c, &prop));
        }
        dados.push_str("end\n");
        for (campo, _) in &m.ligacoes {
            props.push_str(&format!("    prop li_{campo}: {{TitanOpcao}}\n"));
        }
        props.push_str(&format!("    visao \"form_{slug}.html\"\nend\n"));
        if tem_campos {
            self.fonte.push_str(&dados);
            self.regras.insert(format!("TitanDados{camelo}"), regras);
        }
        self.fonte.push_str(&props);
        let opcoes_em = |recuo: &str| opcoes.lines().map(|l| format!("{recuo}{l}\n")).collect::<String>();

        // O literal de um modelo diz todo opcional: o privado, que o
        // formulário não mostra, nasce `nil`.
        let mut criados = enviados.clone();
        criados.extend(
            m.campos
                .iter()
                .filter(|c| c.privado && c.opcional && !c.automatico && c.padrao.is_none())
                .map(|c| format!("{} = nil", c.nome)),
        );
        if m.cria() {
            let sem_ligacoes: String = m.ligacoes.iter().map(|(c, _)| format!("        li_{c} = {{}},\n")).collect();
            self.fonte.push_str(&format!(
                "\nfunction novo_{slug}(): TitanForm{camelo}\n    return {{\n        aviso = titan_aviso(),\n{novos}{}\
                 {sem_ligacoes}        ligados = {{}},\n        presos = 0,\n        nome = \"\",\n        id = 0\n    }}\nend\n",
                opcoes_em("        ")
            ));
            self.fonte.push_str(&format!(
                "\nfunction cria_{slug}(titan_d: TitanDados{camelo}): titan_w.Resposta\n    local titan_r = \
                 {tipo}.criar({{{}}})\n    titan_s.avisa({} .. titan_r.id .. \" criado.\")\n    \
                 return titan_w.redireciona(rota(\"{MODULO}.edita_{slug}\", titan_r.id))\nend\n",
                criados.join(", "),
                aspas(&format!("{} nº ", m.titulo)),
            ));
        }

        // As ligações: uma lista de caixas, com as de agora marcadas.
        let com = if m.ligacoes.is_empty() {
            String::new()
        } else {
            format!(".com({})", m.ligacoes.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>().join(", "))
        };
        let mut antes = String::new();
        let mut ligadas = String::new();
        for (campo, alvo) in &m.ligacoes {
            let de = self.modelo(alvo).slug.clone();
            antes.push_str(&format!(
                "        local titan_i_{campo}: {{integer}} = {{}}\n        for titan_g in titan_r.{campo} do\n            \
                 titan_i_{campo}[#titan_i_{campo} + 1] = titan_g.id\n        end\n        local titan_k_{campo}: \
                 {{TitanOpcao}} = {{}}\n        for titan_g in titan_opcoes_{de}() do\n            local titan_marcada = false\n            \
                 for titan_i in titan_i_{campo} do\n                if titan_i .. \"\" == titan_g.valor then\n                    \
                 titan_marcada = true\n                end\n            end\n            titan_k_{campo}[#titan_k_{campo} + 1] = \
                 {{valor = titan_g.valor, texto = titan_g.texto, marcada = titan_marcada}}\n        end\n"
            ));
            ligadas.push_str(&format!("            li_{campo} = titan_k_{campo},\n"));
        }
        self.fonte.push_str(&format!(
            "\nfunction edita_{slug}(titan_id: integer): TitanForm{camelo}?\n    local titan_achado? = \
             {tipo}.onde(id == titan_id){com}.primeiro()\n    if titan_achado ~= nil then\n        local titan_r = titan_achado\n        \
             local titan_l = titan_ligados_{slug}(titan_id)\n        local titan_presos = 0\n        for titan_x1 in titan_l do\n            \
             titan_presos = titan_presos + titan_x1.total\n        end\n{antes}        return {{\n            aviso = \
             titan_aviso(),\n{gravados}{}{ligadas}            ligados = titan_l,\n            presos = titan_presos,\n            \
             nome = titan_rotulo_{slug}(titan_r),\n            id = titan_id\n        }}\n    end\n    return nil\nend\n",
            opcoes_em("            ")
        ));
        if tem_campos {
            self.fonte.push_str(&format!(
                "\nfunction grava_{slug}(titan_id: integer, titan_d: TitanDados{camelo}): titan_w.Resposta\n    \
                 if {tipo}.buscar(titan_id) == nil then\n        return titan_w.status(404)\n    end\n    \
                 {tipo}.onde(id == titan_id).atualizar({{{}}})\n    titan_s.avisa(\"Alterações gravadas.\")\n    \
                 return titan_w.redireciona(rota(\"{MODULO}.edita_{slug}\", titan_id))\nend\n",
                enviados.join(", ")
            ));
        }
        self.fonte.push_str(&format!(
            "\nfunction exclui_{slug}(titan_id: integer): titan_w.Resposta\n    if {tipo}.buscar(titan_id) == nil then\n        \
             return titan_w.status(404)\n    end\n    for titan_l in titan_ligados_{slug}(titan_id) do\n        if titan_l.total > 0 \
             then\n            titan_s.avisa(\"Outros registros apontam para este: exclua-os ou mude-os antes.\")\n            \
             return titan_w.redireciona(rota(\"{MODULO}.edita_{slug}\", titan_id))\n        end\n    end\n    \
             {tipo}.onde(id == titan_id).excluir()\n    titan_s.avisa({} .. titan_id .. \" excluído.\")\n    \
             return titan_w.redireciona(rota(\"{MODULO}.lista_{slug}\"))\nend\n",
            aspas(&format!("{} nº ", m.titulo)),
        ));
        let mut ligacoes_html = String::new();
        for (campo, alvo) in &m.ligacoes {
            let la = qualificado(alvo);
            self.fonte.push_str(&format!(
                "\nfunction liga_{slug}__{campo}(titan_id: integer, titan_d: TitanIds): titan_w.Resposta\n    \
                 local titan_achado? = {tipo}.onde(id == titan_id).com({campo}).primeiro()\n    if titan_achado ~= nil then\n        \
                 local titan_r = titan_achado\n        for titan_g in titan_r.{campo} do\n            if not titan_tem(titan_d.ids, \
                 titan_g.id) then\n                titan_r:desligar({campo}, titan_g)\n            end\n        end\n        \
                 for titan_i in titan_d.ids do\n            local titan_g? = {la}.buscar(titan_i)\n            if titan_g ~= nil \
                 then\n                titan_r:ligar({campo}, titan_g)\n            end\n        end\n        \
                 titan_s.avisa(\"Ligações gravadas.\")\n        \
                 return titan_w.redireciona(rota(\"{MODULO}.edita_{slug}\", titan_id))\n    end\n    \
                 return titan_w.status(404)\nend\n"
            ));
            ligacoes_html.push_str(&format!(
                "    {{#se #li_{campo} > 0}}\n    <form acao={{rota(\"{MODULO}.liga_{slug}__{campo}\", id)}} \
                 class=\"ligacoes\">\n      <h2>{}</h2>\n      {{#para o em li_{campo}}}<label class=\"caixa\"><input name=\"ids\" \
                 type=\"checkbox\" value={{o.valor}} checked={{o.marcada}}> {{o.texto}}</label>{{/para}}\n      {{@erro ids}}\n      \
                 <button>Gravar</button>\n    </form>\n    {{/se}}\n",
                titulo(campo)
            ));
        }

        let novo = if m.cria() {
            format!(
                "  {{#se id == 0}}\n    <h1>Novo: {t}</h1>\n    <form acao={{rota(\"{MODULO}.cria_{slug}\")}} \
                 class=\"dados\">\n{html}      <button>Criar</button>\n    </form>\n  {{:senao}}\n",
                t = m.titulo
            )
        } else {
            String::new()
        };
        let edicao = if tem_campos {
            format!(
                "    <form acao={{rota(\"{MODULO}.grava_{slug}\", id)}} class=\"dados\">\n{html}      \
                 <button>Gravar</button>\n    </form>\n"
            )
        } else {
            String::new()
        };
        self.templates.push((
            format!("form_{slug}.html"),
            format!(
                "<TitanMoldura titulo=\"{t}\" aviso={{aviso}}>\n  <p class=\"trilha\"><a \
                 href={{rota(\"{MODULO}.lista_{slug}\")}}>{t}</a></p>\n{novo}    <h1>{{nome}}</h1>\n{edicao}{ligacoes_html}    \
                 {{#se #ligados > 0}}\n    <h2>Relacionados</h2>\n    <ul class=\"ligados\">{{#para l em ligados}}<li><a \
                 href={{l.endereco}}>{{l.titulo}}</a> ({{l.total}})</li>{{/para}}</ul>\n    {{/se}}\n    <details class=\"excluir\">\n      \
                 <summary>Excluir</summary>\n      {{#se presos > 0}}\n      <p>Outros registros apontam para este: exclua-os ou \
                 mude-os antes.</p>\n      {{:senao}}\n      <form acao={{rota(\"{MODULO}.exclui_{slug}\", id)}}>\n        \
                 <p>Não há como desfazer.</p>\n        <button class=\"perigo\">Excluir de vez</button>\n      </form>\n      \
                 {{/se}}\n    </details>\n{fim}</TitanMoldura>\n",
                t = m.titulo,
                fim = if m.cria() { "  {/se}\n" } else { "" }
            ),
        ));
    }

    fn rotas(&self, caminho: &str) -> String {
        let mut s = format!("rotas web\n    grupo {} com {MODULO}.exige\n", aspas(caminho));
        let mut r = |metodo: &str, caminho: String, funcao: String| {
            s.push_str(&format!("        {metodo} \"{caminho}\" -> {MODULO}.{funcao}\n"));
        };
        r("get", "/".into(), "inicio".into());
        for m in self.modelos {
            let slug = &m.slug;
            r("get", format!("/{slug}"), format!("lista_{slug}"));
            if m.cria() {
                r("get", format!("/{slug}/novo"), format!("novo_{slug}"));
                r("post", format!("/{slug}/novo"), format!("cria_{slug}"));
            }
            r("get", format!("/{slug}/{{titan_id}}"), format!("edita_{slug}"));
            if m.do_formulario().next().is_some() {
                r("post", format!("/{slug}/{{titan_id}}"), format!("grava_{slug}"));
            }
            r("post", format!("/{slug}/{{titan_id}}/excluir"), format!("exclui_{slug}"));
            for (campo, _) in &m.ligacoes {
                r("post", format!("/{slug}/{{titan_id}}/{campo}"), format!("liga_{slug}__{campo}"));
            }
        }
        s.push_str("    end\nend\n");
        s
    }
}

fn funcao_do_enum((modulo, nome): &Nome) -> String {
    format!("titan_e_{modulo}_{}", snake_case(nome))
}

/// O valor de um campo como o formulário o escreve: o texto que o servidor
/// lê de volta igual.
fn como_valor(c: &Campo, v: &str) -> String {
    match &c.tipo {
        Tipo::Texto { .. } if !c.opcional && !v.starts_with("titan_f.") => v.to_string(),
        Tipo::Texto { .. } => format!("titan_de_texto({v})"),
        Tipo::Inteiro | Tipo::Relacao { .. } => format!("titan_de_inteiro({v})"),
        Tipo::Float => format!("titan_de_float({v})"),
        Tipo::Decimal => format!("titan_de_decimal({v})"),
        Tipo::Booleano => format!("titan_de_booleano({v})"),
        Tipo::Data => format!("titan_de_data({v})"),
        Tipo::DataHora => format!("titan_de_data_hora({v})"),
        Tipo::Enum { tipo, .. } => format!("{}({v})", funcao_do_enum(tipo)),
    }
}

/// O valor com que o formulário de criar começa.
fn padrao(c: &Campo) -> String {
    let caixa = c.tipo == Tipo::Booleano && !c.opcional;
    match &c.padrao {
        Some(Literal::Boolean(b)) if caixa => b.to_string(),
        _ if caixa => "false".to_string(),
        Some(Literal::Boolean(b)) => aspas(&b.to_string()),
        Some(Literal::Integer(n)) => aspas(&n.to_string()),
        Some(Literal::Float(f)) => aspas(&f.to_string()),
        Some(Literal::String(s)) => aspas(s),
        Some(Literal::Nil) | None => aspas(""),
    }
}

/// O `<select>` de um enum, de um booleano ou de uma relação. Com opções
/// demais (a lista vem vazia), a relação é o número do registro.
fn seletor(c: &Campo, nome: &str, prop: &str, vazio: &str, id: &str) -> String {
    let abre = format!("<select{id} name=\"{nome}\"><option value=\"\">{vazio}</option>");
    match &c.tipo {
        Tipo::Enum { variantes, .. } => {
            let opcoes: String = variantes
                .iter()
                .map(|v| format!("<option value=\"{v}\" selected={{{prop} == \"{v}\"}}>{}</option>", titulo(v)))
                .collect();
            format!("{abre}{opcoes}</select>")
        }
        Tipo::Booleano => format!(
            "{abre}<option value=\"true\" selected={{{prop} == \"true\"}}>Sim</option><option value=\"false\" \
             selected={{{prop} == \"false\"}}>Não</option></select>"
        ),
        _ => format!(
            "{{#se #op_{c} > 0}}{abre}{{#para o em op_{c}}}<option value={{o.valor}} selected={{o.valor == \
             {prop}}}>{{o.texto}}</option>{{/para}}</select>{{:senao}}<input{id} name=\"{nome}\" value={{{prop}}} \
             placeholder=\"nº\">{{/se}}",
            c = c.nome
        ),
    }
}

/// O rótulo, o campo e o erro dele no formulário.
fn campo_html(c: &Campo, prop: &str) -> String {
    let nome = &c.nome;
    let id = format!(" id=\"campo-{nome}\"");
    let rotulo = format!("<label for=\"campo-{nome}\">{}</label>", c.titulo);
    let campo = match &c.tipo {
        Tipo::Booleano if !c.opcional => {
            return format!(
                "      <label class=\"caixa\"><input{id} name=\"{nome}\" type=\"checkbox\" value=\"true\" checked={{{prop}}}> \
                 {}</label>\n      {{@erro {nome}}}\n",
                c.titulo
            );
        }
        Tipo::Booleano | Tipo::Enum { .. } | Tipo::Relacao { .. } => seletor(c, nome, prop, "—", &id),
        Tipo::Texto { longo: true } => format!("<textarea{id} name=\"{nome}\" rows=\"4\">{{{prop}}}</textarea>"),
        Tipo::DataHora => format!(
            "<input{id} name=\"{nome}\" value={{{prop}}} placeholder=\"2026-12-31T23:59:59Z\"><small>Em UTC, como \
             2026-12-31T23:59:59Z.</small>"
        ),
        _ => format!("<input{id} name=\"{nome}\" value={{{prop}}}>"),
    };
    format!("      {rotulo}\n      {campo}\n      {{@erro {nome}}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_titulos_ganham_acento() {
        for (nome, esperado) in [
            ("criado_em", "Criado em"),
            ("ItemDoPedido", "Item do pedido"),
            ("descricao", "Descrição"),
            ("Avaliacao", "Avaliação"),
            ("concessoes", "Concessões"),
            ("CartaoDeCredito", "Cartão de crédito"),
            ("ao_lado", "Ao lado"),
            ("situacoes", "Situações"),
            ("preco", "Preço"),
            ("ultimo_acesso", "Último acesso"),
        ] {
            assert_eq!(titulo(nome), esperado, "{nome}");
        }
    }

    #[test]
    fn o_texto_vira_literal() {
        assert_eq!(aspas("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }
}
