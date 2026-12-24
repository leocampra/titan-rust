//! As migrações no banco (T153): `aplicar`, `reverter`, `estado`, `sql` e a
//! conferência do servidor ao subir.
//!
//! O binário leva o texto de cada arquivo de `migracoes/` ([`Migracao`]),
//! já conferido na compilação, e a `titan-esquema` dá o SQL de cada
//! operação. A tabela `titan_migracoes` guarda o nome de cada migração
//! aplicada e quando. Tudo roda numa conexão só:
//!
//! - **Postgres e SQLite:** cada migração, com o registro dela, numa
//!   transação. Dois `aplicar` ao mesmo tempo esperam a vez (no Postgres,
//!   `pg_advisory_xact_lock`; no SQLite, `BEGIN IMMEDIATE`), e quem chega
//!   depois acha a migração registrada e passa. No SQLite, `PRAGMA
//!   foreign_keys = OFF` antes da transação (a recriação de tabela pede, e
//!   ele não vale dentro de uma), `foreign_key_check` antes de confirmar, e
//!   `ON` de volta no fim.
//! - **MySQL:** a DDL confirma sozinha, comando a comando. Se uma operação
//!   falha, as já feitas daquela migração são desfeitas pelas inversas, em
//!   ordem inversa, e a mensagem diz o que não deu para desfazer. `GET_LOCK`
//!   separa dois `aplicar` ao mesmo tempo.

use std::collections::BTreeSet;

use titan_esquema::{Dialeto, Esquema, MigracaoLida, Operacao};

use crate::banco::Conexao;
use crate::{Banco, ErroDeBanco, Param, Sql, TipoDb, Valor};

const TABELA: &str = "titan_migracoes";
/// A chave da trava do Postgres: "titan" em ASCII.
pub(crate) const TRAVA_PG: i64 = 0x0074_6974_616e;

/// Uma migração que o binário leva: o nome do arquivo, sem o `.toml`
/// (`0001_inicial`), e o texto dele.
#[derive(Clone, Copy, Debug)]
pub struct Migracao {
    pub nome: &'static str,
    pub texto: &'static str,
}

fn le(migracoes: &[Migracao]) -> Result<Vec<MigracaoLida>, String> {
    titan_esquema::le_migracoes(migracoes.iter().map(|m| (m.nome, m.texto)))
}

/// O estado das migrações num banco.
#[derive(Clone, Debug, PartialEq)]
pub struct Estado {
    /// As do binário, na ordem, com o instante (ms desde 1970, UTC) em que
    /// foram aplicadas.
    pub migracoes: Vec<(String, Option<i64>)>,
    /// As aplicadas que o binário não tem (um binário mais velho).
    pub desconhecidas: Vec<(String, i64)>,
}

impl Estado {
    pub fn pendentes(&self) -> Vec<&str> {
        self.migracoes.iter().filter(|(_, em)| em.is_none()).map(|(n, _)| n.as_str()).collect()
    }
}

/// As migrações que o banco ainda não tem, na ordem.
pub async fn pendentes(b: &Banco, migracoes: &[Migracao]) -> Result<Vec<String>, String> {
    Ok(estado_em(b, migracoes).await?.pendentes().into_iter().map(str::to_string).collect())
}

/// `TITAN_MIGRAR` (T194): com `1`, o processo aplica ao subir o que falta. É
/// o que serve numa implantação sem terminal; sem ela, quem opera decide
/// quando a migração roda.
fn migra_ao_subir(valor: Option<&str>) -> Result<bool, String> {
    match valor.map(str::trim) {
        None | Some("" | "0") => Ok(false),
        Some("1") => Ok(true),
        Some(outro) => Err(format!(
            "TITAN_MIGRAR é 1 (aplicar as migrações ao subir) ou 0 (só conferir), e é '{outro}'."
        )),
    }
}

fn migra_agora() -> Result<bool, String> {
    migra_ao_subir(std::env::var("TITAN_MIGRAR").ok().as_deref())
}

