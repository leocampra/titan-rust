//! O titan-db contra bancos de verdade (T149).
//!
//! O SQLite em memória roda sempre. O Postgres e o MySQL rodam quando
//! `TITAN_TESTE_POSTGRES` e `TITAN_TESTE_MYSQL` trazem a URL de um banco
//! descartável (as tabelas `t149_*` são apagadas e recriadas): no projeto,
//! containers no servidor de homologação, por túnel ssh.

use titan_db::*;
use titan_runtime::{Data, DataHora, Decimal};

static CATEGORIA: Tabela = Tabela {
    nome: "t149_categoria",
    colunas: &[
        Coluna {
            nome: "id",
            tipo: TipoDb::Id,
            nulo: false,
        },
        Coluna {
            nome: "nome",
            tipo: TipoDb::Texto { maximo: Some(60) },
            nulo: false,
        },
    ],
};

static GASTO: Tabela = Tabela {
    nome: "t149_gasto",
    colunas: &[
        Coluna {
            nome: "id",
            tipo: TipoDb::Id,
            nulo: false,
        },
        Coluna {
            nome: "descricao",
            tipo: TipoDb::Texto { maximo: Some(200) },
            nulo: false,
        },
        Coluna {
            nome: "valor",
            tipo: TipoDb::Decimal { casas: 2 },
            nulo: false,
        },
        Coluna {
            nome: "dia",
            tipo: TipoDb::Data,
            nulo: false,
        },
        Coluna {
            nome: "pago",
            tipo: TipoDb::Booleano,
            nulo: false,
        },
        Coluna {
            nome: "forma",
            tipo: TipoDb::Enum,
            nulo: false,
        },
        Coluna {
            nome: "peso",
            tipo: TipoDb::Float,
            nulo: true,
        },
        Coluna {
            nome: "categoria_id",
            tipo: TipoDb::Inteiro,
            nulo: true,
        },
        Coluna {
            nome: "criado_em",
            tipo: TipoDb::DataHora,
            nulo: false,
        },
        Coluna {
            nome: "nota",
            tipo: TipoDb::Texto { maximo: None },
            nulo: true,
        },
    ],
};

/// O `CREATE TABLE` que a T153 vai gerar, aqui à mão.
fn cria_tabela(d: Dialeto, t: &Tabela, extras: &[&str]) -> String {
    let mut colunas: Vec<String> = t
        .colunas
        .iter()
        .map(|c| {
            if c.tipo == TipoDb::Id {
                format!("{} {}", d.cita(c.nome), d.id_sql())
            } else {
                format!(
                    "{} {}{}",
                    d.cita(c.nome),
                    d.tipo_sql(c.tipo),
                    if c.nulo { "" } else { " NOT NULL" }
                )
            }
        })
        .collect();
    colunas.extend(extras.iter().map(|e| e.to_string()));
    format!("CREATE TABLE {} ({})", d.cita(t.nome), colunas.join(", "))
}

fn dec(s: &str) -> Valor {
    Valor::Decimal(Decimal::de_texto(s).unwrap())
}

fn data(a: i64, m: i64, d: i64) -> Valor {
    Valor::Data(Data::nova(a, m, d).unwrap())
}

fn col(n: &'static str) -> Box<Expr> {
    Box::new(Expr::Coluna(n))
}

fn texto(s: &str) -> Valor {
    Valor::Texto(s.to_string())
}

async fn prepara(b: &Banco) {
    let d = b.dialeto();
    // A ligação da T151 aponta para `t149_gasto`: sai antes.
    for t in ["t151_gasto_tag", "t149_gasto", "t149_categoria"] {
        b.executa_texto(&format!("DROP TABLE IF EXISTS {}", d.cita(t)))
            .await
            .unwrap();
    }
    b.executa_texto(&cria_tabela(
        d,
        &CATEGORIA,
        &[&format!("UNIQUE ({})", d.cita("nome"))],
    ))
    .await
    .unwrap();
    let fk = format!(
        "FOREIGN KEY ({}) REFERENCES {} ({})",
        d.cita("categoria_id"),
        d.cita("t149_categoria"),
        d.cita("id")
    );
    b.executa_texto(&cria_tabela(d, &GASTO, &[&fk]))
        .await
        .unwrap();
}

