//! O editor num projeto do Titan Web (T191, T192), com a loja de
//! `examples/web/loja`: os testes abrem os arquivos dela com o texto mudado,
//! sem gravar nada no disco.

mod comum;

use std::path::{Path, PathBuf};

use comum::LspClient;
use serde_json::{Value, json};

struct Editor {
    lsp: LspClient,
    raiz: PathBuf,
    versao: i64,
}

impl Editor {
    fn na_loja() -> Editor {
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/loja");
        Editor::em(&raiz.canonicalize().expect("a loja"))
    }

    fn em(raiz: &Path) -> Editor {
        let mut lsp = LspClient::start();
        lsp.request("initialize", json!({"processId": null, "rootUri": null, "capabilities": {}}));
        lsp.notify("initialized", json!({}));
        Editor { lsp, raiz: raiz.to_path_buf(), versao: 1 }
    }

    fn uri(&self, arquivo: &str) -> String {
        format!("file://{}", self.raiz.join(arquivo).display())
    }

    fn disco(&self, arquivo: &str) -> String {
        std::fs::read_to_string(self.raiz.join(arquivo)).unwrap_or_else(|e| panic!("{arquivo}: {e}"))
    }

    fn abre_sem_esperar(&mut self, arquivo: &str, texto: &str) {
        let uri = self.uri(arquivo);
        self.lsp.notify(
            "textDocument/didOpen",
            json!({"textDocument": {"uri": uri, "languageId": "titan", "version": 1, "text": texto}}),
        );
    }

    fn abre_com(&mut self, arquivo: &str, texto: &str) {
        self.abre_sem_esperar(arquivo, texto);
        self.espera(arquivo);
    }

    /// Lê até os problemas do arquivo: numa mudança, os dele são os últimos.
    fn espera(&mut self, arquivo: &str) {
        let uri = self.uri(arquivo);
        while self.lsp.wait_for_publish_diagnostics()["params"]["uri"] != json!(uri) {}
    }

    fn abre(&mut self, arquivo: &str) {
        let texto = self.disco(arquivo);
        self.abre_com(arquivo, &texto);
    }