/// O servidor, ao subir: com migração pendente, o erro diz qual e como
/// aplicar. Com `TITAN_MIGRAR=1`, ele as aplica.
pub async fn confere_migracoes(migracoes: &[Migracao]) -> Result<(), String> {
    let migra = migra_agora()?;
    if migracoes.is_empty() {
        return Ok(());
    }
    let b = crate::banco().await.map_err(|e| e.to_string())?;
    if migra {
        for nome in aplicar_em(b, migracoes).await? {
            eprintln!("{{\"nivel\":\"info\",\"migracao\":{nome:?},\"aplicada\":true}}");
        }
    }
    let pendentes = pendentes(b, migracoes).await?;
    if pendentes.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} pendente{} ({}): rode `{} migracao aplicar` primeiro.",
        if pendentes.len() == 1 { "há 1 migração" } else { "há migrações" },
        if pendentes.len() == 1 { "" } else { "s" },
        pendentes.join(", "),
        programa()
    ))
}

/// O servidor de um programa com `tarefas` (T178), ao subir: a fila tem de
/// estar no banco.
pub async fn confere_fila() -> Result<(), String> {
    let b = crate::banco().await.map_err(|e| e.to_string())?;
    if migra_agora()? {
        crate::fila::cria_em(b).await.map_err(texto)?;
    }
    if crate::fila::existe_em(b).await.map_err(texto)? {
        return Ok(());
    }
    Err(format!("a fila de tarefas ainda não está no banco: rode `{} migracao aplicar` primeiro.", programa()))
}

pub async fn estado_em(b: &Banco, migracoes: &[Migracao]) -> Result<Estado, String> {
    let lidas = le(migracoes)?;
    let mut con = b.conexao().await.map_err(texto)?;
    let aplicadas = aplicadas(&mut con, b.dialeto()).await.map_err(texto)?;
    let conhecidas: BTreeSet<&str> = lidas.iter().map(|m| m.nome.as_str()).collect();
    Ok(Estado {
        migracoes: lidas
            .iter()
            .map(|m| (m.nome.clone(), aplicadas.iter().find(|(n, _)| *n == m.nome).map(|(_, em)| *em)))
            .collect(),
        desconhecidas: aplicadas.into_iter().filter(|(n, _)| !conhecidas.contains(n.as_str())).collect(),
    })
}

/// Aplica as pendentes, na ordem; devolve as que aplicou.
pub async fn aplicar_em(b: &Banco, migracoes: &[Migracao]) -> Result<Vec<String>, String> {
    let lidas = le(migracoes)?;
    let d = b.dialeto();
    let mut con = b.conexao().await.map_err(texto)?;
    cria_tabela(&mut con, d).await.map_err(texto)?;
    trava(&mut con, d).await?;
    let r = aplica_pendentes(&mut con, d, &lidas).await;
    solta(&mut con, d).await;
    r
}

async fn aplica_pendentes(
    con: &mut Conexao,
    d: Dialeto,
    lidas: &[MigracaoLida],
) -> Result<Vec<String>, String> {
    let ja: BTreeSet<String> = aplicadas(con, d).await.map_err(texto)?.into_iter().map(|(n, _)| n).collect();
    let mut feitas = Vec::new();
    for m in lidas.iter().filter(|m| !ja.contains(&m.nome)) {
        if roda(con, d, &m.nome, &m.operacoes, &m.antes, Sentido::Aplicar).await? {
            feitas.push(m.nome.clone());
        }
    }
    Ok(feitas)
}

/// Desfaz as `quantas` últimas aplicadas, da mais nova para a mais velha;
/// devolve as que desfez.
pub async fn reverter_em(b: &Banco, migracoes: &[Migracao], quantas: usize) -> Result<Vec<String>, String> {
    let lidas = le(migracoes)?;
    let d = b.dialeto();
    let mut con = b.conexao().await.map_err(texto)?;
    trava(&mut con, d).await?;
    let r = reverte_ultimas(&mut con, d, &lidas, quantas).await;
    solta(&mut con, d).await;
    r
}