async fn insere(
    b: &Banco,
    t: &'static Tabela,
    valores: Vec<(&'static str, Valor)>,
) -> Result<i64, ErroDeBanco> {
    let sql = Insercao { tabela: t, valores }.sql(b.dialeto())?;
    b.insere(&sql).await
}

async fn linhas(b: &Banco, c: &Consulta) -> Vec<Vec<Valor>> {
    let sql = c.sql(b.dialeto()).unwrap();
    b.busca(&sql)
        .await
        .unwrap()
        .iter()
        .map(|l| c.le_linha(l, b.dialeto()).unwrap())
        .collect()
}

/// O mesmo roteiro em qualquer banco.
async fn roteiro(b: Banco) {
    let d = b.dialeto();
    prepara(&b).await;
    let casa = insere(&b, &CATEGORIA, vec![("nome", texto("Casa"))])
        .await
        .unwrap();
    let lazer = insere(&b, &CATEGORIA, vec![("nome", texto("Lazer"))])
        .await
        .unwrap();
    assert_eq!((casa, lazer), (1, 2), "{d:?}");
    // `unico` distingue maiúsculas nos três.
    insere(&b, &CATEGORIA, vec![("nome", texto("casa"))])
        .await
        .unwrap();
    let repetido = insere(&b, &CATEGORIA, vec![("nome", texto("Casa"))])
        .await
        .unwrap_err();
    assert!(
        matches!(repetido, ErroDeBanco::Unico { .. }),
        "{d:?}: {repetido:?}"
    );

    let instante = DataHora::de_ms(1_796_996_700_123).unwrap();
    let gastos = [
        (
            "Luz 50% off",
            "32.9",
            (2026, 12, 11),
            true,
            "Pix",
            Some(1.5),
            Some(casa),
            None,
        ),
        (
            "Cinema_3D",
            "25",
            (2026, 11, 30),
            false,
            "Cartao",
            None,
            Some(lazer),
            Some("com [amigos]*"),
        ),
        (
            "luz extra",
            "0.01",
            (2026, 12, 1),
            true,
            "Pix",
            Some(-0.25),
            Some(casa),
            Some(""),
        ),
        (
            "Sem categoria",
            "-7.5",
            (1999, 1, 1),
            false,
            "Pix",
            None,
            None,
            None,
        ),
    ];
    for (i, (descricao, valor, (a, m, dd), pago, forma, peso, cat, nota)) in
        gastos.into_iter().enumerate()
    {
        let id = insere(
            &b,
            &GASTO,
            vec![
                ("descricao", texto(descricao)),
                ("valor", dec(valor)),
                ("dia", data(a, m, dd)),
                ("pago", Valor::Booleano(pago)),
                ("forma", texto(forma)),
                ("peso", peso.map_or(Valor::Nulo, Valor::Float)),
                ("categoria_id", cat.map_or(Valor::Nulo, Valor::Inteiro)),
                (
                    "criado_em",
                    Valor::DataHora(
                        DataHora::de_ms(instante.ms() + i as i64 * 86_400_000).unwrap(),
                    ),
                ),
                ("nota", nota.map_or(Valor::Nulo, texto)),
            ],
        )
        .await
        .unwrap();
        assert_eq!(id, i as i64 + 1, "{d:?}");
    }
    // A chave estrangeira.
    let sem_pai = insere(
        &b,
        &GASTO,
        vec![
            ("descricao", texto("x")),
            ("valor", dec("1")),
            ("dia", data(2026, 1, 1)),
            ("pago", Valor::Booleano(false)),
            ("forma", texto("Pix")),
            ("categoria_id", Valor::Inteiro(99)),
            ("criado_em", Valor::DataHora(instante)),
        ],
    )
    .await
    .unwrap_err();
    assert!(
        matches!(sem_pai, ErroDeBanco::Referencia { .. }),
        "{d:?}: {sem_pai:?}"
    );

    // A ida e a volta de cada tipo.
    let mut c = Consulta::de(&GASTO);
    c.filtro = Some(Expr::Compara(
        col("id"),
        Comparacao::Igual,
        Box::new(Expr::Valor(Valor::Inteiro(1))),
    ));
    let l = &linhas(&b, &c).await[0];
    assert_eq!(
        l,
        &vec![
            Valor::Inteiro(1),
            texto("Luz 50% off"),
            dec("32.90"),
            data(2026, 12, 11),
            Valor::Booleano(true),
            texto("Pix"),
            Valor::Float(1.5),
            Valor::Inteiro(casa),
            Valor::DataHora(instante),
            Valor::Nulo,
        ],
        "{d:?}"
    );
    let Valor::Decimal(v) = &l[2] else { panic!() };
    assert_eq!(v.to_string(), "32.90", "{d:?}: as casas da coluna");

    // `contem` e `comeca_com`: curingas do texto são literais e há
    // distinção de maiúsculas.
    let ids = |c: &Consulta| {
        let c = c.clone();
        let b = b.clone();
        async move {
            linhas(&b, &c)
                .await
                .into_iter()
                .map(|l| l[0].clone())
                .collect::<Vec<_>>()
        }
    };
    let filtro = |e: Expr| {
        let mut c = Consulta::de(&GASTO);
        c.filtro = Some(e);
        c.ordem = vec![Ordem {
            alvo: Alvo::Coluna("id"),
            decrescente: false,
        }];
        c
    };
    let um = |n: i64| Valor::Inteiro(n);
    assert_eq!(
        ids(&filtro(Expr::Contem(col("descricao"), "50%".into()))).await,
        [um(1)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Contem(col("descricao"), "a_3".into()))).await,
        [um(2)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Contem(col("descricao"), "%".into()))).await,
        [um(1)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Contem(col("nota"), "[amigos]*".into()))).await,
        [um(2)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::ComecaCom(col("descricao"), "Luz".into()))).await,
        [um(1)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::ComecaCom(col("descricao"), "luz".into()))).await,
        [um(3)],
        "{d:?}"
    );
    // Nulos, `em`, `entre`, decimal comparado e as partes da data.
    assert_eq!(
        ids(&filtro(Expr::Nulo(col("categoria_id")))).await,
        [um(4)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            col("categoria_id"),
            Comparacao::Igual,
            Box::new(Expr::Valor(Valor::Nulo))
        )))
        .await,
        [um(4)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Em(col("forma"), vec![texto("Cartao")]))).await,
        [um(2)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Em(col("id"), vec![]))).await,
        Vec::<Valor>::new(),
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Entre(col("valor"), dec("0"), dec("25")))).await,
        [um(2), um(3)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            col("valor"),
            Comparacao::Menor,
            Box::new(Expr::Valor(dec("0.02")))
        )))
        .await,
        [um(3), um(4)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            col("dia"),
            Comparacao::MaiorIgual,
            Box::new(Expr::Valor(data(2026, 12, 1)))
        )))
        .await,
        [um(1), um(3)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            Box::new(Expr::Parte(Parte::Ano, col("dia"))),
            Comparacao::Igual,
            Box::new(Expr::Valor(um(1999)))
        )))
        .await,
        [um(4)],
        "{d:?}"
    );
    // 2026-12-11 e 1999-01-01 são sextas (5); o criado_em do gasto 1 é
    // 2026-12-11 em UTC, e os outros, os dias seguintes.
    assert_eq!(
        ids(&filtro(Expr::Compara(
            Box::new(Expr::Parte(Parte::DiaDaSemana, col("dia"))),
            Comparacao::Igual,
            Box::new(Expr::Valor(um(5)))
        )))
        .await,
        [um(1), um(4)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            Box::new(Expr::Parte(Parte::DiaDaSemana, col("criado_em"))),
            Comparacao::Igual,
            Box::new(Expr::Valor(um(5)))
        )))
        .await,
        [um(1)],
        "{d:?}"
    );
    assert_eq!(
        ids(&filtro(Expr::Compara(
            col("pago"),
            Comparacao::Igual,
            Box::new(Expr::Valor(Valor::Booleano(true)))
        )))
        .await,
        [um(1), um(3)],
        "{d:?}"
    );

    // Ordem: o nulo vem antes no crescente, nos três; texto em byte a byte.
    let mut c = Consulta::de(&GASTO);
    c.ordem = vec![
        Ordem {
            alvo: Alvo::Coluna("peso"),
            decrescente: false,
        },
        Ordem {
            alvo: Alvo::Coluna("id"),
            decrescente: false,
        },
    ];
    assert_eq!(ids(&c).await, [um(2), um(4), um(3), um(1)], "{d:?}");
    c.ordem = vec![Ordem {
        alvo: Alvo::Coluna("descricao"),
        decrescente: false,
    }];
    assert_eq!(ids(&c).await, [um(2), um(1), um(4), um(3)], "{d:?}");
    // Página sem limite e com limite.
    c.deslocamento = Some(3);
    assert_eq!(ids(&c).await, [um(3)], "{d:?}");
    c.limite = Some(2);
    c.deslocamento = Some(1);
    assert_eq!(ids(&c).await, [um(1), um(4)], "{d:?}");

    // Contar e existe.
    let mut c = Consulta::de(&GASTO);
    c.selecao = Selecao::Contar;
    c.filtro = Some(Expr::Compara(
        col("pago"),
        Comparacao::Igual,
        Box::new(Expr::Valor(Valor::Booleano(false))),
    ));
    assert_eq!(linhas(&b, &c).await, [[um(2)]], "{d:?}");
    c.selecao = Selecao::Existe;
    assert_eq!(linhas(&b, &c).await.len(), 1, "{d:?}");

    // O dashboard: soma, média e contagem por categoria, a maior primeiro.
    let mut c = Consulta::de(&GASTO);
    c.grupos = vec![Expr::Coluna("categoria_id")];
    c.selecao = Selecao::Itens(vec![
            Item::Expr(Expr::Coluna("categoria_id")),
            Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor"))),
            Item::Agregado(Funcao::Contar, None),
            Item::Agregado(Funcao::Media, Some(Expr::Coluna("valor"))),
            Item::Agregado(Funcao::Maximo, Some(Expr::Coluna("dia"))),
        ]);
    c.ordem = vec![Ordem {
        alvo: Alvo::Item(1),
        decrescente: true,
    }];
    assert_eq!(
        linhas(&b, &c).await,
        [
            vec![
                um(casa),
                dec("32.91"),
                um(2),
                Valor::Float(16.455),
                data(2026, 12, 11)
            ],
            vec![
                um(lazer),
                dec("25.00"),
                um(1),
                Valor::Float(25.0),
                data(2026, 11, 30)
            ],
            vec![
                Valor::Nulo,
                dec("-7.50"),
                um(1),
                Valor::Float(-7.5),
                data(1999, 1, 1)
            ],
        ],
        "{d:?}"
    );
    // Por mês, com o ano; a soma sem linhas é 0 e a média é nil.
    let mut c = Consulta::de(&GASTO);
    c.grupos = vec![
            Expr::Parte(Parte::Ano, col("dia")),
            Expr::Parte(Parte::Mes, col("dia")),
        ];
    c.selecao = Selecao::Itens(vec![
            Item::Expr(Expr::Parte(Parte::Ano, col("dia"))),
            Item::Expr(Expr::Parte(Parte::Mes, col("dia"))),
            Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor"))),
        ]);
    c.ordem = vec![
        Ordem {
            alvo: Alvo::Item(0),
            decrescente: false,
        },
        Ordem {
            alvo: Alvo::Item(1),
            decrescente: false,
        },
    ];
    assert_eq!(
        linhas(&b, &c).await,
        [
            vec![um(1999), um(1), dec("-7.50")],
            vec![um(2026), um(11), dec("25")],
            vec![um(2026), um(12), dec("32.91")],
        ],
        "{d:?}"
    );
    // A média de uma coluna exata sai igual nos três: o MySQL daria
    // 11.6667 (o `AVG` com 4 casas a mais) e o DOUBLE arredondaria a soma.
    let mut c = Consulta::de(&GASTO);
    c.filtro = Some(Expr::Compara(
        col("dia"),
        Comparacao::MaiorIgual,
        Box::new(Expr::Valor(data(2026, 1, 1))),
    ));
    c.selecao = Selecao::Itens(vec![
        Item::Agregado(Funcao::Media, Some(Expr::Parte(Parte::Mes, col("dia")))),
        Item::Agregado(Funcao::Media, Some(Expr::Coluna("valor"))),
        Item::Agregado(Funcao::Media, Some(Expr::Coluna("id"))),
    ]);
    let linha = linhas(&b, &c).await.remove(0);
    assert_eq!(linha[0], Valor::Float(35.0 / 3.0), "{d:?}");
    assert_eq!(linha[1], Valor::Float("19.30333333333333333333".parse().unwrap()), "{d:?}");
    assert!(matches!(linha[2], Valor::Float(_)), "{d:?}");
    let mut c = Consulta::de(&GASTO);
    c.filtro = Some(Expr::Compara(
        col("id"),
        Comparacao::Maior,
        Box::new(Expr::Valor(um(100))),
    ));
    c.selecao = Selecao::Itens(vec![
            Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor"))),
            Item::Agregado(Funcao::Soma, Some(Expr::Coluna("id"))),
            Item::Agregado(Funcao::Media, Some(Expr::Coluna("peso"))),
        ]);
    assert_eq!(
        linhas(&b, &c).await,
        [[dec("0"), um(0), Valor::Nulo]],
        "{d:?}"
    );

    // Atualizar e excluir.
    let up = Atualizacao {
        tabela: &GASTO,
        valores: vec![("pago", Valor::Booleano(true)), ("valor", dec("40"))],
        filtro: Some(Expr::Compara(
            col("pago"),
            Comparacao::Igual,
            Box::new(Expr::Valor(Valor::Booleano(false))),
        )),
    };
    assert_eq!(b.executa(&up.sql(d).unwrap()).await.unwrap(), 2, "{d:?}");
    let del = Exclusao {
        tabela: &GASTO,
        filtro: Some(Expr::Nulo(col("categoria_id"))),
    };
    assert_eq!(b.executa(&del.sql(d).unwrap()).await.unwrap(), 1, "{d:?}");
    let mut c = Consulta::de(&GASTO);
    c.selecao = Selecao::Itens(vec![Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor")))]);
    assert_eq!(linhas(&b, &c).await, [[dec("72.91")]], "{d:?}");
    // Um id excluído não volta. (O valor exato varia: o Postgres e o MySQL
    // gastam um número no insert que falhou pela chave estrangeira.)
    let novo = insere(
        &b,
        &GASTO,
        vec![
            ("descricao", texto("depois")),
            ("valor", dec("1")),
            ("dia", data(2026, 1, 1)),
            ("pago", Valor::Booleano(false)),
            ("forma", texto("Pix")),
            ("criado_em", Valor::DataHora(DataHora::de_ms(-1).unwrap())),
        ],
    )
    .await
    .unwrap();
    assert!(novo >= 5, "{d:?}: {novo}");
    let mut c = Consulta::de(&GASTO);
    c.filtro = Some(Expr::Compara(
        col("id"),
        Comparacao::Igual,
        Box::new(Expr::Valor(um(novo))),
    ));
    assert_eq!(
        linhas(&b, &c).await[0][8],
        Valor::DataHora(DataHora::de_ms(-1).unwrap()),
        "{d:?}: antes de 1970"
    );
    execucao(&b).await;
    active_record(&b).await;
    t152(&b).await;
    procura(&b).await;
    b.fecha().await;
}

/// O que o código gerado escreve para `modelo Categoria` (T150).
#[derive(Debug, PartialEq)]
struct Categoria {
    id: i64,
    nome: String,
}

impl Modelo for Categoria {
    fn nome() -> &'static str {
        "Categoria"
    }
    fn tabela() -> &'static Tabela {
        &CATEGORIA
    }
    fn id(&self) -> i64 {
        self.id
    }
    fn define_id(&mut self, id: i64) {
        self.id = id;
    }
    fn valores(&self) -> Vec<(&'static str, Valor)> {
        vec![("nome", ParaValor::para_valor(&self.nome))]
    }
    fn da_linha(v: Vec<Valor>) -> Result<Self, ErroDeBanco> {
        let mut v = v.into_iter();
        Ok(Categoria {
            id: DeValor::de_valor(proximo(&mut v)?)?,
            nome: DeValor::de_valor(proximo(&mut v)?)?,
        })
    }
}

