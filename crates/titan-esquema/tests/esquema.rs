//! A crate sem banco: o arquivo, o replay, as inversas, a diferença e o SQL
//! de cada dialeto. A aplicação de verdade, nos três bancos, é do
//! `titan-db` (`tests/migracoes.rs`).

use titan_esquema::*;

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

fn tabela(nome: &str, colunas: Vec<ColunaDef>, indices: Vec<IndiceDef>) -> TabelaDef {
    TabelaDef { nome: nome.into(), colunas, chave: Vec::new(), indices }
}

fn unico(tabela: &str, coluna: &str) -> IndiceDef {
    IndiceDef { nome: nome_de_restricao("uq", tabela, coluna), colunas: vec![coluna.into()], unico: true }
}

fn esquema(tabelas: Vec<TabelaDef>) -> Esquema {
    Esquema { tabelas: tabelas.into_iter().map(|t| (t.nome.clone(), t)).collect() }
}

const TEXTO60: TipoDb = TipoDb::Texto { maximo: Some(60) };
const REAIS: TipoDb = TipoDb::Decimal { casas: 2 };

/// Categoria, Tag, Gasto (pertence a Categoria) e a ligação Gasto × Tag.
fn loja() -> Esquema {
    esquema(vec![
        tabela("categoria", vec![col("id", TipoDb::Id), col("nome", TEXTO60)], vec![unico("categoria", "nome")]),
        tabela("tag", vec![col("id", TipoDb::Id), col("nome", TipoDb::Texto { maximo: Some(20) })], vec![]),
        tabela(
            "gasto",
            vec![
                col("id", TipoDb::Id),
                col("descricao", TipoDb::Texto { maximo: Some(200) }),
                col("valor", REAIS),
                opcional(aponta(col("categoria_id", TipoDb::Inteiro), "categoria")),
                col("pago", TipoDb::Booleano),
                col("dia", TipoDb::Data),
            ],
            vec![],
        ),
        TabelaDef {
            nome: "gasto_tag".into(),
            colunas: vec![
                aponta(col("gasto_id", TipoDb::Inteiro), "gasto"),
                aponta(col("tag_id", TipoDb::Inteiro), "tag"),
            ],
            chave: vec!["gasto_id".into(), "tag_id".into()],
            indices: vec![],
        },
    ])
}

/// Aplica `ops` a `de`, confere que dá `para`, e que as inversas, de trás
/// para frente, voltam a `de`.
fn fecha(de: &Esquema, ops: &[Operacao], para: &Esquema) {
    let mut estado = de.clone();
    for op in ops {
        op.aplica(&mut estado).unwrap_or_else(|e| panic!("{}: {e}", op.descricao()));
    }
    mesmo(&estado, para);
    for op in ops.iter().rev() {
        op.inversa().aplica(&mut estado).unwrap_or_else(|e| panic!("inversa de {}: {e}", op.descricao()));
    }
    mesmo(&estado, de);
}

/// A ordem das colunas e dos índices não importa para "é o mesmo esquema"
/// (a coluna que entra vai ao fim): a diferença entre os dois é vazia.
fn mesmo(obtido: &Esquema, esperado: &Esquema) {
    let d = diferenca(obtido, esperado, &Padroes::new()).unwrap();
    assert!(d.operacoes.is_empty(), "sobrou: {:#?}", d.operacoes);
}

fn linhas(d: &Diferenca) -> Vec<String> {
    d.operacoes.iter().map(Operacao::descricao).collect()
}

#[test]
fn do_vazio_as_referenciadas_entram_primeiro() {
    let d = diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap();
    assert_eq!(
        linhas(&d),
        [
            "+ tabela categoria (id, nome)",
            "+ tabela gasto (id, descricao, valor, categoria_id, pago, dia)",
            "+ tabela tag (id, nome)",
            "+ tabela gasto_tag (gasto_id, tag_id)",
            "+ índice uq_categoria_nome em categoria (nome), único",
        ]
    );
    assert!(d.avisos.is_empty(), "{:?}", d.avisos);
    assert_eq!(d.nome_sugerido(true), "inicial");
    let estado = replay([("0001_inicial", d.operacoes.as_slice())]).unwrap();
    assert!(diferenca(&estado, &loja(), &Padroes::new()).unwrap().operacoes.is_empty());
}

