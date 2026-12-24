//! O documento OpenAPI 3.1 das `rotas api` (Titan Web, T131).
//!
//! O compilador conhece tudo o que o documento diz: o caminho e o método de
//! cada rota, de onde vem cada parâmetro (o checker já decidiu, T129), os
//! records e enums com as regras de validação (T118) e o que o controlador
//! devolve. O documento sai pronto no Rust gerado, como texto; o servidor só
//! o entrega em `/openapi.json` e o binário o imprime em `./app openapi`.
//!
//! As formas JSON seguem as do `titan-json` (T117): record é objeto com os
//! campos (opcional e campo com `padrao` não são obrigatórios), enum é
//! `{"tipo": "Variante", "dados": ...}`, map é objeto (chave integer vira
//! texto), `T?` aceita `null`.

use std::collections::{BTreeMap, HashMap};

use super::servidor::RecordInfo;
use crate::ast::{Formato, Literal, Metodo, Regra, TipoDeRotas};
use crate::checker::{Origem, RetornoDeRota, RotaChecada};
use crate::types::Type;

/// Um valor JSON com as chaves na ordem em que foram postas: o documento
/// sai sempre igual para o mesmo programa.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

fn obj(pares: Vec<(&str, Json)>) -> Json {
    Json::Obj(pares.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn texto(s: &str) -> Json {
    Json::Str(s.to_string())
}

impl Json {
    /// O texto JSON, indentado com dois espaços.
    pub fn escreve(&self) -> String {
        let mut out = String::new();
        self.escreve_em(&mut out, 0);
        out.push('\n');
        out
    }

    fn escreve_em(&self, out: &mut String, nivel: usize) {
        let recuo = |out: &mut String, n: usize| out.push_str(&"  ".repeat(n));
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(i) => out.push_str(&i.to_string()),
            Json::Num(f) => {
                // Um float inteiro sai com `.0`, como o `titan-json`.
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    out.push_str(&format!("{f:.1}"));
                } else {
                    out.push_str(&f.to_string());
                }
            }
            Json::Str(s) => escreve_texto(out, s),
            Json::Arr(itens) if itens.is_empty() => out.push_str("[]"),
            Json::Arr(itens) => {
                out.push_str("[\n");
                for (i, item) in itens.iter().enumerate() {
                    recuo(out, nivel + 1);
                    item.escreve_em(out, nivel + 1);
                    if i + 1 < itens.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                recuo(out, nivel);
                out.push(']');
            }
            Json::Obj(pares) if pares.is_empty() => out.push_str("{}"),
            Json::Obj(pares) => {
                out.push_str("{\n");
                for (i, (k, v)) in pares.iter().enumerate() {
                    recuo(out, nivel + 1);
                    escreve_texto(out, k);
                    out.push_str(": ");
                    v.escreve_em(out, nivel + 1);
                    if i + 1 < pares.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                recuo(out, nivel);
                out.push('}');
            }
        }
    }
}

fn escreve_texto(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn literal(l: &Literal) -> Json {
    match l {
        Literal::Nil => Json::Null,
        Literal::Boolean(b) => Json::Bool(*b),
        Literal::Integer(i) => Json::Int(*i),
        Literal::Float(f) => Json::Num(*f),
        Literal::String(s) => texto(s),
    }
}

/// Os tipos nominais do programa, para os `components/schemas`.
pub(super) struct Tipos<'a> {
    pub records: &'a HashMap<String, RecordInfo>,
    pub enums: &'a HashMap<String, Vec<(String, Vec<Type>)>>,
}

/// O que se monta enquanto as rotas são percorridas: os schemas nomeados
/// que alguma rota alcança, em ordem alfabética no fim.
struct Montagem<'a> {
    tipos: &'a Tipos<'a>,
    schemas: BTreeMap<String, Json>,
}

impl Montagem<'_> {
    /// O schema de um tipo; record e enum viram `$ref`, e entram em
    /// `components` na primeira vez.
    fn schema(&mut self, ty: &Type) -> Json {
        match ty {
            Type::Integer => obj(vec![("type", texto("integer")), ("format", texto("int64"))]),
            Type::Float => obj(vec![("type", texto("number")), ("format", texto("double"))]),
            // T146: string canônica, para não perder precisão no caminho.
            Type::Decimal => obj(vec![
                ("type", texto("string")),
                ("format", texto("decimal")),
                ("pattern", texto("^-?[0-9]+(\\.[0-9]+)?$")),
            ]),
            // T147: o RFC 3339 dos dois formatos.
            Type::Data => obj(vec![("type", texto("string")), ("format", texto("date"))]),
            Type::DataHora => obj(vec![("type", texto("string")), ("format", texto("date-time"))]),
            Type::Boolean => obj(vec![("type", texto("boolean"))]),
            Type::String => obj(vec![("type", texto("string"))]),
            Type::Nil => obj(vec![("type", texto("null"))]),
            Type::Array { elem } => obj(vec![("type", texto("array")), ("items", self.schema(elem))]),
            Type::Map { keys, values } => {
                let mut pares = vec![("type", texto("object"))];
                if **keys == Type::Integer {
                    pares.push((
                        "propertyNames",
                        obj(vec![("pattern", texto("^-?[0-9]+$"))]),
                    ));
                }
                pares.push(("additionalProperties", self.schema(values)));
                obj(pares)
            }
            Type::Option { base } => self.opcional(base, Vec::new()),
            // T148: a relação carregada é o valor de lá; a não carregada fica
            // de fora (o campo não é `required`).
            Type::Relacao { base } => self.schema(base),
            Type::Record { name, .. } => {
                self.registra_record(name);
                referencia(name)
            }
            Type::Sum { name, .. } => {
                self.registra_enum(name);
                referencia(name)
            }
            // T175: um arquivo de `multipart/form-data`.
            t if crate::regras::e_arquivo(t) => {
                obj(vec![("type", texto("string")), ("format", texto("binary"))])
            }
            // O checker só deixa chegar aqui tipos com forma JSON.
            Type::Value
            | Type::Function { .. }
            | Type::Opaque { .. }
            | Type::Consulta { .. }
            | Type::Invalid => obj(vec![]),
        }
    }

    /// `T?`: o schema de `T` (com as `regras`, se houver) que também aceita
    /// `null`.
    fn opcional(&mut self, base: &Type, regras: Vec<(String, Json)>) -> Json {
        let mut schema = self.schema(base);
        acrescenta(&mut schema, regras);
        match schema {
            Json::Obj(mut pares) if pares.first().is_some_and(|(k, _)| k == "type") => {
                if let Json::Str(t) = &pares[0].1 {
                    pares[0].1 = Json::Arr(vec![texto(t), texto("null")]);
                }
                Json::Obj(pares)
            }
            outro => obj(vec![("anyOf", Json::Arr(vec![outro, obj(vec![("type", texto("null"))])]))]),
        }
    }

    /// O schema de um campo com as regras de validação dele.
    fn campo(&mut self, ty: &Type, regras: &[Regra]) -> Json {
        let base = match ty {
            Type::Option { base } => base.as_ref(),
            t => t,
        };
        let extras = regras_em_schema(base, regras);
        match ty {
            Type::Option { base } => self.opcional(base, extras),
            t => {
                let mut schema = self.schema(t);
                if matches!(schema, Json::Obj(ref p) if p.iter().any(|(k, _)| k == "$ref")) && !extras.is_empty() {
                    // Um `$ref` com irmãos vale em 3.1, mas fica mais claro
                    // num `allOf`.
                    schema = obj(vec![("allOf", Json::Arr(vec![schema]))]);
                }
                acrescenta(&mut schema, extras);
                schema
            }
        }
    }

    /// Um campo que viaja como texto, na query ou num envio (T182): o enum
    /// sem dados é o nome da variante, e não o objeto `{"tipo": ...}` do
    /// JSON.
    fn campo_em_texto(&mut self, ty: &Type, regras: &[Regra]) -> Json {
        match ty {
            Type::Option { base } if matches!(**base, Type::Sum { .. }) => self.campo_em_texto(base, regras),
            Type::Array { elem } if matches!(**elem, Type::Sum { .. }) => {
                let itens = self.campo_em_texto(elem, &[]);
                obj(vec![("type", texto("array")), ("items", itens)])
            }
            Type::Sum { name, .. } => {
                let variantes = self.tipos.enums.get(name).map(Vec::as_slice).unwrap_or_default();
                let nomes = variantes.iter().map(|(v, _)| texto(v)).collect();
                obj(vec![("type", texto("string")), ("enum", Json::Arr(nomes))])
            }
            t => self.campo(t, regras),
        }
    }

    fn registra_record(&mut self, nome: &str) {
        if self.schemas.contains_key(nome) {
            return;
        }
        // Reserva o nome antes de descer: um record que se alcança de novo
        // (por um enum recursivo) para no `$ref`.
        self.schemas.insert(nome.to_string(), Json::Null);
        let Some(info) = self.tipos.records.get(nome) else {
            self.schemas.insert(nome.to_string(), obj(vec![("type", texto("object"))]));
            return;
        };
        // Um record com arquivo só chega por `multipart/form-data`.
        let em_texto = info.fields.iter().any(|(_, t)| crate::regras::campo_de_arquivo(t));
        let mut propriedades = Vec::new();
        let mut obrigatorios = Vec::new();
        for (i, (campo, ty)) in info.fields.iter().enumerate() {
            // T148: o `privado` não vai ao JSON, e a relação só vai se a
            // consulta a carregou.
            if info.privados.contains(campo) {
                continue;
            }
            let regras = info.regras.get(i).map(Vec::as_slice).unwrap_or(&[]);
            let tem_padrao = regras.iter().any(|r| matches!(r, Regra::Padrao { .. }));
            if !tem_padrao && !matches!(ty, Type::Option { .. } | Type::Relacao { .. }) {
                obrigatorios.push(texto(campo));
            }
            let schema = if em_texto { self.campo_em_texto(ty, regras) } else { self.campo(ty, regras) };
            propriedades.push((campo.clone(), schema));
        }
        let mut pares = vec![("type", texto("object")), ("properties", Json::Obj(propriedades))];
        if !obrigatorios.is_empty() {
            pares.push(("required", Json::Arr(obrigatorios)));
        }
        // Sem `additionalProperties: false`: o serde do servidor ignora
        // campo desconhecido, e o documento não promete mais do que ele faz.
        self.schemas.insert(nome.to_string(), obj(pares));
    }

    fn registra_enum(&mut self, nome: &str) {
        if self.schemas.contains_key(nome) {
            return;
        }
        self.schemas.insert(nome.to_string(), Json::Null);
        let variantes = self.tipos.enums.get(nome).cloned().unwrap_or_default();
        let mut opcoes = Vec::new();
        for (variante, campos) in &variantes {
            let mut propriedades = vec![("tipo".to_string(), obj(vec![("const", texto(variante))]))];
            let mut obrigatorios = vec![texto("tipo")];
            match campos.as_slice() {
                [] => {}
                [um] => {
                    propriedades.push(("dados".to_string(), self.schema(um)));
                    obrigatorios.push(texto("dados"));
                }
                varios => {
                    let itens: Vec<Json> = varios.iter().map(|t| self.schema(t)).collect();
                    let n = Json::Int(itens.len() as i64);
                    propriedades.push((
                        "dados".to_string(),
                        obj(vec![
                            ("type", texto("array")),
                            ("prefixItems", Json::Arr(itens)),
                            ("minItems", n.clone()),
                            ("maxItems", n),
                        ]),
                    ));
                    obrigatorios.push(texto("dados"));
                }
            }
            opcoes.push(obj(vec![
                ("type", texto("object")),
                ("properties", Json::Obj(propriedades)),
                ("required", Json::Arr(obrigatorios)),
            ]));
        }
        self.schemas.insert(nome.to_string(), obj(vec![("oneOf", Json::Arr(opcoes))]));
    }
}

