//! O conjunto de migrações de um projeto, na ordem dos nomes: lidas,
//! conferidas pelo replay, cada uma com o estado antes e depois dela.

use crate::{Dialeto, Esquema, Operacao, le_migracao, sql_da_migracao};

#[derive(Clone, Debug, PartialEq)]
pub struct MigracaoLida {
    /// `0002_gasto`: o nome do arquivo, sem o `.toml`.
    pub nome: String,
    pub operacoes: Vec<Operacao>,
    pub antes: Esquema,
    pub depois: Esquema,
}

impl MigracaoLida {
    /// As operações da volta: as inversas, de trás para frente.
    pub fn inversas(&self) -> Vec<Operacao> {
        self.operacoes.iter().rev().map(Operacao::inversa).collect()
    }

    /// Os comandos da ida (desde `antes`) ou da volta (desde `depois`).
    pub fn comandos(&self, d: Dialeto, reverter: bool) -> Result<Vec<String>, String> {
        let r = if reverter {
            sql_da_migracao(&self.inversas(), &self.depois, d)
        } else {
            sql_da_migracao(&self.operacoes, &self.antes, d)
        };
        r.map_err(|e| format!("{}: {e}", self.nome))
    }
}

/// `0001_inicial`: quatro dígitos, `_` e um nome em minúsculas.
pub fn confere_nome_de_migracao(nome: &str) -> Result<u32, String> {
    let erro = || {
        format!(
            "'{nome}' não é nome de migração: são quatro dígitos, '_' e um nome em minúsculas, \
             como 0002_gasto."
        )
    };
    let (numero, resto) = nome.split_at_checked(4).ok_or_else(erro)?;
    let resto = resto.strip_prefix('_').ok_or_else(erro)?;
    let ok = numero.bytes().all(|b| b.is_ascii_digit())
        && !resto.is_empty()
        && resto.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok { Ok(numero.parse().unwrap()) } else { Err(erro()) }
}

/// Lê e confere as migrações `(nome, texto)`, na ordem dada (a dos
/// nomes). Os números crescem sem repetir.
pub fn le_migracoes<'a>(
    arquivos: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<MigracaoLida>, String> {
    let mut estado = Esquema::default();
    let mut lidas: Vec<MigracaoLida> = Vec::new();
    let mut anterior: Option<(u32, &str)> = None;
    for (nome, texto) in arquivos {
        let numero = confere_nome_de_migracao(nome)?;
        if let Some((n, outro)) = anterior
            && numero <= n
        {
            return Err(format!(
                "'{nome}' vem depois de '{outro}' e precisa de um número maior: as migrações \
                 rodam na ordem dos números."
            ));
        }
        anterior = Some((numero, nome));
        let operacoes = le_migracao(texto).map_err(|e| format!("{nome}: {e}"))?;
        let antes = estado.clone();
        for (i, op) in operacoes.iter().enumerate() {
            op.aplica(&mut estado)
                .map_err(|e| format!("{nome}, operação {} (`{}`): {e}", i + 1, op.chave()))?;
        }
        lidas.push(MigracaoLida { nome: nome.to_string(), operacoes, antes, depois: estado.clone() });
    }
    Ok(lidas)
}

/// A migração pelo nome inteiro (`0002_gasto`) ou pelo número (`2`,
/// `0002`).
pub fn acha<'a>(lidas: &'a [MigracaoLida], qual: &str) -> Result<&'a MigracaoLida, String> {
    let numero: Option<u32> = qual.parse().ok();
    lidas
        .iter()
        .find(|m| m.nome == qual || numero.is_some_and(|n| m.nome[..4].parse::<u32>() == Ok(n)))
        .ok_or_else(|| {
            let nomes: Vec<&str> = lidas.iter().map(|m| m.nome.as_str()).collect();
            if nomes.is_empty() {
                format!("não há a migração '{qual}': o projeto não tem migrações.")
            } else {
                format!("não há a migração '{qual}': as que há são {}.", nomes.join(", "))
            }
        })
}

/// O SQL de uma migração para revisão (`migracao sql`): um comando por
/// parágrafo, com o que quem roda faz em volta deles.
pub fn texto_do_sql(nome: &str, comandos: &[String], d: Dialeto, reverter: bool) -> String {
    let mut s = format!(
        "-- {nome}: {} no {}\n",
        if reverter { "reverter" } else { "aplicar" },
        match d {
            Dialeto::Postgres => "Postgres",
            Dialeto::Mysql => "MySQL",
            Dialeto::Sqlite => "SQLite",
        }
    );
    s.push_str(match d {
        Dialeto::Postgres => "-- Roda numa transação, com o registro em titan_migracoes.\n",
        Dialeto::Mysql => {
            "-- O MySQL confirma cada comando sozinho: se um falha, as operações já feitas\n\
             -- desta migração são desfeitas pelas inversas.\n"
        }
        Dialeto::Sqlite => {
            "-- Roda com PRAGMA foreign_keys = OFF, numa transação (BEGIN IMMEDIATE), e\n\
             -- confere as chaves estrangeiras (foreign_key_check) antes de confirmar.\n"
        }
    });
    for c in comandos {
        s.push('\n');
        s.push_str(c);
        s.push_str(";\n");
    }
    s
}