    fn muda(&mut self, arquivo: &str, texto: &str) {
        self.versao += 1;
        let uri = self.uri(arquivo);
        self.lsp.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": self.versao}, "contentChanges": [{"text": texto}]}),
        );
        self.espera(arquivo);
    }

    fn fecha(&mut self, arquivo: &str) {
        let uri = self.uri(arquivo);
        self.lsp.notify("textDocument/didClose", json!({"textDocument": {"uri": uri}}));
        self.espera(arquivo);
    }

    /// `arquivo:linha:coluna mensagem` de tudo que está à mostra.
    fn problemas(&mut self) -> Vec<String> {
        let raiz = format!("file://{}/", self.raiz.display());
        self.lsp
            .problemas
            .iter()
            .flat_map(|(uri, lista)| {
                let arquivo = uri.strip_prefix(&raiz).unwrap_or(uri).to_string();
                lista.as_array().expect("uma lista").iter().map(move |d| {
                    let inicio = &d["range"]["start"];
                    let em = |campo: &str| inicio[campo].as_u64().expect("um número") + 1;
                    format!("{arquivo}:{}:{} {}", em("line"), em("character"), d["message"].as_str().expect("texto"))
                })
            })
            .collect()
    }

    fn pede(&mut self, metodo: &str, uri: &str, (linha, coluna): (usize, usize)) -> Value {
        let resposta = self.lsp.request(
            metodo,
            json!({"textDocument": {"uri": uri}, "position": {"line": linha, "character": coluna}}),
        );
        assert!(resposta.get("error").is_none(), "{resposta}");
        resposta["result"].clone()
    }

    /// Troca `de` por `para` no arquivo do disco e pede no `|` de `para`.
    fn no_cursor(&mut self, metodo: &str, arquivo: &str, de: &str, para: &str) -> Value {
        let disco = self.disco(arquivo);
        assert_eq!(disco.matches(de).count(), 1, "{arquivo}: {de}");
        let texto = disco.replace(de, para);
        let em = texto.find('|').expect("o cursor");
        let inicio = texto[..em].rfind('\n').map_or(0, |i| i + 1);
        let cursor = (texto[..em].matches('\n').count(), texto[inicio..em].encode_utf16().count());
        self.muda(arquivo, &texto.replacen('|', "", 1));
        let uri = self.uri(arquivo);
        self.pede(metodo, &uri, cursor)
    }

    fn completa(&mut self, arquivo: &str, de: &str, para: &str) -> Vec<String> {
        let resposta = self.no_cursor("textDocument/completion", arquivo, de, para);
        let itens = resposta.as_array().unwrap_or_else(|| panic!("{resposta}"));
        itens.iter().map(|i| i["label"].as_str().expect("o nome").to_string()).collect()
    }

    /// O texto do hover e `arquivo:linha` da definição, no `|` de `trecho`.
    fn sobre(&mut self, arquivo: &str, trecho: &str) -> (String, String) {
        let limpo = trecho.replacen('|', "", 1);
        let hover = self.no_cursor("textDocument/hover", arquivo, &limpo, trecho);
        let onde = self.no_cursor("textDocument/definition", arquivo, &limpo, trecho);
        let texto = hover["contents"]["value"].as_str().unwrap_or_default();
        let raiz = format!("file://{}/", self.raiz.display());
        let destino = match onde["uri"].as_str() {
            Some(uri) => {
                let linha = onde["range"]["start"]["line"].as_u64().expect("a linha") + 1;
                format!("{}:{linha}", uri.strip_prefix(&raiz).unwrap_or(uri))
            }
            None => String::new(),
        };
        (texto.trim_start_matches("```titan\n").trim_end_matches("\n```").to_string(), destino)
    }

    /// `arquivo:linha` do trecho no disco.
    fn linha(&self, arquivo: &str, trecho: &str) -> String {
        let texto = self.disco(arquivo);
        let em = texto.find(trecho).unwrap_or_else(|| panic!("{arquivo} não tem {trecho}"));
        format!("{arquivo}:{}", texto[..em].matches('\n').count() + 1)
    }

    fn arquivos(&self, extensao: &str) -> Vec<String> {
        let mut achados = Vec::new();
        for pasta in ["src", "testes"] {
            for entrada in std::fs::read_dir(self.raiz.join(pasta)).expect("a pasta") {
                let nome = entrada.expect("a entrada").file_name().to_string_lossy().into_owned();
                if nome.ends_with(extensao) {
                    achados.push(format!("{pasta}/{nome}"));
                }
            }
        }
        achados.sort();
        achados
    }

    fn sai(mut self) {
        self.lsp.shutdown_and_exit();
    }
}

fn tem(nomes: &[String], esperados: &[&str], onde: &str) {
    for esperado in esperados {
        assert!(nomes.iter().any(|n| n == esperado), "{onde}: faltou '{esperado}' em {nomes:?}");
    }
}

fn nao_tem(nomes: &[String], proibidos: &[&str], onde: &str) {
    for proibido in proibidos {
        assert!(!nomes.iter().any(|n| n == proibido), "{onde}: sobrou '{proibido}' em {nomes:?}");
    }
}

#[test]
fn t191_a_loja_aberta_nao_tem_erro_nenhum() {
    let mut e = Editor::na_loja();
    let arquivos = [e.arquivos(".titan"), e.arquivos(".html"), vec!["titan.toml".to_string()]].concat();
    assert!(arquivos.len() > 25, "{arquivos:?}");
    // Todos de uma vez, como quando o editor restaura as abas: só a última
    // mudança analisa.
    let (ultimo, outros) = arquivos.split_last().expect("há arquivos");
    for arquivo in outros {
        let texto = e.disco(arquivo);
        e.abre_sem_esperar(arquivo, &texto);
    }
    e.abre(ultimo);
    assert_eq!(e.problemas(), Vec::<String>::new());
    e.sai();
}

