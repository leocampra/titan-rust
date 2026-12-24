//! O pool de cada dialeto, a execução do [`Sql`] e a leitura das linhas.
//!
//! Um `enum` com um pool por banco, e não o driver `Any` do sqlx: só assim o
//! decimal e as datas têm os tipos nativos de cada um. Cada braço existe só
//! se o driver entrou no build (`[web] bancos` no `titan.toml`).

use crate::{Dialeto, ErroDeBanco, Sql, TipoDb, Valor};

/// O banco da aplicação: um pool de conexões.
#[derive(Clone, Debug)]
pub enum Banco {
    #[cfg(feature = "postgres")]
    Postgres(sqlx::PgPool),
    #[cfg(feature = "mysql")]
    Mysql(sqlx::MySqlPool),
    #[cfg(feature = "sqlite")]
    Sqlite(sqlx::SqlitePool, Fila),
}

/// Quem quer gravar num arquivo SQLite, por ordem de chegada. O SQLite só
/// deixa um gravar por vez e não tem fila: quem espera tenta de novo de tempos
/// em tempos, e com muitos gravando num disco lento havia quem passasse do
/// prazo sem ter a vez ("database is locked"). Vale para o processo inteiro;
/// entre processos, segue a espera do SQLite.
#[cfg(feature = "sqlite")]
pub type Fila = std::sync::Arc<tokio::sync::Mutex<()>>;

/// A vez de gravar, até ser largada.
#[cfg(feature = "sqlite")]
pub type Vez = Option<tokio::sync::OwnedMutexGuard<()>>;

/// O máximo que se espera na fila do processo e, depois, pela trava do arquivo.
#[cfg(feature = "sqlite")]
const ESPERA_PARA_GRAVAR: std::time::Duration = std::time::Duration::from_secs(15);

/// A fila do arquivo: a mesma para todo pool do processo que o abre.
#[cfg(feature = "sqlite")]
fn fila_do_arquivo(arquivo: &std::path::Path) -> Fila {
    static FILAS: std::sync::Mutex<std::collections::BTreeMap<std::path::PathBuf, Fila>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    // O arquivo já existe: `dados.db` e `./dados.db` são o mesmo.
    let caminho = std::fs::canonicalize(arquivo).unwrap_or_else(|_| arquivo.to_path_buf());
    let mut filas = FILAS.lock().unwrap_or_else(|e| e.into_inner());
    // As que só o mapa segura são de bancos já fechados.
    filas.retain(|_, fila| std::sync::Arc::strong_count(fila) > 1);
    filas.entry(caminho).or_default().clone()
}

/// Espera a vez de gravar. Se ela não chega no prazo, segue sem ela: quem
/// responde é a trava do próprio SQLite.
#[cfg(feature = "sqlite")]
async fn vez(fila: &Fila) -> Vez {
    tokio::time::timeout(ESPERA_PARA_GRAVAR, std::sync::Arc::clone(fila).lock_owned()).await.ok()
}

/// Uma linha lida, de qualquer banco.
pub enum Linha {
    #[cfg(feature = "postgres")]
    Postgres(sqlx::postgres::PgRow),
    #[cfg(feature = "mysql")]
    Mysql(sqlx::mysql::MySqlRow),
    #[cfg(feature = "sqlite")]
    Sqlite(sqlx::sqlite::SqliteRow),
}

/// O tamanho do pool quando `TITAN_BANCO_POOL` não diz.
pub const POOL_PADRAO: u32 = 10;

impl Banco {
    /// O banco de `TITAN_BANCO_URL`, com `TITAN_BANCO_POOL` conexões.
    pub async fn do_ambiente() -> Result<Banco, ErroDeBanco> {
        let url = std::env::var("TITAN_BANCO_URL").map_err(|_| {
            ErroDeBanco::Configuracao(
                "defina TITAN_BANCO_URL (sqlite://dados.db, postgres://... ou mysql://...).".into(),
            )
        })?;
        let tamanho = match std::env::var("TITAN_BANCO_POOL") {
            Err(_) => POOL_PADRAO,
            Ok(s) => s.trim().parse().ok().filter(|n| *n > 0).ok_or_else(|| {
                ErroDeBanco::Configuracao(format!(
                    "TITAN_BANCO_POOL deve ser um número de conexões maior que zero, e é '{s}'."
                ))
            })?,
        };
        Banco::conecta(&url, tamanho).await
    }

