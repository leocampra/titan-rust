//! O DDL de cada banco, operação por operação.
//!
//! O SQL de uma operação depende do estado antes dela: no SQLite, o que o
//! `ALTER TABLE` não faz recria a tabela inteira, e a nova tabela vem do
//! estado depois da operação. Quem roda os comandos (o `titan-db`) cuida da
//! transação, e no SQLite também do `PRAGMA foreign_keys = OFF`, que o
//! roteiro de recriação pede e que não vale dentro de uma transação.

use crate::esquema::nome_de_restricao;
use crate::operacao::decimal_escalado;
use crate::{ColunaDef, Dialeto, Esquema, Fixo, IndiceDef, Operacao, TabelaDef, TipoDb};

/// Os comandos da operação, na ordem, sem `;`.
pub fn sql(op: &Operacao, antes: &Esquema, d: Dialeto) -> Result<Vec<String>, String> {
    let mut depois = antes.clone();
    op.aplica(&mut depois)?;
    let q = |n: &str| d.cita(n);
    let mut s = Vec::new();
    match op {
        Operacao::CriarTabela { tabela, .. } => {
            s.extend(cria_tabela(&depois.tabelas[tabela], tabela, d));
            s.extend(indices_das_chaves(&depois.tabelas[tabela], d));
        }
        Operacao::ApagarTabela { tabela, .. } => s.push(format!("DROP TABLE {}", q(tabela))),
        Operacao::AdicionarColuna { tabela, coluna, preencher } => {
            let t = q(tabela);
            let c = q(&coluna.nome);
            let tipo = d.tipo_sql(coluna.tipo);
            if d == Dialeto::Sqlite {
                if coluna.nulo && coluna.referencia.is_none() {
                    s.push(format!("ALTER TABLE {t} ADD COLUMN {c} {tipo}"));
                    if let Some(p) = preencher {
                        s.push(format!("UPDATE {t} SET {c} = {}", literal(p, coluna.tipo, d)));
                    }
                } else {
                    let valor = preencher.as_ref().map(|p| literal(p, coluna.tipo, d));
                    s.extend(recria(&antes.tabelas[tabela], &depois.tabelas[tabela], d, |nova| {
                        if nova.nome == coluna.nome {
                            valor.clone().unwrap_or_else(|| "NULL".into())
                        } else {
                            q(&nova.nome)
                        }
                    }));
                }
            } else {
                let nulo = if d == Dialeto::Mysql { " NULL" } else { "" };
                s.push(format!("ALTER TABLE {t} ADD COLUMN {c} {tipo}{nulo}"));
                if let Some(p) = preencher {
                    s.push(format!("UPDATE {t} SET {c} = {}", literal(p, coluna.tipo, d)));
                }
                if !coluna.nulo {
                    s.push(obrigatoria(tabela, coluna, d));
                }
                if let Some(r) = &coluna.referencia {
                    s.extend(poe_chave(tabela, &coluna.nome, r, d));
                }
            }
        }
        Operacao::RemoverColuna { tabela, coluna, .. } => match d {
            // O Postgres tira junto a chave estrangeira e o índice dela.
            Dialeto::Postgres => {
                s.push(format!("ALTER TABLE {} DROP COLUMN {}", q(tabela), q(&coluna.nome)))
            }
            Dialeto::Mysql => {
                if coluna.referencia.is_some() {
                    let fk = nome_de_restricao("fk", tabela, &coluna.nome);
                    s.push(format!("ALTER TABLE {} DROP FOREIGN KEY {}", q(tabela), q(&fk)));
                }
                s.push(format!("ALTER TABLE {} DROP COLUMN {}", q(tabela), q(&coluna.nome)));
            }
            Dialeto::Sqlite => {
                s.extend(recria(&antes.tabelas[tabela], &depois.tabelas[tabela], d, |c| q(&c.nome)))
            }
        },
        Operacao::MudarColuna { tabela, de, para, preencher } => {
            let t = q(tabela);
            let c = q(&de.nome);
            let enche = preencher.as_ref().filter(|_| de.nulo && !para.nulo);
            match d {
                // No SQLite, o texto não tem tamanho e o enum é texto: mudar
                // só isso não muda o que a tabela guarda.
                Dialeto::Sqlite
                    if de.nulo == para.nulo
                        && de.referencia == para.referencia
                        && d.tipo_sql(de.tipo) == d.tipo_sql(para.tipo)
                        && converte_sqlite(&c, de.tipo, para.tipo) == c => {}
                Dialeto::Sqlite => {
                    let valor = enche.map(|p| literal(p, para.tipo, d));
                    s.extend(recria(&antes.tabelas[tabela], &depois.tabelas[tabela], d, |nova| {
                        if nova.nome != para.nome {
                            return q(&nova.nome);
                        }
                        let e = converte_sqlite(&c, de.tipo, para.tipo);
                        match &valor {
                            Some(v) => format!("COALESCE({e}, {v})"),
                            None => e,
                        }
                    }));
                }
                Dialeto::Postgres => {
                    let troca_chave = de.referencia != para.referencia;
                    if troca_chave && de.referencia.is_some() {
                        s.extend(tira_chave(tabela, &de.nome, d));
                    }
                    if de.tipo != para.tipo {
                        s.push(format!(
                            "ALTER TABLE {t} ALTER COLUMN {c} TYPE {} USING CAST({c} AS {})",
                            d.tipo_sql(para.tipo),
                            tipo_do_cast(para.tipo)
                        ));
                    }
                    if let Some(p) = enche {
                        s.push(format!("UPDATE {t} SET {c} = {} WHERE {c} IS NULL", literal(p, para.tipo, d)));
                    }
                    if de.nulo != para.nulo {
                        let muda = if para.nulo { "DROP NOT NULL" } else { "SET NOT NULL" };
                        s.push(format!("ALTER TABLE {t} ALTER COLUMN {c} {muda}"));
                    }
                    if let (true, Some(r)) = (troca_chave, &para.referencia) {
                        s.extend(poe_chave(tabela, &para.nome, r, d));
                    }
                }
                Dialeto::Mysql => {
                    // O MySQL não muda a coluna de uma chave estrangeira: a
                    // chave sai antes e volta depois.
                    let modifica = de.tipo != para.tipo || de.nulo != para.nulo;
                    let tira = de.referencia.is_some() && (modifica || de.referencia != para.referencia);
                    if tira {
                        s.extend(tira_chave(tabela, &de.nome, d));
                    }
                    // Arredonda antes, para o `MODIFY` não truncar.
                    let casas_depois = match para.tipo {
                        TipoDb::Decimal { casas } => Some(casas),
                        TipoDb::Inteiro => Some(0),
                        _ => None,
                    };
                    if let (TipoDb::Decimal { casas: a }, Some(b)) = (de.tipo, casas_depois)
                        && b < a
                    {
                        s.push(format!("UPDATE {t} SET {c} = ROUND({c}, {b})"));
                    }
                    if let Some(p) = enche {
                        s.push(format!("UPDATE {t} SET {c} = {} WHERE {c} IS NULL", literal(p, para.tipo, d)));
                    }
                    if modifica {
                        let nulo = if para.nulo { "NULL" } else { "NOT NULL" };
                        s.push(format!("ALTER TABLE {t} MODIFY COLUMN {c} {} {nulo}", d.tipo_sql(para.tipo)));
                    }
                    if let Some(r) = &para.referencia
                        && (tira || de.referencia != para.referencia)
                    {
                        s.extend(poe_chave(tabela, &para.nome, r, d));
                    }
                }
            }
        }
        Operacao::RenomearColuna { tabela, de, para } => {
            s.push(format!("ALTER TABLE {} RENAME COLUMN {} TO {}", q(tabela), q(de), q(para)))
        }
        Operacao::CriarIndice { tabela, indice } => s.push(cria_indice(tabela, indice, d)),
        Operacao::RemoverIndice { tabela, indice } => s.push(match d {
            Dialeto::Mysql => format!("DROP INDEX {} ON {}", q(&indice.nome), q(tabela)),
            _ => format!("DROP INDEX {}", q(&indice.nome)),
        }),
    }
    Ok(s)
}

