//! A fila de tarefas (T178) e a vez das agendadas (T179) contra bancos de
//! verdade: a transação que não confirma, quem toma, o prazo, as tentativas,
//! dois trabalhadores ao mesmo tempo e duas réplicas na mesma vez.
//!
//! O SQLite (num arquivo temporário) roda sempre; o Postgres e o MySQL, com
//! `TITAN_TESTE_POSTGRES` e `TITAN_TESTE_MYSQL` (bancos descartáveis: as
//! tabelas `titan_tarefas` e `titan_agenda` são apagadas).

use titan_db::fila::{self, Depois, PRAZO_MS, TENTATIVAS};
use titan_db::*;

const T0: i64 = 1_797_000_000_000;

async fn conta(b: &Banco, texto: &str) -> i64 {
    let s = Sql { texto: texto.into(), parametros: Vec::new() };
    match b.busca(&s).await.unwrap()[0].valor(0, TipoDb::Inteiro).unwrap() {
        Valor::Inteiro(n) => n,
        outro => panic!("{outro:?}"),
    }
}

async fn na_fila(b: &Banco) -> i64 {
    conta(b, "SELECT COUNT(*) FROM titan_tarefas").await
}

async fn roteiro(b: Banco, outra: Banco) {
    let nome = b.dialeto().nome();
    for t in ["titan_tarefas", "titan_agenda"] {
        b.executa_texto(&format!("DROP TABLE IF EXISTS {t}")).await.unwrap();
    }
    assert!(!fila::existe_em(&b).await.unwrap());
    assert!(fila::cria_em(&b).await.unwrap(), "{nome}: cria");
    assert!(!fila::cria_em(&b).await.unwrap(), "{nome}: já existia");
    assert!(fila::existe_em(&b).await.unwrap());

    // Vazia, e sem nome nenhum.
    assert_eq!(fila::toma_em(&b, &["avisa"], T0).await.unwrap(), None);
    assert_eq!(fila::toma_em(&b, &[], T0).await.unwrap(), None);

    // Na transação: o `Err` desfaz a tarefa, o `Ok` a deixa.
    let r: Result<(), ErroDeBanco> = transacao_em(&b, async {
        fila::poe_em(&b, "avisa", "[1]", T0).await?;
        Err(ErroDeBanco::Valor("não deu".into()))
    })
    .await;
    assert!(r.is_err());
    assert_eq!(na_fila(&b).await, 0, "{nome}: desfeita");
    let longo = format!("[\"{}\"]", "á'\\\"?$1".repeat(20_000).replace('\\', "\\\\").replace('"', "\\\""));
    let r: Result<(), ErroDeBanco> = transacao_em(&b, async { fila::poe_em(&b, "avisa", &longo, T0).await }).await;
    r.unwrap();
    fila::poe_em(&b, "outra", "[]", T0).await.unwrap();

    // Só as conhecidas; a tomada some para os outros até o prazo.
    let t = fila::toma_em(&b, &["avisa", "x"], T0).await.unwrap().expect("a primeira");
    assert_eq!((t.nome.as_str(), t.tentativa), ("avisa", 1));
    assert!(t.argumentos == longo, "{nome}: os argumentos voltam iguais");
    assert_eq!(fila::toma_em(&b, &["avisa"], T0 + PRAZO_MS - 1).await.unwrap(), None);

    // Renovada, o prazo anda. Vencido, outro a toma, e o primeiro não a
    // renova, não a conclui nem registra a falha.
    assert!(fila::renova_em(&b, &t, T0 + 40_000).await.unwrap());
    assert_eq!(fila::toma_em(&b, &["avisa"], T0 + PRAZO_MS).await.unwrap(), None);
    let agora = T0 + 40_000 + PRAZO_MS;
    let t2 = fila::toma_em(&outra, &["avisa"], agora).await.unwrap().expect("venceu");
    assert_eq!((t2.id, t2.tentativa), (t.id, 2));
    assert!(!fila::renova_em(&b, &t, agora).await.unwrap());
    let r: Result<(), ErroDeBanco> = transacao_em(&b, async {
        fila::poe_em(&b, "filha", "[]", T0).await?;
        fila::conclui_em(&b, &t).await
    })
    .await;
    assert!(r.unwrap_err().to_string().contains("já é de outro trabalhador"));
    assert_eq!(conta(&b, "SELECT COUNT(*) FROM titan_tarefas WHERE nome = 'filha'").await, 0, "{nome}: desfeita");
    assert_eq!(fila::falha_em(&b, &t, "x", agora).await.unwrap(), Depois::DeOutro);

    // As falhas: a espera cresce, e a última fica na tabela.
    let Depois::TentaEm(espera) = fila::falha_em(&b, &t2, "SMTP fora", agora).await.unwrap() else {
        panic!("tenta de novo");
    };
    assert_eq!(espera, 300_000);
    assert_eq!(fila::toma_em(&b, &["avisa"], agora + espera - 1).await.unwrap(), None);
    let agora = agora + espera;
    let t3 = fila::toma_em(&b, &["avisa"], agora).await.unwrap().expect("a terceira");
    assert_eq!(t3.tentativa, TENTATIVAS);
    assert_eq!(fila::falha_em(&b, &t3, &"é\0".repeat(5000), agora).await.unwrap(), Depois::Desistiu);
    assert_eq!(fila::toma_em(&b, &["avisa"], agora + 10 * PRAZO_MS).await.unwrap(), None);
    assert_eq!(
        conta(&b, "SELECT COUNT(*) FROM titan_tarefas WHERE falhou_em IS NOT NULL AND erro IS NOT NULL").await,
        1
    );
    fila::poe_em(&b, "avisa", "[]", T0).await.unwrap();
    let t = fila::toma_em(&b, &["avisa"], T0).await.unwrap().unwrap();
    assert_eq!(fila::falha_em(&b, &t, "x", T0).await.unwrap(), Depois::TentaEm(30_000));
    let t = fila::toma_em(&b, &["avisa"], T0 + 30_000).await.unwrap().unwrap();
    fila::conclui_em(&b, &t).await.unwrap();

    // Dois trabalhadores, 40 tarefas: cada uma sai uma vez, em ordem.
    b.executa_texto("DELETE FROM titan_tarefas").await.unwrap();
    for i in 0..40 {
        fila::poe_em(&b, "avisa", &format!("[{i}]"), T0 + i).await.unwrap();
    }
    let esvazia = async |b: &Banco| {
        let mut feitas = Vec::new();
        while let Some(t) = fila::toma_em(b, &["avisa"], T0 + 1000).await.unwrap() {
            fila::conclui_em(b, &t).await.unwrap();
            feitas.push(t.argumentos.trim_matches(['[', ']']).parse::<i64>().unwrap());
        }
        feitas
    };
    let (um, dois) = tokio::join!(esvazia(&b), esvazia(&outra));
    assert!(um.is_sorted() && dois.is_sorted(), "{nome}: {um:?} {dois:?}");
    let mut todas: Vec<i64> = um.iter().chain(&dois).copied().collect();
    todas.sort_unstable();
    assert_eq!(todas, (0..40).collect::<Vec<i64>>(), "{nome}");
    assert_eq!(na_fila(&b).await, 0);

    // A agenda: a primeira vez só marca; depois, cada vez é de uma réplica.
    let vez = "a_cada 1h limpa";
    let duas = async |instante: i64| {
        let (a, c) = tokio::join!(fila::agenda_em(&b, vez, instante, T0), fila::agenda_em(&outra, vez, instante, T0));
        (a.unwrap() as i64) + (c.unwrap() as i64)
    };
    assert_eq!(duas(T0).await, 0, "{nome}: a estreia não roda");
    for i in 1..=5 {
        assert_eq!(duas(T0 + i * 1000).await, 1, "{nome}: vez {i}");
        assert_eq!(na_fila(&b).await, i);
    }
    assert!(!fila::agenda_em(&b, vez, T0 + 1000, T0).await.unwrap(), "{nome}: uma vez antiga não volta");
    let t = fila::toma_em(&b, &[vez], T0).await.unwrap().unwrap();
    assert_eq!(t.argumentos, "[]");

    for t in ["titan_tarefas", "titan_agenda"] {
        b.executa_texto(&format!("DROP TABLE {t}")).await.unwrap();
    }
    eprintln!("fila conferida no {nome}.");
}