#[test]
fn o_arquivo_vai_e_volta() {
    let d = diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap();
    let mut ops = d.operacoes.clone();
    ops.extend([
        Operacao::AdicionarColuna {
            tabela: "tag".into(),
            coluna: col("cor", TEXTO60),
            preencher: Some(Fixo::Texto("a \"b\" \\ c\nd".into())),
        },
        Operacao::MudarColuna {
            tabela: "gasto".into(),
            de: col("valor", REAIS),
            para: opcional(col("valor", TipoDb::Decimal { casas: 3 })),
            preencher: Some(Fixo::Texto("0.000".into())),
        },
        Operacao::RenomearColuna { tabela: "tag".into(), de: "cor".into(), para: "tom".into() },
        Operacao::RemoverColuna { tabela: "gasto".into(), coluna: col("pago", TipoDb::Booleano), preencher: Some(Fixo::Booleano(false)) },
        Operacao::AdicionarColuna { tabela: "gasto".into(), coluna: col("peso", TipoDb::Float), preencher: Some(Fixo::Float(1.5)) },
        Operacao::AdicionarColuna { tabela: "gasto".into(), coluna: col("n", TipoDb::Inteiro), preencher: Some(Fixo::Inteiro(-3)) },
    ]);
    let texto = escreve_migracao("0001_inicial", &ops);
    assert_eq!(le_migracao(&texto).unwrap_or_else(|e| panic!("{e}\n{texto}")), ops);
    assert!(texto.starts_with("# Migração 0001_inicial, gerada por `titan migracao criar`.\n"), "{texto}");
    assert!(
        texto.contains(
            "\n[[operacao]]\ncriar_tabela = \"gasto_tag\"\ncolunas = [\n    \
             { nome = \"gasto_id\", tipo = \"inteiro\", referencia = \"gasto\" },\n    \
             { nome = \"tag_id\", tipo = \"inteiro\", referencia = \"tag\" },\n]\n\
             chave = [\"gasto_id\", \"tag_id\"]\n"
        ),
        "{texto}"
    );
    assert!(
        texto.contains(
            "\n[[operacao]]\nmudar_coluna = \"valor\"\ntabela = \"gasto\"\n\
             de = { tipo = \"decimal\", casas = 2 }\npara = { tipo = \"decimal\", casas = 3, nulo = true }\n\
             preencher = \"0.000\"\n"
        ),
        "{texto}"
    );
}

#[test]
fn erros_de_leitura_com_linha() {
    let casos = [
        ("[[operacao]\n", "linha 1: TOML malformado"),
        ("nome = 1\n", "linha 1: chave desconhecida 'nome': a migração é uma lista de `[[operacao]]`."),
        ("# vazia\n", "a migração não tem nenhuma `[[operacao]]`."),
        ("\n[[operacao]]\ntabela = \"x\"\n", "operação 1 (linha 2): diga o que a operação faz"),
        (
            "[[operacao]]\ncriar_tabela = \"a\"\napagar_tabela = \"a\"\ncolunas = []\n",
            "uma operação faz uma coisa só, e esta tem criar_tabela e apagar_tabela.",
        ),
        ("[[operacao]]\nadicionar_coluna = \"c\"\ntipo = \"inteiro\"\n", "operação 1 (linha 1): falta `tabela`."),
        (
            "[[operacao]]\nadicionar_coluna = \"c\"\ntabela = \"t\"\ntipo = \"inteiro\"\nmaximo = 3\n",
            "`maximo` vale para texto, e 'c' é inteiro.",
        ),
        (
            "[[operacao]]\nadicionar_coluna = \"c\"\ntabela = \"t\"\ntipo = \"decimal\"\n",
            "'c' é decimal: diga as `casas`.",
        ),
        (
            "[[operacao]]\nadicionar_coluna = \"c\"\ntabela = \"t\"\ntipo = \"real\"\n",
            "'real' não é tipo de coluna",
        ),
        (
            "[[operacao]]\nadicionar_coluna = \"c\"\ntabela = \"t\"\ntipo = \"inteiro\"\nnull = true\n",
            "`null` não vale em `adicionar_coluna`",
        ),
        (
            "[[operacao]]\nadicionar_coluna = \"c\"\ntabela = \"t\"\ntipo = \"inteiro\"\npreencher = [1]\n",
            "`preencher` é um inteiro, um número com ponto, um texto ou um booleano.",
        ),
        ("[[operacao]]\nmudar_coluna = \"c\"\ntabela = \"t\"\nde = { tipo = \"inteiro\" }\n", "falta `para`, a coluna como fica."),
    ];
    for (texto, esperado) in casos {
        let e = le_migracao(texto).expect_err(texto);
        assert!(e.contains(esperado), "{texto}\n→ {e}");
    }
}

