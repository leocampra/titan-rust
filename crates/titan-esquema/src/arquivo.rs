//! O arquivo de uma migração: `migracoes/NNNN_nome.toml`.
//!
//! ```toml
//! [[operacao]]
//! criar_tabela = "categoria"
//! colunas = [
//!     { nome = "id", tipo = "id" },
//!     { nome = "nome", tipo = "texto", maximo = 60 },
//! ]
//!
//! [[operacao]]
//! criar_indice = "uq_categoria_nome"
//! tabela = "categoria"
//! colunas = ["nome"]
//! unico = true
//! ```
//!
//! A chave da operação diz o que ela é e o nome do que ela toca. Lido com o
//! `toml` sem `serde`, como o `titan.toml`.

use toml::de::{DeArray, DeTable, DeValue};

use crate::{ColunaDef, Fixo, IndiceDef, Operacao, TipoDb};

const OPERACOES: [&str; 8] = [
    "criar_tabela",
    "apagar_tabela",
    "adicionar_coluna",
    "remover_coluna",
    "mudar_coluna",
    "renomear_coluna",
    "criar_indice",
    "remover_indice",
];

/// As operações de uma migração, na ordem do arquivo.
pub fn le_migracao(texto: &str) -> Result<Vec<Operacao>, String> {
    let documento = DeTable::parse(texto).map_err(|e| {
        let linha = e.span().map(|s| format!("linha {}: ", linha_de(texto, s.start)));
        format!(
            "{}TOML malformado: {}",
            linha.unwrap_or_default(),
            e.to_string().lines().next().unwrap_or("").trim_start_matches("TOML parse error ")
        )
    })?;
    let documento = documento.get_ref();
    for (chave, _) in documento.iter() {
        if chave.get_ref() != "operacao" {
            return Err(format!(
                "linha {}: chave desconhecida '{}': a migração é uma lista de `[[operacao]]`.",
                linha_de(texto, chave.span().start),
                chave.get_ref()
            ));
        }
    }
    let Some(lista) = documento.get("operacao") else {
        return Err("a migração não tem nenhuma `[[operacao]]`.".into());
    };
    let Some(lista) = lista.get_ref().as_array() else {
        return Err(format!(
            "linha {}: `operacao` é uma lista de tabelas: escreva `[[operacao]]`.",
            linha_de(texto, lista.span().start)
        ));
    };
    let mut ops = Vec::new();
    for (i, item) in lista.iter().enumerate() {
        let linha = linha_de(texto, item.span().start);
        let contexto = |e: String| format!("operação {} (linha {linha}): {e}", i + 1);
        let tabela = item
            .get_ref()
            .as_table()
            .ok_or_else(|| contexto("uma operação é uma tabela, `[[operacao]]`.".into()))?;
        ops.push(operacao(tabela).map_err(contexto)?);
    }
    Ok(ops)
}