#[test]
fn t191_o_erro_aparece_no_arquivo_dele_mesmo_fechado() {
    let mut e = Editor::na_loja();
    // Só o catálogo está aberto. O campo que muda de nome quebra o template
    // que o usa e as sementes, que ninguém abriu.
    let bom = e.disco("src/catalogo.titan");
    e.abre("src/catalogo.titan");
    assert_eq!(e.problemas(), Vec::<String>::new());
    e.muda("src/catalogo.titan", &bom.replace("descricao: string", "resumo: string"));
    let p = e.problemas();
    assert!(p.iter().any(|p| p.starts_with("src/detalhe.html:7:17 ") && p.contains("'descricao'")), "{p:?}");
    assert!(p.iter().any(|p| p.starts_with("src/sementes.titan:")), "{p:?}");
    assert!(!p.iter().any(|p| p.contains("em '")), "o arquivo já diz onde é: {p:?}");

    // Um erro de sintaxe: só ele, no arquivo dele, e os outros como estavam.
    e.muda("src/catalogo.titan", &bom);
    assert_eq!(e.problemas(), Vec::<String>::new());
    e.muda("src/catalogo.titan", &bom.replace("return Produto.buscar(i)", "return Produto."));
    let p = e.problemas();
    assert!(matches!(p.as_slice(), [p] if p.starts_with("src/catalogo.titan:19:")), "{p:?}");

    // Desfeito, nada fica à mostra; e fechado, também não.
    e.muda("src/catalogo.titan", &bom);
    assert_eq!(e.problemas(), Vec::<String>::new());
    e.muda("src/catalogo.titan", "");
    assert!(!e.problemas().is_empty());
    e.fecha("src/catalogo.titan");
    assert_eq!(e.problemas(), Vec::<String>::new());
    e.sai();
}

#[test]
fn t191_o_que_nao_e_do_programa() {
    let mut e = Editor::na_loja();
    e.abre_com("src/rascunho.titan", "import catalogo\nfunction f(): integer\n    return 1\nend\n");
    let p = e.problemas();
    assert!(
        matches!(p.as_slice(), [p] if p.starts_with("src/rascunho.titan:1:1 este arquivo não é do programa")
            && p.contains("`rascunho = \"...\"`")),
        "{p:?}"
    );
    // A sintaxe dele se confere mesmo assim.
    e.muda("src/rascunho.titan", "function f(\n");
    let p = e.problemas();
    assert!(matches!(p.as_slice(), [p] if p.starts_with("src/rascunho.titan:2:1 ")), "{p:?}");
    e.sai();
}

#[test]
fn t191_hover_e_definicao_entre_modulos() {
    let mut e = Editor::na_loja();
    e.abre("src/app.titan");
    e.abre("src/catalogo.titan");
    let casos = [
        ("src/app.titan", "relacionados = catalogo.relacio|nados(achado)", "function relacionados(Produto): {Produto}", ("src/catalogo.titan", "function relacionados")),
        ("src/app.titan", "relacionados = cata|logo.relacionados(achado)", "módulo catalogo", ("src/catalogo.titan", "-- O catálogo, no banco")),
        ("src/app.titan", "import cata|logo", "módulo catalogo", ("src/catalogo.titan", "-- O catálogo, no banco")),
        ("src/app.titan", "function avaliar(u: contas.Usu|ario?", "Usuario: Usuario", ("src/contas.titan", "modelo Usuario")),
        ("src/app.titan", "get \"/sobre\" -> so|bre", "function sobre(): Sobre", ("src/app.titan", "function sobre")),
        ("src/app.titan", "contas_confirmacao -> contas.envia_c|onfirmacao", "function envia_confirmacao(integer)", ("src/contas.titan", "function envia_confirmacao")),
        ("src/app.titan", "rota(\"deta|lhe\", id)", "GET /p/{id} -> detalhe", ("src/app.titan", "function detalhe(")),
        ("src/catalogo.titan", "onde(cate|goria ==", "categoria: string", ("src/catalogo.titan", "categoria: string")),
    ];
    for (arquivo, trecho, hover, (destino, declara)) in casos {
        let esperado = (hover.to_string(), e.linha(destino, declara));
        assert_eq!(e.sobre(arquivo, trecho), esperado, "{arquivo}: {trecho}");
    }
    // O que é da linguagem tem tipo, e não tem arquivo.
    assert_eq!(e.sobre("src/app.titan", "sessao.avi|sa("), ("function avisa(string)".to_string(), String::new()));
    e.sai();
}