/// Duas réplicas com dois trabalhadores cada, enquanto as requisições
/// enfileiram dentro da transação delas (T186): ninguém dá erro. No MySQL,
/// as travas de intervalo do isolamento padrão faziam um derrubar o outro
/// ("Deadlock found"), e o trabalhador parava por 5 s.
async fn carga(url: &str) {
    const PEDIDOS: i64 = 60;
    let replicas = [Banco::conecta(url, 4).await.unwrap(), Banco::conecta(url, 4).await.unwrap()];
    let nome = replicas[0].dialeto().nome();
    fila::cria_em(&replicas[0]).await.unwrap();
    replicas[0].executa_texto("DELETE FROM titan_tarefas").await.unwrap();
    let agora = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let (feitas, erros) = (std::cell::Cell::new(0i64), std::cell::RefCell::new(Vec::<String>::new()));
    let anota = |quem: &str, e: ErroDeBanco| erros.borrow_mut().push(format!("{quem}: {e}"));
    let pede = async |b: &Banco| {
        for i in 0..PEDIDOS / 2 {
            let r = transacao_em(b, async {
                fila::poe_em(b, "pedido", &format!("[{i}]"), agora()).await?;
                conta(b, "SELECT COUNT(*) FROM titan_agenda").await;
                fila::poe_em(b, "pedido", "[]", agora()).await
            })
            .await;
            if let Err(e) = r {
                anota("requisição", e);
            }
        }
    };
    let trabalha = async |b: &Banco| {
        let inicio = std::time::Instant::now();
        while feitas.get() < PEDIDOS * 4 && inicio.elapsed().as_secs() < 30 && erros.borrow().len() < 5 {
            let t = match fila::toma_em(b, &["pedido", "aviso"], agora()).await {
                Ok(Some(t)) => t,
                Ok(None) => {
                    // O servidor espera 1 s; aqui, o bastante para não
                    // girar em falso.
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    continue;
                }
                Err(e) => {
                    anota("tomar", e);
                    continue;
                }
            };
            // O pedido põe um aviso na fila e sai dela, juntos.
            let r = transacao_em(b, async {
                if t.nome == "pedido" {
                    fila::poe_em(b, "aviso", "[]", agora()).await?;
                }
                fila::conclui_em(b, &t).await
            })
            .await;
            match r {
                Ok(()) => feitas.set(feitas.get() + 1),
                Err(e) => anota("concluir", e),
            }
        }
    };
    let [a, b] = &replicas;
    let inicio = std::time::Instant::now();
    tokio::join!(pede(a), pede(b), trabalha(a), trabalha(a), trabalha(b), trabalha(b));
    assert_eq!(erros.into_inner(), Vec::<String>::new(), "{nome}");
    assert_eq!((feitas.get(), na_fila(a).await), (PEDIDOS * 4, 0), "{nome}");
    eprintln!("fila sob carga no {nome}: {} tarefas em {:?}.", feitas.get(), inicio.elapsed());
    a.executa_texto("DROP TABLE titan_tarefas").await.unwrap();
    a.executa_texto("DROP TABLE titan_agenda").await.unwrap();
}

#[cfg(feature = "sqlite")]
#[tokio::test(flavor = "current_thread")]
async fn sqlite() {
    let dir = std::env::temp_dir().join(format!("titan-db-fila-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!("sqlite://{}", dir.join("fila.db").display());
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    carga(&url).await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(feature = "postgres")]
#[tokio::test(flavor = "current_thread")]
async fn postgres() {
    let Ok(url) = std::env::var("TITAN_TESTE_POSTGRES") else {
        eprintln!("aviso: TITAN_TESTE_POSTGRES não definida; Postgres pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    carga(&url).await;
}

#[cfg(feature = "mysql")]
#[tokio::test(flavor = "current_thread")]
async fn mysql() {
    let Ok(url) = std::env::var("TITAN_TESTE_MYSQL") else {
        eprintln!("aviso: TITAN_TESTE_MYSQL não definida; MySQL pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    carga(&url).await;
}