fn operacao(t: &DeTable<'_>) -> Result<Operacao, String> {
    let presentes: Vec<&str> = OPERACOES.into_iter().filter(|k| t.get(*k).is_some()).collect();
    let tipo = match presentes.as_slice() {
        [um] => *um,
        [] => {
            return Err(format!(
                "diga o que a operação faz, com uma destas chaves: {}.",
                OPERACOES.join(", ")
            ));
        }
        varios => return Err(format!("uma operação faz uma coisa só, e esta tem {}.", varios.join(" e "))),
    };
    let nome = texto(t, tipo)?;
    let permitidas: &[&str] = match tipo {
        "criar_tabela" | "apagar_tabela" => &["colunas", "chave"],
        "adicionar_coluna" | "remover_coluna" => {
            &["tabela", "tipo", "maximo", "casas", "nulo", "referencia", "preencher"]
        }
        "mudar_coluna" => &["tabela", "de", "para", "preencher"],
        "renomear_coluna" => &["tabela", "para"],
        _ => &["tabela", "colunas", "unico"],
    };
    confere_chaves(t, tipo, permitidas)?;
    let tabela = || texto(t, "tabela");
    let preencher = || t.get("preencher").map(|v| fixo(v.get_ref())).transpose();
    Ok(match tipo {
        "criar_tabela" | "apagar_tabela" => {
            let mut colunas = Vec::new();
            for item in lista(t, "colunas")?.iter() {
                let c = item
                    .get_ref()
                    .as_table()
                    .ok_or("cada coluna é uma tabela, como `{ nome = \"id\", tipo = \"id\" }`.")?;
                confere_chaves(c, "a coluna", &["nome", "tipo", "maximo", "casas", "nulo", "referencia"])?;
                colunas.push(coluna(c, &texto(c, "nome")?)?);
            }
            let chave = match t.get("chave") {
                Some(_) => textos(lista(t, "chave")?, "chave")?,
                None => Vec::new(),
            };
            if tipo == "criar_tabela" {
                Operacao::CriarTabela { tabela: nome, colunas, chave }
            } else {
                Operacao::ApagarTabela { tabela: nome, colunas, chave }
            }
        }
        "adicionar_coluna" | "remover_coluna" => {
            let coluna = coluna(t, &nome)?;
            if tipo == "adicionar_coluna" {
                Operacao::AdicionarColuna { tabela: tabela()?, coluna, preencher: preencher()? }
            } else {
                Operacao::RemoverColuna { tabela: tabela()?, coluna, preencher: preencher()? }
            }
        }
        "mudar_coluna" => {
            let lado = |k: &str| -> Result<ColunaDef, String> {
                let v = t.get(k).ok_or(format!("falta `{k}`, a coluna {}.", if k == "de" { "como está" } else { "como fica" }))?;
                let c = v.get_ref().as_table().ok_or(format!(
                    "`{k}` é uma tabela, como `{{ tipo = \"decimal\", casas = 2 }}`."
                ))?;
                confere_chaves(c, k, &["tipo", "maximo", "casas", "nulo", "referencia"])?;
                coluna(c, &nome)
            };
            Operacao::MudarColuna { tabela: tabela()?, de: lado("de")?, para: lado("para")?, preencher: preencher()? }
        }
        "renomear_coluna" => Operacao::RenomearColuna { tabela: tabela()?, de: nome, para: texto(t, "para")? },
        _ => {
            let unico = match t.get("unico") {
                Some(v) => v.get_ref().as_bool().ok_or("`unico` é true ou false.")?,
                None => false,
            };
            let indice = IndiceDef { nome, colunas: textos(lista(t, "colunas")?, "colunas")?, unico };
            if tipo == "criar_indice" {
                Operacao::CriarIndice { tabela: tabela()?, indice }
            } else {
                Operacao::RemoverIndice { tabela: tabela()?, indice }
            }
        }
    })
}

fn coluna(t: &DeTable<'_>, nome: &str) -> Result<ColunaDef, String> {
    let tipo_nome = texto(t, "tipo")?;
    let inteiro = |k: &str| -> Result<Option<u32>, String> {
        match t.get(k) {
            None => Ok(None),
            Some(v) => match v.get_ref() {
                DeValue::Integer(n) => u32::from_str_radix(n.as_str(), n.radix())
                    .map(Some)
                    .map_err(|_| format!("`{k}` de '{nome}' é um inteiro positivo.")),
                _ => Err(format!("`{k}` de '{nome}' é um inteiro.")),
            },
        }
    };
    let maximo = inteiro("maximo")?;
    let casas = inteiro("casas")?;
    let tipo = match tipo_nome.as_str() {
        "id" => TipoDb::Id,
        "inteiro" => TipoDb::Inteiro,
        "float" => TipoDb::Float,
        "decimal" => TipoDb::Decimal {
            casas: casas.ok_or(format!("'{nome}' é decimal: diga as `casas`."))?,
        },
        "texto" => TipoDb::Texto { maximo },
        "booleano" => TipoDb::Booleano,
        "data" => TipoDb::Data,
        "data_hora" => TipoDb::DataHora,
        "enum" => TipoDb::Enum,
        outro => {
            return Err(format!(
                "'{outro}' não é tipo de coluna: id, inteiro, float, decimal, texto, booleano, \
                 data, data_hora ou enum."
            ));
        }
    };
    if maximo.is_some() && !matches!(tipo, TipoDb::Texto { .. }) {
        return Err(format!("`maximo` vale para texto, e '{nome}' é {tipo_nome}."));
    }
    if casas.is_some() && !matches!(tipo, TipoDb::Decimal { .. }) {
        return Err(format!("`casas` vale para decimal, e '{nome}' é {tipo_nome}."));
    }
    let nulo = match t.get("nulo") {
        Some(v) => v.get_ref().as_bool().ok_or(format!("`nulo` de '{nome}' é true ou false."))?,
        None => false,
    };
    let referencia = match t.get("referencia") {
        Some(_) => Some(texto(t, "referencia")?),
        None => None,
    };
    Ok(ColunaDef { nome: nome.to_string(), tipo, nulo, referencia })
}

