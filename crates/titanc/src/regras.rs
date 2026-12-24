//! Regras de validação em campos de record (T118) — o "Pydantic do Titan".
//!
//! ```lua
//! record NovoProduto
//!     nome: string      tamanho 1..120
//!     preco: float      minimo 0
//!     estoque: integer  minimo 0, padrao 0
//!     email: string?    formato email
//!     tipo: string      um_de("fisico", "digital")
//! end
//! ```
//!
//! O parser lê as regras (`parse_regras`); este módulo confere, em tempo de
//! compilação, que cada regra faz sentido para o tipo do campo — `tamanho`
//! num `integer` é erro de compilação, não de execução — e que o `padrao`
//! passa nas outras regras do mesmo campo. O codegen gera `validar()`, que
//! devolve o mapa caminho do campo → mensagem, com os mesmos caminhos do
//! JSON (`itens[2].preco`).
//!
//! Campo opcional (`T?`): as regras valem quando há valor; `nil` passa —
//! quem diz se o campo é obrigatório é o tipo.

use crate::ast::{Formato, Literal, Loc, Regra};
use crate::checker::{TypedExp, TypedExpKind};
use crate::types::Type;

/// O tipo sobre o qual a regra atua: o de dentro de um opcional.
fn base(ty: &Type) -> &Type {
    match ty {
        Type::Option { base } => base,
        outro => outro,
    }
}

fn nome_do_tipo(ty: &Type) -> String {
    crate::checker::type_name(ty)
}

/// `web.Arquivo` (T175): um arquivo enviado.
pub fn e_arquivo(ty: &Type) -> bool {
    matches!(ty, Type::Opaque { module, name, .. } if module == "web" && name == "Arquivo")
}

/// Um campo que recebe arquivo (T175): `web.Arquivo`, `web.Arquivo?` ou
/// `{web.Arquivo}`.
pub fn campo_de_arquivo(ty: &Type) -> bool {
    match ty {
        Type::Option { base } | Type::Array { elem: base } => e_arquivo(base),
        t => e_arquivo(t),
    }
}

/// Os tipos que o servidor reconhece pelos bytes, com o nome curto das
/// mensagens: a mesma lista de `titan_web::arquivo::TIPOS` (um teste
/// confere). Uma regra `tipos` com outro nunca casaria.
pub const TIPOS_DE_ARQUIVO: &[(&str, &str)] = &[
    ("image/png", "PNG"),
    ("image/jpeg", "JPEG"),
    ("image/gif", "GIF"),
    ("image/webp", "WebP"),
    ("image/avif", "AVIF"),
    ("image/heic", "HEIC"),
    ("application/pdf", "PDF"),
    ("application/zip", "ZIP"),
    ("application/gzip", "GZIP"),
    ("video/mp4", "MP4"),
    ("audio/mpeg", "MP3"),
    ("text/plain", "texto"),
    ("application/octet-stream", "binário"),
];

/// "PNG, JPEG ou WebP": os tipos de uma regra, como a mensagem os diz.
pub fn lista_de_tipos(tipos: &[String]) -> String {
    let nomes: Vec<&str> = tipos
        .iter()
        .map(|t| TIPOS_DE_ARQUIVO.iter().find(|(tipo, _)| tipo == t).map_or(t.as_str(), |(_, n)| n))
        .collect();
    match nomes.as_slice() {
        [] => String::new(),
        [um] => um.to_string(),
        [resto @ .., ultimo] => format!("{} ou {ultimo}", resto.join(", ")),
    }
}

