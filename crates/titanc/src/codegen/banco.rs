//! O banco no Rust gerado (Titan Web, T150): o `titan_db::Modelo` de cada
//! `modelo`, o `ParaValor`/`DeValor` de cada enum sem dados, e as consultas.
//!
//! Uma consulta Titan é um `titan_db::Consulta` montado passo a passo
//! (`.onde(...)`, `.ordenar(...)`), e o fim chama a função do `titan-db`
//! que vai ao banco, com `.await?`: o checker deu à função os efeitos
//! `assincrono` e `falivel`, e o `?` leva o `ErroDeBanco` ao
//! `titan_runtime::Erro`. Cada valor do programa vira um `titan_db::Valor`
//! (um parâmetro): nada é concatenado no SQL.
//!
//! O Active Record (T151): o `impl Modelo` também diz o `id`, as colunas a
//! gravar, as regras (o `titan_validar` do record), os `automatico` e como
//! carregar cada relação de `com(...)`, despachando pelo nome para os
//! `carrega_*` do `titan-db`. `criar`, `buscar`, `salvar`, `excluir` e as
//! operações em massa são chamadas a ele; o `atualizar` em massa confere as
//! regras de cada campo aqui, antes de gravar.

use super::{
    Ctx, INDENT, Qualificacao, emit_delimited_exp, emit_exp, emit_owned_string, emit_place_mut,
    emit_validacao_valor, ident, rust_type_name,
};
use crate::checker::{
    Agregacao, Comparacao, ExpDeColuna, FimDeConsulta, KindDeColuna, MetaModelo, MetodoDeRegistro,
    ParteDaData, PassoDeConsulta, RelacaoDeModelo, TipoDeColuna, TypedExp, TypedExpKind,
};
use crate::types::Type;

/// O modelo de lá de uma relação, pelo tipo do campo (`Relacao<Categoria>`,
/// `Relacao<Option<Categoria>>`, `Relacao<Vec<Item>>`).
fn alvo_da_relacao(campos: &[(String, Type)], campo: &str, qual: &Qualificacao) -> String {
    let ty = campos.iter().find(|(n, _)| n == campo).map(|(_, t)| t);
    let mut t = match ty {
        Some(Type::Relacao { base }) => base.as_ref(),
        outro => unreachable!("a relação '{campo}' tem o tipo {outro:?}"),
    };
    while let Type::Option { base } | Type::Array { elem: base } = t {
        t = base;
    }
    rust_type_name(t, qual)
}

