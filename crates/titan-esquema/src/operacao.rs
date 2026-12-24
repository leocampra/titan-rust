//! As operações de uma migração, a inversa de cada uma e o replay.

use crate::esquema::descricao_do_tipo;
use crate::{ColunaDef, Esquema, IndiceDef, TabelaDef, TipoDb};

/// Um valor escrito na migração: o `preencher` das linhas que já existem.
/// O `decimal` vai como texto (`"32.90"`), para não passar por float.
#[derive(Clone, Debug, PartialEq)]
pub enum Fixo {
    Inteiro(i64),
    Float(f64),
    Texto(String),
    Booleano(bool),
}

/// Uma operação. Cada uma leva o que a inversa precisa: `apagar_tabela` e
/// `remover_coluna` trazem o que havia, e o `preencher` vale para o lado em
/// que a coluna passa a ser obrigatória, seja ele o de ida ou o de volta.
#[derive(Clone, Debug, PartialEq)]
pub enum Operacao {
    CriarTabela { tabela: String, colunas: Vec<ColunaDef>, chave: Vec<String> },
    ApagarTabela { tabela: String, colunas: Vec<ColunaDef>, chave: Vec<String> },
    AdicionarColuna { tabela: String, coluna: ColunaDef, preencher: Option<Fixo> },
    RemoverColuna { tabela: String, coluna: ColunaDef, preencher: Option<Fixo> },
    /// `de` e `para` têm o mesmo nome.
    MudarColuna { tabela: String, de: ColunaDef, para: ColunaDef, preencher: Option<Fixo> },
    RenomearColuna { tabela: String, de: String, para: String },
    CriarIndice { tabela: String, indice: IndiceDef },
    RemoverIndice { tabela: String, indice: IndiceDef },
}