#[derive(Debug, PartialEq)]
struct PorForma {
    forma: String,
    total: Decimal,
    vezes: i64,
    ultimo: Option<Data>,
}

/// As funções que o código gerado chama, sobre o que o roteiro deixou.
async fn execucao(b: &Banco) {
    let d = b.dialeto();
    let cats = |c: Consulta| async move { todos_em::<Categoria>(b, c).await.unwrap() };
    let nomes = |v: Vec<Categoria>| v.into_iter().map(|c| c.nome).collect::<Vec<_>>();
    let c = Consulta::de(&CATEGORIA).ordenar(Alvo::Coluna("nome"), true);
    assert_eq!(nomes(cats(c.clone()).await), ["casa", "Lazer", "Casa"], "{d:?}");
    assert_eq!(nomes(cats(c.clone().pagina(2, 2)).await), ["Casa"], "{d:?}");
    assert_eq!(
        primeiro_em::<Categoria>(b, c.clone()).await.unwrap(),
        Some(Categoria { id: 3, nome: "casa".into() }),
        "{d:?}"
    );
    let nenhuma = c.clone().onde(Expr::Contem(col("nome"), "x".into()));
    assert_eq!(primeiro_em::<Categoria>(b, nenhuma.clone()).await.unwrap(), None, "{d:?}");
    assert_eq!(contar_em(b, c.clone().limite(1)).await.unwrap(), 3, "{d:?}: sem limite");
    assert!(existe_em(b, c.clone()).await.unwrap(), "{d:?}");
    assert!(!existe_em(b, nenhuma).await.unwrap(), "{d:?}");

    let g = Consulta::de(&GASTO);
    let soma: Decimal = agregado_em(b, g.clone(), Funcao::Soma, Expr::Coluna("valor")).await.unwrap();
    assert_eq!(soma.to_string(), "73.91", "{d:?}");
    let media: Option<f64> = agregado_em(b, g.clone().onde(Expr::Nulo(col("peso"))), Funcao::Media, Expr::Coluna("peso"))
        .await
        .unwrap();
    assert_eq!(media, None, "{d:?}");
    let maior: Option<Data> = agregado_em(b, g.clone(), Funcao::Maximo, Expr::Coluna("dia")).await.unwrap();
    assert_eq!(maior, Some(Data::nova(2026, 12, 11).unwrap()), "{d:?}");
    // A ordem de antes não atrapalha a agregação solta.
    let n: i64 = agregado_em(b, g.clone().ordenar(Alvo::Coluna("dia"), false), Funcao::Soma, Expr::Coluna("id"))
        .await
        .unwrap();
    assert!(n >= 10, "{d:?}: {n}");

    fn monta(mut v: std::vec::IntoIter<Valor>) -> Result<PorForma, ErroDeBanco> {
        Ok(PorForma {
            forma: DeValor::de_valor(proximo(&mut v)?)?,
            total: DeValor::de_valor(proximo(&mut v)?)?,
            vezes: DeValor::de_valor(proximo(&mut v)?)?,
            ultimo: DeValor::de_valor(proximo(&mut v)?)?,
        })
    }
    let soma_valor = Item::Agregado(Funcao::Soma, Some(Expr::Coluna("valor")));
    let por_forma = g
        .clone()
        .agrupar(vec![Expr::Coluna("forma")])
        .ordenar(Alvo::Calculo(soma_valor.clone()), true);
    let linhas = selecionar_em(
        b,
        por_forma,
        vec![
            Item::Expr(Expr::Coluna("forma")),
            soma_valor,
            Item::Agregado(Funcao::Contar, None),
            Item::Agregado(Funcao::Maximo, Some(Expr::Coluna("dia"))),
        ],
        monta,
    )
    .await
    .unwrap();
    assert_eq!(
        linhas.iter().map(|l| (l.forma.as_str(), l.total.to_string(), l.vezes)).collect::<Vec<_>>(),
        [("Cartao", "40.00".to_string(), 1), ("Pix", "33.91".to_string(), 3)],
        "{d:?}"
    );
    assert_eq!(linhas[0].ultimo, Some(Data::nova(2026, 11, 30).unwrap()), "{d:?}");
    // O erro chega ao programa como o erro do runtime, em português.
    let e: titan_runtime::Erro = selecionar_em(b, g.agrupar(vec![Expr::Coluna("forma")]), vec![Item::Expr(Expr::Coluna("dia"))], monta)
        .await
        .unwrap_err()
        .into();
    assert_eq!(e.mensagem, "numa consulta agrupada, cada campo de `selecionar` é um grupo ou uma agregação.");
}