/// `impl titan_db::Modelo`: a tabela, a leitura da linha e o Active Record.
pub(super) fn emit_modelo(
    out: &mut String,
    meta: &MetaModelo,
    campos: &[(String, Type)],
    validavel: bool,
    qual: &Qualificacao,
) {
    let i2 = INDENT.repeat(2);
    let i3 = INDENT.repeat(3);
    let i4 = INDENT.repeat(4);
    // A tabela de ligação de cada relação muitos para muitos: o `carrega`,
    // o `excluir` e o `ligar` a usam.
    for r in &meta.relacoes {
        if let RelacaoDeModelo::MuitosParaMuitos {
            campo,
            tabela_de_ligacao,
            coluna_daqui,
            coluna_de_la,
            ..
        } = r
        {
            out.push_str(&format!(
                "static {}: titan_db::Tabela = titan_db::Tabela {{\n\
                 {INDENT}nome: {tabela_de_ligacao:?},\n\
                 {INDENT}colunas: &[\n\
                 {i2}titan_db::Coluna {{ nome: {coluna_daqui:?}, tipo: titan_db::TipoDb::Inteiro, nulo: false }},\n\
                 {i2}titan_db::Coluna {{ nome: {coluna_de_la:?}, tipo: titan_db::TipoDb::Inteiro, nulo: false }},\n\
                 {INDENT}],\n}};\n\n",
                ligacao_static(&meta.nome, campo)
            ));
        }
    }
    out.push_str(&format!("impl titan_db::Modelo for {} {{\n", meta.nome));
    out.push_str(&format!(
        "{INDENT}fn nome() -> &'static str {{\n{i2}{:?}\n{INDENT}}}\n\n",
        meta.nome
    ));
    out.push_str(&format!("{INDENT}fn tabela() -> &'static titan_db::Tabela {{\n"));
    out.push_str(&format!("{i2}static TABELA: titan_db::Tabela = titan_db::Tabela {{\n"));
    out.push_str(&format!("{i3}nome: {:?},\n{i3}colunas: &[\n", meta.tabela));
    for c in &meta.colunas {
        out.push_str(&format!(
            "{i4}titan_db::Coluna {{ nome: {:?}, tipo: {}, nulo: {} }},\n",
            c.campo,
            tipo_db(&c.tipo),
            c.nulo
        ));
    }
    out.push_str(&format!("{i3}],\n{i2}}};\n{i2}&TABELA\n{INDENT}}}\n\n"));
    out.push_str(&format!(
        "{INDENT}fn da_linha(valores: Vec<titan_db::Valor>) -> Result<Self, titan_db::ErroDeBanco> {{\n"
    ));
    out.push_str(&format!("{i2}let mut v = valores.into_iter();\n{i2}Ok({} {{\n", meta.nome));
    for c in &meta.colunas {
        out.push_str(&format!(
            "{i3}{}: titan_db::DeValor::de_valor(titan_db::proximo(&mut v)?)?,\n",
            ident(&c.campo)
        ));
    }
    for r in &meta.relacoes {
        out.push_str(&format!(
            "{i3}{}: titan_runtime::Relacao::nao_carregada(),\n",
            ident(r.campo())
        ));
    }
    out.push_str(&format!("{i2}}})\n{INDENT}}}\n\n"));
    out.push_str(&format!(
        "{INDENT}fn id(&self) -> i64 {{\n{i2}self.id\n{INDENT}}}\n\n\
         {INDENT}fn define_id(&mut self, id: i64) {{\n{i2}self.id = id;\n{INDENT}}}\n\n"
    ));
    out.push_str(&format!(
        "{INDENT}fn valores(&self) -> Vec<(&'static str, titan_db::Valor)> {{\n{i2}vec![\n"
    ));
    for c in meta.colunas.iter().filter(|c| c.campo != "id") {
        out.push_str(&format!(
            "{i3}({:?}, titan_db::ParaValor::para_valor(&self.{})),\n",
            c.campo,
            ident(&c.campo)
        ));
    }
    out.push_str(&format!("{i2}]\n{INDENT}}}\n"));
    if validavel {
        out.push_str(&format!(
            "\n{INDENT}fn valida(&mut self) -> std::collections::HashMap<String, String> {{\n\
             {i2}{}::titan_validar(self)\n{INDENT}}}\n",
            meta.nome
        ));
    }
    let automaticos: Vec<_> = meta
        .colunas
        .iter()
        .filter(|c| c.automatico && c.campo != "id")
        .collect();
    if !automaticos.is_empty() {
        out.push_str(&format!(
            "\n{INDENT}fn preenche_automaticos(&mut self, agora: titan_runtime::DataHora) {{\n"
        ));
        for c in automaticos {
            let (zero, valor) = match c.tipo {
                TipoDeColuna::DataHora => ("titan_runtime::DataHora::lit(0)", "agora"),
                _ => ("titan_runtime::Data::lit(0)", "agora.data_utc()"),
            };
            let f = ident(&c.campo);
            if c.nulo {
                out.push_str(&format!(
                    "{i2}if self.{f}.is_none_or(|v| v == {zero}) {{\n{i3}self.{f} = Some({valor});\n{i2}}}\n"
                ));
            } else {
                out.push_str(&format!(
                    "{i2}if self.{f} == {zero} {{\n{i3}self.{f} = {valor};\n{i2}}}\n"
                ));
            }
        }
        out.push_str(&format!("{INDENT}}}\n"));
    }
    let chaves: Vec<String> = meta
        .relacoes
        .iter()
        .filter_map(|r| match r {
            RelacaoDeModelo::PertenceA { campo, coluna, alvo, .. } => Some(format!(
                "{i3}titan_db::ChaveEstrangeira {{ coluna: {coluna:?}, modelo: {:?}, tabela: <{} as titan_db::Modelo>::tabela() }},\n",
                alvo.nome,
                alvo_da_relacao(campos, campo, qual)
            )),
            _ => None,
        })
        .collect();
    if !chaves.is_empty() {
        out.push_str(&format!(
            "\n{INDENT}fn chaves_estrangeiras() -> Vec<titan_db::ChaveEstrangeira> {{\n{i2}vec![\n{}{i2}]\n{INDENT}}}\n",
            chaves.concat()
        ));
    }
    let ligacoes: Vec<String> = meta
        .relacoes
        .iter()
        .filter_map(|r| match r {
            RelacaoDeModelo::MuitosParaMuitos { campo, coluna_daqui, coluna_de_la, .. } => Some(format!(
                "{i3}titan_db::Ligacao {{ relacao: {campo:?}, tabela: &{}, coluna_daqui: {coluna_daqui:?}, coluna_de_la: {coluna_de_la:?} }},\n",
                ligacao_static(&meta.nome, campo)
            )),
            _ => None,
        })
        .collect();
    if !ligacoes.is_empty() {
        out.push_str(&format!(
            "\n{INDENT}fn ligacoes() -> Vec<titan_db::Ligacao> {{\n{i2}vec![\n{}{i2}]\n{INDENT}}}\n",
            ligacoes.concat()
        ));
    }
    if !meta.relacoes.is_empty() {
        emit_carrega(out, meta, campos, qual);
    }
    out.push_str("}\n");
}