fn confere_chaves(t: &DeTable<'_>, onde: &str, permitidas: &[&str]) -> Result<(), String> {
    for (chave, _) in t.iter() {
        let k = chave.get_ref().as_ref();
        if k != onde && !permitidas.contains(&k) {
            return Err(format!("`{k}` não vale em `{onde}`: as chaves são {}.", permitidas.join(", ")));
        }
    }
    Ok(())
}

fn texto(t: &DeTable<'_>, chave: &str) -> Result<String, String> {
    let v = t.get(chave).ok_or(format!("falta `{chave}`."))?;
    match v.get_ref().as_str() {
        Some(s) if !s.is_empty() => Ok(s.to_string()),
        Some(_) => Err(format!("`{chave}` não pode ser vazio.")),
        None => Err(format!("`{chave}` é um texto.")),
    }
}

fn lista<'a>(t: &'a DeTable<'_>, chave: &str) -> Result<&'a DeArray<'a>, String> {
    let v = t.get(chave).ok_or(format!("falta `{chave}`."))?;
    v.get_ref().as_array().ok_or(format!("`{chave}` é uma lista."))
}

fn textos(lista: &DeArray<'_>, chave: &str) -> Result<Vec<String>, String> {
    lista
        .iter()
        .map(|v| v.get_ref().as_str().map(str::to_string).ok_or(format!("`{chave}` é uma lista de textos.")))
        .collect()
}

fn fixo(v: &DeValue<'_>) -> Result<Fixo, String> {
    match v {
        DeValue::Integer(n) => i64::from_str_radix(n.as_str(), n.radix())
            .map(Fixo::Inteiro)
            .map_err(|_| "`preencher` não cabe num inteiro de 64 bits.".to_string()),
        DeValue::Float(x) => x
            .as_str()
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .map(Fixo::Float)
            .ok_or("`preencher` é um número finito.".to_string()),
        DeValue::String(s) => Ok(Fixo::Texto(s.to_string())),
        DeValue::Boolean(b) => Ok(Fixo::Booleano(*b)),
        _ => Err("`preencher` é um inteiro, um número com ponto, um texto ou um booleano.".into()),
    }
}

fn linha_de(texto: &str, posicao: usize) -> usize {
    texto[..posicao.min(texto.len())].bytes().filter(|&b| b == b'\n').count() + 1
}