#[test]
fn o_replay_confere_cada_operacao() {
    let base = || replay([("0001", diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes.as_slice())]).unwrap();
    let casos: Vec<(Operacao, &str)> = vec![
        (
            Operacao::CriarTabela { tabela: "tag".into(), colunas: vec![col("id", TipoDb::Id)], chave: vec![] },
            "a tabela 'tag' já existe.",
        ),
        (
            Operacao::CriarTabela {
                tabela: "nota".into(),
                colunas: vec![col("id", TipoDb::Id), aponta(col("pai_id", TipoDb::Inteiro), "pedido")],
                chave: vec![],
            },
            "'pai_id' de 'nota' aponta para 'pedido', que não existe: crie 'pedido' antes.",
        ),
        (
            Operacao::CriarTabela { tabela: "nota".into(), colunas: vec![col("texto", TEXTO60)], chave: vec![] },
            "a tabela 'nota' começa pela coluna 'id' (tipo id), ou diz a `chave`.",
        ),
        (
            Operacao::CriarTabela { tabela: "Nota".into(), colunas: vec![col("id", TipoDb::Id)], chave: vec![] },
            "'Nota' não serve de nome no banco",
        ),
        (
            Operacao::ApagarTabela { tabela: "categoria".into(), colunas: vec![col("id", TipoDb::Id), col("nome", TEXTO60)], chave: vec![] },
            "'categoria' ainda tem os índices uq_categoria_nome: remova-os antes (`remover_indice`).",
        ),
        (
            Operacao::ApagarTabela { tabela: "tag".into(), colunas: vec![col("id", TipoDb::Id), col("nome", TipoDb::Texto { maximo: Some(20) })], chave: vec![] },
            "'gasto_tag' ainda aponta para 'tag': tire antes a chave estrangeira.",
        ),
        (
            Operacao::ApagarTabela { tabela: "tag".into(), colunas: vec![col("id", TipoDb::Id)], chave: vec![] },
            "as colunas de 'tag' não são as que a operação traz: ela precisa delas para ser desfeita (id: id, nome: texto até 20).",
        ),
        (
            Operacao::RemoverColuna { tabela: "categoria".into(), coluna: col("nome", TEXTO60), preencher: None },
            "o índice 'uq_categoria_nome' usa a coluna 'nome': remova-o antes (`remover_indice`).",
        ),
        (
            Operacao::RemoverColuna { tabela: "gasto".into(), coluna: col("valor", TipoDb::Inteiro), preencher: None },
            "a coluna 'valor' de 'gasto' é decimal com 2 casas, e a operação diz inteiro.",
        ),
        (
            Operacao::MudarColuna { tabela: "gasto".into(), de: col("dia", TipoDb::Data), para: col("dia", TipoDb::DataHora), preencher: None },
            "mudar 'dia' de data para data_hora não é automático: crie uma coluna nova e copie os valores no código.",
        ),
        (
            Operacao::MudarColuna { tabela: "gasto".into(), de: col("valor", REAIS), para: col("valor", TipoDb::Float), preencher: None },
            "",
        ),
        (
            Operacao::MudarColuna { tabela: "gasto".into(), de: col("pago", TipoDb::Booleano), para: col("pago", TipoDb::Inteiro), preencher: None },
            "mudar 'pago' de booleano para inteiro não é automático",
        ),
        (
            Operacao::MudarColuna {
                tabela: "gasto".into(),
                de: col("descricao", TipoDb::Texto { maximo: Some(200) }),
                para: col("descricao", TipoDb::Texto { maximo: None }),
                preencher: None,
            },
            "",
        ),
        (
            Operacao::MudarColuna { tabela: "categoria".into(), de: col("nome", TEXTO60), para: col("nome", TipoDb::Texto { maximo: None }), preencher: None },
            "o índice 'uq_categoria_nome' usa 'nome', um texto sem tamanho: dê um `tamanho a..b` ao campo (até 768).",
        ),
        (
            Operacao::RenomearColuna { tabela: "gasto".into(), de: "categoria_id".into(), para: "grupo_id".into() },
            "'categoria_id' é uma chave estrangeira: renomeá-la não é automático.",
        ),
        (
            Operacao::RenomearColuna { tabela: "gasto".into(), de: "valor".into(), para: "dia".into() },
            "'gasto' já tem a coluna 'dia'.",
        ),
        (
            Operacao::CriarIndice {
                tabela: "gasto".into(),
                indice: IndiceDef { nome: "uq_categoria_nome".into(), colunas: vec!["valor".into()], unico: true },
            },
            "o índice 'uq_categoria_nome' já existe (em 'categoria').",
        ),
        (
            Operacao::AdicionarColuna { tabela: "gasto".into(), coluna: col("total", REAIS), preencher: Some(Fixo::Texto("1.234".into())) },
            "'1.234' tem mais de 2 casas.",
        ),
        (
            Operacao::AdicionarColuna { tabela: "gasto".into(), coluna: col("total", REAIS), preencher: Some(Fixo::Float(1.5)) },
            "o `preencher` de 'total' é um número com ponto (o decimal vai como texto, \"32.90\"), e a coluna é decimal com 2 casas.",
        ),
        (
            Operacao::AdicionarColuna { tabela: "gasto".into(), coluna: col("quando", TipoDb::Data), preencher: Some(Fixo::Texto("2026-02-30".into())) },
            "o `preencher` de 'quando' não é uma data AAAA-MM-DD",
        ),
        (
            Operacao::AdicionarColuna {
                tabela: "gasto".into(),
                coluna: aponta(col("tag_id", TipoDb::Inteiro), "tag"),
                preencher: Some(Fixo::Inteiro(1)),
            },
            "'tag_id' é uma chave estrangeira: não há valor fixo que sirva de `preencher`.",
        ),
        (
            Operacao::RemoverIndice { tabela: "categoria".into(), indice: IndiceDef { nome: "uq_categoria_nome".into(), colunas: vec!["nome".into()], unico: false } },
            "o índice 'uq_categoria_nome' é (nome), único, e a operação diz (nome).",
        ),
    ];
    for (op, esperado) in casos {
        let resultado = op.aplica(&mut base());
        if esperado.is_empty() {
            resultado.unwrap_or_else(|e| panic!("{}: {e}", op.descricao()));
        } else {
            let e = resultado.expect_err(&op.descricao());
            assert!(e.contains(esperado), "{}\n→ {e}", op.descricao());
        }
    }
    // O replay diz a migração e a operação.
    let ops = [Operacao::RenomearColuna { tabela: "nada".into(), de: "a".into(), para: "b".into() }];
    assert_eq!(
        replay([("0002_x", &ops[..])]).unwrap_err(),
        "0002_x, operação 1 (`renomear_coluna`): a tabela 'nada' não existe."
    );
}