// ---- T151: o Active Record, com modelos escritos como o titanc os gera ----

use titan_runtime::Relacao;

static TAG: Tabela = Tabela {
    nome: "t151_tag",
    colunas: &[
        Coluna {
            nome: "id",
            tipo: TipoDb::Id,
            nulo: false,
        },
        Coluna {
            nome: "nome",
            tipo: TipoDb::Texto { maximo: Some(40) },
            nulo: false,
        },
    ],
};

static GASTO_TAG: Tabela = Tabela {
    nome: "t151_gasto_tag",
    colunas: &[
        Coluna {
            nome: "gasto_id",
            tipo: TipoDb::Inteiro,
            nulo: false,
        },
        Coluna {
            nome: "tag_id",
            tipo: TipoDb::Inteiro,
            nulo: false,
        },
    ],
};

#[derive(Clone, Debug, PartialEq)]
struct Cat {
    id: i64,
    nome: String,
    gastos: Relacao<Vec<Gasto>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Tag {
    id: i64,
    nome: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Gasto {
    id: i64,
    descricao: String,
    valor: Decimal,
    dia: Data,
    pago: bool,
    forma: String,
    peso: Option<f64>,
    categoria_id: Option<i64>,
    criado_em: DataHora,
    nota: Option<String>,
    categoria: Relacao<Option<Cat>>,
    tags: Relacao<Vec<Tag>>,
}

impl Modelo for Cat {
    fn nome() -> &'static str {
        "Cat"
    }
    fn tabela() -> &'static Tabela {
        &CATEGORIA
    }
    fn da_linha(v: Vec<Valor>) -> Result<Self, ErroDeBanco> {
        let mut v = v.into_iter();
        Ok(Cat {
            id: DeValor::de_valor(proximo(&mut v)?)?,
            nome: DeValor::de_valor(proximo(&mut v)?)?,
            gastos: Relacao::nao_carregada(),
        })
    }
    fn id(&self) -> i64 {
        self.id
    }
    fn define_id(&mut self, id: i64) {
        self.id = id;
    }
    fn valores(&self) -> Vec<(&'static str, Valor)> {
        vec![("nome", ParaValor::para_valor(&self.nome))]
    }
    fn carrega<'a>(b: &'a Banco, linhas: &'a mut [Self], relacao: &'a str) -> Carga<'a> {
        Box::pin(async move {
            match relacao {
                "gastos" => {
                    carrega_tem_muitos::<Cat, Gasto>(b, linhas, "categoria_id", |g| g.categoria_id, |c, v| {
                        c.gastos = Relacao::carregada(v)
                    })
                    .await
                }
                _ => Err(ErroDeBanco::Valor(format!("'Cat' não tem a relação '{relacao}'."))),
            }
        })
    }
}