impl Operacao {
    /// A chave da operação no arquivo.
    pub fn chave(&self) -> &'static str {
        match self {
            Operacao::CriarTabela { .. } => "criar_tabela",
            Operacao::ApagarTabela { .. } => "apagar_tabela",
            Operacao::AdicionarColuna { .. } => "adicionar_coluna",
            Operacao::RemoverColuna { .. } => "remover_coluna",
            Operacao::MudarColuna { .. } => "mudar_coluna",
            Operacao::RenomearColuna { .. } => "renomear_coluna",
            Operacao::CriarIndice { .. } => "criar_indice",
            Operacao::RemoverIndice { .. } => "remover_indice",
        }
    }

    pub fn tabela(&self) -> &str {
        match self {
            Operacao::CriarTabela { tabela, .. }
            | Operacao::ApagarTabela { tabela, .. }
            | Operacao::AdicionarColuna { tabela, .. }
            | Operacao::RemoverColuna { tabela, .. }
            | Operacao::MudarColuna { tabela, .. }
            | Operacao::RenomearColuna { tabela, .. }
            | Operacao::CriarIndice { tabela, .. }
            | Operacao::RemoverIndice { tabela, .. } => tabela,
        }
    }

    /// A operação que desfaz esta.
    pub fn inversa(&self) -> Operacao {
        match self.clone() {
            Operacao::CriarTabela { tabela, colunas, chave } => {
                Operacao::ApagarTabela { tabela, colunas, chave }
            }
            Operacao::ApagarTabela { tabela, colunas, chave } => {
                Operacao::CriarTabela { tabela, colunas, chave }
            }
            Operacao::AdicionarColuna { tabela, coluna, preencher } => {
                Operacao::RemoverColuna { tabela, coluna, preencher }
            }
            Operacao::RemoverColuna { tabela, coluna, preencher } => {
                Operacao::AdicionarColuna { tabela, coluna, preencher }
            }
            Operacao::MudarColuna { tabela, de, para, preencher } => {
                Operacao::MudarColuna { tabela, de: para, para: de, preencher }
            }
            Operacao::RenomearColuna { tabela, de, para } => {
                Operacao::RenomearColuna { tabela, de: para, para: de }
            }
            Operacao::CriarIndice { tabela, indice } => Operacao::RemoverIndice { tabela, indice },
            Operacao::RemoverIndice { tabela, indice } => Operacao::CriarIndice { tabela, indice },
        }
    }

    /// Uma linha para o `estado` e o `criar`.
    pub fn descricao(&self) -> String {
        match self {
            Operacao::CriarTabela { tabela, colunas, .. } => {
                let nomes: Vec<&str> = colunas.iter().map(|c| c.nome.as_str()).collect();
                format!("+ tabela {tabela} ({})", nomes.join(", "))
            }
            Operacao::ApagarTabela { tabela, .. } => format!("- tabela {tabela}"),
            Operacao::AdicionarColuna { tabela, coluna, .. } => {
                format!("+ coluna {tabela}.{}: {}", coluna.nome, coluna.descricao())
            }
            Operacao::RemoverColuna { tabela, coluna, .. } => {
                format!("- coluna {tabela}.{}", coluna.nome)
            }
            Operacao::MudarColuna { tabela, de, para, .. } => {
                format!("~ coluna {tabela}.{}: {} → {}", de.nome, de.descricao(), para.descricao())
            }
            Operacao::RenomearColuna { tabela, de, para } => {
                format!("~ coluna {tabela}.{de} → {para}")
            }
            Operacao::CriarIndice { tabela, indice } => format!(
                "+ índice {} em {tabela} ({}){}",
                indice.nome,
                indice.colunas.join(", "),
                if indice.unico { ", único" } else { "" }
            ),
            Operacao::RemoverIndice { indice, .. } => format!("- índice {}", indice.nome),
        }
    }

    /// Aplica a operação ao esquema, conferindo antes o que ela pede: o
    /// replay de migrações escritas (ou editadas) à mão acha aqui o erro,
    /// na compilação, e não no banco.
    pub fn aplica(&self, esquema: &mut Esquema) -> Result<(), String> {
        match self {
            Operacao::CriarTabela { tabela, colunas, chave } => {
                if esquema.tabelas.contains_key(tabela) {
                    return Err(format!("a tabela '{tabela}' já existe."));
                }
                confere_tabela(esquema, tabela, colunas, chave)?;
                esquema.tabelas.insert(
                    tabela.clone(),
                    TabelaDef {
                        nome: tabela.clone(),
                        colunas: colunas.clone(),
                        chave: chave.clone(),
                        indices: Vec::new(),
                    },
                );
            }
            Operacao::ApagarTabela { tabela, colunas, chave } => {
                let t = existe(esquema, tabela)?;
                if &t.colunas != colunas || &t.chave != chave {
                    return Err(format!(
                        "as colunas de '{tabela}' não são as que a operação traz: ela precisa \
                         delas para ser desfeita ({}).",
                        lista_de_colunas(&t.colunas)
                    ));
                }
                if !t.indices.is_empty() {
                    let nomes: Vec<&str> = t.indices.iter().map(|i| i.nome.as_str()).collect();
                    return Err(format!(
                        "'{tabela}' ainda tem os índices {}: remova-os antes (`remover_indice`).",
                        nomes.join(", ")
                    ));
                }
                let dependentes = esquema.dependentes(tabela);
                if !dependentes.is_empty() {
                    return Err(format!(
                        "{} ainda aponta para '{tabela}': tire antes a chave estrangeira.",
                        dependentes.iter().map(|d| format!("'{d}'")).collect::<Vec<_>>().join(", ")
                    ));
                }
                esquema.tabelas.remove(tabela);
            }
            Operacao::AdicionarColuna { tabela, coluna, preencher } => {
                let t = existe(esquema, tabela)?;
                if t.coluna(&coluna.nome).is_some() {
                    return Err(format!("'{tabela}' já tem a coluna '{}'.", coluna.nome));
                }
                if coluna.tipo == TipoDb::Id {
                    return Err(format!("a coluna 'id' só entra com a tabela ('{}').", coluna.nome));
                }
                confere_coluna(esquema, tabela, coluna)?;
                confere_preencher(coluna, preencher.as_ref())?;
                esquema.tabelas.get_mut(tabela).unwrap().colunas.push(coluna.clone());
            }
            Operacao::RemoverColuna { tabela, coluna, preencher } => {
                let t = existe(esquema, tabela)?;
                let atual = coluna_existe(t, &coluna.nome)?;
                if atual != coluna {
                    return Err(diverge(tabela, atual, coluna));
                }
                if coluna.tipo == TipoDb::Id || t.chave.contains(&coluna.nome) {
                    return Err(format!("a coluna '{}' é a chave de '{tabela}' e não sai.", coluna.nome));
                }
                if let Some(i) = t.indices.iter().find(|i| i.colunas.contains(&coluna.nome)) {
                    return Err(format!(
                        "o índice '{}' usa a coluna '{}': remova-o antes (`remover_indice`).",
                        i.nome, coluna.nome
                    ));
                }
                confere_preencher(coluna, preencher.as_ref())?;
                let t = esquema.tabelas.get_mut(tabela).unwrap();
                t.colunas.retain(|c| c.nome != coluna.nome);
            }
            Operacao::MudarColuna { tabela, de, para, preencher } => {
                let t = existe(esquema, tabela)?;
                if de.nome != para.nome {
                    return Err(format!(
                        "`de` e `para` de 'mudar_coluna' são a mesma coluna ('{}'): para mudar o \
                         nome, use `renomear_coluna`.",
                        de.nome
                    ));
                }
                let atual = coluna_existe(t, &de.nome)?;
                if atual != de {
                    return Err(diverge(tabela, atual, de));
                }
                if de == para {
                    return Err(format!("'mudar_coluna' de '{}' não muda nada.", de.nome));
                }
                if t.chave.contains(&de.nome) {
                    return Err(format!("a coluna '{}' é a chave de '{tabela}' e não muda.", de.nome));
                }
                pode_mudar(&de.nome, de.tipo, para.tipo)?;
                confere_coluna(esquema, tabela, para)?;
                if let Some(i) = t.indices.iter().find(|i| i.colunas.contains(&de.nome)) {
                    confere_indexavel(&i.nome, para)?;
                }
                // O `preencher` vale para o lado em que a coluna fica
                // obrigatória: o de ida ou o de volta.
                let alvo = if de.nulo { para } else { de };
                confere_preencher(alvo, preencher.as_ref())?;
                let t = esquema.tabelas.get_mut(tabela).unwrap();
                let c = t.colunas.iter_mut().find(|c| c.nome == de.nome).unwrap();
                *c = para.clone();
            }
            Operacao::RenomearColuna { tabela, de, para } => {
                let t = existe(esquema, tabela)?;
                let atual = coluna_existe(t, de)?;
                if t.coluna(para).is_some() {
                    return Err(format!("'{tabela}' já tem a coluna '{para}'."));
                }
                confere_nome(para)?;
                if atual.tipo == TipoDb::Id || t.chave.contains(de) {
                    return Err(format!("a coluna '{de}' é a chave de '{tabela}' e não muda de nome."));
                }
                if atual.referencia.is_some() {
                    return Err(format!(
                        "'{de}' é uma chave estrangeira: renomeá-la não é automático. Remova-a e \
                         adicione a nova."
                    ));
                }
                let t = esquema.tabelas.get_mut(tabela).unwrap();
                t.colunas.iter_mut().find(|c| &c.nome == de).unwrap().nome = para.clone();
                for i in &mut t.indices {
                    for c in &mut i.colunas {
                        if c == de {
                            *c = para.clone();
                        }
                    }
                }
            }
            Operacao::CriarIndice { tabela, indice } => {
                let t = existe(esquema, tabela)?;
                confere_nome(&indice.nome)?;
                if let Some(outra) =
                    esquema.tabelas.values().find(|t| t.indice(&indice.nome).is_some())
                {
                    return Err(format!("o índice '{}' já existe (em '{}').", indice.nome, outra.nome));
                }
                if indice.colunas.is_empty() {
                    return Err(format!("o índice '{}' precisa de ao menos uma coluna.", indice.nome));
                }
                for c in &indice.colunas {
                    let coluna = coluna_existe(t, c)?;
                    confere_indexavel(&indice.nome, coluna)?;
                }
                esquema.tabelas.get_mut(tabela).unwrap().indices.push(indice.clone());
            }
            Operacao::RemoverIndice { tabela, indice } => {
                let t = existe(esquema, tabela)?;
                let Some(atual) = t.indice(&indice.nome) else {
                    return Err(format!("'{tabela}' não tem o índice '{}'.", indice.nome));
                };
                if atual != indice {
                    return Err(format!(
                        "o índice '{}' é ({}){}, e a operação diz ({}){}.",
                        indice.nome,
                        atual.colunas.join(", "),
                        if atual.unico { ", único" } else { "" },
                        indice.colunas.join(", "),
                        if indice.unico { ", único" } else { "" }
                    ));
                }
                esquema.tabelas.get_mut(tabela).unwrap().indices.retain(|i| i.nome != indice.nome);
            }
        }
        Ok(())
    }
}