#[test]
fn mudancas_em_fases_fecham_e_desfazem() {
    let de = loja();
    let mut para = loja();
    // Categoria sai (e Gasto perde a relação), Tag ganha cor obrigatória
    // com padrão, Gasto: valor com 3 casas, descricao opcional, nota nova
    // obrigatória (zero com aviso), pago sai, e uma relação nova com uma
    // tabela nova (Conta). O índice de categoria sai junto.
    para.tabelas.remove("categoria");
    let tag = para.tabelas.get_mut("tag").unwrap();
    tag.colunas.push(col("cor", TEXTO60));
    tag.indices.push(IndiceDef { nome: "ix_tag_cor".into(), colunas: vec!["cor".into()], unico: false });
    let gasto = para.tabelas.get_mut("gasto").unwrap();
    gasto.colunas.retain(|c| c.nome != "pago" && c.nome != "categoria_id");
    gasto.colunas[2] = col("valor", TipoDb::Decimal { casas: 3 });
    gasto.colunas[1] = opcional(col("descricao", TipoDb::Texto { maximo: Some(200) }));
    gasto.colunas.push(col("nota", TEXTO60));
    gasto.colunas.push(opcional(aponta(col("conta_id", TipoDb::Inteiro), "conta")));
    gasto.colunas.push(col("ativo", TipoDb::Booleano));
    para.tabelas.insert("conta".into(), tabela("conta", vec![col("id", TipoDb::Id), col("banco", TEXTO60)], vec![]));
    let mut padroes = Padroes::new();
    padroes.insert(("tag".into(), "cor".into()), Fixo::Texto("cinza".into()));

    let d = diferenca(&de, &para, &padroes).unwrap();
    assert_eq!(
        linhas(&d),
        [
            "- índice uq_categoria_nome",
            "- coluna gasto.categoria_id",
            "- coluna gasto.pago",
            "~ coluna gasto.descricao: texto até 200 → texto até 200?",
            "~ coluna gasto.valor: decimal com 2 casas → decimal com 3 casas",
            "- tabela categoria",
            "+ tabela conta (id, banco)",
            "+ coluna gasto.nota: texto até 60",
            "+ coluna gasto.conta_id: inteiro? → conta",
            "+ coluna gasto.ativo: booleano",
            "+ coluna tag.cor: texto até 60",
            "+ índice ix_tag_cor em tag (cor)",
        ]
    );
    assert_eq!(
        d.avisos,
        [
            "as linhas que já existem em 'gasto' recebem 'nota' = \"\": confira o `preencher`, ou dê um \
             `padrao` ao campo e crie a migração de novo.",
            "as linhas que já existem em 'gasto' recebem 'ativo' = false: confira o `preencher`, ou dê \
             um `padrao` ao campo e crie a migração de novo.",
            "em 'gasto', 'pago' sai e 'ativo' entra, do mesmo tipo: se for uma renomeação, troque as \
             duas operações por `renomear_coluna = \"pago\"` com `para = \"ativo\"`, ou os dados de \
             'pago' se perdem.",
        ]
    );
    let cor = d.operacoes.iter().find_map(|op| match op {
        Operacao::AdicionarColuna { coluna, preencher, .. } if coluna.nome == "cor" => preencher.clone(),
        _ => None,
    });
    assert_eq!(cor, Some(Fixo::Texto("cinza".into())));
    // O `descricao` opcional leva o `preencher` da volta.
    assert!(d.operacoes.iter().any(|op| matches!(op,
        Operacao::MudarColuna { de, preencher: Some(Fixo::Texto(s)), .. } if de.nome == "descricao" && s.is_empty())));
    assert_eq!(d.nome_sugerido(false), "alteracoes");
    fecha(&de, &d.operacoes, &para);
    // E o SQL de cada banco sai para cada passo, sem erro.
    for dialeto in Dialeto::TODOS {
        sql_da_migracao(&d.operacoes, &de, dialeto).unwrap_or_else(|e| panic!("{dialeto:?}: {e}"));
    }
}