impl Modelo for Tag {
    fn nome() -> &'static str {
        "Tag"
    }
    fn tabela() -> &'static Tabela {
        &TAG
    }
    fn da_linha(v: Vec<Valor>) -> Result<Self, ErroDeBanco> {
        let mut v = v.into_iter();
        Ok(Tag {
            id: DeValor::de_valor(proximo(&mut v)?)?,
            nome: DeValor::de_valor(proximo(&mut v)?)?,
        })
    }
    fn id(&self) -> i64 {
        self.id
    }
    fn define_id(&mut self, id: i64) {
        self.id = id;
    }
    fn valores(&self) -> Vec<(&'static str, Valor)> {
        vec![("nome", ParaValor::para_valor(&self.nome))]
    }
    fn ligacoes() -> Vec<Ligacao> {
        vec![Ligacao { relacao: "gastos", tabela: &GASTO_TAG, coluna_daqui: "tag_id", coluna_de_la: "gasto_id" }]
    }
}

impl Modelo for Gasto {
    fn nome() -> &'static str {
        "Gasto"
    }
    fn tabela() -> &'static Tabela {
        &GASTO
    }
    fn da_linha(v: Vec<Valor>) -> Result<Self, ErroDeBanco> {
        let mut v = v.into_iter();
        Ok(Gasto {
            id: DeValor::de_valor(proximo(&mut v)?)?,
            descricao: DeValor::de_valor(proximo(&mut v)?)?,
            valor: DeValor::de_valor(proximo(&mut v)?)?,
            dia: DeValor::de_valor(proximo(&mut v)?)?,
            pago: DeValor::de_valor(proximo(&mut v)?)?,
            forma: DeValor::de_valor(proximo(&mut v)?)?,
            peso: DeValor::de_valor(proximo(&mut v)?)?,
            categoria_id: DeValor::de_valor(proximo(&mut v)?)?,
            criado_em: DeValor::de_valor(proximo(&mut v)?)?,
            nota: DeValor::de_valor(proximo(&mut v)?)?,
            categoria: Relacao::nao_carregada(),
            tags: Relacao::nao_carregada(),
        })
    }
    fn id(&self) -> i64 {
        self.id
    }
    fn define_id(&mut self, id: i64) {
        self.id = id;
    }
    fn valores(&self) -> Vec<(&'static str, Valor)> {
        vec![
            ("descricao", ParaValor::para_valor(&self.descricao)),
            ("valor", ParaValor::para_valor(&self.valor)),
            ("dia", ParaValor::para_valor(&self.dia)),
            ("pago", ParaValor::para_valor(&self.pago)),
            ("forma", ParaValor::para_valor(&self.forma)),
            ("peso", ParaValor::para_valor(&self.peso)),
            ("categoria_id", ParaValor::para_valor(&self.categoria_id)),
            ("criado_em", ParaValor::para_valor(&self.criado_em)),
            ("nota", ParaValor::para_valor(&self.nota)),
        ]
    }
    fn valida(&mut self) -> std::collections::HashMap<String, String> {
        let mut erros = std::collections::HashMap::new();
        if self.descricao.is_empty() {
            erros.insert("descricao".to_string(), "obrigatório".to_string());
        }
        erros
    }
    fn preenche_automaticos(&mut self, agora: DataHora) {
        if self.criado_em == DataHora::lit(0) {
            self.criado_em = agora;
        }
    }
    fn chaves_estrangeiras() -> Vec<ChaveEstrangeira> {
        vec![ChaveEstrangeira { coluna: "categoria_id", modelo: "Cat", tabela: &CATEGORIA }]
    }
    fn ligacoes() -> Vec<Ligacao> {
        vec![Ligacao { relacao: "tags", tabela: &GASTO_TAG, coluna_daqui: "gasto_id", coluna_de_la: "tag_id" }]
    }
    fn carrega<'a>(b: &'a Banco, linhas: &'a mut [Self], relacao: &'a str) -> Carga<'a> {
        Box::pin(async move {
            match relacao {
                "categoria" => {
                    carrega_pertence_a::<Gasto, Cat>(b, linhas, |g| g.categoria_id, |g, v| {
                        g.categoria = Relacao::carregada(v)
                    })
                    .await
                }
                "tags" => {
                    carrega_muitos_para_muitos::<Gasto, Tag>(b, linhas, &GASTO_TAG, "gasto_id", "tag_id", |g, v| {
                        g.tags = Relacao::carregada(v)
                    })
                    .await
                }
                _ => Err(ErroDeBanco::Valor(format!("'Gasto' não tem a relação '{relacao}'."))),
            }
        })
    }
}