    /// Abre o pool. `sqlite::memory:` tem uma conexão só, que nunca fecha:
    /// cada conexão nova seria um banco vazio.
    pub async fn conecta(url: &str, tamanho: u32) -> Result<Banco, ErroDeBanco> {
        let dialeto = Dialeto::de_url(url).ok_or_else(|| {
            ErroDeBanco::Configuracao(
                "a URL do banco começa com sqlite:, postgres:// ou mysql://.".into(),
            )
        })?;
        let _ = tamanho;
        match dialeto {
            #[cfg(feature = "postgres")]
            Dialeto::Postgres => sqlx::postgres::PgPoolOptions::new()
                .max_connections(tamanho)
                .connect(url)
                .await
                .map(Banco::Postgres)
                .map_err(ErroDeBanco::do_sqlx),
            #[cfg(feature = "mysql")]
            Dialeto::Mysql => sqlx::mysql::MySqlPoolOptions::new()
                .max_connections(tamanho)
                .connect(url)
                .await
                .map(Banco::Mysql)
                .map_err(ErroDeBanco::do_sqlx),
            #[cfg(feature = "sqlite")]
            Dialeto::Sqlite => {
                use std::str::FromStr;
                let opcoes = sqlx::sqlite::SqliteConnectOptions::from_str(url)
                    .map_err(ErroDeBanco::do_sqlx)?
                    .create_if_missing(true)
                    .busy_timeout(ESPERA_PARA_GRAVAR)
                    .foreign_keys(true);
                let memoria = url.contains(":memory:") || url.contains("mode=memory");
                // O diário WAL (T186): quem lê não espera quem grava, nem o
                // contrário. O `synchronous` segue o FULL de sempre: o que
                // foi confirmado sobrevive a uma queda de energia. O modo
                // fica gravado no arquivo, e um banco só de leitura não o
                // troca.
                let opcoes = if memoria || url.contains("mode=ro") || url.contains("immutable=") {
                    opcoes
                } else {
                    opcoes.journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
                };
                let pool = if memoria {
                    sqlx::sqlite::SqlitePoolOptions::new()
                        .max_connections(1)
                        .min_connections(1)
                        .idle_timeout(None)
                        .max_lifetime(None)
                } else {
                    sqlx::sqlite::SqlitePoolOptions::new().max_connections(tamanho)
                };
                let arquivo = opcoes.get_filename().to_path_buf();
                let pool = pool.connect_with(opcoes).await.map_err(ErroDeBanco::do_sqlx)?;
                Ok(Banco::Sqlite(pool, if memoria { Fila::default() } else { fila_do_arquivo(&arquivo) }))
            }
            #[allow(unreachable_patterns)]
            outro => Err(ErroDeBanco::Configuracao(format!(
                "o banco '{}' não entrou neste build: acrescente \"{}\" em `bancos`, na seção \
                 [web] do titan.toml.",
                outro.nome(),
                outro.nome()
            ))),
        }
    }