/// Os comandos de uma migração inteira, desde o estado `antes`.
pub fn sql_da_migracao(ops: &[Operacao], antes: &Esquema, d: Dialeto) -> Result<Vec<String>, String> {
    let mut estado = antes.clone();
    let mut s = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        let contexto = |e: String| format!("operação {} (`{}`): {e}", i + 1, op.chave());
        s.extend(sql(op, &estado, d).map_err(contexto)?);
        op.aplica(&mut estado).map_err(contexto)?;
    }
    Ok(s)
}

/// `CREATE TABLE` com o nome `fisico` (a tabela nova da recriação no
/// SQLite tem outro), mas as restrições nomeadas pela tabela de verdade.
fn cria_tabela(t: &TabelaDef, fisico: &str, d: Dialeto) -> Vec<String> {
    let q = |n: &str| d.cita(n);
    let mut linhas: Vec<String> = t
        .colunas
        .iter()
        .map(|c| match c.tipo {
            TipoDb::Id => format!("{} {}", q(&c.nome), d.id_sql()),
            tipo => format!(
                "{} {}{}",
                q(&c.nome),
                d.tipo_sql(tipo),
                if c.nulo { "" } else { " NOT NULL" }
            ),
        })
        .collect();
    if !t.chave.is_empty() {
        linhas.push(format!("PRIMARY KEY ({})", lista(&t.chave, d)));
    }
    for (c, r) in t.chaves_estrangeiras() {
        let fk = nome_de_restricao("fk", &t.nome, &c.nome);
        if d == Dialeto::Mysql {
            linhas.push(format!("INDEX {} ({})", q(&fk), q(&c.nome)));
        }
        linhas.push(format!(
            "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
            q(&fk),
            q(&c.nome),
            q(r),
            q("id")
        ));
    }
    vec![format!("CREATE TABLE {} (\n    {}\n)", q(fisico), linhas.join(",\n    "))]
}

