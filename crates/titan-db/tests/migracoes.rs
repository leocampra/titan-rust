//! As migrações (T153) contra bancos de verdade: aplicar, os dados que
//! sobrevivem, reverter até o catálogo de antes, a falha no meio que não
//! deixa nada, dois `aplicar` ao mesmo tempo e o estado.
//!
//! O SQLite (num arquivo temporário) roda sempre; o Postgres e o MySQL,
//! com `TITAN_TESTE_POSTGRES` e `TITAN_TESTE_MYSQL` (bancos descartáveis:
//! as tabelas `t153_*` e a `titan_migracoes` são apagadas).

use titan_db::*;
use titan_esquema::{
    ColunaDef, Esquema, IndiceDef, Padroes, TabelaDef, diferenca, escreve_migracao, nome_de_restricao,
};
use titan_runtime::Decimal;

fn col(nome: &str, tipo: TipoDb) -> ColunaDef {
    ColunaDef::nova(nome, tipo)
}

fn opcional(mut c: ColunaDef) -> ColunaDef {
    c.nulo = true;
    c
}

fn aponta(mut c: ColunaDef, alvo: &str) -> ColunaDef {
    c.referencia = Some(alvo.into());
    c
}

fn tabela(nome: &str, colunas: Vec<ColunaDef>) -> TabelaDef {
    TabelaDef { nome: nome.into(), colunas, chave: Vec::new(), indices: Vec::new() }
}

fn indice(prefixo: &str, tabela: &str, coluna: &str) -> IndiceDef {
    IndiceDef { nome: nome_de_restricao(prefixo, tabela, coluna), colunas: vec![coluna.into()], unico: prefixo == "uq" }
}

fn esquema(tabelas: Vec<TabelaDef>) -> Esquema {
    Esquema { tabelas: tabelas.into_iter().map(|t| (t.nome.clone(), t)).collect() }
}

const T20: TipoDb = TipoDb::Texto { maximo: Some(20) };
const T60: TipoDb = TipoDb::Texto { maximo: Some(60) };

fn primeiro() -> Esquema {
    let mut categoria = tabela("t153_categoria", vec![col("id", TipoDb::Id), col("nome", T60)]);
    categoria.indices.push(indice("uq", "t153_categoria", "nome"));
    esquema(vec![
        categoria,
        tabela("t153_tag", vec![col("id", TipoDb::Id), col("nome", T20)]),
        tabela(
            "t153_gasto",
            vec![
                col("id", TipoDb::Id),
                col("descricao", TipoDb::Texto { maximo: Some(200) }),
                col("valor", TipoDb::Decimal { casas: 2 }),
                opcional(aponta(col("categoria_id", TipoDb::Inteiro), "t153_categoria")),
                col("dia", TipoDb::Data),
                col("pago", TipoDb::Booleano),
            ],
        ),
        TabelaDef {
            nome: "t153_gasto_tag".into(),
            colunas: vec![
                aponta(col("gasto_id", TipoDb::Inteiro), "t153_gasto"),
                aponta(col("tag_id", TipoDb::Inteiro), "t153_tag"),
            ],
            chave: vec!["gasto_id".into(), "tag_id".into()],
            indices: Vec::new(),
        },
    ])
}

/// O segundo: a tag ganha `cor` obrigatória (com padrão) e um índice; o
/// gasto, três casas, a categoria obrigatória, a descrição maior, a conta
/// nova e perde `pago`; o nome da categoria deixa de ser único.
fn segundo() -> Esquema {
    let mut e = primeiro();
    let tag = e.tabelas.get_mut("t153_tag").unwrap();
    tag.colunas.push(col("cor", T20));
    tag.indices.push(indice("ix", "t153_tag", "cor"));
    let categoria = e.tabelas.get_mut("t153_categoria").unwrap();
    categoria.indices = vec![indice("ix", "t153_categoria", "nome")];
    let gasto = e.tabelas.get_mut("t153_gasto").unwrap();
    gasto.colunas.retain(|c| c.nome != "pago");
    gasto.colunas[1] = col("descricao", TipoDb::Texto { maximo: Some(300) });
    gasto.colunas[2] = col("valor", TipoDb::Decimal { casas: 3 });
    gasto.colunas[3].nulo = false;
    gasto.colunas.push(opcional(aponta(col("conta_id", TipoDb::Inteiro), "t153_conta")));
    e.tabelas.insert("t153_conta".into(), tabela("t153_conta", vec![col("id", TipoDb::Id), col("banco", T60)]));
    e
}