    pub fn dialeto(&self) -> Dialeto {
        match *self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(_) => Dialeto::Postgres,
            #[cfg(feature = "mysql")]
            Banco::Mysql(_) => Dialeto::Mysql,
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(..) => Dialeto::Sqlite,
        }
    }

    /// Executa e devolve quantas linhas foram afetadas. Dentro de
    /// [`crate::transacao`], vai pela transação da tarefa (T152).
    pub async fn executa(&self, sql: &Sql) -> Result<u64, ErroDeBanco> {
        if let Some(celula) = crate::transacao::atual() {
            let mut guarda = celula.lock().await;
            if let Some(aberta) = guarda.as_mut().filter(|a| a.dialeto() == self.dialeto()) {
                return aberta.executa(sql).await;
            }
        }
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => pg::executa(p, sql).await,
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => my::executa(p, sql).await,
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, fila) => {
                let _vez = vez(fila).await;
                lite::executa(p, sql).await
            }
        }
    }

    /// Executa uma DDL ou outro comando sem parâmetros (migrações, T153).
    pub async fn executa_texto(&self, texto: &str) -> Result<u64, ErroDeBanco> {
        self.executa(&Sql {
            texto: texto.to_string(),
            parametros: Vec::new(),
        })
        .await
    }

    /// As linhas de um `SELECT`.
    pub async fn busca(&self, sql: &Sql) -> Result<Vec<Linha>, ErroDeBanco> {
        if let Some(celula) = crate::transacao::atual() {
            let mut guarda = celula.lock().await;
            if let Some(aberta) = guarda.as_mut().filter(|a| a.dialeto() == self.dialeto()) {
                return aberta.busca(sql).await;
            }
        }
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => pg::busca(p, sql).await,
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => my::busca(p, sql).await,
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, _) => lite::busca(p, sql).await,
        }
    }

    /// Um `INSERT` de [`crate::Insercao`]: devolve o `id` gerado.
    pub async fn insere(&self, sql: &Sql) -> Result<i64, ErroDeBanco> {
        if let Some(celula) = crate::transacao::atual() {
            let mut guarda = celula.lock().await;
            if let Some(aberta) = guarda.as_mut().filter(|a| a.dialeto() == self.dialeto()) {
                return aberta.insere(sql).await;
            }
        }
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => pg::insere(p, sql).await,
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => my::insere(p, sql).await,
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, fila) => {
                let _vez = vez(fila).await;
                lite::insere(p, sql).await
            }
        }
    }

    /// Abre uma transação numa conexão do pool. No SQLite, `BEGIN
    /// IMMEDIATE`: a transação de quem escreve pega a trava de escrita na
    /// hora, e duas requisições que leem e depois escrevem esperam a vez
    /// em vez de uma delas falhar com "database is locked". A vez, na fila do
    /// processo, fica com a transação até ela acabar.
    pub(crate) async fn abre_transacao(&self) -> Result<crate::transacao::Aberta, ErroDeBanco> {
        use crate::transacao::Aberta;
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => p.begin().await.map(Aberta::Postgres),
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => p.begin().await.map(Aberta::Mysql),
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, fila) => {
                let vez = vez(fila).await;
                p.begin_with("BEGIN IMMEDIATE").await.map(|t| Aberta::Sqlite(t, vez))
            }
        }
        .map_err(ErroDeBanco::do_sqlx)
    }

    /// Fecha o pool, esperando as conexões em uso.
    pub async fn fecha(&self) {
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => p.close().await,
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => p.close().await,
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, _) => p.close().await,
        }
    }
}

/// Uma conexão do pool, só de quem a pegou: as migrações (T153) rodam numa
/// conexão só, com o `BEGIN`, o `PRAGMA` e as travas valendo para ela.
pub(crate) enum Conexao {
    #[cfg(feature = "postgres")]
    Postgres(sqlx::pool::PoolConnection<sqlx::Postgres>),
    #[cfg(feature = "mysql")]
    Mysql(sqlx::pool::PoolConnection<sqlx::MySql>),
    #[cfg(feature = "sqlite")]
    Sqlite(sqlx::pool::PoolConnection<sqlx::Sqlite>),
}

impl Banco {
    pub(crate) async fn conexao(&self) -> Result<Conexao, ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Banco::Postgres(p) => p.acquire().await.map(Conexao::Postgres),
            #[cfg(feature = "mysql")]
            Banco::Mysql(p) => p.acquire().await.map(Conexao::Mysql),
            #[cfg(feature = "sqlite")]
            Banco::Sqlite(p, _) => p.acquire().await.map(Conexao::Sqlite),
        }
        .map_err(ErroDeBanco::do_sqlx)
    }
}

