//! A vez de gravar no SQLite (T198). Ele deixa um gravar por vez e não tem
//! fila: sem uma, com muitos gravando num disco lento, alguém passava do prazo
//! sem ter a vez, e a requisição dava "database is locked".
#![cfg(feature = "sqlite")]

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use titan_db::*;

fn pasta(nome: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("titan-db-vez-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn grava(b: &Banco, n: i64) -> Result<(), ErroDeBanco> {
    b.executa_texto(&format!("INSERT INTO t (n) VALUES ({n})")).await.map(|_| ())
}

async fn ordem_gravada(b: &Banco) -> Vec<i64> {
    let s = Sql { texto: "SELECT n FROM t ORDER BY rowid".into(), parametros: Vec::new() };
    let linhas = b.busca(&s).await.unwrap();
    linhas
        .iter()
        .map(|l| match l.valor(0, TipoDb::Inteiro).unwrap() {
            Valor::Inteiro(n) => n,
            outro => panic!("{outro:?}"),
        })
        .collect()
}

/// Trinta gravações pedidas juntas, por dois pools do mesmo arquivo (escrito de
/// dois jeitos), umas em transação e outras soltas: saem na ordem em que
/// chegaram. Quem lê não espera a vez.
#[tokio::test(flavor = "current_thread")]
async fn quem_chega_antes_grava_antes() {
    let dir = pasta("ordem");
    let a = Banco::conecta(&format!("sqlite://{}", dir.join("b.db").display()), 4).await.unwrap();
    let b = Banco::conecta(&format!("sqlite://{}/./b.db", dir.display()), 4).await.unwrap();
    a.executa_texto("CREATE TABLE t (n INTEGER)").await.unwrap();

    let gravacoes = (0..30i64).map(|n| {
        let banco = if n % 2 == 0 { &a } else { &b };
        async move {
            if n % 3 == 0 {
                return grava(banco, n).await;
            }
            transacao_em(banco, async {
                // A leitura por fora não entra na fila.
                tokio::time::timeout(Duration::from_secs(5), ordem_gravada(banco)).await.expect("a leitura esperou");
                tokio::time::sleep(Duration::from_millis(3)).await;
                grava(banco, n).await
            })
            .await
        }
    });
    let mut tarefas: Vec<_> = gravacoes.map(Box::pin).collect();
    let feitas = RefCell::new(0);
    std::future::poll_fn(|cx| {
        // Todas são chamadas na ordem, a cada volta: é a ordem de chegada.
        tarefas.retain_mut(|t| match t.as_mut().poll(cx) {
            std::task::Poll::Ready(r) => {
                r.unwrap();
                *feitas.borrow_mut() += 1;
                false
            }
            std::task::Poll::Pending => true,
        });
        if tarefas.is_empty() { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }
    })
    .await;
    assert_eq!(*feitas.borrow(), 30);
    assert_eq!(ordem_gravada(&a).await, (0..30).collect::<Vec<i64>>());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A requisição cancelada no meio (o navegador fechou) e a que falhou devolvem
/// a vez, e o que gravaram se desfaz.
#[tokio::test(flavor = "current_thread")]
async fn a_transacao_largada_devolve_a_vez() {
    let dir = pasta("largada");
    let b = Banco::conecta(&format!("sqlite://{}", dir.join("b.db").display()), 4).await.unwrap();
    b.executa_texto("CREATE TABLE t (n INTEGER)").await.unwrap();

    let presa = transacao_em(&b, async {
        grava(&b, 1).await?;
        std::future::pending::<()>().await;
        Ok::<(), ErroDeBanco>(())
    });
    assert!(tokio::time::timeout(Duration::from_millis(100), presa).await.is_err());
    let falhou = transacao_em(&b, async {
        grava(&b, 2).await?;
        Err::<(), _>(ErroDeBanco::Configuracao("de propósito".into()))
    });
    assert!(falhou.await.is_err());

    tokio::time::timeout(Duration::from_secs(5), grava(&b, 3)).await.expect("a vez não voltou").unwrap();
    assert_eq!(ordem_gravada(&b).await, [3]);
    std::fs::remove_dir_all(&dir).unwrap();
}