#[test]
fn ciclo_de_chaves_entra_e_sai_em_dois_passos() {
    // Pessoa aponta para Time (o time do coração) e Time para Pessoa (o
    // capitão), e Pessoa para ela mesma (quem indicou).
    let alvo = esquema(vec![
        tabela(
            "pessoa",
            vec![
                col("id", TipoDb::Id),
                opcional(aponta(col("time_id", TipoDb::Inteiro), "time")),
                opcional(aponta(col("indicou_id", TipoDb::Inteiro), "pessoa")),
            ],
            vec![],
        ),
        tabela("time", vec![col("id", TipoDb::Id), opcional(aponta(col("capitao_id", TipoDb::Inteiro), "pessoa"))], vec![]),
    ]);
    let d = diferenca(&Esquema::default(), &alvo, &Padroes::new()).unwrap();
    assert_eq!(
        linhas(&d),
        [
            "+ tabela pessoa (id, time_id, indicou_id)",
            "+ tabela time (id, capitao_id)",
            "~ coluna pessoa.time_id: inteiro? → inteiro? → time",
        ]
    );
    fecha(&Esquema::default(), &d.operacoes, &alvo);
    let volta = diferenca(&alvo, &Esquema::default(), &Padroes::new()).unwrap();
    assert_eq!(
        linhas(&volta),
        ["~ coluna time.capitao_id: inteiro? → pessoa → inteiro?", "- tabela pessoa", "- tabela time"]
    );
    fecha(&alvo, &volta.operacoes, &Esquema::default());
}

#[test]
fn chave_que_troca_de_tabela_velha_para_nova_vira_duas_mudancas() {
    let de = loja();
    let mut para = loja();
    para.tabelas.remove("categoria");
    para.tabelas.insert("grupo".into(), tabela("grupo", vec![col("id", TipoDb::Id)], vec![]));
    let gasto = para.tabelas.get_mut("gasto").unwrap();
    gasto.colunas[3].referencia = Some("grupo".into());
    let d = diferenca(&de, &para, &Padroes::new()).unwrap();
    assert_eq!(
        linhas(&d),
        [
            "- índice uq_categoria_nome",
            "~ coluna gasto.categoria_id: inteiro? → categoria → inteiro?",
            "- tabela categoria",
            "+ tabela grupo (id)",
            "~ coluna gasto.categoria_id: inteiro? → inteiro? → grupo",
        ]
    );
    fecha(&de, &d.operacoes, &para);
}

#[test]
fn diferencas_que_nao_sao_automaticas() {
    let de = loja();
    let mut para = loja();
    para.tabelas.get_mut("gasto").unwrap().colunas[5] = col("dia", TipoDb::DataHora);
    assert_eq!(
        diferenca(&de, &para, &Padroes::new()).unwrap_err(),
        "em 'gasto': mudar 'dia' de data para data_hora não é automático: crie uma coluna nova e copie os valores no código."
    );
    let mut para = loja();
    para.tabelas.get_mut("gasto_tag").unwrap().chave = vec!["tag_id".into(), "gasto_id".into()];
    assert!(diferenca(&de, &para, &Padroes::new()).unwrap_err().starts_with("a chave de 'gasto_tag' mudou"));
    // Obrigatória sem zero e sem padrão: só com a tabela vazia, com aviso.
    let mut para = loja();
    para.tabelas.get_mut("tag").unwrap().colunas.push(col("desde", TipoDb::Data));
    para.tabelas.get_mut("tag").unwrap().colunas.push(aponta(col("dono_id", TipoDb::Inteiro), "categoria"));
    let d = diferenca(&de, &para, &Padroes::new()).unwrap();
    assert_eq!(
        d.avisos,
        [
            "'tag.desde' é obrigatória e não tem `padrao`: a migração só passa com 'tag' vazia. Dê um \
             `padrao` ao campo, ou escreva o `preencher` na migração.",
            "'tag.dono_id' é obrigatória e aponta para 'categoria': a migração só passa com 'tag' vazia. \
             Se já há linhas, faça a relação opcional, preencha e depois a torne obrigatória.",
        ]
    );
    assert_eq!(d.nome_sugerido(false), "tag");
}

fn sqls(op: &Operacao, antes: &Esquema) -> [Vec<String>; 3] {
    Dialeto::TODOS.map(|d| sql(op, antes, d).unwrap_or_else(|e| panic!("{d:?}: {e}")))
}

