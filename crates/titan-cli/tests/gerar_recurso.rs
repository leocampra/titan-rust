//! T190: `titan gerar modelo|recurso|controlador|componente`. O que eles
//! escrevem compila, migra e passa nos testes que veio junto; e o que não dá
//! para gerar é recusado sem mudar um arquivo do projeto.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn titan(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_titan"))
        .env("TITAN_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("titan")
}

fn textos(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn gera(dir: &Path, args: &[&str]) -> String {
    let saida = titan(dir, &[&["gerar"], args].concat());
    assert!(saida.status.success(), "titan gerar {}: {}", args.join(" "), textos(&saida));
    textos(&saida)
}

/// Um projeto novo, numa pasta só deste teste.
fn projeto(nome: &str) -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gerar-{nome}"));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("pasta");
    assert!(titan(&base, &["novo", nome]).status.success());
    base.join(nome)
}

fn troca(caminho: &Path, de: &str, para: &str) {
    let texto = std::fs::read_to_string(caminho).expect("lê");
    assert!(texto.contains(de), "{de:?} em {}", caminho.display());
    std::fs::write(caminho, texto.replacen(de, para, 1)).expect("grava");
}

/// Todos os arquivos do projeto, menos o que o build faz.
fn retrato(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut saida = BTreeMap::new();
    let mut pastas = vec![dir.to_path_buf()];
    while let Some(pasta) = pastas.pop() {
        for entrada in std::fs::read_dir(&pasta).expect("pasta").map(|e| e.expect("entrada").path()) {
            if entrada.is_dir() {
                if !entrada.ends_with("build") {
                    pastas.push(entrada);
                }
            } else {
                saida.insert(entrada.clone(), std::fs::read(&entrada).expect("lê"));
            }
        }
    }
    saida
}

/// O aceite da T190: as contas e dois recursos com dono, um apontando para o
/// outro. Os testes escritos passam, e acusam quando a consulta deixa de
/// começar pelo dono.
#[test]
fn o_recurso_com_dono() {
    let dir = projeto("diario");
    gera(&dir, &["autenticacao"]);
    gera(&dir, &["recurso", "Categoria", "dono:contas.Usuario", "nome:string"]);
    let saida = gera(
        &dir,
        &[
            "recurso",
            "Gasto",
            "dono:contas.Usuario",
            "descricao:string",
            "valor:decimal(12,2)",
            "dia:data",
            "pago:boolean",
            "nota:texto?",
            "categoria:categorias.Categoria?",
            "origem:categorias.Categoria",
        ],
    );
    assert!(saida.contains("criada: migracoes/0003_gastos.toml") && !saida.contains("Atenção"), "{saida}");
    let rotas = textos(&titan(&dir, &["rotas"]));
    for rota in ["/gastos/{id}/editar", "gastos.atualiza", "gastos.remove"] {
        assert!(rotas.contains(rota), "{rota} em {rotas}");
    }
    // As páginas usam a moldura que já existe, e nenhuma nova é escrita.
    assert!(!dir.join("src/moldura.titan").exists());
    let lista = std::fs::read_to_string(dir.join("src/gastos_lista.html")).expect("lista");
    assert!(lista.starts_with("<contas.Moldura titulo=\"Gastos\">") && lista.contains(">Descrição</th>"), "{lista}");

    // Excluir uma categoria em uso: o erro tem lugar na página dela.
    std::fs::write(
        dir.join("testes/em_uso.titan"),
        "import categorias\nimport contas\nimport gastos\nimport teste\n\n\
         function teste_categoria_em_uso_nao_sai()\n\
         \x20   local u = contas.Usuario.criar({nome = \"Ana\", email = \"ana@exemplo.com\", senha_resumo = \"-\"})\n\
         \x20   local c = categorias.Categoria.criar({dono_id = u.id, nome = \"Casa\"})\n\
         \x20   gastos.Gasto.criar({dono_id = u.id, descricao = \"Luz\", valor = 90, dia = \"2026-12-01\", pago = true, nota = nil, \
         categoria_id = nil, origem_id = c.id})\n\
         \x20   local n = teste.navegador()\n\
         \x20   n:entra(u.id, u.versao_da_sessao)\n\
         \x20   teste.contem(n:abre(\"/categorias/1\").corpo, \"titan-erro-id\")\n\
         \x20   local r = n:envia_por(\"DELETE\", \"/categorias/1\", {})\n\
         \x20   teste.contem(r.erros[\"id\"], \"outros registros apontam para este\")\n\
         \x20   teste.igual(categorias.Categoria.contar(), 1)\n\
         end\n",
    )
    .expect("grava");
    let testes = titan(&dir, &["testar"]);
    let saida = textos(&testes);
    assert!(testes.status.success(), "{saida}");
    assert!(saida.contains("20 testes passaram"), "{saida}");

    // Sem o dono na consulta, os testes escritos acusam.
    troca(&dir.join("src/gastos.titan"), "Gasto.onde(dono_id == u.id and id == qual)", "Gasto.onde(id == qual)");
    troca(
        &dir.join("src/gastos.titan"),
        "categorias.Categoria.onde(dono_id == u.id and id == d.origem_id)",
        "categorias.Categoria.onde(id == d.origem_id)",
    );
    let testes = titan(&dir, &["testar", "gastos"]);
    let saida = textos(&testes);
    assert!(!testes.status.success(), "{saida}");
    assert!(saida.contains("2 de 7 falharam"), "{saida}");
    for nome in ["o_de_outra_pessoa_e_404", "origem_de_outra_pessoa_nao_vale"] {
        assert!(saida.contains(nome), "{nome}: {saida}");
    }
}

