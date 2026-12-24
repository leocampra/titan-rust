//! Injeção de SQL (T155): os valores vão como parâmetros, e o único texto
//! que entra no próprio SQL (o `preencher` de uma migração) é escapado.
//! Aspas, curingas, barra invertida, `;` e comentários chegam como dados,
//! nos três bancos.
//!
//! O SQLite em arquivo roda sempre; o Postgres e o MySQL, com
//! `TITAN_TESTE_POSTGRES` e `TITAN_TESTE_MYSQL` (a tabela `t155_nota` e as
//! migrações `*_t155_*` são apagadas no começo e revertidas no fim).

use titan_db::*;
use titan_esquema::{ColunaDef, Fixo, Operacao};

static NOTA: Tabela = Tabela {
    nome: "t155_nota",
    colunas: &[
        Coluna { nome: "id", tipo: TipoDb::Id, nulo: false },
        Coluna { nome: "texto", tipo: TipoDb::Texto { maximo: Some(200) }, nulo: false },
    ],
};

static NOTA_COM_ROTULO: Tabela = Tabela {
    nome: "t155_nota",
    colunas: &[
        Coluna { nome: "id", tipo: TipoDb::Id, nulo: false },
        Coluna { nome: "texto", tipo: TipoDb::Texto { maximo: Some(200) }, nulo: false },
        Coluna { nome: "rotulo", tipo: TipoDb::Texto { maximo: Some(200) }, nulo: false },
    ],
};

const PERIGOSOS: &[&str] = &[
    "O'Brien",
    "''",
    "\"aspas\"",
    "50% off",
    "a_b",
    "barra \\ invertida",
    "\\'",
    "\\",
    "'; DROP TABLE t155_nota; --",
    "x' OR '1'='1",
    "/* comentário */",
    "-- traço",
    "# cerquilha",
    "`crase`",
    "$1 ? :nome",
    "linha\nnova\ttab",
    "ação 🚀",
];

/// O valor que a migração põe nas linhas que já existem: vai no SQL, como
/// literal.
const PREENCHER: &str = "O'Brien \\ '; DROP TABLE t155_nota; -- /* \" `";

fn migracoes() -> Vec<Migracao> {
    let texto = |nome: &str, ops: &[Operacao]| -> &'static str {
        Box::leak(titan_esquema::escreve_migracao(nome, ops).into_boxed_str())
    };
    let tabela = Operacao::CriarTabela {
        tabela: "t155_nota".into(),
        colunas: vec![
            ColunaDef::nova("id", TipoDb::Id),
            ColunaDef::nova("texto", TipoDb::Texto { maximo: Some(200) }),
        ],
        chave: vec![],
    };
    let rotulo = Operacao::AdicionarColuna {
        tabela: "t155_nota".into(),
        coluna: ColunaDef::nova("rotulo", TipoDb::Texto { maximo: Some(200) }),
        preencher: Some(Fixo::Texto(PREENCHER.into())),
    };
    vec![
        Migracao { nome: "0001_t155_nota", texto: texto("0001_t155_nota", &[tabela]) },
        Migracao { nome: "0002_t155_rotulo", texto: texto("0002_t155_rotulo", &[rotulo]) },
    ]
}

async fn ids(b: &Banco, filtro: Expr) -> Vec<i64> {
    let mut c = Consulta::de(&NOTA);
    c.filtro = Some(filtro);
    c.ordem = vec![Ordem { alvo: Alvo::Coluna("id"), decrescente: false }];
    let sql = c.sql(b.dialeto()).unwrap();
    b.busca(&sql)
        .await
        .unwrap()
        .iter()
        .map(|l| match c.le_linha(l, b.dialeto()).unwrap()[0] {
            Valor::Inteiro(n) => n,
            ref outro => panic!("{outro:?}"),
        })
        .collect()
}

fn coluna_texto() -> Box<Expr> {
    Box::new(Expr::Coluna("texto"))
}