async fn reverte_ultimas(
    con: &mut Conexao,
    d: Dialeto,
    lidas: &[MigracaoLida],
    quantas: usize,
) -> Result<Vec<String>, String> {
    let aplicadas = aplicadas(con, d).await.map_err(texto)?;
    let mut feitas = Vec::new();
    for (nome, _) in aplicadas.iter().rev().take(quantas) {
        let Some(m) = lidas.iter().find(|m| &m.nome == nome) else {
            return Err(format!(
                "a migração {nome} está aplicada, mas não está neste binário: reverta-a com o \
                 binário que a aplicou."
            ));
        };
        if roda(con, d, &m.nome, &m.inversas(), &m.depois, Sentido::Reverter).await? {
            feitas.push(m.nome.clone());
        }
    }
    Ok(feitas)
}

/// O SQL de uma migração (pelo nome ou pelo número), para revisão.
pub fn sql_de(migracoes: &[Migracao], qual: &str, d: Dialeto, reverter: bool) -> Result<String, String> {
    let lidas = le(migracoes)?;
    let m = titan_esquema::acha(&lidas, qual)?;
    Ok(titan_esquema::texto_do_sql(&m.nome, &m.comandos(d, reverter)?, d, reverter))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sentido {
    Aplicar,
    Reverter,
}

/// Roda uma migração (ou a volta dela); `false` se outro processo chegou
/// antes.
async fn roda(
    con: &mut Conexao,
    d: Dialeto,
    nome: &str,
    ops: &[Operacao],
    antes: &Esquema,
    sentido: Sentido,
) -> Result<bool, String> {
    if d == Dialeto::Mysql {
        return roda_no_mysql(con, d, nome, ops, antes, sentido).await;
    }
    let sqlite = d == Dialeto::Sqlite;
    if sqlite {
        con.executa_texto("PRAGMA foreign_keys = OFF").await.map_err(texto)?;
    }
    let comeco = con.executa_texto(if sqlite { "BEGIN IMMEDIATE" } else { "BEGIN" }).await;
    let r = match comeco {
        Ok(()) => {
            let r = roda_na_transacao(con, d, nome, ops, antes, sentido).await;
            let fim = con.executa_texto(if r.is_ok() { "COMMIT" } else { "ROLLBACK" }).await;
            match (r, fim) {
                (Ok(v), Ok(())) => Ok(v),
                (Ok(_), Err(e)) => Err(format!("{nome}: a confirmação falhou: {e}")),
                (Err(e), _) => Err(e),
            }
        }
        Err(e) => Err(texto(e)),
    };
    if sqlite {
        let _ = con.executa_texto("PRAGMA foreign_keys = ON").await;
    }
    r
}

async fn roda_na_transacao(
    con: &mut Conexao,
    d: Dialeto,
    nome: &str,
    ops: &[Operacao],
    antes: &Esquema,
    sentido: Sentido,
) -> Result<bool, String> {
    if d == Dialeto::Postgres {
        con.executa_texto(&format!("SELECT pg_advisory_xact_lock({TRAVA_PG})")).await.map_err(texto)?;
    }
    if registrada(con, d, nome).await.map_err(texto)? != (sentido == Sentido::Reverter) {
        return Ok(false);
    }
    let mut estado = antes.clone();
    for (i, op) in ops.iter().enumerate() {
        for comando in titan_esquema::sql(op, &estado, d).map_err(|e| falha(nome, i, op, e))? {
            con.executa_texto(&comando).await.map_err(|e| falha(nome, i, op, texto(e)))?;
        }
        op.aplica(&mut estado).map_err(|e| falha(nome, i, op, e))?;
    }
    if d == Dialeto::Sqlite {
        let quebradas = con
            .busca(&Sql { texto: "PRAGMA foreign_key_check".into(), parametros: Vec::new() })
            .await
            .map_err(texto)?;
        if let Some(l) = quebradas.first() {
            let tabela = l.valor(0, TipoDb::Texto { maximo: None }).map(|v| como_texto(&v));
            let pai = l.valor(2, TipoDb::Texto { maximo: None }).map(|v| como_texto(&v));
            return Err(format!(
                "{nome}: {} linha(s) de '{}' apontam para '{}' que não existe: a migração foi desfeita.",
                quebradas.len(),
                tabela.unwrap_or_default(),
                pai.unwrap_or_default()
            ));
        }
    }
    registra(con, d, nome, sentido).await.map_err(texto)?;
    Ok(true)
}

/// No MySQL, cada comando confirma sozinho: a falha numa operação desfaz as
/// já feitas pelas inversas.
async fn roda_no_mysql(
    con: &mut Conexao,
    d: Dialeto,
    nome: &str,
    ops: &[Operacao],
    antes: &Esquema,
    sentido: Sentido,
) -> Result<bool, String> {
    if registrada(con, d, nome).await.map_err(texto)? != (sentido == Sentido::Reverter) {
        return Ok(false);
    }
    // Cada operação feita, com o estado antes dela.
    let mut feitas: Vec<(&Operacao, Esquema)> = Vec::new();
    let mut estado = antes.clone();
    for (i, op) in ops.iter().enumerate() {
        let comandos = titan_esquema::sql(op, &estado, d).map_err(|e| falha(nome, i, op, e))?;
        let mut erro = None;
        for (j, comando) in comandos.iter().enumerate() {
            if let Err(e) = con.executa_texto(comando).await {
                erro = Some((j, texto(e)));
                break;
            }
        }
        let Some((j, e)) = erro else {
            feitas.push((op, estado.clone()));
            op.aplica(&mut estado).map_err(|e| falha(nome, i, op, e))?;
            continue;
        };
        // A parte já feita da operação que falhou volta pela inversa dela,
        // até onde der: a inversa inteira pressupõe a operação inteira, e
        // um comando dela pode achar já desfeito o que ele desfaz (a chave
        // que nem chegou a ser posta, antes da coluna que sai).
        let mut nao_desfeitas = Vec::new();
        if j > 0 {
            let mut depois = estado.clone();
            if op.aplica(&mut depois).is_ok()
                && let Ok(comandos) = titan_esquema::sql(&op.inversa(), &depois, d)
            {
                for comando in comandos {
                    let _ = con.executa_texto(&comando).await;
                }
            }
        }
        for (feita, antes_dela) in feitas.iter().rev() {
            if desfaz(con, d, feita, &estado).await.is_err() {
                nao_desfeitas.push(format!("\"{}\"", feita.descricao()));
            }
            estado = antes_dela.clone();
        }
        let resto = if nao_desfeitas.is_empty() {
            "O que a migração já tinha feito foi desfeito: o banco está como antes dela.".to_string()
        } else {
            format!(
                "Não deu para desfazer {}: confira o banco antes de tentar de novo.",
                nao_desfeitas.join(", ")
            )
        };
        return Err(format!("{} {resto}", falha(nome, i, op, e)));
    }
    registra(con, d, nome, sentido).await.map_err(texto)?;
    Ok(true)
}

/// Roda a inversa de `op`, que foi aplicada e deixou o banco em `depois`.
async fn desfaz(con: &mut Conexao, d: Dialeto, op: &Operacao, depois: &Esquema) -> Result<(), String> {
    for comando in titan_esquema::sql(&op.inversa(), depois, d)? {
        con.executa_texto(&comando).await.map_err(texto)?;
    }
    Ok(())
}

fn falha(nome: &str, i: usize, op: &Operacao, erro: String) -> String {
    format!("{nome}, operação {} ({}): {erro}.", i + 1, op.descricao()).replace("..", ".")
}

fn texto(e: ErroDeBanco) -> String {
    e.to_string()
}

fn como_texto(v: &Valor) -> String {
    match v {
        Valor::Texto(s) => s.clone(),
        outro => format!("{outro:?}"),
    }
}

fn sql(texto: String, parametros: Vec<Param>) -> Sql {
    Sql { texto, parametros }
}

/// O DDL de uma tabela do framework. No Postgres, dois `CREATE TABLE IF NOT
/// EXISTS` ao mesmo tempo podem colidir no catálogo, e duas réplicas sobem
/// juntas (T194): a trava vai na mesma transação, a implícita dos comandos
/// que chegam num texto só.
pub(crate) async fn cria(con: &mut Conexao, d: Dialeto, comandos: &[String]) -> Result<(), ErroDeBanco> {
    if d == Dialeto::Postgres {
        let tudo = comandos.join("; ");
        return con.executa_texto(&format!("SELECT pg_advisory_xact_lock({TRAVA_PG}); {tudo}")).await;
    }
    for comando in comandos {
        con.executa_texto(comando).await?;
    }
    Ok(())
}

async fn cria_tabela(con: &mut Conexao, d: Dialeto) -> Result<(), ErroDeBanco> {
    let comando = format!(
        "CREATE TABLE IF NOT EXISTS {} ({} VARCHAR(255) NOT NULL PRIMARY KEY, {} BIGINT NOT NULL)",
        d.cita(TABELA),
        d.cita("nome"),
        d.cita("aplicada_em")
    );
    cria(con, d, &[comando]).await
}

async fn tem_tabela(con: &mut Conexao, d: Dialeto) -> Result<bool, ErroDeBanco> {
    let consulta = match d {
        Dialeto::Postgres => {
            "SELECT COUNT(*) FROM information_schema.tables \
             WHERE table_schema = current_schema() AND table_name = 'titan_migracoes'"
        }
        Dialeto::Mysql => {
            "SELECT COUNT(*) FROM information_schema.tables \
             WHERE table_schema = DATABASE() AND table_name = 'titan_migracoes'"
        }
        Dialeto::Sqlite => "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'titan_migracoes'",
    };
    let linhas = con.busca(&sql(consulta.into(), Vec::new())).await?;
    Ok(matches!(linhas.first().map(|l| l.valor(0, TipoDb::Inteiro)), Some(Ok(Valor::Inteiro(n))) if n > 0))
}

/// As aplicadas, na ordem dos nomes, com o instante.
async fn aplicadas(con: &mut Conexao, d: Dialeto) -> Result<Vec<(String, i64)>, ErroDeBanco> {
    if !tem_tabela(con, d).await? {
        return Ok(Vec::new());
    }
    let texto = format!("SELECT {}, {} FROM {}", d.cita("nome"), d.cita("aplicada_em"), d.cita(TABELA));
    let mut saida = Vec::new();
    for l in con.busca(&sql(texto, Vec::new())).await? {
        let nome = como_texto(&l.valor(0, TipoDb::Texto { maximo: None })?);
        let em = match l.valor(1, TipoDb::Inteiro)? {
            Valor::Inteiro(n) => n,
            _ => 0,
        };
        saida.push((nome, em));
    }
    saida.sort();
    Ok(saida)
}

async fn registrada(con: &mut Conexao, d: Dialeto, nome: &str) -> Result<bool, ErroDeBanco> {
    let texto = format!(
        "SELECT COUNT(*) FROM {} WHERE {} = {}",
        d.cita(TABELA),
        d.cita("nome"),
        d.parametro(1)
    );
    let linhas = con.busca(&sql(texto, vec![Param::Texto(nome.into())])).await?;
    Ok(matches!(linhas.first().map(|l| l.valor(0, TipoDb::Inteiro)), Some(Ok(Valor::Inteiro(n))) if n > 0))
}

async fn registra(con: &mut Conexao, d: Dialeto, nome: &str, sentido: Sentido) -> Result<(), ErroDeBanco> {
    let s = match sentido {
        Sentido::Aplicar => {
            let agora = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as i64);
            sql(
                format!(
                    "INSERT INTO {} ({}, {}) VALUES ({}, {})",
                    d.cita(TABELA),
                    d.cita("nome"),
                    d.cita("aplicada_em"),
                    d.parametro(1),
                    d.parametro(2)
                ),
                vec![Param::Texto(nome.into()), Param::Inteiro(agora)],
            )
        }
        Sentido::Reverter => sql(
            format!("DELETE FROM {} WHERE {} = {}", d.cita(TABELA), d.cita("nome"), d.parametro(1)),
            vec![Param::Texto(nome.into())],
        ),
    };
    con.executa(&s).await.map(|_| ())
}

