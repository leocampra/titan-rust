//! O `<form acao>` dos templates (T163).
//!
//! O desaçúcar da `visao` ([`crate::visao`]) transforma o formulário em
//! chamadas a `titan_formulario("parte", "rota", ...)`, uma função interna
//! que o checker reconhece aqui e transforma num nó
//! [`TypedExpKind::Formulario`]. Como no `rota(...)` (T158), o módulo da
//! visão não conhece as rotas: o nó leva uma célula que o driver preenche
//! depois do módulo principal ([`confere_formularios`]), com o método da
//! rota e os atributos HTML5 de cada campo, calculados do tipo e das regras
//! do record. O que depende da requisição (o token, os erros e os valores
//! de um envio que falhou) é do runtime do servidor (`titan_web::formulario`).
//!
//! A conferência:
//!
//! - cada campo (`<input>`, `<select>`, `<textarea>` com `name` literal, e
//!   o `{@erro campo}`) existe no record do corpo da rota (ou da query, num
//!   formulário GET);
//! - um campo obrigatório (nem `T?`, nem `padrao`, nem `boolean`, nem
//!   lista) que falta no formulário é erro, quando o formulário é todo
//!   conhecido (sem `name={...}`, `{@filhos}` nem componente dentro);
//! - a regra D1 (alteração só por SSR) é do driver, que conhece a fatia do
//!   cliente.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use super::*;
use crate::ast::{Formato, Literal, Metodo, Regra};

/// O que cada chamada interna desenha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParteDoFormulario {
    /// O fim da tag `<form>` e os campos ocultos.
    Abre,
    /// Os atributos de um campo.
    Campo,
    /// O `value` que o autor escreveu (ou o que foi enviado).
    Valor,
    /// `{@erro campo}`.
    Erro,
    /// O `<textarea>` volta com o que foi enviado?
    Reenvia,
    /// O que foi enviado (o texto do `<textarea>`).
    Enviado,
    /// ` selected` numa `<option>`, ou ` checked` numa caixa: o que o autor
    /// disse ou, depois de um envio que falhou, o que foi enviado (T182).
    Marca,
}

impl ParteDoFormulario {
    fn de_nome(nome: &str) -> Option<ParteDoFormulario> {
        Some(match nome {
            "abre" => ParteDoFormulario::Abre,
            "campo" => ParteDoFormulario::Campo,
            "valor" => ParteDoFormulario::Valor,
            "erro" => ParteDoFormulario::Erro,
            "reenvia" => ParteDoFormulario::Reenvia,
            "enviado" => ParteDoFormulario::Enviado,
            "marca" => ParteDoFormulario::Marca,
            _ => return None,
        })
    }
}

/// O que o driver resolve de cada parte, depois do módulo principal.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormularioResolvido {
    /// O método HTTP da rota (`GET`, `POST`, `PUT`...).
    pub metodo: String,
    /// Os atributos que saem do tipo e das regras, já escapados (` type=
    /// "number" required min="1"`), menos os que o autor escreveu.
    pub atributos: String,
    /// O tipo efetivo do campo: o `type` do `<input>` (escrito ou
    /// calculado), `decimal` no texto que é um número com casas, ou
    /// `textarea`/`select`.
    pub tipo: String,
    /// Os atributos que o autor escreveu, separados por espaço: o runtime
    /// não os repete depois de um envio que falhou.
    pub escritos: String,
    /// `Abre` de uma alteração (T164): `modulo:Record`, o record do corpo
    /// que o `formulario.js` decodifica e valida no navegador; vazio quando
    /// o record não cabe num formulário.
    pub registro: String,
    /// `Abre` (T175): o record tem arquivo, e o formulário vai em
    /// `multipart/form-data`.
    pub envio: bool,
}

pub type CelulaDoFormulario = Arc<OnceLock<FormularioResolvido>>;