/// O nome da `static` da tabela de ligação de `modelo.campo`.
fn ligacao_static(modelo: &str, campo: &str) -> String {
    format!("TITAN_LIGACAO_{}_{}", modelo.to_uppercase(), campo.to_uppercase())
}

/// `fn carrega`: cada relação pelo nome, numa consulta a mais.
fn emit_carrega(out: &mut String, meta: &MetaModelo, campos: &[(String, Type)], qual: &Qualificacao) {
    let i2 = INDENT.repeat(2);
    let i3 = INDENT.repeat(3);
    let i4 = INDENT.repeat(4);
    let eu = &meta.nome;
    out.push_str(&format!(
        "\n{INDENT}fn carrega<'a>(b: &'a titan_db::Banco, linhas: &'a mut [Self], relacao: &'a str) -> titan_db::Carga<'a> {{\n\
         {i2}Box::pin(async move {{\n{i3}match relacao {{\n"
    ));
    for r in &meta.relacoes {
        let campo = r.campo();
        let f = ident(campo);
        let alvo = alvo_da_relacao(campos, campo, qual);
        let chamada = match r {
            RelacaoDeModelo::PertenceA { coluna, opcional, .. } => {
                let poe = if *opcional {
                    format!("|r, v| r.{f} = titan_runtime::Relacao::carregada(v)")
                } else {
                    format!("|r, v| if let Some(v) = v {{ r.{f} = titan_runtime::Relacao::carregada(v) }}")
                };
                format!(
                    "titan_db::carrega_pertence_a::<{eu}, {alvo}>(b, linhas, |r| titan_db::Chave::chave(&r.{}), {poe}).await",
                    ident(coluna)
                )
            }
            RelacaoDeModelo::TemMuitos { coluna_de_la, .. } => format!(
                "titan_db::carrega_tem_muitos::<{eu}, {alvo}>(b, linhas, {coluna_de_la:?}, |o| titan_db::Chave::chave(&o.{}), |r, v| r.{f} = titan_runtime::Relacao::carregada(v)).await",
                ident(coluna_de_la)
            ),
            RelacaoDeModelo::MuitosParaMuitos {
                coluna_daqui,
                coluna_de_la,
                ..
            } => format!(
                "titan_db::carrega_muitos_para_muitos::<{eu}, {alvo}>(b, linhas, &{}, {coluna_daqui:?}, {coluna_de_la:?}, |r, v| r.{f} = titan_runtime::Relacao::carregada(v)).await",
                ligacao_static(eu, campo)
            ),
        };
        out.push_str(&format!("{i4}{campo:?} => {chamada},\n"));
    }
    out.push_str(&format!(
        "{i4}_ => Err(titan_db::ErroDeBanco::Valor(format!(\"'{eu}' não tem a relação '{{relacao}}'.\"))),\n\
         {i3}}}\n{i2}}})\n{INDENT}}}\n"
    ));
}

fn tipo_db(t: &TipoDeColuna) -> String {
    match t {
        TipoDeColuna::Id => "titan_db::TipoDb::Id".into(),
        TipoDeColuna::Inteiro => "titan_db::TipoDb::Inteiro".into(),
        TipoDeColuna::Float => "titan_db::TipoDb::Float".into(),
        TipoDeColuna::Decimal { casas } => format!("titan_db::TipoDb::Decimal {{ casas: {casas} }}"),
        TipoDeColuna::Texto { maximo } => format!(
            "titan_db::TipoDb::Texto {{ maximo: {} }}",
            maximo.map_or("None".to_string(), |m| format!("Some({m})"))
        ),
        TipoDeColuna::Booleano => "titan_db::TipoDb::Booleano".into(),
        TipoDeColuna::Data => "titan_db::TipoDb::Data".into(),
        TipoDeColuna::DataHora => "titan_db::TipoDb::DataHora".into(),
        TipoDeColuna::Enum { .. } => "titan_db::TipoDb::Enum".into(),
    }
}