/// O estado depois das migrações, desde o vazio. Cada uma é o nome (para as
/// mensagens) e as operações.
pub fn replay<'a>(
    migracoes: impl IntoIterator<Item = (&'a str, &'a [Operacao])>,
) -> Result<Esquema, String> {
    let mut esquema = Esquema::default();
    for (nome, ops) in migracoes {
        for (i, op) in ops.iter().enumerate() {
            op.aplica(&mut esquema)
                .map_err(|e| format!("{nome}, operação {} (`{}`): {e}", i + 1, op.chave()))?;
        }
    }
    Ok(esquema)
}

/// Mudar o tipo de uma coluna com dados só vale quando os três bancos
/// convertem do mesmo jeito: entre inteiro, decimal e float (menos de float
/// para os outros, cujo arredondamento muda de um banco para outro), e
/// entre texto e enum.
pub(crate) fn pode_mudar(coluna: &str, de: TipoDb, para: TipoDb) -> Result<(), String> {
    use TipoDb::*;
    let ok = match (de, para) {
        _ if de == para => true,
        (Inteiro | Decimal { .. }, Inteiro | Decimal { .. } | Float) => true,
        (Texto { .. } | Enum, Texto { .. } | Enum) => true,
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "mudar '{coluna}' de {} para {} não é automático: crie uma coluna nova e copie os \
             valores no código.",
            descricao_do_tipo(de),
            descricao_do_tipo(para)
        ))
    }
}