/// Um site sem contas, com todos os tipos de campo, a página, o componente e
/// a ilha. As contas vêm depois e entram na moldura do site.
#[test]
fn o_projeto_sem_contas() {
    let dir = projeto("vitrine");
    gera(&dir, &["modelo", "Marca", "nome:string:unico"]);
    gera(&dir, &["controlador", "painel", "inicio", "do_mes"]);
    gera(&dir, &["componente", "Cartao", "titulo:string", "destaque:boolean"]);
    gera(&dir, &["componente", "Contador", "inicial:integer", "--ilha"]);
    let saida = gera(
        &dir,
        &[
            "recurso",
            "Produto",
            "nome:string:unico",
            "descricao:texto",
            "preco:decimal(10,2)",
            "peso:float?",
            "estoque:integer:indice",
            "ativo:boolean",
            "lancado:data?",
            "visto:data_hora",
            "marca:marcas.Marca",
            "outra:marcas.Marca?",
        ],
    );
    assert!(saida.contains("Atenção: qualquer visitante lê, altera e exclui em /produtos."), "{saida}");
    // O exemplo do teste cria um produto, que cria uma marca.
    gera(&dir, &["recurso", "ItemDePedido", "quantidade:integer", "produto:produtos.Produto"]);
    // O plural igual ao singular, e o nome de um módulo da linguagem.
    gera(&dir, &["recurso", "Onibus", "linha:integer"]);
    gera(&dir, &["recurso", "Email", "assunto:string?"]);
    gera(&dir, &["recurso", "Nota", "conteudo:texto", "--modulo", "anotacoes"]);
    gera(&dir, &["autenticacao"]);
    assert!(!dir.join("src/contas_moldura.html").exists());

    // Os componentes numa página, como a mensagem do gerador ensina.
    troca(&dir.join("src/painel.titan"), "import moldura\n", "import moldura\nimport cartao\nimport contador\n");
    troca(
        &dir.join("src/painel_inicio.html"),
        "<p>Esta página",
        "<cartao.Cartao titulo=\"Oi\" destaque={true}><b>dentro</b></cartao.Cartao>\n<contador.Contador inicial={7} \
         carregar=\"visivel\" />\n<p>Esta página",
    );
    troca(
        &dir.join("testes/painel.titan"),
        "    teste.igual(r.status, 200)\n",
        "    teste.igual(r.status, 200)\n    teste.contem(r.corpo, \"<b>dentro</b>\")\n    teste.contem(r.corpo, \"Abrir\")\n    \
         teste.contem(r.corpo, \"Destaque\")\n",
    );
    let testes = titan(&dir, &["testar"]);
    let saida = textos(&testes);
    assert!(testes.status.success(), "{saida}");
    assert!(saida.contains("23 testes passaram"), "{saida}");
}