/// Um enum sem dados vai ao banco pelo nome da variante.
pub(super) fn emit_enum(out: &mut String, nome: &str, variantes: &[String]) {
    let i2 = INDENT.repeat(2);
    let i3 = INDENT.repeat(3);
    out.push_str(&format!(
        "impl titan_db::ParaValor for {nome} {{\n{INDENT}fn para_valor(&self) -> titan_db::Valor {{\n{i2}titan_db::Valor::Texto(match self {{\n"
    ));
    for v in variantes {
        out.push_str(&format!("{i3}{nome}::{v} => {v:?},\n"));
    }
    out.push_str(&format!("{i2}}}.to_string())\n{INDENT}}}\n}}\n\n"));
    out.push_str(&format!(
        "impl titan_db::DeValor for {nome} {{\n{INDENT}fn de_valor(v: titan_db::Valor) -> Result<Self, titan_db::ErroDeBanco> {{\n{i2}match titan_db::texto_da_variante(v, {nome:?})?.as_str() {{\n"
    ));
    for v in variantes {
        out.push_str(&format!("{i3}{v:?} => Ok({nome}::{v}),\n"));
    }
    out.push_str(&format!(
        "{i3}outro => Err(titan_db::variante_desconhecida({nome:?}, outro)),\n{i2}}}\n{INDENT}}}\n}}\n"
    ));
}

/// `Produto` no começo de uma consulta.
pub(super) fn emit_consulta_de(modelo: &str, ctx: Ctx) -> String {
    format!(
        "titan_db::Consulta::de(<{} as titan_db::Modelo>::tabela())",
        ctx.qual.caminho(modelo)
    )
}

/// A consulta de onde sai o passo ou o fim: a local é copiada (a consulta é
/// um valor, e a local continua valendo).
fn base(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        TypedExpKind::Var(_) => format!("{}.clone()", emit_exp(exp, ctx)),
        _ => emit_delimited_exp(exp, ctx),
    }
}