fn id_e(id: i64) -> Expr {
    Expr::Compara(col("id"), Comparacao::Igual, Box::new(Expr::Valor(Valor::Inteiro(id))))
}

fn novo_gasto(descricao: &str) -> Gasto {
    Gasto {
        id: 0,
        descricao: descricao.into(),
        valor: Decimal::de_texto("10.00").unwrap(),
        dia: Data::nova(2026, 12, 12).unwrap(),
        pago: false,
        forma: "Pix".into(),
        peso: None,
        categoria_id: Some(1),
        criado_em: DataHora::lit(0),
        nota: None,
        categoria: Relacao::nao_carregada(),
        tags: Relacao::nao_carregada(),
    }
}

/// Criar, salvar, excluir, buscar, as operações em massa e o `com`, sobre o
/// que o roteiro deixou.
async fn active_record(b: &Banco) {
    let d = b.dialeto();
    for t in ["t151_gasto_tag", "t151_tag"] {
        b.executa_texto(&format!("DROP TABLE IF EXISTS {}", d.cita(t))).await.unwrap();
    }
    b.executa_texto(&cria_tabela(d, &TAG, &[])).await.unwrap();
    // A ligação com chaves estrangeiras: excluir um gasto ligado sem levar
    // as ligações junto falharia (T152).
    let fk = |coluna: &str, tabela: &str| {
        format!("FOREIGN KEY ({}) REFERENCES {} ({})", d.cita(coluna), d.cita(tabela), d.cita("id"))
    };
    b.executa_texto(&cria_tabela(
        d,
        &GASTO_TAG,
        &[&fk("gasto_id", "t149_gasto"), &fk("tag_id", "t151_tag")],
    ))
    .await
    .unwrap();
    let todos_os_gastos = || Consulta::de(&GASTO).ordenar(Alvo::Coluna("id"), false);

    // Criar: o id e o `automatico` vêm preenchidos.
    let mut g = criar_em(b, novo_gasto("AR um")).await.unwrap();
    assert!(g.id > 0, "{d:?}");
    assert!(g.criado_em.ms() > 1_700_000_000_000, "{d:?}: {:?}", g.criado_em);
    // As regras valem antes de gravar: nada chega ao banco.
    let antes = contar_em(b, Consulta::de(&GASTO)).await.unwrap();
    let e = criar_em(b, novo_gasto("")).await.unwrap_err();
    let campos = |c: &str, m: &str| [(c.to_string(), m.to_string())].into_iter().collect();
    assert_eq!(
        e,
        ErroDeBanco::Invalido { modelo: "Gasto".into(), campos: campos("descricao", "obrigatório") },
        "{d:?}"
    );
    assert_eq!(contar_em(b, Consulta::de(&GASTO)).await.unwrap(), antes, "{d:?}");
    let erro: titan_runtime::Erro = e.into();
    assert_eq!(erro.mensagem, "o registro de 'Gasto' é inválido: descricao: obrigatório.");
    assert_eq!(erro.campos.len(), 1);
    // O `unico` vira o erro do campo, pelo que cada banco diz.
    let e = criar_em(b, Cat { id: 0, nome: "Casa".into(), gastos: Relacao::nao_carregada() })
        .await
        .unwrap_err();
    assert_eq!(e, ErroDeBanco::Invalido { modelo: "Cat".into(), campos: campos("nome", JA_EXISTE) }, "{d:?}");

    // Salvar: atualiza, e o `automatico` fica como estava.
    g.valor = Decimal::de_texto("12.50").unwrap();
    salvar_em(b, &mut g).await.unwrap();
    let lido = buscar_em::<Gasto>(b, Consulta::de(&GASTO), g.id).await.unwrap().unwrap();
    assert_eq!((lido.valor, lido.criado_em), (g.valor, g.criado_em), "{d:?}");
    // Sem mudança (o MySQL diz 0 linhas), e um novo pelo `salvar`.
    salvar_em(b, &mut g).await.unwrap();
    let mut h = novo_gasto("AR dois");
    h.categoria_id = None;
    salvar_em(b, &mut h).await.unwrap();
    assert!(h.id > g.id, "{d:?}");
    g.descricao.clear();
    assert!(matches!(salvar_em(b, &mut g).await, Err(ErroDeBanco::Invalido { .. })), "{d:?}");
    g.descricao = "AR um".into();

    // Excluir: idempotente; salvar o excluído é erro; sem id, erro.
    excluir_em(b, &h).await.unwrap();
    assert_eq!(buscar_em::<Gasto>(b, Consulta::de(&GASTO), h.id).await.unwrap(), None, "{d:?}");
    excluir_em(b, &h).await.unwrap();
    let e = salvar_em(b, &mut h).await.unwrap_err();
    assert_eq!(
        e.to_string(),
        format!("o registro {} de 'Gasto' não existe mais: foi excluído?", h.id),
        "{d:?}"
    );
    assert!(excluir_em(b, &novo_gasto("x")).await.is_err());

    // `com` de um "pertence a" opcional: carregada, com `None` onde a
    // coluna é nula.
    let gs = todos_em::<Gasto>(b, todos_os_gastos().com(&["categoria"])).await.unwrap();
    assert!(gs.iter().any(|g| g.categoria_id.is_none()), "{d:?}");
    for g in &gs {
        let c = g.categoria.le("Gasto", "categoria");
        assert_eq!(c.as_ref().map(|c| c.id), g.categoria_id, "{d:?}");
    }
    // "Tem muitos": cada categoria com os seus, na ordem do id.
    let cs = todos_em::<Cat>(b, Consulta::de(&CATEGORIA).com(&["gastos"])).await.unwrap();
    for c in &cs {
        let deles = c.gastos.le("Cat", "gastos");
        let esperado: Vec<i64> =
            gs.iter().filter(|g| g.categoria_id == Some(c.id)).map(|g| g.id).collect();
        assert_eq!(deles.iter().map(|g| g.id).collect::<Vec<_>>(), esperado, "{d:?}");
    }
    assert!(cs.iter().any(|c| !c.gastos.le("Cat", "gastos").is_empty()), "{d:?}");
    // Muitos para muitos, e dois `com` na mesma consulta.
    let a = criar_em(b, Tag { id: 0, nome: "a".into() }).await.unwrap();
    let z = criar_em(b, Tag { id: 0, nome: "z".into() }).await.unwrap();
    let outro = gs[0].id;
    for (gasto, tag) in [(g.id, z.id), (g.id, a.id), (outro, z.id)] {
        let par = vec![("gasto_id", Valor::Inteiro(gasto)), ("tag_id", Valor::Inteiro(tag))];
        let sql = Insercao { tabela: &GASTO_TAG, valores: par }.sql(d).unwrap();
        assert!(!sql.texto.contains("RETURNING"), "{}", sql.texto);
        b.executa(&sql).await.unwrap();
    }
    let c = todos_os_gastos()
        .onde(Expr::Em(col("id"), vec![Valor::Inteiro(outro), Valor::Inteiro(g.id)]))
        .com(&["tags", "categoria"]);
    let com_tags = todos_em::<Gasto>(b, c).await.unwrap();
    let nomes: Vec<Vec<String>> = com_tags
        .iter()
        .map(|g| g.tags.le("Gasto", "tags").iter().map(|t| t.nome.clone()).collect())
        .collect();
    assert_eq!(nomes, [vec!["z".to_string()], vec!["a".into(), "z".into()]], "{d:?}");
    assert!(com_tags.iter().all(|g| g.categoria.esta_carregada()), "{d:?}");
    // `buscar` com `com`, e uma relação que não existe.
    let um = buscar_em::<Gasto>(b, Consulta::de(&GASTO).com(&["tags"]), g.id).await.unwrap().unwrap();
    assert_eq!(um.tags.le("Gasto", "tags").len(), 2, "{d:?}");
    assert!(todos_em::<Gasto>(b, Consulta::de(&GASTO).com(&["x"])).await.is_err());

    // Em massa: só o filtro conta; o `unico` também vira campo.
    let ar = || Consulta::de(&GASTO).onde(Expr::ComecaCom(col("descricao"), "AR ".into()));
    let n = atualizar_em::<Gasto>(b, ar(), vec![("pago", Valor::Booleano(true))]).await.unwrap();
    assert_eq!(n, 1, "{d:?}");
    assert!(buscar_em::<Gasto>(b, Consulta::de(&GASTO), g.id).await.unwrap().unwrap().pago);
    let e = atualizar_em::<Gasto>(b, ar().limite(1), vec![("pago", Valor::Booleano(true))]).await.unwrap_err();
    assert!(e.to_string().starts_with("`atualizar` em massa vale para uma consulta com `onde`"), "{e}");
    let e = atualizar_em::<Cat>(b, Consulta::de(&CATEGORIA).onde(id_e(2)), vec![("nome", texto("Casa"))])
        .await
        .unwrap_err();
    assert_eq!(e, ErroDeBanco::Invalido { modelo: "Cat".into(), campos: campos("nome", JA_EXISTE) }, "{d:?}");
    // O gasto excluído em massa tinha duas tags: as ligações vão junto.
    assert_eq!(excluir_todos_em::<Gasto>(b, ar()).await.unwrap(), 1, "{d:?}");
    assert_eq!(contar_em(b, ar()).await.unwrap(), 0, "{d:?}");
    assert_eq!(pares(b, g.id).await, 0, "{d:?}");
}