impl Conexao {
    /// Um comando sem parâmetros, pelo protocolo simples: a DDL não passa
    /// por `PREPARE` (o MySQL não prepara toda DDL) nem fica no cache de
    /// comandos da conexão.
    pub(crate) async fn executa_texto(&mut self, texto: &str) -> Result<(), ErroDeBanco> {
        let q = sqlx::raw_sql(sqlx::AssertSqlSafe(texto.to_string()));
        match self {
            #[cfg(feature = "postgres")]
            Conexao::Postgres(c) => q.execute(&mut **c).await.map(|_| ()),
            #[cfg(feature = "mysql")]
            Conexao::Mysql(c) => q.execute(&mut **c).await.map(|_| ()),
            #[cfg(feature = "sqlite")]
            Conexao::Sqlite(c) => q.execute(&mut **c).await.map(|_| ()),
        }
        .map_err(ErroDeBanco::do_sqlx)
    }

    pub(crate) async fn executa(&mut self, sql: &Sql) -> Result<u64, ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Conexao::Postgres(c) => pg::executa(&mut **c, sql).await,
            #[cfg(feature = "mysql")]
            Conexao::Mysql(c) => my::executa(&mut **c, sql).await,
            #[cfg(feature = "sqlite")]
            Conexao::Sqlite(c) => lite::executa(&mut **c, sql).await,
        }
    }

    pub(crate) async fn busca(&mut self, sql: &Sql) -> Result<Vec<Linha>, ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Conexao::Postgres(c) => pg::busca(&mut **c, sql).await,
            #[cfg(feature = "mysql")]
            Conexao::Mysql(c) => my::busca(&mut **c, sql).await,
            #[cfg(feature = "sqlite")]
            Conexao::Sqlite(c) => lite::busca(&mut **c, sql).await,
        }
    }
}

/// A transação aberta executa pelos mesmos caminhos do pool.
impl crate::transacao::Aberta {
    pub(crate) async fn executa(&mut self, sql: &Sql) -> Result<u64, ErroDeBanco> {
        use crate::transacao::Aberta;
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(t) => pg::executa(&mut **t, sql).await,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(t) => my::executa(&mut **t, sql).await,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(t, _) => lite::executa(&mut **t, sql).await,
        }
    }

    pub(crate) async fn busca(&mut self, sql: &Sql) -> Result<Vec<Linha>, ErroDeBanco> {
        use crate::transacao::Aberta;
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(t) => pg::busca(&mut **t, sql).await,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(t) => my::busca(&mut **t, sql).await,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(t, _) => lite::busca(&mut **t, sql).await,
        }
    }

    pub(crate) async fn insere(&mut self, sql: &Sql) -> Result<i64, ErroDeBanco> {
        use crate::transacao::Aberta;
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(t) => pg::insere(&mut **t, sql).await,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(t) => my::insere(&mut **t, sql).await,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(t, _) => lite::insere(&mut **t, sql).await,
        }
    }
}

impl Linha {
    /// A coluna `i` (a partir de 0), lida como o `tipo` pede.
    pub fn valor(&self, i: usize, tipo: TipoDb) -> Result<Valor, ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Linha::Postgres(l) => pg::le(l, i, tipo),
            #[cfg(feature = "mysql")]
            Linha::Mysql(l) => my::le(l, i, tipo),
            #[cfg(feature = "sqlite")]
            Linha::Sqlite(l) => lite::le(l, i, tipo),
        }
    }

    /// A linha inteira, coluna a coluna.
    pub fn valores(&self, tipos: &[TipoDb]) -> Result<Vec<Valor>, ErroDeBanco> {
        tipos
            .iter()
            .enumerate()
            .map(|(i, t)| self.valor(i, *t))
            .collect()
    }
}