/// Uma parte de formulário de um módulo, para o driver conferir.
#[derive(Debug, Clone, PartialEq)]
pub struct UsoDeFormulario {
    pub loc: Loc,
    pub parte: ParteDoFormulario,
    pub rota: String,
    /// O campo (todas as partes, menos `Abre`).
    pub campo: String,
    /// `Campo`: a tag, o `type` escrito (ou vazio) e os atributos escritos.
    pub tag: String,
    pub tipo_escrito: String,
    pub escritos: Vec<String>,
    /// `Abre`: o componente do template, os campos com `name` literal e se
    /// o formulário é todo conhecido.
    pub componente: String,
    pub campos: Vec<String>,
    pub completo: bool,
    pub celula: CelulaDoFormulario,
}

impl Checker {
    /// `titan_formulario("parte", "rota", acao, ...)`: as chamadas que o
    /// desaçúcar do `<form acao>` gera (ver o módulo).
    pub(super) fn check_formulario(&mut self, loc: Loc, args: &[Exp]) -> Option<(TypedExp, Vec<Type>)> {
        let literal = |e: Option<&Exp>| match e {
            Some(Exp::ExpString { value, .. }) => Some(value.clone()),
            _ => None,
        };
        let (Some(parte), Some(rota)) = (literal(args.first()).as_deref().and_then(ParteDoFormulario::de_nome), literal(args.get(1)))
        else {
            self.error(loc, "`titan_formulario` é interna do `<form acao>` dos templates.");
            return None;
        };
        let acao = self.check_exp(args.get(2)?, Some(&Type::String))?;
        if acao.ty != Type::String {
            self.error(acao.loc, "a `acao` de um formulário é um `rota(...)`.");
            return None;
        }
        let mut typed = vec![acao];
        let resto = &args[3..];
        let lit = |i: usize| literal(resto.get(i)).unwrap_or_default();
        let celula = CelulaDoFormulario::default();
        let mut uso = UsoDeFormulario {
            loc,
            parte,
            rota: rota.clone(),
            campo: String::new(),
            tag: String::new(),
            tipo_escrito: String::new(),
            escritos: Vec::new(),
            componente: String::new(),
            campos: Vec::new(),
            completo: false,
            celula: celula.clone(),
        };
        let mut texto = String::new();
        match parte {
            ParteDoFormulario::Abre => {
                uso.componente = lit(0);
                uso.completo = lit(1) == "1";
                uso.campos = resto.iter().skip(2).filter_map(|e| literal(Some(e))).collect();
            }
            ParteDoFormulario::Campo => {
                uso.campo = lit(0);
                uso.tag = lit(1);
                uso.tipo_escrito = lit(2);
                uso.escritos = lit(3).split(' ').filter(|s| !s.is_empty()).map(str::to_string).collect();
                texto = lit(4);
            }
            ParteDoFormulario::Valor => {
                uso.campo = lit(0);
                uso.tipo_escrito = lit(1);
                let autor = self.check_exp(resto.get(2)?, Some(&Type::String))?;
                if autor.ty != Type::String {
                    self.error(autor.loc, "o `value` de um campo de formulário é texto.");
                    return None;
                }
                typed.push(autor);
            }
            // A classe de escopo do CSS do componente (T164), para a página
            // estilizar o `<span>`.
            ParteDoFormulario::Erro => {
                uso.campo = lit(0);
                texto = lit(1);
            }
            ParteDoFormulario::Marca => {
                uso.campo = lit(0);
                texto = lit(1);
                let valor = self.check_exp(resto.get(2)?, Some(&Type::String))?;
                if valor.ty != Type::String {
                    self.error(valor.loc, "o `value` de um campo de formulário é texto.");
                    return None;
                }
                let autor = self.check_exp(resto.get(3)?, Some(&Type::Boolean))?;
                if autor.ty != Type::Boolean {
                    self.error(autor.loc, format!("o `{texto}` é boolean, e o valor é {}.", type_name(&autor.ty)));
                    return None;
                }
                typed.push(valor);
                typed.push(autor);
            }
            ParteDoFormulario::Reenvia | ParteDoFormulario::Enviado => {
                uso.campo = lit(0);
            }
        }
        let campo = uso.campo.clone();
        self.formularios_usados.push(uso);
        let ty = if parte == ParteDoFormulario::Reenvia { Type::Boolean } else { Type::String };
        let exp = TypedExp {
            loc,
            ty: ty.clone(),
            kind: TypedExpKind::Formulario { parte, campo, texto, args: typed, celula },
        };
        Some((exp, vec![ty]))
    }
}