#[test]
fn t191_completa_entre_modulos() {
    let mut e = Editor::na_loja();
    e.abre("src/app.titan");
    e.abre("src/catalogo.titan");
    let inicio = "local produtos = catalogo.todos()";
    // Um módulo do programa: as funções e os tipos, e nada do gerado.
    let nomes = e.completa("src/app.titan", inicio, "local produtos = catalogo.|");
    tem(&nomes, &["todos", "busca", "preco", "Produto"], "catalogo.");
    nao_tem(&nomes, &["print", "texto"], "catalogo.");
    let nomes = e.completa("src/app.titan", inicio, "local produtos = telas.|");
    tem(&nomes, &["Inicio", "Detalhe"], "telas.");
    assert!(!nomes.iter().any(|n| n.starts_with("titan_") || n.ends_with("Instancia")), "{nomes:?}");

    // Os campos de um record de outro módulo, no meio de um `if` e pelo que
    // uma função devolve.
    let nomes = e.completa("src/app.titan", "if u ~= nil then\n        administra", "if u.|\n        administra");
    tem(&nomes, &["nome", "email", "salvar"], "u.");
    let nomes = e.completa("src/app.titan", inicio, "local produtos = catalogo.busca(1).|");
    tem(&nomes, &["categoria", "centavos"], "busca(1).");
    let nomes = e.completa("src/app.titan", inicio, "local produtos = catalogo.todos()[1].|");
    tem(&nomes, &["categoria"], "todos()[1].");

    // As consultas.
    let busca = "return Produto.buscar(i)";
    let nomes = e.completa("src/catalogo.titan", busca, "return Produto.|");
    tem(&nomes, &["onde", "ordenar", "buscar", "todos"], "Produto.");
    let nomes = e.completa("src/catalogo.titan", busca, "return Produto.onde(id == i).|");
    tem(&nomes, &["primeiro", "todos"], "onde().");
    let nomes = e.completa("src/catalogo.titan", busca, "return Produto.onde(ca|)");
    assert_eq!(&nomes[..5], ["id", "nome", "descricao", "categoria", "centavos"], "as colunas primeiro");
    tem(&nomes, &["i"], "onde(");

    // As rotas, os nomes entre aspas e os tipos.
    let nomes = e.completa("src/app.titan", "get \"/sobre\" -> sobre", "get \"/sobre\" -> fotos.|");
    tem(&nomes, &["mostra", "trocar", "troca"], "-> fotos.");
    let nomes = e.completa("src/app.titan", "rota(\"detalhe\", id)", "rota(\"|\", id)");
    tem(&nomes, &["detalhe", "contas.entrar", "fotos.mostra"], "rota(\"");
    let nomes = e.completa("src/app.titan", "return web.redireciona(rota(\"detalhe\", id))", "return web.redireciona(rota(\"|");
    tem(&nomes, &["detalhe"], "rota(\" sem fim");
    let nomes = e.completa("src/app.titan", "local texto? = sessao.aviso()", "tarefa(\"|\")");
    tem(&nomes, &["contas_confirmacao"], "tarefa(\"");
    let nomes = e.completa("src/catalogo.titan", "function busca(i: integer)", "function busca(i: |)");
    tem(&nomes, &["integer", "data_hora", "Produto"], "i: ");
    nao_tem(&nomes, &["if", "print"], "i: ");
    // Num comentário, nada.
    assert!(e.completa("src/catalogo.titan", "-- Os da mesma categoria", "-- Os da mesma |").is_empty());
    e.sai();
}