fn referencia(nome: &str) -> Json {
    obj(vec![("$ref", Json::Str(format!("#/components/schemas/{nome}")))])
}

fn acrescenta(schema: &mut Json, extras: Vec<(String, Json)>) {
    if let Json::Obj(pares) = schema {
        pares.extend(extras);
    }
}

fn e_decimal(ty: &Type) -> bool {
    match ty {
        Type::Option { base } => **base == Type::Decimal,
        t => *t == Type::Decimal,
    }
}

fn decimal_texto(valor: &crate::ast::Literal) -> Json {
    match crate::regras::literal_como_decimal(valor) {
        Some(d) => Json::Str(d.to_string()),
        None => literal(valor),
    }
}

/// As regras de validação de um campo como palavras do JSON Schema.
fn regras_em_schema(ty: &Type, regras: &[Regra]) -> Vec<(String, Json)> {
    let mut extras = Vec::new();
    for regra in regras {
        match regra {
            Regra::Tamanho { min, max, .. } => {
                let (a, b) = match ty {
                    Type::String => ("minLength", "maxLength"),
                    Type::Array { .. } => ("minItems", "maxItems"),
                    _ => ("minProperties", "maxProperties"),
                };
                extras.push((a.to_string(), Json::Int(*min)));
                extras.push((b.to_string(), Json::Int(*max)));
            }
            // T146: o decimal é string no JSON, e `minimum` só vale para
            // número; o limite vai numa extensão, com o texto exato.
            Regra::Minimo { valor, .. } if e_decimal(ty) => {
                extras.push(("x-minimo".to_string(), decimal_texto(valor)))
            }
            Regra::Maximo { valor, .. } if e_decimal(ty) => {
                extras.push(("x-maximo".to_string(), decimal_texto(valor)))
            }
            Regra::Minimo { valor, .. } => extras.push(("minimum".to_string(), literal(valor))),
            Regra::Maximo { valor, .. } => extras.push(("maximum".to_string(), literal(valor))),
            Regra::Formato { formato, .. } => match formato {
                Formato::Email => extras.push(("format".to_string(), texto("email"))),
                Formato::Url => extras.push(("format".to_string(), texto("uri"))),
                // A regra casa com o valor inteiro (T118).
                Formato::Regex(r) => extras.push(("pattern".to_string(), Json::Str(format!("^(?:{r})$")))),
            },
            Regra::UmDe { valores, .. } => {
                extras.push(("enum".to_string(), Json::Arr(valores.iter().map(literal).collect())));
            }
            Regra::Padrao { valor, .. } if e_decimal(ty) => {
                extras.push(("default".to_string(), decimal_texto(valor)))
            }
            Regra::Padrao { valor, .. } => extras.push(("default".to_string(), literal(valor))),
            // T175: o JSON Schema não fala do tamanho de um arquivo; os
            // tipos vão no `encoding` do corpo.
            Regra::TamanhoMaximo { escrito, .. } => {
                extras.push(("x-tamanho-maximo".to_string(), texto(escrito)))
            }
            Regra::Tipos { .. } => {}
        }
    }
    extras
}