fn migracao(nome: &str, de: &Esquema, para: &Esquema, padroes: &Padroes) -> Migracao {
    let d = diferenca(de, para, padroes).unwrap();
    texto_de(nome, &escreve_migracao(nome, &d.operacoes))
}

fn texto_de(nome: &str, texto: &str) -> Migracao {
    Migracao { nome: Box::leak(nome.to_string().into_boxed_str()), texto: Box::leak(texto.to_string().into_boxed_str()) }
}

struct Migracoes {
    m1: Migracao,
    m2: Migracao,
    m3: Migracao,
    falha_chave: Migracao,
    falha_unico: Migracao,
}

fn migracoes() -> Migracoes {
    let mut padroes = Padroes::new();
    padroes.insert(("t153_tag".into(), "cor".into()), titan_esquema::Fixo::Texto("cinza".into()));
    Migracoes {
        m1: migracao("0001_inicial", &Esquema::default(), &primeiro(), &padroes),
        m2: migracao("0002_alteracoes", &primeiro(), &segundo(), &padroes),
        m3: texto_de(
            "0003_tag",
            "[[operacao]]\nadicionar_coluna = \"cat_id\"\ntabela = \"t153_tag\"\ntipo = \"inteiro\"\nnulo = true\n",
        ),
        falha_chave: texto_de(
            "0004_falha",
            "[[operacao]]\nmudar_coluna = \"cat_id\"\ntabela = \"t153_tag\"\n\
             de = { tipo = \"inteiro\", nulo = true }\n\
             para = { tipo = \"inteiro\", nulo = true, referencia = \"t153_categoria\" }\n",
        ),
        falha_unico: texto_de(
            "0004_unico",
            "[[operacao]]\nadicionar_coluna = \"peso\"\ntabela = \"t153_tag\"\ntipo = \"inteiro\"\nnulo = true\n\n\
             [[operacao]]\ncriar_indice = \"uq_t153_tag_nome\"\ntabela = \"t153_tag\"\ncolunas = [\"nome\"]\nunico = true\n",
        ),
    }
}

async fn exec(b: &Banco, sql: &str) {
    b.executa_texto(sql).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
}

async fn textos(b: &Banco, sql: &str) -> Vec<String> {
    let linhas = b
        .busca(&Sql { texto: sql.into(), parametros: Vec::new() })
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    linhas
        .iter()
        .map(|l| match l.valor(0, TipoDb::Texto { maximo: None }).unwrap() {
            Valor::Texto(s) => s,
            outro => panic!("{outro:?}"),
        })
        .collect()
}

/// O que o catálogo do banco diz das tabelas `t153_*`: colunas (pelo nome,
/// porque a coluna que volta vai ao fim), índices e chaves estrangeiras.
async fn catalogo(b: &Banco) -> Vec<String> {
    let consultas: &[&str] = match b.dialeto() {
        Dialeto::Postgres => &[
            "SELECT CONCAT_WS(' ', table_name, column_name, data_type, is_nullable, \
             character_maximum_length, numeric_precision, numeric_scale, collation_name, is_identity) \
             FROM information_schema.columns WHERE table_schema = current_schema() \
             AND table_name LIKE 't153%' ORDER BY table_name, column_name",
            "SELECT indexname || ' ' || indexdef FROM pg_indexes WHERE schemaname = current_schema() \
             AND tablename LIKE 't153%' ORDER BY indexname",
            "SELECT conname || ' ' || pg_get_constraintdef(oid) FROM pg_constraint \
             WHERE contype IN ('f', 'p') AND conrelid::regclass::text LIKE 't153%' ORDER BY conname",
        ],
        Dialeto::Mysql => &[
            "SELECT CONCAT_WS(' ', table_name, column_name, column_type, is_nullable, collation_name, extra) \
             FROM information_schema.columns WHERE table_schema = DATABASE() \
             AND table_name LIKE 't153%' ORDER BY table_name, column_name",
            "SELECT CONCAT_WS(' ', table_name, index_name, non_unique, \
             GROUP_CONCAT(column_name ORDER BY seq_in_index)) FROM information_schema.statistics \
             WHERE table_schema = DATABASE() AND table_name LIKE 't153%' \
             GROUP BY table_name, index_name, non_unique ORDER BY 1",
            "SELECT CONCAT_WS(' ', constraint_name, table_name, column_name, referenced_table_name, \
             referenced_column_name) FROM information_schema.key_column_usage \
             WHERE table_schema = DATABASE() AND table_name LIKE 't153%' ORDER BY 1",
        ],
        Dialeto::Sqlite => &[
            "SELECT m.name || ' ' || p.name || ' ' || p.type || ' ' || p.\"notnull\" || ' ' || p.pk \
             FROM sqlite_master m, pragma_table_info(m.name) p \
             WHERE m.type = 'table' AND m.name LIKE 't153%' ORDER BY m.name, p.name",
            "SELECT m.name || ' ' || i.name || ' ' || i.\"unique\" || ' ' || \
             (SELECT group_concat(c.name) FROM pragma_index_info(i.name) c) \
             FROM sqlite_master m, pragma_index_list(m.name) i \
             WHERE m.type = 'table' AND m.name LIKE 't153%' ORDER BY 1",
            "SELECT m.name || ' ' || f.\"from\" || ' ' || f.\"table\" || ' ' || f.\"to\" \
             FROM sqlite_master m, pragma_foreign_key_list(m.name) f \
             WHERE m.type = 'table' AND m.name LIKE 't153%' ORDER BY 1",
        ],
    };
    let mut saida = Vec::new();
    for c in consultas {
        saida.extend(textos(b, c).await);
    }
    saida
}