#[test]
fn sql_de_criar_tabela_com_chave_estrangeira() {
    let vazio = Esquema::default();
    let mut com_categoria = vazio.clone();
    let criar_categoria = Operacao::CriarTabela {
        tabela: "categoria".into(),
        colunas: vec![col("id", TipoDb::Id), col("nome", TEXTO60)],
        chave: vec![],
    };
    criar_categoria.aplica(&mut com_categoria).unwrap();
    let criar_gasto = Operacao::CriarTabela {
        tabela: "gasto".into(),
        colunas: vec![col("id", TipoDb::Id), col("valor", REAIS), opcional(aponta(col("categoria_id", TipoDb::Inteiro), "categoria"))],
        chave: vec![],
    };
    let [pg, my, lite] = sqls(&criar_gasto, &com_categoria);
    assert_eq!(
        pg,
        [
            "CREATE TABLE \"gasto\" (\n    \"id\" BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,\n    \
             \"valor\" NUMERIC(28, 2) NOT NULL,\n    \"categoria_id\" BIGINT,\n    \
             CONSTRAINT \"fk_gasto_categoria_id\" FOREIGN KEY (\"categoria_id\") REFERENCES \"categoria\" (\"id\")\n)",
            "CREATE INDEX \"fk_gasto_categoria_id\" ON \"gasto\" (\"categoria_id\")",
        ]
    );
    assert_eq!(
        my,
        [
            "CREATE TABLE `gasto` (\n    `id` BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,\n    \
             `valor` DECIMAL(28, 2) NOT NULL,\n    `categoria_id` BIGINT,\n    \
             INDEX `fk_gasto_categoria_id` (`categoria_id`),\n    \
             CONSTRAINT `fk_gasto_categoria_id` FOREIGN KEY (`categoria_id`) REFERENCES `categoria` (`id`)\n)",
        ]
    );
    assert_eq!(lite[0].lines().next().unwrap(), "CREATE TABLE \"gasto\" (");
    assert_eq!(lite[1], "CREATE INDEX \"fk_gasto_categoria_id\" ON \"gasto\" (\"categoria_id\")");
    // A tabela de ligação: chave composta.
    let estado = replay([("0001", diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes.as_slice())]).unwrap();
    let mut sem_ligacao = estado.clone();
    sem_ligacao.tabelas.remove("gasto_tag");
    let t = &estado.tabelas["gasto_tag"];
    let op = Operacao::CriarTabela { tabela: t.nome.clone(), colunas: t.colunas.clone(), chave: t.chave.clone() };
    let [pg, _, _] = sqls(&op, &sem_ligacao);
    assert!(pg[0].contains("\"gasto_id\" BIGINT NOT NULL,\n    \"tag_id\" BIGINT NOT NULL,\n    PRIMARY KEY (\"gasto_id\", \"tag_id\"),"), "{}", pg[0]);
    assert_eq!(pg.len(), 3, "{pg:?}");
}

#[test]
fn sql_de_coluna_obrigatoria_numa_tabela_que_existe() {
    let estado = replay([("0001", diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes.as_slice())]).unwrap();
    let op = Operacao::AdicionarColuna {
        tabela: "tag".into(),
        coluna: col("cor", TEXTO60),
        preencher: Some(Fixo::Texto("it's \\ ok".into())),
    };
    let [pg, my, lite] = sqls(&op, &estado);
    assert_eq!(
        pg,
        [
            "ALTER TABLE \"tag\" ADD COLUMN \"cor\" VARCHAR(60) COLLATE \"C\"",
            "UPDATE \"tag\" SET \"cor\" = 'it''s \\ ok'",
            "ALTER TABLE \"tag\" ALTER COLUMN \"cor\" SET NOT NULL",
        ]
    );
    assert_eq!(
        my,
        [
            "ALTER TABLE `tag` ADD COLUMN `cor` VARCHAR(60) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL",
            "UPDATE `tag` SET `cor` = 'it''s \\\\ ok'",
            "ALTER TABLE `tag` MODIFY COLUMN `cor` VARCHAR(60) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL",
        ]
    );
    assert_eq!(
        lite,
        [
            "CREATE TABLE \"titan_novo_tag\" (\n    \"id\" INTEGER PRIMARY KEY AUTOINCREMENT,\n    \"nome\" TEXT NOT NULL,\n    \"cor\" TEXT NOT NULL\n)",
            "INSERT INTO \"titan_novo_tag\" (\"id\", \"nome\", \"cor\") SELECT \"id\", \"nome\", 'it''s \\ ok' FROM \"tag\"",
            "DELETE FROM sqlite_sequence WHERE name = 'titan_novo_tag'",
            "INSERT INTO sqlite_sequence (name, seq) SELECT 'titan_novo_tag', seq FROM sqlite_sequence WHERE name = 'tag'",
            "DROP TABLE \"tag\"",
            "ALTER TABLE \"titan_novo_tag\" RENAME TO \"tag\"",
        ]
    );
    // A opcional, sem chave, é um ADD COLUMN também no SQLite.
    let op = Operacao::AdicionarColuna { tabela: "tag".into(), coluna: opcional(col("cor", TEXTO60)), preencher: None };
    assert_eq!(sqls(&op, &estado)[2], ["ALTER TABLE \"tag\" ADD COLUMN \"cor\" TEXT"]);
}