/// Um campo que um formulário pode mandar: o nome, o tipo e as regras.
struct CampoDoRecord<'a> {
    nome: &'a str,
    ty: &'a Type,
    regras: &'a [Regra],
}

/// Os campos de um record, as regras de cada um (na mesma ordem) e o
/// módulo que o declara.
type CamposERegras<'a> = (&'a [(String, Type)], &'a [Vec<Regra>], &'a str);

/// Os records de todos os módulos, com as regras, pelo nome.
pub struct RecordsDoPrograma<'a> {
    records: HashMap<&'a str, CamposERegras<'a>>,
}

impl<'a> RecordsDoPrograma<'a> {
    /// `nomes` são os nomes dos módulos, na ordem de `programas`.
    pub fn de(programas: &'a [CheckedProgram], nomes: &[&'a str]) -> RecordsDoPrograma<'a> {
        let mut records = HashMap::new();
        for (p, modulo) in programas.iter().zip(nomes) {
            for top in &p.program {
                if let TypedTopLevel::Record { name, fields, regras, .. } = top {
                    records.entry(name.as_str()).or_insert((fields.as_slice(), regras.as_slice(), *modulo));
                }
            }
        }
        RecordsDoPrograma { records }
    }

    /// `modulo:Record` para o `formulario.js` (T164), se todo campo do
    /// record cabe num formulário (escalar, enum sem dados, arquivo, `T?` ou
    /// lista deles).
    fn registro(&self, nome: &str) -> Option<String> {
        fn cabe(ty: &Type) -> bool {
            match ty {
                t if crate::regras::e_arquivo(t) => true,
                Type::Option { base } => cabe(base),
                Type::Array { elem } => cabe(elem),
                Type::Sum { variants, .. } => variants.iter().all(|(_, campos)| campos.is_empty()),
                Type::Integer | Type::Float | Type::String | Type::Boolean | Type::Decimal | Type::Data | Type::DataHora => {
                    true
                }
                _ => false,
            }
        }
        let (fields, _, modulo) = self.records.get(nome).copied()?;
        // T182: os formulários do admin vão pelo envio comum. O módulo do
        // navegador é público, e diria a qualquer um os campos de tudo.
        if modulo == crate::admin::MODULO {
            return None;
        }
        fields.iter().all(|(_, ty)| cabe(ty)).then(|| format!("{modulo}:{nome}"))
    }

    fn campos(&self, nome: &str) -> Option<Vec<CampoDoRecord<'a>>> {
        let (fields, regras, _) = self.records.get(nome).copied()?;
        Some(
            fields
                .iter()
                .enumerate()
                .map(|(i, (n, ty))| CampoDoRecord { nome: n, ty, regras: regras.get(i).map_or(&[], Vec::as_slice) })
                .collect(),
        )
    }
}

/// O que um formulário para `rota` manda: o record do corpo (ou da query, no
/// GET) e seus campos; `Err` com a explicação quando a rota não recebe
/// campos.
fn campos_da_rota<'a>(
    rota: &'a RotaChecada,
    records: &RecordsDoPrograma<'a>,
) -> Result<(String, Vec<CampoDoRecord<'a>>), String> {
    let get = rota.metodo == Metodo::Get;
    if get {
        if let Some(p) = rota.parametros.iter().find(|p| p.origem == Origem::QueryRecord)
            && let Type::Record { name, .. } = &p.ty
        {
            return Ok((name.clone(), records.campos(name).unwrap_or_default()));
        }
        let campos: Vec<CampoDoRecord<'a>> = rota
            .parametros
            .iter()
            .filter(|p| p.origem == Origem::Query)
            .map(|p| CampoDoRecord { nome: &p.nome, ty: &p.ty, regras: &[] })
            .collect();
        return Ok(("a query".to_string(), campos));
    }
    match rota.parametros.iter().find(|p| p.origem == Origem::Corpo) {
        Some(ParametroDeRota { ty: Type::Record { name, .. }, .. }) => {
            Ok((format!("'{name}'"), records.campos(name).unwrap_or_default()))
        }
        _ => Err(format!(
            "a rota '{}' ({} {}) não recebe corpo, e um formulário para ela não manda campos",
            rota.nome,
            rota.metodo.http(),
            rota.caminho
        )),
    }
}