/// No MySQL, a trava de nome separa dois `aplicar` (ou `reverter`) ao mesmo
/// tempo; nos outros, a transação de cada migração já separa.
async fn trava(con: &mut Conexao, d: Dialeto) -> Result<(), String> {
    if d != Dialeto::Mysql {
        return Ok(());
    }
    let linhas = con
        .busca(&sql("SELECT CAST(GET_LOCK('titan_migracoes', 600) AS SIGNED)".into(), Vec::new()))
        .await
        .map_err(texto)?;
    match linhas.first().map(|l| l.valor(0, TipoDb::Inteiro)) {
        Some(Ok(Valor::Inteiro(1))) => Ok(()),
        _ => Err("outra `migracao` roda neste banco há 10 minutos: espere ela terminar.".into()),
    }
}

async fn solta(con: &mut Conexao, d: Dialeto) {
    if d == Dialeto::Mysql {
        let _ = con.executa_texto("DO RELEASE_LOCK('titan_migracoes')").await;
    }
}

/// O nome com que o programa foi chamado, para as mensagens.
fn programa() -> String {
    std::env::args().next().unwrap_or_else(|| "./app".into())
}

/// `2026-12-11 13:45:07 UTC`.
fn instante(ms: i64) -> String {
    let segundos = ms.div_euclid(1000);
    let (dias, s) = (segundos.div_euclid(86_400), segundos.rem_euclid(86_400));
    // Dias desde 1970 → data civil (o algoritmo de Howard Hinnant).
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    format!("{ano:04}-{mes:02}-{dia:02} {:02}:{:02}:{:02} UTC", s / 3600, s % 3600 / 60, s % 60)
}