/// O índice de cada chave estrangeira, no Postgres e no SQLite (no MySQL
/// ele vem no `CREATE TABLE`).
fn indices_das_chaves(t: &TabelaDef, d: Dialeto) -> Vec<String> {
    if d == Dialeto::Mysql {
        return Vec::new();
    }
    t.chaves_estrangeiras()
        .map(|(c, _)| {
            let fk = nome_de_restricao("fk", &t.nome, &c.nome);
            format!("CREATE INDEX {} ON {} ({})", d.cita(&fk), d.cita(&t.nome), d.cita(&c.nome))
        })
        .collect()
}

fn cria_indice(tabela: &str, i: &IndiceDef, d: Dialeto) -> String {
    format!(
        "CREATE {}INDEX {} ON {} ({})",
        if i.unico { "UNIQUE " } else { "" },
        d.cita(&i.nome),
        d.cita(tabela),
        lista(&i.colunas, d)
    )
}

fn poe_chave(tabela: &str, coluna: &str, alvo: &str, d: Dialeto) -> Vec<String> {
    let q = |n: &str| d.cita(n);
    let fk = q(&nome_de_restricao("fk", tabela, coluna));
    match d {
        // Um `ALTER` só, que o MySQL faz por inteiro ou não faz: a chave
        // recusada (um valor sem par) não deixa o índice para trás.
        Dialeto::Mysql => vec![format!(
            "ALTER TABLE {} ADD INDEX {fk} ({}), ADD CONSTRAINT {fk} FOREIGN KEY ({}) REFERENCES {} ({})",
            q(tabela),
            q(coluna),
            q(coluna),
            q(alvo),
            q("id")
        )],
        _ => vec![
            format!(
                "ALTER TABLE {} ADD CONSTRAINT {fk} FOREIGN KEY ({}) REFERENCES {} ({})",
                q(tabela),
                q(coluna),
                q(alvo),
                q("id")
            ),
            format!("CREATE INDEX {fk} ON {} ({})", q(tabela), q(coluna)),
        ],
    }
}

fn tira_chave(tabela: &str, coluna: &str, d: Dialeto) -> Vec<String> {
    let q = |n: &str| d.cita(n);
    let fk = q(&nome_de_restricao("fk", tabela, coluna));
    match d {
        Dialeto::Mysql => vec![format!("ALTER TABLE {} DROP FOREIGN KEY {fk}, DROP INDEX {fk}", q(tabela))],
        _ => vec![format!("ALTER TABLE {} DROP CONSTRAINT {fk}", q(tabela)), format!("DROP INDEX {fk}")],
    }
}

fn obrigatoria(tabela: &str, c: &ColunaDef, d: Dialeto) -> String {
    match d {
        Dialeto::Mysql => format!(
            "ALTER TABLE {} MODIFY COLUMN {} {} NOT NULL",
            d.cita(tabela),
            d.cita(&c.nome),
            d.tipo_sql(c.tipo)
        ),
        _ => format!("ALTER TABLE {} ALTER COLUMN {} SET NOT NULL", d.cita(tabela), d.cita(&c.nome)),
    }
}

/// A recriação de tabela do SQLite (o roteiro de 12 passos da documentação,
/// com `foreign_keys` desligado por quem roda): a nova com outro nome, a
/// cópia, a velha fora, a nova no lugar e os índices de volta. A sequência
/// do `AUTOINCREMENT` vem junto, para um id excluído não voltar.
fn recria(
    antes: &TabelaDef,
    depois: &TabelaDef,
    d: Dialeto,
    valor: impl Fn(&ColunaDef) -> String,
) -> Vec<String> {
    let q = |n: &str| d.cita(n);
    let nova = format!("titan_novo_{}", depois.nome);
    let mut s = cria_tabela(depois, &nova, d);
    let colunas: Vec<String> = depois.colunas.iter().map(|c| q(&c.nome)).collect();
    let valores: Vec<String> = depois.colunas.iter().map(valor).collect();
    s.push(format!(
        "INSERT INTO {} ({}) SELECT {} FROM {}",
        q(&nova),
        colunas.join(", "),
        valores.join(", "),
        q(&antes.nome)
    ));
    if depois.colunas.first().is_some_and(|c| c.tipo == TipoDb::Id) {
        s.push(format!(
            "DELETE FROM sqlite_sequence WHERE name = {}",
            texto_sql(&nova, d)
        ));
        s.push(format!(
            "INSERT INTO sqlite_sequence (name, seq) SELECT {}, seq FROM sqlite_sequence WHERE name = {}",
            texto_sql(&nova, d),
            texto_sql(&antes.nome, d)
        ));
    }
    s.push(format!("DROP TABLE {}", q(&antes.nome)));
    s.push(format!("ALTER TABLE {} RENAME TO {}", q(&nova), q(&depois.nome)));
    s.extend(indices_das_chaves(depois, d));
    s.extend(depois.indices.iter().map(|i| cria_indice(&depois.nome, i, d)));
    s
}