/// O que o `<input>` escrito pelo autor tem de errado para o campo (T175):
/// um arquivo só vem de `type="file"`, que não serve a outro tipo.
fn erro_do_input_de_arquivo(campo: &CampoDoRecord<'_>, tag: &str, tipo_escrito: &str, escritos: &[String]) -> Option<String> {
    let arquivo = crate::regras::campo_de_arquivo(campo.ty);
    if !arquivo {
        return (tag == "input" && tipo_escrito.eq_ignore_ascii_case("file")).then(|| {
            format!(
                "o `<input type=\"file\">` manda um arquivo, e o campo '{}' é {}: declare-o como \
                 web.Arquivo, ou tire o `type`.",
                campo.nome,
                type_name(campo.ty)
            )
        });
    }
    if tag != "input" || !(tipo_escrito.is_empty() || tipo_escrito.eq_ignore_ascii_case("file")) {
        return Some(format!(
            "o campo '{}' é {}, e um arquivo só vem de `<input type=\"file\">` (o `type` pode \
             faltar: sai do tipo do campo).",
            campo.nome,
            type_name(campo.ty)
        ));
    }
    let varios = matches!(campo.ty, Type::Array { .. });
    (!varios && escritos.iter().any(|e| e.eq_ignore_ascii_case("multiple"))).then(|| {
        format!(
            "o campo '{}' é {}, um arquivo só: para vários (`multiple`), declare-o como \
             `{{web.Arquivo}}`.",
            campo.nome,
            type_name(campo.ty)
        )
    })
}

/// O campo é obrigatório num formulário: não é `T?`, não tem `padrao`, e
/// não é `boolean` (a caixa desmarcada não manda nada) nem lista.
fn obrigatorio(campo: &CampoDoRecord<'_>) -> bool {
    !matches!(campo.ty, Type::Option { .. } | Type::Boolean | Type::Array { .. })
        && crate::regras::padrao(campo.regras).is_none()
}

/// O `required` do HTML: o campo tem de vir preenchido. Num `string`, o
/// vazio é um valor (o envio só exige a chave), então o `required` só vale
/// quando o `tamanho` pede pelo menos um caractere (T168).
fn exige_preenchido(campo: &CampoDoRecord<'_>) -> bool {
    obrigatorio(campo)
        && (*campo.ty != Type::String
            || campo.regras.iter().any(|r| matches!(r, Regra::Tamanho { min, .. } if *min > 0)))
}