/// As respostas de erro comuns, em `components/responses`.
fn respostas_comuns() -> Json {
    let erro = |descricao: &str| {
        obj(vec![
            ("description", texto(descricao)),
            (
                "content",
                obj(vec![(
                    "application/json",
                    obj(vec![("schema", referencia("Erro"))]),
                )]),
            ),
        ])
    };
    obj(vec![
        ("CorpoInvalido", erro("O corpo não é JSON, ou não tem a forma esperada.")),
        ("NaoEncontrado", erro("Não encontrado.")),
        (
            "Invalido",
            obj(vec![
                ("description", texto("A validação reprovou: a mensagem de cada campo.")),
                (
                    "content",
                    obj(vec![(
                        "application/json",
                        obj(vec![("schema", referencia("ErrosDeValidacao"))]),
                    )]),
                ),
            ]),
        ),
        ("ErroInterno", erro("Erro no servidor; o id está no log.")),
    ])
}

fn schemas_comuns() -> Vec<(String, Json)> {
    vec![
        (
            "Erro".to_string(),
            obj(vec![
                ("type", texto("object")),
                (
                    "properties",
                    obj(vec![
                        ("erro", obj(vec![("type", texto("string"))])),
                        ("id", obj(vec![("type", texto("string"))])),
                    ]),
                ),
                ("required", Json::Arr(vec![texto("erro")])),
            ]),
        ),
        (
            "ErrosDeValidacao".to_string(),
            obj(vec![
                ("type", texto("object")),
                (
                    "properties",
                    obj(vec![(
                        "erros",
                        obj(vec![
                            ("type", texto("object")),
                            ("additionalProperties", obj(vec![("type", texto("string"))])),
                        ]),
                    )]),
                ),
                ("required", Json::Arr(vec![texto("erros")])),
            ]),
        ),
    ]
}