/// A conversão das datas e do decimal para os tipos do sqlx (Postgres e
/// MySQL).
#[cfg(any(feature = "postgres", feature = "mysql"))]
mod nativo {
    use titan_runtime::{Data, DataHora, Decimal};

    use crate::ErroDeBanco;

    /// 1970-01-01 no dia juliano.
    const JULIANO_1970: i64 = 2_440_588;

    pub fn data(d: Data) -> Result<time::Date, ErroDeBanco> {
        i32::try_from(d.dias() + JULIANO_1970)
            .ok()
            .and_then(|j| time::Date::from_julian_day(j).ok())
            .ok_or_else(|| ErroDeBanco::Valor(format!("a data {d} não cabe no banco.")))
    }

    pub fn de_data(d: time::Date) -> Result<Data, ErroDeBanco> {
        Data::de_dias(i64::from(d.to_julian_day()) - JULIANO_1970).ok_or_else(|| {
            ErroDeBanco::Valor(format!("o banco devolveu a data {d}, fora de 0001..9999."))
        })
    }

    pub fn data_hora(t: DataHora) -> Result<time::OffsetDateTime, ErroDeBanco> {
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(t.ms()) * 1_000_000)
            .map_err(|_| ErroDeBanco::Valor(format!("a data e hora {t} não cabe no banco.")))
    }

    pub fn de_data_hora(t: time::OffsetDateTime) -> Result<DataHora, ErroDeBanco> {
        let ms = t.unix_timestamp_nanos().div_euclid(1_000_000);
        i64::try_from(ms)
            .ok()
            .and_then(DataHora::de_ms)
            .ok_or_else(|| {
                ErroDeBanco::Valor(format!(
                    "o banco devolveu a data e hora {t}, fora da faixa."
                ))
            })
    }

    pub fn decimal(mantissa: i128, casas: u32) -> Result<rust_decimal::Decimal, ErroDeBanco> {
        rust_decimal::Decimal::try_from_i128_with_scale(mantissa, casas).map_err(|_| {
            ErroDeBanco::Valor(format!(
                "{} não cabe no decimal do banco (28 dígitos).",
                Decimal::lit(mantissa, casas)
            ))
        })
    }

    pub fn de_decimal(
        d: rust_decimal::Decimal,
        casas: Option<u32>,
    ) -> Result<Decimal, ErroDeBanco> {
        let lido = crate::tipos::de_escalado(d.mantissa(), d.scale())?;
        // A soma do MySQL e a do Postgres podem voltar com outra escala: o
        // valor é o mesmo, nas casas da coluna.
        match casas {
            Some(c) if c != d.scale() => {
                crate::tipos::de_escalado(crate::tipos::escalado(&lido, c, "a coluna")?, c)
            }
            _ => Ok(lido),
        }
    }
}

#[cfg(feature = "postgres")]
mod pg {
    use sqlx::Row;
    use sqlx::postgres::{PgArguments, PgRow};
    use sqlx::query::Query;

    use super::nativo;
    use crate::tipos::Param;
    use crate::{ErroDeBanco, Sql, TipoDb, Valor};