fn escapa_atributo(v: &str) -> String {
    v.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

fn numero(l: &Literal) -> Option<String> {
    match l {
        Literal::Integer(n) => Some(n.to_string()),
        Literal::Float(f) => Some(f.to_string()),
        outro => crate::regras::literal_como_decimal(outro).map(|d| d.to_string()),
    }
}

/// Os atributos HTML5 de um campo, do tipo e das regras, menos os que o
/// autor escreveu; e o tipo efetivo.
///
/// O `decimal` e o `float` de um formulário que altera são um campo de texto com
/// o teclado de números, e não um `type="number"`: esse segue o idioma do
/// navegador, e num navegador em inglês quem digita `99,90` grava `9990`. O tipo
/// efetivo deles é `decimal`, para o runtime escrever o valor com a vírgula. O
/// formulário `get` fica com o `number`: a query só lê o ponto.
fn atributos(
    campo: &CampoDoRecord<'_>,
    tag: &str,
    tipo_escrito: &str,
    escritos: &[String],
    get: bool,
) -> FormularioResolvido {
    let base = match campo.ty {
        Type::Option { base } => base.as_ref(),
        outro => outro,
    };
    let formato = campo.regras.iter().find_map(|r| match r {
        Regra::Formato { formato, .. } => Some(formato),
        _ => None,
    });
    let tipo = match tag {
        "input" if !tipo_escrito.is_empty() => tipo_escrito.to_ascii_lowercase(),
        "input" if crate::regras::campo_de_arquivo(campo.ty) => "file".to_string(),
        "input" => match (base, formato) {
            (Type::Float | Type::Decimal, _) if !get => "text",
            (Type::Integer | Type::Float | Type::Decimal, _) => "number",
            (Type::Data, _) => "date",
            (Type::Boolean, _) => "checkbox",
            (Type::String, Some(Formato::Email)) => "email",
            (Type::String, Some(Formato::Url)) => "url",
            _ => "text",
        }
        .to_string(),
        outra => outra.to_string(),
    };
    let digitado = tag == "input" && tipo == "text" && !get && matches!(base, Type::Float | Type::Decimal);
    let mut attrs: Vec<(String, Option<String>)> = Vec::new();
    if tag == "input" {
        attrs.push(("type".into(), Some(tipo.clone())));
        if digitado {
            attrs.push(("inputmode".into(), Some("decimal".into())));
        }
        if tipo == "number" && matches!(base, Type::Float | Type::Decimal) {
            attrs.push(("step".into(), Some("any".into())));
        }
    }
    let marca = !matches!(tipo.as_str(), "checkbox" | "radio" | "hidden" | "submit" | "button" | "reset" | "image");
    if marca && exige_preenchido(campo) {
        attrs.push(("required".into(), None));
    }
    if tipo == "file" && matches!(campo.ty, Type::Array { .. }) {
        attrs.push(("multiple".into(), None));
    }
    let texto = matches!(base, Type::String) && matches!(tag, "input" | "textarea");
    for regra in campo.regras {
        match regra {
            Regra::Tamanho { min, max, .. } if texto => {
                if *min > 0 {
                    attrs.push(("minlength".into(), Some(min.to_string())));
                }
                attrs.push(("maxlength".into(), Some(max.to_string())));
            }
            Regra::Minimo { valor, .. } if tipo == "number" => attrs.push(("min".into(), numero(valor))),
            Regra::Maximo { valor, .. } if tipo == "number" => attrs.push(("max".into(), numero(valor))),
            Regra::Formato { formato: Formato::Regex(r), .. } if texto && tag == "input" => {
                attrs.push(("pattern".into(), Some(r.clone())));
            }
            // T175: o que a janela de escolha oferece; quem decide é o
            // servidor, pelos bytes.
            Regra::Tipos { tipos, .. } => attrs.push(("accept".into(), Some(tipos.join(",")))),
            _ => {}
        }
    }
    let mut saida = String::new();
    for (nome, valor) in attrs {
        if escritos.iter().any(|e| e.eq_ignore_ascii_case(&nome)) {
            continue;
        }
        match valor {
            Some(v) => saida.push_str(&format!(" {nome}=\"{}\"", escapa_atributo(&v))),
            None => saida.push_str(&format!(" {nome}")),
        }
    }
    FormularioResolvido {
        metodo: String::new(),
        atributos: saida,
        tipo: if digitado { "decimal".to_string() } else { tipo },
        escritos: escritos.iter().map(|e| e.to_ascii_lowercase()).collect::<Vec<_>>().join(" "),
        registro: String::new(),
        envio: false,
    }
}

/// Confere as partes de formulário de um módulo contra as rotas do
/// principal e preenche as células (T163). Uma rota que não existe já é
/// erro do `rota(...)` da `acao`, e não se repete aqui.
pub fn confere_formularios(
    usos: &[UsoDeFormulario],
    rotas: Option<&[RotaChecada]>,
    records: &RecordsDoPrograma<'_>,
) -> Vec<CheckError> {
    let mut erros = Vec::new();
    let Some(rotas) = rotas else {
        return erros;
    };
    let mut ja_dito: HashSet<(usize, usize, String)> = HashSet::new();
    for uso in usos {
        let [rota] = rotas.iter().filter(|r| r.nome == uso.rota).collect::<Vec<_>>()[..] else {
            continue;
        };
        let metodo = rota.metodo.http().to_string();
        let campos = campos_da_rota(rota, records);
        if uso.parte == ParteDoFormulario::Abre {
            match &campos {
                Err(motivo) if !uso.campos.is_empty() => {
                    erros.push(CheckError { loc: uso.loc, message: format!("{motivo}: tire os campos ou aponte para outra rota.") });
                }
                Ok((dono, campos)) if uso.completo => {
                    let faltam: Vec<&str> = campos
                        .iter()
                        .filter(|c| obrigatorio(c) && !uso.campos.iter().any(|n| n == c.nome))
                        .map(|c| c.nome)
                        .collect();
                    if !faltam.is_empty() {
                        let lista: Vec<String> = faltam.iter().map(|f| format!("'{f}'")).collect();
                        erros.push(CheckError {
                            loc: uso.loc,
                            message: format!(
                                "o formulário de '{}' não tem {} {} de {dono}, que {} obrigatório{}: \
                                 ponha o campo, ou dê ao campo um `padrao` ou o tipo `T?`.",
                                rota.nome,
                                if faltam.len() == 1 { "o campo" } else { "os campos" },
                                lista.join(", "),
                                if faltam.len() == 1 { "é" } else { "são" },
                                if faltam.len() == 1 { "" } else { "s" },
                            ),
                        });
                    }
                }
                _ => {}
            }
            let registro = match rota.parametros.iter().find(|p| p.origem == Origem::Corpo) {
                Some(ParametroDeRota { ty: Type::Record { name, .. }, .. }) if rota.metodo != Metodo::Get => {
                    records.registro(name).unwrap_or_default()
                }
                _ => String::new(),
            };
            let _ = uso.celula.set(FormularioResolvido {
                metodo,
                registro,
                envio: rota.envio,
                ..FormularioResolvido::default()
            });
            continue;
        }
        // T190: `{@erro id}`, com o `{id}` do caminho, é o lugar do erro do
        // próprio registro (excluir um de que outros dependem). O formulário
        // de excluir não tem campo nenhum, e o erro precisa de um lugar.
        if uso.parte == ParteDoFormulario::Erro
            && rota.parametros.iter().any(|p| p.origem == Origem::Caminho && p.nome == uso.campo)
        {
            let _ = uso.celula.set(FormularioResolvido { metodo, ..FormularioResolvido::default() });
            continue;
        }
        let (dono, campos) = match campos {
            Ok(c) => c,
            Err(motivo) => {
                if ja_dito.insert((uso.loc.line, uso.loc.col, uso.campo.clone())) {
                    erros.push(CheckError { loc: uso.loc, message: format!("{motivo}: o campo '{}' não vai a lugar nenhum.", uso.campo) });
                }
                continue;
            }
        };
        let Some(campo) = campos.iter().find(|c| c.nome == uso.campo) else {
            if ja_dito.insert((uso.loc.line, uso.loc.col, uso.campo.clone())) {
                let nomes: Vec<String> = campos.iter().map(|c| format!("'{}'", c.nome)).collect();
                let lista = if nomes.is_empty() { "nenhum".to_string() } else { nomes.join(", ") };
                erros.push(CheckError {
                    loc: uso.loc,
                    message: format!(
                        "o campo '{}' não existe em {dono}, que a rota '{}' recebe: os campos são {lista}.",
                        uso.campo, rota.nome
                    ),
                });
            }
            continue;
        };
        let tag = if uso.tag.is_empty() { "input" } else { uso.tag.as_str() };
        if uso.parte == ParteDoFormulario::Campo
            && let Some(message) = erro_do_input_de_arquivo(campo, tag, &uso.tipo_escrito, &uso.escritos)
        {
            erros.push(CheckError { loc: uso.loc, message });
            continue;
        }
        let mut resolvido = atributos(campo, tag, &uso.tipo_escrito, &uso.escritos, metodo == "GET");
        resolvido.metodo = metodo;
        let _ = uso.celula.set(resolvido);
    }
    erros
}