async fn prepara(b: &Banco) {
    let d = b.dialeto();
    for t in ["t153_gasto_tag", "t153_gasto", "t153_tag", "t153_conta", "t153_categoria", "titan_migracoes"] {
        exec(b, &format!("DROP TABLE IF EXISTS {}", d.cita(t))).await;
    }
}

fn dec(s: &str) -> Valor {
    Valor::Decimal(Decimal::de_texto(s).unwrap())
}

async fn valores(b: &Banco, casas: u32) -> Vec<Valor> {
    let sql = Sql { texto: "SELECT valor FROM t153_gasto ORDER BY id".into(), parametros: Vec::new() };
    b.busca(&sql).await.unwrap().iter().map(|l| l.valor(0, TipoDb::Decimal { casas }).unwrap()).collect()
}

fn nomes(xs: &[String]) -> Vec<&str> {
    xs.iter().map(String::as_str).collect()
}

async fn roteiro(b: Banco, outro: Banco) {
    let d = b.dialeto();
    prepara(&b).await;
    let m = migracoes();
    let um = [m.m1];
    let dois = [m.m1, m.m2];
    let tres = [m.m1, m.m2, m.m3];

    // Nada aplicado: tudo pendente, e o estado não cria a tabela.
    assert_eq!(pendentes(&b, &dois).await.unwrap(), ["0001_inicial", "0002_alteracoes"]);
    assert!(catalogo(&b).await.is_empty());

    assert_eq!(aplicar_em(&b, &um).await.unwrap(), ["0001_inicial"], "{d:?}");
    assert_eq!(aplicar_em(&b, &um).await.unwrap(), Vec::<String>::new());
    let c1 = catalogo(&b).await;
    let esperado_fk = match d {
        Dialeto::Postgres => "fk_t153_gasto_categoria_id FOREIGN KEY (categoria_id) REFERENCES t153_categoria(id)",
        Dialeto::Mysql => "fk_t153_gasto_categoria_id t153_gasto categoria_id t153_categoria id",
        Dialeto::Sqlite => "t153_gasto categoria_id t153_categoria id",
    };
    assert!(c1.iter().any(|l| l == esperado_fk), "{d:?}: {c1:#?}");
    // O índice de cada chave estrangeira, com o nome dela.
    assert!(c1.iter().any(|l| l.contains("fk_t153_gasto_tag_tag_id")), "{d:?}: {c1:#?}");
    assert!(c1.iter().any(|l| l.contains("uq_t153_categoria_nome")), "{d:?}: {c1:#?}");

    // Dados: o terceiro gasto sai, para conferir que o id não volta.
    let (sim, nao) = if d == Dialeto::Postgres { ("TRUE", "FALSE") } else { ("1", "0") };
    let reais = |s: &str| if d == Dialeto::Sqlite { s.replace('.', "") } else { s.to_string() };
    exec(&b, "INSERT INTO t153_categoria (nome) VALUES ('Casa'), ('Mercado')").await;
    exec(&b, "INSERT INTO t153_tag (nome) VALUES ('a'), ('a'), ('b')").await;
    exec(
        &b,
        &format!(
            "INSERT INTO t153_gasto (descricao, valor, categoria_id, dia, pago) VALUES \
             ('Luz', {}, 1, '2026-12-01', {sim}), ('Água', {}, 2, '2026-12-02', {nao}), \
             ('X', {}, 1, '2026-12-03', {nao})",
            reais("32.90"),
            reais("10.05"),
            reais("1.00")
        ),
    )
    .await;
    exec(&b, "INSERT INTO t153_gasto_tag (gasto_id, tag_id) VALUES (1, 1), (2, 3)").await;
    exec(&b, "DELETE FROM t153_gasto WHERE id = 3").await;

    // Dois `aplicar` ao mesmo tempo, por pools diferentes: um aplica, o
    // outro acha feito.
    let (a, c) = tokio::join!(aplicar_em(&b, &dois), aplicar_em(&outro, &dois));
    let mut juntas = a.unwrap_or_else(|e| panic!("{d:?}: {e}"));
    juntas.extend(c.unwrap_or_else(|e| panic!("{d:?}: {e}")));
    assert_eq!(juntas, ["0002_alteracoes"], "{d:?}");
    assert_eq!(valores(&b, 3).await, [dec("32.900"), dec("10.050")], "{d:?}");
    assert_eq!(textos(&b, "SELECT cor FROM t153_tag ORDER BY id").await, ["cinza"; 3], "{d:?}");
    let c2 = catalogo(&b).await;
    assert!(!c2.iter().any(|l| l.contains(" pago ")), "{d:?}: {c2:#?}");
    // A chave estrangeira segue valendo (no SQLite, o `foreign_keys` voltou),
    // a categoria agora é obrigatória e o id excluído não volta.
    let e = b
        .executa_texto(&format!("INSERT INTO t153_gasto (descricao, valor, categoria_id, dia) VALUES ('Y', {}, 999, '2026-12-04')", reais("1.000")))
        .await
        .unwrap_err();
    assert!(matches!(e, ErroDeBanco::Referencia { .. }), "{d:?}: {e:?}");
    assert!(
        b.executa_texto(&format!("INSERT INTO t153_gasto (descricao, valor, categoria_id, dia) VALUES ('Y', {}, NULL, '2026-12-04')", reais("1.000")))
            .await
            .is_err(),
        "{d:?}"
    );
    exec(&b, &format!("INSERT INTO t153_gasto (descricao, valor, categoria_id, dia) VALUES ('Novo', {}, 1, '2026-12-05')", reais("2.500"))).await;
    // O 3 foi excluído antes da recriação (no SQLite): não volta. No
    // Postgres e no MySQL, os dois INSERTs recusados também gastam o
    // contador.
    let sql = Sql { texto: "SELECT id FROM t153_gasto WHERE descricao = 'Novo'".into(), parametros: Vec::new() };
    let id = b.busca(&sql).await.unwrap()[0].valor(0, TipoDb::Inteiro).unwrap();
    assert!(matches!(id, Valor::Inteiro(n) if n >= 4), "{d:?}: {id:?}");

    // A volta: o catálogo de antes, e os valores com duas casas.
    assert_eq!(reverter_em(&b, &dois, 1).await.unwrap(), ["0002_alteracoes"], "{d:?}");
    assert_eq!(catalogo(&b).await, c1, "{d:?}");
    assert_eq!(valores(&b, 2).await, [dec("32.90"), dec("10.05"), dec("2.50")], "{d:?}");

    // Uma falha no meio não deixa nada: nem a operação, nem o registro.
    assert_eq!(aplicar_em(&b, &tres).await.unwrap(), ["0002_alteracoes", "0003_tag"], "{d:?}");
    exec(&b, "UPDATE t153_tag SET cat_id = 999 WHERE id = 1").await;
    let c3 = catalogo(&b).await;
    let e = aplicar_em(&b, &[m.m1, m.m2, m.m3, m.falha_chave]).await.unwrap_err();
    assert!(
        e.starts_with("0004_falha, operação 1 (~ coluna t153_tag.cat_id: inteiro? → inteiro? → t153_categoria)")
            || (d == Dialeto::Sqlite
                && e == "0004_falha: 1 linha(s) de 't153_tag' apontam para 't153_categoria' que não existe: a migração foi desfeita."),
        "{d:?}: {e}"
    );
    assert_eq!(catalogo(&b).await, c3, "{d:?}");
    let e = aplicar_em(&b, &[m.m1, m.m2, m.m3, m.falha_unico]).await.unwrap_err();
    assert!(
        e.starts_with("0004_unico, operação 2 (+ índice uq_t153_tag_nome em t153_tag (nome), único): "),
        "{d:?}: {e}"
    );
    if d == Dialeto::Mysql {
        assert!(e.ends_with("O que a migração já tinha feito foi desfeito: o banco está como antes dela."), "{e}");
    }
    assert_eq!(catalogo(&b).await, c3, "{d:?}");
    let estado = estado_em(&b, &[m.m1, m.m2, m.m3, m.falha_unico]).await.unwrap();
    assert_eq!(estado.pendentes(), ["0004_unico"]);

    // A aplicada que o binário não conhece aparece no estado, e o
    // `reverter` não passa por ela.
    exec(&b, "INSERT INTO titan_migracoes (nome, aplicada_em) VALUES ('0009_velha', 0)").await;
    let estado = estado_em(&b, &tres).await.unwrap();
    assert_eq!(estado.desconhecidas, [("0009_velha".to_string(), 0)]);
    assert_eq!(
        reverter_em(&b, &tres, 1).await.unwrap_err(),
        "a migração 0009_velha está aplicada, mas não está neste binário: reverta-a com o binário que a aplicou."
    );
    exec(&b, "DELETE FROM titan_migracoes WHERE nome = '0009_velha'").await;

    // Tudo de volta: nenhuma tabela `t153_*`.
    let todas = reverter_em(&b, &tres, 10).await.unwrap_or_else(|e| panic!("{d:?}: {e}"));
    assert_eq!(nomes(&todas), ["0003_tag", "0002_alteracoes", "0001_inicial"]);
    assert!(catalogo(&b).await.is_empty(), "{d:?}: {:#?}", catalogo(&b).await);
    assert_eq!(estado_em(&b, &tres).await.unwrap().pendentes(), ["0001_inicial", "0002_alteracoes", "0003_tag"]);
    eprintln!("migrações conferidas em {d:?}");
    prepara(&b).await;
}