fn resposta_comum(nome: &str) -> Json {
    obj(vec![("$ref", Json::Str(format!("#/components/responses/{nome}")))])
}

/// O documento das `rotas api`, ou `None` se o programa só tem `rotas web`.
pub(super) fn documento(rotas: &[RotaChecada], titulo: &str, tipos: &Tipos<'_>) -> Option<String> {
    let api: Vec<&RotaChecada> = rotas.iter().filter(|r| r.tipo == TipoDeRotas::Api).collect();
    if api.is_empty() {
        return None;
    }
    let mut m = Montagem {
        tipos,
        schemas: BTreeMap::new(),
    };
    let mut caminhos: Vec<(String, Vec<(Metodo, Json)>)> = Vec::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    for rota in api {
        let operacao = operacao(&mut m, rota, &mut ids);
        match caminhos.iter_mut().find(|(c, _)| *c == rota.caminho) {
            Some((_, ops)) => ops.push((rota.metodo, operacao)),
            None => caminhos.push((rota.caminho.clone(), vec![(rota.metodo, operacao)])),
        }
    }
    let paths: Vec<(String, Json)> = caminhos
        .into_iter()
        .map(|(c, ops)| {
            (
                c,
                Json::Obj(ops.into_iter().map(|(metodo, op)| (metodo.palavra().to_string(), op)).collect()),
            )
        })
        .collect();
    let mut schemas: Vec<(String, Json)> = m.schemas.into_iter().collect();
    schemas.extend(schemas_comuns());
    let doc = obj(vec![
        ("openapi", texto("3.1.0")),
        ("info", obj(vec![("title", texto(titulo)), ("version", texto("1.0.0"))])),
        ("paths", Json::Obj(paths)),
        (
            "components",
            obj(vec![("schemas", Json::Obj(schemas)), ("responses", respostas_comuns())]),
        ),
    ]);
    Some(doc.escreve())
}