/// O que não dá para gerar deixa o projeto como estava.
#[test]
fn as_recusas_nao_mudam_nada() {
    let dir = projeto("recusas");
    gera(&dir, &["modelo", "Marca", "nome:string"]);
    let recusa = |args: &[&str], esperado: &str| {
        let antes = retrato(&dir);
        let saida = titan(&dir, &[&["gerar"], args].concat());
        let texto = textos(&saida);
        assert!(!saida.status.success(), "{args:?}: {texto}");
        assert!(texto.contains(esperado), "{args:?}: esperava {esperado:?} em {texto}");
        assert!(antes == retrato(&dir), "{args:?} mudou o projeto");
    };
    recusa(&["recurso", "Nota", "dono:contas.Usuario", "texto:string"], "não achei o modelo 'contas.Usuario'");
    recusa(&["recurso", "Nota", "dono:marcas.Marca", "texto:string"], "rode antes `titan gerar autenticacao`");
    recusa(&["recurso", "Nota"], "diga os campos");
    recusa(&["recurso", "nota", "texto:string"], "comece por maiúscula");
    recusa(&["recurso", "Nota", "texto:string", "texto:string"], "aparece duas vezes");
    recusa(&["recurso", "Marca", "nome:string"], "já tem um tipo ou componente 'Marca'");
    recusa(&["recurso", "Nota", "texto:string", "--modulo", "marcas"], "já tem um módulo 'marcas'");
    recusa(&["recurso", "Nota", "texto:string", "--modulo", "sessao"], "já é um nome da linguagem");
    recusa(&["painel"], "não sei gerar 'painel'");
    recusa(&["controlador", "painel", "--ilha"], "não tem a opção `--ilha`");
    recusa(&["componente", "Cartao", "nome:string:unico"], "não da prop 'nome'");

    gera(&dir, &["autenticacao"]);
    gera(&dir, &["modelo", "Pasta", "dono:contas.Usuario", "nome:string"]);
    recusa(&["autenticacao"], "já declara `usuario -> f`");
    recusa(&["recurso", "Nota", "autor:contas.Usuario", "texto:string"], "mostraria o nome de todas as pessoas");
    recusa(&["recurso", "Nota", "pasta:pastas.Pasta", "texto:string"], "este recurso não tem dono");
    recusa(&["recurso", "Nota", "dono:contas.Usuario", "codigo:string:unico"], "valeria entre todas as pessoas");

    // Uma rota que já existe só aparece ao conferir o programa inteiro: o que
    // foi escrito volta atrás.
    troca(&dir.join("src/app.titan"), "    get \"/\" -> inicio\n", "    get \"/\" -> inicio\n    get \"/notas\" -> inicio\n");
    recusa(&["recurso", "Nota", "texto:string"], "nada foi mudado no projeto");

    // Um projeto que não compila, e um com migração por criar.
    troca(&dir.join("src/marcas.titan"), "nome: string", "nome: texto");
    recusa(&["controlador", "painel"], "o projeto não compila; corrija-o antes de gerar");
    troca(&dir.join("src/marcas.titan"), "nome: texto", "nome: string?");
    recusa(&["modelo", "Nota", "texto:string"], "rode `titan migracao criar`");
}

/// T194: os arquivos da implantação, conferidos no Swarm de homologação por
/// `e2e/implantacao/rodar.sh`.
#[test]
fn a_implantacao_do_projeto() {
    let dir = projeto("implantada");
    let recusa = |args: &[&str], porque: &str| {
        let saida = titan(&dir, &[&["gerar"], args].concat());
        let erro = String::from_utf8_lossy(&saida.stderr).into_owned();
        assert!(!saida.status.success() && erro.contains(porque), "{args:?}: {erro}");
    };
    recusa(&["implantacao", "--banco", "postgres"], "o programa não usa banco");
    gera(&dir, &["modelo", "Nota", "texto:string"]);
    recusa(&["implantacao", "producao"], "argumento inesperado: 'producao'");
    recusa(&["implantacao", "--banco", "oracle"], "não conheço o banco 'oracle'");
    recusa(&["modelo", "Outra", "texto:string", "--banco", "sqlite"], "não tem a opção `--banco`");
    assert!(!dir.join("stack.yml").exists());

    recusa(&["implantacao", "--banco", "postgres"], "acrescente \"postgres\" em `bancos`");
    let toml = std::fs::read_to_string(dir.join("titan.toml")).expect("toml");
    std::fs::write(dir.join("titan.toml"), format!("{toml}\n[web]\nbancos = [\"sqlite\", \"postgres\"]\n")).expect("grava");

    let saida = titan(&dir, &["gerar", "implantacao"]);
    let texto = String::from_utf8_lossy(&saida.stdout).into_owned();
    assert!(saida.status.success(), "{}", String::from_utf8_lossy(&saida.stderr));
    assert!(texto.contains("docker stack deploy -c stack.yml implantada\n"), "{texto}");
    let le = |nome: &str| std::fs::read_to_string(dir.join(nome)).expect(nome);
    assert_eq!(le(".dockerignore"), "# Só o executável vai para a imagem.\n*\n!implantada\n");
    let docker = le("Dockerfile");
    assert!(docker.contains("\nCOPY implantada /implantada\n") && docker.contains("\"saude\"]"), "{docker}");
    let stack = le("stack.yml");
    assert!(stack.contains("postgres://implantada:${SENHA_DO_BANCO:?"), "{stack}");
    assert!(stack.contains("TITAN_MIGRAR: \"1\"\n"), "{stack}");

    // De novo: não passa por cima do que já é do projeto.
    recusa(&["implantacao"], "'Dockerfile' já existe");
}