fn existe<'a>(esquema: &'a Esquema, tabela: &str) -> Result<&'a TabelaDef, String> {
    esquema.tabela(tabela).ok_or_else(|| format!("a tabela '{tabela}' não existe."))
}

fn coluna_existe<'a>(t: &'a TabelaDef, coluna: &str) -> Result<&'a ColunaDef, String> {
    t.coluna(coluna).ok_or_else(|| format!("'{}' não tem a coluna '{coluna}'.", t.nome))
}

fn diverge(tabela: &str, atual: &ColunaDef, escrita: &ColunaDef) -> String {
    format!(
        "a coluna '{}' de '{tabela}' é {}, e a operação diz {}.",
        atual.nome,
        atual.descricao(),
        escrita.descricao()
    )
}

fn lista_de_colunas(colunas: &[ColunaDef]) -> String {
    colunas.iter().map(|c| format!("{}: {}", c.nome, c.descricao())).collect::<Vec<_>>().join(", ")
}

/// Um nome de tabela, coluna ou índice: letras minúsculas, dígitos e `_`,
/// começando por letra. É o que o `modelo` gera, e o que a migração escrita
/// à mão também precisa seguir.
pub(crate) fn confere_nome(nome: &str) -> Result<(), String> {
    let mut chars = nome.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && nome.len() <= 63;
    if ok {
        Ok(())
    } else {
        Err(format!(
            "'{nome}' não serve de nome no banco: use letras minúsculas sem acento, dígitos e \
             '_', começando por letra, até 63."
        ))
    }
}