/// As ligações de um gasto.
async fn pares(b: &Banco, gasto: i64) -> i64 {
    let c = Consulta::de(&GASTO_TAG)
        .onde(Expr::Compara(col("gasto_id"), Comparacao::Igual, Box::new(Expr::Valor(Valor::Inteiro(gasto)))));
    contar_em(b, c).await.unwrap()
}

/// T152: a chave estrangeira como erro de campo, a transação, `ligar` e
/// `desligar`, e excluir com as ligações.
async fn t152(b: &Banco) {
    let d = b.dialeto();
    let campos = |c: &str, m: &str| [(c.to_string(), m.to_string())].into_iter().collect();
    let nao_existe = ErroDeBanco::Invalido { modelo: "Gasto".into(), campos: campos("categoria_id", "não existe 'Cat' com este id") };
    let total = || async { contar_em(b, Consulta::de(&GASTO)).await.unwrap() };

    // A chave estrangeira para o que não existe, ao criar, salvar e
    // atualizar em massa.
    let mut perdido = novo_gasto("T152 perdido");
    perdido.categoria_id = Some(999);
    assert_eq!(criar_em(b, perdido.clone()).await.unwrap_err(), nao_existe, "{d:?}");
    let mut g = criar_em(b, novo_gasto("T152 um")).await.unwrap();
    g.categoria_id = Some(999);
    assert_eq!(salvar_em(b, &mut g).await.unwrap_err(), nao_existe, "{d:?}");
    g.categoria_id = Some(1);
    let um = || Consulta::de(&GASTO).onde(id_e(g.id));
    let e = atualizar_em::<Gasto>(b, um(), vec![("categoria_id", Valor::Inteiro(999))]).await.unwrap_err();
    assert_eq!(e, nao_existe, "{d:?}");
    // Excluir uma categoria com gastos: o erro é do `id`.
    let casa = buscar_em::<Cat>(b, Consulta::de(&CATEGORIA), 1).await.unwrap().unwrap();
    assert_eq!(
        excluir_em(b, &casa).await.unwrap_err(),
        ErroDeBanco::Invalido { modelo: "Cat".into(), campos: campos("id", TEM_DEPENDENTES) },
        "{d:?}"
    );

    // A transação: o erro desfaz tudo, o `Ok` confirma.
    let antes = total().await;
    let r: Result<(), ErroDeBanco> = transacao_em(b, async {
        assert!(em_transacao());
        criar_em(b, novo_gasto("T152 desfeito 1")).await?;
        criar_em(b, novo_gasto("T152 desfeito 2")).await?;
        assert_eq!(contar_em(b, Consulta::de(&GASTO)).await?, antes + 2);
        Err(ErroDeBanco::Valor("de propósito".into()))
    })
    .await;
    assert!(r.is_err());
    assert!(!em_transacao());
    assert_eq!(total().await, antes, "{d:?}");
    // Um erro de campo dentro da transação (no Postgres, desfeito até o
    // `SAVEPOINT`) não impede o resto, e o `Ok` confirma.
    transacao_em(b, async {
        assert_eq!(criar_em(b, perdido.clone()).await.unwrap_err(), nao_existe);
        criar_em(b, novo_gasto("T152 confirmado")).await.map(|_| ())
    })
    .await
    .unwrap();
    assert_eq!(total().await, antes + 1, "{d:?}");
    // Um `panic` no meio (o `abortar` do servidor): a transação largada é
    // desfeita.
    let b2 = b.clone();
    let tarefa = tokio::spawn(async move {
        let _: Result<(), ErroDeBanco> = transacao_em(&b2, async {
            criar_em(&b2, novo_gasto("T152 pânico")).await?;
            panic!("de propósito");
        })
        .await;
    });
    assert!(tarefa.await.is_err());
    assert_eq!(total().await, antes + 1, "{d:?}");

    // Ligar e desligar, dos dois lados.
    let n = criar_em(b, novo_gasto("T152 ligado")).await.unwrap();
    let a = criar_em(b, Tag { id: 0, nome: "a2".into() }).await.unwrap();
    let z = criar_em(b, Tag { id: 0, nome: "z2".into() }).await.unwrap();
    ligar_em(b, &n, "tags", &a).await.unwrap();
    ligar_em(b, &n, "tags", &a).await.unwrap();
    ligar_em(b, &z, "gastos", &n).await.unwrap();
    assert_eq!(pares(b, n.id).await, 2, "{d:?}");
    let lido = buscar_em::<Gasto>(b, Consulta::de(&GASTO).com(&["tags"]), n.id).await.unwrap().unwrap();
    let nomes: Vec<&str> = lido.tags.le("Gasto", "tags").iter().map(|t| t.nome.as_str()).collect();
    assert_eq!(nomes, ["a2", "z2"], "{d:?}");
    desligar_em(b, &n, "tags", &z).await.unwrap();
    desligar_em(b, &n, "tags", &z).await.unwrap();
    assert_eq!(pares(b, n.id).await, 1, "{d:?}");
    let e = ligar_em(b, &n, "tags", &Tag { id: 0, nome: "nova".into() }).await.unwrap_err();
    assert_eq!(e.to_string(), "o registro de 'Tag' ainda não foi gravado: salve-o antes de ligá-lo.");
    let e = ligar_em(b, &n, "tags", &Tag { id: 999, nome: "fantasma".into() }).await.unwrap_err();
    assert_eq!(
        e,
        ErroDeBanco::Invalido { modelo: "Gasto".into(), campos: campos("tags", "não existe 'Tag' com este id") },
        "{d:?}"
    );
    assert!(ligar_em(b, &n, "categoria", &a).await.is_err());
    // Excluir leva as ligações junto (a chave estrangeira da ligação
    // recusaria o contrário).
    excluir_em(b, &n).await.unwrap();
    assert_eq!(pares(b, n.id).await, 0, "{d:?}");
}