/// O texto do arquivo, com um cabeçalho que diz o que fazer com ele.
pub fn escreve_migracao(nome: &str, ops: &[Operacao]) -> String {
    let mut s = format!(
        "# Migração {nome}, gerada por `titan migracao criar`.\n\
         # `aplicar` roda as operações de cima para baixo; `reverter` desfaz de\n\
         # baixo para cima, pela inversa de cada uma.\n"
    );
    for op in ops {
        s.push_str("\n[[operacao]]\n");
        s.push_str(&format!("{} = {}\n", op.chave(), cadeia(op_nome(op))));
        match op {
            Operacao::CriarTabela { colunas, chave, .. } | Operacao::ApagarTabela { colunas, chave, .. } => {
                s.push_str("colunas = [\n");
                for c in colunas {
                    s.push_str(&format!("    {{ nome = {}, {} }},\n", cadeia(&c.nome), atributos(c)));
                }
                s.push_str("]\n");
                if !chave.is_empty() {
                    s.push_str(&format!("chave = {}\n", lista_de_textos(chave)));
                }
            }
            Operacao::AdicionarColuna { tabela, coluna, preencher }
            | Operacao::RemoverColuna { tabela, coluna, preencher } => {
                s.push_str(&format!("tabela = {}\n", cadeia(tabela)));
                for atributo in atributos(coluna).split(", ") {
                    s.push_str(atributo);
                    s.push('\n');
                }
                escreve_preencher(&mut s, preencher.as_ref());
            }
            Operacao::MudarColuna { tabela, de, para, preencher } => {
                s.push_str(&format!("tabela = {}\n", cadeia(tabela)));
                s.push_str(&format!("de = {{ {} }}\n", atributos(de)));
                s.push_str(&format!("para = {{ {} }}\n", atributos(para)));
                escreve_preencher(&mut s, preencher.as_ref());
            }
            Operacao::RenomearColuna { tabela, para, .. } => {
                s.push_str(&format!("tabela = {}\npara = {}\n", cadeia(tabela), cadeia(para)));
            }
            Operacao::CriarIndice { tabela, indice } | Operacao::RemoverIndice { tabela, indice } => {
                s.push_str(&format!("tabela = {}\n", cadeia(tabela)));
                s.push_str(&format!("colunas = {}\n", lista_de_textos(&indice.colunas)));
                if indice.unico {
                    s.push_str("unico = true\n");
                }
            }
        }
    }
    s
}

fn op_nome(op: &Operacao) -> &str {
    match op {
        Operacao::CriarTabela { tabela, .. } | Operacao::ApagarTabela { tabela, .. } => tabela,
        Operacao::AdicionarColuna { coluna, .. } | Operacao::RemoverColuna { coluna, .. } => &coluna.nome,
        Operacao::MudarColuna { de, .. } => &de.nome,
        Operacao::RenomearColuna { de, .. } => de,
        Operacao::CriarIndice { indice, .. } | Operacao::RemoverIndice { indice, .. } => &indice.nome,
    }
}

/// `tipo = "texto", maximo = 60, nulo = true`: os atributos de uma coluna,
/// sem o nome.
fn atributos(c: &ColunaDef) -> String {
    let (tipo, extra) = match c.tipo {
        TipoDb::Id => ("id", None),
        TipoDb::Inteiro => ("inteiro", None),
        TipoDb::Float => ("float", None),
        TipoDb::Decimal { casas } => ("decimal", Some(format!("casas = {casas}"))),
        TipoDb::Texto { maximo } => ("texto", maximo.map(|n| format!("maximo = {n}"))),
        TipoDb::Booleano => ("booleano", None),
        TipoDb::Data => ("data", None),
        TipoDb::DataHora => ("data_hora", None),
        TipoDb::Enum => ("enum", None),
    };
    let mut partes = vec![format!("tipo = \"{tipo}\"")];
    partes.extend(extra);
    if c.nulo {
        partes.push("nulo = true".into());
    }
    if let Some(r) = &c.referencia {
        partes.push(format!("referencia = {}", cadeia(r)));
    }
    partes.join(", ")
}

fn escreve_preencher(s: &mut String, fixo: Option<&Fixo>) {
    let Some(fixo) = fixo else { return };
    let valor = match fixo {
        Fixo::Inteiro(n) => n.to_string(),
        Fixo::Float(x) => {
            let t = format!("{x:?}");
            if t.contains(['.', 'e', 'E']) { t } else { format!("{t}.0") }
        }
        Fixo::Texto(t) => cadeia(t),
        Fixo::Booleano(b) => b.to_string(),
    };
    s.push_str(&format!("preencher = {valor}\n"));
}

fn lista_de_textos(xs: &[String]) -> String {
    format!("[{}]", xs.iter().map(|x| cadeia(x)).collect::<Vec<_>>().join(", "))
}

/// Uma string básica do TOML.
fn cadeia(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len() + 2);
    s.push('"');
    for c in texto.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            c if c.is_control() => s.push_str(&format!("\\u{:04X}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}