#[test]
fn sql_de_mudar_coluna() {
    let estado = replay([("0001", diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes.as_slice())]).unwrap();
    // Menos casas, e obrigatória → opcional.
    let op = Operacao::MudarColuna {
        tabela: "gasto".into(),
        de: col("valor", REAIS),
        para: opcional(col("valor", TipoDb::Decimal { casas: 1 })),
        preencher: Some(Fixo::Texto("0".into())),
    };
    let [pg, my, lite] = sqls(&op, &estado);
    assert_eq!(
        pg,
        [
            "ALTER TABLE \"gasto\" ALTER COLUMN \"valor\" TYPE NUMERIC(28, 1) USING CAST(\"valor\" AS NUMERIC(28, 1))",
            "ALTER TABLE \"gasto\" ALTER COLUMN \"valor\" DROP NOT NULL",
        ]
    );
    assert_eq!(
        my,
        [
            "UPDATE `gasto` SET `valor` = ROUND(`valor`, 1)",
            "ALTER TABLE `gasto` MODIFY COLUMN `valor` DECIMAL(28, 1) NULL",
        ]
    );
    assert!(
        lite[1].contains(
            "SELECT \"id\", \"descricao\", (CASE WHEN \"valor\" >= 0 THEN (\"valor\" + 5) / 10 ELSE (\"valor\" - 5) / 10 END), \"categoria_id\""
        ),
        "{lite:?}"
    );
    // A volta: obrigatória de novo, com o `preencher`.
    let mut depois = estado.clone();
    op.aplica(&mut depois).unwrap();
    let [pg, my, lite] = sqls(&op.inversa(), &depois);
    assert_eq!(
        pg,
        [
            "ALTER TABLE \"gasto\" ALTER COLUMN \"valor\" TYPE NUMERIC(28, 2) USING CAST(\"valor\" AS NUMERIC(28, 2))",
            "UPDATE \"gasto\" SET \"valor\" = 0.00 WHERE \"valor\" IS NULL",
            "ALTER TABLE \"gasto\" ALTER COLUMN \"valor\" SET NOT NULL",
        ]
    );
    assert_eq!(
        my,
        [
            "UPDATE `gasto` SET `valor` = 0.00 WHERE `valor` IS NULL",
            "ALTER TABLE `gasto` MODIFY COLUMN `valor` DECIMAL(28, 2) NOT NULL",
        ]
    );
    assert!(lite[1].contains("COALESCE((\"valor\" * 10), 0)"), "{lite:?}");
    // Tirar a chave estrangeira.
    let op = Operacao::MudarColuna {
        tabela: "gasto".into(),
        de: opcional(aponta(col("categoria_id", TipoDb::Inteiro), "categoria")),
        para: opcional(col("categoria_id", TipoDb::Inteiro)),
        preencher: None,
    };
    let [pg, my, _] = sqls(&op, &estado);
    assert_eq!(
        pg,
        ["ALTER TABLE \"gasto\" DROP CONSTRAINT \"fk_gasto_categoria_id\"", "DROP INDEX \"fk_gasto_categoria_id\""]
    );
    assert_eq!(my, ["ALTER TABLE `gasto` DROP FOREIGN KEY `fk_gasto_categoria_id`, DROP INDEX `fk_gasto_categoria_id`"]);
    let [_, my, _] = sqls(&op.inversa(), &{
        let mut e = estado.clone();
        op.aplica(&mut e).unwrap();
        e
    });
    assert_eq!(
        my,
        ["ALTER TABLE `gasto` ADD INDEX `fk_gasto_categoria_id` (`categoria_id`), ADD CONSTRAINT \
          `fk_gasto_categoria_id` FOREIGN KEY (`categoria_id`) REFERENCES `categoria` (`id`)"]
    );
    // Um texto maior: no SQLite, onde o texto não tem tamanho, nada a fazer.
    let op = Operacao::MudarColuna {
        tabela: "gasto".into(),
        de: col("descricao", TipoDb::Texto { maximo: Some(200) }),
        para: col("descricao", TipoDb::Texto { maximo: Some(300) }),
        preencher: None,
    };
    let [pg, my, lite] = sqls(&op, &estado);
    assert_eq!(
        pg,
        ["ALTER TABLE \"gasto\" ALTER COLUMN \"descricao\" TYPE VARCHAR(300) COLLATE \"C\" USING CAST(\"descricao\" AS VARCHAR(300))"]
    );
    assert_eq!(
        my,
        ["ALTER TABLE `gasto` MODIFY COLUMN `descricao` VARCHAR(300) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL"]
    );
    assert!(lite.is_empty(), "{lite:?}");
}

#[test]
fn sql_de_remover_renomear_e_indices() {
    let estado = replay([("0001", diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes.as_slice())]).unwrap();
    let op = Operacao::RemoverColuna {
        tabela: "gasto".into(),
        coluna: opcional(aponta(col("categoria_id", TipoDb::Inteiro), "categoria")),
        preencher: None,
    };
    let [pg, my, lite] = sqls(&op, &estado);
    assert_eq!(pg, ["ALTER TABLE \"gasto\" DROP COLUMN \"categoria_id\""]);
    assert_eq!(
        my,
        ["ALTER TABLE `gasto` DROP FOREIGN KEY `fk_gasto_categoria_id`", "ALTER TABLE `gasto` DROP COLUMN `categoria_id`"]
    );
    assert!(lite.iter().all(|s| !s.contains("categoria_id")), "{lite:?}");
    let op = Operacao::RenomearColuna { tabela: "categoria".into(), de: "nome".into(), para: "titulo".into() };
    assert_eq!(sqls(&op, &estado)[1], ["ALTER TABLE `categoria` RENAME COLUMN `nome` TO `titulo`"]);
    let i = unico("categoria", "nome");
    let op = Operacao::RemoverIndice { tabela: "categoria".into(), indice: i.clone() };
    let [pg, my, _] = sqls(&op, &estado);
    assert_eq!(pg, ["DROP INDEX \"uq_categoria_nome\""]);
    assert_eq!(my, ["DROP INDEX `uq_categoria_nome` ON `categoria`"]);
    let mut sem = estado.clone();
    op.aplica(&mut sem).unwrap();
    assert_eq!(
        sqls(&op.inversa(), &sem)[0],
        ["CREATE UNIQUE INDEX \"uq_categoria_nome\" ON \"categoria\" (\"nome\")"]
    );
    // A recriação no SQLite devolve os índices da tabela.
    let op = Operacao::MudarColuna {
        tabela: "categoria".into(),
        de: col("nome", TEXTO60),
        para: opcional(col("nome", TEXTO60)),
        preencher: None,
    };
    let lite = &sqls(&op, &estado)[2];
    assert_eq!(lite.last().unwrap(), "CREATE UNIQUE INDEX \"uq_categoria_nome\" ON \"categoria\" (\"nome\")");
}