/// As réplicas que sobem juntas num banco vazio (T194): cada uma aplica o que
/// falta e cria a fila, e nenhuma falha.
async fn sobem_juntas(url: &str) {
    let b = Banco::conecta(url, 1).await.expect("conecta");
    for t in ["t194_nota", "titan_migracoes", "titan_tarefas", "titan_agenda"] {
        exec(&b, &format!("DROP TABLE IF EXISTS {t}")).await;
    }
    let nota = esquema(vec![tabela("t194_nota", vec![col("id", TipoDb::Id), col("texto", T60)])]);
    let Migracao { nome, texto } = migracao("0001_nota", &Esquema::default(), &nota, &Padroes::new());
    let mut replicas = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let url = url.to_string();
        replicas.spawn(async move {
            let b = Banco::conecta(&url, 2).await.map_err(|e| e.to_string())?;
            let feitas = aplicar_em(&b, &[Migracao { nome, texto }]).await?;
            fila::cria_em(&b).await.map_err(|e| e.to_string())?;
            Ok::<usize, String>(feitas.len())
        });
    }
    let mut feitas = 0;
    while let Some(r) = replicas.join_next().await {
        feitas += r.expect("a réplica").unwrap_or_else(|e| panic!("{}: {e}", b.dialeto().nome()));
    }
    assert_eq!(feitas, 1, "uma só aplicou");
    assert!(fila::existe_em(&b).await.expect("a fila"));
    exec(&b, "DROP TABLE t194_nota").await;
    exec(&b, "DROP TABLE titan_migracoes").await;
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_num_arquivo() {
    let dir = std::env::temp_dir().join(format!("titan-t153-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!("sqlite://{}", dir.join("t153.db").display());
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    sobem_juntas(&url).await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "postgres")]
#[tokio::test(flavor = "current_thread")]
async fn postgres() {
    let Ok(url) = std::env::var("TITAN_TESTE_POSTGRES") else {
        eprintln!("aviso: TITAN_TESTE_POSTGRES não definida; Postgres pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    sobem_juntas(&url).await;
}

#[cfg(feature = "mysql")]
#[tokio::test(flavor = "current_thread")]
async fn mysql() {
    let Ok(url) = std::env::var("TITAN_TESTE_MYSQL") else {
        eprintln!("aviso: TITAN_TESTE_MYSQL não definida; MySQL pulado.");
        return;
    };
    roteiro(Banco::conecta(&url, 2).await.unwrap(), Banco::conecta(&url, 2).await.unwrap()).await;
    sobem_juntas(&url).await;
}