pub(super) fn emit_passo(b: &TypedExp, passo: &PassoDeConsulta, ctx: Ctx) -> String {
    let b = base(b, ctx);
    match passo {
        PassoDeConsulta::Onde(e) => format!("{b}.onde({})", expr(e, ctx)),
        PassoDeConsulta::Ordenar { alvos, decrescente } => {
            let mut s = b;
            for a in alvos {
                s.push_str(&format!(".ordenar({}, {decrescente})", alvo(a, ctx)));
            }
            s
        }
        PassoDeConsulta::Limite(n) => format!("{b}.limite({})", emit_delimited_exp(n, ctx)),
        PassoDeConsulta::Pagina(n, t) => format!(
            "{b}.pagina({}, {})",
            emit_delimited_exp(n, ctx),
            emit_delimited_exp(t, ctx)
        ),
        PassoDeConsulta::Agrupar(es) => format!(
            "{b}.agrupar(vec![{}])",
            es.iter().map(|e| expr(e, ctx)).collect::<Vec<_>>().join(", ")
        ),
        PassoDeConsulta::Com(rels) => format!(
            "{b}.com(&[{}])",
            rels.iter().map(|r| format!("{r:?}")).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// O modelo de `buscar`, pelo `M?` que ele devolve.
fn modelo_da_consulta_de(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.ty {
        Type::Option { base } => rust_type_name(base, &ctx.qual),
        outro => unreachable!("`buscar` de tipo {outro:?}"),
    }
}

/// O modelo de uma consulta, como tipo Rust.
fn modelo_da_consulta(b: &TypedExp, ctx: Ctx) -> String {
    match &b.ty {
        Type::Consulta { modelo, .. } => ctx.qual.caminho(modelo),
        outro => unreachable!("a base de um fim é uma consulta, e não {outro:?}"),
    }
}

/// `consulta.atualizar({...})`: as regras de cada campo, depois a gravação.
fn emit_atualizar(
    modelo: &str,
    b: String,
    campos: &[(String, TypedExp, Vec<crate::ast::Regra>)],
    ctx: Ctx,
) -> String {
    let mut s = String::from("{ ");
    let mut regras = String::new();
    let mut contador = 0;
    let mut valores = Vec::new();
    for (i, (nome, valor, rs)) in campos.iter().enumerate() {
        let local = format!("titan_campo_{i}");
        s.push_str(&format!(
            "#[allow(unused_mut)] let mut {local}: {} = {}; ",
            rust_type_name(&valor.ty, &ctx.qual),
            emit_owned_string(valor, ctx)
        ));
        emit_validacao_valor(&mut regras, 0, &local, &valor.ty, rs, &format!("{nome:?}"), ctx, &mut contador);
        valores.push(format!("({nome:?}, titan_db::ParaValor::para_valor(&{local}))"));
    }
    if !regras.is_empty() {
        s.push_str(
            "let mut erros: std::collections::HashMap<String, String> = std::collections::HashMap::new(); ",
        );
        // As regras saem uma por linha: numa linha só, como o resto.
        let regras: Vec<&str> = regras.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        s.push_str(&regras.join(" "));
        s.push_str(&format!(
            " if !erros.is_empty() {{ return Err(titan_runtime::Erro::invalido({:?}, erros)); }} ",
            modelo.rsplit("::").next().unwrap_or(modelo)
        ));
    }
    s.push_str(&format!(
        "titan_db::atualizar::<{modelo}>({b}, vec![{}]).await? }}",
        valores.join(", ")
    ));
    s
}

/// Um registro emprestado para leitura: o parâmetro composto já é `&mut T`
/// no Rust, e `&g` daria `&&mut T`.
fn emprestado(exp: &TypedExp, ctx: Ctx) -> String {
    match &exp.kind {
        TypedExpKind::Var(nome) if ctx.e_parametro_composto(nome) => format!("&*{}", ident(nome)),
        _ => format!("&{}", emit_delimited_exp(exp, ctx)),
    }
}

/// `p:salvar()`, `p:excluir()`, `p:ligar(rel, o)` e `p:desligar(rel, o)`.
pub(super) fn emit_metodo(alvo: &TypedExp, metodo: &MetodoDeRegistro, ctx: Ctx) -> String {
    let lugar = matches!(
        alvo.kind,
        TypedExpKind::Var(_) | TypedExpKind::Field { .. } | TypedExpKind::Index { .. } | TypedExpKind::LeRelacao { .. }
    );
    match metodo {
        MetodoDeRegistro::Salvar if lugar => format!("titan_db::salvar({}).await?", emit_place_mut(alvo, ctx)),
        MetodoDeRegistro::Salvar => format!("titan_db::salvar(&mut {}).await?", emit_delimited_exp(alvo, ctx)),
        MetodoDeRegistro::Excluir => format!("titan_db::excluir({}).await?", emprestado(alvo, ctx)),
        MetodoDeRegistro::Ligar { relacao, outro } => format!(
            "titan_db::ligar({}, {relacao:?}, {}).await?",
            emprestado(alvo, ctx),
            emprestado(outro, ctx)
        ),
        MetodoDeRegistro::Desligar { relacao, outro } => format!(
            "titan_db::desligar({}, {relacao:?}, {}).await?",
            emprestado(alvo, ctx),
            emprestado(outro, ctx)
        ),
    }
}

pub(super) fn emit_fim(exp: &TypedExp, b: &TypedExp, fim: &FimDeConsulta, ctx: Ctx) -> String {
    let base_exp = b;
    let b = base(b, ctx);
    match fim {
        FimDeConsulta::Todos | FimDeConsulta::Primeiro => {
            let elem = match &exp.ty {
                Type::Array { elem: t } | Type::Option { base: t } => t,
                outro => unreachable!("`todos`/`primeiro` de tipo {outro:?}"),
            };
            let f = if matches!(fim, FimDeConsulta::Todos) {
                "todos"
            } else {
                "primeiro"
            };
            format!(
                "titan_db::{f}::<{}>({b}).await?",
                rust_type_name(elem, &ctx.qual)
            )
        }
        FimDeConsulta::Buscar(id) => format!(
            "titan_db::buscar::<{}>({b}, {}).await?",
            modelo_da_consulta_de(exp, ctx),
            emit_delimited_exp(id, ctx)
        ),
        FimDeConsulta::Criar(dados) => format!(
            "titan_db::criar::<{}>({}).await?",
            rust_type_name(&exp.ty, &ctx.qual),
            emit_owned_string(dados, ctx)
        ),
        FimDeConsulta::ExcluirTodos => format!(
            "titan_db::excluir_todos::<{}>({b}).await?",
            modelo_da_consulta(base_exp, ctx)
        ),
        FimDeConsulta::Atualizar(campos) => {
            emit_atualizar(&modelo_da_consulta(base_exp, ctx), b, campos, ctx)
        }
        FimDeConsulta::Contar => format!("titan_db::contar({b}).await?"),
        FimDeConsulta::Existe => format!("titan_db::existe({b}).await?"),
        FimDeConsulta::Agregado(f, e) => format!(
            "titan_db::agregado::<{}>({b}, {}, {}).await?",
            rust_type_name(&exp.ty, &ctx.qual),
            funcao(*f),
            expr(e, ctx)
        ),
        FimDeConsulta::Selecionar { record, campos } => {
            let r = ctx.qual.caminho(record);
            let itens: Vec<String> = campos.iter().map(|(_, e)| item(e, ctx)).collect();
            let monta: Vec<String> = campos
                .iter()
                .map(|(n, _)| {
                    format!(
                        "{}: titan_db::DeValor::de_valor(titan_db::proximo(&mut v)?)?",
                        ident(n)
                    )
                })
                .collect();
            format!(
                "titan_db::selecionar({b}, vec![{}], |mut v: std::vec::IntoIter<titan_db::Valor>| -> Result<{r}, titan_db::ErroDeBanco> {{ Ok({r} {{ {} }}) }}).await?",
                itens.join(", "),
                monta.join(", ")
            )
        }
    }
}

fn funcao(f: Agregacao) -> &'static str {
    match f {
        Agregacao::Soma => "titan_db::Funcao::Soma",
        Agregacao::Media => "titan_db::Funcao::Media",
        Agregacao::Minimo => "titan_db::Funcao::Minimo",
        Agregacao::Maximo => "titan_db::Funcao::Maximo",
        Agregacao::Contar => "titan_db::Funcao::Contar",
    }
}

fn parte(p: ParteDaData) -> &'static str {
    match p {
        ParteDaData::Ano => "titan_db::Parte::Ano",
        ParteDaData::Mes => "titan_db::Parte::Mes",
        ParteDaData::DiaDaSemana => "titan_db::Parte::DiaDaSemana",
    }
}

fn comparacao(c: Comparacao) -> &'static str {
    match c {
        Comparacao::Igual => "titan_db::Comparacao::Igual",
        Comparacao::Diferente => "titan_db::Comparacao::Diferente",
        Comparacao::Menor => "titan_db::Comparacao::Menor",
        Comparacao::MenorIgual => "titan_db::Comparacao::MenorIgual",
        Comparacao::Maior => "titan_db::Comparacao::Maior",
        Comparacao::MaiorIgual => "titan_db::Comparacao::MaiorIgual",
    }
}