    pub async fn executa<'c>(e: impl sqlx::postgres::PgExecutor<'c>, sql: &Sql) -> Result<u64, ErroDeBanco> {
        consulta(sql)?
            .execute(e)
            .await
            .map(|r| r.rows_affected())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn busca<'c>(
        e: impl sqlx::postgres::PgExecutor<'c>,
        sql: &Sql,
    ) -> Result<Vec<super::Linha>, ErroDeBanco> {
        consulta(sql)?
            .fetch_all(e)
            .await
            .map(|ls| ls.into_iter().map(super::Linha::Postgres).collect())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn insere<'c>(e: impl sqlx::postgres::PgExecutor<'c>, sql: &Sql) -> Result<i64, ErroDeBanco> {
        let linha = consulta(sql)?.fetch_one(e).await.map_err(ErroDeBanco::do_sqlx)?;
        linha.try_get::<i64, _>(0).map_err(ErroDeBanco::do_sqlx)
    }

    pub fn consulta(sql: &Sql) -> Result<Query<'_, sqlx::Postgres, PgArguments>, ErroDeBanco> {
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.texto.as_str()));
        for p in &sql.parametros {
            q = match p {
                Param::Nulo(t) => match t {
                    TipoDb::Id | TipoDb::Inteiro => q.bind(None::<i64>),
                    TipoDb::Float => q.bind(None::<f64>),
                    TipoDb::Decimal { .. } => q.bind(None::<rust_decimal::Decimal>),
                    TipoDb::Texto { .. } | TipoDb::Enum => q.bind(None::<String>),
                    TipoDb::Booleano => q.bind(None::<bool>),
                    TipoDb::Data => q.bind(None::<time::Date>),
                    TipoDb::DataHora => q.bind(None::<time::OffsetDateTime>),
                },
                Param::Inteiro(n) => q.bind(*n),
                Param::Float(x) => q.bind(*x),
                Param::Texto(s) => q.bind(s.as_str()),
                Param::Booleano(b) => q.bind(*b),
                Param::Decimal { mantissa, casas } => q.bind(nativo::decimal(*mantissa, *casas)?),
                Param::Data(d) => q.bind(nativo::data(*d)?),
                Param::DataHora(t) => q.bind(nativo::data_hora(*t)?),
            };
        }
        Ok(q)
    }

    pub fn le(l: &PgRow, i: usize, tipo: TipoDb) -> Result<Valor, ErroDeBanco> {
        let e = ErroDeBanco::do_sqlx;
        Ok(match tipo {
            TipoDb::Id | TipoDb::Inteiro => l
                .try_get::<Option<i64>, _>(i)
                .map_err(e)?
                .map(Valor::Inteiro),
            TipoDb::Float => l.try_get::<Option<f64>, _>(i).map_err(e)?.map(Valor::Float),
            TipoDb::Texto { .. } | TipoDb::Enum => l
                .try_get::<Option<String>, _>(i)
                .map_err(e)?
                .map(Valor::Texto),
            TipoDb::Booleano => l
                .try_get::<Option<bool>, _>(i)
                .map_err(e)?
                .map(Valor::Booleano),
            TipoDb::Decimal { casas } => match l
                .try_get::<Option<rust_decimal::Decimal>, _>(i)
                .map_err(e)?
            {
                Some(d) => Some(Valor::Decimal(nativo::de_decimal(d, Some(casas))?)),
                None => None,
            },
            TipoDb::Data => match l.try_get::<Option<time::Date>, _>(i).map_err(e)? {
                Some(d) => Some(Valor::Data(nativo::de_data(d)?)),
                None => None,
            },
            TipoDb::DataHora => match l.try_get::<Option<time::OffsetDateTime>, _>(i).map_err(e)? {
                Some(t) => Some(Valor::DataHora(nativo::de_data_hora(t)?)),
                None => None,
            },
        }
        .unwrap_or(Valor::Nulo))
    }
}

#[cfg(feature = "mysql")]
mod my {
    use sqlx::Row;
    use sqlx::mysql::{MySqlArguments, MySqlRow};
    use sqlx::query::Query;

    use super::nativo;
    use crate::tipos::Param;
    use crate::{ErroDeBanco, Sql, TipoDb, Valor};

    /// O `DATETIME` do MySQL não tem fuso: guarda o UTC.
    fn utc(t: time::OffsetDateTime) -> time::PrimitiveDateTime {
        let t = t.to_offset(time::UtcOffset::UTC);
        time::PrimitiveDateTime::new(t.date(), t.time())
    }