fn confere_tabela(
    esquema: &Esquema,
    tabela: &str,
    colunas: &[ColunaDef],
    chave: &[String],
) -> Result<(), String> {
    confere_nome(tabela)?;
    if colunas.is_empty() {
        return Err(format!("a tabela '{tabela}' precisa de colunas."));
    }
    for (i, c) in colunas.iter().enumerate() {
        if colunas[..i].iter().any(|o| o.nome == c.nome) {
            return Err(format!("a coluna '{}' aparece duas vezes em '{tabela}'.", c.nome));
        }
        if c.tipo == TipoDb::Id && (i > 0 || !chave.is_empty() || c.nome != "id" || c.nulo) {
            return Err(format!(
                "em '{tabela}', a coluna do tipo id é a primeira, se chama 'id', não é opcional, \
                 e a tabela com `chave` não a tem."
            ));
        }
        confere_coluna_em(esquema, tabela, Some(tabela), c)?;
    }
    if chave.is_empty() {
        if colunas[0].tipo != TipoDb::Id {
            return Err(format!(
                "a tabela '{tabela}' começa pela coluna 'id' (tipo id), ou diz a `chave`."
            ));
        }
    } else {
        for k in chave {
            let Some(c) = colunas.iter().find(|c| &c.nome == k) else {
                return Err(format!("a chave de '{tabela}' cita '{k}', que não é coluna dela."));
            };
            if c.nulo {
                return Err(format!("a coluna '{k}' é da chave de '{tabela}' e não pode ser opcional."));
            }
        }
    }
    Ok(())
}

fn confere_coluna(esquema: &Esquema, tabela: &str, c: &ColunaDef) -> Result<(), String> {
    confere_coluna_em(esquema, tabela, None, c)
}

/// `nova`: a tabela que está sendo criada, à qual a coluna pode apontar.
fn confere_coluna_em(
    esquema: &Esquema,
    tabela: &str,
    nova: Option<&str>,
    c: &ColunaDef,
) -> Result<(), String> {
    confere_nome(&c.nome)?;
    if let TipoDb::Decimal { casas } = c.tipo
        && casas > 18
    {
        return Err(format!("'{}': de 0 a 18 casas.", c.nome));
    }
    if let TipoDb::Texto { maximo: Some(0) } = c.tipo {
        return Err(format!("'{}': o máximo de um texto é ao menos 1.", c.nome));
    }
    if let Some(r) = &c.referencia {
        if c.tipo != TipoDb::Inteiro {
            return Err(format!(
                "'{}' aponta para '{r}', e a chave estrangeira é inteiro, não {}.",
                c.nome,
                descricao_do_tipo(c.tipo)
            ));
        }
        if Some(r.as_str()) != nova && r != tabela && !esquema.tabelas.contains_key(r) {
            return Err(format!(
                "'{}' de '{tabela}' aponta para '{r}', que não existe: crie '{r}' antes.",
                c.nome
            ));
        }
        if let Some(alvo) = esquema.tabela(r)
            && !alvo.chave.is_empty()
        {
            return Err(format!("'{}' aponta para '{r}', que não tem a coluna 'id'.", c.nome));
        }
    }
    Ok(())
}