/// T186: `procura` acha o texto em qualquer parte, sem ligar para
/// maiúsculas, acentos nem espaços nas pontas, também em outro alfabeto. Os
/// curingas de cada banco são literais.
async fn procura(b: &Banco) {
    let d = b.dialeto();
    for (busca, achado, esperado) in [
        ("cha", "Chá verde", true),
        ("CHÁ V", "Chá verde", true),
        (" verde ", "Chá verde", true),
        ("acucar", "AÇÚCAR", true),
        ("açúcar", "acucar", true),
        ("a\u{301}", "CHÁ", true),
        ("жук", "ЖУК", true),
        ("", "nada", true),
        ("50%_[x] *?.(a|b)+\\^$", "de 50%_[X] *?.(A|B)+\\^$ em diante", true),
        ("chá", "chave", true),
        ("cha", "cho", false),
        ("a.c", "abc", false),
        ("a%c", "abc", false),
        ("a_c", "abc", false),
        ("a*c", "abc", false),
        ("a?c", "abc", false),
        ("strasse", "straße", false),
    ] {
        let id = insere(b, &CATEGORIA, vec![("nome", texto(achado))]).await.unwrap();
        let mut c = Consulta::de(&CATEGORIA);
        c.filtro = Some(Expr::E(vec![
            Expr::Procura(col("nome"), busca.into()),
            Expr::Compara(col("id"), Comparacao::Igual, Box::new(Expr::Valor(Valor::Inteiro(id)))),
        ]));
        assert_eq!(linhas(b, &c).await.len() == 1, esperado, "{d:?}: {busca:?} em {achado:?}");
        b.executa_texto(&format!("DELETE FROM {} WHERE {} = {id}", d.cita("t149_categoria"), d.cita("id"))).await.unwrap();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_em_memoria() {
    roteiro(Banco::conecta("sqlite::memory:", 5).await.unwrap()).await;
}

#[tokio::test(flavor = "current_thread")]
async fn configuracao() {
    let e = Banco::conecta("mongodb://x", 1).await.unwrap_err();
    assert_eq!(
        e.to_string(),
        "a URL do banco começa com sqlite:, postgres:// ou mysql://."
    );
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