#[test]
fn t192_o_template_no_editor() {
    let mut e = Editor::na_loja();
    let arquivos = ["src/cartao.html", "src/detalhe.html", "src/inicio.html", "src/avaliar.html", "src/ui.titan"];
    for arquivo in arquivos {
        e.abre(arquivo);
    }
    // O erro sai na posição do `.html`.
    let cartao = e.disco("src/cartao.html");
    e.muda("src/cartao.html", &cartao.replace("{produto.categoria}", "{produto.tipo}"));
    assert_eq!(e.problemas(), ["src/cartao.html:4:33 o record 'Produto' não tem campo 'tipo'."]);
    e.muda("src/cartao.html", &cartao.replace("</h2>", ""));
    let p = e.problemas();
    assert!(matches!(p.as_slice(), [p] if p.starts_with("src/cartao.html:")), "{p:?}");
    e.muda("src/cartao.html", &cartao);
    assert_eq!(e.problemas(), Vec::<String>::new());

    let casos = [
        ("src/cartao.html", "{produto.cate|goria}", "categoria: string", ("src/catalogo.titan", "categoria: string")),
        ("src/cartao.html", "<Pre|co centavos", "componente Preco\n    prop centavos: integer\nend", ("src/ui.titan", "componente Preco")),
        ("src/inicio.html", "{rota(\"deta|lhe\", p.id)}", "GET /p/{id} -> detalhe", ("src/app.titan", "function detalhe(")),
        ("src/inicio.html", "<ui.Car|tao produto={p}>", "componente Cartao\n    prop produto: Produto\nend", ("src/ui.titan", "componente Cartao")),
        ("src/inicio.html", "produto={|p}", "p: Produto", ("src/inicio.html", "{#para p em")),
        ("src/detalhe.html", "avaliacoes.estre|las(a.nota)", "function estrelas(integer): string", ("src/avaliacoes.titan", "function estrelas")),
        ("src/ui.titan", "visao \"car|tao.html\"", "`cartao.html`", ("src/cartao.html", "<article")),
    ];
    for (arquivo, trecho, hover, (destino, declara)) in casos {
        let esperado = (hover.to_string(), e.linha(destino, declara));
        assert_eq!(e.sobre(arquivo, trecho), esperado, "{arquivo}: {trecho}");
    }

    // As props e os membros, com a chave fechada e sem ela.
    for para in ["{|}", "{|"] {
        let nomes = e.completa("src/cartao.html", "{produto.categoria}", para);
        tem(&nomes, &["produto", "rota", "nil"], para);
        nao_tem(&nomes, &["self", "function", "titan_partes"], para);
    }
    for para in ["{produto.|}", "{produto.|", "{#se produto.|}", "{#se produto.|"] {
        tem(&e.completa("src/cartao.html", "{produto.categoria}", para), &["nome", "categoria"], para);
    }
    // Num atributo que ainda não fechou, e na variável de um `{#para}`.
    tem(&e.completa("src/cartao.html", "<Preco centavos={produto.centavos} />", "<Preco centavos={produto.|"), &["centavos"], "atributo");
    tem(&e.completa("src/inicio.html", "Ver detalhes", "{p.|}"), &["nome", "centavos"], "{#para}");
    // As tags, os atributos de um componente e os blocos.
    let nomes = e.completa("src/detalhe.html", "<ui.Preco centavos={produto.centavos} />", "<|");
    tem(&nomes, &["ui.Preco", "ui.Moldura", "carrinho.Comprar"], "<");
    let nomes = e.completa("src/detalhe.html", "<ui.Preco centavos={produto.centavos} />", "<ui.|");
    assert_eq!(nomes, ["Moldura", "Cartao", "Preco"]);
    assert_eq!(e.completa("src/detalhe.html", "<ui.Preco centavos={produto.centavos} />", "<ui.Preco |/>"), ["centavos", "carregar"]);
    assert_eq!(e.completa("src/detalhe.html", "{avaliacoes.resumo(opinioes)}", "{#|"), ["se", "para"]);
    // O formulário: a rota do `acao`, os campos do record dela.
    let nomes = e.completa("src/avaliar.html", "rota(\"avalia\"", "rota(\"|\"");
    tem(&nomes, &["avalia", "contas.entra"], "acao");
    let botao = "<button>Enviar avaliação</button>";
    assert_eq!(e.completa("src/avaliar.html", botao, "{@erro |}"), ["nome", "nota", "comentario"]);
    assert_eq!(e.completa("src/avaliar.html", botao, "<input name=\"|\">"), ["nome", "nota", "comentario"]);
    e.sai();
}