/// O MySQL não indexa texto sem tamanho, e um índice de `VARCHAR` cabe em
/// 3072 bytes (768 caracteres de 4 bytes).
fn confere_indexavel(indice: &str, c: &ColunaDef) -> Result<(), String> {
    match c.tipo {
        TipoDb::Texto { maximo: None } => Err(format!(
            "o índice '{indice}' usa '{}', um texto sem tamanho: dê um `tamanho a..b` ao campo \
             (até 768).",
            c.nome
        )),
        TipoDb::Texto { maximo: Some(n) } if n > 768 => Err(format!(
            "o índice '{indice}' usa '{}', um texto de até {n}: num índice, o texto vai até 768.",
            c.nome
        )),
        _ => Ok(()),
    }
}

/// O `preencher` combina com a coluna. Sem ele, a coluna obrigatória só
/// entra (ou muda) numa tabela vazia, e isso é decisão de quem escreveu.
pub(crate) fn confere_preencher(c: &ColunaDef, fixo: Option<&Fixo>) -> Result<(), String> {
    let Some(fixo) = fixo else { return Ok(()) };
    let nome = &c.nome;
    let erro = |o_que: &str| {
        Err(format!(
            "o `preencher` de '{nome}' {o_que}, e a coluna é {}.",
            descricao_do_tipo(c.tipo)
        ))
    };
    if c.referencia.is_some() {
        return Err(format!(
            "'{nome}' é uma chave estrangeira: não há valor fixo que sirva de `preencher`."
        ));
    }
    match (fixo, c.tipo) {
        (Fixo::Inteiro(_), TipoDb::Inteiro | TipoDb::Float) => Ok(()),
        (Fixo::Inteiro(n), TipoDb::Decimal { casas }) => {
            decimal_escalado(&n.to_string(), casas).map(|_| ())
        }
        (Fixo::Float(x), TipoDb::Float) if x.is_finite() => Ok(()),
        (Fixo::Texto(s), TipoDb::Decimal { casas }) => decimal_escalado(s, casas).map(|_| ()),
        (Fixo::Texto(s), TipoDb::Texto { maximo }) => match maximo {
            Some(n) if s.chars().count() > n as usize => erro(&format!("tem mais de {n} caracteres")),
            _ => Ok(()),
        },
        (Fixo::Texto(s), TipoDb::Enum) if !s.is_empty() => Ok(()),
        (Fixo::Texto(s), TipoDb::Data) if data_valida(s) => Ok(()),
        (Fixo::Texto(_), TipoDb::Data) => erro("não é uma data AAAA-MM-DD"),
        (Fixo::Booleano(_), TipoDb::Booleano) => Ok(()),
        (Fixo::Inteiro(_), _) => erro("é um inteiro"),
        (Fixo::Float(_), _) => erro("é um número com ponto (o decimal vai como texto, \"32.90\")"),
        (Fixo::Texto(_), _) => erro("é um texto"),
        (Fixo::Booleano(_), _) => erro("é um booleano"),
    }
}

/// `"32.90"` com 2 casas → 3290; `"5"` → 500. Mais casas do que a coluna é
/// erro: o banco arredondaria calado.
pub(crate) fn decimal_escalado(texto: &str, casas: u32) -> Result<i128, String> {
    let (negativo, resto) = match texto.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, texto),
    };
    let (inteira, fracao) = resto.split_once('.').unwrap_or((resto, ""));
    let digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digitos(inteira) || (resto.contains('.') && !digitos(fracao)) || inteira.len() > 26 {
        return Err(format!("'{texto}' não é um decimal (como \"32.90\")."));
    }
    if fracao.len() > casas as usize {
        return Err(format!("'{texto}' tem mais de {casas} casas."));
    }
    let mut n: i128 = inteira.parse().unwrap();
    for i in 0..casas as usize {
        let d = fracao.as_bytes().get(i).map_or(0, |b| i128::from(b - b'0'));
        n = n * 10 + d;
    }
    Ok(if negativo { -n } else { n })
}

fn data_valida(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().ok();
    let (Some(a), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let bissexto = a % 4 == 0 && (a % 100 != 0 || a % 400 == 0);
    let dias = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto => 29,
        2 => 28,
        _ => return false,
    };
    a >= 1 && (1..=dias).contains(&d)
}