const USO: &str = "uso: {p} migracao aplicar
       {p} migracao reverter [quantas]
       {p} migracao estado
       {p} migracao sql <migração> [--banco postgres|mysql|sqlite] [--reverter]

<migração> é o nome (0002_gasto) ou o número (2). O banco é o de TITAN_BANCO_URL.";

/// `./app migracao ...`: o subcomando do binário do servidor. Devolve o
/// código de saída.
pub fn comando(migracoes: &[Migracao], args: &[String]) -> i32 {
    roda_comando(migracoes, args, false)
}

/// [`comando`] de um programa com `tarefas` (T178): o `aplicar` cria também
/// as tabelas da fila, e o `estado` diz se elas faltam. O `reverter` não
/// mexe nelas: podem ter tarefas à espera.
pub fn comando_com_fila(migracoes: &[Migracao], args: &[String]) -> i32 {
    roda_comando(migracoes, args, true)
}

fn roda_comando(migracoes: &[Migracao], args: &[String], com_fila: bool) -> i32 {
    let p = programa();
    let uso = || USO.replace("{p}", &p);
    let resultado = match args.first().map(String::as_str) {
        Some("sql") => sql_do_comando(migracoes, &args[1..]),
        Some("aplicar") if args.len() == 1 => no_banco(async |b| {
            let feitas = aplicar_em(b, migracoes).await?;
            let mut saida: String = feitas.iter().map(|n| format!("aplicada: {n}\n")).collect();
            if com_fila && crate::fila::cria_em(b).await.map_err(texto)? {
                saida.push_str("criada: a fila de tarefas (titan_tarefas e titan_agenda)\n");
            }
            if saida.is_empty() {
                saida.push_str("nada a aplicar: o banco está em dia.\n");
            }
            Ok(saida)
        }),
        Some("reverter") if args.len() <= 2 => {
            let quantas = match args.get(1) {
                None => Ok(1),
                Some(n) => n.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| {
                    format!("'{n}' não é quantas migrações reverter: diga um número maior que zero.")
                }),
            };
            match quantas {
                Err(e) => Err(e),
                Ok(quantas) => no_banco(async |b| {
                    let feitas = reverter_em(b, migracoes, quantas).await?;
                    if feitas.is_empty() {
                        Ok("nada a reverter: nenhuma migração está aplicada.\n".to_string())
                    } else {
                        Ok(feitas.iter().map(|n| format!("revertida: {n}\n")).collect())
                    }
                }),
            }
        }
        Some("estado") if args.len() == 1 => no_banco(async |b| {
            let e = estado_em(b, migracoes).await?;
            let mut saida = texto_do_estado(&e, &p);
            if com_fila && !crate::fila::existe_em(b).await.map_err(texto)? {
                saida.push_str(&format!("falta a fila de tarefas: rode `{p} migracao aplicar`.\n"));
            }
            Ok(saida)
        }),
        _ => Err(uso()),
    };
    match resultado {
        Ok(saida) => {
            print!("{saida}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn texto_do_estado(e: &Estado, p: &str) -> String {
    let mut s = String::new();
    if e.migracoes.is_empty() {
        s.push_str("o programa não tem migrações.\n");
    }
    for (nome, em) in &e.migracoes {
        match em {
            Some(ms) => s.push_str(&format!("[x] {nome}  (aplicada em {})\n", instante(*ms))),
            None => s.push_str(&format!("[ ] {nome}\n")),
        }
    }
    for (nome, ms) in &e.desconhecidas {
        s.push_str(&format!("[?] {nome}  (aplicada em {}, e não está neste binário)\n", instante(*ms)));
    }
    let pendentes = e.pendentes();
    match pendentes.len() {
        0 if !e.migracoes.is_empty() => s.push_str("o banco está em dia.\n"),
        0 => {}
        1 => s.push_str(&format!("1 pendente: rode `{p} migracao aplicar`.\n")),
        n => s.push_str(&format!("{n} pendentes: rode `{p} migracao aplicar`.\n")),
    }
    s
}

fn sql_do_comando(migracoes: &[Migracao], args: &[String]) -> Result<String, String> {
    let mut qual = None;
    let mut banco = None;
    let mut reverter = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--reverter" => reverter = true,
            "--banco" => {
                i += 1;
                let nome = args.get(i).ok_or("`--banco` pede o banco: postgres, mysql ou sqlite.")?;
                banco = Some(
                    Dialeto::de_nome(nome)
                        .ok_or_else(|| format!("'{nome}' não é banco: postgres, mysql ou sqlite."))?,
                );
            }
            outro if qual.is_none() && !outro.starts_with('-') => qual = Some(outro.to_string()),
            outro => return Err(format!("argumento inesperado: '{outro}'.")),
        }
        i += 1;
    }
    let qual = qual.ok_or("diga a migração: `migracao sql <nome ou número>`.")?;
    let d = match banco {
        Some(d) => d,
        None => std::env::var("TITAN_BANCO_URL")
            .ok()
            .and_then(|u| Dialeto::de_url(&u))
            .ok_or("diga o banco: `--banco postgres`, `mysql` ou `sqlite` (ou defina TITAN_BANCO_URL).")?,
    };
    sql_de(migracoes, &qual, d, reverter)
}

/// Roda `f` com o banco de `TITAN_BANCO_URL`, num runtime de uma thread.
fn no_banco<F>(f: F) -> Result<String, String>
where
    F: AsyncFnOnce(&Banco) -> Result<String, String>,
{
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("não deu para iniciar o runtime: {e}"))?;
    rt.block_on(async {
        let b = Banco::do_ambiente().await.map_err(texto)?;
        let r = f(&b).await;
        b.fecha().await;
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t194_o_valor_de_titan_migrar() {
        assert_eq!((migra_ao_subir(None), migra_ao_subir(Some("0"))), (Ok(false), Ok(false)));
        assert_eq!(migra_ao_subir(Some(" 1 ")), Ok(true));
        assert!(migra_ao_subir(Some("sim")).expect_err("errado").contains("'sim'"));
    }

    #[test]
    fn instantes() {
        assert_eq!(instante(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(instante(1_797_023_526_229), "2026-12-11 21:12:06 UTC");
        assert_eq!(instante(951_782_400_000), "2000-02-29 00:00:00 UTC");
        assert_eq!(instante(-1000), "1969-12-31 23:59:59 UTC");
    }
}
