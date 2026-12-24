//! Os trabalhadores e o agendador num SQLite de verdade: a tarefa que dá
//! certo, a que falha e volta, a que entra em pânico, a que outra tarefa põe
//! na fila, a agendada e a parada.
//!
//! Um teste só: o banco é o do processo (`TITAN_BANCO_URL`).

use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::time::{Duration, Instant};

use titan_db::{Banco, Sql, TipoDb, Valor};
use titan_tarefas::{Andamento, Quando, Tarefa, Tomada, argumentos, conclui, poe};

static SOMA: AtomicI64 = AtomicI64::new(0);
static FALHAS: AtomicI64 = AtomicI64::new(0);
static BATIDAS: AtomicI64 = AtomicI64::new(0);

/// Como o código gerado: protegida, com a saída da fila na transação.
fn soma(t: Tomada) -> Andamento {
    Box::pin(titan_web::protegido(async move {
        let (a, b) = argumentos::<(i64, Option<i64>)>(&t)?;
        titan_db::transacao(async move {
            SOMA.fetch_add(a + b.unwrap_or(0), SeqCst);
            if a > 0 {
                poe("soma", format!("[{}, null]", a - 1)).await?;
            }
            conclui(&t).await
        })
        .await
    }))
}

/// Falha na primeira vez; o que ela pôs na fila é desfeito junto.
fn instavel(t: Tomada) -> Andamento {
    Box::pin(titan_web::protegido(async move {
        titan_db::transacao(async move {
            if FALHAS.fetch_add(1, SeqCst) == 0 {
                poe("soma", "[1000, null]".into()).await?;
                return Err(titan_runtime::Erro::novo("fora do ar"));
            }
            conclui(&t).await
        })
        .await
    }))
}

fn panico(_: Tomada) -> Andamento {
    Box::pin(titan_web::protegido(async move { panic!("quebrou") }))
}

fn bate(t: Tomada) -> Andamento {
    Box::pin(titan_web::protegido(async move {
        BATIDAS.fetch_add(1, SeqCst);
        conclui(&t).await
    }))
}

static TAREFAS: &[Tarefa] = &[
    Tarefa { nome: "soma", quando: Quando::Fila, roda: soma },
    Tarefa { nome: "instavel", quando: Quando::Fila, roda: instavel },
    Tarefa { nome: "panico", quando: Quando::Fila, roda: panico },
    Tarefa { nome: "a_cada 1s bate", quando: Quando::ACada(1), roda: bate },
];

async fn conta(b: &Banco, filtro: &str) -> i64 {
    let s = Sql { texto: format!("SELECT COUNT(*) FROM titan_tarefas WHERE {filtro}"), parametros: Vec::new() };
    match b.busca(&s).await.unwrap()[0].valor(0, TipoDb::Inteiro).unwrap() {
        Valor::Inteiro(n) => n,
        outro => panic!("{outro:?}"),
    }
}

async fn ate(o_que: &str, mut vale: impl AsyncFnMut() -> bool) {
    let inicio = Instant::now();
    while !vale().await {
        assert!(inicio.elapsed() < Duration::from_secs(20), "não aconteceu: {o_que}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trabalham_agendam_e_param() {
    let dir = std::env::temp_dir().join(format!("titan-tarefas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: antes de qualquer leitura do ambiente; o teste é um só.
    unsafe {
        std::env::set_var("TITAN_BANCO_URL", format!("sqlite://{}", dir.join("t.db").display()));
        std::env::set_var("TITAN_TRABALHADORES", "2");
    }
    titan_runtime::ativar_modo_servidor();
    let erro = titan_tarefas::confere().await.expect_err("sem a fila");
    assert!(erro.contains("a fila de tarefas ainda não está no banco"), "{erro}");
    let b = titan_db::banco().await.unwrap();
    titan_db::fila::cria_em(b).await.unwrap();
    titan_tarefas::confere().await.expect("com a fila");

    poe("soma", "[3, 10]".into()).await.unwrap();
    poe("instavel", "[]".into()).await.unwrap();
    poe("panico", "[]".into()).await.unwrap();
    poe("soma", "[\"três\", null]".into()).await.unwrap();
    poe("sumiu", "[]".into()).await.unwrap();
    let fundo = tokio::spawn(titan_tarefas::trabalha(TAREFAS));

    // 3 + 10, e as que cada uma põe na fila: 2, 1 e 0.
    ate("a soma", async || SOMA.load(SeqCst) == 16).await;
    ate("as três falhas", async || conta(b, "erro IS NOT NULL AND falhou_em IS NULL").await == 3).await;
    // A `soma` de 1000 foi desfeita com a `instavel`.
    ate("a fila das somas vazia", async || conta(b, "nome = 'soma' AND erro IS NULL").await == 0).await;
    assert_eq!(SOMA.load(SeqCst), 16);
    // A que o programa não conhece fica para quem a conhece.
    assert_eq!(conta(b, "nome = 'sumiu' AND tentativas = 0").await, 1);

    // O prazo da próxima tentativa vence: a instável dá certo.
    b.executa_texto("UPDATE titan_tarefas SET rodar_em = 0 WHERE nome <> 'sumiu'").await.unwrap();
    ate("a segunda vez", async || FALHAS.load(SeqCst) == 2 && conta(b, "nome = 'instavel'").await == 0).await;
    ate("a segunda falha", async || conta(b, "tentativas = 2 AND erro IS NOT NULL").await == 2).await;
    b.executa_texto("UPDATE titan_tarefas SET rodar_em = 0 WHERE nome <> 'sumiu'").await.unwrap();
    ate("a desistência", async || conta(b, "falhou_em IS NOT NULL").await == 2).await;

    // O processo que morreu em todas as tentativas não a deixa rodando.
    b.executa_texto(
        "INSERT INTO titan_tarefas (nome, argumentos, criada_em, rodar_em, tentativas) VALUES ('soma', '[500, null]', 0, 0, 3)",
    )
    .await
    .unwrap();
    ate("a desistência sem rodar", async || conta(b, "falhou_em IS NOT NULL").await == 3).await;
    assert_eq!(SOMA.load(SeqCst), 16);

    // A agendada, a cada segundo.
    ate("duas batidas", async || BATIDAS.load(SeqCst) >= 2).await;

    // Sem a parada, os trabalhadores seguem.
    assert!(!fundo.is_finished());
    fundo.abort();
    std::fs::remove_dir_all(&dir).unwrap();
}