/// O `schema` e o `encoding` de um corpo `multipart/form-data` (T175): o
/// `contentType` de cada arquivo com a regra `tipos`.
fn envio(m: &Montagem<'_>, ty: &Type, schema: Json) -> Vec<(&'static str, Json)> {
    let mut pares = vec![("schema", schema)];
    let info = match ty {
        Type::Record { name, .. } => m.tipos.records.get(name),
        _ => None,
    };
    let codificacao: Vec<(String, Json)> = info
        .into_iter()
        .flat_map(|i| i.fields.iter().zip(&i.regras))
        .filter_map(|((campo, _), regras)| {
            regras.iter().find_map(|r| match r {
                Regra::Tipos { tipos, .. } => {
                    Some((campo.clone(), obj(vec![("contentType", texto(&tipos.join(", ")))])))
                }
                _ => None,
            })
        })
        .collect();
    if !codificacao.is_empty() {
        pares.push(("encoding", Json::Obj(codificacao)));
    }
    pares
}

fn operacao(m: &mut Montagem<'_>, rota: &RotaChecada, ids: &mut HashMap<String, usize>) -> Json {
    let base = rota.controlador.to_string().replace('.', "_");
    let n = ids.entry(base.clone()).or_insert(0);
    *n += 1;
    let id = if *n == 1 { base } else { format!("{base}_{n}") };
    let tag = rota.controlador.modulo.clone().unwrap_or_else(|| "principal".to_string());

    let mut parametros = Vec::new();
    let mut corpo = None;
    let mut tem_query = false;
    let mut valida = false;
    for p in &rota.parametros {
        match p.origem {
            Origem::Caminho => parametros.push(obj(vec![
                ("name", texto(&p.nome)),
                ("in", texto("path")),
                ("required", Json::Bool(true)),
                ("schema", m.schema(&p.ty)),
            ])),
            Origem::Query => {
                tem_query = true;
                parametros.push(obj(vec![
                    ("name", texto(&p.nome)),
                    ("in", texto("query")),
                    ("required", Json::Bool(!matches!(p.ty, Type::Option { .. }))),
                    ("schema", m.campo_em_texto(&p.ty, &[])),
                ]));
            }
            Origem::QueryRecord => {
                tem_query = true;
                let Type::Record { name, .. } = &p.ty else { continue };
                if let Some(info) = m.tipos.records.get(name) {
                    valida |= info.validavel;
                    let campos: Vec<(String, Type, Vec<Regra>)> = info
                        .fields
                        .iter()
                        .enumerate()
                        .map(|(i, (c, t))| (c.clone(), t.clone(), info.regras.get(i).cloned().unwrap_or_default()))
                        .collect();
                    for (campo, ty, regras) in campos {
                        let tem_padrao = regras.iter().any(|r| matches!(r, Regra::Padrao { .. }));
                        parametros.push(obj(vec![
                            ("name", texto(&campo)),
                            ("in", texto("query")),
                            (
                                "required",
                                Json::Bool(!tem_padrao && !matches!(ty, Type::Option { .. })),
                            ),
                            ("schema", m.campo_em_texto(&ty, &regras)),
                        ]));
                    }
                }
            }
            Origem::Corpo => {
                if let Type::Record { name, .. } = &p.ty {
                    valida |= m.tipos.records.get(name).is_some_and(|i| i.validavel);
                }
                let schema = m.schema(&p.ty);
                let conteudo = if rota.envio {
                    ("multipart/form-data", obj(envio(m, &p.ty, schema)))
                } else {
                    ("application/json", obj(vec![("schema", schema)]))
                };
                corpo = Some(obj(vec![("required", Json::Bool(true)), ("content", obj(vec![conteudo]))]));
            }
            // T172: o usuário não vem da requisição; vem de `usuario -> f`.
            Origem::Requisicao | Origem::Usuario | Origem::UsuarioOpcional => {}
        }
    }

    let json = |schema: Json| obj(vec![("application/json", obj(vec![("schema", schema)]))]);
    let mut respostas: Vec<(String, Json)> = Vec::new();
    match &rota.retorno {
        RetornoDeRota::Nada => {
            respostas.push(("204".to_string(), obj(vec![("description", texto("Feito, sem corpo."))])));
        }
        RetornoDeRota::Resposta | RetornoDeRota::RespostaOpcional => respostas.push((
            "default".to_string(),
            obj(vec![("description", texto("A resposta que o controlador monta."))]),
        )),
        // Só `rotas web` desenham componente, e o documento é das `rotas api`.
        RetornoDeRota::Html | RetornoDeRota::Componente { .. } => respostas.push((
            "200".to_string(),
            obj(vec![
                ("description", texto("A página.")),
                (
                    "content",
                    obj(vec![("text/html", obj(vec![("schema", obj(vec![("type", texto("string"))]))]))]),
                ),
            ]),
        )),
        RetornoDeRota::Opcional(t) | RetornoDeRota::Json(t) => {
            let status = if rota.acao.as_deref() == Some("cria") { "201" } else { "200" };
            respostas.push((
                status.to_string(),
                obj(vec![("description", texto("Sucesso.")), ("content", json(m.schema(t)))]),
            ));
        }
    }
    if corpo.is_some() {
        respostas.push(("400".to_string(), resposta_comum("CorpoInvalido")));
    }
    // T175: o envio acima do limite, e o corpo que não é multipart.
    if rota.envio {
        for (status, descricao) in [
            ("413", "O envio passa do limite do servidor."),
            ("415", "O corpo não é multipart/form-data."),
        ] {
            respostas.push((
                status.to_string(),
                obj(vec![("description", texto(descricao)), ("content", json(referencia("Erro")))]),
            ));
        }
    }
    let caminho_com_parametro = rota.parametros.iter().any(|p| p.origem == Origem::Caminho);
    if caminho_com_parametro || matches!(rota.retorno, RetornoDeRota::Opcional(_) | RetornoDeRota::RespostaOpcional) {
        respostas.push(("404".to_string(), resposta_comum("NaoEncontrado")));
    }
    if tem_query || valida {
        respostas.push(("422".to_string(), resposta_comum("Invalido")));
    }
    // T172: a rota que exige o usuário responde 401 a quem não entrou.
    if rota.usuario == crate::checker::UsoDoUsuario::Exigido {
        respostas.push((
            "401".to_string(),
            obj(vec![
                ("description", texto("Sem usuário: é preciso entrar (o `WWW-Authenticate` diz como).")),
                ("content", json(referencia("Erro"))),
            ]),
        ));
    }
    respostas.push(("500".to_string(), resposta_comum("ErroInterno")));

    let mut pares = vec![
        ("operationId", texto(&id)),
        ("summary", texto(&rota.controlador.to_string())),
        ("tags", Json::Arr(vec![texto(&tag)])),
    ];
    if !parametros.is_empty() {
        pares.push(("parameters", Json::Arr(parametros)));
    }
    if let Some(corpo) = corpo {
        pares.push(("requestBody", corpo));
    }
    pares.push(("responses", Json::Obj(respostas)));
    obj(pares)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escreve_indentado_e_escapado() {
        let j = obj(vec![
            ("a", Json::Arr(vec![Json::Int(1), Json::Num(2.0), Json::Num(0.25)])),
            ("b", texto("aspas \" barra \\ linha\n\u{1}")),
            ("c", Json::Obj(vec![])),
            ("d", Json::Arr(vec![])),
            ("e", Json::Null),
            ("f", Json::Bool(true)),
        ]);
        assert_eq!(
            j.escreve(),
            "{\n  \"a\": [\n    1,\n    2.0,\n    0.25\n  ],\n  \"b\": \"aspas \\\" barra \\\\ linha\\n\\u0001\",\n  \"c\": {},\n  \"d\": [],\n  \"e\": null,\n  \"f\": true\n}\n"
        );
    }

    #[test]
    fn regras_viram_palavras_do_json_schema() {
        let loc = crate::ast::Loc { line: 1, col: 1 };
        let regras = [
            Regra::Tamanho { loc, min: 1, max: 9 },
            Regra::Formato { loc, formato: Formato::Regex("[a-z]+".to_string()) },
            Regra::Padrao { loc, valor: Literal::String("x".to_string()) },
        ];
        let extras = regras_em_schema(&Type::String, &regras);
        let nomes: Vec<&str> = extras.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(nomes, ["minLength", "maxLength", "pattern", "default"]);
        assert_eq!(extras[2].1, texto("^(?:[a-z]+)$"));
        let lista = regras_em_schema(&Type::Array { elem: Box::new(Type::Integer) }, &regras[..1]);
        assert_eq!(lista[0].0, "minItems");
    }
}