/// Um valor do programa como `titan_db::Valor`.
fn valor(v: &TypedExp, ctx: Ctx) -> String {
    match &v.ty {
        Type::Integer => format!("titan_db::Valor::Inteiro({})", emit_delimited_exp(v, ctx)),
        Type::Float => format!("titan_db::Valor::Float({})", emit_delimited_exp(v, ctx)),
        Type::Boolean => format!("titan_db::Valor::Booleano({})", emit_delimited_exp(v, ctx)),
        Type::Decimal => format!("titan_db::Valor::Decimal({})", emit_delimited_exp(v, ctx)),
        Type::Data => format!("titan_db::Valor::Data({})", emit_delimited_exp(v, ctx)),
        Type::DataHora => format!("titan_db::Valor::DataHora({})", emit_delimited_exp(v, ctx)),
        Type::String => format!("titan_db::Valor::Texto({})", emit_owned_string(v, ctx)),
        // `nil` (com o tipo do outro lado) e os opcionais e enums, pela
        // conversão: uma referência, que não move nada.
        _ if matches!(v.kind, TypedExpKind::Nil) => "titan_db::Valor::Nulo".to_string(),
        _ => format!("titan_db::ParaValor::para_valor(&{})", emit_exp(v, ctx)),
    }
}

fn caixa(e: &ExpDeColuna, ctx: Ctx) -> String {
    format!("Box::new({})", expr(e, ctx))
}