    pub async fn executa<'c>(e: impl sqlx::mysql::MySqlExecutor<'c>, sql: &Sql) -> Result<u64, ErroDeBanco> {
        consulta(sql)?
            .execute(e)
            .await
            .map(|r| r.rows_affected())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn busca<'c>(
        e: impl sqlx::mysql::MySqlExecutor<'c>,
        sql: &Sql,
    ) -> Result<Vec<super::Linha>, ErroDeBanco> {
        consulta(sql)?
            .fetch_all(e)
            .await
            .map(|ls| ls.into_iter().map(super::Linha::Mysql).collect())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn insere<'c>(e: impl sqlx::mysql::MySqlExecutor<'c>, sql: &Sql) -> Result<i64, ErroDeBanco> {
        let r = consulta(sql)?.execute(e).await.map_err(ErroDeBanco::do_sqlx)?;
        i64::try_from(r.last_insert_id())
            .map_err(|_| ErroDeBanco::Banco("o id gerado passa do integer.".into()))
    }

    pub fn consulta(sql: &Sql) -> Result<Query<'_, sqlx::MySql, MySqlArguments>, ErroDeBanco> {
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.texto.as_str()));
        for p in &sql.parametros {
            q = match p {
                Param::Nulo(t) => match t {
                    TipoDb::Id | TipoDb::Inteiro => q.bind(None::<i64>),
                    TipoDb::Float => q.bind(None::<f64>),
                    TipoDb::Decimal { .. } => q.bind(None::<rust_decimal::Decimal>),
                    TipoDb::Texto { .. } | TipoDb::Enum => q.bind(None::<String>),
                    TipoDb::Booleano => q.bind(None::<bool>),
                    TipoDb::Data => q.bind(None::<time::Date>),
                    TipoDb::DataHora => q.bind(None::<time::PrimitiveDateTime>),
                },
                Param::Inteiro(n) => q.bind(*n),
                Param::Float(x) => q.bind(*x),
                Param::Texto(s) => q.bind(s.as_str()),
                Param::Booleano(b) => q.bind(*b),
                Param::Decimal { mantissa, casas } => q.bind(nativo::decimal(*mantissa, *casas)?),
                Param::Data(d) => q.bind(nativo::data(*d)?),
                Param::DataHora(t) => q.bind(utc(nativo::data_hora(*t)?)),
            };
        }
        Ok(q)
    }

    pub fn le(l: &MySqlRow, i: usize, tipo: TipoDb) -> Result<Valor, ErroDeBanco> {
        let e = ErroDeBanco::do_sqlx;
        Ok(match tipo {
            TipoDb::Id | TipoDb::Inteiro => l
                .try_get::<Option<i64>, _>(i)
                .map_err(e)?
                .map(Valor::Inteiro),
            TipoDb::Float => l.try_get::<Option<f64>, _>(i).map_err(e)?.map(Valor::Float),
            TipoDb::Texto { .. } | TipoDb::Enum => l
                .try_get::<Option<String>, _>(i)
                .map_err(e)?
                .map(Valor::Texto),
            TipoDb::Booleano => l
                .try_get::<Option<bool>, _>(i)
                .map_err(e)?
                .map(Valor::Booleano),
            TipoDb::Decimal { casas } => match l
                .try_get::<Option<rust_decimal::Decimal>, _>(i)
                .map_err(e)?
            {
                Some(d) => Some(Valor::Decimal(nativo::de_decimal(d, Some(casas))?)),
                None => None,
            },
            TipoDb::Data => match l.try_get::<Option<time::Date>, _>(i).map_err(e)? {
                Some(d) => Some(Valor::Data(nativo::de_data(d)?)),
                None => None,
            },
            TipoDb::DataHora => match l
                .try_get::<Option<time::PrimitiveDateTime>, _>(i)
                .map_err(e)?
            {
                Some(t) => Some(Valor::DataHora(nativo::de_data_hora(t.assume_utc())?)),
                None => None,
            },
        }
        .unwrap_or(Valor::Nulo))
    }
}

#[cfg(feature = "sqlite")]
mod lite {
    use sqlx::Row;
    use sqlx::query::Query;
    use sqlx::sqlite::{SqliteArguments, SqliteRow};
    use titan_runtime::{Data, DataHora};

    use crate::tipos::{Param, de_escalado};
    use crate::{ErroDeBanco, Sql, TipoDb, Valor};

