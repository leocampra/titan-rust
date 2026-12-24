//! A transação de uma tarefa (T152).
//!
//! [`transacao`] abre uma transação no banco do processo e roda o futuro
//! dentro dela: toda operação do `titan-db` feita **na mesma tarefa** passa
//! pela transação, sem que o código gerado leve uma conexão de função em
//! função. Ela guarda a transação num `task_local`; [`crate::Banco`] olha
//! ali antes de pedir uma conexão ao pool.
//!
//! - `Ok` confirma, e um erro na confirmação vira o erro do futuro;
//! - `Err` desfaz;
//! - um `panic` (o `abortar` do servidor, um erro de execução) desmonta o
//!   futuro, e a transação, largada sem confirmar, é desfeita pelo sqlx na
//!   volta da conexão ao pool.
//!
//! O servidor gerado põe a rota cujo controlador escreve aqui dentro, e
//! **dentro** do lock do estado do módulo: se a confirmação falhar, o
//! estado também volta ao que era antes da requisição.
//!
//! Uma transação dentro de outra é a de fora: o futuro só roda.

use std::future::Future;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::{Banco, Dialeto, ErroDeBanco};

/// Uma transação aberta, de qualquer banco.
pub enum Aberta {
    #[cfg(feature = "postgres")]
    Postgres(sqlx::Transaction<'static, sqlx::Postgres>),
    #[cfg(feature = "mysql")]
    Mysql(sqlx::Transaction<'static, sqlx::MySql>),
    #[cfg(feature = "sqlite")]
    Sqlite(sqlx::Transaction<'static, sqlx::Sqlite>, crate::banco::Vez),
}

/// Onde a tarefa guarda a transação. `None` depois de confirmada ou
/// desfeita.
pub(crate) type Celula = Arc<Mutex<Option<Aberta>>>;

tokio::task_local! {
    static TRANSACAO: Celula;
}

/// A transação da tarefa atual, se ela está dentro de [`transacao`].
pub(crate) fn atual() -> Option<Celula> {
    TRANSACAO.try_with(Arc::clone).ok()
}

/// `true` dentro de [`transacao`].
pub fn em_transacao() -> bool {
    atual().is_some()
}

/// Roda `futuro` numa transação de `b`: confirma no `Ok`, desfaz no `Err`.
pub async fn transacao_em<T, E: From<ErroDeBanco>>(
    b: &Banco,
    futuro: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    if em_transacao() {
        return futuro.await;
    }
    let celula: Celula = Arc::new(Mutex::new(Some(b.abre_transacao().await?)));
    let resultado = TRANSACAO.scope(Arc::clone(&celula), futuro).await;
    let aberta = celula.lock().await.take();
    match (resultado, aberta) {
        (Ok(valor), Some(aberta)) => {
            aberta.confirma().await?;
            Ok(valor)
        }
        (Err(erro), Some(aberta)) => {
            // O erro que conta é o do futuro; o do `ROLLBACK`, se houver,
            // some com a conexão.
            let _ = aberta.desfaz().await;
            Err(erro)
        }
        (resultado, None) => resultado,
    }
}

/// [`transacao_em`] no banco do processo.
pub async fn transacao<T, E: From<ErroDeBanco>>(
    futuro: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    transacao_em(crate::banco().await?, futuro).await
}

impl Aberta {
    pub(crate) fn dialeto(&self) -> Dialeto {
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(_) => Dialeto::Postgres,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(_) => Dialeto::Mysql,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(..) => Dialeto::Sqlite,
        }
    }

    async fn confirma(self) -> Result<(), ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(t) => t.commit().await,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(t) => t.commit().await,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(t, _vez) => t.commit().await,
        }
        .map_err(ErroDeBanco::do_sqlx)
    }

    async fn desfaz(self) -> Result<(), ErroDeBanco> {
        match self {
            #[cfg(feature = "postgres")]
            Aberta::Postgres(t) => t.rollback().await,
            #[cfg(feature = "mysql")]
            Aberta::Mysql(t) => t.rollback().await,
            #[cfg(feature = "sqlite")]
            Aberta::Sqlite(t, _vez) => t.rollback().await,
        }
        .map_err(ErroDeBanco::do_sqlx)
    }
}