/// A conversão de um valor do SQLite de um tipo para outro, dentro das que
/// [`crate::operacao::pode_mudar`] deixa. O decimal é inteiro escalado, e
/// reduzir as casas arredonda meio para longe do zero, como o `ALTER` do
/// Postgres e do MySQL.
fn converte_sqlite(c: &str, de: TipoDb, para: TipoDb) -> String {
    let pot = |n: u32| 10i128.pow(n);
    let reduz = |f: i128| {
        format!("(CASE WHEN {c} >= 0 THEN ({c} + {m}) / {f} ELSE ({c} - {m}) / {f} END)", m = f / 2)
    };
    match (de, para) {
        _ if de == para => c.to_string(),
        (TipoDb::Inteiro, TipoDb::Float) => format!("CAST({c} AS REAL)"),
        (TipoDb::Inteiro, TipoDb::Decimal { casas }) => format!("({c} * {})", pot(casas)),
        (TipoDb::Decimal { casas }, TipoDb::Float) => format!("(CAST({c} AS REAL) / {}.0)", pot(casas)),
        (TipoDb::Decimal { casas: 0 }, TipoDb::Inteiro) => c.to_string(),
        (TipoDb::Decimal { casas }, TipoDb::Inteiro) => reduz(pot(casas)),
        (TipoDb::Decimal { casas: a }, TipoDb::Decimal { casas: b }) if b >= a => format!("({c} * {})", pot(b - a)),
        (TipoDb::Decimal { casas: a }, TipoDb::Decimal { casas: b }) => reduz(pot(a - b)),
        // Texto e enum são texto.
        _ => c.to_string(),
    }
}

/// O tipo de um `CAST` no Postgres: o da coluna sem a colação.
fn tipo_do_cast(tipo: TipoDb) -> String {
    match tipo {
        TipoDb::Texto { maximo: Some(n) } => format!("VARCHAR({n})"),
        TipoDb::Texto { maximo: None } => "TEXT".into(),
        TipoDb::Enum => "VARCHAR(100)".into(),
        outro => Dialeto::Postgres.tipo_sql(outro),
    }
}

/// O valor do `preencher` como literal SQL. Vem da migração, e não do
/// programa: o DDL não tem parâmetros, e o texto vai citado e escapado.
fn literal(f: &Fixo, tipo: TipoDb, d: Dialeto) -> String {
    match (f, tipo) {
        (Fixo::Inteiro(n), TipoDb::Decimal { casas }) if d == Dialeto::Sqlite => {
            (i128::from(*n) * 10i128.pow(casas)).to_string()
        }
        (Fixo::Inteiro(n), _) => n.to_string(),
        (Fixo::Float(x), _) => format!("{x:?}"),
        (Fixo::Texto(s), TipoDb::Decimal { casas }) => {
            let escalado = decimal_escalado(s, casas).expect("o `preencher` já foi conferido");
            if d == Dialeto::Sqlite {
                escalado.to_string()
            } else {
                let f = 10i128.pow(casas);
                let sinal = if escalado < 0 { "-" } else { "" };
                let a = escalado.abs();
                if casas == 0 {
                    format!("{sinal}{a}")
                } else {
                    format!("{sinal}{}.{:0w$}", a / f, a % f, w = casas as usize)
                }
            }
        }
        (Fixo::Texto(s), _) => texto_sql(s, d),
        (Fixo::Booleano(b), _) => match (d, b) {
            (Dialeto::Postgres, true) => "TRUE".into(),
            (Dialeto::Postgres, false) => "FALSE".into(),
            (_, true) => "1".into(),
            (_, false) => "0".into(),
        },
    }
}

/// Um texto entre aspas simples. O MySQL, no modo padrão, também lê a barra
/// invertida como escape.
fn texto_sql(s: &str, d: Dialeto) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' if d == Dialeto::Mysql => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn lista(nomes: &[String], d: Dialeto) -> String {
    nomes.iter().map(|n| d.cita(n)).collect::<Vec<_>>().join(", ")
}