#[test]
fn literais_de_cada_banco() {
    let mut estado = Esquema::default();
    Operacao::CriarTabela { tabela: "t".into(), colunas: vec![col("id", TipoDb::Id)], chave: vec![] }
        .aplica(&mut estado)
        .unwrap();
    let casos: Vec<(TipoDb, Fixo, [&str; 3])> = vec![
        (REAIS, Fixo::Texto("-0.05".into()), ["-0.05", "-0.05", "-5"]),
        (REAIS, Fixo::Inteiro(3), ["3", "3", "300"]),
        (REAIS, Fixo::Texto("7".into()), ["7.00", "7.00", "700"]),
        (TipoDb::Booleano, Fixo::Booleano(true), ["TRUE", "1", "1"]),
        (TipoDb::Float, Fixo::Float(0.5), ["0.5", "0.5", "0.5"]),
        (TipoDb::Data, Fixo::Texto("2024-02-29".into()), ["'2024-02-29'", "'2024-02-29'", "'2024-02-29'"]),
    ];
    for (tipo, fixo, esperados) in casos {
        let op = Operacao::AdicionarColuna { tabela: "t".into(), coluna: opcional(col("c", tipo)), preencher: Some(fixo.clone()) };
        for (d, esperado) in Dialeto::TODOS.into_iter().zip(esperados) {
            let s = sql(&op, &estado, d).unwrap();
            let update = s.iter().find(|s| s.starts_with("UPDATE")).unwrap_or_else(|| panic!("{s:?}"));
            assert!(update.ends_with(&format!(" = {esperado}")), "{tipo:?} {fixo:?} {d:?}: {update}");
        }
    }
}

#[test]
fn o_conjunto_de_migracoes() {
    let um = escreve_migracao("0001_inicial", &diferenca(&Esquema::default(), &loja(), &Padroes::new()).unwrap().operacoes);
    let dois = "[[operacao]]\nadicionar_coluna = \"cor\"\ntabela = \"tag\"\ntipo = \"texto\"\nmaximo = 20\nnulo = true\n";
    let lidas = le_migracoes([("0001_inicial", um.as_str()), ("0002_tag", dois)]).unwrap();
    assert_eq!(lidas.len(), 2);
    assert_eq!(lidas[1].antes, lidas[0].depois);
    assert!(lidas[1].depois.tabelas["tag"].coluna("cor").is_some());
    assert_eq!(acha(&lidas, "2").unwrap().nome, "0002_tag");
    assert_eq!(acha(&lidas, "0001").unwrap().nome, "0001_inicial");
    assert_eq!(acha(&lidas, "0002_tag").unwrap().nome, "0002_tag");
    assert_eq!(acha(&lidas, "3").unwrap_err(), "não há a migração '3': as que há são 0001_inicial, 0002_tag.");
    assert_eq!(
        lidas[1].comandos(Dialeto::Postgres, true).unwrap(),
        ["ALTER TABLE \"tag\" DROP COLUMN \"cor\""]
    );
    assert_eq!(
        texto_do_sql("0002_tag", &lidas[1].comandos(Dialeto::Mysql, false).unwrap(), Dialeto::Mysql, false),
        "-- 0002_tag: aplicar no MySQL\n\
         -- O MySQL confirma cada comando sozinho: se um falha, as operações já feitas\n\
         -- desta migração são desfeitas pelas inversas.\n\n\
         ALTER TABLE `tag` ADD COLUMN `cor` VARCHAR(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL;\n"
    );
    for (arquivos, esperado) in [
        (vec![("1_inicial", um.as_str())], "'1_inicial' não é nome de migração: são quatro dígitos, '_' e um nome em minúsculas, como 0002_gasto."),
        (vec![("0001_Inicial", um.as_str())], "'0001_Inicial' não é nome de migração"),
        (vec![("0002_a", um.as_str()), ("0002_b", dois)], "'0002_b' vem depois de '0002_a' e precisa de um número maior"),
        (vec![("0001_tag", dois)], "0001_tag, operação 1 (`adicionar_coluna`): a tabela 'tag' não existe."),
        (vec![("0001_x", "[[operacao]\n")], "0001_x: linha 1: TOML malformado"),
    ] {
        let e = le_migracoes(arquivos).unwrap_err();
        assert!(e.contains(esperado), "{e}");
    }
}