/// As mensagens de `traducoes/`, num projeto pequeno: a loja não tem.
#[test]
fn t192_as_traducoes_no_editor() {
    let raiz = std::env::temp_dir().join(format!("titan-lsp-t192-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&raiz);
    let arquivos = [
        ("titan.toml", "[pacote]\nnome = \"mural\"\nprincipal = \"src/app.titan\"\n"),
        ("traducoes/pt-BR.toml", "titulo = \"Mural\"\n\n[aviso]\nola = \"Olá, {nome}!\"\n"),
        ("traducoes/en.toml", "titulo = \"Board\"\n\n[aviso]\nola = \"Hello, {nome}!\"\n"),
        ("src/mural.html", "<h1>{t(\"titulo\")}</h1>\n<p>{t(\"aviso.ola\", {nome = quem})}</p>\n"),
        (
            "src/app.titan",
            "componente Mural\n    prop quem: string\n    visao \"mural.html\"\nend\n\nrotas web\n    \
             get \"/\" -> inicio como tela\nend\n\nfunction inicio(): Mural\n    return {quem = \"Ana\"}\nend\n",
        ),
    ];
    for (arquivo, texto) in arquivos {
        let caminho = raiz.join(arquivo);
        std::fs::create_dir_all(caminho.parent().expect("a pasta")).expect("a pasta");
        std::fs::write(caminho, texto).expect("o arquivo");
    }
    let mut e = Editor::em(&raiz.canonicalize().expect("a raiz"));
    e.abre("src/mural.html");
    e.abre("traducoes/en.toml");
    assert_eq!(e.problemas(), Vec::<String>::new());

    let (texto, onde) = e.sobre("src/mural.html", "t(\"aviso.o|la\"");
    assert_eq!(texto, "- **pt-BR**: Olá, {nome}!\n- **en**: Hello, {nome}!");
    assert_eq!(onde, "traducoes/pt-BR.toml:4");
    assert_eq!(e.completa("src/mural.html", "t(\"titulo\")", "t(\"|\")"), ["aviso.ola", "titulo"]);

    // A mensagem que falta num idioma sai no arquivo dele, e a chave que não
    // existe, no template.
    e.muda("src/mural.html", &e.disco("src/mural.html"));
    e.muda("traducoes/en.toml", "[aviso]\nola = \"Hello, {nome}!\"\n");
    let p = e.problemas();
    assert!(matches!(p.as_slice(), [p] if p.starts_with("traducoes/en.toml:") && p.contains("titulo")), "{p:?}");
    e.muda("traducoes/en.toml", &e.disco("traducoes/en.toml"));
    e.muda("src/mural.html", "<h1>{t(\"titulos\")}</h1>\n");
    let p = e.problemas();
    assert!(p.iter().any(|p| p.starts_with("src/mural.html:1:") && p.contains("titulos")), "{p:?}");

    // O que muda fora do editor.
    e.muda("src/mural.html", &e.disco("src/mural.html"));
    e.fecha("traducoes/en.toml");
    assert_eq!(e.problemas(), Vec::<String>::new());
    std::fs::write(raiz.join("traducoes/en.toml"), "titulo = \"Board\"\n").expect("o arquivo");
    e.lsp.notify("workspace/didChangeWatchedFiles", json!({"changes": []}));
    e.espera("src/mural.html");
    let p = e.problemas();
    assert!(matches!(p.as_slice(), [p] if p.starts_with("traducoes/en.toml:") && p.contains("aviso.ola")), "{p:?}");
    e.sai();
    std::fs::remove_dir_all(&raiz).expect("a pasta do teste");
}