async fn roteiro(b: Banco) {
    let d = b.dialeto();
    let ms = migracoes();
    // O que uma execução interrompida deixou.
    let _ = b.executa_texto(&format!("DROP TABLE IF EXISTS {}", d.cita("t155_nota"))).await;
    let _ = b.executa_texto("DELETE FROM titan_migracoes WHERE nome IN ('0001_t155_nota', '0002_t155_rotulo')").await;

    assert_eq!(aplicar_em(&b, &ms[..1]).await.unwrap(), ["0001_t155_nota"], "{d:?}");
    let mut gravados = Vec::new();
    for v in PERIGOSOS {
        let sql = Insercao { tabela: &NOTA, valores: vec![("texto", Valor::Texto(v.to_string()))] }.sql(d).unwrap();
        gravados.push(b.insere(&sql).await.unwrap_or_else(|e| panic!("{d:?}: {v:?}: {e:?}")));
    }
    for (i, v) in PERIGOSOS.iter().enumerate() {
        let id = gravados[i];
        let valor = || Box::new(Expr::Valor(Valor::Texto(v.to_string())));
        // Igual, em, contém e começa com: o valor é o dado, e nada mais.
        assert_eq!(ids(&b, Expr::Compara(coluna_texto(), Comparacao::Igual, valor())).await, [id], "{d:?}: = {v:?}");
        assert_eq!(
            ids(&b, Expr::Em(coluna_texto(), vec![Valor::Texto(v.to_string()), Valor::Texto("nada".into())])).await,
            [id],
            "{d:?}: em {v:?}"
        );
        let contem: Vec<i64> =
            PERIGOSOS.iter().zip(&gravados).filter(|(p, _)| p.contains(v)).map(|(_, id)| *id).collect();
        assert_eq!(ids(&b, Expr::Contem(coluna_texto(), v.to_string())).await, contem, "{d:?}: contém {v:?}");
        let comeca: Vec<i64> =
            PERIGOSOS.iter().zip(&gravados).filter(|(p, _)| p.starts_with(v)).map(|(_, id)| *id).collect();
        assert_eq!(ids(&b, Expr::ComecaCom(coluna_texto(), v.to_string())).await, comeca, "{d:?}: começa {v:?}");
        // A ida e a volta, e a atualização pelo valor.
        let mut c = Consulta::de(&NOTA);
        c.filtro = Some(Expr::Compara(
            Box::new(Expr::Coluna("id")),
            Comparacao::Igual,
            Box::new(Expr::Valor(Valor::Inteiro(id))),
        ));
        let sql = c.sql(d).unwrap();
        let lido = c.le_linha(&b.busca(&sql).await.unwrap()[0], d).unwrap();
        assert_eq!(lido[1], Valor::Texto(v.to_string()), "{d:?}");
        let muda = |de: String, para: String| Atualizacao {
            tabela: &NOTA,
            valores: vec![("texto", Valor::Texto(para))],
            filtro: Some(Expr::Compara(coluna_texto(), Comparacao::Igual, Box::new(Expr::Valor(Valor::Texto(de))))),
        };
        let ida = muda(v.to_string(), format!("{v}!")).sql(d).unwrap();
        assert_eq!(b.executa(&ida).await.unwrap(), 1, "{d:?}: {v:?}");
        let volta = muda(format!("{v}!"), v.to_string()).sql(d).unwrap();
        assert_eq!(b.executa(&volta).await.unwrap(), 1, "{d:?}: {v:?}");
    }
    // Nenhum `DROP` nem `OR` rodou: as linhas estão todas lá.
    let mut todas = Consulta::de(&NOTA);
    todas.ordem = vec![Ordem { alvo: Alvo::Coluna("id"), decrescente: false }];
    let sql = todas.sql(d).unwrap();
    assert_eq!(b.busca(&sql).await.unwrap().len(), PERIGOSOS.len(), "{d:?}");

    // O `preencher` vai no SQL da migração, escapado para cada banco.
    assert_eq!(aplicar_em(&b, &ms).await.unwrap(), ["0002_t155_rotulo"], "{d:?}");
    let mut c = Consulta::de(&NOTA_COM_ROTULO);
    c.ordem = vec![Ordem { alvo: Alvo::Coluna("id"), decrescente: false }];
    let sql = c.sql(d).unwrap();
    for linha in b.busca(&sql).await.unwrap() {
        let l = c.le_linha(&linha, d).unwrap();
        assert_eq!(l[2], Valor::Texto(PREENCHER.into()), "{d:?}");
    }
    assert_eq!(reverter_em(&b, &ms, 2).await.unwrap(), ["0002_t155_rotulo", "0001_t155_nota"], "{d:?}");
    eprintln!("injeção conferida em {d:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_num_arquivo() {
    let dir = std::env::temp_dir().join(format!("titan-t155-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let arquivo = dir.join("injecao.db");
    let _ = std::fs::remove_file(&arquivo);
    roteiro(Banco::conecta(&format!("sqlite:{}", arquivo.display()), 2).await.unwrap()).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "postgres")]
#[tokio::test(flavor = "current_thread")]
async fn postgres() {
    let Ok(url) = std::env::var("TITAN_TESTE_POSTGRES") else {
        eprintln!("aviso: TITAN_TESTE_POSTGRES não definida; Postgres pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap()).await;
}

#[cfg(feature = "mysql")]
#[tokio::test(flavor = "current_thread")]
async fn mysql() {
    let Ok(url) = std::env::var("TITAN_TESTE_MYSQL") else {
        eprintln!("aviso: TITAN_TESTE_MYSQL não definida; MySQL pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap()).await;
}