/// Um tamanho como `"5 MB"` em bytes (T175): um inteiro maior que zero e a
/// unidade (`B`, `KB`, `MB` ou `GB`, de 1024 em 1024). `None` se não é.
pub fn bytes_do_tamanho(texto: &str) -> Option<u64> {
    let texto = texto.trim();
    let fim = texto.find(|c: char| !c.is_ascii_digit())?;
    let n: u64 = texto[..fim].parse().ok()?;
    let unidade = match texto[fim..].trim_start().to_ascii_uppercase().as_str() {
        "B" => 1,
        "KB" => 1024,
        "MB" => 1024 * 1024,
        "GB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    // Até 1 TiB: além disso é erro de digitação, e o produto não estoura.
    n.checked_mul(unidade).filter(|b| (1..=1 << 40).contains(b))
}

/// Um tamanho em bytes como a regra o escreveria (o inverso de
/// [`bytes_do_tamanho`]).
pub fn tamanho_legivel(bytes: u64) -> String {
    for (unidade, nome) in [(1 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")] {
        if bytes >= unidade && bytes.is_multiple_of(unidade) {
            return format!("{} {nome}", bytes / unidade);
        }
    }
    format!("{bytes} B")
}

/// Confere as regras de um campo. Devolve os erros com a posição de cada
/// regra; vazio se tudo está certo.
pub fn conferir(record: &str, campo: &str, ty: &Type, regras: &[Regra]) -> Vec<(Loc, String)> {
    let mut erros = Vec::new();
    let onde = format!("o campo '{campo}' de '{record}'");
    let no = format!("no campo '{campo}' de '{record}'");
    let do_ = format!("do campo '{campo}' de '{record}'");
    let b = base(ty);

    // Uma regra de cada tipo por campo.
    for (i, r) in regras.iter().enumerate() {
        if regras[..i].iter().any(|o| o.nome() == r.nome()) {
            erros.push((
                r.loc(),
                format!("a regra '{}' aparece duas vezes {no}.", r.nome()),
            ));
        }
    }

    for regra in regras {
        let loc = regra.loc();
        match regra {
            Regra::Tamanho { min, max, .. } => {
                if !matches!(b, Type::String | Type::Array { .. } | Type::Map { .. }) {
                    erros.push((
                        loc,
                        format!(
                            "a regra 'tamanho' vale para string, array e map, e {onde} é {}.",
                            nome_do_tipo(ty)
                        ),
                    ));
                } else if *min < 0 {
                    erros.push((loc, format!("'tamanho' {no} não pode ser negativo.")));
                } else if min > max {
                    erros.push((
                        loc,
                        format!(
                            "'tamanho {min}..{max}' {no}: o mínimo passa do máximo."
                        ),
                    ));
                }
            }
            Regra::Minimo { valor, .. } | Regra::Maximo { valor, .. } => {
                if !matches!(b, Type::Integer | Type::Float | Type::Decimal) {
                    erros.push((
                        loc,
                        format!(
                            "a regra '{}' vale para integer, float e decimal, e {onde} é {}.",
                            regra.nome(),
                            nome_do_tipo(ty)
                        ),
                    ));
                    continue;
                }
                match (b, valor) {
                    (Type::Integer, Literal::Integer(_))
                    | (Type::Float | Type::Decimal, Literal::Integer(_) | Literal::Float(_)) => {}
                    (Type::Integer, Literal::Float(_)) => erros.push((
                        loc,
                        format!("{onde} é integer: '{}' tem de ser um inteiro.", regra.nome()),
                    )),
                    _ => erros.push((
                        loc,
                        format!("'{}' {no} espera um número.", regra.nome()),
                    )),
                }
            }
            Regra::Formato { formato, .. } => {
                if !matches!(b, Type::String) {
                    erros.push((
                        loc,
                        format!(
                            "a regra 'formato' vale para string, e {onde} é {}.",
                            nome_do_tipo(ty)
                        ),
                    ));
                } else if let Formato::Regex(padrao) = formato
                    && regex_syntax::Parser::new().parse(padrao).is_err()
                {
                    erros.push((
                        loc,
                        format!("a expressão regular \"{padrao}\" {do_} não é válida."),
                    ));
                }
            }
            Regra::UmDe { valores, .. } => match b {
                Type::String => {
                    if !valores.iter().all(|v| matches!(v, Literal::String(_))) {
                        erros.push((
                            loc,
                            format!("{onde} é string: 'um_de' só aceita strings."),
                        ));
                    }
                }
                Type::Integer => {
                    if !valores.iter().all(|v| matches!(v, Literal::Integer(_))) {
                        erros.push((
                            loc,
                            format!("{onde} é integer: 'um_de' só aceita inteiros."),
                        ));
                    }
                }
                _ => erros.push((
                    loc,
                    format!(
                        "a regra 'um_de' vale para string e integer, e {onde} é {}.",
                        nome_do_tipo(ty)
                    ),
                )),
            },
            Regra::TamanhoMaximo { escrito, .. } => {
                if !campo_de_arquivo(ty) {
                    erros.push((
                        loc,
                        format!(
                            "a regra 'tamanho_maximo' vale para web.Arquivo (ou `web.Arquivo?` e \
                             `{{web.Arquivo}}`), e {onde} é {}.",
                            nome_do_tipo(ty)
                        ),
                    ));
                } else if bytes_do_tamanho(escrito).is_none() {
                    erros.push((
                        loc,
                        format!(
                            "o 'tamanho_maximo' {do_} é um inteiro com a unidade (B, KB, MB ou \
                             GB), como \"5 MB\", e não {escrito:?}."
                        ),
                    ));
                }
            }
            Regra::Tipos { tipos, .. } => {
                if !campo_de_arquivo(ty) {
                    erros.push((
                        loc,
                        format!(
                            "a regra 'tipos' vale para web.Arquivo (ou `web.Arquivo?` e \
                             `{{web.Arquivo}}`), e {onde} é {}.",
                            nome_do_tipo(ty)
                        ),
                    ));
                    continue;
                }
                for (i, tipo) in tipos.iter().enumerate() {
                    if tipos[..i].contains(tipo) {
                        erros.push((loc, format!("o tipo {tipo:?} aparece duas vezes em 'tipos' {no}.")));
                    } else if !TIPOS_DE_ARQUIVO.iter().any(|(t, _)| t == tipo) {
                        let conhecidos: Vec<&str> = TIPOS_DE_ARQUIVO.iter().map(|(t, _)| *t).collect();
                        erros.push((
                            loc,
                            format!(
                                "o tipo {tipo:?} em 'tipos' {no} não é um dos que o servidor \
                                 reconhece pelos bytes: {}.",
                                conhecidos.join(", ")
                            ),
                        ));
                    }
                }
            }
            Regra::Padrao { valor, .. } => {
                if let Some(e) = conferir_padrao(&onde, &do_, ty, valor, regras) {
                    erros.push((loc, e));
                }
            }
        }
    }
    erros
}

/// O `padrao` tem o tipo do campo e passa nas outras regras dele.
fn conferir_padrao(
    onde: &str,
    do_: &str,
    ty: &Type,
    valor: &Literal,
    regras: &[Regra],
) -> Option<String> {
    let opcional = matches!(ty, Type::Option { .. });
    let b = base(ty);
    let tipo_ok = match (b, valor) {
        (_, Literal::Nil) => opcional,
        (Type::Integer, Literal::Integer(_)) => true,
        (Type::Float | Type::Decimal, Literal::Integer(_) | Literal::Float(_)) => true,
        (Type::String, Literal::String(_)) => true,
        (Type::Boolean, Literal::Boolean(_)) => true,
        _ => false,
    };
    if !matches!(
        b,
        Type::Integer | Type::Float | Type::Decimal | Type::String | Type::Boolean
    ) {
        return Some(format!(
            "'padrao' vale para campo integer, float, decimal, string ou boolean (ou opcional deles), e {onde} é {}.",
            nome_do_tipo(ty)
        ));
    }
    if !tipo_ok {
        return Some(format!(
            "o 'padrao' {do_} tem de ser {}.",
            nome_do_tipo(ty)
        ));
    }
    // O padrão passa nas regras que dá para conferir aqui.
    let numero = match valor {
        Literal::Integer(n) => Some(*n as f64),
        Literal::Float(f) => Some(*f),
        _ => None,
    };
    for regra in regras {
        let falha = match (regra, valor) {
            (Regra::Minimo { valor: m, .. }, _) => numero
                .zip(literal_numero(m))
                .is_some_and(|(v, m)| v < m),
            (Regra::Maximo { valor: m, .. }, _) => numero
                .zip(literal_numero(m))
                .is_some_and(|(v, m)| v > m),
            (Regra::Tamanho { min, max, .. }, Literal::String(s)) => {
                let n = s.chars().count() as i64;
                n < *min || n > *max
            }
            (Regra::UmDe { valores, .. }, Literal::String(_) | Literal::Integer(_)) => {
                !valores.contains(valor)
            }
            _ => false,
        };
        if falha {
            return Some(format!(
                "o 'padrao' {do_} não passa na regra '{}' do mesmo campo.",
                regra.nome()
            ));
        }
    }
    None
}

/// Um literal de regra num campo `decimal` (T146). O float de uma regra é
/// relido pelo seu menor texto (`0.01` dá `"0.01"`), que é o que foi escrito
/// até 15 dígitos significativos.
pub fn literal_como_decimal(l: &Literal) -> Option<titan_runtime::Decimal> {
    match l {
        Literal::Integer(n) => Some(titan_runtime::Decimal::de_inteiro(*n)),
        Literal::Float(f) => titan_runtime::Decimal::de_texto(&format!("{f}")).ok(),
        _ => None,
    }
}

fn literal_numero(l: &Literal) -> Option<f64> {
    match l {
        Literal::Integer(n) => Some(*n as f64),
        Literal::Float(f) => Some(*f),
        _ => None,
    }
}

/// `true` se as regras pedem alguma conferência em `validar()` — `padrao`
/// sozinho não pede.
pub fn valida_algo(regras: &[Regra]) -> bool {
    regras.iter().any(|r| !matches!(r, Regra::Padrao { .. }))
}

/// O `padrao` de um campo, se tem.
pub fn padrao(regras: &[Regra]) -> Option<&Literal> {
    regras.iter().find_map(|r| match r {
        Regra::Padrao { valor, .. } => Some(valor),
        _ => None,
    })
}

/// O valor tipado de um `padrao`, para preencher o campo omitido num literal
/// de record. O `T → T?` fica com quem chama (`widen_to_option`).
pub fn padrao_tipado(loc: Loc, valor: &Literal, ty: &Type) -> TypedExp {
    let b = base(ty).clone();
    let (ty, kind) = match valor {
        Literal::Nil => (Type::Nil, TypedExpKind::Nil),
        Literal::Boolean(v) => (b, TypedExpKind::Bool(*v)),
        Literal::Integer(_) | Literal::Float(_) if matches!(b, Type::Decimal) => {
            let d = literal_como_decimal(valor).expect("o 'padrao' decimal já foi conferido");
            (b, TypedExpKind::Decimal(d.to_string()))
        }
        Literal::Integer(n) if matches!(b, Type::Float) => (b, TypedExpKind::Float(*n as f64)),
        Literal::Integer(n) => (b, TypedExpKind::Integer(*n)),
        Literal::Float(f) => (b, TypedExpKind::Float(*f)),
        Literal::String(s) => (b, TypedExpKind::String(s.clone())),
    };
    TypedExp { loc, ty, kind }
}

/// Os nomes de record que um tipo alcança (dentro de array, map e
/// opcional) — para decidir se um record tem validação aninhada.
pub fn records_alcancados(ty: &Type, out: &mut Vec<String>) {
    match ty {
        Type::Record { name, .. } => out.push(name.clone()),
        Type::Array { elem } => records_alcancados(elem, out),
        Type::Option { base } => records_alcancados(base, out),
        Type::Map { values, .. } => records_alcancados(values, out),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t175_tamanho_com_a_unidade() {
        assert_eq!(bytes_do_tamanho("5 MB"), Some(5 * 1024 * 1024));
        assert_eq!(bytes_do_tamanho("512kb"), Some(512 * 1024));
        assert_eq!(bytes_do_tamanho(" 10 B "), Some(10));
        assert_eq!(bytes_do_tamanho("1 GB"), Some(1 << 30));
        for errado in ["", "5", "MB", "0 MB", "-1 MB", "1.5 MB", "5 M", "5 TB", "99999999999999999999 GB", "9999999 GB"] {
            assert_eq!(bytes_do_tamanho(errado), None, "{errado:?}");
        }
    }

    /// A lista daqui e a do servidor são a mesma: o texto de cada par está
    /// no `TIPOS` do `titan-web`, na mesma ordem.
    #[test]
    fn t175_os_tipos_sao_os_do_servidor() {
        let fonte = include_str!("../../titan-web/src/arquivo.rs");
        let inicio = fonte.find("pub const TIPOS: &[(&str, &str)] = &[").expect("a lista do titan-web");
        let lista = &fonte[inicio..inicio + fonte[inicio..].find("];").expect("o fim")];
        let do_servidor: Vec<&str> = lista.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()).collect();
        let daqui: Vec<String> = TIPOS_DE_ARQUIVO.iter().map(|(t, n)| format!("({t:?}, {n:?}),")).collect();
        assert_eq!(do_servidor, daqui);
        let tipos = |ts: &[&str]| lista_de_tipos(&ts.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(tipos(&["image/png"]), "PNG");
        assert_eq!(tipos(&["image/png", "image/jpeg", "application/pdf"]), "PNG, JPEG ou PDF");
    }
}