/// Uma expressão da DSL como `titan_db::Expr`.
fn expr(e: &ExpDeColuna, ctx: Ctx) -> String {
    match &e.kind {
        KindDeColuna::Coluna(c) => format!("titan_db::Expr::Coluna({c:?})"),
        KindDeColuna::Valor(v) => format!("titan_db::Expr::Valor({})", valor(v, ctx)),
        KindDeColuna::Compara(a, c, b) => format!(
            "titan_db::Expr::Compara({}, {}, {})",
            caixa(a, ctx),
            comparacao(*c),
            caixa(b, ctx)
        ),
        KindDeColuna::E(a, b) => format!("titan_db::Expr::E(vec![{}, {}])", expr(a, ctx), expr(b, ctx)),
        KindDeColuna::Ou(a, b) => format!("titan_db::Expr::Ou(vec![{}, {}])", expr(a, ctx), expr(b, ctx)),
        KindDeColuna::Nao(a) => format!("titan_db::Expr::Nao({})", caixa(a, ctx)),
        KindDeColuna::Nulo { exp, negado } => {
            let nulo = format!("titan_db::Expr::Nulo({})", caixa(exp, ctx));
            if *negado {
                format!("titan_db::Expr::Nao(Box::new({nulo}))")
            } else {
                nulo
            }
        }
        KindDeColuna::Contem(c, v) => format!(
            "titan_db::Expr::Contem({}, {})",
            caixa(c, ctx),
            emit_owned_string(v, ctx)
        ),
        KindDeColuna::ComecaCom(c, v) => format!(
            "titan_db::Expr::ComecaCom({}, {})",
            caixa(c, ctx),
            emit_owned_string(v, ctx)
        ),
        KindDeColuna::Procura(c, v) => format!(
            "titan_db::Expr::Procura({}, {})",
            caixa(c, ctx),
            emit_owned_string(v, ctx)
        ),
        KindDeColuna::Em(c, lista) => {
            // `x` é `&T`, um elemento emprestado da lista.
            let um = match &lista.ty {
                Type::Array { elem } => match elem.as_ref() {
                    Type::String => "titan_db::Valor::Texto(x.clone())",
                    Type::Integer => "titan_db::Valor::Inteiro(*x)",
                    Type::Float => "titan_db::Valor::Float(*x)",
                    Type::Boolean => "titan_db::Valor::Booleano(*x)",
                    Type::Decimal => "titan_db::Valor::Decimal(*x)",
                    Type::Data => "titan_db::Valor::Data(*x)",
                    Type::DataHora => "titan_db::Valor::DataHora(*x)",
                    _ => "titan_db::ParaValor::para_valor(x)",
                },
                _ => "titan_db::ParaValor::para_valor(x)",
            };
            format!(
                "titan_db::Expr::Em({}, ({}).iter().map(|x| {um}).collect())",
                caixa(c, ctx),
                emit_exp(lista, ctx)
            )
        }
        KindDeColuna::Entre(c, a, b) => format!(
            "titan_db::Expr::Entre({}, {}, {})",
            caixa(c, ctx),
            valor(a, ctx),
            valor(b, ctx)
        ),
        KindDeColuna::Parte(p, c) => format!("titan_db::Expr::Parte({}, {})", parte(*p), caixa(c, ctx)),
        KindDeColuna::Agregado(..) => unreachable!("o checker só põe agregação em item ou ordem"),
    }
}

/// Um item de `selecionar` (ou o alvo de uma ordem por cálculo).
fn item(e: &ExpDeColuna, ctx: Ctx) -> String {
    match &e.kind {
        KindDeColuna::Agregado(f, None) => format!("titan_db::Item::Agregado({}, None)", funcao(*f)),
        KindDeColuna::Agregado(f, Some(c)) => {
            format!("titan_db::Item::Agregado({}, Some({}))", funcao(*f), expr(c, ctx))
        }
        _ => format!("titan_db::Item::Expr({})", expr(e, ctx)),
    }
}

fn alvo(e: &ExpDeColuna, ctx: Ctx) -> String {
    match &e.kind {
        KindDeColuna::Coluna(c) => format!("titan_db::Alvo::Coluna({c:?})"),
        _ => format!("titan_db::Alvo::Calculo({})", item(e, ctx)),
    }
}