    pub async fn executa<'c>(e: impl sqlx::sqlite::SqliteExecutor<'c>, sql: &Sql) -> Result<u64, ErroDeBanco> {
        consulta(sql)
            .execute(e)
            .await
            .map(|r| r.rows_affected())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn busca<'c>(
        e: impl sqlx::sqlite::SqliteExecutor<'c>,
        sql: &Sql,
    ) -> Result<Vec<super::Linha>, ErroDeBanco> {
        consulta(sql)
            .fetch_all(e)
            .await
            .map(|ls| ls.into_iter().map(super::Linha::Sqlite).collect())
            .map_err(ErroDeBanco::do_sqlx)
    }

    pub async fn insere<'c>(e: impl sqlx::sqlite::SqliteExecutor<'c>, sql: &Sql) -> Result<i64, ErroDeBanco> {
        use sqlx::Row;
        let linha = consulta(sql).fetch_one(e).await.map_err(ErroDeBanco::do_sqlx)?;
        linha.try_get::<i64, _>(0).map_err(ErroDeBanco::do_sqlx)
    }

    pub fn consulta(sql: &Sql) -> Query<'_, sqlx::Sqlite, SqliteArguments> {
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.texto.as_str()));
        for p in &sql.parametros {
            q = match p {
                Param::Nulo(t) => match t {
                    TipoDb::Float => q.bind(None::<f64>),
                    TipoDb::Texto { .. } | TipoDb::Enum | TipoDb::Data => q.bind(None::<String>),
                    TipoDb::Booleano => q.bind(None::<bool>),
                    _ => q.bind(None::<i64>),
                },
                Param::Inteiro(n) => q.bind(*n),
                Param::Float(x) => q.bind(*x),
                Param::Texto(s) => q.bind(s.as_str()),
                Param::Booleano(b) => q.bind(*b),
                // `para_param` já converteu os três no SQLite.
                Param::Decimal { .. } | Param::Data(_) | Param::DataHora(_) => {
                    unreachable!("parâmetro do SQLite fora da forma do SQLite: {p:?}")
                }
            };
        }
        q
    }

    pub fn le(l: &SqliteRow, i: usize, tipo: TipoDb) -> Result<Valor, ErroDeBanco> {
        let e = ErroDeBanco::do_sqlx;
        Ok(match tipo {
            TipoDb::Id | TipoDb::Inteiro => l
                .try_get::<Option<i64>, _>(i)
                .map_err(e)?
                .map(Valor::Inteiro),
            TipoDb::Float => l.try_get::<Option<f64>, _>(i).map_err(e)?.map(Valor::Float),
            TipoDb::Texto { .. } | TipoDb::Enum => l
                .try_get::<Option<String>, _>(i)
                .map_err(e)?
                .map(Valor::Texto),
            TipoDb::Booleano => l
                .try_get::<Option<bool>, _>(i)
                .map_err(e)?
                .map(Valor::Booleano),
            TipoDb::Decimal { casas } => match l.try_get::<Option<i64>, _>(i).map_err(e)? {
                Some(m) => Some(Valor::Decimal(de_escalado(i128::from(m), casas)?)),
                None => None,
            },
            TipoDb::Data => match l.try_get::<Option<String>, _>(i).map_err(e)? {
                Some(s) => Some(Valor::Data(Data::de_texto(&s).ok_or_else(|| {
                    ErroDeBanco::Valor(format!("o banco devolveu \"{s}\" numa coluna data."))
                })?)),
                None => None,
            },
            TipoDb::DataHora => match l.try_get::<Option<i64>, _>(i).map_err(e)? {
                Some(ms) => Some(Valor::DataHora(DataHora::de_ms(ms).ok_or_else(|| {
                    ErroDeBanco::Valor(format!(
                        "o banco devolveu {ms} ms, fora da faixa da data_hora."
                    ))
                })?)),
                None => None,
            },
        }
        .unwrap_or(Valor::Nulo))
    }
}
