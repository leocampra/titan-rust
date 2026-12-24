//! Teste de integração ponta a ponta (PRD.md, T8): invoca o binário `titanc`
//! de verdade (não as funções internas do pipeline) via `Command`, exercendo
//! a CLI como um usuário faria — `cargo test` aciona o `cargo build` do
//! binário automaticamente antes de rodar este arquivo.
//!
//! Frentes:
//! - caminho feliz: compila `examples/hello.titan` e confere **stdout e exit
//!   code** do executável gerado (critério de aceite do PRD.md, T8);
//! - caminho feliz da Fase 1 (PRD.md, T17): compila `examples/nucleo.titan`
//!   — aritmética, `if`, `while`, `for` e atribuição em funções reais
//!   (fatorial e fibonacci) — e confere stdout completo e exit code;
//! - caminho feliz da Fase 2 (PRD.md, T32): compila `examples/compostos.titan`
//!   — arrays, records e maps, incluindo mutação in-place via `&mut` e
//!   semântica de valor na atribuição — e confere stdout completo e exit
//!   code;
//! - suíte de negativos de T4/T5 rodando pelo pipeline completo: cada
//!   construção fora do subconjunto da Fase 0 precisa produzir uma mensagem
//!   de erro clara na saída do `titanc`, nunca um panic (sem "thread
//!   'main' panicked");
//! - suíte consolidada da Fase 2 (PRD.md, T31): tudo que **segue** fora de
//!   escopo após arrays/records/maps serem aceitos — métodos, `import`,
//!   `break`, bitwise, `//`, `Option`, `as` e as regras de tipos de
//!   record/map — continua rejeitado com erro claro. `v[i]`,
//!   `{...}` e `#` saíram desta lista: têm suporte real no codegen desde a
//!   T30; bitwise e `//` saíram na T61, `repeat`/`until` na T64, os
//!   retornos múltiplos na T65 (tipagem) e T66 (a tupla emitida) e o
//!   multi-assign na T67, e o que resta deles é o negativo de tipo
//!   (`1.5 & 2`, condição do `until` não-boolean, aridade de `return` e de
//!   multi-assign);
//! - arquivos `.titan` reais do Titan original nunca panicam ao serem
//!   processados (compilam ou falham com erro claro), e os que usam somente
//!   o idioma de arrays já suportado (`sieve.titan`, `selection_sort.titan`)
//!   compilam e executam de verdade quando envolvidos por um `main`.
//! - suíte consolidada da Fase 3 (PRD.md, T44): `import data` (a forma de
//!   topo sem alias/string) virou caminho feliz — saiu da tabela de fora de
//!   escopo, mesmo movimento já feito para `indexacao_de_array` etc. na
//!   T30/T31; e o que segue fora de escopo depois de `import`/capabilities
//!   serem aceitos — capability inexistente, membro inexistente em módulo ou
//!   em tipo opaco, opaco usado como record, módulo usado como valor ou
//!   atribuído, alias de `import` colidindo com nome já declarado e
//!   `import` como expressão — é rejeitado com erro claro, sem pagar o
//!   build do Polars (`--emit-rust` em todo caso negativo). Desde a T72 o
//!   alias (`import data as d`) e o método com dois-pontos
//!   (`df:soma(...)`) são formas **aceitas**, não rejeições;
//! - a prova ponta a ponta da Fase 3 (PRD.md, T45): compila e executa
//!   `examples/dados.titan` — único caminho feliz desta suíte que paga o
//!   build do Polars de propósito — conferindo stdout completo e exit code.
//! - curadoria da Fase 4 (PRD.md, T57): `CASOS_FORA_DE_ESCOPO_FASE_4` fecha
//!   com tipos soma (`enum`/`match`, que ganharam sintaxe na T75 e agora são
//!   rejeitados pelo **checker**, à espera da tipagem da T76),
//!   `.titan` importando `.titan` (mesma rejeição de `import` com string da
//!   T35) e `s[i]` (indexação de string, branch própria no checker); e o
//!   risco 5 (Cargo.toml gerado nunca depender do LSP) é conferido dentro do
//!   build de `hello.titan` já pago pelo caminho feliz, sem custo extra.
//! - abertura da Fase 5 (PRD.md, T59): as tabelas de fora-de-escopo mudam de
//!   camada onde o léxico abriu e `KEYWORDS_NOVAS_DA_T59` registra a quebra
//!   compatível das palavras-chave novas — as sete da T59 mais `with`, que
//!   a sintaxe do `match` exigiu na T75;
//! - tipos opcionais (PRD.md, T68/T69): `integer?` saiu de
//!   `CASOS_FORA_DE_ESCOPO_FASE_2` — parser e checker o aceitam, e a T69
//!   fechou a emissão, então o caso virou caminho feliz em
//!   `compila_e_executa_tipos_opcionais`;
//! - bitwise e `//` completos (PRD.md, T61): `& | ~ << >> //` percorreram
//!   lexer (T59), parser (T60) e agora checker/codegen — o caminho feliz é
//!   provado por execução real em
//!   `compila_e_executa_bitwise_e_divisao_inteira`, com `-7 // 2` dando -4
//!   (piso, não truncagem);
//! - curadoria da Fase 5 (PRD.md, T90), as duas metades do fechamento:
//!   `CASOS_FORA_DE_ESCOPO_FASE_5` recolhe os negativos que os mecanismos
//!   **novos** da fase criaram (variante que o `enum` não tem, cast que `as`
//!   não faz), e `CASOS_NEGATIVOS_DE_PROJETO` cobre os três erros de módulo
//!   da Parte B — ciclo, módulo não declarado no manifesto e nome colidindo
//!   com capability —, que precisam de vários arquivos e de um `titan.toml`
//!   e por isso têm helper próprio, `verifica_caso_negativo_de_projeto`.
//!   Do outro lado, os comentários das tabelas da Fase 4 deixaram de dizer
//!   que tipos soma estão pendentes: o que era fora de escopo virou caminho
//!   feliz, e o que ficou é só o negativo que o mecanismo trouxe.
//!   **Disciplina de custo (risco 4 da fase):** todo caso negativo roda com
//!   `--emit-rust` — os que ainda usavam só `--out` (mutação no `for`-in,
//!   fronteira de FFI, os dois de módulo da T81, a grafia antiga de
//!   `foreign import` e o arquivo inexistente) foram convertidos na T90.
//!   Eles já falhavam antes do `cargo`, mas agora isso está escrito na
//!   chamada em vez de depender de onde a falha para.

use std::path::{Path, PathBuf};
use std::process::Command;

fn titanc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_titanc"))
}

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// Raiz do workspace — `dados.titan` lê `examples/vendas.csv` por caminho
/// relativo a ela, então o executável gerado precisa rodar com este
/// diretório como cwd (T45).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Diretório temporário isolado por teste, para não colidir `build/` entre
/// execuções paralelas do `cargo test`.
fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "titanc-integration-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("cria diretório temporário de teste");
    dir
}

fn write_source(dir: &Path, filename: &str, contents: &str) -> PathBuf {
    let path = dir.join(filename);
    std::fs::write(&path, contents).expect("escreve fonte .titan de teste");
    path
}

/// Nunca deve aparecer na saída do `titanc`, em nenhum cenário — panic
/// significa que uma etapa do pipeline não tratou o erro como `Result`.
fn assert_never_panics(output: &std::process::Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked"),
        "titanc entrou em pânico (stderr): {stderr}"
    );
}

#[test]
fn compila_e_executa_hello_titan_conferindo_stdout_e_exit_code() {
    let out_dir = temp_dir("hello");

    // T124: `--alvo ambos --node` gera também o JS, conferido no `node`
    // contra a saída do binário (`confere_no_node`), sem outro `cargo`.
    let compile_output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar hello.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("hello");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary).output().expect("executa ./hello");
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), "Olá, mundo!\n");
    assert_eq!(run_output.status.code(), Some(0));
    confere_no_node::<&str>(&out_dir, "hello", &[], None, &run_output);

    // Risco 5 da Fase 4 (PRD.md, T57): `hello.titan` não tem `import`, então
    // `collect_deps` (driver.rs) só deveria listar `titan-runtime`. Reusa o
    // build já pago acima em vez de compilar de novo só para checar isso.
    let cargo_toml =
        std::fs::read_to_string(out_dir.join("build").join("hello").join("Cargo.toml"))
            .expect("lê o Cargo.toml gerado");
    assert!(
        cargo_toml.contains("titan-runtime"),
        "Cargo.toml gerado deveria depender de titan-runtime:\n{cargo_toml}"
    );
    assert!(
        !cargo_toml.contains("titan-lsp"),
        "Cargo.toml gerado não deveria depender do LSP:\n{cargo_toml}"
    );
    // Decisão técnica 9 da Fase 5 (PRD.md, T79): o crate `toml`, que lê o
    // manifesto, é dep do workspace do compilador e nunca do programa
    // gerado — mesma disciplina que o ADR 0019 impôs às deps do LSP.
    assert!(
        !cargo_toml.contains("toml = "),
        "Cargo.toml gerado não deveria depender do crate toml:\n{cargo_toml}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn compila_e_executa_nucleo_titan_conferindo_stdout_e_exit_code() {
    let out_dir = temp_dir("nucleo");

    // T124: `--alvo ambos --node` gera também o JS, conferido no `node`
    // contra a saída do binário (`confere_no_node`), sem outro `cargo`.
    let compile_output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("nucleo.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar nucleo.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("nucleo");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary).output().expect("executa ./nucleo");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        "Fatorial de 5: 120\nFibonacci de 10: 55\n"
    );
    assert_eq!(run_output.status.code(), Some(0));
    confere_no_node::<&str>(&out_dir, "nucleo", &[], None, &run_output);

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Caminho feliz da Fase 2 (PRD.md, T32): compila `examples/compostos.titan`
/// — record (construção por contexto, leitura e escrita de campo), array
/// (literal, `#`, indexação, mutação in-place por função, push via
/// `#res+1`), array de floats e map — e confere stdout completo e exit code.
/// As duas linhas mais importantes provam as decisões da fase: "Original
/// preservado" prova a semântica de valor (decisão 1, `local copia = qs;
/// copia[1] = 999` não altera `qs`); "Primeiro estoque dobrado" prova
/// parâmetros compostos por `&mut` (decisão 4, `dobrar_estoque(qs)` muda o
/// que o chamador vê).
#[test]
fn compila_e_executa_compostos_titan_conferindo_stdout_e_exit_code() {
    let out_dir = temp_dir("compostos");

    // T124: `--alvo ambos --node` gera também o JS, conferido no `node`
    // contra a saída do binário (`confere_no_node`), sem outro `cargo`.
    let compile_output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("compostos.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar compostos.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("compostos");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary).output().expect("executa ./compostos");
    let esperado = "Estoque: Parafuso x10\n\
                    Apos reposicao: 15\n\
                    Original preservado: 5\n\
                    Ordenado: 1,2,3,4,5\n\
                    Res tamanho: 5\n\
                    Res ultimo: 50\n\
                    Soma pesos: 6.75\n\
                    Primeiro estoque: Parafuso x10\n\
                    Primeiro estoque dobrado: 20\n\
                    Segundo estoque dobrado: 40\n\
                    Preco parafuso: 0.5\n\
                    Preco arruela: 0.1\n";
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));
    confere_no_node::<&str>(&out_dir, "compostos", &[], None, &run_output);

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// A prova da Fase 3 (PRD.md, T45): compila `examples/dados.titan` —
/// `import data`, leitura de `examples/vendas.csv`, dimensões (`linhas`/
/// `colunas`), extração de uma coluna como array Titan (soma via `for`,
/// exercitando a Fase 2 sobre o resultado) e as quatro agregações, incluindo
/// `soma` **pelas duas formas** (`data.soma(df, "valor")` e
/// `df.soma("valor")`) — e confere stdout completo e exit code. O binário
/// gerado roda com `workspace_root()` como cwd porque `dados.titan` lê o CSV
/// por caminho relativo à raiz do projeto.
#[test]
fn compila_e_executa_dados_titan_conferindo_stdout_e_exit_code() {
    let out_dir = temp_dir("dados");

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("dados.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar dados.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("dados");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .current_dir(workspace_root())
        .output()
        .expect("executa ./dados");
    let esperado = "Linhas: 4\n\
                    Colunas: produto,quantidade,valor\n\
                    Total de unidades (array Titan): 360\n\
                    Soma do valor (data.soma): 1250.74\n\
                    Soma do valor (df.soma): 1250.74\n\
                    Media do valor: 312.685\n\
                    Minimo do valor: 20\n\
                    Maximo do valor: 999.99\n";
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Fase 6 (T99): o mesmo `dados.titan` compilado com `--gpu` dá a saída
/// idêntica com as agregações exigidas na GPU (`TITAN_DATA_ENGINE=gpu`).
/// Paga um segundo build do Polars, agora com o `titan-gpu` (C++ da
/// OpenCL::Compute incluso). Sem dispositivo OpenCL na máquina, o programa
/// falha com a mensagem em português de "sem dispositivo", e o teste confere
/// só isso.
#[test]
fn compila_dados_titan_com_gpu_e_mantem_a_saida() {
    let out_dir = temp_dir("dados-gpu");

    let compile_output = Command::new(titanc_bin())
        .arg("--gpu")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("dados.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc --gpu falhou ao compilar dados.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let cargo_toml = std::fs::read_to_string(out_dir.join("build/dados/Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("features = [\"gpu\"]"), "{cargo_toml}");

    let run_output = Command::new(out_dir.join("dados"))
        .current_dir(workspace_root())
        .env("TITAN_DATA_ENGINE", "gpu")
        .output()
        .expect("executa ./dados");
    let stderr = String::from_utf8_lossy(&run_output.stderr);
    if stderr.contains("nenhum dispositivo OpenCL") {
        assert_eq!(run_output.status.code(), Some(1));
    } else {
        let esperado = "Linhas: 4\n\
                        Colunas: produto,quantidade,valor\n\
                        Total de unidades (array Titan): 360\n\
                        Soma do valor (data.soma): 1250.74\n\
                        Soma do valor (df.soma): 1250.74\n\
                        Media do valor: 312.685\n\
                        Minimo do valor: 20\n\
                        Maximo do valor: 999.99\n";
        assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado, "stderr: {stderr}");
        assert_eq!(run_output.status.code(), Some(0));
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// A prova da Fase 4 (PRD.md, T56): compila e executa
/// `examples/lexer.titan` — o lexer do Titan escrito em Titan, self-hosting
/// desta fase — apontando para `examples/nucleo.titan` como entrada e
/// conferindo **stdout completo e exit code**, no molde de
/// `compila_e_executa_dados_titan_conferindo_stdout_e_exit_code`. `args[1]`
/// chega pelo shim de `main` (`codegen.rs:113-119`), e a leitura do arquivo
/// usa `io.ler_arquivo` (T54) sobre bytes indexados por `texto` (T53).
#[test]
fn compila_e_executa_lexer_titan_sobre_nucleo_titan_conferindo_stdout_e_exit_code() {
    let out_dir = temp_dir("lexer");

    // T124: `--alvo ambos --node` gera também o JS, conferido no `node`
    // contra a saída do binário (`confere_no_node`), sem outro `cargo`.
    let compile_output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("lexer.titan"))
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar lexer.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("lexer");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .arg(examples_dir().join("nucleo.titan"))
        .output()
        .expect("executa ./lexer examples/nucleo.titan");
    let esperado = "PALAVRA_CHAVE 'function' 1:1\n\
                    NOME 'fatorial' 1:10\n\
                    SIMBOLO '(' 1:18\n\
                    NOME 'n' 1:19\n\
                    SIMBOLO ':' 1:20\n\
                    PALAVRA_CHAVE 'integer' 1:22\n\
                    SIMBOLO ')' 1:29\n\
                    SIMBOLO ':' 1:30\n\
                    PALAVRA_CHAVE 'integer' 1:32\n\
                    PALAVRA_CHAVE 'if' 2:5\n\
                    NOME 'n' 2:8\n\
                    SIMBOLO '<=' 2:10\n\
                    INTEIRO '1' 2:13\n\
                    PALAVRA_CHAVE 'then' 2:15\n\
                    PALAVRA_CHAVE 'return' 3:9\n\
                    INTEIRO '1' 3:16\n\
                    PALAVRA_CHAVE 'end' 4:5\n\
                    PALAVRA_CHAVE 'local' 5:5\n\
                    NOME 'resultado' 5:11\n\
                    SIMBOLO ':' 5:20\n\
                    PALAVRA_CHAVE 'integer' 5:22\n\
                    SIMBOLO '=' 5:30\n\
                    INTEIRO '1' 5:32\n\
                    PALAVRA_CHAVE 'local' 6:5\n\
                    NOME 'i' 6:11\n\
                    SIMBOLO ':' 6:12\n\
                    PALAVRA_CHAVE 'integer' 6:14\n\
                    SIMBOLO '=' 6:22\n\
                    INTEIRO '2' 6:24\n\
                    PALAVRA_CHAVE 'while' 7:5\n\
                    NOME 'i' 7:11\n\
                    SIMBOLO '<=' 7:13\n\
                    NOME 'n' 7:16\n\
                    PALAVRA_CHAVE 'do' 7:18\n\
                    NOME 'resultado' 8:9\n\
                    SIMBOLO '=' 8:19\n\
                    NOME 'resultado' 8:21\n\
                    SIMBOLO '*' 8:31\n\
                    NOME 'i' 8:33\n\
                    NOME 'i' 9:9\n\
                    SIMBOLO '=' 9:11\n\
                    NOME 'i' 9:13\n\
                    SIMBOLO '+' 9:15\n\
                    INTEIRO '1' 9:17\n\
                    PALAVRA_CHAVE 'end' 10:5\n\
                    PALAVRA_CHAVE 'return' 11:5\n\
                    NOME 'resultado' 11:12\n\
                    PALAVRA_CHAVE 'end' 12:1\n\
                    PALAVRA_CHAVE 'function' 14:1\n\
                    NOME 'fibonacci' 14:10\n\
                    SIMBOLO '(' 14:19\n\
                    NOME 'n' 14:20\n\
                    SIMBOLO ':' 14:21\n\
                    PALAVRA_CHAVE 'integer' 14:23\n\
                    SIMBOLO ')' 14:30\n\
                    SIMBOLO ':' 14:31\n\
                    PALAVRA_CHAVE 'integer' 14:33\n\
                    PALAVRA_CHAVE 'if' 15:5\n\
                    NOME 'n' 15:8\n\
                    SIMBOLO '<=' 15:10\n\
                    INTEIRO '1' 15:13\n\
                    PALAVRA_CHAVE 'then' 15:15\n\
                    PALAVRA_CHAVE 'return' 16:9\n\
                    NOME 'n' 16:16\n\
                    PALAVRA_CHAVE 'end' 17:5\n\
                    PALAVRA_CHAVE 'local' 18:5\n\
                    NOME 'a' 18:11\n\
                    SIMBOLO ':' 18:12\n\
                    PALAVRA_CHAVE 'integer' 18:14\n\
                    SIMBOLO '=' 18:22\n\
                    INTEIRO '0' 18:24\n\
                    PALAVRA_CHAVE 'local' 19:5\n\
                    NOME 'b' 19:11\n\
                    SIMBOLO ':' 19:12\n\
                    PALAVRA_CHAVE 'integer' 19:14\n\
                    SIMBOLO '=' 19:22\n\
                    INTEIRO '1' 19:24\n\
                    PALAVRA_CHAVE 'for' 20:5\n\
                    NOME 'j' 20:9\n\
                    SIMBOLO '=' 20:11\n\
                    INTEIRO '2' 20:13\n\
                    SIMBOLO ',' 20:14\n\
                    NOME 'n' 20:16\n\
                    PALAVRA_CHAVE 'do' 20:18\n\
                    PALAVRA_CHAVE 'local' 21:9\n\
                    NOME 'prox' 21:15\n\
                    SIMBOLO ':' 21:19\n\
                    PALAVRA_CHAVE 'integer' 21:21\n\
                    SIMBOLO '=' 21:29\n\
                    NOME 'a' 21:31\n\
                    SIMBOLO '+' 21:33\n\
                    NOME 'b' 21:35\n\
                    NOME 'a' 22:9\n\
                    SIMBOLO '=' 22:11\n\
                    NOME 'b' 22:13\n\
                    NOME 'b' 23:9\n\
                    SIMBOLO '=' 23:11\n\
                    NOME 'prox' 23:13\n\
                    PALAVRA_CHAVE 'end' 24:5\n\
                    PALAVRA_CHAVE 'return' 25:5\n\
                    NOME 'b' 25:12\n\
                    PALAVRA_CHAVE 'end' 26:1\n\
                    PALAVRA_CHAVE 'function' 28:1\n\
                    NOME 'main' 28:10\n\
                    SIMBOLO '(' 28:14\n\
                    NOME 'args' 28:15\n\
                    SIMBOLO ':' 28:19\n\
                    SIMBOLO '{' 28:21\n\
                    PALAVRA_CHAVE 'string' 28:22\n\
                    SIMBOLO '}' 28:28\n\
                    SIMBOLO ')' 28:29\n\
                    SIMBOLO ':' 28:30\n\
                    PALAVRA_CHAVE 'integer' 28:32\n\
                    NOME 'print' 29:5\n\
                    SIMBOLO '(' 29:10\n\
                    STRING 'Fatorial de 5: ' 29:11\n\
                    SIMBOLO '..' 29:29\n\
                    NOME 'fatorial' 29:32\n\
                    SIMBOLO '(' 29:40\n\
                    INTEIRO '5' 29:41\n\
                    SIMBOLO ')' 29:42\n\
                    SIMBOLO ')' 29:43\n\
                    NOME 'print' 30:5\n\
                    SIMBOLO '(' 30:10\n\
                    STRING 'Fibonacci de 10: ' 30:11\n\
                    SIMBOLO '..' 30:31\n\
                    NOME 'fibonacci' 30:34\n\
                    SIMBOLO '(' 30:43\n\
                    INTEIRO '10' 30:44\n\
                    SIMBOLO ')' 30:46\n\
                    SIMBOLO ')' 30:47\n\
                    PALAVRA_CHAVE 'return' 31:5\n\
                    INTEIRO '0' 31:12\n\
                    PALAVRA_CHAVE 'end' 32:1\n\
                    EOF '' 33:1\n";
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));
    confere_no_node(&out_dir, "lexer", &[examples_dir().join("nucleo.titan")], None, &run_output);

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// A verificação do T17 pede o `--emit-rust` do `nucleo.titan` "sem warnings
/// de mut" — a decisão 6 da Fase 1 exige `let mut` apenas nas variáveis
/// reatribuídas. Conferimos as duas direções: quem é reatribuída
/// (`resultado`, `i`, `a`, `b`) sai `mut`; quem não é (`prox`) sai sem.
#[test]
fn emit_rust_de_nucleo_marca_mut_apenas_nas_variaveis_reatribuidas() {
    let out_dir = temp_dir("emit-rust-nucleo");

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("nucleo.titan"))
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc --emit-rust falhou para nucleo.titan: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    for reatribuida in ["resultado", "i", "a", "b"] {
        assert!(
            stdout.contains(&format!("let mut {reatribuida}: i64")),
            "esperava `let mut {reatribuida}` no Rust gerado:\n{stdout}"
        );
    }
    assert!(
        stdout.contains("let prox: i64"),
        "`prox` nunca é reatribuída — não deveria ser `mut`:\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn emit_rust_imprime_o_rust_gerado_sem_compilar() {
    let out_dir = temp_dir("emit-rust");

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    // `args` não é lido no corpo de `hello.titan` — sai `_args` para o Rust
    // gerado não emitir `unused_variables`.
    assert!(stdout.contains("fn titan_main(_args: &mut Vec<String>) -> i64"));
    assert!(stdout.contains("titan_runtime::print(&\"Olá, mundo!\".to_string());"));
    assert!(
        !out_dir.join("build").exists(),
        "--emit-rust não deveria gerar build/"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O `_` inalcançável é o primeiro diagnóstico do checker que **não**
/// impede a compilação (T76): sai como aviso em stderr, e não como erro.
///
/// Desde a T77 o programa segue até o fim e o Rust sai — o que fecha o
/// argumento que a T76 só pôde deixar em aberto: o aviso não barra nada.
#[test]
fn curinga_inalcancavel_sai_como_aviso_e_nao_como_erro() {
    let out_dir = temp_dir("aviso-curinga");
    let fonte = write_source(
        &out_dir,
        "cor.titan",
        "enum Cor\n\
         \x20   Vermelho\n\
         \x20   Verde\n\
         end\n\
         \n\
         function main(args: {string}): integer\n\
         \x20   local c: Cor = Vermelho\n\
         \x20   match c with\n\
         \x20       Vermelho then\n\
         \x20           return 0\n\
         \x20       Verde then\n\
         \x20           return 1\n\
         \x20       _ then\n\
         \x20           return 2\n\
         \x20   end\n\
         \x20   return 0\n\
         end\n",
    );

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("aviso") && stderr.contains("nunca é alcançado"),
        "esperava o aviso do `_` inalcançável em stderr, obteve: {stderr}"
    );
    assert!(
        !stderr.contains("erro de tipo"),
        "o `_` inalcançável não é erro de tipo: {stderr}"
    );
    assert!(
        output.status.success(),
        "o aviso não deveria barrar a compilação: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O critério de aceite da T77 visto de fora, pelo binário: um `.titan` com
/// tipo soma recursivo atravessa o pipeline inteiro e sai como Rust.
///
/// Usa `--emit-rust` (e não o build completo) pelo mesmo motivo dos casos de
/// array/record da T30: o que importa aqui é o backend produzir o `enum`, o
/// `Box` e o `match`, e a execução de verdade já é coberta pelos testes de
/// `codegen.rs`, que compilam o gerado com o `rustc` e conferem a saída.
#[test]
fn emit_rust_de_enum_recursivo_sai_com_box_e_match() {
    let out_dir = temp_dir("emit-rust-enum-recursivo");
    let fonte = write_source(
        &out_dir,
        "exp.titan",
        "enum Exp\n\
         \x20   ExpInteger(integer)\n\
         \x20   ExpSoma(Exp, Exp)\n\
         end\n\
         \n\
         function avalia(e: Exp): integer\n\
         \x20   local r: integer = match e with\n\
         \x20       ExpInteger(n) then\n\
         \x20           n\n\
         \x20       ExpSoma(l, d) then\n\
         \x20           avalia(l) + avalia(d)\n\
         \x20   end\n\
         \x20   return r\n\
         end\n\
         \n\
         function main(args: {string}): integer\n\
         \x20   print(\"soma: \" .. avalia(ExpSoma(ExpInteger(1), ExpInteger(2))))\n\
         \x20   return 0\n\
         end\n",
    );

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc --emit-rust falhou para `enum` recursivo: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("pub enum Exp {"), "gerado: {stdout}");
    // O `Box` dos dois campos recursivos — a armadilha central da fase.
    assert!(
        stdout.contains("ExpSoma(Box<Exp>, Box<Exp>)"),
        "gerado: {stdout}"
    );
    assert!(stdout.contains("match &e {"), "gerado: {stdout}");

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// `import_de_modulo` saiu da tabela de fora-de-escopo na T44: desde a T35 a
/// forma de topo `import data` (sem alias, sem string) é aceita pelo parser e
/// resolvida pelo checker (T38). Usa `--emit-rust` para não pagar o build do
/// Polars (risco 1) — o precedente é o mesmo movimento já feito na T30/T31
/// para `indexacao_de_array`/`construtor_de_array`/`operador_length`.
#[test]
fn emit_rust_de_import_data_compila_sem_erro() {
    let out_dir = temp_dir("emit-rust-import-data");

    let source = "import data\n\nfunction main(args: {string}): integer\n    return 0\nend";
    let source_path = write_source(&out_dir, "caso.titan", source);

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc --emit-rust falhou para `import data`: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !out_dir.join("build").exists(),
        "--emit-rust não deveria gerar build/"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Mesmo precedente de `emit_rust_de_import_data_compila_sem_erro`, para o
/// módulo `texto` (T53): usa `--emit-rust` para não pagar o build do crate
/// real e confirma que `import texto` mais uma chamada de cada função de
/// módulo resolve e gera Rust sem erro.
#[test]
fn emit_rust_de_import_texto_compila_sem_erro() {
    let out_dir = temp_dir("emit-rust-import-texto");

    let source = concat!(
        "import texto\n\n",
        "function main(args: {string}): integer\n",
        "    local b: integer = texto.byte(\"abc\", 1)\n",
        "    local s: string = texto.sub(\"abc\", 1, 2)\n",
        "    local n: integer = texto.para_inteiro(\"42\")\n",
        "    local t: string = texto.de_inteiro(n)\n",
        "    local tam: integer = texto.tamanho(s)\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "caso.titan", source);

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc --emit-rust falhou para `import texto`: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("titan_texto::byte("), "stdout: {stdout}");
    assert!(stdout.contains("titan_texto::sub("), "stdout: {stdout}");
    assert!(
        stdout.contains("titan_texto::para_inteiro("),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("titan_texto::de_inteiro("),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("titan_texto::tamanho("), "stdout: {stdout}");
    assert!(
        !out_dir.join("build").exists(),
        "--emit-rust não deveria gerar build/"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Mesmo precedente de `emit_rust_de_import_texto_compila_sem_erro`, para o
/// módulo `io` (T54): usa `--emit-rust` para não pagar o build real e
/// confirma que `import io` mais uma chamada de cada função de módulo
/// resolve e gera Rust sem erro.
#[test]
fn emit_rust_de_import_io_compila_sem_erro() {
    let out_dir = temp_dir("emit-rust-import-io");

    let source = concat!(
        "import io\n\n",
        "function main(args: {string}): integer\n",
        "    local conteudo: string = io.ler_arquivo(\"caso.titan\")\n",
        "    io.escrever_arquivo(\"saida.txt\", conteudo)\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "caso.titan", source);

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc --emit-rust falhou para `import io`: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("titan_io::ler_arquivo("),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("titan_io::escrever_arquivo("),
        "stdout: {stdout}"
    );
    assert!(
        !out_dir.join("build").exists(),
        "--emit-rust não deveria gerar build/"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T54 (execução real): um `.titan` que lê um arquivo
/// e imprime seu tamanho compila e roda. Lê o próprio fonte gerado
/// (`caso.titan`) por caminho relativo ao cwd do executável — igual ao
/// precedente de `dados.titan` (T45), que também lê por caminho relativo.
#[test]
fn compila_e_executa_import_io_lendo_arquivo_e_imprimindo_tamanho() {
    let out_dir = temp_dir("run-import-io");

    let conteudo_arquivo = "abcde";
    let arquivo_lido = write_source(&out_dir, "entrada.txt", conteudo_arquivo);

    let source = concat!(
        "import io\n",
        "import texto\n\n",
        "function main(args: {string}): integer\n",
        "    local conteudo: string = io.ler_arquivo(\"entrada.txt\")\n",
        "    local tam: integer = texto.tamanho(conteudo)\n",
        "    print(texto.de_inteiro(tam))\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "caso.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar `import io`: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("caso");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .current_dir(&out_dir)
        .output()
        .expect("executa ./caso");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        format!("{}\n", conteudo_arquivo.len())
    );
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_file(&arquivo_lido);
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Um caso negativo: fonte, trecho esperado na mensagem de erro em stderr.
struct CasoNegativo {
    nome: &'static str,
    fonte: &'static str,
    trecho_esperado: &'static str,
}

const CASOS_NEGATIVOS: &[CasoNegativo] = &[
    CasoNegativo {
        nome: "print_com_argumento_incompativel",
        fonte: "function main(args: {string}): integer\n    print(42)\n    return 0\nend",
        trecho_esperado: "incompatível",
    },
    CasoNegativo {
        nome: "chamada_a_funcao_inexistente",
        fonte: "function main(args: {string}): integer\n    funcao_inexistente()\n    return 0\nend",
        trecho_esperado: "não foi declarada",
    },
    CasoNegativo {
        nome: "main_retornando_tipo_incompativel",
        fonte: "function main(args: {string}): integer\n    return \"oi\"\nend",
        trecho_esperado: "retorno incompatível",
    },
    CasoNegativo {
        // O `if` passou a ser aceito na Fase 1 (T12); o caso negativo agora
        // exercita a atribuição a variável não declarada.
        nome: "atribuicao_sem_declarar",
        fonte: "function main(args: {string}): integer\n    x = 10\n    return 0\nend",
        trecho_esperado: "não foi declarado",
    },
    CasoNegativo {
        nome: "end_faltando",
        fonte: "function main(args: {string}): integer\n    return 0\n",
        trecho_esperado: "end",
    },
    CasoNegativo {
        nome: "assinatura_de_main_invalida",
        fonte: "function main(): integer\n    return 0\nend",
        trecho_esperado: "main",
    },
    CasoNegativo {
        nome: "string_nao_terminada",
        fonte: "function main(args: {string}): integer\n    print(\"sem fechar)\n    return 0\nend",
        trecho_esperado: "não terminada",
    },
];

/// Compila `caso.fonte` pelo binário real e confere a tripla que define um
/// "erro claro": falha sem panic, stderr com o trecho esperado, nenhum
/// `build/` deixado para trás.
fn verifica_caso_negativo(caso: &CasoNegativo, label: &str) {
    let out_dir = temp_dir(&format!("{label}-{}", caso.nome));
    let source_path = write_source(&out_dir, "caso.titan", caso.fonte);

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .unwrap_or_else(|e| panic!("[{}] falha ao invocar titanc: {e}", caso.nome));

    assert_never_panics(&output);
    assert!(
        !output.status.success(),
        "[{}] esperava falha, titanc reportou sucesso",
        caso.nome
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.trim().is_empty(),
        "[{}] esperava mensagem de erro em stderr, veio vazio",
        caso.nome
    );
    assert!(
        stderr.contains(caso.trecho_esperado),
        "[{}] esperava stderr contendo '{}', obteve: {stderr}",
        caso.nome,
        caso.trecho_esperado
    );
    assert!(
        !out_dir.join("build").exists(),
        "[{}] erro não deveria deixar build/ para trás",
        caso.nome
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn casos_negativos_de_t4_e_t5_produzem_erro_claro_sem_panic() {
    for caso in CASOS_NEGATIVOS {
        verifica_caso_negativo(caso, "negativo");
    }
}

/// Fora de escopo da Fase 2 (PRD.md, T31): a Fase 2 ensinou o pipeline a
/// aceitar arrays, records e maps — esta tabela garante que ela não afrouxou
/// nada além do pretendido. Cada construção que segue fora do subconjunto é
/// rejeitada em alguma etapa (léxica, sintática ou de tipos) com erro claro,
/// nunca panic.
///
/// `indexacao_de_array`, `construtor_de_array`, `operador_length` (T30/T31)
/// e os seis de bitwise/`//` (T61) saíram desta tabela por terem virado
/// caminho feliz — arrays e operadores têm suporte real no codegen.
/// `chamada_de_metodo` continua rejeitado, mas desceu de camada duas vezes:
/// com `.` e `[` lexados e o parser sabendo indexação, saiu do lexer para o
/// parser; e na T72, que ensinou o parser a ler `:` como chamada de método,
/// saiu do parser para o **checker**. O que segue fora de escopo não é a
/// sintaxe do `:` — é o método sobre um tipo **do usuário**: método só
/// existe sobre tipo opaco de capability (`df:soma(...)`), nunca sobre
/// record declarado no programa.
/// `tipo_option` saiu na T68 (ver o comentário no lugar dele).
/// `break_fora_de_escopo` saiu desta tabela na T55 (Fase 4): `break` é keyword e vira caso positivo
/// dentro de laço — os negativos de `break`/`continue` da T55 têm tabela
/// própria, [`CASOS_FORA_DE_ESCOPO_FASE_4`].
///
/// `retornos_multiplos` saiu desta tabela na T65 (Fase 5): a assinatura
/// `: integer, integer` e o `return a, b` passaram a ser sintaxe e tipagem
/// legítimas — mesmo movimento de `indexacao_de_array` (T30), `break` (T55),
/// bitwise (T61) e `repeat` (T64). O que restou da família são negativos de
/// **aridade** e de **tipo por posição**, cobertos nos testes de unidade do
/// checker.
const CASOS_FORA_DE_ESCOPO_FASE_2: &[CasoNegativo] = &[
    CasoNegativo {
        nome: "chamada_de_metodo_sobre_record_do_usuario",
        // Desde a T115 record tem métodos (`function Ponto:dist()`); o que
        // continua erro é chamar um que o record não declara — e a mensagem
        // deixou de ser a genérica "só é possível chamar um nome de função"
        // para dizer qual método falta em qual record.
        fonte: "record Ponto\n    x: float\nend\n\nfunction main(args: {string}): integer\n    local p: Ponto = { x = 1.0 }\n    local d: float = p:dist()\n    return 0\nend",
        trecho_esperado: "o record 'Ponto' não tem método 'dist'",
    },
    // `repeat_until` saiu desta tabela na T64: virou caso **positivo**, com
    // execução real em `compila_e_executa_repeat_until` — o mesmo movimento
    // que `break` fez na T55, bitwise na T61 e `continue` na T63. O que
    // sobrou da família é o negativo de sintaxe (`repeat` sem `until`) e o
    // de tipo (condição não-boolean), ambos na tabela da Fase 4.
    // Os seis casos de bitwise e `//` que ficavam aqui saíram da tabela na
    // T61: viraram casos **positivos**, com execução real em
    // `compila_e_executa_bitwise_e_divisao_inteira` — mesmo movimento que
    // `indexacao_de_array` fez na T30 e `break` na T55. O que sobrou da
    // família é o negativo de tipo, `bitwise_com_float`, logo abaixo: o
    // operador existe, o que não existe é coerção float→integer.
    CasoNegativo {
        nome: "bitwise_com_float",
        fonte: "function main(args: {string}): integer\n    local a = 1.5 & 2\n    return 0\nend",
        trecho_esperado: "operando de `&` precisa ser integer",
    },
    // `tipo_option` saiu desta tabela na T68, pelo mesmo movimento que
    // `indexacao_de_array` fez na T30: `integer?` deixou de ser rejeitado
    // em qualquer camada de front-end — o parser lê o sufixo `?`, o checker
    // tipa o `Option` e estreita `if x ~= nil then`. A T69 fechou a
    // **emissão**, e o caso virou caminho feliz em
    // `compila_e_executa_tipos_opcionais`: compila e executa de verdade.
    // `cast_as` saiu desta tabela na T70, pelo mesmo movimento que
    // `indexacao_de_array` fez na T30 e `bitwise` na T61: `1 as float` deixou
    // de ser erro de sintaxe e virou caminho feliz. O que sobrou da família é
    // o negativo abaixo — cast **não é parsing**, e é essa fronteira que
    // continua valendo.
    CasoNegativo {
        nome: "cast_de_string_para_numero",
        fonte: "function main(args: {string}): integer\n    local a = \"3\" as integer\n    return 0\nend",
        trecho_esperado: "não existe cast de string para integer",
    },
    CasoNegativo {
        // Mesmo movimento de `chamada_de_metodo_sobre_record_do_usuario`: a
        // T72 fez o parser aceitar `:`, então a rejeição passou a ser do
        // checker — aqui sobre um composto (`{string}`), que também não tem
        // métodos.
        nome: "metodo_com_dois_pontos_sobre_composto",
        fonte: "function main(args: {string}): integer\n    args:foo()\n    return 0\nend",
        trecho_esperado: "só é possível chamar um nome de função diretamente",
    },
    // `multi_assign` saiu desta tabela na T67: `a, b = b, a` é caminho
    // feliz, provado por execução real em
    // `compila_e_executa_multi_assign_e_declaracao_multipla`. O que resta
    // do assunto é a aridade — abaixo.
    CasoNegativo {
        nome: "multi_assign_aridade",
        fonte: "function main(args: {string}): integer\n    local a: integer = 1\n    local b: integer = 2\n    a, b = 1\n    return 0\nend",
        trecho_esperado: "atribuição múltipla com 2 alvo(s), mas 1 valor(es)",
    },
    CasoNegativo {
        nome: "nome_de_record_reservado",
        fonte: "record String\n    x: integer\nend\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "nome reservado do Rust",
    },
    CasoNegativo {
        nome: "record_construtor_incompleto",
        fonte: "record Ponto\n    x: integer\n    y: integer\nend\n\nfunction main(args: {string}): integer\n    local p: Ponto = {x = 1}\n    return 0\nend",
        trecho_esperado: "falta o campo",
    },
    CasoNegativo {
        nome: "record_campo_extra",
        fonte: "record Ponto\n    x: integer\n    y: integer\nend\n\nfunction main(args: {string}): integer\n    local p: Ponto = {x = 1, y = 2, z = 3}\n    return 0\nend",
        trecho_esperado: "não existe no record",
    },
    CasoNegativo {
        nome: "map_com_chave_float",
        fonte: "function main(args: {string}): integer\n    local m: {float: integer} = {}\n    return 0\nend",
        trecho_esperado: "chave de `map` precisa ser",
    },
    CasoNegativo {
        nome: "duplo_emprestimo",
        fonte: "function soma(xs: {integer}, ys: {integer}): integer\n    return xs[1] + ys[1]\nend\n\nfunction main(args: {string}): integer\n    local xs: {integer} = {1, 2}\n    local r: integer = soma(xs, xs)\n    return 0\nend",
        trecho_esperado: "empréstimo mutável duplicado",
    },
    // `length_de_map` saiu desta tabela na T118: `#m` passou a dar o número
    // de entradas (é como se pergunta se `validar()` não achou erro).
    CasoNegativo {
        nome: "length_de_boolean",
        fonte: "function main(args: {string}): integer\n    local n: integer = #true\n    return 0\nend",
        trecho_esperado: "espera um array, string ou map",
    },
    CasoNegativo {
        nome: "record_recursivo",
        fonte: "record No\n    valor: integer\n    proximo: No\nend\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "é recursivo",
    },
];

#[test]
fn construcoes_fora_de_escopo_da_fase_2_produzem_erro_claro_sem_panic() {
    for caso in CASOS_FORA_DE_ESCOPO_FASE_2 {
        verifica_caso_negativo(caso, "fora-de-escopo");
    }
}

/// Critério de aceite da T69, pelo pipeline completo e em **execução real**:
/// uma função que devolve `integer?`, um chamador que testa, e Rust gerado
/// **sem warnings**.
///
/// Este teste é a conversão para caminho feliz do antigo
/// `tipo_option_tipa_mas_ainda_nao_emite` (T68) — o mesmo movimento que a
/// T30 fez com `indexacao_de_array`: o que era rejeição de codegen virou
/// programa que compila e roda.
///
/// Os três pontos conferidos no texto emitido são os que a T69 introduz e
/// que nenhum teste de valor pegaria sozinho: `T?` vira `Option<T>`, o teste
/// de presença vira `is_some()`/`is_none()` (o mapeamento direto sairia
/// `x != ()`, que nem compila) e o ramo estreitado abre a ligação que
/// desembrulha o nome. O acumulador `acc` cobre a armadilha que a T68
/// registrou — atribuir dentro do ramo estreitado tem de alcançar a
/// variável de fora, e não a ligação nova —, e só a execução a prova: se o
/// write-back sumisse, `acc` sairia 3 em vez de 6, calado.
#[test]
fn compila_e_executa_tipos_opcionais() {
    let out_dir = temp_dir("tipos-opcionais-execucao-real");

    let source = concat!(
        "function busca(v: {integer}, alvo: integer): integer?\n",
        "    local i: integer = 1\n",
        "    while i <= #v do\n",
        "        if v[i] == alvo then\n",
        "            return i\n",
        "        end\n",
        "        i = i + 1\n",
        "    end\n",
        "    return nil\n",
        "end\n",
        "function main(args: {string}): integer\n",
        "    local v: {integer} = {10, 20, 30}\n",
        "    local achou: integer? = busca(v, 20)\n",
        "    if achou ~= nil then\n",
        "        print(\"achou-\" .. achou)\n",
        "    end\n",
        "    local nao: integer? = busca(v, 99)\n",
        "    if nao == nil then\n",
        "        print(\"nao-achou\")\n",
        "    end\n",
        // `string` dentro de `Option`: o valor de dentro sai dono, senão o
        // de fora sairia movido.
        "    local s: string? = \"oi\"\n",
        "    if s ~= nil then\n",
        "        print(\"str-\" .. s)\n",
        "    end\n",
        // Atribuição dentro do ramo estreitado, repetida num laço: cada
        // iteração precisa enxergar o que a anterior escreveu.
        "    local acc: integer? = 0\n",
        "    local i: integer = 1\n",
        "    while i <= 3 do\n",
        "        if acc ~= nil then\n",
        "            acc = acc + i\n",
        "        end\n",
        "        i = i + 1\n",
        "    end\n",
        "    if acc ~= nil then\n",
        "        print(\"acc-\" .. acc)\n",
        "    end\n",
        // T168: o lado direito do `and` lê o nome que a esquerda estreitou,
        // inclusive um campo de record; e o `and` não avalia a direita
        // quando o teste falha.
        "    if achou ~= nil and achou > 1 and s ~= nil and #s == achou then\n",
        "        print(\"and-\" .. achou .. s)\n",
        "    end\n",
        "    if nao ~= nil and nao > 0 then\n",
        "        print(\"nunca\")\n",
        "    end\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "opcionais.titan", source);

    // 1. `--emit-rust`: `Option<T>`, o teste de presença e o desembrulho.
    let emit_output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&emit_output);
    assert!(
        emit_output.status.success(),
        "titanc --emit-rust falhou para tipos opcionais: {}",
        String::from_utf8_lossy(&emit_output.stderr)
    );
    let rust = String::from_utf8_lossy(&emit_output.stdout);
    assert!(
        rust.contains("pub fn titan_busca(v: &mut Vec<i64>, alvo: i64) -> Option<i64> {"),
        "`integer?` não virou `Option<i64>` na assinatura:\n{rust}"
    );
    assert!(
        rust.contains("return Some(i);") && rust.contains("return None;"),
        "valor e `nil` não viraram `Some`/`None`:\n{rust}"
    );
    assert!(
        rust.contains("if achou.is_some() {") && rust.contains("if nao.is_none() {"),
        "teste de presença não virou `is_some`/`is_none`:\n{rust}"
    );
    assert!(
        rust.contains("let achou: i64 = achou.clone().unwrap();"),
        "ramo estreitado não desembrulhou o nome:\n{rust}"
    );
    assert!(
        rust.contains("*titan_opt_acc = Some(acc);"),
        "atribuição no ramo estreitado não volta para a variável externa:\n{rust}"
    );

    // 2. Execução real do mesmo programa.
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de tipos opcionais: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("opcionais");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary).output().expect("executa ./opcionais");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        "achou-2\nnao-achou\nstr-oi\nacc-6\nand-2oi\n"
    );
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// T68, o outro lado: usar um `T?` sem testar para no **checker**, com a
/// mensagem que ensina o teste — e o estreitamento não vale depois do `if`.
#[test]
fn usar_tipo_option_sem_testar_produz_erro_claro() {
    verifica_caso_negativo(
        &CasoNegativo {
            nome: "option_sem_testar",
            fonte: "function main(args: {string}): integer\n\
                 \x20   local x: integer? = 10\n\
                 \x20   if x ~= nil then\n\
                 \x20       print(\"dentro\")\n\
                 \x20   end\n\
                 \x20   local fora: integer = x\n\
                 \x20   return 0\n\
                 end",
            trecho_esperado: "pode ser nil",
        },
        "t68-option-sem-testar",
    );
}

/// Fora de escopo da Fase 3 (PRD.md, T44): a Fase 3 ensinou o pipeline a
/// aceitar `import data` e as duas formas de chamada de capability
/// (`data.f(...)` e `df.f(...)`) — esta tabela garante que ela não afrouxou
/// nada além do pretendido. A T72 acrescentou o alias (`import data as d`)
/// e a chamada com dois-pontos (`df:soma(...)`) ao que é aceito; o que
/// sobra aqui das duas formas são só as suas malformações. Todos os casos falham no checker ou no parser,
/// antes de o driver chegar a invocar `cargo build`, então nenhum deles paga
/// o build do Polars.
const CASOS_FORA_DE_ESCOPO_FASE_3: &[CasoNegativo] = &[
    CasoNegativo {
        nome: "capability_inexistente",
        fonte: "import inexistente\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "capability 'inexistente' não existe",
    },
    CasoNegativo {
        nome: "funcao_inexistente_no_modulo",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.foo(\"v.csv\")\n    return 0\nend",
        trecho_esperado: "o módulo 'data' não tem função 'foo'",
    },
    CasoNegativo {
        nome: "metodo_inexistente_no_opaco",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.read_csv(\"v.csv\")\n    local total: float = df.foo(\"valor\")\n    return 0\nend",
        trecho_esperado: "o tipo 'data.DataFrame' não tem método 'foo'",
    },
    CasoNegativo {
        nome: "acesso_a_campo_de_opaco",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.read_csv(\"v.csv\")\n    local x = df.campo\n    return 0\nend",
        trecho_esperado: "não tem campos acessíveis",
    },
    CasoNegativo {
        nome: "modulo_usado_como_valor",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    local x = data\n    return 0\nend",
        trecho_esperado: "'data' é um módulo, não um valor",
    },
    CasoNegativo {
        nome: "atribuicao_a_modulo",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    data = 1\n    return 0\nend",
        trecho_esperado: "não é possível atribuir ao módulo 'data'",
    },
    CasoNegativo {
        nome: "local_m_igual_import_data",
        // `import` é palavra-chave desde a T34 — não é mais um `Name` válido
        // à direita de `=`, então o parser falha ao tentar iniciar uma
        // expressão ali (mesmo mecanismo do antigo `import_de_modulo`, que
        // saiu desta tabela na T44 porque a forma de topo `import data` virou
        // caso positivo).
        fonte: "local m = import \"data\"\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "Esperava uma expressão",
    },
    // T72: as duas rejeições que saíram desta tabela (`import data as d` e
    // `df:soma(...)`) viraram formas aceitas — cobertas pelos positivos em
    // `checker.rs` e por `alias_e_dois_pontos_compilam_e_rodam` abaixo. O
    // que permanece rejeitado é o alias que **colide** com um nome já
    // declarado.
    CasoNegativo {
        nome: "alias_de_import_colidindo_com_funcao",
        fonte: "import data as soma\n\nfunction soma(): integer\n    return 0\nend\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "'soma' já foi declarado antes",
    },
    CasoNegativo {
        nome: "import_com_as_sem_nome_local",
        fonte: "import data as\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "Esperava um nome local após 'as'",
    },
    CasoNegativo {
        nome: "metodo_com_dois_pontos_sem_nome",
        fonte: "import data\n\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.read_csv(\"v.csv\")\n    local total: float = df:(\"valor\")\n    return 0\nend",
        trecho_esperado: "Esperava um nome de método após ':'",
    },
];

#[test]
fn construcoes_fora_de_escopo_da_fase_3_produzem_erro_claro_sem_panic() {
    for caso in CASOS_FORA_DE_ESCOPO_FASE_3 {
        verifica_caso_negativo(caso, "fora-de-escopo-fase-3");
    }
}

/// Negativos da Fase 4 (PRD.md, T55 e T57): `break` é keyword e é aceito
/// dentro de `while`/`for`, mas continua rejeitado fora de laço — agora por
/// erro de tipos (`checker.rs`), não mais de sintaxe, já que o parser aceita
/// `break` em qualquer posição de comando. Desde a T63 (Fase 5) `continue`
/// segue exatamente o mesmo desenho: aceito dentro de laço, rejeitado fora
/// dele pelo checker, com a mesma mensagem em português. Os últimos três
/// casos são a curadoria da T57 (risco 5 à parte, coberto em
/// `compila_e_executa_hello_titan_conferindo_stdout_e_exit_code`):
/// `.titan` importando `.titan` cai na mesma rejeição de `import` com
/// string (T35) e `s[i]` é indexação de string, fora de escopo por decisão
/// explícita do checker.
///
/// A curadoria da T90 reviu o que a T57 tinha escrito aqui sobre tipos soma:
/// eles **deixaram** de estar fora de escopo — ganharam sintaxe na T75,
/// tipagem na T76 e emissão com `Box` na T77, e o caminho feliz vive em
/// `emit_rust_de_enum_recursivo_sai_com_box_e_match`. O que sobrou deles
/// nesta tabela são os negativos que o mecanismo **criou** (`match` sobre
/// não-`enum`, não exaustivo, aridade errada de variante, a seta no lugar do
/// `then`), pelo mesmo movimento de `indexacao_de_array` na T30 e `break` na
/// T55; a variante inexistente e o cast que não existe entraram na
/// [`CASOS_FORA_DE_ESCOPO_FASE_5`].
const CASOS_FORA_DE_ESCOPO_FASE_4: &[CasoNegativo] = &[
    CasoNegativo {
        nome: "break_fora_de_laco",
        fonte: "function main(args: {string}): integer\n    break\n    return 0\nend",
        trecho_esperado: "`break` fora de um laço",
    },
    CasoNegativo {
        nome: "break_depois_do_laco",
        fonte: "function main(args: {string}): integer\n    while false do\n    end\n    break\n    return 0\nend",
        trecho_esperado: "`break` fora de um laço",
    },
    CasoNegativo {
        nome: "break_como_identificador",
        // `break` deixou de ser identificador válido (quebra compatível,
        // como `as` na T20 e `import` na T34): usá-lo como nome de variável
        // agora é erro de sintaxe, não mais uma declaração comum.
        fonte: "function main(args: {string}): integer\n    local break = 1\n    return 0\nend",
        trecho_esperado: "Esperava um nome de variável",
    },
    // `continue_em_while` e `continue_em_for` saíram desta tabela na T63:
    // viraram casos **positivos**, com execução real em
    // `compila_e_executa_continue_em_for_e_em_while` — o mesmo movimento que
    // `break` fez na T55. O que sobrou da família é o negativo de escopo,
    // logo abaixo, e ele mudou de camada: era erro de sintaxe (o parser
    // rejeitava `continue` em qualquer posição) e agora é erro de tipos, do
    // checker, exatamente como `break_fora_de_laco`.
    CasoNegativo {
        nome: "continue_fora_de_laco",
        fonte: "function main(args: {string}): integer\n    continue\n    return 0\nend",
        trecho_esperado: "`continue` fora de um laço",
    },
    CasoNegativo {
        nome: "continue_depois_do_laco",
        fonte: "function main(args: {string}): integer\n    while false do\n    end\n    continue\n    return 0\nend",
        trecho_esperado: "`continue` fora de um laço",
    },
    // `repeat`/`until` (T64) são positivos desde a fase — o que resta de
    // negativo é o `until` que falta (sintaxe) e a condição não-boolean
    // (tipos, ADR 0005: sem truthy/falsy), na mesma divisão de camadas de
    // `break` e `continue`.
    CasoNegativo {
        nome: "repeat_sem_until",
        fonte: "function main(args: {string}): integer\n    repeat\n        print(\"x\")\n    end\n    return 0\nend",
        trecho_esperado: "Esperava 'until' para fechar o 'repeat'",
    },
    CasoNegativo {
        nome: "until_com_condicao_nao_boolean",
        fonte: "function main(args: {string}): integer\n    repeat\n    until 1\n    return 0\nend",
        trecho_esperado: "condição do `until` precisa ser boolean",
    },
    CasoNegativo {
        nome: "local_do_repeat_nao_vaza",
        // O outro lado da armadilha de escopo da T64: o `until` enxerga os
        // `local` do corpo, mas depois do laço eles saem de escopo como em
        // qualquer bloco.
        fonte: "function main(args: {string}): integer\n    repeat\n        local x: integer = 1\n    until true\n    return x\nend",
        trecho_esperado: "'x' não foi declarado",
    },
    CasoNegativo {
        // `match` sobre o que não é `enum` (T76): não há exaustividade a
        // verificar sobre um `integer`, e um `if` já cobre o caso.
        nome: "tipo_soma_match_sobre_integer",
        fonte: "enum Cor\n    Vermelho\n    Verde\nend\n\nfunction main(args: {string}): integer\n    local x: integer = 1\n    match x with\n        Vermelho then\n            return 0\n    end\n    return 0\nend",
        trecho_esperado: "`match` só funciona sobre um `enum`, encontrado integer",
    },
    CasoNegativo {
        // A garantia que dá nome à T76 (decisão técnica 7 do PRD.md): a
        // exaustividade é conferida pelo checker, e a mensagem nomeia as
        // variantes que faltam — em português, sobre o código escrito, e
        // não em inglês sobre o Rust gerado.
        nome: "tipo_soma_match_nao_exaustivo",
        fonte: "enum Cor\n    Vermelho\n    Verde\n    Azul\nend\n\nfunction main(args: {string}): integer\n    local c: Cor = Vermelho\n    match c with\n        Vermelho then\n            return 0\n    end\n    return 0\nend",
        trecho_esperado: "não cobre todas as variantes de 'Cor': falta(m) Verde, Azul",
    },
    CasoNegativo {
        // Construção de variante com aridade errada (T76): o parser viu uma
        // chamada, o checker sabe que é construção e confere os campos.
        nome: "tipo_soma_construcao_com_aridade_errada",
        fonte: "enum Exp\n    ExpInteger(integer)\nend\n\nfunction main(args: {string}): integer\n    local e: Exp = ExpInteger(1, 2)\n    return 0\nend",
        trecho_esperado: "tem 1 campo(s), mas recebeu 2",
    },
    CasoNegativo {
        // A sintaxe do `match` é a do PRD.md (`with` + braços `padrão then`),
        // não a de seta do Rust/ML: `1 -> ...` é erro de sintaxe claro.
        nome: "tipo_soma_match_com_seta",
        fonte: "function main(args: {string}): integer\n    local x: integer = 1\n    match x\n        1 -> print(\"um\")\n    end\n    return 0\nend",
        trecho_esperado: "Esperava 'with' após a expressão do 'match'",
    },
    CasoNegativo {
        // `.titan` importando `.titan` cai na forma `import` com string
        // (T35). A razão mudou com a Parte B e o caso ficou: módulo de
        // usuário **existe** desde a T79, mas se importa pelo **nome**
        // declarado no `titan.toml` (`import lexer`), nunca pelo caminho do
        // arquivo — o manifesto é a única fonte do mapeamento nome →
        // caminho, e é justamente isso que esta rejeição protege.
        nome: "titan_importando_titan",
        fonte: "import \"outro.titan\"\n\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "nome de string não é suportado",
    },
    CasoNegativo {
        nome: "indexacao_de_string",
        // `s[i]` é rejeitado por decisão explícita do checker (branch própria
        // para `Type::String` em `VarBracket`), distinta da rejeição
        // genérica de indexar um tipo não indexável.
        fonte: "function main(args: {string}): integer\n    local s: string = \"abc\"\n    local c: string = s[1]\n    return 0\nend",
        trecho_esperado: "não é possível indexar uma string",
    },
];

#[test]
fn construcoes_fora_de_escopo_da_fase_4_produzem_erro_claro_sem_panic() {
    for caso in CASOS_FORA_DE_ESCOPO_FASE_4 {
        verifica_caso_negativo(caso, "fora-de-escopo-fase-4");
    }
}

/// Curadoria da Fase 5 (PRD.md, T90): o que a fase **abriu** saiu das tabelas
/// acima para caminho feliz — `enum`/`match` (T75–T77), `continue` (T63),
/// `repeat`/`until` (T64), `for`-in (T62), retornos múltiplos (T65/T66),
/// multi-assign (T67), `integer?` (T68/T69), `as` (T70), alias e `:` de
/// capability (T72), `foreign function` (T73) e módulos de usuário
/// (T79–T82); esta tabela é o outro lado do movimento, os negativos que a
/// fase **criou**.
///
/// São as construções que só passaram a existir com os mecanismos da Fase 5
/// e que, por isso, só agora podem errar: a variante que o `enum` não tem
/// (T76) e o cast entre tipos que `as` não converte (T70). Os demais itens
/// que a T90 nomeia já vivem onde a camada que os rejeita os colocou, e
/// mover cada um para cá só espalharia a mesma prova por dois lugares:
///
/// - `match` não exaustivo, aridade errada de variante e `match` sobre
///   não-`enum` → [`CASOS_FORA_DE_ESCOPO_FASE_4`], junto dos negativos de
///   `break`/`continue`/`repeat` que a T57 já agrupava;
/// - `continue` fora de laço → mesma tabela, ao lado de `break_fora_de_laco`,
///   que é o mesmo mecanismo do checker;
/// - bitwise com float → `bitwise_com_float` em
///   [`CASOS_FORA_DE_ESCOPO_FASE_2`], ao lado do positivo que o `&` ganhou
///   na T61;
/// - `foreign import` com tipo composto na fronteira →
///   `t73_tipo_composto_na_fronteira_produz_erro_claro_do_checker`, que
///   confere as duas metades da mensagem (o record e a lista do que
///   atravessa);
/// - mutar container durante `for`-in →
///   `mutar_o_container_durante_o_for_in_produz_erro_claro_em_portugues`,
///   que varre as três formas de mutação (atribuir ao container, escrever num
///   elemento, passá-lo como argumento) e não caberia numa linha de tabela;
/// - ciclo de módulos, módulo não declarado no manifesto e nome de módulo
///   colidindo com capability → [`CASOS_NEGATIVOS_DE_PROJETO`], que precisa
///   de vários arquivos e de um `titan.toml`, e por isso tem helper próprio.
const CASOS_FORA_DE_ESCOPO_FASE_5: &[CasoNegativo] = &[
    CasoNegativo {
        // Variante que o `enum` não tem, escrita como **padrão** de `match`
        // (T76). É distinta de `tipo_soma_construcao_com_aridade_errada`
        // (a variante existe, os campos é que não batem) e de escrever
        // `Roxo` como expressão, que cai no "não foi declarado" genérico do
        // escopo: aqui o checker sabe de que enum se trata e diz qual é.
        nome: "tipo_soma_variante_inexistente_em_padrao",
        fonte: "enum Cor\n    Vermelho\n    Verde\nend\n\nfunction main(args: {string}): integer\n    local c: Cor = Vermelho\n    match c with\n        Vermelho then\n            return 0\n        Verde then\n            return 1\n        Roxo then\n            return 2\n    end\nend",
        trecho_esperado: "o enum 'Cor' não tem variante 'Roxo'",
    },
    CasoNegativo {
        // O `as` da T70 converte entre números e de/para `value` — não
        // reinterpreta `boolean`. O irmão deste caso é
        // `cast_de_string_para_numero`, na tabela da Fase 2: lá a origem é
        // texto, aqui é um tipo que simplesmente não entra na conversão.
        nome: "cast_de_boolean_para_numero",
        fonte: "function main(args: {string}): integer\n    local b: boolean = true\n    local n: integer = b as integer\n    return 0\nend",
        trecho_esperado: "não existe cast de boolean para integer",
    },
];

#[test]
fn construcoes_fora_de_escopo_da_fase_5_produzem_erro_claro_sem_panic() {
    for caso in CASOS_FORA_DE_ESCOPO_FASE_5 {
        verifica_caso_negativo(caso, "fora-de-escopo-fase-5");
    }
}

/// Um caso negativo de **projeto**: vários arquivos e um `titan.toml`, em vez
/// da fonte única de [`CasoNegativo`]. Os erros de módulo da Parte B (T79–T82)
/// não têm como caber na outra forma — um ciclo precisa de dois arquivos que
/// se importem, e uma colisão com capability precisa da seção `[modulos]`.
struct CasoNegativoDeProjeto {
    nome: &'static str,
    arquivos: &'static [(&'static str, &'static str)],
    trecho_esperado: &'static str,
}

/// A mesma tripla de [`verifica_caso_negativo`] — falha sem panic, stderr com
/// o trecho esperado, nenhum `build/` para trás — sobre um projeto com
/// manifesto. `--emit-rust` também aqui (disciplina de custo da T90): os três
/// casos param no manifesto ou no grafo, antes de qualquer codegen, mas a
/// flag deixa escrito que nenhum deles pode chegar ao `cargo`.
fn verifica_caso_negativo_de_projeto(caso: &CasoNegativoDeProjeto, label: &str) {
    let dir = temp_dir(&format!("{label}-{}", caso.nome));
    write_projeto(&dir, caso.arquivos);

    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .unwrap_or_else(|e| panic!("[{}] falha ao invocar titanc: {e}", caso.nome));

    assert_never_panics(&output);
    assert!(
        !output.status.success(),
        "[{}] esperava falha, titanc reportou sucesso",
        caso.nome
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(caso.trecho_esperado),
        "[{}] esperava stderr contendo '{}', obteve: {stderr}",
        caso.nome,
        caso.trecho_esperado
    );
    assert!(
        !dir.join("build").exists(),
        "[{}] erro não deveria deixar build/ para trás",
        caso.nome
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Os três negativos de módulo que a T90 nomeia, cada um parando numa etapa
/// diferente do pipeline da Parte B — é essa diferença que justifica os três,
/// e não um só:
///
/// - **colisão com capability** para no `manifesto.rs`, ao ler o `titan.toml`,
///   antes de abrir qualquer `.titan`;
/// - **módulo não declarado** para no `grafo.rs`, ao resolver um `import`
///   contra as duas fontes (capabilities e `[modulos]`);
/// - **ciclo** para no `grafo.rs` também, mas depois, na ordenação
///   topológica — os dois arquivos existem e estão declarados, o que não
///   existe é uma ordem de compilação.
///
/// Nenhum chega ao checker, e é isso que a tripla prova.
const CASOS_NEGATIVOS_DE_PROJETO: &[CasoNegativoDeProjeto] = &[
    CasoNegativoDeProjeto {
        nome: "ciclo_de_modulos",
        arquivos: &[
            (
                "src/a.titan",
                "import b\nfunction fa(): integer\n    return b.fb()\nend\n",
            ),
            (
                "src/b.titan",
                "import a\nfunction fb(): integer\n    return 1\nend\n",
            ),
            (
                "src/main.titan",
                "import a\nfunction main(args: {string}): integer\n    return a.fa()\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\na = \"src/a.titan\"\nb = \"src/b.titan\"\n",
            ),
        ],
        trecho_esperado: "os imports formam um ciclo: a → b → a",
    },
    CasoNegativoDeProjeto {
        // O arquivo existe em `src/`, o que falta é a linha em `[modulos]`:
        // o manifesto é a **única** fonte de módulos de usuário (ADR 0025),
        // e um `.titan` solto no diretório não vira módulo por estar lá.
        nome: "modulo_nao_declarado_no_manifesto",
        arquivos: &[
            (
                "src/b.titan",
                "function fb(): integer\n    return 2\nend\n",
            ),
            (
                "src/main.titan",
                "import b\nfunction main(args: {string}): integer\n    return b.fb()\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n[modulos]\n",
            ),
        ],
        trecho_esperado: "o módulo 'b' não existe",
    },
    CasoNegativoDeProjeto {
        // `texto` é capability do compilador (T53): deixar um módulo de
        // usuário tomar o nome faria `import texto` virar ambíguo, então o
        // manifesto recusa antes — e a mensagem lista as capabilities, para
        // que o autor saiba quais nomes estão tomados.
        nome: "modulo_colidindo_com_capability",
        arquivos: &[
            (
                "src/texto.titan",
                "function f(): integer\n    return 1\nend\n",
            ),
            (
                "src/main.titan",
                "function main(args: {string}): integer\n    return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\ntexto = \"src/texto.titan\"\n",
            ),
        ],
        trecho_esperado:
            "'texto' é o nome de uma capability do compilador e não pode nomear um módulo de usuário",
    },
];

#[test]
fn casos_negativos_de_projeto_produzem_erro_claro_sem_panic() {
    for caso in CASOS_NEGATIVOS_DE_PROJETO {
        verifica_caso_negativo_de_projeto(caso, "negativo-projeto");
    }
}

/// O critério de aceite da T90 que a suíte não conseguiria provar rodando —
/// "nenhum caso negativo invoca o `cargo build` do projeto gerado" é uma
/// afirmação sobre o que **não** acontece, e um teste que só olha o
/// resultado não distingue "falhou antes do cargo" de "pagou o cargo e
/// falhou depois".
///
/// A prova está em `driver.rs`: com `emit_rust`, o driver retorna depois de
/// imprimir o Rust e **antes** de escrever o `Cargo.toml` e invocar o
/// `cargo` — é por isso que os dois helpers de caso negativo afirmam que
/// nenhum `build/` ficou para trás. Resta garantir que todo negativo passe
/// mesmo pela flag, e é isso que este teste varre: lê o próprio fonte desta
/// suíte e exige `--emit-rust` em toda invocação do `titanc` que espera
/// falha.
///
/// Sem esta varredura, a disciplina do risco 4 da fase depende de quem
/// escreve o próximo caso lembrar dela; com ela, esquecer vira um teste
/// vermelho com o nome da função onde o esquecimento está.
#[test]
fn t90_nenhuma_invocacao_que_espera_falha_paga_o_cargo_do_projeto_gerado() {
    let fonte_completo = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration.rs"),
    )
    .expect("lê o próprio fonte da suíte");

    // A varredura não pode se ler: as asserções deste teste citam
    // `Command::new(titanc_bin())` e `!output.status.success()` como texto e
    // casariam com os próprios padrões que procura. Recorta-se o corpo deste
    // teste — e só ele, porque o resto da suíte vem **depois** dele no
    // arquivo e precisa ser varrido.
    const MARCA: &str = "fn t90_nenhuma_invocacao_que_espera_falha_paga_o_cargo_do_projeto_gerado";
    let inicio = fonte_completo
        .find(MARCA)
        .expect("o próprio teste tem de estar no fonte");
    let fim = fonte_completo[inicio..]
        .find("\n}\n")
        .map(|o| inicio + o)
        .expect("o próprio teste tem de fechar");
    let fonte = format!(
        "{}{}",
        &fonte_completo[..inicio],
        &fonte_completo[fim..]
    );
    let fonte = fonte.as_str();

    // Cada `Command::new(titanc_bin())` até o `.output()` que o fecha: é a
    // unidade que ou leva `--emit-rust` ou não leva.
    let mut faltando: Vec<String> = Vec::new();
    for (i, _) in fonte.match_indices("Command::new(titanc_bin())") {
        let resto = &fonte[i..];
        let fim = resto.find(".output()").unwrap_or(resto.len());
        let invocacao = &resto[..fim];

        // Só interessam as que esperam falha. O sinal é a asserção que vem
        // logo depois — `!output.status.success()` ou a mensagem dos
        // helpers — **dentro da mesma função**. A janela termina no fim da
        // função (`\n}\n`, a única chave na coluna 0) ou na próxima
        // invocação do titanc, o que vier primeiro: sem esse segundo limite,
        // um caminho feliz herdaria a asserção de falha do teste seguinte.
        let depois = &resto[fim..];
        let fim_da_funcao = depois.find("\n}\n").unwrap_or(depois.len());
        let proxima_invocacao = depois
            .find("Command::new(titanc_bin())")
            .unwrap_or(depois.len());
        let corpo = &depois[..fim_da_funcao.min(proxima_invocacao)];
        let espera_falha = corpo.contains("!output.status.success()")
            || corpo.contains("!compile_output.status.success()")
            || corpo.contains("\"a compilação deveria falhar\"")
            || corpo.contains("esperava falha");
        if !espera_falha {
            continue;
        }

        if !invocacao.contains("--emit-rust") {
            // O nome da função que contém a invocação — o último `fn` antes
            // dela. Mais útil que um número de linha, que o recorte deste
            // próprio teste deslocaria.
            let nome = fonte[..i]
                .rfind("\nfn ")
                .map(|p| {
                    let resto = &fonte[p + 4..];
                    let fim = resto.find('(').unwrap_or(0);
                    resto[..fim].to_string()
                })
                .unwrap_or_else(|| "<função desconhecida>".to_string());

            // A única isenção: invocar o titanc **sem argumento nenhum**
            // para ver a mensagem de uso. Não há fonte, logo não há projeto
            // gerado nem `cargo` a pagar — e passar `--emit-rust` ali seria
            // mudar o cenário que o teste existe para exercitar.
            if nome == "nenhum_argumento_produz_uso_sem_panic" {
                continue;
            }
            faltando.push(nome);
        }
    }

    assert!(
        faltando.is_empty(),
        "estas invocações esperam falha mas não passam `--emit-rust`, \
         então podem pagar o `cargo build` do projeto gerado (T90, risco 4 \
         da fase): {}",
        faltando.join(", ")
    );
}

/// Quebra compatível registrada pela T59 (Fase 5): `enum`, `match`,
/// `continue`, `repeat`, `until`, `in` e `foreign` viraram palavras-chave e
/// deixaram de ser identificadores válidos — mesma mudança de `as` (T20),
/// `import` (T34) e `break` (T55). `with` entrou depois, na T75, quando a
/// sintaxe do `match` a exigiu. Um programa que usava qualquer uma delas
/// como nome de variável passa a ser erro de sintaxe claro, nunca panic.
const KEYWORDS_NOVAS_DA_T59: &[&str] = &[
    "enum", "match", "continue", "repeat", "until", "in", "foreign", "with",
];

#[test]
fn keywords_novas_da_t59_deixam_de_ser_identificadores_com_erro_claro() {
    for kw in KEYWORDS_NOVAS_DA_T59 {
        let out_dir = temp_dir(&format!("keyword-t59-{kw}"));
        let fonte = format!(
            "function main(args: {{string}}): integer\n    local {kw} = 1\n    return 0\nend"
        );
        let source_path = write_source(&out_dir, "caso.titan", &fonte);

        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(&source_path)
            .output()
            .unwrap_or_else(|e| panic!("[{kw}] falha ao invocar titanc: {e}"));

        assert_never_panics(&output);
        assert!(
            !output.status.success(),
            "[{kw}] esperava falha (keyword como identificador), titanc reportou sucesso"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("Esperava um nome de variável"),
            "[{kw}] esperava erro de nome de variável, obteve: {stderr}"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }
}

/// Critério de aceite da T55 (execução real): `break` sai de `while` e de
/// `for` de verdade — não é só aceito pelo checker, o `break;` do Rust
/// gerado realmente interrompe o laço no ponto certo. Compila fonte gerado
/// em memória (não paga nenhuma capability pesada) e confere stdout e exit
/// code do binário.
#[test]
fn compila_e_executa_break_saindo_de_while_e_de_for() {
    let out_dir = temp_dir("break-execucao-real");

    let source = concat!(
        "function main(args: {string}): integer\n",
        "    local i: integer = 1\n",
        "    while true do\n",
        "        if i > 3 then\n",
        "            break\n",
        "        end\n",
        "        print(texto_de_i(i))\n",
        "        i = i + 1\n",
        "    end\n",
        "    for j = 1, 10 do\n",
        "        if j > 2 then\n",
        "            break\n",
        "        end\n",
        "        print(texto_de_j(j))\n",
        "    end\n",
        "    return 0\n",
        "end\n",
        "\n",
        "function texto_de_i(i: integer): string\n",
        "    if i == 1 then\n",
        "        return \"while-1\"\n",
        "    elseif i == 2 then\n",
        "        return \"while-2\"\n",
        "    else\n",
        "        return \"while-3\"\n",
        "    end\n",
        "end\n",
        "\n",
        "function texto_de_j(j: integer): string\n",
        "    if j == 1 then\n",
        "        return \"for-1\"\n",
        "    else\n",
        "        return \"for-2\"\n",
        "    end\n",
        "end",
    );
    let source_path = write_source(&out_dir, "break_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de break: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("break_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./break_exec");
    let esperado = "while-1\nwhile-2\nwhile-3\nfor-1\nfor-2\n";
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T63 — o ponto central da tarefa, e a prova de que o
/// bug que o ADR 0017 temia deixou de existir: `continue` dentro de um `for`
/// **avança o laço**. Com o template antigo (incremento no fim do corpo,
/// ADR 0004) este programa entraria em laço infinito na primeira iteração
/// par; com o incremento no topo do `loop` (ADR 0022, T62) ele imprime os
/// ímpares e **termina**. O `while` cobre o outro laço da linguagem: lá o
/// incremento é escrito pelo usuário, então o `continue` precisa vir depois
/// dele — é a mesma semântica do Lua, e do Rust.
#[test]
fn compila_e_executa_continue_em_for_e_em_while() {
    let out_dir = temp_dir("continue-execucao-real");

    let source = concat!(
        "function main(args: {string}): integer\n",
        // `for i = 1, 5` pulando os pares: imprime 1, 3, 5 e termina. Se o
        // `continue` pulasse o incremento, o programa travaria em i = 2.
        "    for i = 1, 5 do\n",
        "        if i % 2 == 0 then\n",
        "            continue\n",
        "        end\n",
        "        print(\"for-\" .. i)\n",
        "    end\n",
        // Decrescente com passo negativo: o `continue` também precisa passar
        // pelo `i += titan_for_inc` com `titan_for_asc` falso.
        "    for j = 5, 1, -2 do\n",
        "        if j == 3 then\n",
        "            continue\n",
        "        end\n",
        "        print(\"dec-\" .. j)\n",
        "    end\n",
        // `while`: o incremento é do usuário e vem antes do `continue`.
        "    local k: integer = 0\n",
        "    while k < 5 do\n",
        "        k = k + 1\n",
        "        if k % 2 == 1 then\n",
        "            continue\n",
        "        end\n",
        "        print(\"while-\" .. k)\n",
        "    end\n",
        // `continue` em laço aninhado afeta só o laço mais interno.
        "    for a = 1, 2 do\n",
        "        for b = 1, 3 do\n",
        "            if b == 2 then\n",
        "                continue\n",
        "            end\n",
        "            print(\"ani-\" .. a .. \"-\" .. b)\n",
        "        end\n",
        "    end\n",
        // `continue` convivendo com `break` no mesmo laço.
        "    for c = 1, 10 do\n",
        "        if c == 2 then\n",
        "            continue\n",
        "        end\n",
        "        if c == 4 then\n",
        "            break\n",
        "        end\n",
        "        print(\"mix-\" .. c)\n",
        "    end\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "continue_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de continue: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("continue_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./continue_exec");
    let esperado = concat!(
        "for-1\nfor-3\nfor-5\n",
        "dec-5\ndec-1\n",
        "while-2\nwhile-4\n",
        "ani-1-1\nani-1-3\nani-2-1\nani-2-3\n",
        "mix-1\nmix-3\n",
    );
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T71 (execução real, os quatro pontos da tarefa):
/// soma dos elementos de um `{integer}`, iteração de um `{string: integer}`,
/// `break`/`continue` dentro, e mutar o container durante a iteração dando
/// erro claro em português (este último no teste seguinte, porque é um caso
/// negativo).
///
/// A iteração do map é conferida por **agregação**, nunca por ordem de
/// saída: `{K: V}` é `HashMap`, cuja ordem é não especificada (ADR 0024) —
/// um teste que fixasse a ordem passaria hoje e falharia amanhã sem nenhuma
/// mudança no compilador.
#[test]
fn compila_e_executa_for_in_sobre_array_e_map() {
    let out_dir = temp_dir("for-in-execucao-real");

    let source = concat!(
        "function soma_param(xs: {integer}): integer\n",
        // O container é um **parâmetro** composto, isto é, um `&mut Vec<i64>`
        // no Rust gerado: `.iter()` precisa atravessar a referência.
        "    local s: integer = 0\n",
        "    for x in xs do\n",
        "        s = s + x\n",
        "    end\n",
        "    return s\n",
        "end\n",
        "\n",
        "function nomes(): {string}\n",
        "    return {\"ana\", \"bia\"}\n",
        "end\n",
        "\n",
        "function main(args: {string}): integer\n",
        // 1. Soma dos elementos de um `{integer}`.
        "    local v: {integer} = {10, 20, 30}\n",
        "    local soma: integer = 0\n",
        "    for x in v do\n",
        "        soma = soma + x\n",
        "    end\n",
        "    print(\"soma: \" .. soma)\n",
        "    print(\"param: \" .. soma_param(v))\n",
        // 2. Iteração de um `{string: integer}`: as duas variáveis ligadas,
        //    agregadas em somas que independem da ordem.
        "    local m: {string: integer} = {[\"ana\"] = 30, [\"bia\"] = 25}\n",
        "    local idades: integer = 0\n",
        "    local letras: integer = 0\n",
        "    for nome, idade in m do\n",
        "        idades = idades + idade\n",
        "        letras = letras + #nome\n",
        "    end\n",
        "    print(\"idades: \" .. idades)\n",
        "    print(\"letras: \" .. letras)\n",
        // Só o valor usado: a chave sai como `_` no padrão do iterador, e o
        // Rust gerado precisa compilar **sem warning** de variável não usada.
        "    local so_valores: integer = 0\n",
        "    for chave, idade in m do\n",
        "        so_valores = so_valores + idade\n",
        "    end\n",
        "    print(\"so-valores: \" .. so_valores)\n",
        // 3. `break` e `continue` (T63) dentro do `for`-in.
        "    for y in v do\n",
        "        if y == 20 then\n",
        "            continue\n",
        "        end\n",
        "        if y == 30 then\n",
        "            break\n",
        "        end\n",
        "        print(\"bc: \" .. y)\n",
        "    end\n",
        // Container que é uma **chamada**, não um nome: itera um temporário.
        "    for nome in nomes() do\n",
        "        print(\"nome: \" .. nome)\n",
        "    end\n",
        // Aninhado, sobre `{{integer}}`: a variável do laço externo é ela
        // própria um container, e vira o container do laço interno.
        "    local matriz: {{integer}} = {{1, 2}, {3, 4}}\n",
        "    for linha in matriz do\n",
        "        local parcial: integer = 0\n",
        "        for c in linha do\n",
        "            parcial = parcial + c\n",
        "        end\n",
        "        print(\"linha: \" .. parcial)\n",
        "    end\n",
        // A variável do laço é uma **cópia** (ADR 0006/0024): escrever nela
        // não alcança o container.
        "    print(\"intacto: \" .. v[1])\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "for_in_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de for-in: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    // Critério herdado da T69: Rust gerado **sem warnings**. O `cargo` do
    // titanc escreve os avisos do rustc no stderr do próprio titanc.
    let compile_stderr = String::from_utf8_lossy(&compile_output.stderr);
    assert!(
        !compile_stderr.contains("warning:"),
        "o Rust gerado para o for-in saiu com warning: {compile_stderr}"
    );

    let binary = out_dir.join("for_in_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./for_in_exec");
    let esperado = concat!(
        "soma: 60\n",
        "param: 60\n",
        "idades: 55\n",
        "letras: 6\n",
        "so-valores: 55\n",
        "bc: 10\n",
        "nome: ana\n",
        "nome: bia\n",
        "linha: 3\n",
        "linha: 7\n",
        "intacto: 10\n",
    );
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O quarto ponto do critério de aceite da T71: mutar o container durante a
/// iteração dá erro **claro, em português, do checker** — e não `cannot
/// borrow as mutable` do `rustc`, que é o que sairia sem esta checagem
/// (ADR 0024).
///
/// As três formas de mutação são conferidas separadamente porque cada uma
/// chega ao detector por um caminho diferente da AST: alvo de atribuição
/// simples, alvo dentro de uma cadeia de índice, e argumento de chamada (que
/// é uso mutável porque parâmetro composto é `&mut`, ADR 0007).
#[test]
fn mutar_o_container_durante_o_for_in_produz_erro_claro_em_portugues() {
    let casos: &[(&str, &str)] = &[
        (
            "atribuicao_ao_container",
            "function main(args: {string}): integer\n\
             \x20   local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       v = {3}\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        ),
        (
            "escrita_em_elemento",
            "function main(args: {string}): integer\n\
             \x20   local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       v[1] = 99\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        ),
        (
            "passado_como_argumento",
            "function zera(xs: {integer}): integer\n\
             \x20   xs[1] = 0\n\
             \x20   return 0\n\
             end\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer} = {1, 2}\n\
             \x20   for x in v do\n\
             \x20       zera(v)\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        ),
        // Aninhado: mutar o container do laço **externo** de dentro do
        // interno é a mesma ofensa, e a varredura tem de alcançá-la.
        (
            "mutacao_em_laco_aninhado",
            "function main(args: {string}): integer\n\
             \x20   local v: {integer} = {1, 2}\n\
             \x20   local w: {integer} = {3}\n\
             \x20   for x in v do\n\
             \x20       for y in w do\n\
             \x20           v[1] = 0\n\
             \x20       end\n\
             \x20   end\n\
             \x20   return 0\n\
             end",
        ),
    ];

    for (nome, fonte) in casos {
        let out_dir = temp_dir(&format!("for-in-mutacao-{nome}"));
        let source_path = write_source(&out_dir, "mutacao.titan", fonte);
        // `--emit-rust` pela disciplina de custo da T90: o erro é do checker,
        // então o `cargo` do projeto gerado nunca seria alcançado — a flag
        // deixa isso escrito, em vez de depender de onde a falha para.
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(&source_path)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert!(
            !output.status.success(),
            "[{nome}] esperava falha, titanc reportou sucesso"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("não é possível modificar 'v' dentro do `for`-in"),
            "[{nome}] mensagem inesperada: {stderr}"
        );
        // A convenção do projeto: nunca o erro do rustc em inglês. Com o
        // `--emit-rust` da T90 o rustc nem chega a rodar, e é esse o ponto —
        // a rejeição tem de vir do checker, antes de existir Rust para
        // compilar. A asserção continua valendo como rede: se a checagem do
        // `for`-in regredir, o erro passa a sair do rustc no caminho sem a
        // flag, e a mensagem em português some daqui primeiro.
        assert!(
            !stderr.contains("cannot borrow"),
            "[{nome}] vazou erro do rustc: {stderr}"
        );
        let _ = std::fs::remove_dir_all(&out_dir);
    }
}

/// Critério de aceite da T64 (execução real, os três pontos da tarefa): o
/// `repeat` roda ao menos uma vez **mesmo** com a condição de saída já
/// verdadeira; o `until` referencia um `local` declarado no corpo — a
/// armadilha de escopo herdada do Lua, que obriga o checker a fechar o bloco
/// só depois de tipar a condição; e `break`/`continue` (T63) funcionam lá
/// dentro sem caso especial, porque `repeat` também é emitido como um `loop`
/// do Rust (ADR 0023).
#[test]
fn compila_e_executa_repeat_until() {
    let out_dir = temp_dir("repeat-execucao-real");

    let source = concat!(
        "function main(args: {string}): integer\n",
        // 1. Condição de saída já verdadeira na entrada: o corpo roda uma
        //    vez. Com um `while` no lugar, não imprimiria nada.
        "    local n: integer = 0\n",
        "    repeat\n",
        "        n = n + 1\n",
        "        print(\"uma-vez-\" .. n)\n",
        "    until true\n",
        // 2. O `until` lê `dobro`, um `local` do corpo.
        "    local m: integer = 0\n",
        "    repeat\n",
        "        local dobro: integer = m * 2\n",
        "        m = m + 1\n",
        "        print(\"dobro-\" .. dobro)\n",
        "    until dobro >= 6\n",
        // 3. `break` e `continue` no mesmo `repeat`. A condição do `until`
        //    nunca fica verdadeira: quem termina o laço é o `break`.
        "    local k: integer = 0\n",
        "    repeat\n",
        "        k = k + 1\n",
        "        if k == 2 then\n",
        "            continue\n",
        "        end\n",
        "        if k == 5 then\n",
        "            break\n",
        "        end\n",
        "        print(\"mix-\" .. k)\n",
        "    until k > 100\n",
        // 4. Aninhado: o `break` interno fecha só o laço de dentro.
        "    local a: integer = 0\n",
        "    repeat\n",
        "        a = a + 1\n",
        "        local b: integer = 0\n",
        "        repeat\n",
        "            b = b + 1\n",
        "            print(\"ani-\" .. a .. \"-\" .. b)\n",
        "        until b >= 2\n",
        "    until a >= 2\n",
        // 5. `repeat` dentro de `for` e `for` dentro de `repeat`: os dois
        //    laços convivem sem o template de um atrapalhar o do outro.
        "    for i = 1, 2 do\n",
        "        local c: integer = 0\n",
        "        repeat\n",
        "            c = c + 1\n",
        "        until c >= i\n",
        "        print(\"for-rep-\" .. i .. \"-\" .. c)\n",
        "    end\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "repeat_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de repeat: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("repeat_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./repeat_exec");
    let esperado = concat!(
        "uma-vez-1\n",
        "dobro-0\ndobro-2\ndobro-4\ndobro-6\n",
        "mix-1\nmix-3\nmix-4\n",
        "ani-1-1\nani-1-2\nani-2-1\nani-2-2\n",
        "for-rep-1-1\nfor-rep-2-2\n",
    );
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T66, nos dois pontos que a tarefa pede: o
/// `--emit-rust` confere a **tupla** — na assinatura (`-> (i64, i64)`) e no
/// `return` — e a `divmod` roda de verdade, imprimindo os dois valores.
///
/// A divisão entre os dois trechos do teste não é acidental. Até a T67, o
/// fonte só alcança o **primeiro** valor de retorno: a chamada em posição de
/// expressão ajusta para ele (o `Adjust` da T65), e `local q, r = divmod(...)`
/// — a forma que lê o segundo — é justamente a rejeição que a T67 remove.
/// Então os dois valores são impressos de dentro da própria `divmod`, que é
/// onde a execução os alcança hoje, e o que o chamador confere é que o `.0`
/// da tupla chega correto do outro lado da fronteira de função. Que a tupla
/// transporta o segundo valor com o mesmo rigor está no texto emitido, aqui
/// e no teste de `Extra` no codegen.
#[test]
fn compila_e_executa_retornos_multiplos_como_tupla() {
    let out_dir = temp_dir("retornos-multiplos-execucao-real");

    let source = concat!(
        "function divmod(a: integer, b: integer): integer, integer\n",
        "    local q: integer = a // b\n",
        "    local r: integer = a % b\n",
        "    print(\"divmod-\" .. a .. \"-\" .. b .. \"=\" .. q .. \",\" .. r)\n",
        "    return q, r\n",
        "end\n",
        // Dois retornos de tipos **diferentes**, com um composto e uma
        // `string` na mesma tupla: o componente composto sai por valor e
        // cada um segue a regra de slot do ADR 0006 (`.clone()` no que
        // sobrevive ao `return`).
        "function rotula(n: integer): {integer}, string\n",
        "    local v: {integer} = {n, n + 1}\n",
        "    local s: string = \"rot\"\n",
        "    return v, s\n",
        "end\n",
        "function main(args: {string}): integer\n",
        // O ajuste para o primeiro valor atravessa a fronteira de função: o
        // `.0` da tupla é o quociente, não o resto.
        "    local q: integer = divmod(7, 2)\n",
        "    print(\"q-\" .. q)\n",
        // Negativo, onde `//` diverge do `/` do Rust (T61): a tupla não
        // muda essa conta, e o teste garante que não passou a mudar.
        "    local qn: integer = divmod(-7, 2)\n",
        "    print(\"qn-\" .. qn)\n",
        "    local v: {integer} = rotula(10)\n",
        "    print(\"v-\" .. #v .. \"-\" .. v[1])\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "retornos_multiplos.titan", source);

    // 1. `--emit-rust`: a tupla aparece na assinatura e no `return`, e o
    //    retorno único continua sem tupla de um elemento.
    let emit_output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&emit_output);
    assert!(
        emit_output.status.success(),
        "titanc --emit-rust falhou para retornos múltiplos: {}",
        String::from_utf8_lossy(&emit_output.stderr)
    );
    let rust = String::from_utf8_lossy(&emit_output.stdout);
    assert!(
        rust.contains("pub fn titan_divmod(a: i64, b: i64) -> (i64, i64) {"),
        "assinatura sem tupla:\n{rust}"
    );
    assert!(rust.contains("return (q, r);"), "return sem tupla:\n{rust}");
    assert!(
        rust.contains("pub fn titan_rotula(n: i64) -> (Vec<i64>, String) {"),
        "composto e string na tupla saem por valor:\n{rust}"
    );
    assert!(
        rust.contains("pub fn titan_main(_args: &mut Vec<String>) -> i64 {"),
        "retorno único não deveria virar tupla:\n{rust}"
    );
    assert!(
        rust.contains("titan_divmod(7, 2).0"),
        "ajuste não indexou a tupla:\n{rust}"
    );

    // 2. Execução real do mesmo programa.
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de retornos múltiplos: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("retornos_multiplos");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./retornos_multiplos");
    let esperado = concat!(
        "divmod-7-2=3,1\n",
        "q-3\n",
        // `-7 // 2` é -4 (piso, via `idiv` — o `/` do Rust daria -3),
        // enquanto `%` sai como o resto do Rust, -1. Os dois valores
        // atravessam a tupla sem serem tocados por ela.
        "divmod--7-2=-4,-1\n",
        "qn--4\n",
        "v-2-10\n",
    );
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T67, pelo pipeline completo e em **execução real**,
/// nos três pontos que a tarefa pede: o swap `a, b = b, a` troca de verdade,
/// `local q, r = divmod(7, 2)` dá 3 e 1, e a aridade errada dá erro claro.
///
/// O swap é o ponto central. A semântica do Lua — herdada pelo Titan — avalia
/// **todo** o lado direito antes de escrever em qualquer alvo; emitir as
/// atribuições em sequência (`a = b; b = a;`) daria `a == b`, um bug
/// silencioso que nenhum teste de tipo pegaria. Por isso o teste confere o
/// texto emitido (os temporários aparecem antes das escritas) **e** o valor
/// impresso pelo binário.
#[test]
fn compila_e_executa_multi_assign_e_declaracao_multipla() {
    let out_dir = temp_dir("multi-assign-execucao-real");

    let source = concat!(
        "record Ponto\n",
        "    x: integer\n",
        "    y: integer\n",
        "end\n",
        "function divmod(a: integer, b: integer): integer, integer\n",
        "    return a // b, a % b\n",
        "end\n",
        // Dois retornos de tipos diferentes, com um composto e uma `string`:
        // a desestruturação segue as mesmas regras de slot do ADR 0006/0007
        // que o `return` da T66 segue.
        "function rotula(n: integer): string, {integer}\n",
        "    return \"rot\", {n, n + 1}\n",
        "end\n",
        "function main(args: {string}): integer\n",
        // 1. O swap de escalares.
        "    local a: integer = 1\n",
        "    local b: integer = 2\n",
        "    a, b = b, a\n",
        "    print(\"swap-\" .. a .. \"-\" .. b)\n",
        // 2. A desestruturação da tupla da T66.
        "    local q, r = divmod(7, 2)\n",
        "    print(\"divmod-\" .. q .. \"-\" .. r)\n",
        // 3. Declaração múltipla por lista, com anotação de tipo em cada
        //    nome.
        "    local x: integer, y: integer = 10, 20\n",
        "    print(\"lista-\" .. x .. \"-\" .. y)\n",
        // 4. O swap alcança lugares compostos, não só nomes: `v[i]` passa
        //    por `array_set` e `p.campo` por escrita direta, cada um pelo
        //    mesmo caminho do single-target.
        "    local v: {integer} = {10, 20}\n",
        "    v[1], v[2] = v[2], v[1]\n",
        "    print(\"vetor-\" .. v[1] .. \"-\" .. v[2])\n",
        "    local p: Ponto = {x = 1, y = 2}\n",
        "    p.x, p.y = p.y, p.x\n",
        "    print(\"ponto-\" .. p.x .. \"-\" .. p.y)\n",
        // 5. `string` e composto desestruturados da mesma chamada.
        "    local s, w = rotula(5)\n",
        "    print(\"rot-\" .. s .. \"-\" .. #w .. \"-\" .. w[2])\n",
        // 6. Um alvo que nunca mais é atribuído sai imutável, e um que é
        //    sai `mut` — o fix-up marca **todos** os alvos, não só o
        //    primeiro (armadilha explícita da tarefa).
        "    local m: integer, n: integer = 1, 2\n",
        "    m = m + n\n",
        "    print(\"mut-\" .. m .. \"-\" .. n)\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "multi_assign.titan", source);

    // 1. `--emit-rust`: os temporários vêm **antes** de qualquer escrita, e
    //    a desestruturação é um `let` de tupla só.
    let emit_output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg(&source_path)
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&emit_output);
    assert!(
        emit_output.status.success(),
        "titanc --emit-rust falhou para multi-assign: {}",
        String::from_utf8_lossy(&emit_output.stderr)
    );
    let rust = String::from_utf8_lossy(&emit_output.stdout);
    assert!(
        rust.contains("let titan_multi_0 = b;\n    let titan_multi_1 = a;\n    a = titan_multi_0;\n    b = titan_multi_1;"),
        "o swap não passou por temporários — atribuição em sequência daria a == b:\n{rust}"
    );
    assert!(
        rust.contains("let (titan_multi_0, titan_multi_1) = titan_divmod(7, 2);"),
        "a chamada não foi desestruturada da tupla:\n{rust}"
    );
    // O alvo atribuído depois sai `mut`; o que não é, não sai — e um não
    // contamina o outro.
    assert!(
        rust.contains("let mut m: i64 = titan_multi_0;"),
        "alvo reatribuído devia sair `mut`:\n{rust}"
    );
    assert!(
        rust.contains("let n: i64 = titan_multi_1;"),
        "alvo nunca reatribuído não devia sair `mut`:\n{rust}"
    );

    // 2. Execução real: os valores, que é onde a ordem de avaliação aparece.
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de multi-assign: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("multi_assign");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./multi_assign");
    let esperado = concat!(
        "swap-2-1\n",
        "divmod-3-1\n",
        "lista-10-20\n",
        "vetor-20-10\n",
        "ponto-2-1\n",
        "rot-rot-2-6\n",
        "mut-3-2\n",
    );
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    // 3. Aridade errada, nas duas formas, com erro claro e sem panic.
    for (nome, fonte, trecho) in [
        (
            "aridade_chamada",
            "function divmod(a: integer, b: integer): integer, integer\n    return a // b, a % b\nend\nfunction main(args: {string}): integer\n    local a, b, c = divmod(7, 2)\n    return 0\nend",
            "declaração múltipla com 3 alvo(s), mas a chamada produz 2 valor(es)",
        ),
        (
            "aridade_lista",
            "function main(args: {string}): integer\n    local a: integer = 1\n    local b: integer = 2\n    a, b = 1\n    return 0\nend",
            "atribuição múltipla com 2 alvo(s), mas 1 valor(es)",
        ),
    ] {
        let caminho = write_source(&out_dir, &format!("{nome}.titan"), fonte);
        let saida = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg(&caminho)
            .output()
            .expect("invoca titanc --emit-rust");
        assert_never_panics(&saida);
        assert!(!saida.status.success(), "{nome} devia falhar");
        let stderr = String::from_utf8_lossy(&saida.stderr);
        assert!(
            stderr.contains(trecho),
            "{nome}: erro pouco claro:\n{stderr}"
        );
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Critério de aceite da T61 pelo pipeline completo (`titanc` → Rust →
/// `cargo build` → executável): bitwise e `//` percorrem lexer, parser,
/// checker e codegen e produzem os valores certos em execução real. O caso
/// que dá nome à tarefa é `-7 // 2`: o `/` do Rust truncaria para -3, e o
/// `//` do Titan/Lua arredonda para baixo, dando -4.
#[test]
fn compila_e_executa_bitwise_e_divisao_inteira() {
    let out_dir = temp_dir("bitwise-execucao-real");

    // Os parênteses em volta dos bitwise são necessários: na cascata de
    // precedência do Titan (T60) `..` liga mais forte que `&`/`|`/`~`, então
    // sem eles a string entraria como operando do operador bitwise.
    let source = concat!(
        "function main(args: {string}): integer\n",
        "    print(\"7//2=\" .. 7 // 2)\n",
        "    print(\"-7//2=\" .. -7 // 2)\n",
        "    print(\"and=\" .. (5 & 3))\n",
        "    print(\"or=\" .. (5 | 3))\n",
        "    print(\"xor=\" .. (5 ~ 3))\n",
        "    print(\"shl=\" .. (1 << 10))\n",
        // Deslocamento fora de `0..64` é legal no Titan (zera) e overflow no
        // Rust — com constantes, o rustc recusaria a compilação em inglês.
        "    print(\"shl64=\" .. (1 << 64))\n",
        "    print(\"shlneg=\" .. (1024 << -10))\n",
        "    print(\"not=\" .. ~0)\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "bitwise_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar o caso de bitwise: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("bitwise_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./bitwise_exec");
    let esperado = "7//2=3\n-7//2=-4\nand=1\nor=7\nxor=6\nshl=1024\nshl64=0\nshlneg=1\nnot=-1\n";
    assert_eq!(String::from_utf8_lossy(&run_output.stdout), esperado);
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// `1.5 & 2` é o caso que o PRD (T61) destaca: o rustc recusaria em inglês,
/// sobre código que o usuário não escreveu — aqui o erro chega em português,
/// do checker, antes de qualquer `cargo build`.
#[test]
fn bitwise_com_float_produz_erro_em_portugues_sem_panic() {
    let out_dir = temp_dir("bitwise-float");
    let source_path = write_source(
        &out_dir,
        "bitwise_float.titan",
        "function main(args: {string}): integer\n    local a = 1.5 & 2\n    return 0\nend",
    );

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(!output.status.success(), "esperava falha de checagem");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("operando de `&` precisa ser integer"),
        "stderr inesperado: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Nomes de arquivos `.titan` **reais** do Titan original (relativos a
/// `../titan/`) que a Fase 2 **espera compilar** sem alterações — usam
/// exclusivamente arrays e o idioma central de referência
/// (`selection_sort.titan` só é aceito porque parâmetros de array são
/// passados por `&mut`, decisão 4 da Fase 2). Nenhum desses arquivos declara
/// `main(args: {string}): integer` — o titanc exige essa assinatura em todo
/// programa —, então a prova de que "compilam" é feita com o corpo do
/// arquivo real mais um `main` mínimo apenso, não com o arquivo cru.
const ARQUIVOS_QUE_A_FASE_2_ESPERA_COMPILAR: &[&str] =
    &["testfiles/sieve.titan", "testfiles/selection_sort.titan"];

/// Regressão com arquivos `.titan` **reais** do Titan original (PRD.md,
/// T16/T31) — a referência somente leitura em `../titan/`. A propriedade que
/// sempre importou (e que o nome do teste enuncia) não é "todo arquivo real
/// é rejeitado" — isso deixou de valer quando arrays passaram a ter suporte
/// real no codegen (T30) — e sim: o titanc **nunca panica** e **nunca
/// produz stderr vazio** ao processá-los, compilando com sucesso ou falhando
/// com uma mensagem de erro clara.
///
/// Roda com `--emit-rust` desde a T90: a propriedade é sobre o **front-end**
/// (não panicar, não calar), e dois destes três arquivos hoje compilam — sem
/// a flag, o teste pagava dois `cargo build --release` inteiros para provar
/// algo que o codegen já decidiu. O caminho feliz que precisa mesmo do
/// executável é o do teste seguinte, `ARQUIVOS_QUE_A_FASE_2_ESPERA_COMPILAR`,
/// e lá o custo é intencional.
#[test]
fn arquivos_reais_do_titan_original_nunca_panicam() {
    let titan_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../titan");
    if !titan_dir.exists() {
        // A referência é um repositório de terceiros fora deste workspace;
        // sem ela presente não há o que exercitar.
        eprintln!("aviso: {} ausente — regressão pulada", titan_dir.display());
        return;
    }

    for relativo in [
        "examples/artisanal.titan",
        "testfiles/sieve.titan",
        "testfiles/selection_sort.titan",
    ] {
        let source_path = titan_dir.join(relativo);
        assert!(
            source_path.exists(),
            "esperava arquivo de referência em {source_path:?}"
        );
        let out_dir = temp_dir(&format!(
            "titan-original-{}",
            relativo.replace(['/', '.'], "-")
        ));

        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(&source_path)
            .output()
            .unwrap_or_else(|e| panic!("[{relativo}] falha ao invocar titanc: {e}"));

        assert_never_panics(&output);
        if !output.status.success() {
            assert!(
                !String::from_utf8_lossy(&output.stderr).trim().is_empty(),
                "[{relativo}] falhou sem mensagem de erro em stderr"
            );
        }

        let _ = std::fs::remove_dir_all(&out_dir);
    }
}

/// Medida de progresso da Fase 2: os arquivos listados em
/// `ARQUIVOS_QUE_A_FASE_2_ESPERA_COMPILAR` compilam e executam de verdade
/// quando envolvidos por um `main` mínimo — prova viva de que o idioma de
/// arrays do Titan original (incluindo `selection_sort.titan`, que muta o
/// array do chamador via `&mut`) já é suportado ponta a ponta.
#[test]
fn arquivos_que_a_fase_2_espera_compilar_compilam_de_verdade() {
    let titan_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../titan");
    if !titan_dir.exists() {
        eprintln!("aviso: {} ausente — regressão pulada", titan_dir.display());
        return;
    }

    for relativo in ARQUIVOS_QUE_A_FASE_2_ESPERA_COMPILAR {
        let source_path = titan_dir.join(relativo);
        assert!(
            source_path.exists(),
            "esperava arquivo de referência em {source_path:?}"
        );
        let corpo = std::fs::read_to_string(&source_path)
            .unwrap_or_else(|e| panic!("[{relativo}] falha ao ler arquivo de referência: {e}"));

        let fonte = format!(
            "{corpo}\n\nfunction main(args: {{string}}): integer\n    local xs: {{integer}} = {{5, 3, 1, 4, 2}}\n    print(\"ok: \" .. #xs)\n    return 0\nend"
        );

        let out_dir = temp_dir(&format!(
            "titan-original-compila-{}",
            relativo.replace(['/', '.'], "-")
        ));
        let source_path = write_source(&out_dir, "caso.titan", &fonte);

        let compile_output = Command::new(titanc_bin())
            .arg("--out")
            .arg(&out_dir)
            .arg(&source_path)
            .output()
            .unwrap_or_else(|e| panic!("[{relativo}] falha ao invocar titanc: {e}"));
        assert_never_panics(&compile_output);
        assert!(
            compile_output.status.success(),
            "[{relativo}] esperava compilar, titanc falhou: {}",
            String::from_utf8_lossy(&compile_output.stderr)
        );

        let binary_name = source_path.file_stem().unwrap().to_str().unwrap();
        let binary = out_dir.join(binary_name);
        assert!(
            binary.exists(),
            "[{relativo}] esperava executável em {binary:?}"
        );

        let run_output = Command::new(&binary)
            .output()
            .unwrap_or_else(|e| panic!("[{relativo}] falha ao executar binário: {e}"));
        assert_eq!(
            run_output.status.code(),
            Some(0),
            "[{relativo}] binário terminou com código diferente de 0"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }
}

/// Um arquivo `.titan` do Titan original (com `foreign import`/records) é
/// exatamente o cenário citado no PRD.md (T5) como caso negativo de
/// "construção não suportada" — usamos um trecho representativo em vez do
/// arquivo real do Titan (que depende de módulos externos não relevantes
/// aqui). Desde a T29 o `record` em si é aceito pelo checker; a T73 abriu a
/// porta de FFI, mas com a grafia `foreign function` (ADR 0025) — a forma do
/// original, que nomeia um header C, segue recusada, e agora com uma
/// mensagem que aponta a grafia que existe em vez de só dizer "não
/// suportado".
#[test]
fn arquivo_com_foreign_import_do_original_produz_erro_que_aponta_a_grafia_nova() {
    let out_dir = temp_dir("foreign-import-record");
    let source = r#"foreign import stdio "stdio.h"

record Ponto
    x: integer
    y: integer
end

function main(args: {string}): integer
    return 0
end"#;
    let source_path = write_source(&out_dir, "titan_original.titan", source);

    // `--emit-rust` pela disciplina de custo da T90: a grafia antiga morre no
    // parser, muito antes de existir projeto a compilar.
    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");

    assert_never_panics(&output);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("foreign function"),
        "o erro devia apontar a grafia que existe: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// T73, o critério de aceite ponta a ponta: um `.titan` que chama funções da
/// libc (`abs`, `strlen`, `getenv`) compila pelo `titanc` de verdade — cargo
/// incluso — e roda com os valores corretos.
///
/// `abs` prova o escalar; `strlen` prova a `string` na ida (`CString`);
/// `getenv` prova a `string` na volta (`ffi_string`). Nenhum crate extra
/// entra no `Cargo.toml` gerado: a libc já vem linkada com a std.
#[test]
fn t73_compila_e_executa_chamada_a_libc_por_foreign_function() {
    let out_dir = temp_dir("t73-ffi-libc");
    let source = r#"foreign function abs(n: integer): integer
foreign function strlen(s: string): integer
foreign function getenv(nome: string): string

function main(args: {string}): integer
    print("abs=" .. abs(-7))
    print("strlen=" .. strlen("titan"))
    print("var=" .. getenv("TITAN_T73"))
    return 0
end"#;
    let source_path = write_source(&out_dir, "ffi.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar ffi.titan: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("ffi");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .env("TITAN_T73", "ok")
        .output()
        .expect("executa ./ffi");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        "abs=7\nstrlen=5\nvar=ok\n"
    );
    assert_eq!(run_output.status.code(), Some(0));

    // A FFI não arrasta dependência nenhuma: a libc já vem com a std.
    let cargo_toml = std::fs::read_to_string(out_dir.join("build").join("ffi").join("Cargo.toml"))
        .expect("lê o Cargo.toml gerado");
    assert!(
        cargo_toml.contains("titan-runtime"),
        "Cargo.toml gerado deveria depender de titan-runtime:\n{cargo_toml}"
    );
    assert!(
        !cargo_toml.contains("libc"),
        "`foreign function` não deveria acrescentar o crate libc:\n{cargo_toml}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O outro lado do critério de aceite: tipo composto na fronteira dá erro
/// claro em português, do checker — nunca do rustc, e nunca com panic.
#[test]
fn t73_tipo_composto_na_fronteira_produz_erro_claro_do_checker() {
    let out_dir = temp_dir("t73-fronteira-composta");
    let source = r#"record Ponto
    x: integer
    y: integer
end

foreign function dist(p: Ponto): float

function main(args: {string}): integer
    return 0
end"#;
    let source_path = write_source(&out_dir, "fronteira.titan", source);

    // `--emit-rust` pela disciplina de custo da T90: a fronteira é conferida
    // pelo checker, antes de qualquer `cargo`.
    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");

    assert_never_panics(&output);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("fronteira de FFI") && stderr.contains("Ponto"),
        "esperava erro de fronteira citando o record: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn arquivo_de_entrada_inexistente_produz_erro_claro_sem_panic() {
    let out_dir = temp_dir("arquivo-inexistente");

    let output = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(out_dir.join("nao_existe.titan"))
        .output()
        .expect("invoca titanc");

    assert_never_panics(&output);
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).trim().is_empty());

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn nenhum_argumento_produz_uso_sem_panic() {
    let output = Command::new(titanc_bin())
        .output()
        .expect("invoca titanc sem argumentos");

    assert_never_panics(&output);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("uso:"));
}

// ---- T72: `import` com alias e `df:metodo()` ----------------------------

/// Execução real do alias (PRD.md, T72): `import texto as t` seguido de
/// `t.funcao(...)` compila e roda com o resultado correto. Usa `texto`, e
/// não `data`, exatamente para provar o alias ponta a ponta sem pagar o
/// build do Polars — o mecanismo do alias é o mesmo para qualquer
/// capability (o nome local chaveia a tabela de módulos; o nome real sai de
/// `Capability::titan_name`).
#[test]
fn compila_e_executa_import_com_alias() {
    let out_dir = temp_dir("import-com-alias");

    let source = concat!(
        "import texto as t\n\n",
        "function main(args: {string}): integer\n",
        "    local n: integer = t.para_inteiro(\"42\")\n",
        "    print(\"n=\" .. t.de_inteiro(n + 1))\n",
        "    print(\"sub=\" .. t.sub(\"abcdef\", 2, 4))\n",
        "    print(\"tam=\" .. t.tamanho(\"abcdef\"))\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "alias_exec.titan", source);

    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou ao compilar `import texto as t`: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );

    let binary = out_dir.join("alias_exec");
    assert!(binary.exists(), "esperava executável em {binary:?}");

    let run_output = Command::new(&binary)
        .output()
        .expect("executa ./alias_exec");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        "n=43\nsub=bcd\ntam=6\n"
    );
    assert_eq!(run_output.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O critério central da T72: `df:soma("valor")` produz **o mesmo
/// resultado** de `df.soma("valor")`. Provado no Rust gerado em vez de por
/// execução: as duas formas só existem sobre o módulo `data`, e comparar o
/// `--emit-rust` das duas prova a equivalência sem pagar o build do Polars
/// (mesmo precedente de `emit_rust_de_import_data_compila_sem_erro`).
///
/// O par de testes em `checker.rs`
/// (`metodo_com_dois_pontos_produz_o_mesmo_typedexp_que_com_ponto`) prova a
/// mesma igualdade um nível acima, no `TypedExp`.
#[test]
fn emit_rust_de_dois_pontos_e_identico_ao_de_ponto() {
    let out_dir = temp_dir("emit-rust-dois-pontos");

    let com_ponto = concat!(
        "import data\n\n",
        "function main(args: {string}): integer\n",
        "    local df: data.DataFrame = data.read_csv(\"v.csv\")\n",
        "    local total: float = df.soma(\"valor\")\n",
        "    return 0\n",
        "end",
    );
    let com_dois_pontos = com_ponto.replace("df.soma", "df:soma");

    let emitir = |nome: &str, fonte: &str| {
        let source_path = write_source(&out_dir, nome, fonte);
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(&source_path)
            .output()
            .expect("invoca titanc --emit-rust");
        assert_never_panics(&output);
        assert!(
            output.status.success(),
            "titanc --emit-rust falhou para {nome}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    let rust_ponto = emitir("ponto.titan", com_ponto);
    let rust_dois_pontos = emitir("dois_pontos.titan", &com_dois_pontos);

    assert_eq!(
        rust_ponto, rust_dois_pontos,
        "`df:soma(...)` deve gerar exatamente o mesmo Rust que `df.soma(...)`"
    );
    // Sanidade: o Rust gerado é mesmo a chamada do método, não um stub vazio.
    assert!(
        rust_ponto.contains("titan_data::"),
        "Rust gerado: {rust_ponto}"
    );
    assert!(
        !out_dir.join("build").exists(),
        "--emit-rust não deveria gerar build/"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Um projeto multi-módulo no disco: `titan.toml` mais os `.titan` dados.
fn write_projeto(dir: &Path, arquivos: &[(&str, &str)]) {
    std::fs::create_dir_all(dir.join("src")).expect("cria src/ do projeto");
    for (nome, conteudo) in arquivos {
        std::fs::write(dir.join(nome), conteudo).expect("escreve arquivo do projeto");
    }
}

/// Critério de aceite da T82 pela CLI: um programa de três módulos — `main`
/// importa `parser`, `parser` importa `lexer` — compila a um **único**
/// executável e roda com a saída certa, com o `record` de `lexer`
/// atravessando os dois saltos e a `local function` ficando de fora.
///
/// A prova ponta a ponta da Parte B: manifesto (T79), grafo (T80), checagem
/// entre módulos (T81) e a emissão de um `mod` Rust por módulo Titan (T82),
/// tudo pela mesma linha de comando que o usuário digita.
#[test]
fn t82_programa_multi_modulo_compila_a_um_binario_e_roda() {
    let dir = temp_dir("t82-multi-modulo");
    write_projeto(
        &dir,
        &[
            (
                "src/lexer.titan",
                "record Token\n    linha: integer\nend\n\
                 local function interna(): integer\n    return 1\nend\n\
                 function novo(linha: integer): Token\n\
                 \x20   local t: Token = {linha = linha + interna()}\n    return t\nend\n",
            ),
            (
                "src/parser.titan",
                "import lexer\n\
                 function primeiro(): lexer.Token\n    return lexer.novo(7)\nend\n",
            ),
            (
                "src/main.titan",
                "import parser\n\
                 function main(args: {string}): integer\n\
                 \x20   local n: integer = parser.primeiro().linha\n\
                 \x20   print(\"linha: \" .. n)\n    return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nlexer = \"src/lexer.titan\"\nparser = \"src/parser.titan\"\n",
            ),
        ],
    );

    // Primeiro o `--emit-rust`, que é o que o critério de aceite pede ver:
    // os `mod` e as referências qualificadas.
    let emitido = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --emit-rust --manifesto");
    assert_never_panics(&emitido);
    let rust = String::from_utf8_lossy(&emitido.stdout);
    for modulo in ["pub mod lexer {", "pub mod parser {", "pub mod prog {"] {
        assert!(rust.contains(modulo), "faltou '{modulo}' no Rust:\n{rust}");
    }
    assert!(
        rust.contains("-> crate::lexer::Token"),
        "o tipo de outro módulo tem de sair qualificado:\n{rust}"
    );
    assert!(
        rust.contains("crate::lexer::titan_novo("),
        "a chamada entre módulos tem de sair qualificada:\n{rust}"
    );
    // A `local function` continua sem `pub` — dentro de um `mod`, isso passa
    // a ser privacidade de verdade, conferida pelo rustc.
    assert!(
        rust.contains("fn titan_interna()") && !rust.contains("pub fn titan_interna()"),
        "a `local function` não pode sair `pub`:\n{rust}"
    );

    // Depois a compilação de verdade: **um** executável, com os três
    // módulos dentro (decisão 5 da fase — um crate Cargo por programa).
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou no programa de três módulos: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let binario = dir.join("prog");
    assert!(binario.exists(), "esperava executável em {binario:?}");
    let execucao = Command::new(&binario).output().expect("executa ./prog");
    assert_eq!(String::from_utf8_lossy(&execucao.stdout), "linha: 8\n");
    assert_eq!(execucao.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// O contraponto: chamar uma `local function` de outro módulo tem de dar
/// erro **claro**, dizendo a regra de visibilidade em vez de mandar procurar
/// um erro de digitação (PRD.md, T81).
#[test]
fn t81_local_function_de_outro_modulo_da_erro_claro_na_cli() {
    let dir = temp_dir("t81-local-function");
    write_projeto(
        &dir,
        &[
            (
                "src/lexer.titan",
                "local function interna(): integer\n    return 1\nend\n\
                 function publica(): integer\n    return interna()\nend\n",
            ),
            (
                "src/main.titan",
                "import lexer\n\
                 function main(args: {string}): integer\n\
                 \x20   local n: integer = lexer.interna()\n    return n\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nlexer = \"src/lexer.titan\"\n",
            ),
        ],
    );

    // `--emit-rust` pela disciplina de custo da T90: a visibilidade é regra
    // do checker entre módulos, resolvida antes de haver o que compilar.
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(!output.status.success(), "a compilação deveria falhar");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("é uma `local function` do módulo 'lexer'"),
        "mensagem inesperada: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// O `import` que não resolve contra fonte nenhuma lista as **duas** fontes
/// — as capabilities do compilador e os módulos do manifesto (PRD.md, T81).
#[test]
fn t81_import_desconhecido_lista_capabilities_e_modulos_do_manifesto() {
    let dir = temp_dir("t81-import-sumido");
    write_projeto(
        &dir,
        &[
            (
                "src/lexer.titan",
                "function novo(): integer\n    return 0\nend\n",
            ),
            (
                "src/main.titan",
                "import sumido\n\
                 function main(args: {string}): integer\n    return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nlexer = \"src/lexer.titan\"\n",
            ),
        ],
    );

    // `--emit-rust` pela disciplina de custo da T90: o `import` não resolve
    // no grafo, e o grafo vem antes do codegen.
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(!output.status.success(), "a compilação deveria falhar");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("capabilities: data, texto, io"),
        "faltou listar as capabilities: {stderr}"
    );
    assert!(
        stderr.contains("declarados no manifesto: lexer"),
        "faltou listar os módulos do manifesto: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Diretório do projeto auto-hospedado (`selfhost/`), que a Parte C preenche
/// módulo a módulo — ao contrário dos projetos das T81/T82, este mora no
/// repositório, e não num diretório temporário.
fn selfhost_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../selfhost")
}

/// Critério de aceite da T84: `selfhost/ast.titan` — a AST do Titan escrita em
/// Titan — compila como módulo do projeto `selfhost/`, e um programa constrói
/// uma `Exp` **recursiva** (`1 + 2 * 3`) e a percorre com `match`.
///
/// É a prova de que os tipos soma da Parte A (T74-T77) resolveram o problema
/// que o ADR 0020 registrou: `ExpBinop(Loc, string, Exp, Exp)` carrega os dois
/// operandos como `Exp` de verdade, sem a tag inteira de `examples/lexer.titan`
/// e sem record gordo. O `Box` que fecha a recursão em Rust (ADR 0026) é do
/// codegen — não aparece no fonte Titan.
#[test]
fn t84_selfhost_ast_titan_compila_e_percorre_exp_recursiva_com_match() {
    let out_dir = temp_dir("t84-selfhost-ast");

    // Primeiro o `--emit-rust`: o que interessa ver é a recursão encaixotada
    // pelo codegen e o `enum` saindo como `enum` Rust, dentro do `mod ast`.
    let emitido = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(selfhost_dir())
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --emit-rust --manifesto selfhost");
    assert_never_panics(&emitido);
    assert!(
        emitido.status.success(),
        "titanc falhou ao emitir o projeto selfhost: {}",
        String::from_utf8_lossy(&emitido.stderr)
    );
    let rust = String::from_utf8_lossy(&emitido.stdout);
    assert!(
        rust.contains("pub mod ast {"),
        "faltou o módulo ast:\n{rust}"
    );
    // A variante recursiva, com o `Box` posto pela emissão (ADR 0026) — a
    // prova de que `Exp` é recursivo de verdade, e não uma tag mais campos.
    assert!(
        rust.contains("ExpBinop(Loc, String, Box<Exp>, Box<Exp>)"),
        "esperava a variante recursiva encaixotada:\n{rust}"
    );
    // `Loc` continua `record` → `struct`: tipo soma não é martelo universal.
    assert!(
        rust.contains("pub struct Loc {"),
        "Loc deveria continuar um record:\n{rust}"
    );
    // E a travessia do outro módulo chega qualificada.
    assert!(
        rust.contains("crate::ast::titan_exp_para_texto("),
        "a travessia entre módulos tem de sair qualificada:\n{rust}"
    );

    // Depois a compilação de verdade e a execução: a `Exp` de `1 + 2 * 3`
    // montada com os construtores da ast e percorrida por `match`.
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(selfhost_dir())
        .arg("--out")
        .arg(&out_dir)
        .output()
        .expect("invoca titanc --manifesto selfhost");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou ao compilar o projeto selfhost: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let binario = out_dir.join("titanself");
    assert!(binario.exists(), "esperava executável em {binario:?}");
    let execucao = Command::new(&binario)
        .output()
        .expect("executa ./titanself");
    // A árvore reparentizada prova a precedência na *forma* da árvore (o `*`
    // é filho do `+`, não irmão); `nos: 5` prova que a travessia recursiva
    // desceu nos dois lados do `ExpBinop`.
    assert_eq!(
        String::from_utf8_lossy(&execucao.stdout),
        "arvore: (1 + (2 * 3))\nnos: 5\nlinha: 1\n"
    );
    assert_eq!(execucao.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O contraste que a T84 pede medir: `examples/lexer.titan` — o registro
/// histórico que o ADR 0020 cita — continua **intocado**, com a tag inteira e
/// as constantes-como-função que a Fase 5 tornou desnecessárias. Apagá-lo
/// destruiria a evidência empírica que justifica esta fase (T85).
#[test]
fn t84_lexer_titan_da_fase_4_continua_com_o_estilo_antigo_como_registro() {
    let antigo = std::fs::read_to_string(examples_dir().join("lexer.titan"))
        .expect("lê examples/lexer.titan");
    assert!(
        antigo.contains("function TK_NAME(): integer return 1 end"),
        "o registro histórico da Fase 4 não pode ser 'consertado'"
    );
    assert!(
        !antigo.contains("enum "),
        "examples/lexer.titan tem de permanecer sem tipo soma"
    );

    // E o novo faz o oposto: `enum` de verdade, com a variante recursiva
    // escrita sem nenhum encaixotamento à vista.
    let novo =
        std::fs::read_to_string(selfhost_dir().join("ast.titan")).expect("lê selfhost/ast.titan");
    assert!(
        novo.contains("ExpBinop(Loc, string, Exp, Exp)"),
        "a variante recursiva é o resultado mensurável da fase"
    );
}

/// Critério de aceite da T85: `selfhost/lexer.titan` — o lexer no estilo da
/// Fase 5 — tokeniza `examples/nucleo.titan` produzindo **a mesma lista** que
/// `examples/lexer.titan`, o lexer da Fase 4.
///
/// É o teste que mantém o port honesto: o estilo mudou inteiro (tag inteira →
/// `enum`, record de estado mutável → retornos múltiplos, `for` indexado →
/// `for`-in), e a saída não mudou em um byte. Qualquer regressão na varredura
/// — um símbolo de dois caracteres que deixa de ser reconhecido, uma coluna
/// que anda errado depois de um escape — aparece aqui como divergência.
///
/// Os dois lexers são compilados pelo `titanc` do próprio teste, e não lidos
/// dos executáveis versionados na raiz: comparar binários velhos compararia o
/// compilador de ontem com o de hoje.
///
/// O `--tokens` entrou na T86, que deu ao arquivo sozinho o significado novo
/// de "parseia e imprime a árvore"; até lá o `titanself` só tokenizava, e o
/// arquivo bastava. O que o teste mede não mudou.
#[test]
fn t85_selfhost_lexer_titan_produz_os_mesmos_tokens_que_o_lexer_da_fase_4() {
    let fase4_dir = temp_dir("t85-lexer-fase4");
    let fase5_dir = temp_dir("t85-lexer-fase5");

    // O lexer da Fase 4: um programa de arquivo único.
    let compila_fase4 = Command::new(titanc_bin())
        .arg(examples_dir().join("lexer.titan"))
        .arg("--out")
        .arg(&fase4_dir)
        .output()
        .expect("invoca titanc examples/lexer.titan");
    assert_never_panics(&compila_fase4);
    assert!(
        compila_fase4.status.success(),
        "titanc falhou ao compilar examples/lexer.titan: {}",
        String::from_utf8_lossy(&compila_fase4.stderr)
    );

    // O da Fase 5: um módulo do projeto `selfhost/`, exercitado pelo `main`.
    let compila_fase5 = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(selfhost_dir())
        .arg("--out")
        .arg(&fase5_dir)
        .output()
        .expect("invoca titanc --manifesto selfhost");
    assert_never_panics(&compila_fase5);
    assert!(
        compila_fase5.status.success(),
        "titanc falhou ao compilar o projeto selfhost: {}",
        String::from_utf8_lossy(&compila_fase5.stderr)
    );

    let antigo = fase4_dir.join("lexer");
    let novo = fase5_dir.join("titanself");

    // `nucleo.titan` é o alvo que a T85 nomeia; `lexer.titan` vai junto porque
    // exercita o que ele não tem — string com escape, comentário e a lista
    // inteira de símbolos — e é o maior fonte do repositório (~1800 tokens).
    //
    // `hello.titan` fica de fora de propósito: ele tem "Olá", e os dois lexers
    // varrem **bytes**, então ambos morrem no `texto.sub` que corta o `á` ao
    // meio. A limitação é da Fase 4 e foi herdada intacta — o teste seguinte a
    // fixa como comportamento idêntico, em vez de escondê-la aqui numa
    // comparação de dois stdout vazios.
    for exemplo in ["nucleo.titan", "lexer.titan"] {
        let fonte = examples_dir().join(exemplo);
        let saida_antiga = Command::new(&antigo)
            .arg(&fonte)
            .output()
            .expect("executa o lexer da Fase 4");
        let saida_nova = Command::new(&novo)
            .arg("--tokens")
            .arg(&fonte)
            .output()
            .expect("executa o lexer da Fase 5");

        let tokens_antigos = String::from_utf8_lossy(&saida_antiga.stdout);
        let tokens_novos = String::from_utf8_lossy(&saida_nova.stdout);
        assert_eq!(
            tokens_antigos, tokens_novos,
            "os dois lexers divergiram em {exemplo}"
        );
        assert_eq!(saida_antiga.status.code(), saida_nova.status.code());
        // Sem isto, dois lexers que não rodassem passariam comparando vazio
        // com vazio.
        assert!(
            tokens_novos.lines().count() > 20,
            "esperava a lista de tokens de {exemplo}, veio: {tokens_novos}"
        );
        assert!(
            tokens_novos.ends_with("EOF '' 33:1\n") || exemplo != "nucleo.titan",
            "a lista de {exemplo} tem de terminar no EOF: {tokens_novos}"
        );
    }

    // E o mesmo vale para o fonte da própria T85: o lexer novo se tokeniza.
    let a_si_mesmo = Command::new(&novo)
        .arg("--tokens")
        .arg(selfhost_dir().join("lexer.titan"))
        .output()
        .expect("o lexer da Fase 5 tokeniza o próprio fonte");
    let pelo_antigo = Command::new(&antigo)
        .arg(selfhost_dir().join("lexer.titan"))
        .output()
        .expect("o lexer da Fase 4 tokeniza o fonte da Fase 5");
    assert_eq!(
        String::from_utf8_lossy(&pelo_antigo.stdout),
        String::from_utf8_lossy(&a_si_mesmo.stdout),
        "o lexer novo diverge do antigo ao ler o próprio fonte"
    );

    let _ = std::fs::remove_dir_all(&fase4_dir);
    let _ = std::fs::remove_dir_all(&fase5_dir);
}

/// O estilo é o resultado mensurável da T85, então ele também é conferido: o
/// `enum` no lugar da tag inteira, os retornos múltiplos no lugar do record de
/// estado mutável, e o `for`-in no lugar do `for` indexado.
///
/// E, do outro lado, `examples/lexer.titan` continua **intocado** — o ADR 0020
/// o cita como evidência empírica de que faltavam tipos soma, e o teste da T84
/// já guarda essa metade.
#[test]
fn t85_selfhost_lexer_titan_usa_o_idioma_da_fase_5() {
    let novo =
        std::fs::read_to_string(selfhost_dir().join("lexer.titan")).expect("lê selfhost/lexer.titan");

    // `TokenKind` é um `enum` de verdade, e não `integer` com constantes.
    assert!(
        novo.contains("enum TokenKind"),
        "TokenKind tem de ser um enum na Fase 5"
    );
    // A constante-como-função da Fase 4, procurada como *declaração* — as
    // linhas de código, não os comentários, que citam o estilo antigo de
    // propósito para contrastá-lo.
    assert!(
        !novo
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .any(|l| l.contains("): integer return")),
        "não pode sobrar constante-como-função do estilo da Fase 4"
    );
    // Retornos múltiplos (T65-T67) onde o record de estado era contorno.
    assert!(
        novo.contains("): Pos, Token"),
        "a varredura devolve a posição seguinte junto com o token"
    );
    // `for`-in (T71) onde a Fase 4 indexava.
    assert!(
        novo.contains("for t in tokens do"),
        "a travessia dos tokens usa for-in"
    );
    assert!(
        !novo.contains("for i: integer = 1, #tokens"),
        "não pode sobrar o for indexado da Fase 4"
    );

    // O registro histórico segue como estava — a outra metade da comparação.
    let antigo = std::fs::read_to_string(examples_dir().join("lexer.titan"))
        .expect("lê examples/lexer.titan");
    assert!(
        antigo.contains("function TK_NAME(): integer return 1 end"),
        "examples/lexer.titan é o registro da Fase 4 e não pode ser 'consertado'"
    );
    assert!(
        !antigo.contains("enum "),
        "examples/lexer.titan tem de permanecer sem tipo soma"
    );
}

/// A divergência que a T86 **escolheu**, e que até ela era uma limitação
/// herdada: `examples/hello.titan` tem "Olá, mundo!", e o lexer da Fase 4
/// varre bytes, então `texto.sub` o mata ao cortar o `á` ao meio. O lexer da
/// Fase 5 passou a copiar o caractere multi-byte inteiro em `lex_string`
/// (`bytes_do_caractere`), porque o critério de aceite da T86 pede parsear
/// justamente esse arquivo — e um compilador que morre no primeiro acento
/// dentro de uma string não parseia coisa alguma.
///
/// Este teste era, até a T86, `t85_os_dois_lexers_tropecam_igual_em_utf8_
/// multibyte`, e o comentário dele já previa este momento: "quando o suporte
/// a multi-byte entrar, este teste é o que avisa que a equivalência virou
/// escolha". Entrou; o teste agora fixa os dois lados da escolha.
///
/// O que **não** mudou é o que a T85 mede: a lista de tokens de todo fonte
/// ASCII, que é o caso de `examples/nucleo.titan` e `examples/lexer.titan`.
/// Os acentos de `selfhost/lexer.titan` estão todos em comentário, que
/// `pular_trivia` descarta sem chamar `texto.sub`. O teste de equivalência
/// acima cobre os três e continua exigindo igualdade byte a byte.
#[test]
fn t86_so_o_lexer_da_fase_5_le_utf8_multibyte_dentro_de_string() {
    let fase4_dir = temp_dir("t85-utf8-fase4");
    let fase5_dir = temp_dir("t85-utf8-fase5");

    let compila_fase4 = Command::new(titanc_bin())
        .arg(examples_dir().join("lexer.titan"))
        .arg("--out")
        .arg(&fase4_dir)
        .output()
        .expect("invoca titanc examples/lexer.titan");
    assert!(compila_fase4.status.success());

    let compila_fase5 = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(selfhost_dir())
        .arg("--out")
        .arg(&fase5_dir)
        .output()
        .expect("invoca titanc --manifesto selfhost");
    assert!(compila_fase5.status.success());

    let fonte = examples_dir().join("hello.titan");

    // A Fase 4 continua morrendo no `á`, com a mensagem do runtime. É o
    // registro histórico, e ele não se conserta (T84/T85).
    let antigo = Command::new(fase4_dir.join("lexer"))
        .arg(&fonte)
        .output()
        .expect("executa o lexer da Fase 4");
    assert!(
        String::from_utf8_lossy(&antigo.stderr).contains("UTF-8 multi-byte"),
        "o lexer da Fase 4 tem de continuar tropeçando no multi-byte: {}",
        String::from_utf8_lossy(&antigo.stderr)
    );
    assert_ne!(antigo.status.code(), Some(0));

    // O da Fase 5 lê o arquivo inteiro — tokenizando (T85) e parseando (T86).
    let novo = Command::new(fase5_dir.join("titanself"))
        .arg("--tokens")
        .arg(&fonte)
        .output()
        .expect("o lexer da Fase 5 tokeniza um fonte com acento");
    assert_never_panics(&novo);
    assert_eq!(
        novo.status.code(),
        Some(0),
        "o lexer da Fase 5 tem de ler o acento: {}",
        String::from_utf8_lossy(&novo.stderr)
    );
    let tokens = String::from_utf8_lossy(&novo.stdout);
    // O acento chega inteiro ao lexeme, e a coluna conta caracteres: o `á`
    // ocupa dois bytes e uma coluna só.
    assert!(
        tokens.contains("STRING 'Olá, mundo!'"),
        "o lexeme tem de trazer o acento inteiro:\n{tokens}"
    );

    let _ = std::fs::remove_dir_all(&fase4_dir);
    let _ = std::fs::remove_dir_all(&fase5_dir);
}

/// Regressão do `E0596` que o port da T85 desenterrou: passar o nome ligado
/// por um `for`-in (T71) ou pelo padrão de um `match` (T77) a uma função que
/// recebe composto emitia `f(&mut x)` sobre uma ligação `let` **sem** `mut`,
/// e o `rustc` recusava o programa em inglês — exatamente o que este projeto
/// existe para não fazer.
///
/// O checker aceitava o programa, então o erro só aparecia no `cargo build`
/// do projeto gerado: por isso o teste vai até a execução, e não para no
/// `--emit-rust`. As três ligações (array, map e braço de `match`) estão no
/// mesmo fonte porque a causa é uma só, e os testes de unidade do
/// `codegen.rs` já separam os casos.
#[test]
fn passar_nome_ligado_por_for_in_ou_match_a_funcao_com_composto_compila_e_roda() {
    let dir = temp_dir("mut-de-nome-ligado");
    let fonte = write_source(
        &dir,
        "prog.titan",
        r#"record P
    x: integer
end

enum E
    Um(P)
    Nenhum
end

function mostrar(p: P): string
    return "" .. p.x
end

function main(args: {string}): integer
    local ps: {P} = {}
    ps[#ps + 1] = {x = 1}
    for p in ps do
        print("array: " .. mostrar(p))
    end

    local m: {string: P} = {}
    m["a"] = {x = 2}
    for k, v in m do
        print("map: " .. k .. "=" .. mostrar(v))
    end

    local e: E = Um({x = 3})
    match e with
        Um(p) then print("match: " .. mostrar(p))
        Nenhum then print("match: nenhum")
    end
    return 0
end
"#,
    );

    let compila = Command::new(titanc_bin())
        .arg(&fonte)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compila);
    assert!(
        compila.status.success(),
        "o Rust gerado não compilou: {}",
        String::from_utf8_lossy(&compila.stderr)
    );

    let execucao = Command::new(dir.join("prog"))
        .output()
        .expect("executa ./prog");
    assert_eq!(
        String::from_utf8_lossy(&execucao.stdout),
        "array: 1\nmap: a=2\nmatch: 3\n"
    );
    assert_eq!(execucao.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Compila o projeto `selfhost/` e devolve o caminho do executável — o que os
/// testes da T86 fazem antes de qualquer asserção sobre o parser.
fn compila_selfhost(label: &str) -> (PathBuf, PathBuf) {
    let dir = temp_dir(label);
    // `--alvo ambos --node`: o JS sai junto (o checker é o mesmo, o custo
    // extra é pequeno) para o oráculo Rust × JS da T124.
    let compila = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--manifesto")
        .arg(selfhost_dir())
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto selfhost");
    assert_never_panics(&compila);
    assert!(
        compila.status.success(),
        "titanc falhou ao compilar o projeto selfhost: {}",
        String::from_utf8_lossy(&compila.stderr)
    );
    let binario = dir.join("titanself");
    assert!(binario.exists(), "esperava executável em {binario:?}");
    (dir, binario)
}

/// Critério de aceite da T86, primeira metade: `selfhost/parser.titan`
/// parseia `examples/hello.titan` e `examples/nucleo.titan` **sem erro**.
///
/// A árvore impressa é conferida, e não só o código de saída: um parser que
/// aceitasse tudo e produzisse `{}` também sairia com 0. O que se olha é a
/// forma — a precedência resolvida na árvore (`(a + b)` dentro do `for`), o
/// `local` com o tipo anotado, o `while` com a condição, o `assign` — porque
/// é a forma que a T88 vai comparar com a do `titanc`.
#[test]
fn t86_selfhost_parser_titan_parseia_hello_e_nucleo_sem_erro() {
    let (dir, titanself) = compila_selfhost("t86-parser-ok");

    // `hello.titan`: o menor programa do repositório, e o que até a T85
    // matava o lexer no `á` de "Olá, mundo!". A T86 fez `lex_string` copiar o
    // caractere multi-byte inteiro justamente porque este critério o nomeia.
    let hello = Command::new(&titanself)
        .arg("--arvore")
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("parseia examples/hello.titan");
    assert_never_panics(&hello);
    assert_eq!(
        hello.status.code(),
        Some(0),
        "hello.titan tem de parsear sem erro: {}{}",
        String::from_utf8_lossy(&hello.stdout),
        String::from_utf8_lossy(&hello.stderr)
    );
    let arvore_hello = String::from_utf8_lossy(&hello.stdout);
    assert_eq!(
        arvore_hello,
        "function main(args: {string}): integer\n  call print(...)\n  return 0\n"
    );

    // `nucleo.titan`: três funções, `if`, `while`, `for` numérico, chamadas,
    // concatenação e aritmética — o subconjunto que a T86 declara, inteiro.
    let nucleo = Command::new(&titanself)
        .arg("--arvore")
        .arg(examples_dir().join("nucleo.titan"))
        .output()
        .expect("parseia examples/nucleo.titan");
    assert_never_panics(&nucleo);
    assert_eq!(
        nucleo.status.code(),
        Some(0),
        "nucleo.titan tem de parsear sem erro: {}{}",
        String::from_utf8_lossy(&nucleo.stdout),
        String::from_utf8_lossy(&nucleo.stderr)
    );
    let arvore = String::from_utf8_lossy(&nucleo.stdout);

    // As três funções de topo, com parâmetros e retornos anotados.
    assert!(
        arvore.contains("function fatorial(n: integer): integer"),
        "faltou a assinatura de fatorial:\n{arvore}"
    );
    assert!(
        arvore.contains("function main(args: {string}): integer"),
        "o tipo composto do parâmetro tem de sair inteiro:\n{arvore}"
    );
    // A precedência resolvida na **forma** da árvore, não numa tabela: o
    // `resultado * i` sai parentizado porque é um `ExpBinop` filho.
    assert!(
        arvore.contains("assign resultado = (resultado * i)"),
        "faltou a atribuição com o binop:\n{arvore}"
    );
    // O `while` com a condição relacional, e o `for` numérico sem passo.
    assert!(
        arvore.contains("while (i <= n)"),
        "faltou o while:\n{arvore}"
    );
    assert!(
        arvore.contains("for j: ? = 2, n"),
        "faltou o for numérico sem passo (o `?` é o TipoAusente da T84):\n{arvore}"
    );
    // O corpo do `for` é filho dele, e não um irmão: sai indentado um nível
    // abaixo. É o campo `block` que a T86 acrescentou a `StatFor` na ast.
    assert!(
        arvore.contains("for j: ? = 2, n\n    local prox: integer = (a + b)"),
        "o corpo do for tem de ser filho do nó:\n{arvore}"
    );
    assert!(
        arvore.contains("local resultado: integer = 1"),
        "faltou o local com tipo anotado:\n{arvore}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Critério de aceite da T86, segunda metade: **erro claro (sem abortar)**
/// para `end` faltando.
///
/// As três coisas que "claro" quer dizer aqui, e que o teste separa: a
/// mensagem diz o que se esperava e o que veio, traz linha e coluna, e está
/// em português — a mesma convenção do compilador em Rust. E "sem abortar"
/// quer dizer que o processo termina com código 1 e a mensagem no stdout,
/// e não um panic nem um laço infinito: por isso o `assert_never_panics` e o
/// fato de o teste terminar.
#[test]
fn t86_selfhost_parser_titan_erra_claro_sem_abortar_com_end_faltando() {
    let (dir, titanself) = compila_selfhost("t86-parser-erro");
    let fontes = temp_dir("t86-parser-fontes");

    // O caso que o critério nomeia: o `if` fica sem `end`, então o `end` da
    // função é consumido por ele e o arquivo acaba antes do da função.
    let sem_end = write_source(
        &fontes,
        "sem_end.titan",
        "function fatorial(n: integer): integer\n\
         \x20   if n <= 1 then\n\
         \x20       return 1\n\
         \x20   return n * fatorial(n - 1)\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&sem_end)
        .output()
        .expect("parseia um fonte com 'end' faltando");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(1),
        "erro de sintaxe tem de sair com 1"
    );
    let msg = String::from_utf8_lossy(&saida.stdout);
    assert!(
        msg.contains("esperava 'end', encontrado fim do arquivo"),
        "a mensagem tem de dizer o que faltou e o que veio: {msg}"
    );
    assert!(
        msg.contains("erro de sintaxe (linha 6, coluna 1)"),
        "a mensagem tem de trazer linha e coluna: {msg}"
    );

    // "Sem abortar" também quer dizer que o parser **continua** e acha mais de
    // um erro. Um parser que parasse no primeiro imprimiria uma linha só.
    let varios = write_source(
        &fontes,
        "varios.titan",
        "function f(: integer\n\
         \x20   local = 3\n\
         \x20   return 1\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&varios)
        .output()
        .expect("parseia um fonte com vários erros");
    assert_never_panics(&saida);
    let msg = String::from_utf8_lossy(&saida.stdout);
    assert!(
        msg.lines().count() >= 2,
        "o parser tem de acumular erros, não parar no primeiro: {msg}"
    );
    assert!(
        msg.lines().all(|l| l.starts_with("erro de sintaxe (linha ")),
        "toda linha tem de ser um erro na convenção do compilador: {msg}"
    );

    // E lixo puro no topo termina — a recuperação consome o token que não
    // esperava, então o índice sempre anda e nenhum laço gira. Este é o teste
    // que falharia por timeout se a recuperação regredisse.
    let lixo = write_source(&fontes, "lixo.titan", "42 + 7\nend\n)\n");
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&lixo)
        .output()
        .expect("parseia lixo sem travar");
    assert_never_panics(&saida);
    assert_eq!(saida.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&saida.stdout).contains("esperava 'function'"),
        "esperava o erro de declaração de topo: {}",
        String::from_utf8_lossy(&saida.stdout)
    );

    // Um erro **não** vira cascata: o `record` com um campo sem tipo dá uma
    // linha, e não uma por token até o fim do arquivo.
    //
    // A propriedade que segura isso é `parse_tipo_base` **não** consumir um
    // token que fecha bloco quando não acha tipo nenhum: comer o `end` tiraria
    // de `parse_record` o terminador que ele espera, e o laço seguiria arquivo
    // adentro tratando `function`, `(`, `return` e `1` como nomes de campo.
    // Antes dessa guarda este fonte produzia 16 erros; o primeiro estava certo
    // e os 15 seguintes eram ruído sobre código correto.
    let cascata = write_source(
        &fontes,
        "cascata.titan",
        r#"record P
    x: integer
    y:
end

function f(): integer
    return 1
end
"#,
    );
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&cascata)
        .output()
        .expect("parseia um record com campo sem tipo");
    assert_never_panics(&saida);
    let msg = String::from_utf8_lossy(&saida.stdout);
    assert_eq!(
        msg.lines().count(),
        1,
        "um erro não pode virar cascata sobre o resto do arquivo:\n{msg}"
    );
    assert!(
        msg.contains("(linha 4, coluna 1): esperava um tipo, encontrado 'end'"),
        "esperava o erro no campo sem tipo: {msg}"
    );

    // Arquivo vazio é um programa válido de zero declarações, e não um erro.
    let vazio = write_source(&fontes, "vazio.titan", "");
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&vazio)
        .output()
        .expect("parseia um arquivo vazio");
    assert_never_panics(&saida);
    assert_eq!(saida.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&saida.stdout), "");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

/// A cascata de precedência é o que a T86 copia de `parser.rs:1102-1300`, e o
/// que a T88 vai comparar árvore contra árvore. Conferi-la pela **forma
/// reparentizada** é mais direto do que inspecionar o nó: `exp_para_texto`
/// (T84) imprime toda expressão totalmente parentizada, então a precedência
/// aparece na string.
///
/// Os casos escolhidos são os que separam uma cascata certa de uma errada:
/// multiplicativo antes de aditivo, relacional abaixo dos aritméticos, `and`
/// abaixo de relacional, `or` abaixo de `and`, unário acima de binário, `^` à
/// direita, e `..` achatado numa lista só (e não em nós aninhados).
#[test]
fn t86_selfhost_parser_titan_resolve_a_precedencia_na_forma_da_arvore() {
    let (dir, titanself) = compila_selfhost("t86-parser-precedencia");
    let fontes = temp_dir("t86-parser-prec-fontes");

    // Cada `local` vira uma linha `local x: ? = <forma>` na árvore impressa.
    let fonte = write_source(
        &fontes,
        "prec.titan",
        "function f(a: integer, b: integer, c: integer): integer\n\
         \x20   local m = a + b * c\n\
         \x20   local r = a + b < c\n\
         \x20   local l = a < b and c < a\n\
         \x20   local o = a < b or c < a and b < c\n\
         \x20   local u = -a + b\n\
         \x20   local n = not a < b\n\
         \x20   local p = a ^ b ^ c\n\
         \x20   local s = \"x\" .. a .. \"y\" .. b\n\
         \x20   local i = a + 1 == b\n\
         \x20   return 0\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&fonte)
        .output()
        .expect("parseia o fonte de precedência");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(0),
        "o fonte de precedência tem de parsear: {}{}",
        String::from_utf8_lossy(&saida.stdout),
        String::from_utf8_lossy(&saida.stderr)
    );
    let arvore = String::from_utf8_lossy(&saida.stdout);

    let forma = |nome: &str| -> String {
        arvore
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("local {nome}: ")))
            .unwrap_or_else(|| panic!("faltou o local '{nome}':\n{arvore}"))
            .split_once(" = ")
            .expect("a linha do local tem um '='")
            .1
            .to_string()
    };

    // `*` morde antes de `+`.
    assert_eq!(forma("m"), "(a + (b * c))");
    // Relacional é mais fraco que aritmético: o `+` agrupa primeiro.
    assert_eq!(forma("r"), "((a + b) < c)");
    // `and` é mais fraco que relacional.
    assert_eq!(forma("l"), "((a < b) and (c < a))");
    // `or` é mais fraco que `and`.
    assert_eq!(forma("o"), "((a < b) or ((c < a) and (b < c)))");
    // Unário morde mais forte que binário: é `(-a) + b`, não `-(a + b)`.
    assert_eq!(forma("u"), "((-a) + b)");
    // `not` fica **abaixo** do relacional na cascata, então `not a < b` é
    // `(not a) < b` — igual ao parser.rs, e igual ao Lua de que o Titan vem.
    assert_eq!(forma("n"), "((not a) < b)");
    // `^` é associativo à direita.
    assert_eq!(forma("p"), "(a ^ (b ^ c))");
    // `..` achata os quatro operandos num `ExpConcat` só (T84), e não em três
    // nós aninhados: a lista sai separada por " .. " num par de parênteses.
    assert_eq!(forma("s"), "(\"x\" .. a .. \"y\" .. b)");
    // Aritmético morde antes do relacional, dos dois lados.
    assert_eq!(forma("i"), "((a + 1) == b)");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

/// O parser lê `examples/lexer.titan` — as 282 linhas do lexer da Fase 4 —
/// **inteiro e sem um erro**.
///
/// É a medida mais honesta de cobertura que a T86 tem: não um fonte escrito
/// para o teste passar, mas o maior programa Titan do repositório, escrito
/// dois anos-tarefa antes deste parser existir, no estilo antigo (tag inteira,
/// constante-como-função, `record` de estado mutável, `for` indexado). Se o
/// subconjunto declarado no cabeçalho de `parser.titan` fosse menor do que
/// diz, este teste acusaria.
///
/// `examples/dados.titan` vai junto por exercitar o que o outro não tem:
/// `import`, chamada qualificada (`data.ler_csv`) e `record` de topo.
#[test]
fn t86_selfhost_parser_titan_le_o_lexer_da_fase_4_inteiro() {
    let (dir, titanself) = compila_selfhost("t86-parser-fase4");

    for exemplo in ["lexer.titan", "dados.titan"] {
        let saida = Command::new(&titanself)
            .arg("--arvore")
            .arg(examples_dir().join(exemplo))
            .output()
            .unwrap_or_else(|e| panic!("parseia examples/{exemplo}: {e}"));
        assert_never_panics(&saida);
        assert_eq!(
            saida.status.code(),
            Some(0),
            "examples/{exemplo} tem de parsear sem erro:\n{}",
            String::from_utf8_lossy(&saida.stdout)
        );
        // Sem isto, um parser que devolvesse zero declarações também passaria.
        let arvore = String::from_utf8_lossy(&saida.stdout);
        // Cada um traz sua âncora, porque o que interessa neles é diferente:
        // `lexer.titan` tem 25 declarações de topo, entre elas a
        // constante-como-função que o ADR 0020 cita como evidência — e vê-la
        // reconstruída a partir da árvore é a prova de que o parser leu o
        // arquivo, e não o engoliu. `dados.titan` tem uma função só, mas abre
        // com `import` e usa chamada qualificada.
        let esperado = if exemplo == "lexer.titan" {
            "function TK_NAME(): integer"
        } else {
            "import data"
        };
        assert!(
            arvore.contains(esperado),
            "esperava '{esperado}' na árvore de {exemplo}:\n{arvore}"
        );
        assert!(
            arvore.lines().count() > 10,
            "esperava a árvore de {exemplo}, veio:\n{arvore}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// O escopo que o cabeçalho de `parser.titan` declara é conferido pelos dois
/// lados: o que está dentro parseia (os testes acima), e o que está fora erra
/// — em vez de ser aceito por engano e virar uma árvore errada que só a T87
/// ou a T88 descobririam.
///
/// `enum` e `match` são o caso interessante: eles **existem** na linguagem
/// desde a T74-T77, e `selfhost/ast.titan` é feito deles. O que os deixa de
/// fora aqui é o lexer da T85, cuja lista de palavras-chave é cópia literal da
/// Fase 4 — então `enum` chega ao parser como um identificador qualquer, e a
/// linha vira uma declaração de variável de topo sem `=`. Ampliar a lista
/// exige mexer nos dois lexers no mesmo commit, ou o teste de equivalência da
/// T85 acusa; é por isso que a T86 herdou o limite em vez de contorná-lo.
#[test]
fn t86_o_que_esta_fora_do_subconjunto_da_t86_erra_em_vez_de_passar_batido() {
    let (dir, titanself) = compila_selfhost("t86-parser-escopo");

    // `selfhost/ast.titan` é quase todo `enum`, então é o fonte que prova o
    // limite sem precisar de um arquivo inventado.
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(selfhost_dir().join("ast.titan"))
        .output()
        .expect("parseia selfhost/ast.titan");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(1),
        "o `enum` está fora do subconjunto da T86 e tem de errar"
    );
    let msg = String::from_utf8_lossy(&saida.stdout);
    // O erro sai na linha do **primeiro** `enum` do arquivo, e não num ponto
    // aleatório adiante. A linha é procurada no fonte em vez de fixada aqui:
    // `ast.titan` é um arquivo vivo, e um comentário a mais no cabeçalho não
    // deve quebrar um teste que não é sobre comentários.
    let ast_fonte =
        std::fs::read_to_string(selfhost_dir().join("ast.titan")).expect("lê selfhost/ast.titan");
    let linha_do_enum = ast_fonte
        .lines()
        .position(|l| l.starts_with("enum "))
        .expect("selfhost/ast.titan tem ao menos um enum")
        + 1;
    let esperado = format!("erro de sintaxe (linha {linha_do_enum}, coluna 6): esperava '='");
    assert!(
        msg.starts_with(&esperado),
        "esperava '{esperado}', veio: {}",
        msg.lines().next().unwrap_or("")
    );

    // E o `float`, que o lexer da Fase 4 também não reconhece: `0.0` chega
    // como três tokens (`0`, `.`, `0`).
    let fontes = temp_dir("t86-parser-escopo-fontes");
    let com_float = write_source(
        &fontes,
        "float.titan",
        "function f(): float\n\x20   return 0.0\nend\n",
    );
    let saida = Command::new(&titanself)
        .arg("--arvore")
        .arg(&com_float)
        .output()
        .expect("parseia um fonte com float");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(1),
        "o float está fora do subconjunto do lexer da Fase 4, herdado pela T86"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

/// O estilo da Fase 5 no parser, como a T85 fixou para o lexer: a forma
/// `(ts, i) -> (i', nó)` em vez de um record de estado mutável, o `for`-in, e
/// o `match` sobre os tipos soma da ast.
///
/// E a contrapartida que a T84 pediu explicitamente: a ast (T84) e o parser
/// (T86) são os dois lados do contraste com `examples/lexer.titan`, que
/// continua intocado.
#[test]
fn t86_selfhost_parser_titan_usa_o_idioma_da_fase_5() {
    let parser = std::fs::read_to_string(selfhost_dir().join("parser.titan"))
        .expect("lê selfhost/parser.titan");

    // Retornos múltiplos (T65-T67): a descida devolve o índice seguinte junto
    // com o nó, em vez de escrever num record de estado por efeito colateral.
    assert!(
        parser.contains("): integer, ast.Exp"),
        "a descida devolve o índice seguinte junto com o nó"
    );
    assert!(
        parser.contains("): integer, ast.Stat"),
        "o mesmo para os comandos"
    );
    // `match` sobre o tipo soma da ast, que é o que a fase comprou.
    assert!(
        parser.contains("match e with"),
        "o parser casa sobre os tipos soma da ast"
    );
    // O `for`-in (T71) aparece onde há lista a percorrer — no driver, que
    // imprime os erros e as declarações de topo. O parser em si não tem
    // nenhum, e isso é o esperado, não um descuido: a descida recursiva anda
    // no índice `i` da lista de tokens, e percorrer essa lista com `for`-in
    // seria escrever um laço que não existe. Quem tem lista para percorrer é
    // `ast.titan`, que já usa `for`-in em toda a impressão da árvore.
    let main_titan = std::fs::read_to_string(selfhost_dir().join("main.titan"))
        .expect("lê selfhost/main.titan");
    assert!(
        main_titan.contains("for e in erros do"),
        "o driver percorre os erros com for-in"
    );
    let ast_titan =
        std::fs::read_to_string(selfhost_dir().join("ast.titan")).expect("lê selfhost/ast.titan");
    assert!(
        ast_titan.contains("for d in ds do"),
        "a impressão da árvore percorre as listas com for-in"
    );
    // E o estado da descida é um `integer` que entra e sai, não um record
    // mutável passado por parâmetro — o contorno que a Fase 4 era obrigada a
    // usar (`record Estado` + efeito colateral) e que os retornos múltiplos
    // tornaram desnecessário.
    assert!(
        !parser.contains("record Pos"),
        "a posição da descida é um integer, não um record de estado"
    );
    // Nada de constante-como-função do estilo da Fase 4, nas linhas de código.
    assert!(
        !parser
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .any(|l| l.contains("): integer return")),
        "não pode sobrar constante-como-função do estilo da Fase 4"
    );

    // O registro histórico segue intocado — a outra metade da comparação, que
    // os testes da T84/T85 também guardam.
    let antigo = std::fs::read_to_string(examples_dir().join("lexer.titan"))
        .expect("lê examples/lexer.titan");
    assert!(
        antigo.contains("function TK_NAME(): integer return 1 end"),
        "examples/lexer.titan é o registro da Fase 4 e não pode ser 'consertado'"
    );
}

/// Critério de aceite da T87, primeira metade: `selfhost/checker.titan` —
/// a análise semântica em Titan — **aceita** `examples/nucleo.titan`.
///
/// O fonte que a tarefa nomeia, e mais dois que valem tanto quanto: o
/// `hello.titan` (que a T86 fez o lexer ler por causa do `á`) e
/// `examples/lexer.titan`, o lexer da Fase 4 inteiro — 282 linhas com
/// record, array, `while`, `if` encadeado, chamadas e concatenação, que é o
/// maior programa do repositório dentro do subconjunto do parser da T86.
/// Aceitar os três é o que separa um checker de uma função que devolve
/// "ok".
#[test]
fn t87_selfhost_checker_titan_aceita_os_fontes_do_subconjunto() {
    let (dir, titanself) = compila_selfhost("t87-checker-ok");

    for nome in ["nucleo.titan", "hello.titan", "lexer.titan"] {
        let caminho = examples_dir().join(nome);
        let saida = Command::new(&titanself)
            .arg("--checar")
            .arg(&caminho)
            .output()
            .expect("checa um dos examples");
        assert_never_panics(&saida);
        assert_eq!(
            saida.status.code(),
            Some(0),
            "{nome} tem de passar na análise semântica: {}{}",
            String::from_utf8_lossy(&saida.stdout),
            String::from_utf8_lossy(&saida.stderr)
        );
        // A saída é a confirmação, e não silêncio: um checker que não
        // rodasse também sairia com 0.
        let msg = String::from_utf8_lossy(&saida.stdout);
        assert!(
            msg.starts_with("ok: "),
            "a saída tem de confirmar o arquivo checado: {msg}"
        );
    }

    // O mesmo veredito do `titanc` sobre os mesmos fontes — o oráculo da T88
    // em miniatura, aqui só no desfecho (aceita/rejeita), e lá na forma da
    // árvore e no conjunto de erros.
    for nome in ["nucleo.titan", "hello.titan", "lexer.titan"] {
        let out_dir = temp_dir(&format!("t87-oraculo-{nome}"));
        let saida = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(examples_dir().join(nome))
            .output()
            .expect("invoca titanc");
        assert!(
            saida.status.success(),
            "o titanc também tem de aceitar {nome}, senão o teste acima não prova nada: {}",
            String::from_utf8_lossy(&saida.stderr)
        );
        let _ = std::fs::remove_dir_all(&out_dir);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Critério de aceite da T87, segunda metade: **rejeita** um programa com
/// erro de tipo, **com mensagem e posição**.
///
/// As três coisas que o critério pede, separadas: a mensagem diz o que se
/// esperava e o que veio, traz linha e coluna, e está em português — a mesma
/// convenção do compilador em Rust, palavra por palavra, porque é o que a
/// T88 vai comparar. E "rejeita" quer dizer código 1 com as mensagens no
/// stdout, não um panic: daí o `assert_never_panics`.
#[test]
fn t87_selfhost_checker_titan_rejeita_erro_de_tipo_com_mensagem_e_posicao() {
    let (dir, titanself) = compila_selfhost("t87-checker-erro");
    let fontes = temp_dir("t87-checker-fontes");

    let fonte = write_source(
        &fontes,
        "erros.titan",
        "function soma(a: integer, b: integer): integer\n\
         \x20   return a + b\n\
         end\n\
         \n\
         function main(args: {string}): integer\n\
         \x20   local x: integer = \"texto\"\n\
         \x20   print(soma(1))\n\
         \x20   print(soma(\"a\", 2))\n\
         \x20   if 1 then\n\
         \x20       return 0\n\
         \x20   end\n\
         \x20   nao_existe(3)\n\
         \x20   return \"nada\"\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--checar")
        .arg(&fonte)
        .output()
        .expect("checa um fonte com erros de tipo");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(1),
        "erro de tipo tem de sair com 1"
    );
    let msg = String::from_utf8_lossy(&saida.stdout);

    // Uma linha por erro, todas na convenção do compilador em Rust.
    for (trecho, o_que_prova) in [
        (
            "erro de tipo (linha 6, coluna 11): tipos incompatíveis na declaração de 'x': esperado integer, encontrado string.",
            "a declaração com tipo anotado",
        ),
        (
            "erro de tipo (linha 7, coluna 15): 'soma' espera 2 argumento(s), mas recebeu 1.",
            "a aridade da chamada",
        ),
        (
            "erro de tipo (linha 8, coluna 16): argumento incompatível em chamada de 'soma': esperado integer, encontrado string.",
            "o tipo do argumento, na coluna do argumento culpado",
        ),
        (
            "erro de tipo (linha 9, coluna 8): a condição do `if` precisa ser boolean, encontrado integer.",
            "a ausência de truthy/falsy (decisão 7 da Fase 1)",
        ),
        (
            "erro de tipo (linha 12, coluna 15): função 'nao_existe' não foi declarada.",
            "o nome de função que ninguém declarou",
        ),
        (
            "erro de tipo (linha 13, coluna 12): retorno incompatível: esperado integer, encontrado string.",
            "o tipo do `return` contra a assinatura",
        ),
    ] {
        assert!(
            msg.contains(trecho),
            "faltou {o_que_prova}:\n{msg}"
        );
    }

    // "Sem abortar" também quer dizer que o checker **continua** e acha mais
    // de um erro. Um checker que parasse no primeiro imprimiria uma linha só.
    assert!(
        msg.lines().count() >= 6,
        "o checker acumula os erros em vez de parar no primeiro:\n{msg}"
    );

    // E o veredito bate com o do `titanc` sobre o mesmo fonte: as mensagens
    // conferidas acima são as dele, palavra por palavra. É o que a T88 vai
    // automatizar para o conjunto inteiro.
    let out_dir = temp_dir("t87-oraculo-erros");
    let oraculo = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc sobre o fonte com erros");
    assert!(
        !oraculo.status.success(),
        "o titanc também tem de rejeitar o fonte"
    );
    let do_titanc = String::from_utf8_lossy(&oraculo.stderr);
    for linha in msg.lines() {
        assert!(
            do_titanc.contains(linha),
            "esta mensagem do checker em Titan não aparece na do titanc:\n  {linha}\n\
             saída do titanc:\n{do_titanc}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O que a T87 confere **além** do critério de aceite, e que um checker do
/// núcleo tem de ter: escopo de bloco, operadores por grupo de regra,
/// compostos e `break`.
///
/// Um teste só com vários fontes, e não um por regra: cada caso custa uma
/// execução do `titanself` já compilado (barato), mas compilar o projeto
/// `selfhost/` custa ~1 min (caro) — a disciplina de custo que o risco 4 da
/// fase nomeia.
#[test]
fn t87_selfhost_checker_titan_cobre_as_regras_do_nucleo() {
    let (dir, titanself) = compila_selfhost("t87-checker-nucleo");
    let fontes = temp_dir("t87-checker-nucleo-fontes");

    // Cada caso: o corpo de `main`, o trecho que a mensagem tem de conter, e
    // o que ele prova. `""` como trecho quer dizer "isto tem de passar".
    let casos: &[(&str, &str, &str)] = &[
        // --- escopo -------------------------------------------------------
        (
            "\x20   if true then\n\x20       local y: integer = 1\n\x20   end\n\x20   print(\"\" .. y)\n\x20   return 0\n",
            "'y' não foi declarado.",
            "o `local` de dentro do bloco morre quando ele fecha",
        ),
        (
            "\x20   local y: integer = 1\n\x20   if true then\n\x20       local y: string = \"s\"\n\x20       print(y)\n\x20   end\n\x20   return y\n",
            "",
            "sombrear um nome de fora é legítimo, e o de fora volta a valer",
        ),
        (
            "\x20   for i = 1, 3 do\n\x20       print(\"\" .. i)\n\x20   end\n\x20   return i\n",
            "'i' não foi declarado.",
            "a variável de controle do `for` vive só no corpo",
        ),
        // --- operadores ---------------------------------------------------
        (
            "\x20   local b: boolean = true and 1\n\x20   return 0\n",
            "operando de `and` precisa ser boolean, encontrado integer.",
            "`and`/`or` são boolean estrito (decisão 7 da Fase 1)",
        ),
        (
            "\x20   local s: string = \"a\" .. true\n\x20   return 0\n",
            "operando de `..` precisa ser string, integer, float, decimal, data ou data_hora, encontrado boolean.",
            "`..` coage número, mas não boolean (decisão 4 da Fase 1)",
        ),
        (
            "\x20   local n: integer = #true\n\x20   return 0\n",
            "`#` espera um array, string ou map, encontrado boolean.",
            "`#` vale sobre array, string e map",
        ),
        (
            // Sem `float` literal: `1.0` chega ao parser como três tokens,
            // porque o lexer da Fase 4 (e o da T85, que o espelha) não lexa
            // float. É limite do lexer, herdado, não do checker.
            "\x20   local n: integer = 1 + 2\n\x20   local m: integer = n * 3 - 1\n\x20   return m\n",
            "",
            "a aritmética de integer com integer dá integer",
        ),
        // --- compostos ----------------------------------------------------
        (
            "\x20   local v: {integer} = {1, \"dois\"}\n\x20   return 0\n",
            "elemento do array incompatível: esperado integer, encontrado string.",
            "o literal de array é tipado pelo elemento declarado",
        ),
        (
            "\x20   local v: {integer} = {1}\n\x20   return v[\"a\"]\n",
            "índice incompatível: esperado integer, encontrado string.",
            "o índice de um array é integer",
        ),
        (
            "\x20   local s: string = \"abc\"\n\x20   return s[1]\n",
            "não é possível indexar uma string com `[]` nesta fase.",
            "string não se indexa com `[]` — quem quer o byte usa `texto.byte`",
        ),
        // --- topo ---------------------------------------------------------
        (
            // Os `import` são resolvidos contra as capabilities do
            // compilador, que é a única fonte de módulo que um checker de
            // um arquivo só conhece — o `titanc` sem `--manifesto` recusa
            // com esta mesma mensagem.
            "\x20   return 0\n",
            "",
            "um `main` mínimo passa",
        ),
        // --- a fronteira com o parser -------------------------------------
        (
            // O parser da T86 aceita `local x: T` sem inicializador de
            // propósito ("o checker decide se aceita"). O `titanc` o recusa
            // na sintaxe; o veredito tem de ser o mesmo, senão o pipeline
            // auto-hospedado aceita o que o compilador em Rust rejeita.
            "\x20   local x: integer\n\x20   return 0\n",
            "precisa de um valor inicial",
            "toda declaração em Titan inicializa",
        ),
        // --- laços --------------------------------------------------------
        (
            "\x20   break\n\x20   return 0\n",
            "`break` fora de um laço (`while`/`for`).",
            "`break` precisa de um laço em volta",
        ),
        (
            "\x20   while true do\n\x20       break\n\x20   end\n\x20   return 0\n",
            "",
            "e dentro de um `while` ele passa",
        ),
    ];

    for (i, (corpo, trecho, o_que_prova)) in casos.iter().enumerate() {
        let fonte = write_source(
            &fontes,
            &format!("caso{i}.titan"),
            &format!("function main(args: {{string}}): integer\n{corpo}end\n"),
        );
        let saida = Command::new(&titanself)
            .arg("--checar")
            .arg(&fonte)
            .output()
            .expect("checa um caso do núcleo");
        assert_never_panics(&saida);
        let msg = String::from_utf8_lossy(&saida.stdout);
        if trecho.is_empty() {
            assert_eq!(
                saida.status.code(),
                Some(0),
                "este caso tem de passar ({o_que_prova}):\n{msg}"
            );
        } else {
            assert_eq!(
                saida.status.code(),
                Some(1),
                "este caso tem de ser recusado ({o_que_prova}):\n{msg}"
            );
            assert!(
                msg.contains(trecho),
                "faltou a mensagem de {o_que_prova}:\n{msg}"
            );
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

/// O `import` resolvido contra as capabilities do compilador — a única
/// fonte de módulo que um checker de **um arquivo** conhece.
///
/// O `titanc` resolve contra duas (capabilities e o `[modulos]` de um
/// `titan.toml`), mas só quando recebe `--manifesto`; sobre um fonte solto
/// ele dá exatamente esta mensagem, e é com esse modo que o `--checar` se
/// compara.
#[test]
fn t87_selfhost_checker_titan_resolve_import_contra_as_capabilities() {
    let (dir, titanself) = compila_selfhost("t87-checker-import");
    let fontes = temp_dir("t87-checker-import-fontes");

    let bom = write_source(
        &fontes,
        "bom.titan",
        "import texto\n\
         function main(args: {string}): integer\n\
         \x20   return texto.tamanho(\"abc\")\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--checar")
        .arg(&bom)
        .output()
        .expect("checa um fonte com import de capability");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(0),
        "`import texto` é uma capability e tem de passar: {}",
        String::from_utf8_lossy(&saida.stdout)
    );

    let ruim = write_source(
        &fontes,
        "ruim.titan",
        "import naoexiste\n\
         function main(args: {string}): integer\n\
         \x20   return 0\n\
         end\n",
    );
    let saida = Command::new(&titanself)
        .arg("--checar")
        .arg(&ruim)
        .output()
        .expect("checa um fonte com import inexistente");
    assert_never_panics(&saida);
    assert_eq!(saida.status.code(), Some(1));
    let msg = String::from_utf8_lossy(&saida.stdout);
    assert!(
        msg.contains(
            "erro de tipo (linha 1, coluna 1): capability 'naoexiste' não existe; \
             disponíveis: data, texto, io, tempo, decimal, json, web, sessao, senha, token, limite, arquivos, email, cache, idioma, formata, oidc."
        ),
        "a mensagem tem de listar as capabilities, como a do titanc:\n{msg}"
    );

    // E é a mesma do `titanc` sobre o mesmo fonte, palavra por palavra.
    let out_dir = temp_dir("t87-import-oraculo");
    let oraculo = Command::new(titanc_bin())
        .arg("--emit-rust")
        .arg("--out")
        .arg(&out_dir)
        .arg(&ruim)
        .output()
        .expect("invoca titanc");
    let do_titanc = String::from_utf8_lossy(&oraculo.stderr);
    for linha in msg.lines() {
        assert!(
            do_titanc.contains(linha),
            "esta mensagem não aparece na do titanc:\n  {linha}\n{do_titanc}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// O escopo da T87 declarado no cabeçalho do arquivo, como o risco 5 da fase
/// pede — e conferido, e não só escrito.
///
/// O `selfhost/checker.titan` cobre **o subconjunto que o parser da T86
/// aceita**, e não as 4498 linhas do `checker.rs`. O PRD manda registrar isso
/// no cabeçalho do arquivo e no ADR 0027 (que a T92 escreve), "para não
/// repetir a ambiguidade que o ADR 0020 teve de esclarecer depois". Este
/// teste é o que impede a nota de sumir numa reescrita.
#[test]
fn t87_selfhost_checker_titan_declara_o_subconjunto_que_cobre() {
    let checker = std::fs::read_to_string(selfhost_dir().join("checker.titan"))
        .expect("lê selfhost/checker.titan");

    assert!(
        checker.contains("ESCOPO:"),
        "o cabeçalho tem de declarar o escopo, como os outros módulos do selfhost"
    );
    assert!(
        checker.contains("4498 linhas"),
        "e nomear explicitamente o que ele **não** é (risco 5 da fase)"
    );

    // O idioma da Fase 5, como a T85 e a T86 fixaram para os seus: `enum` e
    // `match` de verdade, e nada de constante-como-função.
    assert!(
        checker.contains("enum T\n"),
        "o tipo semântico é um `enum`, não uma tag inteira"
    );
    assert!(
        checker.contains("match t with"),
        "e é lido com `match`, com a exaustividade conferida pelo compilador"
    );
    assert!(
        !checker
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .any(|l| l.contains("): integer return")),
        "não pode sobrar constante-como-função do estilo da Fase 4"
    );

    // O manifesto declara o módulo — sem isso o grafo não o compila.
    let manifesto = std::fs::read_to_string(selfhost_dir().join("titan.toml"))
        .expect("lê selfhost/titan.toml");
    assert!(
        manifesto.contains("checker = \"checker.titan\""),
        "o checker tem de estar no [modulos] do manifesto"
    );
}

/// As três posições que a T87 encontrou desalinhadas no parser da T86, e que
/// ela corrigiu **na produção** — o nó da árvore —, e não em quem as consome.
///
/// Nenhuma delas aparecia na árvore impressa, que não mostra `Loc`; o que as
/// revelou foi o erro de tipo saindo numa coluna diferente da do mesmo erro
/// no `titanc`. Como a T88 vai comparar a forma das duas árvores, uma
/// divergência de posição é uma divergência de teste — e este teste é o que
/// impede as três de voltarem.
///
/// As três, e a linha do `parser.rs` que fixa cada uma:
///
/// | nó | posição | `parser.rs` |
/// |---|---|---|
/// | `TopLevelFunc` | o **nome**, não o `function` | `:351` |
/// | `VarDot` | o **nome do campo**, não o `.` | `:1473` |
/// | `TopLevelVar` | o **`local`**, não o nome | `:382` |
#[test]
fn t87_as_posicoes_dos_nos_batem_com_as_do_parser_em_rust() {
    let (dir, titanself) = compila_selfhost("t87-posicoes");
    let fontes = temp_dir("t87-posicoes-fontes");

    // Cada caso é um fonte cujo **erro de tipo** cai sobre o nó em questão,
    // porque é assim que a posição fica observável hoje.
    let casos: &[(&str, &str, &str, &str)] = &[
        (
            "func.titan",
            // `main` com a assinatura errada: o erro sai no nó `TopLevelFunc`.
            "function main(args: {string}): boolean\n\x20   return true\nend\n",
            "erro de tipo (linha 1, coluna 10):",
            "a posição de `TopLevelFunc` é a do nome, não a do `function`",
        ),
        (
            "campo.titan",
            // `p.z` com `z` inexistente: o erro sai no nó `VarDot`.
            "record P\n\x20   x: integer\nend\n\
             function main(args: {string}): integer\n\
             \x20   local p: P = {x = 1}\n\
             \x20   return p.z\n\
             end\n",
            "erro de tipo (linha 6, coluna 14):",
            "a posição de `VarDot` é a do nome do campo, não a do `.`",
        ),
        (
            "var.titan",
            // Variável de topo: o checker auto-hospedado a recusa, e o erro
            // sai no nó `TopLevelVar`. O `titanc` a aceita desde a T126
            // (variáveis de módulo), e por isso não serve mais de oráculo
            // para este caso: abaixo, ele só confere que compila.
            "function main(args: {string}): integer\n\x20   return 0\nend\n\
             local g: integer = 1\n",
            "erro de tipo (linha 4, coluna 1):",
            "a posição de `TopLevelVar` é a do `local`, não a do nome",
        ),
    ];

    for (nome, fonte_txt, prefixo, o_que_prova) in casos {
        let fonte = write_source(&fontes, nome, fonte_txt);

        let saida = Command::new(&titanself)
            .arg("--checar")
            .arg(&fonte)
            .output()
            .expect("checa o fonte");
        assert_never_panics(&saida);
        let msg = String::from_utf8_lossy(&saida.stdout);
        assert!(
            msg.contains(prefixo),
            "{o_que_prova}:\n{msg}"
        );

        // E a mesma posição que o `titanc` dá — que é o ponto: as duas
        // árvores têm de concordar, e é a árvore em Rust que define o certo.
        let out_dir = temp_dir(&format!("t87-posicoes-oraculo-{nome}"));
        let oraculo = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--out")
            .arg(&out_dir)
            .arg(&fonte)
            .output()
            .expect("invoca titanc");
        let do_titanc = String::from_utf8_lossy(&oraculo.stderr);
        if *nome == "var.titan" {
            assert!(oraculo.status.success(), "variável de módulo compila (T126): {do_titanc}");
        } else {
            assert!(
                do_titanc.contains(prefixo),
                "o titanc tem de dar a mesma posição, senão o teste fixa a coisa errada:\n{do_titanc}"
            );
        }
        let _ = std::fs::remove_dir_all(&out_dir);
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

// =====================================================================
// T88 — o oráculo
//
// O que segue é o formatador que traduz a AST do `titanc` (usado como
// **lib**, ADR 0018) para exatamente o texto que `selfhost/ast.titan`
// imprime. Ele existe por uma razão só: sem um texto comum, "as duas
// árvores concordam" não é uma asserção, é uma opinião.
//
// Por que um formatador em Rust e não uma flag `--arvore` no `titanc`: a
// flag seria superfície de CLI nova que nenhuma outra tarefa pediu, e
// carregaria para sempre o formato de impressão de um módulo do
// `selfhost/` dentro do compilador. Aqui ele mora no teste, que é quem
// tem interesse nele.
//
// **A regra de ouro deste bloco**: ele espelha `selfhost/ast.titan`, e a
// referência é aquele arquivo. Divergência entre os dois é um bug daqui
// até prova em contrário — o formato é o que o Titan escreve, e este
// código é quem o persegue.
// =====================================================================

use titanc::ast::{Decl, Exp, Program, Stat, TopLevel, Type as TipoAst, Var};
use titanc::lexer::{Token, TokenKind};

/// Uma linha de token no formato de `lexer.token_para_texto`:
/// `CLASSE 'lexeme' linha:coluna`.
///
/// A classe é a do lexer da **Fase 4**, que o da Fase 5 herdou intacta
/// (`selfhost/lexer.titan`, `nome_kind`): cinco classes grossas onde o
/// `TokenKind` do Rust tem oitenta variantes. Não é perda de informação
/// para o que se compara aqui — o lexeme distingue `+` de `-` dentro de
/// `SIMBOLO`, e `function` de `local` dentro de `PALAVRA_CHAVE`.
fn token_para_texto_do_rust(t: &Token) -> String {
    let (classe, lexeme) = classe_e_lexeme(&t.kind);
    format!("{classe} '{lexeme}' {}:{}", t.loc.line, t.loc.col)
}

/// A classe e o lexeme de um `TokenKind` do `titanc`, na convenção do
/// lexer em Titan.
///
/// As palavras-chave que o lexer da Fase 5 **não** conhece (`enum`,
/// `match`, `with`, `in`, `repeat`, `until`, `continue`, `foreign`) saem
/// como `NOME`, que é o que o lexer em Titan produz para elas —
/// `eh_palavra_chave` (`selfhost/lexer.titan:207`) copia a lista da Fase
/// 4 de propósito, e o comentário de lá explica por quê. O mesmo vale
/// para os símbolos da T59 (`? & | << >> //`), que o lexer em Titan não
/// lexa: aqui eles saem como `SIMBOLO` com o texto que têm, e um fonte
/// que os use simplesmente não é comparável — por isso o oráculo roda
/// sobre o subconjunto, e `oraculo_recusa_fonte_fora_do_subconjunto` o
/// diz em voz alta em vez de deixar passar uma comparação silenciosa.
fn classe_e_lexeme(k: &TokenKind) -> (&'static str, String) {
    match k {
        TokenKind::Eof => ("EOF", String::new()),
        TokenKind::Name(n) => ("NOME", n.clone()),
        TokenKind::Integer(v) => ("INTEIRO", v.to_string()),
        // O lexer em Titan não tem float: `1.5` sai como `INTEIRO '1'`,
        // `SIMBOLO '.'`, `INTEIRO '5'`. Um fonte com float está fora do
        // subconjunto comparável, e a guarda o recusa antes daqui.
        TokenKind::Float(v, _) => ("INTEIRO", v.to_string()),
        TokenKind::String(s) => ("STRING", s.clone()),

        TokenKind::Function => ("PALAVRA_CHAVE", "function".into()),
        TokenKind::Local => ("PALAVRA_CHAVE", "local".into()),
        TokenKind::Return => ("PALAVRA_CHAVE", "return".into()),
        TokenKind::End => ("PALAVRA_CHAVE", "end".into()),
        TokenKind::True => ("PALAVRA_CHAVE", "true".into()),
        TokenKind::False => ("PALAVRA_CHAVE", "false".into()),
        TokenKind::Nil => ("PALAVRA_CHAVE", "nil".into()),
        TokenKind::And => ("PALAVRA_CHAVE", "and".into()),
        TokenKind::Or => ("PALAVRA_CHAVE", "or".into()),
        TokenKind::Not => ("PALAVRA_CHAVE", "not".into()),
        TokenKind::If => ("PALAVRA_CHAVE", "if".into()),
        TokenKind::Then => ("PALAVRA_CHAVE", "then".into()),
        TokenKind::Elseif => ("PALAVRA_CHAVE", "elseif".into()),
        TokenKind::Else => ("PALAVRA_CHAVE", "else".into()),
        TokenKind::While => ("PALAVRA_CHAVE", "while".into()),
        TokenKind::Do => ("PALAVRA_CHAVE", "do".into()),
        TokenKind::For => ("PALAVRA_CHAVE", "for".into()),
        TokenKind::KwBoolean => ("PALAVRA_CHAVE", "boolean".into()),
        TokenKind::KwInteger => ("PALAVRA_CHAVE", "integer".into()),
        TokenKind::KwFloat => ("PALAVRA_CHAVE", "float".into()),
        TokenKind::KwString => ("PALAVRA_CHAVE", "string".into()),
        TokenKind::KwValue => ("PALAVRA_CHAVE", "value".into()),
        TokenKind::KwRecord => ("PALAVRA_CHAVE", "record".into()),
        TokenKind::KwAs => ("PALAVRA_CHAVE", "as".into()),
        TokenKind::KwImport => ("PALAVRA_CHAVE", "import".into()),
        TokenKind::KwBreak => ("PALAVRA_CHAVE", "break".into()),

        // As palavras-chave que só a Fase 5 acrescentou ao `titanc`: para
        // o lexer em Titan elas ainda são identificadores.
        TokenKind::KwEnum => ("NOME", "enum".into()),
        TokenKind::KwMatch => ("NOME", "match".into()),
        TokenKind::KwWith => ("NOME", "with".into()),
        TokenKind::KwContinue => ("NOME", "continue".into()),
        TokenKind::KwRepeat => ("NOME", "repeat".into()),
        TokenKind::KwUntil => ("NOME", "until".into()),
        TokenKind::KwIn => ("NOME", "in".into()),
        TokenKind::KwForeign => ("NOME", "foreign".into()),

        TokenKind::LParen => ("SIMBOLO", "(".into()),
        TokenKind::RParen => ("SIMBOLO", ")".into()),
        TokenKind::LCurly => ("SIMBOLO", "{".into()),
        TokenKind::RCurly => ("SIMBOLO", "}".into()),
        TokenKind::LBracket => ("SIMBOLO", "[".into()),
        TokenKind::RBracket => ("SIMBOLO", "]".into()),
        TokenKind::Comma => ("SIMBOLO", ",".into()),
        TokenKind::Colon => ("SIMBOLO", ":".into()),
        TokenKind::Semicolon => ("SIMBOLO", ";".into()),
        TokenKind::Dot => ("SIMBOLO", ".".into()),
        TokenKind::Concat => ("SIMBOLO", "..".into()),
        TokenKind::Assign => ("SIMBOLO", "=".into()),
        TokenKind::Hash => ("SIMBOLO", "#".into()),
        TokenKind::Plus => ("SIMBOLO", "+".into()),
        TokenKind::Minus => ("SIMBOLO", "-".into()),
        TokenKind::Star => ("SIMBOLO", "*".into()),
        TokenKind::Slash => ("SIMBOLO", "/".into()),
        TokenKind::Percent => ("SIMBOLO", "%".into()),
        TokenKind::Caret => ("SIMBOLO", "^".into()),
        TokenKind::Eq => ("SIMBOLO", "==".into()),
        TokenKind::Ne => ("SIMBOLO", "~=".into()),
        TokenKind::Lt => ("SIMBOLO", "<".into()),
        TokenKind::Gt => ("SIMBOLO", ">".into()),
        TokenKind::Le => ("SIMBOLO", "<=".into()),
        TokenKind::Ge => ("SIMBOLO", ">=".into()),
        TokenKind::Question => ("SIMBOLO", "?".into()),
        TokenKind::Amp => ("SIMBOLO", "&".into()),
        TokenKind::Pipe => ("SIMBOLO", "|".into()),
        TokenKind::Tilde => ("SIMBOLO", "~".into()),
        TokenKind::Shl => ("SIMBOLO", "<<".into()),
        TokenKind::Shr => ("SIMBOLO", ">>".into()),
        TokenKind::DoubleSlash => ("SIMBOLO", "//".into()),
    }
}

/// Se o fonte está no subconjunto que os dois pipelines compartilham.
///
/// Devolve o motivo da recusa, ou `None` se ele é comparável. O ponto não
/// é a lista: é que **o oráculo nunca compara duas saídas sem antes saber
/// que a comparação faz sentido**. Sem esta guarda, um fonte com `enum`
/// produziria árvores diferentes por construção, e o teste ou falharia
/// sem informar nada ou (pior) seria afrouxado até passar.
fn fora_do_subconjunto(tokens: &[Token]) -> Option<String> {
    for t in tokens {
        let motivo = match &t.kind {
            TokenKind::Float(..) => "float (o lexer em Titan não lexa `1.5`)",
            TokenKind::KwEnum | TokenKind::KwMatch | TokenKind::KwWith => {
                "`enum`/`match` (fora do subconjunto do parser da T86)"
            }
            TokenKind::KwContinue => "`continue`",
            TokenKind::KwRepeat | TokenKind::KwUntil => "`repeat`/`until`",
            TokenKind::KwIn => "`for`-in (o lexer em Titan lê `in` como nome)",
            TokenKind::KwForeign => "`foreign function`",
            TokenKind::Question
            | TokenKind::Amp
            | TokenKind::Pipe
            | TokenKind::Shl
            | TokenKind::Shr
            | TokenKind::DoubleSlash => "símbolo da T59 que o lexer em Titan não lexa",
            _ => continue,
        };
        return Some(format!(
            "{motivo}, na linha {} coluna {}",
            t.loc.line, t.loc.col
        ));
    }
    None
}

// ---- A árvore, no formato de `selfhost/ast.titan` ---------------------

fn recuo(n: usize) -> String {
    "  ".repeat(n)
}

/// `ast.tipo_para_texto`. `None` é `TipoAusente`, que sai como `?`.
fn tipo_para_texto(t: Option<&TipoAst>) -> String {
    let Some(t) = t else {
        return "?".to_string();
    };
    match t {
        TipoAst::TypeNil { .. } => "nil".into(),
        TipoAst::TypeBoolean { .. } => "boolean".into(),
        TipoAst::TypeInteger { .. } => "integer".into(),
        TipoAst::TypeFloat { .. } => "float".into(),
        TipoAst::TypeString { .. } => "string".into(),
        TipoAst::TypeValue { .. } => "value".into(),
        TipoAst::TypeQualName { module, name, .. } => format!("{module}.{name}"),
        TipoAst::TypeName { name, .. } => name.clone(),
        TipoAst::TypeArray { subtype, .. } => format!("{{{}}}", tipo_para_texto(Some(subtype))),
        TipoAst::TypeMap {
            keystype,
            valuestype,
            ..
        } => format!(
            "{{{}: {}}}",
            tipo_para_texto(Some(keystype)),
            tipo_para_texto(Some(valuestype))
        ),
        TipoAst::TypeFunction { .. } => "function(...)".into(),
        TipoAst::TypeOption { basetype, .. } => {
            format!("{}?", tipo_para_texto(Some(basetype)))
        }
        // Só a expansão do `modelo` (T148) escreve este tipo.
        TipoAst::TypeRelacao { basetype, .. } => tipo_para_texto(Some(basetype)),
    }
}

/// `ast.decl_para_texto`.
fn decl_para_texto(d: &Decl) -> String {
    format!("{}: {}", d.name, tipo_para_texto(d.r#type.as_ref()))
}

fn juntar<T>(itens: &[T], f: impl Fn(&T) -> String) -> String {
    itens.iter().map(f).collect::<Vec<_>>().join(", ")
}

/// `ast.var_para_texto`.
fn var_para_texto(v: &Var) -> String {
    match v {
        Var::VarName { name, .. } => name.clone(),
        Var::VarBracket { exp1, exp2, .. } => {
            format!("{}[{}]", exp_para_texto(exp1), exp_para_texto(exp2))
        }
        Var::VarDot { exp, name, .. } => format!("{}.{}", exp_para_texto(exp), name),
    }
}

/// `ast.exp_para_texto` — a expressão totalmente parentizada.
fn exp_para_texto(e: &Exp) -> String {
    match e {
        Exp::ExpNil { .. } => "nil".into(),
        Exp::ExpBool { value, .. } => if *value { "true" } else { "false" }.into(),
        Exp::ExpInteger { value, .. } => value.to_string(),
        Exp::ExpFloat { value, .. } => value.to_string(),
        Exp::ExpString { value, .. } => format!("\"{value}\""),
        Exp::ExpVar { var, .. } => var_para_texto(var),
        Exp::ExpUnop { op, exp, .. } => {
            // `not` com espaço, `-`/`#`/`~` colados — a mesma distinção que
            // `exp_para_texto` faz em `ast.titan`, pela mesma razão: sem ela
            // `not a` sai "(nota)".
            if op == "not" {
                format!("({op} {})", exp_para_texto(exp))
            } else {
                format!("({op}{})", exp_para_texto(exp))
            }
        }
        Exp::ExpBinop { lhs, op, rhs, .. } => {
            format!("({} {op} {})", exp_para_texto(lhs), exp_para_texto(rhs))
        }
        Exp::ExpConcat { exps, .. } => format!(
            "({})",
            exps.iter()
                .map(exp_para_texto)
                .collect::<Vec<_>>()
                .join(" .. ")
        ),
        Exp::ExpCast { exp, target, .. } => {
            format!(
                "({} as {})",
                exp_para_texto(exp),
                tipo_para_texto(Some(target))
            )
        }
        Exp::ExpAdjust { exp, .. } => exp_para_texto(exp),
        Exp::ExpExtra { exp, index, .. } => format!("{}#{index}", exp_para_texto(exp)),
        // Os argumentos ficam de fora dos dois lados: `ast.titan` escreve
        // `f(...)`. Não é economia — é que a árvore impressa mostra a
        // **forma**, e a forma dos argumentos já aparece quando eles são
        // expressões de um `local` ou de um `return`.
        Exp::ExpCall { exp, .. } => format!("{}(...)", exp_para_texto(exp)),
        Exp::ExpInitList { .. } => "{...}".into(),
        Exp::ExpMatch { exp, .. } => {
            format!("match {} with ... end", exp_para_texto(exp))
        }
    }
}

/// `ast.stat_para_texto`.
///
/// O `StatIf` do `titanc` carrega o `else` dentro de si (`elsestat:
/// Option`), enquanto o `ast.titan` tem `StatIf` e `StatIfElse`
/// separados. A diferença é de representação e some no texto: os dois
/// imprimem os ramos e depois, se houver, `else` — e é o texto que o
/// oráculo compara, porque é o que ambos os lados sabem produzir.
fn stat_para_texto(s: &Stat, nivel: usize) -> String {
    let pad = recuo(nivel);
    match s {
        Stat::StatBlock { stats, .. } => stats
            .iter()
            .map(|sub| stat_para_texto(sub, nivel))
            .collect(),
        Stat::StatWhile {
            condition, block, ..
        } => format!(
            "{pad}while {}\n{}",
            exp_para_texto(condition),
            stat_para_texto(block, nivel + 1)
        ),
        Stat::StatRepeat {
            block, condition, ..
        } => format!(
            "{pad}repeat\n{}{pad}until {}\n",
            stat_para_texto(block, nivel + 1),
            exp_para_texto(condition)
        ),
        Stat::StatIf { thens, elsestat, .. } => {
            let mut s = String::new();
            for (i, t) in thens.iter().enumerate() {
                let palavra = if i == 0 { "if" } else { "elseif" };
                s.push_str(&format!(
                    "{pad}{palavra} {}\n{}",
                    exp_para_texto(&t.condition),
                    stat_para_texto(&t.block, nivel + 1)
                ));
            }
            if let Some(senao) = elsestat {
                s.push_str(&format!(
                    "{pad}else\n{}",
                    stat_para_texto(senao, nivel + 1)
                ));
            }
            s
        }
        Stat::StatFor {
            decl,
            start,
            finish,
            inc,
            block,
            ..
        } => {
            // Com passo é `StatFor` no `ast.titan`; sem passo é
            // `StatForSemPasso`, e a linha não traz a terceira expressão.
            let cabeca = match inc {
                Some(passo) => format!(
                    "{pad}for {} = {}, {}, {}",
                    decl_para_texto(decl),
                    exp_para_texto(start),
                    exp_para_texto(finish),
                    exp_para_texto(passo)
                ),
                None => format!(
                    "{pad}for {} = {}, {}",
                    decl_para_texto(decl),
                    exp_para_texto(start),
                    exp_para_texto(finish)
                ),
            };
            format!("{cabeca}\n{}", stat_para_texto(block, nivel + 1))
        }
        Stat::StatForIn {
            decls, exp, block, ..
        } => format!(
            "{pad}for {} in {}\n{}",
            juntar(decls, decl_para_texto),
            exp_para_texto(exp),
            stat_para_texto(block, nivel + 1)
        ),
        Stat::StatAssign { vars, exps, .. } => format!(
            "{pad}assign {} = {}\n",
            juntar(vars, var_para_texto),
            juntar(exps, exp_para_texto)
        ),
        Stat::StatDecl { decls, exps, .. } => {
            let ds = juntar(decls, decl_para_texto);
            if exps.is_empty() {
                format!("{pad}local {ds}\n")
            } else {
                format!("{pad}local {ds} = {}\n", juntar(exps, exp_para_texto))
            }
        }
        Stat::StatCall { callexp, .. } => {
            format!("{pad}call {}\n", exp_para_texto(callexp))
        }
        Stat::StatReturn { exps, .. } => {
            format!("{pad}return {}\n", juntar(exps, exp_para_texto))
        }
        Stat::StatBreak { .. } => format!("{pad}break\n"),
        Stat::StatContinue { .. } => format!("{pad}continue\n"),
        Stat::StatMatch { exp, .. } => {
            format!("{pad}match {}\n", exp_para_texto(exp))
        }
    }
}

/// `ast.toplevel_para_texto`.
fn toplevel_para_texto(t: &TopLevel) -> String {
    match t {
        TopLevel::TopLevelMethod {
            class, name, block, ..
        } => format!("method {class}.{name}\n{}", stat_para_texto(block, 1)),
        TopLevel::TopLevelStatic {
            class, name, block, ..
        } => format!("static {class}.{name}\n{}", stat_para_texto(block, 1)),
        TopLevel::TopLevelFunc {
            islocal,
            name,
            params,
            rettypes,
            block,
            ..
        } => {
            let mut cabeca = format!("function {name}({})", juntar(params, decl_para_texto));
            if !rettypes.is_empty() {
                cabeca.push_str(&format!(
                    ": {}",
                    juntar(rettypes, |t| tipo_para_texto(Some(t)))
                ));
            }
            if *islocal {
                cabeca = format!("local {cabeca}");
            }
            format!("{cabeca}\n{}", stat_para_texto(block, 1))
        }
        TopLevel::TopLevelVar {
            islocal,
            decl,
            value,
            ..
        } => {
            let corpo = format!("{} = {}\n", decl_para_texto(decl), exp_para_texto(value));
            if *islocal {
                format!("local {corpo}")
            } else {
                format!("var {corpo}")
            }
        }
        TopLevel::TopLevelRecord { name, fields, .. } => {
            let mut s = format!("record {name}\n");
            for c in fields {
                s.push_str(&format!("  {}\n", decl_para_texto(c)));
            }
            s
        }
        TopLevel::TopLevelImport { modname, .. } => format!("import {modname}\n"),
        TopLevel::TopLevelEnum { name, variants, .. } => {
            let mut s = format!("enum {name}\n");
            for v in variants {
                s.push_str(&format!("  {}\n", v.name));
            }
            s
        }
        TopLevel::TopLevelForeignFunc { name, params, .. } => {
            format!(
                "foreign function {name}({})\n",
                juntar(params, decl_para_texto)
            )
        }
        // `rotas` (T128) não existe no Titan original nem no `selfhost`.
        TopLevel::TopLevelRotas(r) => format!("rotas {}\n", r.tipo.nome()),
        TopLevel::TopLevelTarefas(_) => "tarefas\n".to_string(),
        TopLevel::TopLevelComponente(c) => format!("componente {}\n", c.nome),
        TopLevel::TopLevelModelo(m) => format!("modelo {}\n", m.nome),
    }
}

/// O que `main.titan` imprime sob `-- arvore --`: uma declaração de topo
/// por bloco, sem a quebra de linha dobrada que o `print` do Titan evita
/// com `texto_sem_quebra_final`.
fn arvore_do_titanc(programa: &Program) -> String {
    programa.iter().map(toplevel_para_texto).collect()
}

// ---- Os tipos, no formato de `checker.assinatura_legivel` -------------

/// `checker.tipo_para_texto` do lado Titan, que é `checker::type_name` do
/// lado Rust — com uma diferença de um caractere: `Type::Invalid` sai
/// como `<inválido>` lá e `<invalido>` aqui. Ela nunca aparece numa
/// comparação, porque um programa com tipo inválido tem erro e não chega
/// a ser impresso; o `unreachable` a trava em vez de escondê-la.
fn tipo_semantico_para_texto(t: &titanc::types::Type) -> String {
    match t {
        titanc::types::Type::Invalid => {
            unreachable!("um programa que tipa não tem `Type::Invalid` na assinatura")
        }
        outro => titanc::checker::type_name(outro),
    }
}

/// `checker.assinatura_legivel`: `(integer, {string}) -> integer`.
fn assinatura_legivel(params: &[titanc::types::Type], rettypes: &[titanc::types::Type]) -> String {
    format!(
        "({}) -> {}",
        juntar(params, tipo_semantico_para_texto),
        juntar(rettypes, tipo_semantico_para_texto)
    )
}

/// O que `main.titan` imprime sob `-- tipos --`.
///
/// Percorre o programa **não-tipado** e consulta o `CheckedProgram` para
/// cada nome, e não o contrário. A razão é a ordem: `TypedTopLevel` não
/// tem variante para `import`, então percorrer só ele perderia as linhas
/// `import x: module y`; e a ordem que o lado Titan usa é a do fonte.
fn tipos_do_titanc(programa: &Program, checado: &titanc::checker::CheckedProgram) -> Vec<String> {
    let mut linhas = Vec::new();
    for t in programa {
        match t {
            TopLevel::TopLevelFunc { name, .. } => {
                let assinatura = checado
                    .program
                    .iter()
                    .find_map(|tt| match tt {
                        titanc::checker::TypedTopLevel::Func {
                            name: n,
                            params,
                            rettypes,
                            ..
                        } if n == name => Some((params.clone(), rettypes.clone())),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("o checker do titanc não tipou '{name}'"));
                let (params, rettypes) = assinatura;
                let tipos: Vec<_> = params.into_iter().map(|(_, t)| t).collect();
                linhas.push(format!(
                    "{name}: {}",
                    assinatura_legivel(&tipos, &rettypes)
                ));
            }
            TopLevel::TopLevelRecord { name, .. } => {
                let campos = checado
                    .program
                    .iter()
                    .find_map(|tt| match tt {
                        titanc::checker::TypedTopLevel::Record {
                            name: n, fields, ..
                        } if n == name => Some(fields.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("o checker do titanc não tipou o record '{name}'"));
                linhas.push(format!("record {name}"));
                for (campo, tipo) in campos {
                    linhas.push(format!("  {campo}: {}", tipo_semantico_para_texto(&tipo)));
                }
            }
            TopLevel::TopLevelImport {
                localname, modname, ..
            } => linhas.push(format!("import {localname}: module {modname}")),
            _ => {}
        }
    }
    linhas
}

/// A saída inteira que o `titanself` imprime para um fonte que tipa — as
/// duas seções, na ordem, com a quebra final.
fn saida_do_oraculo(fonte: &str) -> Result<String, String> {
    let tokens = titanc::lexer::lex(fonte).map_err(|e| format!("o titanc não lexou: {e:?}"))?;
    let programa =
        titanc::parser::parse(&tokens).map_err(|e| format!("o titanc não parseou: {e:?}"))?;
    let checado = titanc::checker::check(&programa)
        .map_err(|erros| format!("o titanc não tipou: {erros:?}"))?;

    let mut s = String::from("-- tipos --\n");
    for linha in tipos_do_titanc(&programa, &checado) {
        s.push_str(&linha);
        s.push('\n');
    }
    s.push_str("-- arvore --\n");
    s.push_str(&arvore_do_titanc(&programa));
    Ok(s)
}

// ---- Os testes da T88 -------------------------------------------------

/// Critério de aceite da T88, primeira parte: `titanc selfhost/main.titan
/// && ./main examples/nucleo.titan` imprime a AST tipada e sai com 0.
///
/// A saída é conferida inteira, e não por amostragem: as duas seções na
/// ordem, as três assinaturas que o checker resolveu, e a árvore que a
/// T86 já imprimia. Um pipeline que não rodasse também sairia com 0.
#[test]
fn t88_o_pipeline_auto_hospedado_imprime_a_ast_tipada() {
    let (dir, titanself) = compila_selfhost("t88-ast-tipada");

    let saida = Command::new(&titanself)
        .arg(examples_dir().join("nucleo.titan"))
        .output()
        .expect("compila examples/nucleo.titan com o pipeline auto-hospedado");
    assert_never_panics(&saida);
    assert_eq!(
        saida.status.code(),
        Some(0),
        "nucleo.titan passa nas três etapas: {}{}",
        String::from_utf8_lossy(&saida.stdout),
        String::from_utf8_lossy(&saida.stderr)
    );

    let texto = String::from_utf8_lossy(&saida.stdout);
    assert_eq!(
        texto,
        "-- tipos --\n\
         fatorial: (integer) -> integer\n\
         fibonacci: (integer) -> integer\n\
         main: ({string}) -> integer\n\
         -- arvore --\n\
         function fatorial(n: integer): integer\n\
         \x20 if (n <= 1)\n\
         \x20   return 1\n\
         \x20 local resultado: integer = 1\n\
         \x20 local i: integer = 2\n\
         \x20 while (i <= n)\n\
         \x20   assign resultado = (resultado * i)\n\
         \x20   assign i = (i + 1)\n\
         \x20 return resultado\n\
         function fibonacci(n: integer): integer\n\
         \x20 if (n <= 1)\n\
         \x20   return n\n\
         \x20 local a: integer = 0\n\
         \x20 local b: integer = 1\n\
         \x20 for j: ? = 2, n\n\
         \x20   local prox: integer = (a + b)\n\
         \x20   assign a = b\n\
         \x20   assign b = prox\n\
         \x20 return b\n\
         function main(args: {string}): integer\n\
         \x20 call print(...)\n\
         \x20 call print(...)\n\
         \x20 return 0\n",
        "a AST tipada de nucleo.titan"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// **A prova da fase**: o pipeline auto-hospedado e o do `titanc`
/// produzem a mesma lista de tokens e a mesma árvore tipada sobre os
/// mesmos fontes.
///
/// O `titanc` entra como **lib** (ADR 0018) e não como processo: as
/// funções puras `lex`, `parse` e `check` são exatamente as que o
/// compilador de verdade usa, e o formatador acima as traduz para o
/// texto que o `ast.titan` escreve. Divergência é falha de teste — é o
/// que impede o self-hosting de ser uma demonstração superficial.
///
/// Os fontes são os que o critério nomeia (`hello.titan` e
/// `nucleo.titan`), mais `examples/lexer.titan`: 282 linhas com record,
/// array, `while`, `if` encadeado, chamadas e concatenação — o maior
/// programa do repositório dentro do subconjunto, e o que de fato
/// exercita o formatador.
#[test]
fn t88_o_oraculo_confere_tokens_e_arvore_tipada_contra_o_titanc() {
    let (dir, titanself) = compila_selfhost("t88-oraculo");

    for nome in ["hello.titan", "nucleo.titan", "lexer.titan"] {
        let caminho = examples_dir().join(nome);
        let fonte = std::fs::read_to_string(&caminho).expect("lê o fonte de exemplo");

        // Antes de comparar, saber que a comparação faz sentido.
        let tokens = titanc::lexer::lex(&fonte).expect("o titanc lexa o exemplo");
        assert!(
            fora_do_subconjunto(&tokens).is_none(),
            "{nome} saiu do subconjunto comparável: {:?}",
            fora_do_subconjunto(&tokens)
        );

        // 1. A lista de tokens.
        let do_titanself = Command::new(&titanself)
            .arg("--tokens")
            .arg(&caminho)
            .output()
            .expect("tokeniza com o lexer auto-hospedado");
        assert_never_panics(&do_titanself);
        let esperado: String = tokens
            .iter()
            .map(|t| format!("{}\n", token_para_texto_do_rust(t)))
            .collect();
        assert_eq!(
            String::from_utf8_lossy(&do_titanself.stdout),
            esperado,
            "os dois lexers divergiram em {nome}"
        );

        // 2. A AST tipada — as assinaturas e a forma da árvore.
        let do_titanself = Command::new(&titanself)
            .arg(&caminho)
            .output()
            .expect("compila com o pipeline auto-hospedado");
        assert_never_panics(&do_titanself);
        assert_eq!(
            do_titanself.status.code(),
            Some(0),
            "{nome} tem de passar nas três etapas: {}",
            String::from_utf8_lossy(&do_titanself.stdout)
        );
        let esperado = saida_do_oraculo(&fonte)
            .unwrap_or_else(|e| panic!("o oráculo não processou {nome}: {e}"));
        assert_eq!(
            String::from_utf8_lossy(&do_titanself.stdout),
            esperado,
            "as duas árvores tipadas divergiram em {nome}"
        );
        // Sem isto, dois pipelines que não rodassem passariam comparando
        // duas saídas vazias.
        assert!(
            esperado.lines().count() > 3,
            "esperava uma árvore de verdade para {nome}, veio: {esperado}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Critério de aceite da T88, última parte: os erros de tipo de um
/// `.titan` inválido **batem** com os do `titanc`.
///
/// "Batem" quer dizer o que o cabeçalho de `selfhost/checker.titan`
/// documenta: o conjunto de erros do checker em Titan é um
/// **subconjunto** do do `titanc` — mesma mensagem, mesma linha, mesma
/// coluna — e nunca um erro que lá não exista. A divergência conhecida
/// (uma declaração que erra o tipo entra no escopo aqui e é descartada
/// lá) só pode produzir erros **a menos**, e é isso que a asserção
/// afirma, em vez de exigir igualdade e ser afrouxada depois.
#[test]
fn t88_os_erros_de_tipo_batem_com_os_do_titanc() {
    let (dir, titanself) = compila_selfhost("t88-erros");
    let fontes = temp_dir("t88-erros-fontes");

    let casos: &[(&str, &str)] = &[
        (
            "tipos.titan",
            "function soma(a: integer, b: integer): integer\n\
             \x20   return a + b\n\
             end\n\
             \n\
             function main(args: {string}): integer\n\
             \x20   print(soma(1))\n\
             \x20   print(soma(\"a\", 2))\n\
             \x20   if 1 then\n\
             \x20       return 0\n\
             \x20   end\n\
             \x20   nao_existe(3)\n\
             \x20   return \"nada\"\n\
             end\n",
        ),
        (
            "campo.titan",
            "record P\n\x20   x: integer\nend\n\
             function main(args: {string}): integer\n\
             \x20   local p: P = {x = 1}\n\
             \x20   return p.z\n\
             end\n",
        ),
        (
            "concat.titan",
            "function main(args: {string}): integer\n\
             \x20   print(\"n = \" .. true)\n\
             \x20   return 0\n\
             end\n",
        ),
    ];

    for (nome, fonte_txt) in casos {
        let fonte = write_source(&fontes, nome, fonte_txt);

        let saida = Command::new(&titanself)
            .arg(&fonte)
            .output()
            .expect("compila o fonte inválido com o pipeline auto-hospedado");
        assert_never_panics(&saida);
        assert_eq!(
            saida.status.code(),
            Some(1),
            "{nome} tem erro de tipo e tem de sair com 1"
        );
        let daqui: Vec<String> = String::from_utf8_lossy(&saida.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        assert!(!daqui.is_empty(), "{nome} não reportou erro nenhum");

        // O mesmo fonte pelo `titanc` como lib.
        let tokens = titanc::lexer::lex(fonte_txt).expect("o titanc lexa o fonte inválido");
        let programa = titanc::parser::parse(&tokens).expect("o fonte é sintaticamente válido");
        let erros = titanc::checker::check(&programa)
            .expect_err("o titanc também tem de recusar este fonte");
        let de_la: Vec<String> = erros.iter().map(|e| e.to_string()).collect();

        for erro in &daqui {
            assert!(
                de_la.contains(erro),
                "{nome}: o checker em Titan deu um erro que o titanc não dá.\n\
                 daqui: {erro}\nde lá:\n  {}",
                de_la.join("\n  ")
            );
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fontes);
}

/// A guarda do oráculo não é decoração: um fonte fora do subconjunto
/// **é recusado**, e com o motivo.
///
/// Sem este teste, `fora_do_subconjunto` poderia passar a devolver
/// `None` para tudo — por um `_ => continue` mal colocado — e o teste
/// acima continuaria verde, comparando saídas que não têm por que
/// coincidir. É o teste do teste.
#[test]
fn t88_o_oraculo_recusa_fonte_fora_do_subconjunto() {
    let casos: &[(&str, &str)] = &[
        ("enum Cor Verde end\n", "enum"),
        ("function f(): float return 1.5 end\n", "float"),
        ("function f(): nil for x in v do end end\n", "in"),
    ];

    for (fonte, esperado) in casos {
        let tokens = titanc::lexer::lex(fonte).expect("o titanc lexa o fonte");
        let motivo = fora_do_subconjunto(&tokens)
            .unwrap_or_else(|| panic!("`{fonte}` tinha de ser recusado pela guarda"));
        assert!(
            motivo.contains(esperado),
            "o motivo tem de nomear o que saiu do subconjunto: {motivo}"
        );
    }

    // E o contrário: o que está dentro passa.
    let dentro = std::fs::read_to_string(examples_dir().join("nucleo.titan")).expect("lê nucleo");
    let tokens = titanc::lexer::lex(&dentro).expect("o titanc lexa nucleo.titan");
    assert_eq!(fora_do_subconjunto(&tokens), None);
}

// ---- T115: métodos de record -----------------------------------------------

/// Critério de aceite da T115 em execução real: método e função associada,
/// as duas grafias de chamada, a mutação de `self` vista por quem chamou,
/// receptor temporário e receptor dentro de um array.
#[test]
fn t115_metodos_de_record_compilam_e_rodam() {
    let out_dir = temp_dir("t115-metodos");
    let source = concat!(
        "record Conta\n    titular: string\n    saldo: integer\nend\n",
        "function Conta.nova(titular: string): Conta\n",
        "    return {titular = titular, saldo = 0}\nend\n",
        "function Conta:depositar(valor: integer)\n",
        "    self.saldo = self.saldo + valor\nend\n",
        "function Conta:descricao(): string\n",
        "    return self.titular .. \": \" .. self.saldo\nend\n",
        "function main(args: {string}): integer\n",
        "    local c = Conta.nova(\"Ana\")\n",
        "    c.depositar(10)\n",
        "    c:depositar(5)\n",
        "    print(c.descricao())\n",
        "    print(Conta.nova(\"Bia\").descricao())\n",
        "    local contas: {Conta} = {Conta.nova(\"Caio\")}\n",
        "    contas[1].depositar(7)\n",
        "    print(contas[1].descricao())\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "metodos.titan", source);
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let run_output = Command::new(out_dir.join("metodos"))
        .output()
        .expect("executa ./metodos");
    assert_eq!(
        String::from_utf8_lossy(&run_output.stdout),
        "Ana: 15\nBia: 0\nCaio: 7\n"
    );
    assert_eq!(run_output.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// T115 entre módulos: o record e os métodos num módulo, o uso noutro —
/// `modelos.Produto.novo(...)` e `p.repor(...)` sobre o record importado.
#[test]
fn t115_metodos_atravessam_modulos() {
    let dir = temp_dir("t115-multi-modulo");
    write_projeto(
        &dir,
        &[
            (
                "src/modelos.titan",
                "record Produto\n    nome: string\n    estoque: integer\nend\n\
                 function Produto.novo(nome: string): Produto\n\
                 \x20   return {nome = nome, estoque = 0}\nend\n\
                 function Produto:repor(n: integer)\n\
                 \x20   self.estoque = self.estoque + n\nend\n",
            ),
            (
                "src/main.titan",
                "import modelos\n\
                 function main(args: {string}): integer\n\
                 \x20   local p: modelos.Produto = modelos.Produto.novo(\"caneta\")\n\
                 \x20   p.repor(3)\n\
                 \x20   print(p.nome .. \" \" .. p.estoque)\n    return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"loja\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nmodelos = \"src/modelos.titan\"\n",
            ),
        ],
    );
    let emitido = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&emitido);
    let rust = String::from_utf8_lossy(&emitido.stdout);
    assert!(rust.contains("crate::modelos::Produto::titan_novo("), "{rust}");
    assert!(rust.contains("crate::modelos::Produto::titan_repor(&mut p, 3)"), "{rust}");

    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(dir.join("loja")).output().expect("executa ./loja");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "caneta 3\n");
    let _ = std::fs::remove_dir_all(&dir);
}

const CASOS_METODOS_T115: &[CasoNegativo] = &[
    CasoNegativo {
        nome: "metodo_em_record_inexistente",
        fonte: "function X:f()\nend\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "record 'X' não foi declarado",
    },
    CasoNegativo {
        nome: "metodo_com_nome_de_campo",
        fonte: "record P\n    x: integer\nend\nfunction P:x(): integer\n    return 1\nend\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "já tem um campo 'x'",
    },
    CasoNegativo {
        nome: "metodo_local",
        fonte: "record P\n    x: integer\nend\nlocal function P:f()\nend\nfunction main(args: {string}): integer\n    return 0\nend",
        trecho_esperado: "não pode ser `local`",
    },
    CasoNegativo {
        nome: "metodo_chamado_sem_receptor",
        fonte: "record P\n    x: integer\nend\nfunction P:f()\nend\nfunction main(args: {string}): integer\n    P.f()\n    return 0\nend",
        trecho_esperado: "precisa de um valor",
    },
];

#[test]
fn t115_erros_de_metodo_sao_claros_e_sem_panic() {
    for caso in CASOS_METODOS_T115 {
        verifica_caso_negativo(caso, "t115");
    }
}

// ---- T116: efeitos inferidos -----------------------------------------------

/// Critério de aceite da T116 em execução real: propagação pelo grafo
/// (função → função → capability), recursão direta e mútua assíncronas
/// (`Box::pin`), método assíncrono dentro de `for`, função só falível e o
/// erro subindo até o `main`, que imprime a mensagem e sai com código 1.
#[test]
fn t116_efeitos_compilam_e_rodam() {
    let out_dir = temp_dir("t116-efeitos");
    let source = concat!(
        "import tempo\n",
        "record Conta\n    saldo: integer\nend\n",
        "function Conta:render(n: integer)\n",
        "    tempo.esperar(1)\n    self.saldo = self.saldo + n\nend\n",
        "function pausa(ms: integer)\n    tempo.esperar(ms)\nend\n",
        "function conta_ate(n: integer): integer\n",
        "    if n == 0 then\n        return 0\n    end\n",
        "    pausa(0)\n    return 1 + conta_ate(n - 1)\nend\n",
        "function par(n: integer): boolean\n",
        "    if n == 0 then\n        return true\n    end\n    return impar(n - 1)\nend\n",
        "function impar(n: integer): boolean\n",
        "    if n == 0 then\n        return false\n    end\n    pausa(0)\n    return par(n - 1)\nend\n",
        "function prazo(texto: string): integer\n    return tempo.duracao_ms(texto)\nend\n",
        "function main(args: {string}): integer\n",
        "    local c: Conta = {saldo = 1}\n",
        "    c.render(4)\n",
        "    local contas: {Conta} = {c, {saldo = 10}}\n",
        "    for i = 1, #contas do\n        contas[i].render(i)\n    end\n",
        "    print(\"saldo \" .. c.saldo .. \" \" .. contas[1].saldo .. \" \" .. contas[2].saldo)\n",
        "    print(\"conta \" .. conta_ate(5))\n",
        "    if par(4) then\n        print(\"4 é par\")\n    end\n",
        "    print(\"prazo \" .. prazo(\"2s\"))\n",
        "    pausa(-3)\n",
        "    print(\"nunca\")\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "efeitos.titan", source);
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let toml = std::fs::read_to_string(out_dir.join("build/efeitos/Cargo.toml"))
        .expect("lê o Cargo.toml gerado");
    assert!(
        toml.contains("features = [\"assincrono\"]") && toml.contains("titan-tempo"),
        "main assíncrona liga o executor do runtime:\n{toml}"
    );

    let run = Command::new(out_dir.join("efeitos"))
        .output()
        .expect("executa ./efeitos");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "saldo 5 6 12\nconta 5\n4 é par\nprazo 2000\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stderr),
        "tempo.esperar: o tempo não pode ser negativo (-3 ms).\n"
    );
    assert_eq!(run.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Um `main` só falível não usa o executor assíncrono: o runtime entra sem a
/// feature `assincrono`, e o erro de uma capability chega ao usuário como
/// chegava pelo `abortar` de antes — mensagem em stderr e código 1.
#[test]
fn t116_main_so_falivel_sai_com_codigo_1_e_a_mensagem() {
    let out_dir = temp_dir("t116-falivel");
    let source = concat!(
        "import tempo\n",
        "function main(args: {string}): integer\n",
        "    print(\"ok \" .. tempo.duracao_ms(\"250ms\"))\n",
        "    return tempo.duracao_ms(\"meia hora\")\n",
        "end",
    );
    let source_path = write_source(&out_dir, "falivel.titan", source);
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let toml = std::fs::read_to_string(out_dir.join("build/falivel/Cargo.toml"))
        .expect("lê o Cargo.toml gerado");
    assert!(!toml.contains("assincrono"), "{toml}");

    let run = Command::new(out_dir.join("falivel"))
        .output()
        .expect("executa ./falivel");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "ok 250\n");
    assert!(
        String::from_utf8_lossy(&run.stderr).contains("'meia hora' não é uma duração"),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(run.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// T116 entre módulos: os efeitos de `rede` (método assíncrono, função
/// falível) chegam ao principal pelos exports, sem `import tempo` nele.
#[test]
fn t116_efeitos_atravessam_modulos() {
    let dir = temp_dir("t116-multi-modulo");
    write_projeto(
        &dir,
        &[
            (
                "src/rede.titan",
                "import tempo\n\
                 record Conexao\n    pings: integer\nend\n\
                 function Conexao.abre(): Conexao\n    return {pings = 0}\nend\n\
                 function Conexao:ping()\n\
                 \x20   tempo.esperar(1)\n    self.pings = self.pings + 1\nend\n\
                 function prazo(): integer\n    return tempo.duracao_ms(\"1s\")\nend\n",
            ),
            (
                "src/main.titan",
                "import rede\n\
                 function main(args: {string}): integer\n\
                 \x20   local c = rede.Conexao.abre()\n\
                 \x20   c.ping()\n    c:ping()\n\
                 \x20   print(\"pings \" .. c.pings .. \" prazo \" .. rede.prazo())\n\
                 \x20   return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"cliente\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nrede = \"src/rede.titan\"\n",
            ),
        ],
    );
    let emitido = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--emit-rust")
        .output()
        .expect("invoca titanc --emit-rust");
    assert_never_panics(&emitido);
    let rust = String::from_utf8_lossy(&emitido.stdout);
    assert!(
        rust.contains("crate::rede::Conexao::titan_ping(&mut c).await?;"),
        "{rust}"
    );
    assert!(rust.contains("crate::rede::titan_prazo()?"), "{rust}");
    assert!(
        rust.contains("pub async fn titan_main(_args: &mut Vec<String>) -> Result<i64, titan_runtime::Erro>"),
        "{rust}"
    );

    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(dir.join("cliente"))
        .output()
        .expect("executa ./cliente");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "pings 2 prazo 1000\n");
    assert_eq!(run.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T117: JSON ------------------------------------------------------------

/// Critério de aceite da T117 em execução real: ida e volta de record com
/// array de record, opcional `nil`, enum com e sem dados, map e campo com
/// nome de palavra do Rust; JSON inválido dá erro em português com o caminho
/// do campo (`itens[2].preco`, índice a partir de 1) e código 1.
#[test]
fn t117_json_ida_e_volta_e_erro_com_caminho() {
    let out_dir = temp_dir("t117-json");
    let source = concat!(
        "import json\n",
        "enum Forma\n    Ponto\n    Circulo(float)\n    Retangulo(float, float)\nend\n",
        "record Item\n    nome: string\n    preco: float\nend\n",
        "record Pedido\n    id: integer\n    itens: {Item}\n    obs: string?\n",
        "    formas: {Forma}\n    estoque: {string: integer}\n    type: string\nend\n",
        "function main(args: {string}): integer\n",
        "    local p: Pedido = {\n",
        "        id = 7,\n",
        "        itens = {{nome = \"caneta\", preco = 2.5}, {nome = \"lápis\", preco = 1.0}},\n",
        "        obs = nil,\n",
        "        formas = {Ponto, Circulo(1.5), Retangulo(2.0, 3.0)},\n",
        "        estoque = {[\"b\"] = 2, [\"a\"] = 1},\n",
        "        type = \"venda\"\n",
        "    }\n",
        "    local texto = json.codifica(p)\n",
        "    print(texto)\n",
        "    local volta = json.decodifica(texto) as Pedido\n",
        "    if json.codifica(volta) == texto then\n        print(\"ida e volta igual\")\n    end\n",
        "    local nums = json.decodifica(\"[1, 2, 3]\") as {integer}\n",
        "    print(json.codifica(nums) .. \" \" .. json.codifica(\"oi\"))\n",
        "    local ruim = json.decodifica(\"{\\\"id\\\":1,\\\"itens\\\":[{\\\"nome\\\":\\\"a\\\",\\\"preco\\\":1},",
        "{\\\"nome\\\":\\\"b\\\",\\\"preco\\\":\\\"caro\\\"}],\\\"formas\\\":[],\\\"estoque\\\":{},\\\"type\\\":\\\"x\\\"}\") as Pedido\n",
        "    print(\"nunca \" .. ruim.id)\n",
        "    return 0\n",
        "end",
    );
    let source_path = write_source(&out_dir, "pedidos.titan", source);
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let run = Command::new(out_dir.join("pedidos"))
        .output()
        .expect("executa ./pedidos");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        concat!(
            "{\"estoque\":{\"a\":1,\"b\":2},\"formas\":[{\"tipo\":\"Ponto\"},",
            "{\"dados\":1.5,\"tipo\":\"Circulo\"},{\"dados\":[2.0,3.0],\"tipo\":\"Retangulo\"}],",
            "\"id\":7,\"itens\":[{\"nome\":\"caneta\",\"preco\":2.5},{\"nome\":\"lápis\",\"preco\":1.0}],",
            "\"obs\":null,\"type\":\"venda\"}\n",
            "ida e volta igual\n",
            "[1,2,3] \"oi\"\n",
        )
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stderr),
        "json.decodifica: no campo 'itens[2].preco': esperava float, veio a string \"caro\".\n"
    );
    assert_eq!(run.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// T117 entre módulos: o record é de `modelos` (que não importa `json`) e
/// é codificado no principal — as derives valem para o programa inteiro.
#[test]
fn t117_json_de_record_de_outro_modulo() {
    let dir = temp_dir("t117-multi-modulo");
    write_projeto(
        &dir,
        &[
            (
                "src/modelos.titan",
                "record Produto\n    nome: string\n    tags: {string}\nend\n",
            ),
            (
                "src/main.titan",
                "import json\nimport modelos\n\
                 function main(args: {string}): integer\n\
                 \x20   local p: modelos.Produto = {nome = \"caneta\", tags = {\"azul\"}}\n\
                 \x20   local t = json.codifica(p)\n\
                 \x20   local q = json.decodifica(t) as modelos.Produto\n\
                 \x20   print(t .. \" \" .. q.tags[1])\n    return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"loja\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nmodelos = \"src/modelos.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(dir.join("loja")).output().expect("executa ./loja");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "{\"nome\":\"caneta\",\"tags\":[\"azul\"]} azul\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T118: regras de validação ----------------------------------------------

/// Compila um programa de um arquivo, roda e devolve (stdout, Cargo.toml).
fn t118_compila_e_roda(rotulo: &str, nome: &str, fonte: &str) -> (String, String) {
    let out_dir = temp_dir(rotulo);
    let source_path = write_source(&out_dir, &format!("{nome}.titan"), fonte);
    let compile_output = Command::new(titanc_bin())
        .arg("--out")
        .arg(&out_dir)
        .arg(&source_path)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compile_output);
    assert!(
        compile_output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    let run = Command::new(out_dir.join(nome))
        .output()
        .expect("executa o binário");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let cargo = std::fs::read_to_string(out_dir.join("build").join(nome).join("Cargo.toml"))
        .expect("lê o Cargo.toml gerado");
    let _ = std::fs::remove_dir_all(&out_dir);
    (String::from_utf8_lossy(&run.stdout).into_owned(), cargo)
}

#[test]
fn t118_validar_compila_e_roda_com_caminhos_aninhados() {
    let fonte = concat!(
        "record Item\n",
        "    nome: string        tamanho 1..20\n",
        "    preco: float        minimo 0, maximo 1000\n",
        "    qtd: integer        minimo 1, padrao 1\n",
        "end\n",
        "record Pedido\n",
        "    cliente: string     tamanho 3..60\n",
        "    email: string?      formato email\n",
        "    site: string?       formato url\n",
        "    cep: string         formato \"[0-9]{5}-[0-9]{3}\"\n",
        "    tipo: string        um_de(\"balcao\", \"entrega\"), padrao \"balcao\"\n",
        "    prioridade: integer um_de(1, 2, 3), padrao 2\n",
        "    itens: {Item}       tamanho 1..10\n",
        "end\n",
        "record Envelope\n    pedido: Pedido\n    nota: Item?\nend\n",
        "function mostra(erros: {string: string})\n",
        "    local chaves: {string} = {}\n",
        "    for k, v in erros do\n        chaves[#chaves + 1] = k .. \": \" .. v\n    end\n",
        "    for i = 1, #chaves do\n        for j = i + 1, #chaves do\n",
        "            if chaves[j] < chaves[i] then\n",
        "                local t = chaves[i]\n                chaves[i] = chaves[j]\n                chaves[j] = t\n",
        "            end\n        end\n    end\n",
        "    for i = 1, #chaves do\n        print(\"  \" .. chaves[i])\n    end\n",
        "end\n",
        "function main(args: {string}): integer\n",
        "    local bom: Pedido = {cliente = \"Ana\", email = \"ana@exemplo.com\", site = nil,\n",
        "        cep = \"01234-567\", itens = {{nome = \"caneta\", preco = 2.5}}}\n",
        "    print(\"bom: \" .. #bom.validar() .. \"; \" .. bom.tipo .. \" \" .. bom.prioridade .. \" \" .. bom.itens[1].qtd)\n",
        "    local limite: Pedido = {cliente = \"Ana\", email = nil, site = \"https://x.com\",\n",
        "        cep = \"99999-999\", tipo = \"entrega\", prioridade = 3,\n",
        "        itens = {{nome = \"12345678901234567890\", preco = 1000.0, qtd = 1}, {nome = \"a\", preco = 0.0}}}\n",
        "    print(\"limite: \" .. #limite.validar())\n",
        "    local ruim: Pedido = {cliente = \"Al\", email = \"ana@\", site = \"ftp://x\", cep = \"1234-567\",\n",
        "        tipo = \"voo\", prioridade = 9,\n",
        "        itens = {{nome = \"\", preco = -1.0, qtd = 0}, {nome = \"ok\", preco = 1001.0}}}\n",
        "    print(\"ruim:\")\n    mostra(ruim.validar())\n",
        "    local env: Envelope = {pedido = ruim, nota = {nome = \"nota\", preco = 5000.0}}\n",
        "    local e = env.validar()\n",
        "    print(\"envelope: \" .. #e .. \" \" .. e[\"pedido.itens[2].preco\"] .. \" | \" .. e[\"nota.preco\"])\n",
        "    return 0\n",
        "end",
    );
    let (stdout, cargo) = t118_compila_e_roda("t118-validar", "pedidos", fonte);
    assert_eq!(
        stdout,
        concat!(
            "bom: 0; balcao 2 1\n",
            "limite: 0\n",
            "ruim:\n",
            "  cep: não está no formato esperado\n",
            "  cliente: deve ter entre 3 e 60 caracteres\n",
            "  email: deve ser um e-mail válido\n",
            "  itens[1].nome: deve ter entre 1 e 20 caracteres\n",
            "  itens[1].preco: deve ser no mínimo 0\n",
            "  itens[1].qtd: deve ser no mínimo 1\n",
            "  itens[2].preco: deve ser no máximo 1000\n",
            "  prioridade: deve ser um destes: 1, 2, 3\n",
            "  site: deve ser uma URL válida (http:// ou https://)\n",
            "  tipo: deve ser um destes: balcao, entrega\n",
            "envelope: 11 deve ser no máximo 1000 | deve ser no máximo 1000\n",
        )
    );
    assert!(
        cargo.contains("titan-runtime = {") && cargo.contains("features = [\"regex\"]"),
        "`formato \"regex\"` liga a feature regex do runtime:\n{cargo}"
    );
}

#[test]
fn t118_padrao_no_json_e_tamanho_de_map() {
    let fonte = concat!(
        "import json\n",
        "record Cadastro\n",
        "    nome: string          tamanho 2..40\n",
        "    idade: integer        minimo 0, maximo 150\n",
        "    papel: string         um_de(\"leitor\", \"editor\"), padrao \"leitor\"\n",
        "    nota: float           minimo 0, maximo 10, padrao 5\n",
        "    apelido: string?      tamanho 1..4, padrao \"anon\"\n",
        "    contatos: {string: string} tamanho 0..2\n",
        "end\n",
        "function main(args: {string}): integer\n",
        "    local c = json.decodifica(\"{\\\"nome\\\":\\\"Bia\\\",\\\"idade\\\":30,\\\"contatos\\\":{}}\") as Cadastro\n",
        "    print(c.papel .. \" \" .. #c.validar())\n",
        "    print(json.codifica(c))\n",
        "    local d = json.decodifica(\"{\\\"nome\\\":\\\"B\\\",\\\"idade\\\":-1,\\\"papel\\\":\\\"dono\\\",\\\"nota\\\":11,",
        "\\\"apelido\\\":null,\\\"contatos\\\":{\\\"a\\\":\\\"1\\\",\\\"b\\\":\\\"2\\\",\\\"c\\\":\\\"3\\\"}}\") as Cadastro\n",
        "    local erros = d.validar()\n",
        "    print(#erros .. \" erros\")\n",
        "    print(erros[\"nome\"])\n    print(erros[\"idade\"])\n    print(erros[\"papel\"])\n",
        "    print(erros[\"nota\"])\n    print(erros[\"contatos\"])\n",
        "    if d.apelido == nil then\n        print(\"null explícito fica nil\")\n    end\n",
        "    return 0\n",
        "end",
    );
    let (stdout, cargo) = t118_compila_e_roda("t118-json", "cadastro", fonte);
    assert_eq!(
        stdout,
        concat!(
            "leitor 0\n",
            "{\"apelido\":\"anon\",\"contatos\":{},\"idade\":30,\"nome\":\"Bia\",\"nota\":5.0,\"papel\":\"leitor\"}\n",
            "5 erros\n",
            "deve ter entre 2 e 40 caracteres\n",
            "deve ser no mínimo 0\n",
            "deve ser um destes: leitor, editor\n",
            "deve ser no máximo 10\n",
            "deve ter entre 0 e 2 entradas\n",
            "null explícito fica nil\n",
        )
    );
    assert!(
        !cargo.contains("\"regex\""),
        "sem `formato \"regex\"` o runtime não leva o crate regex:\n{cargo}"
    );
}

#[test]
fn t118_validar_e_padrao_atravessam_modulos() {
    let dir = temp_dir("t118-multi-modulo");
    write_projeto(
        &dir,
        &[
            (
                "src/modelos.titan",
                "record Item\n    nome: string tamanho 1..5\n    qtd: integer minimo 1, padrao 1\nend\n",
            ),
            (
                "src/main.titan",
                "import modelos\n\
                 record Carrinho\n    itens: {modelos.Item}\nend\n\
                 function main(args: {string}): integer\n\
                 \x20   local c: Carrinho = {itens = {{nome = \"lápis\"}, {nome = \"apontador\", qtd = 0}}}\n\
                 \x20   local e = c.validar()\n\
                 \x20   print(c.itens[1].qtd .. \" \" .. #e .. \" \" .. e[\"itens[2].nome\"])\n\
                 \x20   return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"loja\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nmodelos = \"src/modelos.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(dir.join("loja")).output().expect("executa ./loja");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "1 2 deve ter entre 1 e 5 caracteres\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

const CASOS_REGRAS_T118: &[(&str, &str, &str)] = &[
    (
        "regra_no_tipo_errado",
        "record P\n    n: integer tamanho 1..3\nend\n",
        "a regra 'tamanho' vale para string, array e map, e o campo 'n' de 'P' é integer.",
    ),
    (
        "regex_invalida",
        "record P\n    s: string formato \"[a-\"\nend\n",
        "a expressão regular \"[a-\" do campo 's' de 'P' não é válida.",
    ),
    (
        "padrao_que_viola_a_regra",
        "record P\n    n: integer minimo 1, padrao 0\nend\n",
        "o 'padrao' do campo 'n' de 'P' não passa na regra 'minimo' do mesmo campo.",
    ),
    (
        "virgula_sem_regra",
        "record P\n    n: integer minimo 1,\nend\n",
        "Esperava uma regra de validação depois da vírgula",
    ),
    (
        "validar_escrito_a_mao",
        "record P\n    n: integer minimo 1\nend\nfunction P:validar(): integer\n    return 1\nend\n",
        "o record 'P' tem regras de validação, e 'validar' é gerado pelo compilador",
    ),
];

#[test]
fn t118_erros_de_regra_sao_claros_e_sem_panic() {
    for (nome, record, esperado) in CASOS_REGRAS_T118 {
        let out_dir = temp_dir(&format!("t118-erro-{nome}"));
        let fonte = format!("{record}function main(args: {{string}}): integer\n    return 0\nend\n");
        let source_path = write_source(&out_dir, "erro.titan", &fonte);
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg(&source_path)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert!(!output.status.success(), "{nome}: deveria falhar");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(esperado), "{nome}: {stderr}");
        let _ = std::fs::remove_dir_all(&out_dir);
    }
}

// ---- T123: o alvo JS pela CLI ------------------------------------------------

/// T124: o mesmo programa no `node` dá a mesma saída que o binário Rust —
/// stdout, stderr e código de saída. Usado pelos e2e que compilam com
/// `--alvo ambos --node`; sem `node` no PATH, avisa e não confere.
fn confere_no_node<S: AsRef<std::ffi::OsStr>>(
    out_dir: &Path,
    nome: &str,
    args: &[S],
    cwd: Option<&Path>,
    rust: &std::process::Output,
) {
    if !node_disponivel() {
        return;
    }
    let modulo = out_dir
        .join("build")
        .join(nome)
        .join("cliente")
        .join("src")
        .join(format!("{nome}.js"));
    let mut comando = Command::new("node");
    comando.arg(&modulo).args(args);
    if let Some(dir) = cwd {
        comando.current_dir(dir);
    }
    let js = comando.output().expect("executa node");
    assert_eq!(
        String::from_utf8_lossy(&js.stdout),
        String::from_utf8_lossy(&rust.stdout),
        "stdout de {nome} no node difere do binário Rust"
    );
    assert_eq!(
        String::from_utf8_lossy(&js.stderr),
        String::from_utf8_lossy(&rust.stderr),
        "stderr de {nome} no node difere do binário Rust"
    );
    assert_eq!(js.status.code(), rust.status.code(), "código de saída de {nome} no node");
}

/// Sem `node` no PATH os testes que executam JS avisam e pulam a execução.
fn node_disponivel() -> bool {
    match Command::new("node").arg("--version").output() {
        Ok(_) => true,
        Err(e) => {
            eprintln!("aviso: `node` não encontrado ({e}); execução JS pulada.");
            false
        }
    }
}

/// `--alvo js` grava `build/<nome>/cliente/` (módulos ES + runtime +
/// `package.json`) e não gera nem compila o projeto Rust. Sem `--node`, o
/// `io.js` (que importa `node:fs`) fica de fora.
#[test]
fn t123_alvo_js_grava_o_cliente_sem_pagar_o_cargo() {
    let dir = temp_dir("t123-alvo-js");
    let output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("js")
        .arg("--out")
        .arg(&dir)
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("invoca titanc --alvo js");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cliente = dir.join("build").join("hello").join("cliente");
    let package = std::fs::read_to_string(cliente.join("package.json")).expect("package.json");
    assert!(package.contains("\"type\": \"module\""), "{package}");
    assert!(package.contains("\"main\": \"src/hello.js\""), "{package}");
    for arquivo in [
        "src/hello.js",
        "src/titan/nucleo.js",
        "src/titan/validacao.js",
        "src/titan/texto.js",
        "src/titan/tempo.js",
        "src/titan/json.js",
    ] {
        assert!(cliente.join(arquivo).exists(), "falta {arquivo}");
    }
    assert!(!cliente.join("src/titan/io.js").exists(), "io.js não vai para o navegador");
    assert!(!dir.join("hello").exists(), "--alvo js não gera executável");
    assert!(
        !dir.join("build").join("hello").join("Cargo.toml").exists(),
        "--alvo js não gera o projeto Rust"
    );
    if node_disponivel() {
        let run = Command::new("node")
            .arg(cliente.join("src/hello.js"))
            .output()
            .expect("executa node");
        assert_eq!(String::from_utf8_lossy(&run.stdout), "Olá, mundo!\n");
        assert_eq!(run.status.code(), Some(0));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const T123_MODELOS: &str = r#"import tempo

record Item
    nome: string tamanho 1..5
    qtd: integer minimo 1, padrao 1
end

enum Status
    Aberto
    Pago(float)
end

function Item:dobra()
    self.qtd = self.qtd * 2
end

function espera_e_soma(a: integer, b: integer): integer
    tempo.esperar(5)
    return a + b
end

function aberto(): Status
    return Aberto
end

function pago(v: float): Status
    return Pago(v)
end
"#;

const T123_MAIN: &str = r#"import modelos
import texto
import io
import tempo as t
import json

record Carrinho
    itens: {modelos.Item}
    status: modelos.Status
end

local function descreve(s: modelos.Status): string
    return match s with
        Aberto then "aberto"
        Pago(v) then "pago " .. v
    end
end

function main(args: {string}): integer
    local c: Carrinho = {itens = {{nome = "lápis"}, {nome = "apontador", qtd = 0}}, status = modelos.aberto()}
    c.itens[1].dobra()
    local e = c.validar()
    print(c.itens[1].qtd .. " " .. #e .. " " .. e["itens[2].nome"])
    print(descreve(c.status) .. " " .. descreve(modelos.pago(9.5)))
    print("soma " .. modelos.espera_e_soma(2, 3))
    print("ms " .. t.duracao_ms("2s"))
    local s = "ação!"
    print(texto.tamanho(s) .. " " .. texto.byte(s, 1) .. " " .. texto.sub(s, 1, 3) .. " " .. texto.para_inteiro(" -42 ") .. " " .. texto.de_inteiro(7))
    io.escrever_arquivo("saida.txt", "linha 1\nlinha 2\n")
    local lido = io.ler_arquivo("saida.txt")
    print("lido " .. #lido)
    local txt = json.codifica(c)
    print(txt)
    local volta = json.decodifica(txt) as Carrinho
    print(descreve(volta.status) .. " " .. volta.itens[2].nome .. " " .. tostring(json.codifica(volta) == txt))
    local outro = json.decodifica("{\"itens\":[{\"nome\":\"x\"}],\"status\":{\"dados\":2.5,\"tipo\":\"Pago\"}}") as Carrinho
    print(descreve(outro.status) .. " " .. outro.itens[1].qtd)
    local ruim = json.decodifica("{\"itens\":[{\"nome\":\"x\"},{\"nome\":1}],\"status\":{\"tipo\":\"Aberto\"}}") as Carrinho
    print("não chega " .. #ruim.itens)
    return 0
end

function tostring(b: boolean): string
    if b then
        return "sim"
    end
    return "não"
end
"#;

/// O critério de aceite da T123: um projeto de dois módulos com `texto`,
/// `io`, `tempo` e `json` (records, enum e `padrao` atravessando módulos),
/// compilado com `--alvo ambos --node`, dá a mesma saída, o mesmo erro e o
/// mesmo código de saída no binário Rust e no Node.
#[test]
fn t123_alvo_ambos_da_a_mesma_saida_no_rust_e_no_node() {
    let dir = temp_dir("t123-ambos");
    write_projeto(
        &dir,
        &[
            ("src/modelos.titan", T123_MODELOS),
            ("src/main.titan", T123_MAIN),
            (
                "titan.toml",
                "[pacote]\nnome = \"loja\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nmodelos = \"src/modelos.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc --alvo ambos");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let src = dir.join("build").join("loja").join("cliente").join("src");
    assert!(src.join("loja.js").exists() && src.join("modelos.js").exists());
    assert!(src.join("titan").join("io.js").exists(), "com --node o io.js vai");

    let rust = Command::new(dir.join("loja"))
        .current_dir(&dir)
        .output()
        .expect("executa ./loja");
    let esperado = concat!(
        "2 2 deve ter entre 1 e 5 caracteres\n",
        "aberto pago 9.5\n",
        "soma 5\n",
        "ms 2000\n",
        "7 97 aç -42 7\n",
        "lido 16\n",
        "{\"itens\":[{\"nome\":\"lápis\",\"qtd\":2},{\"nome\":\"apontador\",\"qtd\":0}],\"status\":{\"tipo\":\"Aberto\"}}\n",
        "aberto apontador sim\n",
        "pago 2.5 1\n",
    );
    let erro = "json.decodifica: no campo 'itens[2].nome': esperava string, veio o integer 1.\n";
    assert_eq!(String::from_utf8_lossy(&rust.stdout), esperado);
    assert_eq!(String::from_utf8_lossy(&rust.stderr), erro);
    assert_eq!(rust.status.code(), Some(1));

    if node_disponivel() {
        let _ = std::fs::remove_file(dir.join("saida.txt"));
        let js = Command::new("node")
            .arg(src.join("loja.js"))
            .current_dir(&dir)
            .output()
            .expect("executa node");
        assert_eq!(String::from_utf8_lossy(&js.stdout), esperado);
        assert_eq!(String::from_utf8_lossy(&js.stderr), erro);
        assert_eq!(js.status.code(), Some(1));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// As recusas do alvo JS param antes de gravar o cliente, com a mensagem
/// prefixada por "alvo JS:", código 1 e sem panic.
#[test]
fn t123_recusas_do_alvo_js_sao_claras_e_sem_panic() {
    let dir = temp_dir("t123-recusas");
    let casos: &[(&str, &str, &str)] = &[
        (
            "usa_io",
            "import io\nfunction main(args: {string}): integer\n    io.escrever_arquivo(\"a\", \"b\")\n    return 0\nend\n",
            "titanc: alvo JS: a capability 'io' lê e grava arquivos, e o navegador não tem sistema de arquivos: \
             no alvo JS ela só existe para o Node (`--node`, usado nos testes).\n",
        ),
        (
            "usa_data",
            "import data\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.read_csv(\"x.csv\")\n    print(\"\" .. df.linhas())\n    return 0\nend\n",
            "titanc: alvo JS: a capability 'data' (DataFrame, sobre o Polars) só existe no alvo Rust; \
             no cliente, peça os dados ao servidor.\n",
        ),
    ];
    for (nome, fonte, esperado) in casos {
        let fonte = write_source(&dir, &format!("{nome}.titan"), fonte);
        let output = Command::new(titanc_bin())
            .arg("--alvo")
            .arg("js")
            .arg("--out")
            .arg(&dir)
            .arg(&fonte)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert_eq!(output.status.code(), Some(1), "{nome}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), *esperado, "{nome}");
        assert!(!dir.join("build").join(nome).exists(), "{nome}: nada gravado");
    }
    let output = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("go")
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("invoca titanc --alvo go");
    assert_never_panics(&output);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("titanc: alvo desconhecido: 'go'; use 'rust', 'js' ou 'ambos'.\n"),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--emit-js` imprime os módulos sem gravar nada; com mais de um módulo,
/// cada um vem sob o seu cabeçalho.
#[test]
fn t123_emit_js_imprime_os_modulos_sem_gravar() {
    let dir = temp_dir("t123-emit-js");
    let output = Command::new(titanc_bin())
        .arg("--emit-js")
        .arg("--out")
        .arg(&dir)
        .arg(examples_dir().join("hello.titan"))
        .output()
        .expect("invoca titanc --emit-js");
    assert_never_panics(&output);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("// Gerado pelo titanc (alvo JS). Não edite.\n"), "{stdout}");
    assert!(stdout.contains("$.print(\"Olá, mundo!\");"), "{stdout}");
    assert!(!dir.join("build").exists(), "--emit-js não grava nada");

    write_projeto(
        &dir,
        &[
            ("src/modelos.titan", T123_MODELOS),
            ("src/main.titan", T123_MAIN),
            (
                "titan.toml",
                "[pacote]\nnome = \"loja\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\nmodelos = \"src/modelos.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--node")
        .arg("--emit-js")
        .output()
        .expect("invoca titanc --emit-js --manifesto");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("// ---- loja.js ----"), "{stdout}");
    assert!(stdout.contains("// ---- modelos.js ----"), "{stdout}");
    assert!(stdout.contains("import * as $m_modelos from \"./modelos.js\";"), "{stdout}");
    assert!(stdout.contains("import { Item, Status } from \"./modelos.js\";"), "{stdout}");
    assert!(!dir.join("build").exists(), "--emit-js não grava nada");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T124: oráculo Rust × JS -------------------------------------------------
//
// Os e2e de `hello`, `nucleo`, `compostos` e `lexer` compilam com `--alvo
// ambos --node` e passam a conferir o `node` contra o binário
// (`confere_no_node`). Os dois testes abaixo completam a tarefa: o compilador
// auto-hospedado inteiro rodando no `node`, e um programa de borda.

/// O `titanself` — lexer, parser e checker do Titan escritos em Titan, com
/// records, enums recursivos, maps, `texto` e `io` — roda no `node` com a
/// mesma saída, o mesmo erro e o mesmo código de saída do binário Rust, em
/// todos os modos, sobre os exemplos e sobre os próprios fontes.
#[test]
fn t124_o_selfhost_roda_no_node_com_a_mesma_saida() {
    let (dir, titanself) = compila_selfhost("t124-selfhost");
    let raiz = workspace_root();
    let sem_argumento = Command::new(&titanself).output().expect("executa ./titanself");
    confere_no_node::<&str>(&dir, "titanself", &[], None, &sem_argumento);
    let mut casos = 0;
    for arquivo in [
        "examples/hello.titan",
        "examples/nucleo.titan",
        "examples/compostos.titan",
        "examples/lexer.titan",
        "examples/dados.titan",
        "selfhost/ast.titan",
        "selfhost/lexer.titan",
        "selfhost/parser.titan",
        "selfhost/main.titan",
    ] {
        for modo in [&["--tokens"][..], &["--arvore"], &["--checar"], &[]] {
            let mut args: Vec<&str> = modo.to_vec();
            args.push(arquivo);
            let rust = Command::new(&titanself)
                .args(&args)
                .current_dir(&raiz)
                .output()
                .expect("executa ./titanself");
            assert_never_panics(&rust);
            confere_no_node(&dir, "titanself", &args, Some(&raiz), &rust);
            casos += 1;
        }
    }
    assert_eq!(casos, 36);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Casos de borda num programa só: float no `Display` do Rust (inclusive
/// `inf`, `NaN`, `-0`, subnormal e o maior finito), integer até ±(2^53 − 1)
/// com `//`, `%`, deslocamento lógico e casts, ordem de texto por code point,
/// `#` em bytes, semântica de valor de arrays, maps e records, enum
/// recursivo e efeito assíncrono. Com um argumento, cada erro de execução do
/// runtime. A saída do binário é fixada aqui; a do `node` tem de ser igual.
const T124_BORDA: &str = r##"import texto
import tempo

record Ponto
    x: integer
    y: float
end

enum Arvore
    Folha(integer)
    No({Arvore})
end

function soma_arvore(a: Arvore): integer
    match a with
        Folha(n) then return n
        No(filhos) then
            local t = 0
            for f in filhos do
                t = t + soma_arvore(f)
            end
            return t
    end
end

function fib(n: integer): integer
    if n < 2 then
        return n
    end
    return fib(n - 1) + fib(n - 2)
end

function floats()
    local um = 1.0
    local zero = 0.0
    local grande = 1e300
    local inf = grande * 1e10
    local xs: {float} = {1e21, 1e22, 1e-7, 1.5e-7, 0.1 + 0.2, um / 3.0, 2.0 ^ 53, 2.0 ^ 60, 123456789.125,
        -0.0, 0.0, inf, -inf, inf - inf, 5e-324, 1.7976931348623157e308, 100.0, 1e15, 1e16, 0.000001,
        um / zero, -um / zero, 7.5 // 2.0, -7.5 // 2.0, 7.5 % -2.0, 2.0 ^ 0.5, 1e-300 * 1e-300, 4.35, 0.3 - 0.1}
    local s = ""
    for x in xs do
        s = s .. x .. " "
    end
    print(s)
    local n = 9007199254740991
    print(n .. " " .. (-n) .. " " .. (n // 2) .. " " .. (n % 1000) .. " " .. (-n // 7) .. " " .. (-n % 7) .. " " .. (n as float))
    print((3.9 as integer) .. " " .. (-3.9 as integer) .. " " .. (0.5 as integer) .. " " .. (2 ^ 10) .. " " .. (2 ^ -1) .. " " .. (10 / 4))
    print((1 << 52) .. " " .. (-1 >> 12) .. " " .. (-8 >> 11) .. " " .. (~5) .. " " .. (5 ~ 3) .. " " .. (12 & 10) .. " " .. (12 | 3) .. " " .. (1 << 64) .. " " .. (1 >> 64))
end

function textos()
    local partes: {string} = {"pera", "Uva", "ação", "acao", "Zebra", "é", "z", "", "😀", "😀x"}
    local i = 1
    while i <= #partes do
        local j = i + 1
        while j <= #partes do
            if partes[j] < partes[i] then
                local t = partes[i]
                partes[i] = partes[j]
                partes[j] = t
            end
            j = j + 1
        end
        i = i + 1
    end
    local s = ""
    for p in partes do
        s = s .. "[" .. p .. "]" .. #p
    end
    print(s)
    print("tab\tnl\\n aspas\" " .. 1 .. 2.5 .. -0.0)
    print(texto.sub("ação😀fim", 1, 10) .. " " .. texto.byte("😀", 4) .. " " .. texto.tamanho("😀") .. " " .. texto.para_inteiro("-9007199254740991"))
end

function compostos()
    local v: {integer} = {}
    for k = 1, 5 do
        v[#v + 1] = k * k
    end
    local w = v
    w[1] = -1
    local mat: {{integer}} = {{1, 2}, {3, 4}}
    local copia = mat
    copia[2][1] = 99
    print(v[1] .. " " .. w[1] .. " " .. #v .. " " .. mat[2][1] .. " " .. copia[2][1])
    local m: {integer: string} = {}
    m[5] = "cinco"
    m[-5] = "menos"
    m[5] = "CINCO"
    print(#m .. " " .. m[5] .. " " .. m[-5])
    local p: Ponto = {x = 1, y = 2.5}
    local q = p
    q.x = 10
    local pts: {Ponto} = {p, q}
    pts[1].y = -0.5
    print(p.x .. " " .. p.y .. " " .. q.x .. " " .. pts[1].y)
    local a = No({Folha(1), No({Folha(2), Folha(3)}), Folha(-10)})
    print("árvore " .. soma_arvore(a) .. " fib " .. fib(25))
end

function erro(qual: string)
    local zero = 0
    local v: {integer} = {1, 2, 3}
    local m: {string: integer} = {["a"] = 1}
    print("antes do erro")
    if qual == "div" then
        print("" .. (1 // zero))
    elseif qual == "mod" then
        print("" .. (1 % zero))
    elseif qual == "idx0" then
        print("" .. v[0])
    elseif qual == "idx" then
        print("" .. v[10])
    elseif qual == "idxneg" then
        print("" .. v[-1])
    elseif qual == "set" then
        v[5] = 1
    elseif qual == "map" then
        print("" .. m["b"])
    elseif qual == "value" then
        local x = "oi" as value
        print("" .. (x as integer))
    elseif qual == "texto" then
        print(texto.sub("ação", 1, 2))
    elseif qual == "inteiro" then
        print("" .. texto.para_inteiro("12a"))
    elseif qual == "tempo" then
        tempo.esperar(-1)
    end
    print("não chega")
end

function main(args: {string}): integer
    if #args > 0 then
        erro(args[1])
        return 0
    end
    floats()
    textos()
    compostos()
    tempo.esperar(1)
    return 7
end
"##;

#[test]
fn t124_programa_de_borda_da_a_mesma_saida_no_rust_e_no_node() {
    let dir = temp_dir("t124-borda");
    let fonte = write_source(&dir, "borda.titan", T124_BORDA);
    let compila = Command::new(titanc_bin())
        .arg("--alvo")
        .arg("ambos")
        .arg("--node")
        .arg("--out")
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&compila);
    assert!(
        compila.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&compila.stderr)
    );
    let binario = dir.join("borda");

    let rust = Command::new(&binario).output().expect("executa ./borda");
    assert_never_panics(&rust);
    let stdout = String::from_utf8_lossy(&rust.stdout);
    let (floats, resto) = stdout.split_once('\n').expect("ao menos uma linha");
    assert!(
        floats.starts_with(
            "1000000000000000000000 10000000000000000000000 0.0000001 0.00000015 \
             0.30000000000000004 0.3333333333333333 9007199254740992 1152921504606847000 \
             123456789.125 -0 0 inf -inf NaN 0.000"
        ),
        "{floats}"
    );
    assert!(
        floats.ends_with(" 100 1000000000000000 10000000000000000 0.000001 inf -inf 3 -4 1.5 \
             1.4142135623730951 0 4.35 0.19999999999999998 "),
        "{floats}"
    );
    let esperado: String = [
        "9007199254740991 -9007199254740991 4503599627370495 991 -1286742750677285 -3 9007199254740991\n",
        "3 -3 0 1024 0.5 2.5\n",
        "4503599627370496 4503599627370495 9007199254740991 -6 6 8 15 0 0\n",
        "[]0[Uva]3[Zebra]5[acao]4[ação]6[pera]4[z]1[é]2[😀]4[😀x]5\n",
        "tab\tnl\\n aspas\" 12.5-0\n",
        "ação😀 128 4 -9007199254740991\n",
        "1 -1 5 3 99\n",
        "2 CINCO menos\n",
        "1 2.5 10 -0.5\n",
        "árvore -4 fib 75025\n",
    ]
    .concat();
    assert_eq!(resto, esperado);
    assert_eq!(rust.status.code(), Some(7));
    confere_no_node::<&str>(&dir, "borda", &[], None, &rust);

    let erros = [
        ("div", "divisão inteira por zero"),
        ("mod", "resto de divisão inteira por zero"),
        ("idx0", "índice 0 inválido: arrays em Titan começam em 1"),
        ("idx", "índice 10 fora da faixa (array tem 3 elementos)"),
        ("idxneg", "índice -1 fora da faixa (array tem 3 elementos)"),
        (
            "set",
            "índice 5 fora da faixa (array tem 3 elementos; só é possível escrever em 1..3 ou fazer append em 4)",
        ),
        ("map", "chave não encontrada no map"),
        ("value", "`value` não guarda um integer: guarda um string"),
        ("texto", "texto.sub(1, 2) corta um caractere UTF-8 multi-byte ao meio"),
        ("inteiro", "'12a' não é um inteiro válido"),
        ("tempo", "tempo.esperar: o tempo não pode ser negativo (-1 ms)."),
    ];
    for (caso, mensagem) in erros {
        let rust = Command::new(&binario).arg(caso).output().expect("executa ./borda");
        assert_never_panics(&rust);
        assert_eq!(String::from_utf8_lossy(&rust.stdout), "antes do erro\n", "{caso}");
        assert_eq!(String::from_utf8_lossy(&rust.stderr), format!("{mensagem}\n"), "{caso}");
        assert_eq!(rust.status.code(), Some(1), "{caso}");
        confere_no_node(&dir, "borda", &[caso], None, &rust);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T126: variáveis de módulo e o efeito `estado` -------------------------

const T126_CONTADOR: &str = r#"import tempo

local total = 0
local eventos: {string} = {}

function conta(nome: string): integer
    tempo.esperar(1)
    total = total + 1
    eventos[#eventos + 1] = nome
    return total
end

function resumo(): string
    local s = ""
    for e in eventos do
        s = s .. e .. ";"
    end
    return s
end

function zera()
    total = 0
    eventos = {}
end
"#;

const T126_MAIN: &str = r#"import contador

local nome = "app"
local vistos: {string: integer} = {}

function registra(chave: string)
    local n = contador.conta(chave)
    vistos[chave] = n
end

function main(args: {string}): integer
    registra("a")
    registra("b")
    registra("a")
    print(nome .. ": " .. contador.resumo())
    local n = vistos["a"]
    print("a por último em " .. n)
    contador.zera()
    nome = "zerado"
    print(nome .. ": [" .. contador.resumo() .. "]")
    return #vistos
end
"#;

/// Variáveis de módulo (T126) num projeto de dois módulos, com o estado
/// passando por funções assíncronas e falíveis: a mesma saída no binário
/// Rust e no `node`.
#[test]
fn t126_variaveis_de_modulo_dao_a_mesma_saida_nos_dois_alvos() {
    let dir = temp_dir("t126-estado");
    write_projeto(
        &dir,
        &[
            ("src/contador.titan", T126_CONTADOR),
            ("src/main.titan", T126_MAIN),
            (
                "titan.toml",
                "[pacote]\nnome = \"app\"\nprincipal = \"src/main.titan\"\n\n\
                 [modulos]\ncontador = \"src/contador.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .output()
        .expect("invoca titanc --alvo ambos");
    assert_never_panics(&output);
    assert!(
        output.status.success(),
        "titanc falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rust = Command::new(dir.join("app"))
        .output()
        .expect("executa ./app");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        "app: a;b;a;\na por último em 3\nzerado: []\n"
    );
    assert_eq!(rust.status.code(), Some(2));
    confere_no_node::<&str>(&dir, "app", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}


const T126_COPIA: &str = r#"record P
    nome: string
    n: integer
end

local xs: {integer} = {1, 2, 3}
local s = "a"
local p: P = {nome = "p", n = 1}
local m: {string: integer} = {}

function muda(): integer
    xs[1] = 100
    xs[#xs + 1] = 9
    s = "b"
    p.n = p.n + 10
    m["k"] = #xs
    return 0
end

function poe_em(v: {integer}, x: integer)
    v[#v + 1] = x
end

function main(args: {string}): integer
    print(s .. muda() .. s)
    xs = {1, 2, 3}
    local v = xs[1] + muda() + xs[1]
    print("" .. v .. " " .. #xs)
    xs = {1, 2, 3}
    print("" .. xs[muda() + 1] .. " " .. xs[1])
    print(p.nome .. p.n .. muda() .. p.n)
    xs = {1, 2, 3}
    local c = xs
    poe_em(c, muda())
    print("" .. #c .. " " .. #xs)
    match_teste()
    return #m
end

enum Cor
    Vermelho
    Azul(integer)
end

local cor: Cor = Azul(1)

function troca(): integer
    cor = Vermelho
    return 5
end

function match_teste()
    match cor with
        Vermelho then print("vermelho")
        Azul(n) then print("azul " .. n .. " " .. troca())
    end
    match cor with
        Vermelho then print("agora vermelho")
        Azul(n) then print("ainda azul")
    end
end
"#;

/// Uma expressão que lê variáveis de módulo e chama quem as muda (T126): cada
/// leitura vale no ponto em que é avaliada, o índice lê uma cópia tirada
/// antes da chamada, e o `match` sobre uma variável de módulo percorre uma
/// cópia. O mesmo resultado no binário Rust e no `node`.
#[test]
fn t126_leitura_de_estado_numa_expressao_com_chamada_le_uma_copia() {
    let dir = temp_dir("t126-copia");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("copia.titan");
    std::fs::write(&fonte, T126_COPIA).expect("grava o fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("copia")).output().expect("executa ./copia");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        "a0b
101 4
1 100
p31041
4 4
azul 1 5
agora vermelho
"
    );
    assert_eq!(rust.status.code(), Some(1));
    confere_no_node::<&str>(&dir, "copia", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}


const T127_WEB: &str = r#"import web

function pagina(n: integer): web.Resposta
    if n > 1 then
        return web.redireciona("/fim")
    end
    local r = web.html("<p>" .. n .. "</p>")
    r.define_cabecalho("cache-control", "no-store")
    return r
end

function main(args: {string}): integer
    local a = pagina(1)
    local b = pagina(2)
    print("a " .. a.status() .. ", b " .. b.status())
    local c = web.json(201, "[]")
    print("c " .. c:status())
    return 0
end
"#;

/// A capability `web` (T127) fora de um servidor: os tipos opacos, as
/// funções que montam a resposta e os métodos com receptor, pela ABI das
/// capabilities. O alvo JS a recusa: é do servidor.
#[test]
fn t127_capability_web_monta_respostas_e_o_alvo_js_a_recusa() {
    let dir = temp_dir("t127-web");
    let fonte = dir.join("resp.titan");
    std::fs::write(&fonte, T127_WEB).expect("grava o fonte");
    let output = Command::new(titanc_bin())
        .args(["--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("resp")).output().expect("executa ./resp");
    assert_eq!(String::from_utf8_lossy(&rust.stdout), "a 200, b 303
c 201
");
    assert_eq!(rust.status.code(), Some(0));

    let js = Command::new(titanc_bin())
        .args(["--alvo", "js", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&js);
    assert!(!js.status.success());
    assert!(
        String::from_utf8_lossy(&js.stderr)
            .contains("a capability 'web' (requisição e resposta HTTP) é do servidor e só existe no alvo Rust."),
        "{}",
        String::from_utf8_lossy(&js.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T130: o servidor gerado -------------------------------------------------

const T130_SERVIDOR: &str = r#"import web

record Nota
    texto: string  tamanho 1..10
    peso: integer  minimo 1, padrao 1
end

record Busca
    termo: string?
    limite: integer  padrao 2
end

local notas: {Nota} = {}

function exige_chave(req: web.Requisicao): web.Resposta?
    local chave? = req.cabecalho("x-chave")
    if chave ~= nil then
        if chave == "ok" then
            return nil
        end
    end
    return web.json(401, "{\"erro\":\"sem chave\"}")
end

function lista(busca: Busca): {Nota}
    local saida: {Nota} = {}
    for n in notas do
        if #saida < busca.limite then
            saida[#saida + 1] = n
        end
    end
    return saida
end

function cria(nota: Nota): Nota
    notas[#notas + 1] = nota
    return nota
end

function pega(i: integer): Nota?
    if i < 1 or i > #notas then
        return nil
    end
    return notas[i]
end

function quebra(i: integer): integer
    notas = {}
    return notas[i].peso
end

function apaga()
    notas = {}
end

function pagina(nome: string): string
    return "<p>" .. nome .. "</p>"
end

function vai(): web.Resposta
    return web.redireciona("/p/fim")
end

rotas api "/api"
    get "/notas" -> lista
    post "/notas" -> cria
    get "/notas/{i}" -> pega
    grupo "/admin" com exige_chave
        get "/quebra/{i}" -> quebra
        delete "/notas" -> apaga
    end
end

rotas web
    get "/p/{nome}" -> pagina
    get "/vai" -> vai
end
"#;

/// Uma requisição HTTP/1.1 crua ao servidor de teste: (status, cabeçalhos
/// em minúsculas, corpo).
fn http(
    endereco: &str,
    metodo: &str,
    caminho: &str,
    cabecalhos: &[(&str, &str)],
    corpo: &str,
) -> (u16, Vec<(String, String)>, String) {
    http_bytes(endereco, metodo, caminho, cabecalhos, corpo.as_bytes())
}

/// Um [`http`] com o corpo em bytes (o envio de um arquivo, T175).
fn http_bytes(
    endereco: &str,
    metodo: &str,
    caminho: &str,
    cabecalhos: &[(&str, &str)],
    corpo: &[u8],
) -> (u16, Vec<(String, String)>, String) {
    use std::io::{Read, Write};
    let mut conexao = std::net::TcpStream::connect(endereco).expect("conecta ao servidor");
    // O `host` de fora (T167) troca o do endereço.
    let host = cabecalhos.iter().find(|(n, _)| n.eq_ignore_ascii_case("host")).map_or(endereco, |(_, v)| *v);
    let mut pedido = format!(
        "{metodo} {caminho} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\ncontent-length: {}\r\n",
        corpo.len()
    );
    for (nome, valor) in cabecalhos.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("host")) {
        pedido.push_str(&format!("{nome}: {valor}\r\n"));
    }
    pedido.push_str("\r\n");
    conexao.write_all(pedido.as_bytes()).expect("envia");
    // O servidor pode responder (413) e fechar antes de ler o corpo todo.
    let _ = conexao.write_all(corpo);
    let mut resposta = Vec::new();
    conexao.read_to_end(&mut resposta).expect("lê a resposta");
    // T176: um corpo binário (uma imagem) também passa.
    let resposta = String::from_utf8_lossy(&resposta);
    let (cabeca, corpo) = resposta.split_once("\r\n\r\n").unwrap_or((&resposta, ""));
    let mut linhas = cabeca.lines();
    let status = linhas
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .expect("linha de status");
    let cabecalhos = linhas
        .filter_map(|l| l.split_once(": "))
        .map(|(n, v)| (n.to_ascii_lowercase(), v.to_string()))
        .collect();
    (status, cabecalhos, corpo.to_string())
}

fn cabecalho<'a>(cabecalhos: &'a [(String, String)], nome: &str) -> Option<&'a str> {
    cabecalhos.iter().find(|(n, _)| n == nome).map(|(_, v)| v.as_str())
}

/// O servidor sobe numa porta livre e é encerrado no fim, mesmo se o teste
/// falhar.
struct ServidorDeTeste {
    filho: std::process::Child,
    endereco: String,
}

impl ServidorDeTeste {
    fn subir(binario: &Path) -> Self {
        Self::subir_com(binario, &[])
    }

    /// Com variáveis de ambiente a mais (`TITAN_BANCO_URL`, T151).
    fn subir_com(binario: &Path, ambiente: &[(&str, &str)]) -> Self {
        use std::io::BufRead;
        let mut filho = Command::new(binario)
            .env("TITAN_ENDERECO", "127.0.0.1:0")
            .envs(ambiente.iter().copied())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("sobe o servidor");
        let mut linha = String::new();
        std::io::BufReader::new(filho.stdout.take().expect("stdout"))
            .read_line(&mut linha)
            .expect("lê a primeira linha");
        let endereco = linha
            .trim()
            .strip_prefix("Titan Web ouvindo em http://")
            .unwrap_or_else(|| panic!("primeira linha inesperada: {linha:?}"))
            .to_string();
        ServidorDeTeste { filho, endereco }
    }
}

/// O servidor não sobe com este ambiente: sai com 1 em até 20 s, sem dizer
/// que está ouvindo. Devolve o que ele escreveu no stderr.
fn nao_sobe(binario: &Path, ambiente: &[(&str, &str)]) -> String {
    use std::io::Read;
    let mut filho = Command::new(binario)
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .envs(ambiente.iter().copied())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("roda o servidor");
    let inicio = std::time::Instant::now();
    let status = loop {
        if let Some(s) = filho.try_wait().expect("espera") {
            break s;
        }
        if inicio.elapsed() > std::time::Duration::from_secs(20) {
            let _ = filho.kill();
            let _ = filho.wait();
            panic!("o servidor subiu com {ambiente:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (mut saida, mut erro) = (String::new(), String::new());
    filho.stdout.take().expect("stdout").read_to_string(&mut saida).expect("lê");
    filho.stderr.take().expect("stderr").read_to_string(&mut erro).expect("lê");
    assert!(status.code() == Some(1) && saida.is_empty(), "{ambiente:?}: {status} {saida} {erro}");
    erro
}

impl Drop for ServidorDeTeste {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

/// T130: um programa de arquivo único com `rotas` e estado vira um
/// servidor. `./app rotas` imprime a tabela; o servidor responde cada caso
/// da requisição com o status certo, e um erro de execução vira 500 sem
/// derrubar o servidor nem deixar o estado pela metade.
#[test]
fn t130_programa_com_rotas_vira_servidor_http() {
    let dir = temp_dir("t130-servidor");
    let fonte = dir.join("notas.titan");
    std::fs::write(&fonte, T130_SERVIDOR).expect("grava o fonte");
    let output = Command::new(titanc_bin())
        .args(["--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("notas");

    let tabela = Command::new(&binario).arg("rotas").output().expect("./notas rotas");
    assert_eq!(
        String::from_utf8_lossy(&tabela.stdout),
        "GET     /api/notas             lista\n\
         POST    /api/notas             cria\n\
         GET     /api/notas/{i}         pega\n\
         GET     /api/admin/quebra/{i}  quebra  (com exige_chave)\n\
         DELETE  /api/admin/notas       apaga  (com exige_chave)\n\
         GET     /p/{nome}              pagina\n\
         GET     /vai                   vai\n"
    );
    let errado = Command::new(&binario).arg("xyz").output().expect("./notas xyz");
    assert_eq!(errado.status.code(), Some(2));

    // T131: o documento OpenAPI das `rotas api`, fixado em snapshot
    // (`TITAN_ATUALIZA_SNAPSHOT=1` o regrava depois de uma mudança
    // conferida; o `openapi-spec-validator` aprovou esta versão).
    let openapi = Command::new(&binario).arg("openapi").output().expect("./notas openapi");
    assert!(openapi.status.success());
    let openapi = String::from_utf8(openapi.stdout).expect("UTF-8");
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/t131_openapi_notas.json");
    if std::env::var_os("TITAN_ATUALIZA_SNAPSHOT").is_some() {
        std::fs::write(&snapshot, &openapi).expect("grava o snapshot");
    }
    assert_eq!(openapi, std::fs::read_to_string(&snapshot).expect("lê o snapshot"));

    let s = ServidorDeTeste::subir(&binario);
    let e = s.endereco.as_str();
    let json = [("content-type", "application/json")];
    let chave = [("x-chave", "ok")];

    assert_eq!(http(e, "GET", "/_titan/saude", &[], "").2, "{\"status\":\"ok\"}");
    let (st, _, corpo) = http(e, "POST", "/api/notas", &json, "{\"texto\":\"a\"}");
    assert_eq!((st, corpo.as_str()), (200, "{\"peso\":1,\"texto\":\"a\"}"));
    http(e, "POST", "/api/notas", &json, "{\"texto\":\"b\",\"peso\":3}");
    http(e, "POST", "/api/notas", &json, "{\"texto\":\"c\"}");
    let (st, _, corpo) = http(e, "POST", "/api/notas", &json, "{\"texto\":\"\",\"peso\":0}");
    assert_eq!(st, 422);
    assert_eq!(
        corpo,
        "{\"erros\":{\"peso\":\"deve ser no mínimo 1\",\"texto\":\"deve ter entre 1 e 10 caracteres\"}}"
    );
    assert_eq!(http(e, "POST", "/api/notas", &json, "[1]").0, 400);
    // A query: o `padrao` do record vale quando o parâmetro não vem.
    assert_eq!(
        http(e, "GET", "/api/notas", &[], "").2,
        "[{\"peso\":1,\"texto\":\"a\"},{\"peso\":3,\"texto\":\"b\"}]"
    );
    assert_eq!(http(e, "GET", "/api/notas?limite=1", &[], "").2, "[{\"peso\":1,\"texto\":\"a\"}]");
    assert_eq!(http(e, "GET", "/api/notas?limite=um", &[], "").0, 422);
    assert_eq!(http(e, "GET", "/api/notas/2", &[], "").2, "{\"peso\":3,\"texto\":\"b\"}");
    assert_eq!(http(e, "GET", "/api/notas/9", &[], "").0, 404);
    assert_eq!(http(e, "GET", "/api/notas/x", &[], "").0, 404);
    // O middleware barra sem a chave; com ela, o erro de execução vira 500
    // com o id, e o estado volta ao de antes (as três notas seguem lá).
    assert_eq!(http(e, "GET", "/api/admin/quebra/1", &[], "").0, 401);
    let (st, cab, corpo) = http(e, "GET", "/api/admin/quebra/1", &chave, "");
    assert_eq!(st, 500);
    let id = cabecalho(&cab, "x-request-id").expect("id").to_string();
    assert_eq!(corpo, format!("{{\"erro\":\"erro interno\",\"id\":\"{id}\"}}"));
    assert_eq!(http(e, "GET", "/api/notas?limite=9", &[], "").2.matches("texto").count(), 3);
    // `rotas web`: `string` é HTML; `web.Resposta` sai como montada.
    let (st, cab, corpo) = http(e, "GET", "/p/ana", &[], "");
    assert_eq!((st, corpo.as_str()), (200, "<p>ana</p>"));
    assert_eq!(cabecalho(&cab, "content-type"), Some("text/html; charset=utf-8"));
    assert_eq!(cabecalho(&cab, "x-frame-options"), Some("DENY"));
    let (st, cab, _) = http(e, "GET", "/vai", &[], "");
    assert_eq!((st, cabecalho(&cab, "location")), (303, Some("/p/fim")));
    let (st, cab, _) = http(e, "DELETE", "/api/admin/notas", &chave, "");
    assert_eq!(st, 204);
    assert_eq!(cabecalho(&cab, "content-type"), None);
    assert_eq!(http(e, "GET", "/api/notas", &[], "").2, "[]");
    assert_eq!(http(e, "GET", "/nada", &[], "").0, 404);
    // O documento e a página que o lê, servidos pelo próprio binário.
    let (st, cab, corpo) = http(e, "GET", "/openapi.json", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("application/json")));
    assert_eq!(corpo, openapi);
    let (st, _, corpo) = http(e, "GET", "/docs", &[], "");
    assert_eq!(st, 200);
    assert!(corpo.contains("src=\"/docs/app.js\""), "{corpo}");
    assert_eq!(http(e, "GET", "/docs/app.js", &[], "").0, 200);
    drop(s);

    // O alvo JS recusa o programa: é um servidor.
    let js = Command::new(titanc_bin())
        .args(["--alvo", "js", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert!(!js.status.success());
    assert!(
        String::from_utf8_lossy(&js.stderr).contains("um programa com `rotas` é um servidor"),
        "{}",
        String::from_utf8_lossy(&js.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T131: um programa só com `rotas web` não tem documento OpenAPI — nem
/// `/openapi.json`, nem `/docs` —, e `./app openapi` diz por quê.
#[test]
fn t131_programa_so_com_rotas_web_nao_tem_openapi() {
    let dir = temp_dir("t131-web");
    let fonte = dir.join("site.titan");
    std::fs::write(
        &fonte,
        "function inicio(): string\n    return \"<h1>oi</h1>\"\nend\n\nrotas web\n    get \"/\" -> inicio\nend\n",
    )
    .expect("grava o fonte");
    let output = Command::new(titanc_bin())
        .args(["--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("site");
    let openapi = Command::new(&binario).arg("openapi").output().expect("./site openapi");
    assert_eq!(openapi.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&openapi.stderr),
        "este programa não tem `rotas api`, e só elas entram no documento OpenAPI.\n"
    );
    let s = ServidorDeTeste::subir(&binario);
    assert_eq!(http(&s.endereco, "GET", "/", &[], "").2, "<h1>oi</h1>");
    assert_eq!(http(&s.endereco, "GET", "/openapi.json", &[], "").0, 404);
    assert_eq!(http(&s.endereco, "GET", "/docs", &[], "").0, 404);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T136: componentes com template, em dois módulos, renderizados no Rust e
/// no `node` com o mesmo HTML — escape, URL perigoso, `{#se}` no atributo,
/// atributo booleano, `{#para}` com `{:vazio}`, filhos, evento e componente
/// de outro módulo (`<ui.Botao>`).
#[test]
fn t136_template_renderiza_igual_nos_dois_alvos() {
    let dir = temp_dir("t136-template");
    let arquivos: &[(&str, &str)] = &[
        (
            "titan.toml",
            "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\nui = \"src/ui/ui.titan\"\n",
        ),
        (
            "src/ui/ui.titan",
            "componente Botao\n    prop rotulo: string\n    prop primario: boolean  padrao false\n    visao \"botao.html\"\nend\n",
        ),
        ("src/ui/botao.html", "<button class=\"botao{#se primario} primario{/se}\">{rotulo}</button>"),
        (
            "src/app.titan",
            "import ui\n\nrecord Item\n    id: integer\n    nome: string\n    feito: boolean\nend\n\n\
             componente Base\n    prop titulo: string\n    visao \"base.html\"\nend\n\n\
             componente Lista\n    prop dono: string\n    prop itens: {Item}\n    prop site: string\n\
             \x20   estado cliques: integer = #itens\n    function conta()\n        cliques = cliques + 1\n    end\n\
             \x20   visao \"lista.html\"\nend\n\n\
             function main(args: {string}): integer\n\
             \x20   print(titan_render_lista({dono = \"Ana <&>\", site = \"javascript:alert(1)\", itens = {{id = 1, nome = \"<script>x</script>\", feito = true}, {id = 2, nome = \"pão \\\"bom\\\"\", feito = false}}}, \"\"))\n\
             \x20   print(titan_render_lista({dono = \"Bia\", site = \"https://x.com\", itens = {}}, \"\"))\n\
             \x20   return 0\nend\n",
        ),
        (
            "src/base.html",
            "<!doctype html>\n<title>{titulo}</title>\n<main>{@filhos}</main>",
        ),
        (
            "src/lista.html",
            "<!-- some do HTML -->\n<Base titulo=\"De {dono}\"><h1>{dono}: {#itens}</h1>\n<ul>{#para i em itens}<li class=\"{#se i.feito}feito{:senao}pendente{/se}\"><a href=\"/i/{i.id}\">{i.nome}</a><input type=\"checkbox\" checked={i.feito} disabled></li>{:vazio}<li>nada</li>{/para}</ul>\n<a href={site}>site</a><button onclick={conta}>{cliques}</button><ui.Botao rotulo=\"ok\" primario /></Base>",
        ),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("site")).output().expect("executa ./site");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        // A quebra de linha depois do comentário fica: só o comentário some.
        "\n<!doctype html>\n<title>De Ana &lt;&amp;&gt;</title>\n<main><h1>Ana &lt;&amp;&gt;: 2</h1>\n\
         <ul><li class=\"feito\"><a href=\"/i/1\">&lt;script&gt;x&lt;/script&gt;</a><input type=\"checkbox\" checked disabled></li>\
         <li class=\"pendente\"><a href=\"/i/2\">pão &quot;bom&quot;</a><input type=\"checkbox\" disabled></li></ul>\n\
         <a href=\"#\">site</a><button data-t-click=\"conta\">2</button><button class=\"botao primario\">ok</button></main>\n\
         \n<!doctype html>\n<title>De Bia</title>\n<main><h1>Bia: 0</h1>\n<ul><li>nada</li></ul>\n\
         <a href=\"https://x.com\">site</a><button data-t-click=\"conta\">0</button><button class=\"botao primario\">ok</button></main>\n"
    );
    confere_no_node::<&str>(&dir, "site", &[], None, &rust);

    // Um erro de tipo numa expressão do template sai com o caminho e a
    // posição do `.html`, e nos termos do template.
    std::fs::write(dir.join("src/ui/botao.html"), "<button>{rotulo}\n  {primario}</button>").expect("grava");
    let output = Command::new(titanc_bin())
        .args(["--emit-rust", "--manifesto"])
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("erro de tipo (linha 2, coluna 4): em '")
            && erro.contains("botao.html': `{...}` mostra string, integer, float, decimal, data ou data_hora, e esta expressão é boolean"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T190: o controlador que devolve `web.Resposta?` (o `nil` dá 404), e o
/// `{@erro id}` do formulário de excluir, que não tem campo nenhum: sem
/// JavaScript, a página volta com a mensagem no lugar dele.
#[test]
fn t190_resposta_opcional_e_o_erro_do_registro() {
    let dir = temp_dir("t190-resposta");
    std::fs::create_dir_all(&dir).expect("cria");
    std::fs::write(dir.join("item.html"), "<form acao={rota(\"remove\", n)}>{@erro id}<button>x</button></form>").expect("grava");
    let fonte = "import web\n\ncomponente Item\n    prop n: integer\n    visao \"item.html\"\nend\n\n\
                 function mostra(id: integer): Item\n    return {n = id}\nend\n\n\
                 function remove(id: integer): web.Resposta?\n    if id == 1 then\n        return web.invalido({[\"id\"] = \"está em uso\"})\n    end\n\
                 \x20   if id == 2 then\n        return web.redireciona(\"/fim\")\n    end\n    return nil\nend\n\n\
                 rotas web\n    get \"/i/{id}\" -> mostra\n    delete \"/i/{id}\" -> remove\nend\n";
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t190 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let mut cookie = String::new();
    let pagina = |cookie: &mut String, n: i32| {
        let (status, cab, corpo) = http(e, "GET", &format!("/i/{n}"), &[("cookie", cookie.as_str())], "");
        assert_eq!(status, 200, "{corpo}");
        if let Some(c) = cookie_da_sessao(&cab) {
            *cookie = valor_do_cookie(&c);
        }
        corpo
    };
    for (n, status, destino) in [(1, 303, Some("/i/1")), (2, 303, Some("/fim")), (3, 404, None)] {
        let token = csrf_da_pagina(&pagina(&mut cookie, n));
        let corpo = format!("_metodo=DELETE&_csrf={token}&_volta=/i/{n}");
        let cabecalhos = [("cookie", cookie.as_str()), ("content-type", "application/x-www-form-urlencoded")];
        let (obtido, cab, _) = http(e, "POST", &format!("/i/{n}"), &cabecalhos, &corpo);
        assert_eq!((obtido, location(&cab)), (status, destino), "{n}");
        if n == 1 {
            cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("o cookie com o erro"));
            let html = pagina(&mut cookie, 1);
            assert!(html.contains("id=\"titan-erro-id\" role=\"alert\">está em uso</span>"), "{html}");
        }
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T190: `{x}` de um opcional num template: o `nil` não escreve nada, no
/// texto, no atributo e no URL, igual no Rust e no Node. O opcional que não
/// se mostra (um `boolean?`) segue recusado, e fora do template também.
#[test]
fn t190_opcional_no_template() {
    let dir = temp_dir("t190-opcional");
    std::fs::create_dir_all(&dir).expect("cria");
    std::fs::write(dir.join("titan.toml"), "[pacote]\nnome = \"ficha\"\nprincipal = \"ficha.titan\"\n").expect("grava");
    let html = "<p title=\"n: {p.nome}\">{p.nome}|{p.idade}|{p.nota}|{p.saldo}|{p.dia}|{apelido}</p><a href={p.site}>x</a>\
                <input value={p.idade}>";
    std::fs::write(dir.join("ficha.html"), html).expect("grava");
    let fonte = "record Pessoa\n    nome: string?\n    idade: integer?\n    nota: float?\n    saldo: decimal?\n    dia: data?\n    site: string?\n\
                 \x20   ativa: boolean?\nend\n\ncomponente Ficha\n    prop p: Pessoa\n    prop apelido: string?\n    visao \"ficha.html\"\nend\n\n\
                 function main(args: {string}): integer\n\
                 \x20   print(titan_render_ficha({apelido = \"Zé\", p = {nome = \"<Ana>\", idade = 0, nota = 1.5, saldo = 8.50, dia = \"2026-12-22\", site = \"javascript:x\", ativa = true}}, \"\"))\n\
                 \x20   print(titan_render_ficha({apelido = nil, p = {nome = nil, idade = nil, nota = nil, saldo = nil, dia = nil, site = nil, ativa = nil}}, \"\"))\n\
                 \x20   return 0\nend\n";
    std::fs::write(dir.join("ficha.titan"), fonte).expect("grava");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("ficha")).output().expect("executa ./ficha");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        "<p title=\"n: &lt;Ana&gt;\">&lt;Ana&gt;|0|1.5|8.50|2026-12-22|Zé</p><a href=\"#\">x</a><input value=\"0\">\n\
         <p title=\"n: \">|||||</p><a href=\"\">x</a><input value=\"\">\n"
    );
    confere_no_node::<&str>(&dir, "ficha", &[], None, &rust);

    let recusa = |html: &str, fonte: &str, esperado: &str| {
        std::fs::write(dir.join("ficha.html"), html).expect("grava");
        std::fs::write(dir.join("ficha.titan"), fonte).expect("grava");
        let output = Command::new(titanc_bin()).args(["--emit-rust", "--manifesto"]).arg(&dir).output().expect("invoca titanc");
        assert_never_panics(&output);
        let erro = String::from_utf8_lossy(&output.stderr);
        assert!(erro.contains(esperado), "esperava {esperado:?} em {erro}");
    };
    recusa("<p>{p.ativa}</p>", fonte, "e esta expressão é boolean? (um boolean vai num `{#se}`)");
    recusa("<p>{\"a\" .. p.nome}</p>", fonte, "este valor é string? e pode ser nil");
    let soma = fonte.replacen("    return 0", "    local n: string? = nil\n    print(n .. \"\")\n    return 0", 1);
    recusa(html, &soma, "'n' é string? e pode ser nil");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T137: uma rota `web` que devolve um componente responde a página que o
/// servidor desenha — texto do usuário escapado, `nil` → 404 e um erro no
/// template → 500 sem derrubar o servidor.
#[test]
fn t137_rota_web_devolve_componente_desenhado_no_servidor() {
    let dir = temp_dir("t137-pagina");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    std::fs::write(
        dir.join("pagina.html"),
        "<!doctype html><title>{titulo}</title><h1>Olá, {nome}!</h1><p>{itens[indice]}</p>",
    )
    .expect("grava o template");
    let fonte = dir.join("site.titan");
    std::fs::write(
        &fonte,
        "componente Pagina\n    prop titulo: string\n    prop nome: string\n    prop itens: {string}\n\
         \x20   prop indice: integer  padrao 1\n    visao \"pagina.html\"\nend\n\n\
         function ola(nome: string): Pagina\n    return {titulo = \"Saudação\", nome = nome, itens = {\"um\"}}\nend\n\n\
         function talvez(n: integer): Pagina?\n    if n > 0 then\n        return {titulo = \"N\", nome = \"n\" .. n, itens = {\"x\"}}\n    end\n    return nil\nend\n\n\
         function falha(): Pagina\n    return {titulo = \"x\", nome = \"x\", itens = {\"a\"}, indice = 5}\nend\n\n\
         rotas web\n    get \"/ola/{nome}\" -> ola\n    get \"/talvez/{n}\" -> talvez\n    get \"/falha\" -> falha\nend\n",
    )
    .expect("grava o fonte");
    let output = Command::new(titanc_bin()).arg("--out").arg(&dir).arg(&fonte).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (st, cab, corpo) = http(e, "GET", "/ola/Ana", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("text/html; charset=utf-8")));
    assert_eq!(corpo, "<!doctype html><title>Saudação</title><h1>Olá, Ana!</h1><p>um</p>");
    let (_, _, corpo) = http(e, "GET", "/ola/%3Cscript%3Ealert(1)%3C%2Fscript%3E", &[], "");
    assert!(corpo.contains("<h1>Olá, &lt;script&gt;alert(1)&lt;/script&gt;!</h1>"), "{corpo}");
    assert_eq!(http(e, "GET", "/talvez/2", &[], "").2, "<!doctype html><title>N</title><h1>Olá, n2!</h1><p>x</p>");
    assert_eq!(http(e, "GET", "/talvez/0", &[], "").0, 404);
    let (st, _, corpo) = http(e, "GET", "/falha", &[], "");
    assert_eq!(st, 500);
    assert!(corpo.starts_with("{\"erro\":\"erro interno\""), "{corpo}");
    // O servidor segue de pé depois do erro no template.
    assert_eq!(http(e, "GET", "/ola/Bia", &[], "").0, 200);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T138: o oráculo de render. O programa de
/// `crates/titan-cliente/oraculo/render` desenha 300 páginas com props
/// pseudoaleatórias (texto com `<&"'>`, URLs perigosos, listas vazias,
/// atributos booleanos, componente dentro de componente) e as mesmas
/// páginas depois de dois eventos. O binário Rust e o Node imprimem o mesmo
/// texto, e o `oraculo.mjs` confere que o runtime do navegador, num DOM
/// mínimo, deixa no DOM exatamente essas páginas: montando por cima do HTML
/// do servidor sem trocar nó, montando por cima de outra página e depois de
/// cada clique.
#[test]
fn t138_oraculo_de_render() {
    if !node_disponivel() {
        return;
    }
    let origem = Path::new(env!("CARGO_MANIFEST_DIR")).join("../titan-cliente/oraculo/render");
    let dir = temp_dir("t138-oraculo");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    for arquivo in ["titan.toml", "render.titan", "painel.titan", "painel.html", "etiqueta.html"] {
        std::fs::copy(origem.join(arquivo), dir.join(arquivo)).expect("copia o programa do oráculo");
    }
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("render")).output().expect("executa ./render");
    assert!(rust.status.success());
    confere_no_node::<&str>(&dir, "render", &[], None, &rust);
    std::fs::write(dir.join("rust.txt"), &rust.stdout).expect("grava a saída do Rust");
    let oraculo = Command::new("node")
        .arg(origem.join("oraculo.mjs"))
        .arg(dir.join("build/render/cliente/src"))
        .arg(dir.join("rust.txt"))
        .output()
        .expect("executa o oráculo");
    assert!(
        oraculo.status.success(),
        "o oráculo de render achou diferença:\n{}",
        String::from_utf8_lossy(&oraculo.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&oraculo.stdout),
        "oráculo de render: 300 sementes, iguais nos dois alvos e no DOM\n"
    );

    // Um map num `{#para}` do template é recusado: a ordem dele não é a
    // mesma nos dois alvos, e a página mudaria ao ser montada.
    std::fs::write(
        dir.join("etiqueta.html"),
        "<span>{texto}</span>\n<ul>{#para k, v em {[\"a\"] = 1}}<li>{k}</li>{/para}</ul>",
    )
    .expect("grava");
    let output = Command::new(titanc_bin()).args(["--emit-rust", "--manifesto"]).arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("(linha 2, coluna 20): em '")
            && erro.contains("etiqueta.html': `{#para k, v em ...}` percorre um map"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T139: telas. Uma loja de dois módulos com duas telas (`como tela`): uma
/// com layout de documento inteiro, outra só um fragmento, e um módulo de
/// modelos com uma função só do servidor. Confere:
/// - a página com o envelope (módulo, componente e props) e o runtime no
///   `<head>`, com o texto do usuário escapado dentro do JSON;
/// - o envelope quando o navegador pede (`Accept`), 404 no `nil`, e 204 numa
///   rota que não é tela;
/// - o cliente servido em `/_titan/`: só a fatia (sem o módulo principal,
///   sem a função só do servidor, sem o `io.js`);
/// - que o navegador, a partir do envelope, desenha a mesma página que o
///   servidor (no Node, com o `tela.js` e os módulos gerados).
#[test]
fn t139_telas_servidas_com_envelope_e_cliente() {
    let dir = temp_dir("t139-loja");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", r#"[pacote]
nome = "loja"
principal = "src/app.titan"

[modulos]
modelos = "src/modelos.titan"
telas = "src/telas.titan"
"#),
        ("src/modelos.titan", r#"record Produto
    id: integer
    nome: string
    preco: float
end

function formata(preco: float): string
    return "R$ " .. preco
end

-- Só do servidor: nenhuma tela alcança.
function segredo(): string
    return "chave-do-servidor"
end
"#),
        ("src/telas.titan", r#"import modelos

componente Layout
    prop titulo: string
    visao "layout.html"
end

componente Inicio
    prop titulo: string
    prop produtos: {modelos.Produto}
    estado cliques: integer = 0
    function conta()
        cliques = cliques + 1
    end
    visao "inicio.html"
end

componente Detalhe
    prop produto: modelos.Produto
    visao "detalhe.html"
end
"#),
        ("src/layout.html", r#"<!doctype html>
<html lang="pt-BR"><head><meta charset="utf-8"><title>{titulo}</title></head>
<body><nav><a href="/">Início</a> <a href="/sobre">Sobre</a></nav><main>{@filhos}</main></body></html>
"#),
        ("src/inicio.html", r#"<Layout titulo={titulo}><h1>{titulo}</h1><ul>{#para p em produtos}<li><a href="/p/{p.id}">{p.nome}</a> {modelos.formata(p.preco)}</li>{/para}</ul><button onclick={conta}>{cliques}</button></Layout>
"#),
        ("src/detalhe.html", r#"<h1>{produto.nome}</h1><p>{modelos.formata(produto.preco)}</p><a href="/">voltar</a>
"#),
        ("src/app.titan", r#"import modelos
import telas

function catalogo(): {modelos.Produto}
    return {{id = 1, nome = "Café </script>", preco = 12.5}, {id = 2, nome = "Pão & cia", preco = 3.0}}
end

function inicio(): telas.Inicio
    -- O servidor usa a função só dele; o navegador não a recebe.
    if modelos.segredo() == "" then
        return {titulo = "", produtos = {}}
    end
    return {titulo = "Loja <&>", produtos = catalogo()}
end

function detalhe(id: integer): telas.Detalhe?
    for p in catalogo() do
        if p.id == id then
            return {produto = p}
        end
    end
    return nil
end

function sobre(): string
    return "<p>sobre</p>"
end

rotas web
    get "/" -> inicio como tela
    get "/p/{id}" -> detalhe como tela
    get "/sobre" -> sobre
end

rotas api
    get "/api/produtos" -> catalogo
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let output = Command::new(titanc_bin())
        .arg("--manifesto")
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let cliente = dir.join("build/loja/cliente/src");
    let mut gerados: Vec<String> = std::fs::read_dir(&cliente)
        .expect("lê o cliente")
        .map(|e| e.expect("entrada").file_name().to_string_lossy().into_owned())
        .collect();
    gerados.sort();
    assert_eq!(gerados, ["modelos.js", "telas.js", "titan"]);
    let modelos = std::fs::read_to_string(cliente.join("modelos.js")).expect("lê modelos.js");
    assert!(modelos.contains("export function titan_formata") && !modelos.contains("segredo"), "{modelos}");

    const PROPS: &str = "application/vnd.titan.props+json";
    let s = ServidorDeTeste::subir(&dir.join("loja"));
    let e = &s.endereco;
    let envelope = "{\"modulo\":\"telas.js\",\"componente\":\"Inicio\",\"props\":{\"produtos\":[{\"id\":1,\"nome\":\"Café </script>\",\"preco\":12.5},{\"id\":2,\"nome\":\"Pão & cia\",\"preco\":3.0}],\"titulo\":\"Loja <&>\"}}";
    let corpo_inicio = "<body><nav><a href=\"/\">Início</a> <a href=\"/sobre\">Sobre</a></nav><main><h1>Loja &lt;&amp;&gt;</h1><ul><li><a href=\"/p/1\">Café &lt;/script&gt;</a> R$ 12.5</li><li><a href=\"/p/2\">Pão &amp; cia</a> R$ 3</li></ul><button data-t-click=\"conta\">0</button></main></body></html>\n\n";
    let cabeca = format!(
        "<script type=\"application/json\" id=\"titan-tela\">{}</script><script type=\"module\" src=\"/_titan/titan/tela.js\"></script>",
        envelope.replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026")
    );
    let (st, cab, pagina) = http(e, "GET", "/", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("text/html; charset=utf-8")));
    assert_eq!(
        sem_o_que_o_dist_injeta(&pagina),
        format!("<!doctype html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\"><title>Loja &lt;&amp;&gt;</title>{cabeca}</head>\n{corpo_inicio}")
    );
    let (st, cab, corpo) = http(e, "GET", "/", &[("accept", PROPS)], "");
    assert_eq!((st, cabecalho(&cab, "content-type"), corpo.as_str()), (200, Some(PROPS), envelope));
    let (_, _, detalhe) = http(e, "GET", "/p/2", &[], "");
    assert!(detalhe.starts_with("<!doctype html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\">"), "{detalhe}");
    assert!(detalhe.ends_with("</head><body><h1>Pão &amp; cia</h1><p>R$ 3</p><a href=\"/\">voltar</a>\n</body></html>"), "{detalhe}");
    assert_eq!(http(e, "GET", "/p/9", &[], "").0, 404);
    assert_eq!(http(e, "GET", "/p/9", &[("accept", PROPS)], "").0, 404);
    assert_eq!(http(e, "GET", "/sobre", &[("accept", PROPS)], "").0, 204);
    assert_eq!(http(e, "GET", "/api/produtos", &[("accept", PROPS)], "").0, 204);
    assert_eq!(http(e, "GET", "/sobre", &[], "").2, "<p>sobre</p>");
    for (caminho, status) in [
        ("/_titan/telas.js", 200),
        ("/_titan/modelos.js", 200),
        ("/_titan/titan/tela.js", 200),
        ("/_titan/titan/componente.js", 200),
        ("/_titan/loja.js", 404),
        ("/_titan/titan/io.js", 404),
        ("/_titan/../Cargo.toml", 404),
    ] {
        let (st, cab, _) = http(e, "GET", caminho, &[], "");
        assert_eq!(st, status, "{caminho}");
        if status == 200 {
            assert_eq!(cabecalho(&cab, "content-type"), Some("text/javascript; charset=utf-8"));
        }
    }
    drop(s);

    // O navegador, a partir do envelope, desenha a mesma página (sem o que o
    // servidor injeta no `<head>`).
    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(cliente.join("titan/tela.js"))
            .arg(envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        assert_eq!(String::from_utf8_lossy(&js.stdout), sem_o_que_o_dist_injeta(&pagina).replace(&cabeca, ""));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// T140: ilhas. Um `<Contador carregar=...>` (componente com eventos) numa
/// tela e numa página SSR comum: o servidor desenha `<titan-ilha>` (já uma
/// raiz, com o módulo, o componente e as props em JSON) e o `ilha.js`; o
/// cliente leva o `Contador` (raiz) e a tela, e o Node, a partir do
/// envelope da tela, desenha a mesma página, ilha inclusive. Sem `carregar`,
/// o componente com eventos dentro de outro template é erro de compilação.
#[test]
fn t140_ilhas_na_tela_e_na_pagina_ssr() {
    let dir = temp_dir("t140-ilhas");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", r#"[pacote]
nome = "site"
principal = "src/app.titan"

[modulos]
telas = "src/telas.titan"
"#),
        ("src/telas.titan", r#"componente Contador
    prop inicio: integer
    prop rotulo: string  padrao "cliques"
    estado n: integer = inicio
    function soma()
        n = n + 1
    end
    visao "contador.html"
end

componente Inicio
    prop titulo: string
    prop n: integer
    visao "inicio.html"
end

componente Sobre
    prop texto: string
    visao "sobre.html"
end
"#),
        ("src/contador.html", r#"<button onclick={soma}>{rotulo}: {n}</button>
"#),
        ("src/inicio.html", r#"<h1>{titulo}</h1><Contador inicio={n} rotulo="a <b>" carregar="interacao" /><p>fim</p>
"#),
        ("src/sobre.html", r#"<p>{texto}</p><Contador inicio={7} carregar="visivel" />
"#),
        ("src/app.titan", r#"import telas

function inicio(): telas.Inicio
    return {titulo = "Olá", n = 2}
end

function sobre(): telas.Sobre
    return {texto = "sobre"}
end

rotas web
    get "/" -> inicio como tela
    get "/sobre" -> sobre
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let compila = || {
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc")
    };
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let telas = std::fs::read_to_string(dir.join("build/site/cliente/src/telas.js")).expect("lê telas.js");
    for trecho in ["export class ContadorInstancia", "static titan_soma(", "export function titan_titan_render_inicio("] {
        assert!(telas.contains(trecho), "faltou {trecho}:\n{telas}");
    }
    // `Sobre` não é tela nem ilha: o record vai (é dado), o render não.
    assert!(!telas.contains("titan_render_sobre"), "{telas}");

    let ilha = |inicio: i64, rotulo: &str, gatilho: &str| {
        format!(
            "<titan-ilha data-titan-raiz=\"\" modulo=\"telas.js\" componente=\"Contador\" carregar=\"{gatilho}\" \
             data-props=\"{{&quot;inicio&quot;:{inicio},&quot;rotulo&quot;:&quot;{}&quot;}}\"><button data-t-click=\"soma\">{}: {inicio}</button>\n\
             </titan-ilha><script type=\"module\" src=\"/_titan/titan/ilha.js\"></script>",
            rotulo.replace('<', "&lt;").replace('>', "&gt;"),
            rotulo.replace('<', "&lt;").replace('>', "&gt;")
        )
    };
    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (_, _, pagina) = http(e, "GET", "/", &[], "");
    let corpo = format!("<h1>Olá</h1>{}<p>fim</p>\n", ilha(2, "a <b>", "interacao"));
    assert!(pagina.ends_with(&format!("<body>{corpo}</body></html>")), "{pagina}");
    let (_, _, sobre) = http(e, "GET", "/sobre", &[], "");
    assert_eq!(sobre, format!("<p>sobre</p>{}\n", ilha(7, "cliques", "visivel")));
    let (st, cab, _) = http(e, "GET", "/_titan/titan/ilha.js", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("text/javascript; charset=utf-8")));
    let (_, _, envelope) = http(e, "GET", "/", &[("accept", "application/vnd.titan.props+json")], "");
    drop(s);

    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/site/cliente/src/titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        assert_eq!(String::from_utf8_lossy(&js.stdout), corpo);
    }

    // O `Contador` responde a eventos: sem `carregar`, não compila.
    std::fs::write(dir.join("src/inicio.html"), "<h1>{titulo}</h1>\n  <Contador inicio={n} />").expect("grava");
    let output = compila();
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("(linha 2, coluna 3): em '")
            && erro.contains("inicio.html': o componente `<Contador>` responde a eventos, e dentro de outro template ele só funciona como ilha"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T141: CSS com escopo. Dois componentes com a mesma classe (`.titulo`),
/// um documento inteiro como tela e um fragmento: cada elemento sai com a
/// classe do seu componente (os filhos passados com a de quem os escreveu),
/// o `estilo.css` reúne o CSS reescrito, servido como `text/css`, e o
/// `<link>` vai só no `<head>` do documento. O render do Node a partir do
/// envelope sai com as mesmas classes. CSS inválido e `estilo` sem `visao`
/// são erros de compilação.
#[test]
fn t141_css_com_escopo() {
    let dir = temp_dir("t141-css");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", r#"[pacote]
nome = "site"
principal = "src/app.titan"

[modulos]
ui = "src/ui.titan"
"#),
        ("src/ui.titan", r#"componente Cartao
    prop titulo: string
    visao "cartao.html"
    estilo "cartao.css"
end

componente Inicio
    prop nome: string
    visao "inicio.html"
    estilo "inicio.css"
end
"#),
        ("src/cartao.html", r#"<section class="cartao"><h2 class="titulo">{titulo}</h2>{@filhos}</section>
"#),
        ("src/cartao.css", r#".titulo { color: crimson } .cartao { & p { margin: 0 } }
"#),
        ("src/inicio.html", r#"<!doctype html>
<html lang="pt-BR"><head><meta charset="utf-8"><title>Início</title></head>
<body><h1 class="titulo">Olá, {nome}</h1><Cartao titulo="Um"><p>dentro</p></Cartao></body></html>
"#),
        ("src/inicio.css", r#".titulo { color: navy; user-select: none } body { margin: 0 }
"#),
        ("src/app.titan", r#"import ui

function inicio(): ui.Inicio
    return {nome = "Ana"}
end

function cartao(): ui.Cartao
    return {titulo = "Só"}
end

rotas web
    get "/" -> inicio como tela
    get "/cartao" -> cartao
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let compila = || {
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc")
    };
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // As classes de escopo são estáveis: o hash de `ui.Cartao` e de `ui.Inicio`.
    let (c, i) = ("t-xdz795a", "t-sptj08u");
    let css = std::fs::read_to_string(dir.join("build/site/cliente/src/estilo.css")).expect("lê estilo.css");
    assert_eq!(
        css,
        format!(
            ".titulo.{c}{{color:#dc143c}}.cartao.{c} p.{c}{{margin:0}}\n\
             .titulo.{i}{{color:navy;-webkit-user-select:none;user-select:none}}body.{i}{{margin:0}}\n"
        )
    );

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (_, _, pagina) = http(e, "GET", "/", &[], "");
    let corpo = format!(
        "<body class=\"{i}\"><h1 class=\"titulo {i}\">Olá, Ana</h1><section class=\"cartao {c}\">\
         <h2 class=\"titulo {c}\">Um</h2><p class=\"{i}\">dentro</p></section>\n</body></html>\n"
    );
    assert!(pagina.starts_with(&format!("<!doctype html>\n<html lang=\"pt-BR\" class=\"{i}\"><head>")), "{pagina}");
    assert!(
        sem_o_que_o_dist_injeta(&pagina)
            .contains("<title>Início</title><link rel=\"stylesheet\" href=\"/_titan/estilo.css\"><script type=\"application/json\""),
        "{pagina}"
    );
    assert!(pagina.ends_with(&corpo), "{pagina}");
    // O fragmento sai como está, sem `<link>`.
    let (_, _, fragmento) = http(e, "GET", "/cartao", &[], "");
    assert_eq!(fragmento, format!("<section class=\"cartao {c}\"><h2 class=\"titulo {c}\">Só</h2></section>\n"));
    let (st, cab, servido) = http(e, "GET", "/_titan/estilo.css", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("text/css; charset=utf-8")));
    assert_eq!(servido, css);
    let (_, _, envelope) = http(e, "GET", "/", &[("accept", "application/vnd.titan.props+json")], "");
    drop(s);

    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/site/cliente/src/titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        let no_node = String::from_utf8_lossy(&js.stdout).to_string();
        assert!(no_node.ends_with(&corpo), "{no_node}");
    }

    // CSS inválido: o erro aponta o `.css`.
    std::fs::write(dir.join("src/cartao.css"), ".titulo { color: crimson }\n}").expect("grava");
    let output = compila();
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(erro.contains("(linha 2, coluna ") && erro.contains("cartao.css': CSS inválido:"), "{erro}");

    // `estilo` sem `visao`.
    std::fs::write(dir.join("src/cartao.css"), ".titulo { color: crimson }").expect("grava");
    let ui = std::fs::read_to_string(dir.join("src/ui.titan")).expect("lê");
    std::fs::write(dir.join("src/ui.titan"), format!("{ui}\ncomponente Solto\n    prop x: integer\n    estilo \"cartao.css\"\nend\n"))
        .expect("grava");
    let output = compila();
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("(linha 15, coluna 12)") && erro.contains("o `estilo` vale para os elementos do template do componente 'Solto'"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A página sem o que o `dist/` (T142) acrescenta: o importmap, as
/// pré-cargas, o `integrity` e o hash nos nomes (`tela.3fa9c1d20b.js` →
/// `tela.js`). Os
/// testes das telas, ilhas e CSS conferem o resto sem depender dos hashes.
fn sem_o_que_o_dist_injeta(html: &str) -> String {
    let mut s = html.to_string();
    while let Some(i) = s.find("<script type=\"importmap\">") {
        let fim = s[i..].find("</script>").expect("fecha o importmap") + i + "</script>".len();
        s.replace_range(i..fim, "");
    }
    while let Some(i) = s.find("<link rel=\"modulepreload\"") {
        let fim = s[i..].find('>').expect("fecha o link") + i + 1;
        s.replace_range(i..fim, "");
    }
    while let Some(i) = s.find(" integrity=\"sha256-") {
        let fim = i + 12 + s[i + 12..].find('"').expect("fecha o atributo") + 1;
        s.replace_range(i..fim, "");
    }
    // `.` + 10 dígitos hexadecimais + `.js`/`.css`.
    let mut saida = String::new();
    let mut resto = s.as_str();
    while let Some(i) = resto.find('.') {
        let depois = &resto[i + 1..];
        let hash = depois.len() > 11
            && depois.as_bytes()[..10].iter().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            && (depois[10..].starts_with(".js") || depois[10..].starts_with(".css"));
        saida.push_str(&resto[..=i]);
        resto = if hash { &depois[11..] } else { depois };
    }
    saida.push_str(resto);
    saida
}

/// T142: o build do cliente para produção. Uma tela com CSS e uma ilha, e
/// um `publico/`:
/// - o `dist/` tem cada arquivo minificado com o hash do conteúdo no nome,
///   só o runtime alcançado e o `manifesto.json` que bate com ele;
/// - o runtime de uma tela (e o de uma ilha) cabe em 10 KB com gzip;
/// - a página leva o importmap do manifesto, a CSP libera exatamente esse
///   bloco (`'sha256-...'` conferido aqui) e a tela pré-carrega o que usa;
/// - o nome com hash vem com cache imutável, o simples com ETag (e `304`);
/// - o `publico/` é servido com o tipo certo, sem os ocultos;
/// - o JS minificado, no Node, desenha a mesma página que o servidor.
#[test]
fn t142_build_do_cliente_para_producao() {
    use base64::Engine;
    use sha2::Digest;

    let dir = temp_dir("t142-dist");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\nui = \"src/ui.titan\"\n"),
        (
            "src/ui.titan",
            "componente Contador\n    prop inicio: integer\n    estado n: integer = inicio\n    function soma()\n        n = n + 1\n    end\n    \
             visao \"contador.html\"\nend\n\ncomponente Inicio\n    prop nome: string\n    visao \"inicio.html\"\n    estilo \"inicio.css\"\nend\n",
        ),
        ("src/contador.html", "<button onclick={soma}>{n}</button>"),
        (
            "src/inicio.html",
            "<!doctype html>\n<html lang=\"pt-BR\"><head><meta charset=\"utf-8\"><title>Início</title></head>\n\
             <body><h1 class=\"titulo\">Olá, {nome}</h1><Contador inicio={2} carregar=\"visivel\" /></body></html>\n",
        ),
        ("src/inicio.css", ".titulo { color: navy }"),
        (
            "src/app.titan",
            "import ui\n\nfunction inicio(): ui.Inicio\n    return {nome = \"Ana\"}\nend\n\nrotas web\n    get \"/\" -> inicio como tela\nend\n",
        ),
        ("publico/img/logo.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        ("publico/robots.txt", "User-agent: *\n"),
        ("publico/.segredo", "não sai"),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let output = Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // O `dist/` e o manifesto.
    let dist = dir.join("build/site/cliente/dist");
    let manifesto = std::fs::read_to_string(dist.join("manifesto.json")).expect("lê o manifesto");
    let mut versoes: Vec<(String, String)> = Vec::new();
    let bloco = &manifesto[manifesto.find("\"arquivos\": {").expect("arquivos")..manifesto.find("\"importmap\"").expect("importmap")];
    for linha in bloco.lines().skip(1) {
        if let Some((nome, versao)) = linha.trim().trim_end_matches(',').split_once(": ")
            && nome.starts_with('"')
        {
            versoes.push((nome.trim_matches('"').to_string(), versao.trim_matches('"').to_string()));
        }
    }
    let nomes: Vec<&str> = versoes.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        nomes,
        [
            "estilo.css",
            "titan/codifica.js",
            "titan/componente.js",
            "titan/ilha.js",
            "titan/nucleo.js",
            "titan/props.js",
            "titan/tela.js",
            "ui.js"
        ],
        "{manifesto}"
    );
    for (nome, versao) in &versoes {
        let conteudo = std::fs::read(dist.join(versao)).unwrap_or_else(|e| panic!("{versao}: {e}"));
        let hash: String = sha2::Sha256::digest(&conteudo).iter().take(5).map(|b| format!("{b:02x}")).collect();
        assert!(versao.contains(&format!(".{hash}.")), "{nome} → {versao}, hash {hash}");
    }
    let versao = |nome: &str| versoes.iter().find(|(n, _)| n == nome).expect(nome).1.clone();
    // T195: a integridade do que a página pede, conferida contra o arquivo.
    let soma = |nome: &str| {
        let conteudo = std::fs::read(dist.join(versao(nome))).expect("lê");
        format!("sha256-{}", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(conteudo)))
    };
    let importmap = manifesto[manifesto.find("\"importmap\": ").unwrap() + 13..manifesto.find(",\n  \"csp_script\"").unwrap()].to_string();
    let csp_script = format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(importmap.as_bytes())));
    assert!(manifesto.contains(&format!("\"csp_script\": \"{csp_script}\"")), "{manifesto}");
    for m in ["ui.js", "titan/nucleo.js"] {
        assert!(importmap.contains(&format!("\"/_titan/{}\":\"{}\"", versao(m), soma(m))), "{m}: {importmap}");
    }
    assert!(manifesto.contains("\"GET /\": {\"modulo\": \"ui.js\", \"componente\": \"Inicio\", \"precarga\": ["), "{manifesto}");

    // O orçamento do runtime: até 10 KB com gzip.
    let gzip = |nomes: &[&str]| -> Option<usize> {
        let mut junto = Vec::new();
        for n in nomes {
            junto.extend(std::fs::read(dist.join(versao(n))).expect("lê"));
        }
        let mut filho = Command::new("gzip")
            .args(["-9", "-c"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        use std::io::Write;
        filho.stdin.take().expect("stdin").write_all(&junto).expect("escreve");
        Some(filho.wait_with_output().expect("gzip").stdout.len())
    };
    let tela = ["titan/tela.js", "titan/componente.js", "titan/props.js", "titan/nucleo.js"];
    if let Some(n) = gzip(&tela) {
        assert!(n <= 10 * 1024, "runtime da tela: {n} bytes com gzip");
        let com_ilha = gzip(&[&tela[..], &["titan/ilha.js", "titan/codifica.js"]].concat()).expect("gzip");
        assert!(com_ilha <= 10 * 1024, "runtime da tela com ilha: {com_ilha} bytes com gzip");
    }

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (st, cab, pagina) = http(e, "GET", "/", &[], "");
    assert_eq!(st, 200);
    assert_eq!(
        cabecalho(&cab, "content-security-policy"),
        Some(format!("default-src 'self'; script-src 'self' {csp_script}; frame-ancestors 'none'; base-uri 'self'; form-action 'self'").as_str())
    );
    // O `ui.js` codifica as props da ilha: o `codifica.js` vai junto.
    let precarga: String = ["titan/codifica.js", "titan/componente.js", "titan/nucleo.js", "titan/props.js", "ui.js"]
        .iter()
        .map(|m| format!("<link rel=\"modulepreload\" href=\"/_titan/{}\" integrity=\"{}\">", versao(m), soma(m)))
        .collect();
    assert!(
        pagina.contains(&format!(
            "<title>Início</title><link rel=\"stylesheet\" href=\"/_titan/{}\" integrity=\"{}\"><script type=\"importmap\">{importmap}</script>\
             <script type=\"application/json\" id=\"titan-tela\">{{\"modulo\":\"ui.js\",\"componente\":\"Inicio\",\"props\":{{\"nome\":\"Ana\"}}}}</script>\
             {precarga}<script type=\"module\" src=\"/_titan/{}\" integrity=\"{}\"></script></head>",
            versao("estilo.css"),
            soma("estilo.css"),
            versao("titan/tela.js"),
            soma("titan/tela.js")
        )),
        "{pagina}"
    );
    for (nome, v) in &versoes {
        let (st, cab, corpo) = http(e, "GET", &format!("/_titan/{v}"), &[], "");
        assert_eq!((st, cabecalho(&cab, "cache-control")), (200, Some("public, max-age=31536000, immutable")), "{v}");
        assert_eq!(corpo.as_bytes(), std::fs::read(dist.join(v)).expect("lê").as_slice(), "{v}");
        let (st, cab, _) = http(e, "GET", &format!("/_titan/{nome}"), &[], "");
        let etag = format!("\"{v}\"");
        assert_eq!((st, cabecalho(&cab, "cache-control"), cabecalho(&cab, "etag")), (200, Some("no-cache"), Some(etag.as_str())), "{nome}");
        assert_eq!(http(e, "GET", &format!("/_titan/{nome}"), &[("if-none-match", &etag)], "").0, 304, "{nome}");
    }
    for fora in ["/_titan/titan/json.js", "/_titan/titan/texto.js", "/publico/.segredo", "/publico/img", "/publico/nada.txt"] {
        assert_eq!(http(e, "GET", fora, &[], "").0, 404, "{fora}");
    }
    let (st, cab, svg) = http(e, "GET", "/publico/img/logo.svg", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type"), svg.as_str()), (200, Some("image/svg+xml"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
    let etag = cabecalho(&cab, "etag").expect("etag").to_string();
    assert_eq!(http(e, "GET", "/publico/img/logo.svg", &[("if-none-match", &etag)], "").0, 304);
    let (st, cab, _) = http(e, "GET", "/publico/robots.txt", &[], "");
    assert_eq!((st, cabecalho(&cab, "content-type")), (200, Some("text/plain; charset=utf-8")));
    let (_, _, envelope) = http(e, "GET", "/", &[("accept", "application/vnd.titan.props+json")], "");
    drop(s);

    // O JS minificado, com os nomes simples (o Node não tem importmap),
    // desenha a mesma página.
    if node_disponivel() {
        let simples = dir.join("simples");
        for (nome, v) in &versoes {
            let destino = simples.join(nome);
            std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
            std::fs::copy(dist.join(v), destino).expect("copia");
        }
        std::fs::write(simples.join("package.json"), "{\"type\": \"module\"}").expect("package.json");
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(simples.join("titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        let no_node = String::from_utf8_lossy(&js.stdout).to_string();
        let corpo = &pagina[pagina.find("<body").expect("body")..];
        assert!(no_node.ends_with(corpo), "Node:\n{no_node}\nservidor:\n{corpo}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// O oráculo do `decimal` (T146): 3000 pares pseudoaleatórios passam pelas
/// contas, comparações, arredondamento, divisão, formatação, conversão para
/// float, JSON de ida e volta e leitura de texto, mais os casos de escala
/// grande e de empate. O binário Rust e o `node` imprimem a mesma coisa.
#[test]
fn t146_oraculo_do_decimal_rust_e_js() {
    let dir = temp_dir("t146-decimal");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("oraculo.titan");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../titan-cliente/oraculo/decimal/oraculo.titan"),
        &fonte,
    )
    .expect("copia o oráculo");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("oraculo")).output().expect("executa ./oraculo");
    assert_eq!(rust.status.code(), Some(0), "{}", String::from_utf8_lossy(&rust.stderr));
    let saida = String::from_utf8_lossy(&rust.stdout);
    assert_eq!(saida.lines().count(), 3003);
    assert!(
        saida.ends_with(
            "0.0000000000000000000000000000 0.00000000000000000500 0.00000000000000000025\n\
             2 -2 4\n0.12 0.38 -2\n"
        ),
        "{saida}"
    );
    confere_no_node::<&str>(&dir, "oraculo", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

/// O oráculo de `data` e `data_hora` (T147): 2000 datas pseudoaleatórias de
/// toda a faixa (anos 1 a 9999, antes de 1970 inclusive) pelo calendário,
/// pelo texto, pelo JSON e por oito fusos, mais os bissextos, a virada de
/// 1970 e o horário de verão de Nova York. O binário Rust e o `node`
/// imprimem a mesma coisa.
#[test]
fn t147_oraculo_das_datas_rust_e_js() {
    let dir = temp_dir("t147-datas");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("oraculo.titan");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../titan-cliente/oraculo/datas/oraculo.titan"),
        &fonte,
    )
    .expect("copia o oráculo");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("oraculo")).output().expect("executa ./oraculo");
    assert_eq!(rust.status.code(), Some(0), "{}", String::from_utf8_lossy(&rust.stderr));
    let saida = String::from_utf8_lossy(&rust.stdout);
    assert_eq!(saida.lines().count(), 2003);
    assert!(
        saida.ends_with(
            "2024-02-29 2025-02-28 2000-02-29 1900-02-28\n\
             1969-12-31T23:59:59.999Z 1970-01-01T00:00:00.999Z 1969-12-31 3\n\
             9999.12.31 3652058 03:00 01:59\n"
        ),
        "{saida}"
    );
    confere_no_node::<&str>(&dir, "oraculo", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T148: o `modelo` nos dois alvos. O record tem `id`, a coluna da relação
/// e o `automatico` sem que o literal os dê; o JSON deixa de fora o
/// `privado` e a relação não carregada; ler a relação aborta com o que
/// fazer, com a mesma mensagem e o mesmo código no Rust e no Node.
#[test]
fn t148_modelo_rust_e_js() {
    let dir = temp_dir("t148-modelo");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("gastos.titan");
    std::fs::write(&fonte, FONTE_T148).expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("gastos")).output().expect("executa ./gastos");
    assert_eq!(rust.status.code(), Some(1), "{}", String::from_utf8_lossy(&rust.stderr));
    let registro = "\"categoria_id\":3,\"criado_em\":\"1970-01-01T00:00:00.000Z\",\"descricao\":\"Mercado\",\
                    \"dia\":\"2026-12-11\",\"forma\":{\"tipo\":\"Pix\"},\"id\":0,\"valor\":\"32.90\"";
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        format!(
            "Mercado (3) 32.90 2026-12-11\nMercado (4) 32.90 2026-12-11\n{{{registro}}}\n[{{{registro}}},{{{}}}]\n\
             {{\"id\":0,\"nome\":\"Casa\"}}\ndiferentes\niguais\nnota: segredo\n",
            registro.replace("\"categoria_id\":3", "\"categoria_id\":4")
        )
    );
    assert!(
        String::from_utf8_lossy(&rust.stderr)
            .contains("a relação 'categoria' de 'Gasto' não foi carregada: busque com `com(categoria)`."),
        "{}",
        String::from_utf8_lossy(&rust.stderr)
    );
    confere_no_node::<&str>(&dir, "gastos", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T148: um modelo com `privado` como prop de uma ilha. O servidor não
/// manda o campo, a tela monta no Node com ele ausente e o HTML sai igual;
/// ler o campo no componente não compila.
#[test]
fn t148_modelo_com_privado_na_ilha() {
    let dir = temp_dir("t148-ilha");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ntelas = \"src/telas.titan\"\n"),
        ("src/telas.titan", r#"modelo Gasto
    descricao: string
    nota: string?  privado
end

componente Linha
    prop g: Gasto
    estado cliques: integer = 0
    function soma()
        cliques = cliques + 1
    end
    visao "linha.html"
end

componente Inicio
    prop g: Gasto
    visao "inicio.html"
end
"#),
        ("src/linha.html", "<button onclick={soma}>{g.descricao}: {cliques}</button>\n"),
        ("src/inicio.html", "<h1>Gastos</h1><Linha g={g} carregar=\"interacao\" />\n"),
        ("src/app.titan", r#"import telas

function inicio(): telas.Inicio
    return {g = {descricao = "Luz", nota = "segredo"}}
end

rotas web
    get "/" -> inicio como tela
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let compila = || {
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc")
    };
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let telas = std::fs::read_to_string(dir.join("build/site/cliente/src/telas.js")).expect("lê telas.js");
    assert!(telas.contains("[\"nota\", \"nota\", [\"opcional\", \"string\"], null, true],"), "{telas}");

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (_, _, pagina) = http(e, "GET", "/", &[], "");
    assert!(!pagina.contains("segredo") && !pagina.contains("nota"), "{pagina}");
    assert!(
        pagina.contains("data-props=\"{&quot;g&quot;:{&quot;descricao&quot;:&quot;Luz&quot;,&quot;id&quot;:0}}\""),
        "{pagina}"
    );
    let (_, _, envelope) = http(e, "GET", "/", &[("accept", "application/vnd.titan.props+json")], "");
    assert!(!envelope.contains("segredo"), "{envelope}");
    drop(s);
    let inicio = pagina.find("<body>").map(|i| i + "<body>".len()).expect("body");
    let fim = pagina.rfind("</body>").expect("/body");
    let corpo = &pagina[inicio..fim];

    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(String(props.g.nota) + '|' + Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/site/cliente/src/titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        assert_eq!(String::from_utf8_lossy(&js.stdout), format!("undefined|{corpo}"));
    }

    // Ler o `privado` numa função do componente não compila.
    let telas_titan = std::fs::read_to_string(dir.join("src/telas.titan")).expect("lê");
    std::fs::write(
        dir.join("src/telas.titan"),
        telas_titan.replace("    visao \"linha.html\"", "    function tem_nota(): boolean\n        return g.nota ~= nil\n    end\n    visao \"linha.html\""),
    )
    .expect("grava");
    let output = compila();
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("(linha 13, coluna 18): em 'telas': o campo 'nota' de 'Gasto' é `privado` e não chega ao navegador: o componente 'Linha' não pode lê-lo."),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T158: `rota(nome, args)` num template de outro módulo, para um
/// controlador do principal (a visão não importa o controlador). O servidor
/// e o Node desenham o mesmo HTML, o link volta ao controlador com o texto
/// original, e um nome errado é erro com a posição no `.html`.
#[test]
fn t158_rota_nos_dois_alvos() {
    let dir = temp_dir("t158-rota");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ntelas = \"src/telas.titan\"\n"),
        ("src/telas.titan", r#"componente Inicio
    prop nomes: {string}
    prop n: integer
    visao "inicio.html"
end
"#),
        (
            "src/inicio.html",
            "<a href={rota(\"inicio\")}>início</a>{#para x em nomes}<a href={rota(\"item\", n, x)}>{x}</a>{/para}\n",
        ),
        ("src/app.titan", r#"import telas

function inicio(): telas.Inicio
    return {nomes = {"a b/c", "pão?x=1#y", "..", "~ok-_."}, n = -3}
end

function item(n: integer, nome: string): string
    return "<p>" .. n .. "|" .. nome .. "|" .. rota("item", n + 1, nome) .. "</p>"
end

rotas web
    get "/" -> inicio como tela
    get "/i/{n}/{nome}" -> item
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let compila = || {
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc")
    };
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    let (_, _, pagina) = http(e, "GET", "/", &[], "");
    let esperado = "<a href=\"/\">início</a>\
        <a href=\"/i/-3/a%20b%2Fc\">a b/c</a>\
        <a href=\"/i/-3/p%C3%A3o%3Fx%3D1%23y\">pão?x=1#y</a>\
        <a href=\"/i/-3/%2E%2E\">..</a>\
        <a href=\"/i/-3/~ok-_.\">~ok-_.</a>";
    assert!(pagina.contains(esperado), "{pagina}");
    // O caminho volta ao controlador com o texto original.
    for (caminho, nome) in [("/i/-3/a%20b%2Fc", "a b/c"), ("/i/-3/p%C3%A3o%3Fx%3D1%23y", "pão?x=1#y"), ("/i/-3/%2E%2E", "..")] {
        let (status, _, corpo) = http(e, "GET", caminho, &[], "");
        assert_eq!(status, 200, "{caminho}: {corpo}");
        let proximo = caminho.replacen("/-3/", "/-2/", 1);
        assert_eq!(corpo, format!("<p>-3|{nome}|{proximo}</p>"));
    }
    let (_, _, envelope) = http(e, "GET", "/", &[("accept", "application/vnd.titan.props+json")], "");
    drop(s);
    let inicio = pagina.find("<body>").map(|i| i + "<body>".len()).expect("body");
    let fim = pagina.rfind("</body>").expect("/body");
    let corpo = &pagina[inicio..fim];

    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/site/cliente/src/titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        assert_eq!(String::from_utf8_lossy(&js.stdout), corpo);
    }

    // Um nome errado no template: o erro aponta o `.html`.
    std::fs::write(
        dir.join("src/inicio.html"),
        "<a href={rota(\"inicio\")}>início</a>\n<a href={rota(\"itens\", n, \"x\")}>x</a>\n",
    )
    .expect("grava");
    let output = compila();
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(
        erro.contains("inicio.html': não há rota com o nome 'itens' (o nome é o controlador como está em `rotas`, e o `titan rotas` os mostra): quis dizer 'item'?"),
        "{erro}"
    );
    assert!(erro.contains("(linha 2, coluna 10)"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T159: o corpo de uma rota web vem também de um formulário HTML, com os
/// costumes dele (campo vazio, caixa desmarcada, chave repetida); o
/// `_metodo` de um POST vale como PUT ou DELETE nas rotas web, e não na API.
#[test]
fn t159_corpo_de_formulario_e_metodo() {
    let dir = temp_dir("t159-formulario");
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ndados = \"src/dados.titan\"\n"),
        ("src/dados.titan", r#"enum Forma
    Pix
    Cartao
end

record NovoGasto
    descricao: string    tamanho 1..50
    valor: decimal       minimo 0.01
    dia: data
    forma: Forma
    pago: boolean
    parcelas: integer    padrao 1
    nota: string?
    limite: integer?
    etiquetas: {string}
end

record Aninhado
    g: NovoGasto
end
"#),
        ("src/app.titan", r#"import json
import sessao
import dados

function token(): string
    return sessao.token_csrf()
end

function cria(g: dados.NovoGasto): string
    return "cria " .. json.codifica(g)
end

function atualiza(id: integer, g: dados.NovoGasto): string
    return "atualiza " .. id .. " " .. g.descricao
end

function remove(id: integer): string
    return "remove " .. id
end

function aninhado(a: dados.Aninhado): string
    return a.g.descricao
end

function remove_api(id: integer): integer
    return id
end

function cria_api(g: dados.NovoGasto): string
    return g.descricao
end

rotas web
    get "/token" -> token
    post "/g" -> cria
    put "/g/{id}" -> atualiza
    delete "/g/{id}" -> remove
    post "/a" -> aninhado
end

rotas api "/api"
    delete "/g/{id}" -> remove_api
    post "/g" -> cria_api
end
"#),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let output = Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let s = ServidorDeTeste::subir(&dir.join("site"));
    let e = &s.endereco;
    // T161: as alterações de `rotas web` levam o token da sessão.
    let (_, cab, token) = http(e, "GET", "/token", &[], "");
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("o segredo do CSRF está na sessão"));
    let csrf_no_campo = format!("&_csrf={}", token.replace('-', "%2D"));
    let form_sem_cabecalho = [("content-type", "application/x-www-form-urlencoded"), ("cookie", cookie.as_str())];
    // `X-Titan-Form: 1` (o envio pelo runtime, T162): o erro volta como o
    // 422 em JSON, e não pelo PRG.
    let form = [
        ("content-type", "application/x-www-form-urlencoded"),
        ("cookie", cookie.as_str()),
        ("x-titan-csrf", token.as_str()),
        ("x-titan-form", "1"),
    ];
    let completo = format!(
        "descricao=Luz+de+casa&valor=32.90&dia=2026-12-11&forma=Pix&parcelas=&nota=&limite=7\
         &etiquetas=casa&etiquetas=fixa{csrf_no_campo}"
    );
    let (status, _, corpo) = http(e, "POST", "/g", &form_sem_cabecalho, &completo);
    assert_eq!(status, 200, "{corpo}");
    assert_eq!(
        corpo,
        "cria {\"descricao\":\"Luz de casa\",\"dia\":\"2026-12-11\",\"etiquetas\":[\"casa\",\"fixa\"],\
         \"forma\":{\"tipo\":\"Pix\"},\"limite\":7,\"nota\":null,\"pago\":false,\"parcelas\":1,\"valor\":\"32.90\"}"
    );
    // A caixa marcada, a parcela escrita e o `charset` no tipo.
    let (_, _, corpo) = http(
        e,
        "POST",
        "/g",
        &[
            ("content-type", "application/x-www-form-urlencoded; charset=UTF-8"),
            ("cookie", cookie.as_str()),
            ("x-titan-csrf", token.as_str()),
        ],
        "descricao=P%C3%A3o&valor=5&dia=2026-01-02&forma=Cartao&pago=on&parcelas=3&nota=fresco",
    );
    assert!(
        corpo.contains("\"descricao\":\"Pão\",\"dia\":\"2026-01-02\",\"etiquetas\":[],\"forma\":{\"tipo\":\"Cartao\"},\
                        \"limite\":null,\"nota\":\"fresco\",\"pago\":true,\"parcelas\":3,\"valor\":\"5\""),
        "{corpo}"
    );
    // A conversão falha campo a campo, com as mensagens da query.
    let (status, _, corpo) = http(e, "POST", "/g", &form, "descricao=x&valor=abc&dia=&forma=Boleto&pago=talvez&limite=1.5&etiquetas=a");
    assert_eq!(status, 422, "{corpo}");
    assert_eq!(
        corpo,
        "{\"erros\":{\"dia\":\"obrigatório\",\"forma\":\"esperava Forma (Pix ou Cartao), veio \\\"Boleto\\\"\",\
         \"limite\":\"esperava integer, veio \\\"1.5\\\"\",\"pago\":\"esperava boolean, veio \\\"talvez\\\"\",\
         \"valor\":\"esperava decimal, veio \\\"abc\\\"\"}}"
    );
    // Convertido, o record passa pelas regras.
    let (status, _, corpo) = http(e, "POST", "/g", &form, "descricao=&valor=0&dia=2026-12-11&forma=Pix");
    assert_eq!(status, 422, "{corpo}");
    assert!(corpo.contains("\"descricao\":") && corpo.contains("\"valor\":"), "{corpo}");
    // O JSON continua valendo na mesma rota.
    let (status, _, corpo) = http(
        e,
        "POST",
        "/g",
        &[("content-type", "application/json"), ("cookie", cookie.as_str()), ("x-titan-csrf", token.as_str())],
        "{\"descricao\":\"j\",\"valor\":\"1.00\",\"dia\":\"2026-12-11\",\"forma\":{\"tipo\":\"Pix\"},\"pago\":true,\"etiquetas\":[]}",
    );
    assert_eq!(status, 200, "{corpo}");
    // `_metodo`: o POST de formulário vira PUT ou DELETE, em qualquer caixa.
    let (status, _, corpo) = http(e, "POST", "/g/5", &form, "_metodo=PUT&descricao=nova&valor=1&dia=2026-12-11&forma=Pix");
    assert_eq!((status, corpo.as_str()), (200, "atualiza 5 nova"));
    let (status, _, corpo) = http(e, "POST", "/g/6", &form, "_metodo=delete");
    assert_eq!((status, corpo.as_str()), (200, "remove 6"));
    // Sem `_metodo`, ou com um que não é de alteração, o POST continua POST.
    let (status, _, _) = http(e, "POST", "/g/6", &form, "_metodo=GET");
    assert_eq!(status, 405);
    // Na API, o `_metodo` não vale, e o corpo é só JSON.
    let (status, _, corpo) = http(e, "POST", "/api/g/6", &form_sem_cabecalho[..1], "_metodo=DELETE");
    assert_eq!(status, 405, "{corpo}");
    assert!(corpo.contains("o `_metodo` de um formulário só vale nas rotas web"), "{corpo}");
    let (status, _, corpo) = http(e, "DELETE", "/api/g/6", &[], "");
    assert_eq!((status, corpo.as_str()), (200, "6"));
    let (status, _, corpo) = http(e, "POST", "/api/g", &form_sem_cabecalho[..1], "descricao=x");
    assert_eq!(status, 415, "{corpo}");
    assert!(corpo.contains("esta rota recebe o corpo em JSON"), "{corpo}");
    // O record com outro record dentro não cabe num formulário.
    let (status, _, corpo) = http(e, "POST", "/a", &form, "g=1");
    assert_eq!(status, 415, "{corpo}");
    assert!(corpo.contains("o record 'Aninhado' tem campos que um formulário não manda"), "{corpo}");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// O valor de `titan_sessao` num `Set-Cookie` da resposta, se houver.
fn cookie_da_sessao(cabecalhos: &[(String, String)]) -> Option<String> {
    cabecalhos
        .iter()
        .find(|(n, v)| n == "set-cookie" && v.starts_with("titan_sessao="))
        .map(|(_, v)| v.clone())
}

fn valor_do_cookie(set_cookie: &str) -> String {
    let valor = set_cookie.split(';').next().expect("par").trim();
    valor.to_string()
}

/// T160: a sessão num cookie cifrado — o valor e o flash entre
/// requisições, o cookie só quando muda, a falha que desfaz, o cookie
/// adulterado, o `TITAN_SEGREDO` entre reinícios e o efeito `sessao` fora
/// do componente.
#[test]
fn t160_sessao_no_cookie_cifrado() {
    let dir = temp_dir("t160-sessao");
    let fonte = r#"import web
import sessao

function mostra(x: string?): string
    if x ~= nil then
        return x
    end
    return "nil"
end

function inicio(): string
    local aviso? = sessao.aviso()
    local u? = sessao.le("usuario")
    return "usuario=" .. mostra(u) .. "|aviso=" .. mostra(aviso)
end

function entra(nome: string): web.Resposta
    sessao.define("usuario", nome)
    sessao.avisa("Olá, " .. nome .. ".")
    return web.redireciona("/")
end

function sai(): web.Resposta
    sessao.limpa()
    return web.redireciona("/")
end

function falha(n: integer): string
    sessao.define("usuario", "intruso")
    local xs: {integer} = {}
    return "nunca " .. xs[n]
end

rotas web
    get "/" -> inicio
    get "/entra" -> entra
    get "/sai" -> sai
    get "/falha" -> falha
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("site");
    let segredo = ("TITAN_SEGREDO", "um segredo de teste com mais de trinta e dois caracteres");

    let s = ServidorDeTeste::subir_com(&binario, &[segredo]);
    let e = &s.endereco;
    let (_, cab, corpo) = http(e, "GET", "/", &[], "");
    assert_eq!(corpo, "usuario=nil|aviso=nil");
    assert_eq!(cookie_da_sessao(&cab), None, "sem uso, sem cookie");
    let (status, cab, _) = http(e, "GET", "/entra?nome=Ana", &[], "");
    assert_eq!(status, 303);
    let c1 = cookie_da_sessao(&cab).expect("cookie");
    // O host é de loopback (127.0.0.1): sem `Secure`.
    assert!(c1.ends_with("; Path=/; HttpOnly; SameSite=Lax"), "{c1}");
    assert!(!c1.contains("Ana"), "o conteúdo vai cifrado: {c1}");
    let cookie1 = valor_do_cookie(&c1);
    let (_, cab, corpo) = http(e, "GET", "/", &[("cookie", &cookie1)], "");
    assert_eq!(corpo, "usuario=Ana|aviso=Olá, Ana.");
    let cookie2 = valor_do_cookie(&cookie_da_sessao(&cab).expect("o flash saiu: cookie novo"));
    let (_, cab, corpo) = http(e, "GET", "/", &[("cookie", &format!("outro=1; {cookie2}"))], "");
    assert_eq!(corpo, "usuario=Ana|aviso=nil");
    assert_eq!(cookie_da_sessao(&cab), None, "nada mudou");
    // A falha desfaz o que o controlador mudou na sessão.
    let (status, cab, _) = http(e, "GET", "/falha?n=3", &[("cookie", &cookie2)], "");
    assert_eq!(status, 500);
    assert_eq!(cookie_da_sessao(&cab), None);
    // Adulterado: vale como sem sessão, e o cookie sai.
    let mut adulterado = cookie2.clone();
    let ultimo = adulterado.pop().expect("char");
    adulterado.push(if ultimo == 'A' { 'B' } else { 'A' });
    let (_, cab, corpo) = http(e, "GET", "/", &[("cookie", &adulterado)], "");
    assert_eq!(corpo, "usuario=nil|aviso=nil");
    assert!(cookie_da_sessao(&cab).expect("apaga").ends_with("Max-Age=0"));
    drop(s);

    // O mesmo segredo depois de um reinício: a sessão continua.
    let s = ServidorDeTeste::subir_com(&binario, &[segredo]);
    let (_, _, corpo) = http(&s.endereco, "GET", "/", &[("cookie", &cookie2)], "");
    assert_eq!(corpo, "usuario=Ana|aviso=nil");
    let (_, cab, _) = http(&s.endereco, "GET", "/sai", &[("cookie", &cookie2)], "");
    assert!(cookie_da_sessao(&cab).expect("sai").starts_with("titan_sessao=; "));
    drop(s);
    // Outro segredo: o cookie não abre.
    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_SEGREDO", "outro segredo de teste, também com mais de 32")]);
    let (_, _, corpo) = http(&s.endereco, "GET", "/", &[("cookie", &cookie2)], "");
    assert_eq!(corpo, "usuario=nil|aviso=nil");
    drop(s);
    // Um segredo curto não sobe.
    let curto = Command::new(&binario).env("TITAN_ENDERECO", "127.0.0.1:0").env("TITAN_SEGREDO", "curto").output().expect("roda");
    assert_eq!(curto.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&curto.stderr).contains("TITAN_SEGREDO precisa ter pelo menos 32 caracteres"));

    // O componente não usa a sessão: o HTML dele tem de sair igual nos dois
    // alvos.
    std::fs::write(
        &arquivo,
        fonte.replace(
            "rotas web",
            "componente Aviso\n    prop x: integer\n    function texto(): string\n        return mostra(sessao.aviso())\n    end\n    visao \"aviso.html\"\nend\n\nrotas web",
        ),
    )
    .expect("grava");
    std::fs::write(dir.join("aviso.html"), "<p>{texto()}</p>\n").expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(erro.contains("no componente 'Aviso', a função 'texto' usa a sessão"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T161: o token CSRF nas alterações — sem token, errado, de outra sessão,
/// depois de `renova`, outra origem, e a API, que só o exige de quem veio
/// com o cookie da sessão.
#[test]
fn t161_csrf_e_origem() {
    let dir = temp_dir("t161-csrf");
    let fonte = r#"import web
import sessao

function token(): string
    return sessao.token_csrf()
end

function grava(): string
    sessao.define("gravou", "sim")
    return "gravou"
end

function entra(): string
    sessao.renova()
    return sessao.token_csrf()
end

function api(): integer
    return 1
end

rotas web
    get "/token" -> token
    post "/grava" -> grava
    delete "/grava" -> grava
    post "/entra" -> entra
end

rotas api "/api"
    post "/x" -> api
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t161 com mais de 32 caracteres")]);
    let e = &s.endereco;
    let sessao = |e: &str| {
        let (_, cab, token) = http(e, "GET", "/token", &[], "");
        (valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie")), token)
    };
    let (cookie, token) = sessao(e);
    let (cookie2, token2) = sessao(e);
    assert_ne!(token, token2);
    // Um token novo a cada página, todos do mesmo segredo.
    let (_, cab, token_b) = http(e, "GET", "/token", &[("cookie", &cookie)], "");
    assert_ne!(token, token_b);
    assert_eq!(cookie_da_sessao(&cab), None, "o segredo já estava na sessão");
    for t in [&token, &token_b] {
        let (status, _, corpo) = http(e, "POST", "/grava", &[("cookie", &cookie), ("x-titan-csrf", t)], "");
        assert_eq!((status, corpo.as_str()), (200, "gravou"));
    }
    // Sem token, errado, de outra sessão, sem cookie: 403, e o controlador
    // não roda (a sessão não muda).
    for cabecalhos in [
        vec![("cookie", cookie.as_str())],
        vec![("cookie", cookie.as_str()), ("x-titan-csrf", "errado")],
        vec![("cookie", cookie.as_str()), ("x-titan-csrf", token2.as_str())],
        vec![("cookie", cookie2.as_str()), ("x-titan-csrf", token.as_str())],
        vec![("x-titan-csrf", token.as_str())],
    ] {
        for metodo in ["POST", "DELETE"] {
            let (status, cab, corpo) = http(e, metodo, "/grava", &cabecalhos, "");
            assert_eq!(status, 403, "{metodo} {cabecalhos:?}: {corpo}");
            assert!(corpo.contains("token CSRF"), "{corpo}");
            assert!(cookie_da_sessao(&cab).is_none_or(|c| c.contains("Max-Age=0")), "{cabecalhos:?}");
        }
    }
    // O campo `_csrf` do formulário também vale.
    let form = [("cookie", cookie.as_str()), ("content-type", "application/x-www-form-urlencoded")];
    let (status, _, _) = http(e, "POST", "/grava", &form, &format!("_csrf={token}"));
    assert_eq!(status, 200);
    let (status, _, _) = http(e, "POST", "/grava", &form, "_csrf=outro");
    assert_eq!(status, 403);
    // Outra origem: 403 antes do controlador, mesmo com o token.
    for origem in [vec![("origin", "https://mal.exemplo")], vec![("sec-fetch-site", "cross-site")]] {
        let mut cabecalhos = vec![("cookie", cookie.as_str()), ("x-titan-csrf", token.as_str())];
        cabecalhos.extend(origem);
        let (status, _, corpo) = http(e, "POST", "/grava", &cabecalhos, "");
        assert_eq!(status, 403);
        assert!(corpo.contains("veio de outro site"), "{corpo}");
    }
    let mesma = format!("http://{e}");
    let (status, _, _) =
        http(e, "POST", "/grava", &[("cookie", &cookie), ("x-titan-csrf", &token), ("origin", &mesma)], "");
    assert_eq!(status, 200);
    // `renova` (o login): o token de antes não vale mais.
    let (status, cab, novo) = http(e, "POST", "/entra", &[("cookie", &cookie), ("x-titan-csrf", &token)], "");
    assert_eq!(status, 200);
    let renovado = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie novo"));
    let (status, _, _) = http(e, "POST", "/grava", &[("cookie", &renovado), ("x-titan-csrf", &token)], "");
    assert_eq!(status, 403);
    let (status, _, _) = http(e, "POST", "/grava", &[("cookie", &renovado), ("x-titan-csrf", &novo)], "");
    assert_eq!(status, 200);
    // A API com `Authorization` (sem o cookie) não precisa do token; com o
    // cookie da sessão, precisa.
    let (status, _, _) = http(e, "POST", "/api/x", &[("authorization", "Bearer abc")], "");
    assert_eq!(status, 200);
    let (status, _, _) = http(e, "POST", "/api/x", &[("cookie", &cookie)], "");
    assert_eq!(status, 403);
    let (status, _, _) = http(e, "POST", "/api/x", &[("cookie", &cookie), ("x-titan-csrf", &token)], "");
    assert_eq!(status, 200);
    // Os cabeçalhos: `Permissions-Policy` sempre, e o HSTS só fora do
    // loopback (aqui, o `Host` é 127.0.0.1; o outro caso está no teste do
    // `titan-web`).
    let (_, cab, _) = http(e, "GET", "/token", &[], "");
    assert!(cab.iter().any(|(n, v)| n == "permissions-policy" && v.contains("camera=()")));
    assert!(!cab.iter().any(|(n, _)| n == "strict-transport-security"));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// O `Location` de uma resposta.
fn location(cabecalhos: &[(String, String)]) -> Option<&str> {
    cabecalhos.iter().find(|(n, _)| n == "location").map(|(_, v)| v.as_str())
}

/// T162: o PRG com um formulário escrito à mão — o sucesso que redireciona
/// com o aviso; a conversão, o `validar()`, a regra do modelo e o `unico`
/// do banco que voltam à página com os erros e o que foi enviado, uma vez;
/// a mudança na sessão desfeita; o `_volta` de fora; o `Referer`; e o envio
/// do runtime, que recebe o 422.
#[test]
fn t162_reexibicao_do_formulario() {
    let dir = temp_dir("t162-prg");
    let fonte = r#"import web
import sessao

modelo Categoria
    nome: string   tamanho 1..60, unico
end

record NovaCategoria
    nome: string
end

record Numero
    n: integer   minimo 1
end

function mostra(x: string?): string
    if x ~= nil then
        return x
    end
    return "-"
end

function campo(nome: string): string
    return nome .. ":" .. mostra(sessao.erro(nome)) .. ":" .. mostra(sessao.enviado(nome))
end

function nova(): string
    return "aviso=" .. mostra(sessao.aviso()) .. "|" .. campo("nome") .. "|" .. campo("n")
        .. "|tentou=" .. mostra(sessao.le("tentou")) .. "|token=" .. sessao.token_csrf()
end

function cria(dados: NovaCategoria): web.Resposta
    sessao.define("tentou", "sim")
    local c = Categoria.criar(dados)
    sessao.avisa("Categoria " .. c.nome .. " criada.")
    return web.redireciona(rota("nova"))
end

function numero(x: Numero): string
    return "n=" .. x.n
end

rotas web
    get "/categorias/nova" -> nova
    post "/categorias" -> cria
    post "/numero" -> numero
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let banco = dir.join("site.db");
    prepara_sqlite(&banco, &[r#"CREATE TABLE "categoria" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL UNIQUE)"#]);
    let s = ServidorDeTeste::subir_com(
        &dir.join("site"),
        &[
            ("TITAN_BANCO_URL", &format!("sqlite:{}", banco.display())),
            ("TITAN_SEGREDO", "segredo de teste do t162 com mais de 32 caracteres"),
        ],
    );
    let e = s.endereco.as_str();
    // Uma visita à página: o que ela mostra, o cookie e o token.
    let pagina = |cookie: &mut String| -> (String, String) {
        let (status, cab, corpo) = http(e, "GET", "/categorias/nova", &[("cookie", cookie.as_str())], "");
        assert_eq!(status, 200, "{corpo}");
        if let Some(c) = cookie_da_sessao(&cab) {
            *cookie = valor_do_cookie(&c);
        }
        let (mostra, token) = corpo.split_once("|token=").expect("token");
        (mostra.to_string(), token.to_string())
    };
    // Um envio do formulário, com o cookie atualizado depois.
    let envia = |cookie: &mut String, caminho: &str, corpo: &str, extra: &[(&str, &str)]| {
        let mut cabecalhos = vec![("cookie", cookie.as_str()), ("content-type", "application/x-www-form-urlencoded")];
        cabecalhos.extend_from_slice(extra);
        let (status, cab, resposta) = http(e, "POST", caminho, &cabecalhos, corpo);
        let volta = location(&cab).map(str::to_string);
        if let Some(c) = cookie_da_sessao(&cab) {
            *cookie = valor_do_cookie(&c);
        }
        (status, volta, resposta)
    };

    let mut cookie = String::new();
    let (mostra, token) = pagina(&mut cookie);
    assert_eq!(mostra, "aviso=-|nome:-:-|n:-:-|tentou=-");
    // Sucesso: o que o controlador devolve (o 303 dele) e o aviso.
    let corpo = format!("nome=Casa&_csrf={token}&_volta=/categorias/nova");
    let (status, volta, _) = envia(&mut cookie, "/categorias", &corpo, &[]);
    assert_eq!((status, volta.as_deref()), (303, Some("/categorias/nova")));
    let (mostra, token) = pagina(&mut cookie);
    assert_eq!(mostra, "aviso=Categoria Casa criada.|nome:-:-|n:-:-|tentou=sim");

    // O `unico` do banco, numa sessão nova: volta à página com o erro e o
    // que foi enviado; o `tentou` que o controlador gravou não vale.
    let mut outra = String::new();
    let (_, token2) = pagina(&mut outra);
    let corpo = format!("nome=Casa&_csrf={token2}&_volta=/categorias/nova");
    let (status, volta, _) = envia(&mut outra, "/categorias", &corpo, &[]);
    assert_eq!((status, volta.as_deref()), (303, Some("/categorias/nova")));
    let (mostra, _) = pagina(&mut outra);
    assert_eq!(mostra, "aviso=-|nome:já existe outro registro com este valor:Casa|n:-:-|tentou=-");
    // Uma vez só.
    let (mostra, token2) = pagina(&mut outra);
    assert_eq!(mostra, "aviso=-|nome:-:-|n:-:-|tentou=-");
    // A regra do modelo, sem `_volta`: o `Referer` deste site.
    let referer = format!("http://{e}/categorias/nova?de=menu");
    let corpo = format!("nome=&_csrf={token2}");
    let (status, volta, _) = envia(&mut outra, "/categorias", &corpo, &[("referer", &referer)]);
    assert_eq!((status, volta.as_deref()), (303, Some("/categorias/nova?de=menu")));
    let (mostra, token2) = pagina(&mut outra);
    assert_eq!(mostra, "aviso=-|nome:deve ter entre 1 e 60 caracteres:|n:-:-|tentou=-");
    // A conversão e o `validar()` do record, antes do controlador; um
    // `_volta` ou `Referer` de fora volta para `/`.
    for (n, erro) in [("abc", "esperava integer, veio \"abc\""), ("0", "deve ser no mínimo 1")] {
        let corpo = format!("n={n}&_csrf={token2}&_volta=https://mal.exemplo/x");
        let (status, volta, _) = envia(&mut outra, "/numero", &corpo, &[("referer", "https://mal.exemplo/y")]);
        assert_eq!((status, volta.as_deref()), (303, Some("/")));
        let (mostra, _) = pagina(&mut outra);
        assert_eq!(mostra, format!("aviso=-|nome:-:-|n:{erro}:{n}|tentou=-"));
    }
    let corpo = format!("n=7&_csrf={token2}&_volta=//mal.exemplo");
    assert_eq!(envia(&mut outra, "/numero", &corpo, &[]).2, "n=7");
    // O envio do runtime (`X-Titan-Form: 1`) recebe o 422 em JSON, e nada
    // fica para a página.
    let corpo = format!("nome=Casa&_csrf={token2}&_volta=/categorias/nova");
    let (status, volta, resposta) = envia(&mut outra, "/categorias", &corpo, &[("x-titan-form", "1")]);
    assert_eq!((status, volta), (422, None));
    assert_eq!(resposta, r#"{"erros":{"nome":"já existe outro registro com este valor"}}"#);
    let (mostra, _) = pagina(&mut outra);
    assert_eq!(mostra, "aviso=-|nome:-:-|n:-:-|tentou=-");
    // O JSON numa rota web também fica no 422 (não é um formulário).
    let (status, _, resposta) = http(
        e,
        "POST",
        "/numero",
        &[("cookie", &outra), ("x-titan-csrf", &token), ("content-type", "application/json")],
        r#"{"n":0}"#,
    );
    assert_eq!(status, 403, "o token é da outra sessão: {resposta}");
    let (status, _, resposta) = http(
        e,
        "POST",
        "/numero",
        &[("cookie", &outra), ("x-titan-csrf", &token2), ("content-type", "application/json")],
        r#"{"n":0}"#,
    );
    assert_eq!((status, resposta.as_str()), (422, r#"{"erros":{"n":"deve ser no mínimo 1"}}"#));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

const FONTE_T163: &str = r#"import web
import sessao

enum Forma
    Pix
    Cartao
end

record NovoGasto
    descricao: string    tamanho 1..50
    valor: decimal       minimo 0.01
    dia: data
    forma: Forma
    pago: boolean
    parcelas: integer    padrao 1, minimo 1, maximo 12
    nota: string?
    senha: string?
end

record Busca
    q: string?
    pagina: integer      padrao 1
end

componente Novo
    prop aviso: string
    visao "novo.html"
end

componente Procura
    prop q: string
    visao "procura.html"
end

function mostra(x: string?): string
    if x ~= nil then
        return x
    end
    return "-"
end

function novo(): Novo
    return {aviso = mostra(sessao.aviso())}
end

function cria(g: NovoGasto): web.Resposta
    sessao.avisa("Salvo: " .. g.descricao .. " em " .. g.parcelas .. "x")
    return web.redireciona(rota("novo"))
end

function atualiza(id: integer, g: NovoGasto): string
    return "atualiza " .. id .. " " .. g.descricao
end

function procura(b: Busca): Procura
    return {q = mostra(b.q)}
end

rotas web
    get "/novo" -> novo
    post "/gastos" -> cria
    put "/gastos/{id}" -> atualiza
    get "/procura" -> procura como tela
end
"#;

const NOVO_T163: &str = r#"<p>{aviso}</p>
<form acao={rota("cria")} class="f">
<input name="descricao">{@erro descricao}
<input name="valor">
<input name="dia">
<select name="forma"><option value="Pix">Pix</option><option>Cartao</option></select>
<input name="pago">
<input name="parcelas" value="1">
<textarea name="nota">nada</textarea>
<input name="senha" type="password">
<button>Salvar</button>
</form>
<form acao={rota("atualiza", 7)}><input name="descricao"><input name="valor"><input name="dia"><input name="forma"></form>
"#;

/// O valor do `_csrf` de uma página.
fn csrf_da_pagina(html: &str) -> String {
    let marca = "name=\"_csrf\" value=\"";
    let i = html.find(marca).expect("a página tem o _csrf") + marca.len();
    html[i..].split('"').next().expect("aspas").to_string()
}

/// T163: o `<form acao>` dos templates — o HTML gerado (o `action`, o
/// `method`, os campos ocultos e os atributos do tipo e das regras), a
/// reexibição depois de um envio que falhou, o PUT pelo `_metodo`, o
/// formulário GET numa tela com o mesmo HTML no navegador, e os erros de
/// compilação: o campo que não existe, o obrigatório que falta, o `method`
/// escrito e a regra D1.
#[test]
fn t163_formulario_tipado_nos_templates() {
    let dir = temp_dir("t163-form");
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, FONTE_T163).expect("grava");
    std::fs::write(dir.join("novo.html"), NOVO_T163).expect("grava");
    std::fs::write(
        dir.join("procura.html"),
        "<form acao={rota(\"procura\")}><input name=\"q\" type=\"search\" value={q}><input name=\"pagina\"></form>\n",
    )
    .expect("grava");
    let compila = || Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // O formulário GET da tela sai igual no navegador, sem nada da sessão.
    let js = std::fs::read_dir(dir.join("build").join("site").join("cliente").join("dist"))
        .expect("dist")
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().starts_with("site."))
        .map(|e| std::fs::read_to_string(e.path()).expect("lê"))
        .expect("o módulo do cliente");
    assert!(js.contains("` method=\"get\">`") && js.contains("` type=\"number\"`"), "{js}");
    assert!(!js.contains("_csrf"), "{js}");

    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t163 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let mut cookie = String::new();
    let pagina = |cookie: &mut String, caminho: &str| -> String {
        let (status, cab, corpo) = http(e, "GET", caminho, &[("cookie", cookie.as_str())], "");
        assert_eq!(status, 200, "{corpo}");
        if let Some(c) = cookie_da_sessao(&cab) {
            *cookie = valor_do_cookie(&c);
        }
        corpo
    };
    let html = pagina(&mut cookie, "/novo");
    let token = csrf_da_pagina(&html);
    for trecho in [
        "<p>-</p>",
        "<form class=\"f\" action=\"/gastos\" method=\"post\" data-titan-form=\"site:NovoGasto\"><input type=\"hidden\" \
         name=\"_csrf\" value=\"",
        "<input type=\"hidden\" name=\"_volta\" value=\"/novo\">",
        "<input name=\"descricao\" type=\"text\" required minlength=\"1\" maxlength=\"50\">",
        "<input name=\"valor\" type=\"text\" inputmode=\"decimal\" required>",
        "<input name=\"dia\" type=\"date\" required>",
        "<select name=\"forma\" required><option value=\"Pix\">Pix</option><option>Cartao</option></select>",
        "<input name=\"pago\" type=\"checkbox\">",
        "<input name=\"parcelas\" value=\"1\" type=\"number\" min=\"1\" max=\"12\">",
        "<textarea name=\"nota\">nada</textarea>",
        "<input name=\"senha\" type=\"password\">",
        "<form action=\"/gastos/7\" method=\"post\" data-titan-form=\"site:NovoGasto\"><input type=\"hidden\" \
         name=\"_metodo\" value=\"PUT\">",
    ] {
        assert!(html.contains(trecho), "falta {trecho:?} em:\n{html}");
    }
    // Os `{@erro}` saem vazios (T164: o lugar onde o `formulario.js`
    // escreve), sem `aria-invalid`.
    let com_mensagem = |html: &str| html.split("role=\"alert\">").skip(1).filter(|r| !r.starts_with("</span>")).count();
    assert!(html.contains("<input name=\"dia\" type=\"date\" required><span class=\"titan-erro\" id=\"titan-erro-dia\" \
                           role=\"alert\"></span>"), "{html}");
    assert!(com_mensagem(&html) == 0 && !html.contains("aria-invalid"), "{html}");

    // Um envio que falha na conversão volta com o que foi enviado (menos a
    // senha), o `aria-invalid` e a mensagem; uma vez só.
    let form = |cookie: &str| [("cookie", cookie.to_string()), ("content-type", "application/x-www-form-urlencoded".to_string())];
    let envia = |cookie: &mut String, caminho: &str, corpo: &str| {
        let cab = form(cookie);
        let cab: Vec<(&str, &str)> = cab.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let (status, resposta_cab, corpo) = http(e, "POST", caminho, &cab, corpo);
        if let Some(c) = cookie_da_sessao(&resposta_cab) {
            *cookie = valor_do_cookie(&c);
        }
        (status, location(&resposta_cab).map(str::to_string), corpo)
    };
    let enviado = format!(
        "_csrf={token}&_volta=%2Fnovo&descricao=Luz&valor=abc&dia=2026-12-11&forma=Cartao&pago=on&parcelas=3\
         &nota=%3Cb%3Eoi%3C%2Fb%3E&senha=segredo"
    );
    let (status, volta, _) = envia(&mut cookie, "/gastos", &enviado);
    assert_eq!((status, volta.as_deref()), (303, Some("/novo")));
    let html = pagina(&mut cookie, "/novo");
    for trecho in [
        "<input name=\"descricao\" type=\"text\" required minlength=\"1\" maxlength=\"50\" value=\"Luz\">",
        "<input name=\"valor\" type=\"text\" inputmode=\"decimal\" required aria-invalid=\"true\" \
         aria-describedby=\"titan-erro-valor\" value=\"abc\"><span class=\"titan-erro\" id=\"titan-erro-valor\" \
         role=\"alert\">esperava decimal, veio &quot;abc&quot;</span>",
        "<input name=\"dia\" type=\"date\" required value=\"2026-12-11\">",
        "<option value=\"Pix\">Pix</option><option selected>Cartao</option>",
        "<input name=\"pago\" type=\"checkbox\" checked>",
        "<input name=\"parcelas\" value=\"3\" type=\"number\" min=\"1\" max=\"12\">",
        "<textarea name=\"nota\">&lt;b&gt;oi&lt;/b&gt;</textarea>",
        "<input name=\"senha\" type=\"password\">",
    ] {
        assert!(html.contains(trecho), "falta {trecho:?} em:\n{html}");
    }
    assert!(!html.contains("segredo"), "a senha não volta: {html}");
    // O outro formulário da página não mostra os erros deste.
    assert!(html.contains("<form action=\"/gastos/7\" method=\"post\" data-titan-form="), "{html}");
    assert_eq!((com_mensagem(&html), html.matches("aria-invalid").count()), (1, 1), "{html}");
    let html = pagina(&mut cookie, "/novo");
    assert!(com_mensagem(&html) == 0 && !html.contains("value=\"Luz\""), "{html}");
    // O `validar()` do record: a mensagem no `{@erro}` que o autor escreveu.
    let token = csrf_da_pagina(&html);
    let (status, _, _) = envia(&mut cookie, "/gastos", &format!("_csrf={token}&_volta=%2Fnovo&descricao=&valor=2&dia=2026-12-11&forma=Pix"));
    assert_eq!(status, 303);
    let html = pagina(&mut cookie, "/novo");
    assert!(
        html.contains("<input name=\"descricao\" type=\"text\" required minlength=\"1\" maxlength=\"50\" aria-invalid=\"true\" \
                       aria-describedby=\"titan-erro-descricao\" value=\"\"><span class=\"titan-erro\" \
                       id=\"titan-erro-descricao\" role=\"alert\">"),
        "{html}"
    );
    // O sucesso: o 303 do controlador e o aviso.
    let token = csrf_da_pagina(&html);
    let (status, volta, _) =
        envia(&mut cookie, "/gastos", &format!("_csrf={token}&_volta=%2Fnovo&descricao=Luz&valor=32.90&dia=2026-12-11&forma=Pix"));
    assert_eq!((status, volta.as_deref()), (303, Some("/novo")));
    let html = pagina(&mut cookie, "/novo");
    assert!(html.contains("<p>Salvo: Luz em 1x</p>"), "{html}");
    // O PUT pelo `_metodo` do formulário.
    let token = csrf_da_pagina(&html);
    let (status, _, corpo) =
        envia(&mut cookie, "/gastos/7", &format!("_metodo=PUT&_csrf={token}&descricao=Gas&valor=1&dia=2026-12-11&forma=Pix"));
    assert_eq!((status, corpo.as_str()), (200, "atualiza 7 Gas"));
    // A tela com o formulário GET, desenhada pelo servidor.
    let html = pagina(&mut cookie, "/procura?q=luz");
    assert!(
        html.contains("<form action=\"/procura\" method=\"get\"><input name=\"q\" type=\"search\" value=\"luz\"><input name=\"pagina\" type=\"number\"></form>"),
        "{html}"
    );
    drop(s);

    // Os erros de compilação, com o `.html` e a posição (`--emit-rust`: o
    // erro sai antes de gerar o projeto, sem pagar o `cargo`, T90).
    let erro_de = |novo: &str, fonte: &str| -> String {
        std::fs::write(dir.join("novo.html"), novo).expect("grava");
        std::fs::write(&arquivo, fonte).expect("grava");
        let output = Command::new(titanc_bin())
            .arg(&arquivo)
            .arg("--out")
            .arg(&dir)
            .arg("--emit-rust")
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert!(!output.status.success());
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let h = format!("em '{}': ", dir.join("novo.html").display());
    let erro = erro_de("<form acao={rota(\"cria\")}>\n<input name=\"descricao\">\n<input name=\"valr\">\n{@erro nota2}\n</form>\n", FONTE_T163);
    for trecho in [
        "(linha 1, coluna 1): {H}o formulário de 'cria' não tem os campos 'valor', 'dia', 'forma' de \
         'NovoGasto', que são obrigatórios",
        "(linha 3, coluna 1): {H}o campo 'valr' não existe em 'NovoGasto', que a rota 'cria' recebe: os \
         campos são 'descricao', 'valor', 'dia', 'forma', 'pago', 'parcelas', 'nota', 'senha'.",
        "(linha 4, coluna 1): {H}o campo 'nota2' não existe em 'NovoGasto'",
    ] {
        let trecho = trecho.replace("{H}", &h);
        assert!(erro.contains(&trecho), "falta {trecho:?} em:\n{erro}");
    }
    let erro = erro_de("<form acao={rota(\"cria\")} method=\"post\"></form>\n", FONTE_T163);
    assert!(erro.contains(&"(linha 1, coluna 27): {H}`method` num `<form acao>`".replace("{H}", &h)), "{erro}");
    let erro = erro_de("<p>{@erro x}</p>\n", FONTE_T163);
    assert!(erro.contains("`{@erro campo}` só vale dentro de um `<form acao={rota(...)}>`"), "{erro}");
    // D1: o formulário de alteração numa tela, e a tela que escreve.
    let erro = erro_de(NOVO_T163, &FONTE_T163.replace("get \"/novo\" -> novo", "get \"/novo\" -> novo como tela"));
    assert!(
        erro.contains(&"(linha 2, coluna 1): {H}o formulário de 'cria' altera dados, e o componente 'Novo' \
                        roda no navegador"
            .replace("{H}", &h))
            && erro.contains("o formulário de 'atualiza' altera dados"),
        "{erro}"
    );
    let escreve = FONTE_T163
        .replace("import sessao\n", "import sessao\n\nmodelo Categoria\n    nome: string\nend\n\nrecord NovaCategoria\n    nome: string\nend\n")
        .replace(
            "function procura(b: Busca): Procura\n",
            "function procura(b: Busca): Procura\n    Categoria.criar({nome = \"x\"})\n",
        )
        .replace("get \"/procura\" -> procura como tela", "get \"/procura\" -> procura como tela permite escrita");
    let erro = erro_de(NOVO_T163, &escreve);
    assert!(
        erro.contains("a rota 'procura' (GET /procura) é `como tela`, e o controlador escreve no banco"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T164: o oráculo do formulário. O mesmo envio vai ao servidor (com
/// `X-Titan-Form: 1`, que responde o 422 em JSON) e ao `formulario.js` no
/// Node (o decodificador e o `titan_validar` do record compilado para o
/// cliente): as respostas têm de ser as mesmas, campo a campo e palavra
/// por palavra. Também: o `<form>` leva o `data-titan-form`, a página
/// carrega o `formulario.js`, e o 303 do envio pelo runtime vira o destino.
#[test]
fn t164_oraculo_do_formulario_servidor_e_navegador() {
    if !node_disponivel() {
        return;
    }
    let dir = temp_dir("t164-oraculo");
    let fonte = r#"import web
import sessao

enum Forma
    Pix
    Cartao
end

record NovoGasto
    descricao: string    tamanho 1..20
    valor: decimal       minimo 0.01
    dia: data
    forma: Forma
    pago: boolean
    parcelas: integer    padrao 1, minimo 1, maximo 12
    taxa: float?         minimo 0
    email: string?       formato email
    quando: data_hora?
    etiquetas: {string}
    obs: string          tamanho 0..30
end

componente Pagina
    prop x: integer
    visao "pagina.html"
end

function pagina(): Pagina
    return {x = 1}
end

function cria(g: NovoGasto): web.Resposta
    return web.redireciona("/feito?p=" .. g.parcelas)
end

rotas web
    get "/" -> pagina
    post "/g" -> cria
end
"#;
    std::fs::write(dir.join("site.titan"), fonte).expect("grava");
    std::fs::write(
        dir.join("pagina.html"),
        "<!doctype html><html><head><title>t</title></head><body><form acao={rota(\"cria\")}>\
         <input name=\"descricao\"><input name=\"valor\"><input name=\"dia\"><input name=\"forma\">\
         <textarea name=\"obs\"></textarea></form></body></html>\n",
    )
    .expect("grava");
    let output = Command::new(titanc_bin()).arg(dir.join("site.titan")).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    // Os envios: para cada campo, um valor de uma lista com os casos
    // difíceis (vazio, ausente, sinal, expoente, vírgula, caixa, acento,
    // quebra de linha, aspas, data impossível).
    let opcoes: &[(&str, &[Option<&str>])] = &[
        ("descricao", &[None, Some(""), Some("Luz"), Some("ação \"x\""), Some("linha\nnova"), Some("vinte e um caracteres!")]),
        ("valor", &[None, Some(""), Some("32.90"), Some("3,5"), Some("1.149,90"), Some("1,149.90"), Some("0"), Some("-1"), Some("1e2"), Some("0.001")]),
        ("dia", &[None, Some("2026-12-11"), Some("2026-02-30"), Some("11/12/2026"), Some("")]),
        ("forma", &[None, Some("Pix"), Some("Cartao"), Some("pix"), Some("")]),
        ("pago", &[None, Some("on"), Some("true"), Some("0"), Some("talvez")]),
        ("parcelas", &[None, Some(""), Some("3"), Some("+5"), Some("007"), Some("13"), Some("1.5"), Some(" 2")]),
        ("taxa", &[None, Some(""), Some("1.5"), Some("-0.5"), Some(".5"), Some("1e400"), Some("nan"), Some("5."), Some("2,5")]),
        ("email", &[None, Some(""), Some("a@b.com"), Some("a@b"), Some("sem arroba")]),
        ("quando", &[None, Some(""), Some("2026-12-11T10:00:00Z"), Some("2026-12-11T10:00"), Some("2026-12-11 10:00:00-03:00")]),
        ("etiquetas", &[None, Some("a"), Some("")]),
        ("obs", &[None, Some(""), Some("ok"), Some("trinta e um caracteres, um a mais")]),
    ];
    let mut semente: u64 = 0x5eed_7164;
    let mut proximo = |n: usize| {
        semente = semente.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((semente >> 33) as usize) % n
    };
    let codifica = |v: &str| -> String {
        v.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => (b as char).to_string(),
                b' ' => "+".to_string(),
                outro => format!("%{outro:02X}"),
            })
            .collect()
    };
    // Metade sorteia todos os campos (quase sempre com erro); a outra
    // metade parte de um envio válido e muda um campo só.
    let valido = |campo: &str| match campo {
        "descricao" => Some("Luz"),
        "valor" => Some("32.90"),
        "dia" => Some("2026-12-11"),
        "forma" => Some("Pix"),
        "obs" => Some(""),
        _ => None,
    };
    let mut envios = Vec::new();
    for n in 0..300 {
        let mutado = if n % 2 == 0 { None } else { Some(proximo(opcoes.len())) };
        let mut partes = Vec::new();
        for (i, (campo, valores)) in opcoes.iter().enumerate() {
            let v = match mutado {
                Some(m) if m != i => valido(campo),
                _ => valores[proximo(valores.len())],
            };
            if let Some(v) = v {
                partes.push(format!("{campo}={}", codifica(v)));
                if *campo == "etiquetas" && proximo(2) == 0 {
                    partes.push("etiquetas=b".to_string());
                }
            }
        }
        envios.push(partes.join("&"));
    }

    // O servidor.
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t164 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let (_, cab, pagina) = http(e, "GET", "/", &[], "");
    assert!(pagina.contains("method=\"post\" data-titan-form=\"site:NovoGasto\">"), "{pagina}");
    // O `string` aceita o vazio: o HTML não o exige preenchido (T168).
    assert!(pagina.contains("<input name=\"descricao\" type=\"text\" required minlength=\"1\" maxlength=\"20\">"), "{pagina}");
    assert!(pagina.contains("<textarea name=\"obs\" maxlength=\"30\"></textarea>"), "{pagina}");
    assert!(pagina.contains("<script type=\"module\" src=\"/_titan/titan/formulario."), "{pagina}");
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let marca = "name=\"_csrf\" value=\"";
    let i = pagina.find(marca).expect("_csrf") + marca.len();
    let token = pagina[i..].split('"').next().expect("token").to_string();
    let cabecalhos = [
        ("cookie", cookie.as_str()),
        ("x-titan-csrf", token.as_str()),
        ("x-titan-form", "1"),
        ("content-type", "application/x-www-form-urlencoded"),
    ];
    let mut do_servidor = Vec::new();
    for envio in &envios {
        let (status, cab, corpo) = http(e, "POST", "/g", &cabecalhos, envio);
        do_servidor.push(match status {
            // O 303 do controlador, pelo runtime: o destino, sem seguir.
            204 => {
                assert!(location(&cab).is_none());
                assert!(cab.iter().any(|(n, v)| n == "x-titan-destino" && v.starts_with("/feito?p=")), "{cab:?}");
                "ok".to_string()
            }
            422 => corpo,
            outro => panic!("{envio}: {outro} {corpo}"),
        });
    }
    drop(s);

    // O navegador, no Node.
    let src = dir.join("build").join("site").join("cliente").join("src");
    std::fs::write(dir.join("envios.json"), format!("[{}]", envios.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(",")))
        .expect("grava");
    let roteiro = format!(
        "import {{ readFileSync }} from 'node:fs';\n\
         import {{ NovoGasto }} from {:?};\n\
         import {{ erros_do_envio }} from {:?};\n\
         const envios = JSON.parse(readFileSync({:?}, 'utf8'));\n\
         for (const envio of envios) {{\n\
           const erros = erros_do_envio(NovoGasto, [...new URLSearchParams(envio)]);\n\
           if (erros === null) {{ console.log('?'); continue; }}\n\
           if (erros.size === 0) {{ console.log('ok'); continue; }}\n\
           const ordem = [...erros].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));\n\
           console.log(JSON.stringify({{ erros: Object.fromEntries(ordem) }}));\n\
         }}\n",
        format!("file://{}", src.join("site.js").display()),
        format!("file://{}", src.join("titan").join("formulario.js").display()),
        dir.join("envios.json").display().to_string(),
    );
    std::fs::write(dir.join("oraculo.mjs"), roteiro).expect("grava");
    let node = Command::new("node").arg(dir.join("oraculo.mjs")).output().expect("roda o node");
    assert!(node.status.success(), "{}", String::from_utf8_lossy(&node.stderr));
    let do_navegador: Vec<String> = String::from_utf8_lossy(&node.stdout).lines().map(str::to_string).collect();
    assert_eq!(do_navegador.len(), envios.len());
    let mut comparados = 0;
    let mut com_erro = 0;
    for ((envio, servidor), navegador) in envios.iter().zip(&do_servidor).zip(&do_navegador) {
        if navegador == "?" {
            continue;
        }
        assert_eq!(navegador, servidor, "o envio {envio:?} difere");
        comparados += 1;
        com_erro += usize::from(servidor != "ok");
    }
    // Quase todos os envios são decididos no navegador, e há dos dois tipos.
    assert!(comparados >= 290 && com_erro > 100 && comparados - com_erro > 40, "{comparados} {com_erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

const FONTE_T148: &str = r#"import json

enum Forma
    Pix
    Cartao
end

modelo Categoria
    nome: string          tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Gasto
    descricao: string     tamanho 1..200
    valor: decimal        casas 2, minimo 0.01
    dia: data             indice
    forma: Forma
    categoria: Categoria
    nota: string?         privado
    criado_em: data_hora  automatico
end

function descreve(g: Gasto): string
    return g.descricao .. " (" .. g.categoria_id .. ") " .. g.valor .. " " .. g.dia
end

function main(args: {string}): integer
    local g: Gasto = {descricao = "Mercado", valor = 32.90, dia = "2026-12-11", forma = Pix, categoria_id = 3, nota = "segredo"}
    local h = g
    h.categoria_id = 4
    print(descreve(g))
    print(descreve(h))
    print(json.codifica(g))
    print(json.codifica({g, h}))
    local c: Categoria = {nome = "Casa"}
    print(json.codifica(c))
    if json.codifica(g) == json.codifica(h) then print("iguais") else print("diferentes") end
    h.categoria_id = 3
    if json.codifica(g) == json.codifica(h) then print("iguais") else print("diferentes") end
    local n? = g.nota
    if n ~= nil then print("nota: " .. n) end
    print(g.categoria.nome)
    return 0
end
"#;

// ---- T150: consultas -------------------------------------------------

/// As tabelas e as linhas do teste da T150, no layout do `titan-db` para o
/// SQLite: decimal como inteiro escalado pelas casas (2 no padrão), data
/// em texto ISO, boolean em 0/1 e enum pelo nome da variante. A T153 vai
/// gerar essas tabelas; aqui, à mão.
const BANCO_T150: &[&str] = &[
    r#"CREATE TABLE "categoria" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL UNIQUE)"#,
    r#"CREATE TABLE "gasto" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "descricao" TEXT NOT NULL,
       "valor" INTEGER NOT NULL, "dia" TEXT NOT NULL, "forma" TEXT NOT NULL, "pago" INTEGER NOT NULL,
       "categoria_id" INTEGER REFERENCES "categoria"("id"), "nota" TEXT)"#,
    r#"INSERT INTO "categoria" ("nome") VALUES ('Casa'), ('Lazer')"#,
    r#"INSERT INTO "gasto" ("descricao", "valor", "dia", "forma", "pago", "categoria_id", "nota") VALUES
       ('Luz', 3290, '2026-12-11', 'Pix', 1, 1, NULL),
       ('Cinema', 2500, '2026-11-30', 'Cartao', 0, 2, 'com amigos'),
       ('luz extra', 1, '2026-12-01', 'Pix', 1, 1, ''),
       ('Lanche', 750, '2025-06-01', 'Dinheiro', 0, NULL, NULL),
       ('Mercado', 15000, '2026-12-05', 'Cartao', 1, 1, NULL),
       ('Taxa 2%', 100, '2026-12-06', 'Pix', 0, NULL, 'banco')"#,
];

/// Cria o SQLite do teste com o próprio `titan-db`.
fn prepara_sqlite(arquivo: &Path, comandos: &[&str]) {
    let url = format!("sqlite:{}", arquivo.display());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime do tokio")
        .block_on(async {
            let banco = titan_db::Banco::conecta(&url, 1).await.expect("abre o SQLite");
            for comando in comandos {
                banco.executa_texto(comando).await.unwrap_or_else(|e| panic!("{comando}: {e:?}"));
            }
            banco.fecha().await;
        });
}

/// T150: as consultas de um modelo, compiladas para Rust, contra um SQLite
/// de verdade — filtros, ordem, página, os fins e o `agrupar` com
/// `selecionar`. Sem `TITAN_BANCO_URL`, o programa sai com 1 e diz o que
/// falta; no alvo JS, a consulta não compila.
#[test]
fn t150_consultas_no_sqlite() {
    let dir = temp_dir("t150-consultas");
    let fonte = dir.join("gastos.titan");
    std::fs::write(&fonte, FONTE_T150).expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let banco = dir.join("gastos.db");
    prepara_sqlite(&banco, BANCO_T150);
    let rust = Command::new(dir.join("gastos"))
        .env("TITAN_BANCO_URL", format!("sqlite:{}", banco.display()))
        .output()
        .expect("executa ./gastos");
    assert_eq!(rust.status.code(), Some(0), "{}", String::from_utf8_lossy(&rust.stderr));
    assert_eq!(String::from_utf8_lossy(&rust.stdout), SAIDA_T150);

    let sem_url = Command::new(dir.join("gastos"))
        .env_remove("TITAN_BANCO_URL")
        .output()
        .expect("executa ./gastos");
    assert_eq!(sem_url.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&sem_url.stderr)
            .contains("defina TITAN_BANCO_URL (sqlite://dados.db, postgres://... ou mysql://...)."),
        "{}",
        String::from_utf8_lossy(&sem_url.stderr)
    );

    let js = Command::new(titanc_bin())
        .args(["--alvo", "js", "--node", "--out"])
        .arg(dir.join("js"))
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&js);
    assert_eq!(js.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&js.stderr).contains(
            "as consultas, o Active Record de um modelo e a `tarefa(...)` vão ao banco, que é do servidor e só existe \
             no alvo Rust; no cliente, peça os dados ao servidor."
        ),
        "{}",
        String::from_utf8_lossy(&js.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Conferida à parte: `contem` diferencia maiúsculas ("Luz" entra pelo
/// `comeca_com`), a média é (32.90 + 7.50 + 1.00) / 3, o `agrupar` por
/// categoria parte de 2026 (o "Lanche" fica de fora), o dia da semana vai
/// de 1 (segunda) a 7 (domingo), e o `%` procurado é literal.
const SAIDA_T150: &str = "Lanche 7.50 2025-06-01\nluz extra 0.01 2026-12-01\nLuz 32.90 2026-12-11\n\
contar: 3\nexiste: não\nsoma: 216.41\nmedia: 13.8\nmaior: 2026-12-11\nsem categoria: Lanche\n\
cat 1: 182.91 x3\ncat 2: 25.00 x1\ncat nenhuma: 1.00 x1\n2025-6: 7.50\n2026-11: 25.00\n2026-12: 183.91\n\
pagina 2: 2 luz extra\nfim de semana sem pagar: 2\nprimeira com nota: Cinema\ninjeção: 1\n";

const FONTE_T150: &str = r#"import tempo

enum Forma
    Pix
    Cartao
    Dinheiro
end

modelo Categoria
    nome: string   tamanho 1..60, unico
end

modelo Gasto
    descricao: string  tamanho 1..200
    valor: decimal
    dia: data
    forma: Forma
    pago: boolean
    categoria: Categoria?
    nota: string?
end

record PorCategoria
    categoria_id: integer?
    total: decimal
    vezes: integer
    media: float?
end

record PorMes
    ano: integer
    mes: integer
    total: decimal
end

function por_categoria(desde: data): {PorCategoria}
    return Gasto.onde(dia >= desde).agrupar(categoria_id).ordenar_desc(soma(valor))
        .selecionar({categoria_id = categoria_id, total = soma(valor), vezes = contar(), media = media(valor)})
end

function main(args: {string}): integer
    local busca: string? = "luz"
    local c = Gasto.ordenar(dia, descricao)
    if busca ~= nil then
        c = c.onde(descricao.contem(busca) or descricao.comeca_com("L") or descricao.procura(busca .. "!"))
    end
    for g in c.todos() do
        print(g.descricao .. " " .. g.valor .. " " .. g.dia)
    end
    print("contar: " .. Gasto.onde(pago).contar())
    if Gasto.onde(valor > 1000).existe() then
        print("existe: sim")
    else
        print("existe: não")
    end
    print("soma: " .. Gasto.soma(valor))
    local m? = Gasto.onde(forma.em({Pix, Dinheiro}) and valor.entre(1, 40)).media(valor)
    if m ~= nil then
        print("media: " .. m)
    end
    local maior? = Gasto.maximo(dia)
    if maior ~= nil then
        print("maior: " .. maior)
    end
    local p? = Gasto.onde(categoria_id == nil).ordenar_desc(valor).primeiro()
    if p ~= nil then
        print("sem categoria: " .. p.descricao)
    end
    for t in por_categoria("2026-01-01") do
        local cat = "nenhuma"
        local cid? = t.categoria_id
        if cid ~= nil then
            cat = "" .. cid
        end
        print("cat " .. cat .. ": " .. t.total .. " x" .. t.vezes)
    end
    local meses: {PorMes} = Gasto.agrupar(tempo.ano(dia), tempo.mes(dia)).ordenar(tempo.ano(dia), tempo.mes(dia))
        .selecionar({ano = tempo.ano(dia), mes = tempo.mes(dia), total = soma(valor)})
    for x in meses do
        print(x.ano .. "-" .. x.mes .. ": " .. x.total)
    end
    local pagina = Gasto.ordenar(id).pagina(2, 2).todos()
    print("pagina 2: " .. #pagina .. " " .. pagina[1].descricao)
    local fim = Gasto.onde(tempo.dia_da_semana(dia) >= 6 and not pago).contar()
    print("fim de semana sem pagar: " .. fim)
    local primeira? = Gasto.onde(nota ~= nil).minimo(descricao)
    if primeira ~= nil then
        print("primeira com nota: " .. primeira)
    end
    -- Valores com aspas e curingas chegam como dados, e não como SQL.
    print("injeção: " .. Gasto.onde(descricao.contem("%") or descricao == "x' OR '1'='1").contar())
    return 0
end
"#;

// ---- T151: Active Record ----------------------------------------------

const BANCO_T151: &[&str] = &[
    r#"CREATE TABLE "categoria" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL UNIQUE)"#,
    r#"CREATE TABLE "tag" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL)"#,
    r#"CREATE TABLE "gasto" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "descricao" TEXT NOT NULL,
       "valor" INTEGER NOT NULL, "dia" TEXT NOT NULL, "forma" TEXT NOT NULL, "pago" INTEGER NOT NULL,
       "categoria_id" INTEGER REFERENCES "categoria"("id"), "nota" TEXT, "criado_em" INTEGER NOT NULL)"#,
    r#"CREATE TABLE "gasto_tag" ("gasto_id" INTEGER NOT NULL, "tag_id" INTEGER NOT NULL)"#,
    r#"INSERT INTO "tag" ("nome") VALUES ('casa'), ('mensal')"#,
    r#"INSERT INTO "gasto_tag" VALUES (1, 2), (1, 1), (2, 2)"#,
];

/// T151: `criar` (literal, record com os campos e valor do modelo),
/// `salvar` (insere o novo, atualiza o lido), `excluir`, `buscar`, `com`
/// das três relações e as operações em massa, no SQLite. As regras do
/// record e o `unico` param a gravação com o erro do campo, e salvar o que
/// foi excluído é erro.
#[test]
fn t151_active_record_no_sqlite() {
    let dir = temp_dir("t151-active-record");
    let fonte = dir.join("ar.titan");
    std::fs::write(&fonte, FONTE_T151).expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("warning"), "{}", String::from_utf8_lossy(&output.stderr));
    let banco = dir.join("ar.db");
    prepara_sqlite(&banco, BANCO_T151);
    let roda = |args: &[&str]| {
        Command::new(dir.join("ar"))
            .args(args)
            .env("TITAN_BANCO_URL", format!("sqlite:{}", banco.display()))
            .output()
            .expect("executa ./ar")
    };
    let rust = roda(&[]);
    assert_eq!(rust.status.code(), Some(0), "{}", String::from_utf8_lossy(&rust.stderr));
    assert_eq!(String::from_utf8_lossy(&rust.stdout), SAIDA_T151);
    for (arg, erro) in [
        ("repetido", "o registro de 'Categoria' é inválido: nome: já existe outro registro com este valor.\n"),
        ("massa", "o registro de 'Gasto' é inválido: descricao: deve ter entre 1 e 200 caracteres.\n"),
        ("excluido", "o registro 4 de 'Gasto' não existe mais: foi excluído?\n"),
        (
            "invalido",
            "o registro de 'Gasto' é inválido: descricao: deve ter entre 1 e 200 caracteres; valor: deve ser no mínimo 0.01.\n",
        ),
    ] {
        let saida = roda(&[arg]);
        assert_eq!(saida.status.code(), Some(1), "{arg}");
        assert_eq!(String::from_utf8_lossy(&saida.stdout), "", "{arg}");
        assert_eq!(String::from_utf8_lossy(&saida.stderr), erro, "{arg}");
    }

    let js = Command::new(titanc_bin())
        .args(["--alvo", "js", "--node", "--out"])
        .arg(dir.join("js"))
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&js);
    assert_eq!(js.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&js.stderr).contains("as consultas, o Active Record de um modelo e a `tarefa(...)` vão ao banco"),
        "{}",
        String::from_utf8_lossy(&js.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// As tags do "Luz" vêm em ordem de id; o `atualizar` em massa muda os dois
/// que não estavam pagos ("Luz" e "Avulso"); o laço exclui o "Avulso", sem
/// categoria, e o `excluir` em massa leva o "Luz" (35 > 30).
const SAIDA_T151: &str = "categorias: 1 2\nluz: 1 32.90\ncriado_em preenchido\ncinema: 2\navulso: 3\n\
buscar: Luz 35.00 (Casa) #casa #mensal\ntodos: Luz 35.00 (Casa) #casa #mensal\n\
todos: Cinema 25.00 (Lazer) #mensal\ntodos: Avulso 7.50 (sem categoria)\nCasa: 1 gasto(s)\nLazer: 1 gasto(s)\n\
atualizados: 2\npagos: 3\ndepois de excluir: 2\nem massa: 1\nsobrou: 1\n";

const FONTE_T151: &str = r#"enum Forma
    Pix
    Cartao
end

modelo Categoria
    nome: string   tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Tag
    nome: string  tamanho 1..20
    gastos: {Gasto}
end

modelo Gasto
    descricao: string  tamanho 1..200
    valor: decimal     minimo 0.01
    dia: data
    forma: Forma
    pago: boolean
    categoria: Categoria?
    tags: {Tag}
    nota: string?  privado
    criado_em: data_hora  automatico
end

record NovoGasto
    descricao: string
    valor: decimal
    dia: data
    forma: Forma
    pago: boolean
    categoria_id: integer?
end

function mostra(g: Gasto): string
    local cat = "sem categoria"
    local c? = g.categoria
    if c ~= nil then
        cat = c.nome
    end
    local tags = ""
    for t in g.tags do
        tags = tags .. " #" .. t.nome
    end
    return g.descricao .. " " .. g.valor .. " (" .. cat .. ")" .. tags
end

function main(args: {string}): integer
    if #args > 0 then
        if args[1] == "repetido" then
            local c = Categoria.criar({nome = "Casa"})
            print(c.nome)
        elseif args[1] == "massa" then
            local n = Gasto.onde(pago).atualizar({descricao = ""})
            print("n: " .. n)
        elseif args[1] == "excluido" then
            local g = Gasto.criar({descricao = "Some", valor = 1, dia = "2026-12-01", forma = Pix, pago = false, categoria_id = nil, nota = nil})
            g:excluir()
            g:excluir()
            g.valor = 2
            g:salvar()
        else
            local g = Gasto.criar({descricao = "", valor = 0, dia = "2026-12-01", forma = Pix, pago = false, categoria_id = nil, nota = nil})
            print("g: " .. g.id)
        end
        return 0
    end
    local casa = Categoria.criar({nome = "Casa"})
    local lazer = Categoria.criar({nome = "Lazer"})
    print("categorias: " .. casa.id .. " " .. lazer.id)
    local dados: NovoGasto = {descricao = "Luz", valor = 32.90, dia = "2026-12-11", forma = Pix, pago = false, categoria_id = casa.id}
    local luz = Gasto.criar(dados)
    print("luz: " .. luz.id .. " " .. luz.valor)
    if luz.criado_em > "2026-01-01T00:00:00Z" then
        print("criado_em preenchido")
    end
    local cinema: Gasto = {descricao = "Cinema", valor = 25, dia = "2026-11-30", forma = Cartao, pago = true, categoria_id = lazer.id, nota = "com amigos"}
    cinema:salvar()
    print("cinema: " .. cinema.id)
    local avulso = Gasto.criar({descricao = "Avulso", valor = 7.5, dia = "2026-12-01", forma = Pix, pago = false, categoria_id = nil, nota = nil})
    print("avulso: " .. avulso.id)
    luz.valor = 35
    luz:salvar()
    local lido? = Gasto.com(categoria, tags).buscar(luz.id)
    if lido ~= nil then
        print("buscar: " .. mostra(lido))
    end
    for g in Gasto.com(categoria, tags).ordenar(id).todos() do
        print("todos: " .. mostra(g))
    end
    for c in Categoria.com(gastos).ordenar(nome).todos() do
        print(c.nome .. ": " .. #c.gastos .. " gasto(s)")
    end
    local n = Gasto.onde(pago == false).atualizar({pago = true, nota = "quitado"})
    print("atualizados: " .. n)
    print("pagos: " .. Gasto.onde(pago).contar())
    for g in Gasto.onde(categoria_id == nil).todos() do
        g:excluir()
    end
    print("depois de excluir: " .. Gasto.contar())
    print("em massa: " .. Gasto.onde(valor > 30).excluir())
    print("sobrou: " .. Gasto.contar())
    return 0
end
"#;

/// T151 numa API: o `criar` de uma rota que viola a regra ou o `unico`
/// responde 422 com os campos, e nada é gravado; `buscar` com `com` leva a
/// relação ao JSON; `salvar` e `excluir` em massa pelas rotas.
#[test]
fn t151_active_record_numa_rota_responde_422_com_os_campos() {
    let dir = temp_dir("t151-api");
    let fonte = dir.join("api.titan");
    std::fs::write(&fonte, FONTE_T151_API).expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let banco = dir.join("api.db");
    prepara_sqlite(
        &banco,
        &[
            r#"CREATE TABLE "categoria" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL UNIQUE)"#,
            r#"CREATE TABLE "gasto" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "descricao" TEXT NOT NULL,
               "valor" INTEGER NOT NULL, "pago" INTEGER NOT NULL,
               "categoria_id" INTEGER REFERENCES "categoria"("id"), "criado_em" INTEGER NOT NULL)"#,
        ],
    );
    let servidor = ServidorDeTeste::subir_com(
        &dir.join("api"),
        &[("TITAN_BANCO_URL", &format!("sqlite:{}", banco.display()))],
    );
    let e = servidor.endereco.as_str();
    let json = [("content-type", "application/json")];
    let (st, _, corpo) = http(e, "POST", "/api/categorias", &json, r#"{"nome":"Casa"}"#);
    assert_eq!((st, corpo.as_str()), (200, r#"{"id":1,"nome":"Casa"}"#));
    let (st, _, corpo) = http(e, "POST", "/api/categorias", &json, r#"{"nome":"Casa"}"#);
    assert_eq!((st, corpo.as_str()), (422, r#"{"erros":{"nome":"já existe outro registro com este valor"}}"#));
    let (st, _, corpo) = http(e, "POST", "/api/categorias", &json, r#"{"nome":""}"#);
    assert_eq!((st, corpo.as_str()), (422, r#"{"erros":{"nome":"deve ter entre 1 e 60 caracteres"}}"#));
    let (st, _, corpo) = http(e, "POST", "/api/gastos", &json, r#"{"descricao":"","valor":"0","pago":false}"#);
    assert_eq!(
        (st, corpo.as_str()),
        (422, r#"{"erros":{"descricao":"deve ter entre 1 e 200 caracteres","valor":"deve ser no mínimo 0.01"}}"#)
    );
    let (st, _, corpo) =
        http(e, "POST", "/api/gastos", &json, r#"{"descricao":"Luz","valor":"32.90","pago":false,"categoria_id":1}"#);
    assert_eq!(st, 200, "{corpo}");
    assert!(corpo.contains(r#""id":1,"pago":false,"valor":"32.90"}"#), "{corpo}");
    assert!(corpo.contains(r#""criado_em":"20"#), "{corpo}");
    http(e, "POST", "/api/gastos", &json, r#"{"descricao":"Cinema","valor":"25.00","pago":true,"categoria_id":null}"#);
    let (st, _, corpo) = http(e, "GET", "/api/gastos/1", &[], "");
    assert_eq!(st, 200);
    assert!(corpo.starts_with(r#"{"categoria":{"id":1,"nome":"Casa"},"categoria_id":1,"#), "{corpo}");
    assert_eq!(http(e, "GET", "/api/gastos/9", &[], "").0, 404);
    let (st, _, corpo) = http(e, "PUT", "/api/gastos/1/pago", &[], "");
    assert_eq!(st, 200);
    assert!(corpo.contains(r#""pago":true"#), "{corpo}");
    assert_eq!(http(e, "GET", "/api/categorias", &[], "").2, r#"[{"gastos":1,"id":1,"nome":"Casa"}]"#);
    assert_eq!(http(e, "DELETE", "/api/gastos/2", &[], "").2, "1");
    assert_eq!(http(e, "DELETE", "/api/gastos/2", &[], "").2, "0");
    drop(servidor);
    let _ = std::fs::remove_dir_all(&dir);
}

const FONTE_T151_API: &str = r#"import web

modelo Categoria
    nome: string   tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Gasto
    descricao: string  tamanho 1..200
    valor: decimal     minimo 0.01
    pago: boolean
    categoria: Categoria?
    criado_em: data_hora  automatico
end

record NovaCategoria
    nome: string
end

record NovoGasto
    descricao: string
    valor: decimal
    pago: boolean
    categoria_id: integer?
end

record Resumo
    id: integer
    nome: string
    gastos: integer
end

function cria_categoria(dados: NovaCategoria): Categoria
    return Categoria.criar(dados)
end

function cria_gasto(dados: NovoGasto): Gasto
    return Gasto.criar(dados)
end

function pega(i: integer): Gasto?
    return Gasto.com(categoria).buscar(i)
end

function categorias(): {Resumo}
    local saida: {Resumo} = {}
    for c in Categoria.com(gastos).ordenar(nome).todos() do
        saida[#saida + 1] = {id = c.id, nome = c.nome, gastos = #c.gastos}
    end
    return saida
end

function paga(i: integer): Gasto?
    local g? = Gasto.buscar(i)
    if g ~= nil then
        g.pago = true
        g:salvar()
    end
    return g
end

function apaga(i: integer): integer
    return Gasto.onde(id == i).excluir()
end

rotas api "/api"
    post "/categorias" -> cria_categoria
    get "/categorias" -> categorias
    post "/gastos" -> cria_gasto
    get "/gastos/{i}" -> pega
    put "/gastos/{i}/pago" -> paga
    delete "/gastos/{i}" -> apaga
end
"#;

// ---- T152: transação por requisição, `ligar` e a chave estrangeira -----

/// T152 num servidor: quem escreve roda numa transação (o 422 do segundo
/// `criar` e o erro de execução depois do primeiro desfazem o primeiro), a
/// chave estrangeira violada é 422 no campo, `ligar` e `desligar` (também
/// num parâmetro), excluir com as ligações, o `get` com `permite escrita`,
/// a tabela com quem escreve e o servidor que não sobe sem o banco.
#[test]
fn t152_transacao_por_requisicao_no_sqlite() {
    let dir = temp_dir("t152-transacao");
    let fonte = dir.join("api.titan");
    std::fs::write(&fonte, FONTE_T152).expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("warning"), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("api");

    let tabela = Command::new(&binario).arg("rotas").env_remove("TITAN_BANCO_URL").output().expect("./api rotas");
    assert_eq!(
        String::from_utf8_lossy(&tabela.stdout),
        "POST    /api/gastos          cria  [escreve]\n\
         POST    /api/dois            cria_dois  [escreve]\n\
         POST    /api/quebra          quebra  [escreve]\n\
         POST    /api/ligar           liga  [escreve]\n\
         POST    /api/desligar        desliga  [escreve]\n\
         GET     /api/gastos/{i}      resumo\n\
         GET     /api/contar          contar\n\
         DELETE  /api/gastos/{i}      apaga  [escreve]\n\
         DELETE  /api/categorias/{i}  apaga_categoria  [escreve]\n\
         GET     /api/confirmar/{i}   confirma  [escreve: permite escrita]\n"
    );
    // Sem o banco, o servidor não sobe: o erro vem antes de ouvir.
    let sem_banco = Command::new(&binario)
        .env_remove("TITAN_BANCO_URL")
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .output()
        .expect("./api sem banco");
    assert_eq!(sem_banco.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&sem_banco.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&sem_banco.stderr),
        "defina TITAN_BANCO_URL (sqlite://dados.db, postgres://... ou mysql://...).\n"
    );

    let banco = dir.join("api.db");
    prepara_sqlite(
        &banco,
        &[
            r#"CREATE TABLE "categoria" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL UNIQUE)"#,
            r#"CREATE TABLE "tag" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "nome" TEXT NOT NULL)"#,
            r#"CREATE TABLE "gasto" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "descricao" TEXT NOT NULL,
               "valor" INTEGER NOT NULL, "categoria_id" INTEGER REFERENCES "categoria"("id"))"#,
            r#"CREATE TABLE "gasto_tag" ("gasto_id" INTEGER NOT NULL REFERENCES "gasto"("id"),
               "tag_id" INTEGER NOT NULL REFERENCES "tag"("id"))"#,
            r#"INSERT INTO "categoria" ("nome") VALUES ('Casa')"#,
        ],
    );
    let servidor =
        ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", &format!("sqlite:{}", banco.display()))]);
    let e = servidor.endereco.as_str();
    let json = [("content-type", "application/json")];
    let pede = |metodo: &str, caminho: &str, corpo: &str| {
        let (st, _, corpo) = http(e, metodo, caminho, if corpo.is_empty() { &[] } else { &json }, corpo);
        (st, corpo)
    };
    let esperado: &[(&str, &str, &str, u16, &str)] = &[
        ("POST", "/api/gastos", r#"{"descricao":"Luz","valor":"32.90","categoria_id":1}"#, 200,
         r#"{"categoria_id":1,"descricao":"Luz","id":1,"valor":"32.90"}"#),
        ("POST", "/api/gastos", r#"{"descricao":"Água","valor":"10.00","categoria_id":99}"#, 422,
         r#"{"erros":{"categoria_id":"não existe 'Categoria' com este id"}}"#),
        // O primeiro `criar` dos dois é desfeito com o 422 do segundo.
        ("POST", "/api/dois", r#"{"descricao":"Par","valor":"1.00","categoria_id":null}"#, 422,
         r#"{"erros":{"descricao":"deve ter entre 1 e 200 caracteres"}}"#),
        ("GET", "/api/contar", "", 200, "1"),
        ("POST", "/api/ligar", r#"{"gasto":1,"tag":"casa"}"#, 200, r#"{"descricao":"Luz","id":1,"tags":["casa"]}"#),
        ("POST", "/api/ligar", r#"{"gasto":1,"tag":"mensal"}"#, 200, r#"{"descricao":"Luz","id":1,"tags":["casa","mensal"]}"#),
        ("POST", "/api/ligar", r#"{"gasto":1,"tag":"casa"}"#, 200, r#"{"descricao":"Luz","id":1,"tags":["casa","mensal"]}"#),
        ("POST", "/api/desligar", r#"{"gasto":1,"tag":"mensal"}"#, 200, r#"{"descricao":"Luz","id":1,"tags":["casa"]}"#),
        ("DELETE", "/api/categorias/1", "", 422,
         r#"{"erros":{"id":"outros registros apontam para este: exclua-os ou mude-os antes"}}"#),
        ("GET", "/api/confirmar/1", "", 200, "1"),
        ("GET", "/api/gastos/1", "", 200, r#"{"descricao":"confirmado","id":1,"tags":["casa"]}"#),
        ("DELETE", "/api/gastos/1", "", 200, "1"),
        ("GET", "/api/contar", "", 200, "0"),
        ("DELETE", "/api/categorias/1", "", 200, "1"),
    ];
    for (metodo, caminho, corpo, status, resposta) in esperado {
        assert_eq!(pede(metodo, caminho, corpo), (*status, resposta.to_string()), "{metodo} {caminho} {corpo}");
    }
    // O erro de execução depois do `criar` também desfaz: 500, e nada fica.
    let (st, corpo) = pede("POST", "/api/quebra", r#"{"descricao":"Quebra","valor":"1.00","categoria_id":null}"#);
    assert_eq!(st, 500, "{corpo}");
    assert_eq!(pede("GET", "/api/contar", ""), (200, "0".to_string()));
    drop(servidor);
    let _ = std::fs::remove_dir_all(&dir);
}

const FONTE_T152: &str = r#"import web

modelo Categoria
    nome: string   tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Tag
    nome: string  tamanho 1..20
    gastos: {Gasto}
end

modelo Gasto
    descricao: string  tamanho 1..200
    valor: decimal     minimo 0.01
    categoria: Categoria?
    tags: {Tag}
end

record NovoGasto
    descricao: string
    valor: decimal
    categoria_id: integer?
end

record Par
    gasto: integer
    tag: string
end

record Resumo
    id: integer
    descricao: string
    tags: {string}
end

local criados = 0

function cria(dados: NovoGasto): Gasto
    criados = criados + 1
    return Gasto.criar(dados)
end

-- Grava dois e falha no segundo: o primeiro não pode ficar.
function cria_dois(dados: NovoGasto): integer
    local um = Gasto.criar({descricao = dados.descricao .. " 1", valor = dados.valor, categoria_id = nil})
    local dois = Gasto.criar({descricao = "", valor = dados.valor, categoria_id = nil})
    return um.id + dois.id
end

function quebra(dados: NovoGasto): integer
    local um = Gasto.criar({descricao = dados.descricao, valor = dados.valor, categoria_id = nil})
    local xs: {integer} = {}
    return um.id + xs[5]
end

function liga(par: Par): Resumo?
    local g? = Gasto.buscar(par.gasto)
    if g ~= nil then
        local t? = Tag.onde(nome == par.tag).primeiro()
        if t ~= nil then
            g:ligar(tags, t)
        else
            local nova = Tag.criar({nome = par.tag})
            g:ligar(tags, nova)
        end
    end
    return resumo(par.gasto)
end

function solta(g: Gasto, t: Tag)
    g:desligar(tags, t)
end

function desliga(par: Par): Resumo?
    local g? = Gasto.buscar(par.gasto)
    local t? = Tag.onde(nome == par.tag).primeiro()
    if g ~= nil then
        if t ~= nil then
            solta(g, t)
        end
    end
    return resumo(par.gasto)
end

function resumo(i: integer): Resumo?
    local g? = Gasto.com(tags).buscar(i)
    if g ~= nil then
        local nomes: {string} = {}
        for t in g.tags do
            nomes[#nomes + 1] = t.nome
        end
        return {id = g.id, descricao = g.descricao, tags = nomes}
    end
    return nil
end

function contar(): integer
    return Gasto.contar()
end

function remove(g: Gasto)
    g:excluir()
end

function apaga(i: integer): integer
    local g? = Gasto.buscar(i)
    if g ~= nil then
        remove(g)
        return 1
    end
    return 0
end

function apaga_categoria(i: integer): integer
    return Categoria.onde(id == i).excluir()
end

function confirma(i: integer): integer
    return Gasto.onde(id == i).atualizar({descricao = "confirmado"})
end

rotas api "/api"
    post "/gastos" -> cria
    post "/dois" -> cria_dois
    post "/quebra" -> quebra
    post "/ligar" -> liga
    post "/desligar" -> desliga
    get "/gastos/{i}" -> resumo
    get "/contar" -> contar
    delete "/gastos/{i}" -> apaga
    delete "/categorias/{i}" -> apaga_categoria
    get "/confirmar/{i}" -> confirma permite escrita
end
"#;

// ---- T153: migrações -------------------------------------------------------

/// Os modelos da T153, com tabelas próprias (`t153a_*`): o teste também roda
/// no Postgres e no MySQL de teste, que outros testes compartilham.
const FONTE_T153: &str = r#"import web

enum Forma
    Pix
    Cartao
end

modelo Categoria
    tabela "t153a_categoria"
    nome: string  tamanho 1..60, unico
    gastos: {Gasto}
end

modelo Tag
    tabela "t153a_tag"
    nome: string  tamanho 1..20
    gastos: {Gasto}
end

modelo Gasto
    tabela "t153a_gasto"
    descricao: string  tamanho 1..200
    valor: decimal     minimo 0.01
    forma: Forma
    dia: data
    categoria: Categoria?
    tags: {Tag}
end

record NovaCategoria
    nome: string
end

record NovoGasto
    descricao: string
    valor: decimal
    forma: Forma
    dia: data
    categoria_id: integer?
end

record Par
    gasto: integer
    tag: string
end

function cria_categoria(dados: NovaCategoria): Categoria
    return Categoria.criar(dados)
end

function cria(dados: NovoGasto): Gasto
    return Gasto.criar(dados)
end

function pega(i: integer): Gasto?
    return Gasto.buscar(i)
end

function liga(par: Par): integer
    local g? = Gasto.buscar(par.gasto)
    if g ~= nil then
        local nova = Tag.criar({nome = par.tag})
        g:ligar(tags, nova)
        return 1
    end
    return 0
end

function tags_de(i: integer): {string}
    local nomes: {string} = {}
    local g? = Gasto.com(tags).buscar(i)
    if g ~= nil then
        for t in g.tags do
            nomes[#nomes + 1] = t.nome
        end
    end
    return nomes
end

function apaga_categoria(i: integer): integer
    return Categoria.onde(id == i).excluir()
end

rotas api "/api"
    post "/categorias" -> cria_categoria
    post "/gastos" -> cria
    get "/gastos/{i}" -> pega
    post "/ligar" -> liga
    get "/gastos/{i}/tags" -> tags_de
    delete "/categorias/{i}" -> apaga_categoria
end
"#;

/// A migração que `titan migracao criar` escreve para o projeto em `dir`:
/// a diferença entre nada e os modelos, pela mesma biblioteca.
fn migracao_inicial(dir: &Path) -> String {
    let opts = titanc::driver::Options {
        input: PathBuf::new(),
        manifesto: Some(dir.to_path_buf()),
        out_dir: dir.to_path_buf(),
        emit_rust: false,
        verbose: false,
        gpu: false,
        alvo: titanc::driver::Alvo::Rust,
        node: false,
        emit_js: false,
        rapido: false,
    };
    let (desejado, padroes) = titanc::driver::esquema_do_projeto(&opts).expect("o esquema dos modelos");
    let dif = titan_esquema::diferenca(&Default::default(), &desejado, &padroes).expect("a diferença");
    titan_esquema::escreve_migracao("0001_inicial", &dif.operacoes)
}

/// T153 pela linha de comando: um projeto com `migracoes/` compila com as
/// migrações embutidas; `./api migracao` mostra o estado, aplica e reverte;
/// o servidor não sobe com migração pendente; e as tabelas que a migração
/// cria são as que o código gerado lê e grava (o `unico`, a chave
/// estrangeira, a tabela de ligação, o enum, a data e o decimal). No SQLite
/// sempre; no Postgres e no MySQL de teste quando `TITAN_TESTE_POSTGRES` e
/// `TITAN_TESTE_MYSQL` dizem onde estão.
#[test]
fn t153_migracoes_pelo_binario() {
    let dir = temp_dir("t153-migracoes");
    write_projeto(
        &dir,
        &[
            (
                "titan.toml",
                "[pacote]\nnome = \"api153\"\nprincipal = \"src/app.titan\"\n\n\
                 [web]\nbancos = [\"sqlite\", \"postgres\", \"mysql\"]\n",
            ),
            ("src/app.titan", FONTE_T153),
        ],
    );
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    let inicial = migracao_inicial(&dir);
    for trecho in [
        "criar_tabela = \"t153a_categoria\"",
        "{ nome = \"forma\", tipo = \"enum\" }",
        "{ nome = \"categoria_id\", tipo = \"inteiro\", nulo = true, referencia = \"t153a_categoria\" }",
        "criar_indice = \"uq_t153a_categoria_nome\"",
    ] {
        assert!(inicial.contains(trecho), "falta {trecho:?} em:\n{inicial}");
    }
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), &inicial).expect("grava a migração");

    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("warning"), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("api153");

    let mut bancos = vec![("SQLite", format!("sqlite:{}", dir.join("api.db").display()))];
    for (nome, var) in [("Postgres", "TITAN_TESTE_POSTGRES"), ("MySQL", "TITAN_TESTE_MYSQL")] {
        match std::env::var(var) {
            Ok(url) if !url.is_empty() => bancos.push((nome, url)),
            _ => eprintln!("t153: {var} não definida; o {nome} fica de fora."),
        }
    }
    for (nome, url) in &bancos {
        let migracao = |args: &[&str]| {
            let out = Command::new(&binario)
                .arg("migracao")
                .args(args)
                .env("TITAN_BANCO_URL", url)
                .output()
                .expect("./api153 migracao");
            assert_never_panics(&out);
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        // O que uma execução interrompida deixou.
        migracao(&["reverter", "9"]);

        let (st, saida, _) = migracao(&["estado"]);
        assert_eq!(st, Some(0), "{nome}");
        assert!(saida.contains("[ ] 0001_inicial\n"), "{nome}: {saida}");
        assert!(saida.contains(&format!("1 pendente: rode `{} migracao aplicar`.", binario.display())), "{nome}: {saida}");

        // Com a migração pendente, o servidor não sobe.
        let recusa = Command::new(&binario)
            .env("TITAN_BANCO_URL", url)
            .env("TITAN_ENDERECO", "127.0.0.1:0")
            .output()
            .expect("./api153 com pendente");
        assert_eq!(recusa.status.code(), Some(1), "{nome}");
        assert_eq!(
            String::from_utf8_lossy(&recusa.stderr),
            format!(
                "há 1 migração pendente (0001_inicial): rode `{} migracao aplicar` primeiro.\n",
                binario.display()
            ),
            "{nome}"
        );

        assert_eq!(migracao(&["aplicar"]), (Some(0), "aplicada: 0001_inicial\n".to_string(), String::new()), "{nome}");
        assert_eq!(
            migracao(&["aplicar"]),
            (Some(0), "nada a aplicar: o banco está em dia.\n".to_string(), String::new()),
            "{nome}"
        );
        let (_, saida, _) = migracao(&["estado"]);
        assert!(saida.contains("[x] 0001_inicial  (aplicada em "), "{nome}: {saida}");
        assert!(saida.ends_with("o banco está em dia.\n"), "{nome}: {saida}");

        let servidor = ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", url)]);
        let e = servidor.endereco.as_str();
        let json = [("content-type", "application/json")];
        let pede = |metodo: &str, caminho: &str, corpo: &str| {
            let (st, _, corpo) = http(e, metodo, caminho, if corpo.is_empty() { &[] } else { &json }, corpo);
            (st, corpo)
        };
        let esperado: &[(&str, &str, &str, u16, &str)] = &[
            ("POST", "/api/categorias", r#"{"nome":"Casa"}"#, 200, r#"{"id":1,"nome":"Casa"}"#),
            // O índice único que a migração criou vira o erro do campo.
            ("POST", "/api/categorias", r#"{"nome":"Casa"}"#, 422, r#"{"erros":{"nome":"já existe outro registro com este valor"}}"#),
            ("POST", "/api/gastos", r#"{"descricao":"Luz","valor":"32.90","forma":{"tipo":"Pix"},"dia":"2026-12-11","categoria_id":1}"#, 200,
             r#"{"categoria_id":1,"descricao":"Luz","dia":"2026-12-11","forma":{"tipo":"Pix"},"id":1,"valor":"32.90"}"#),
            // A chave estrangeira também.
            ("POST", "/api/gastos", r#"{"descricao":"Água","valor":"10","forma":{"tipo":"Cartao"},"dia":"2026-12-10","categoria_id":99}"#, 422,
             r#"{"erros":{"categoria_id":"não existe 'Categoria' com este id"}}"#),
            ("POST", "/api/ligar", r#"{"gasto":1,"tag":"casa"}"#, 200, "1"),
            ("GET", "/api/gastos/1/tags", "", 200, r#"["casa"]"#),
            ("GET", "/api/gastos/1", "", 200, r#"{"categoria_id":1,"descricao":"Luz","dia":"2026-12-11","forma":{"tipo":"Pix"},"id":1,"valor":"32.90"}"#),
            ("DELETE", "/api/categorias/1", "", 422, r#"{"erros":{"id":"outros registros apontam para este: exclua-os ou mude-os antes"}}"#),
        ];
        for (metodo, caminho, corpo, status, resposta) in esperado {
            assert_eq!(pede(metodo, caminho, corpo), (*status, resposta.to_string()), "{nome}: {metodo} {caminho} {corpo}");
        }
        drop(servidor);

        assert_eq!(migracao(&["reverter"]), (Some(0), "revertida: 0001_inicial\n".to_string(), String::new()), "{nome}");
        let (_, saida, _) = migracao(&["estado"]);
        assert!(saida.contains("[ ] 0001_inicial\n"), "{nome}: {saida}");
        assert_eq!(
            migracao(&["reverter"]),
            (Some(0), "nada a reverter: nenhuma migração está aplicada.\n".to_string(), String::new()),
            "{nome}"
        );
        eprintln!("t153: migrações conferidas no {nome}");
    }
    // O SQL para revisão não precisa do banco.
    let out = Command::new(&binario)
        .args(["migracao", "sql", "1", "--banco", "postgres"])
        .env_remove("TITAN_BANCO_URL")
        .output()
        .expect("./api153 migracao sql");
    let sql = String::from_utf8_lossy(&out.stdout);
    assert!(sql.starts_with("-- 0001_inicial: aplicar no Postgres\n"), "{sql}");
    assert!(sql.contains("CREATE UNIQUE INDEX \"uq_t153a_categoria_nome\" ON \"t153a_categoria\" (\"nome\");"), "{sql}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T153: uma migração que não confere com as anteriores para a compilação,
/// com o nome do arquivo e a linha.
#[test]
fn t153_migracao_que_nao_confere_e_erro_de_compilacao() {
    let dir = temp_dir("t153-migracao-errada");
    write_projeto(
        &dir,
        &[
            ("titan.toml", "[pacote]\nnome = \"api\"\nprincipal = \"src/app.titan\"\n"),
            ("src/app.titan", "modelo Nota\n    texto: string  tamanho 1..10\nend\n\nfunction main(args: {string}): integer\n    return 0\nend\n"),
        ],
    );
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(
        dir.join("migracoes/0001_inicial.toml"),
        "[[operacao]]\ncriar_tabela = \"nota\"\ncolunas = [{ nome = \"id\", tipo = \"id\" }]\n",
    )
    .expect("grava a 0001");
    std::fs::write(
        dir.join("migracoes/0002_texto.toml"),
        "[[operacao]]\nremover_coluna = \"texto\"\ntabela = \"nota\"\ntipo = \"texto\"\n",
    )
    .expect("grava a 0002");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--emit-rust", "--manifesto"])
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(!output.status.success());
    let erro = String::from_utf8_lossy(&output.stderr);
    assert!(erro.contains("migracoes/: 0002_texto"), "{erro}");
    // Sem a 0002, o Rust gerado leva a 0001.
    std::fs::remove_file(dir.join("migracoes/0002_texto.toml")).expect("tira a 0002");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--emit-rust", "--manifesto"])
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = String::from_utf8_lossy(&output.stdout);
    assert!(
        rust.contains("pub static TITAN_MIGRACOES: &[titan_db::Migracao] = &[\n    titan_db::Migracao { nome: \"0001_inicial\", texto: \"[[operacao]]\\ncriar_tabela"),
        "{rust}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- T154: sementes --------------------------------------------------------

const DADOS_T154: &str = r#"modelo Categoria
    tabela "t154_categoria"
    nome: string  tamanho 1..60, unico
end

record NovaCategoria
    nome: string
end

function contar(): integer
    return Categoria.contar()
end

function cria(dados: NovaCategoria): Categoria
    return Categoria.criar(dados)
end
"#;

const APP_T154: &str = r#"import dados

rotas api "/api"
    get "/contar" -> dados.contar
    post "/categorias" -> dados.cria
end
"#;

/// Idempotentes pelo que o autor escreve: buscam antes de criar. Com a
/// categoria "quebra" no banco, gravam uma e falham na seguinte.
const SEMENTES_T154: &str = r#"import dados

local function categoria(n: string)
    local c? = dados.Categoria.onde(nome == n).primeiro()
    if c == nil then
        dados.Categoria.criar({nome = n})
    end
end

function semear()
    categoria("Casa")
    categoria("Mercado")
    local q? = dados.Categoria.onde(nome == "quebra").primeiro()
    if q ~= nil then
        categoria("Lazer")
        dados.Categoria.criar({nome = ""})
    end
end
"#;

/// T154 pela linha de comando: `./api semear` precisa das migrações
/// aplicadas, roda a `semear()` (de novo, sem duplicar) e, quando ela falha,
/// sai com 1 e a mensagem, sem deixar nada gravado.
#[test]
fn t154_semear_pelo_binario() {
    let dir = temp_dir("t154-sementes");
    write_projeto(
        &dir,
        &[
            (
                "titan.toml",
                "[pacote]\nnome = \"api154\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ndados = \"src/dados.titan\"\n\n\
                 [web]\nsementes = \"src/sementes.titan\"\n",
            ),
            ("src/app.titan", APP_T154),
            ("src/dados.titan", DADOS_T154),
            ("src/sementes.titan", SEMENTES_T154),
        ],
    );
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("warning"), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("api154");
    let url = format!("sqlite:{}", dir.join("api.db").display());
    let roda = |args: &[&str]| {
        let out = Command::new(&binario).args(args).env("TITAN_BANCO_URL", &url).output().expect("./api154");
        assert_never_panics(&out);
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let contar = || {
        let servidor = ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", &url)]);
        let (st, _, corpo) = http(&servidor.endereco, "GET", "/api/contar", &[], "");
        assert_eq!(st, 200, "{corpo}");
        corpo
    };

    // Sem as tabelas, as sementes não rodam.
    assert_eq!(
        roda(&["semear"]),
        (
            Some(1),
            String::new(),
            format!("há 1 migração pendente (0001_inicial): rode `{} migracao aplicar` primeiro.\n", binario.display())
        )
    );
    assert_eq!(roda(&["migracao", "aplicar"]).0, Some(0));
    assert_eq!(roda(&["semear"]), (Some(0), "sementes plantadas.\n".to_string(), String::new()));
    assert_eq!(roda(&["semear"]), (Some(0), "sementes plantadas.\n".to_string(), String::new()));
    assert_eq!(contar(), "2");

    // Com "quebra", a "Lazer" é gravada e a seguinte falha: nada fica.
    {
        let servidor = ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", &url)]);
        let (st, _, corpo) =
            http(&servidor.endereco, "POST", "/api/categorias", &[("content-type", "application/json")], r#"{"nome":"quebra"}"#);
        assert_eq!(st, 200, "{corpo}");
    }
    assert_eq!(
        roda(&["semear"]),
        (
            Some(1),
            String::new(),
            "as sementes falharam: o registro de 'Categoria' é inválido: nome: deve ter entre 1 e 60 caracteres.\n\
             Nada foi gravado.\n"
                .to_string()
        )
    );
    assert_eq!(contar(), "3");
    let (st, _, erro) = roda(&["outro"]);
    assert_eq!(st, Some(2));
    assert_eq!(
        erro,
        "comando desconhecido 'outro': use `servir` (o padrão), `rotas`, `openapi`, `saude`, `migracao` ou `semear`.\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T154: a `semear` que falta, que tem outra assinatura ou é `local`, e as
/// sementes num programa que não é servidor, são erros de compilação no
/// arquivo de sementes.
#[test]
fn t154_erros_das_sementes() {
    let casos: &[(&str, &str, &str)] = &[
        (
            APP_T154,
            "import dados\n\nfunction plantar()\nend\n",
            "erro de tipo (linha 1, coluna 1): em 'sementes': o arquivo de sementes precisa declarar `function semear()`, \
             sem parâmetros e sem retorno: é ela que `./app semear` roda.",
        ),
        (
            APP_T154,
            "function semear(n: integer)\nend\n",
            "erro de tipo (linha 1, coluna 10): em 'sementes': a `semear` das sementes é `function semear()`, sem \
             parâmetros e sem retorno.",
        ),
        (
            APP_T154,
            "function semear(): integer\n    return 1\nend\n",
            "erro de tipo (linha 1, coluna 10): em 'sementes': a `semear` das sementes é `function semear()`, sem \
             parâmetros e sem retorno.",
        ),
        (
            APP_T154,
            "local function semear()\nend\n",
            "erro de tipo (linha 1, coluna 16): em 'sementes': a `semear` das sementes não pode ser `local`: `./app \
             semear` a chama de fora do módulo.",
        ),
        (
            "import dados\n\nfunction main(args: {string}): integer\n    return 0\nend\n",
            "function semear()\nend\n",
            "erro de tipo (linha 1, coluna 1): em 'sementes': as sementes são do servidor (um programa com `rotas`), e \
             rodam com `./app semear`: tire `sementes` de [web] no titan.toml, ou chame o código delas da `main`.",
        ),
    ];
    for (i, (app, sementes, esperado)) in casos.iter().enumerate() {
        let dir = temp_dir(&format!("t154-erro-{i}"));
        write_projeto(
            &dir,
            &[
                (
                    "titan.toml",
                    "[pacote]\nnome = \"api\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ndados = \"src/dados.titan\"\n\n\
                     [web]\nsementes = \"src/sementes.titan\"\n",
                ),
                ("src/app.titan", app),
                ("src/dados.titan", DADOS_T154),
                ("src/sementes.titan", sementes),
            ],
        );
        let output = Command::new(titanc_bin())
            .args(["--alvo", "rust", "--emit-rust", "--manifesto"])
            .arg(&dir)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert!(!output.status.success(), "{sementes}");
        let erro = String::from_utf8_lossy(&output.stderr);
        assert!(erro.contains(esperado), "{sementes}: {erro}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// T166: o erro vira página para quem pede HTML, com `erro -> f` trocando a
/// padrão por um componente do programa; as `rotas api` ficam em JSON.
#[test]
fn t166_paginas_de_erro_em_html() {
    let dir = temp_dir("t166-erros");
    let fonte = r#"import web

componente Falhou
    prop status: integer
    prop mensagem: string
    prop id: string
    visao "falhou.html"
end

componente Ola
    prop nome: string
    visao "ola.html"
end

function falhou(status: integer, mensagem: string, id: string): Falhou
    if status == 403 then
        local vazio: {string} = {}
        return {status = status, mensagem = vazio[1], id = id}
    end
    return {status = status, mensagem = mensagem, id = id}
end

function ola(nome: string): Ola
    return {nome = nome}
end

function quebra(n: integer): integer
    local vazio: {integer} = {}
    return vazio[n]
end

function item(id: integer): integer
    return id
end

function some(): web.Resposta
    return web.status(404)
end

function proprio(): web.Resposta
    return web.json(404, "{\"erro\":\"meu\"}")
end

function grava(): string
    return "gravou"
end

rotas web
    erro -> falhou
    get "/ola/{nome}" -> ola
    get "/quebra/{n}" -> quebra
    get "/some" -> some
    get "/proprio" -> proprio
    post "/grava" -> grava
end

rotas api "/api"
    get "/itens/{id}" -> item
    get "/quebra/{n}" -> quebra
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    std::fs::write(
        dir.join("falhou.html"),
        "<main class=\"falhou\"><h1>Ops: {mensagem}</h1>{#se status == 500}<p>Código <code>{id}</code></p>{/se}</main>\n",
    )
    .expect("grava");
    std::fs::write(dir.join("ola.html"), "<p>Olá, {nome}</p>\n").expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t166 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let html = [("accept", "text/html,application/xhtml+xml,*/*;q=0.8")];
    let pagina = |cab: &[(String, String)]| {
        assert_eq!(cabecalho(cab, "content-type"), Some("text/html; charset=utf-8"));
        assert!(cabecalho(cab, "content-security-policy").is_some_and(|c| c.contains("default-src 'self'")));
    };

    let (status, _, corpo) = http(e, "GET", "/ola/ana", &html, "");
    assert_eq!((status, corpo.trim()), (200, "<p>Olá, ana</p>"));

    // O caminho que não existe, com a página do programa na casca.
    let (status, cab, corpo) = http(e, "GET", "/nada", &html, "");
    assert_eq!(status, 404, "{corpo}");
    pagina(&cab);
    assert!(corpo.starts_with("<!doctype html>") && corpo.contains("<title>Página não encontrada</title>"), "{corpo}");
    assert!(corpo.contains("<h1>Ops: Não encontrado.</h1>") && !corpo.contains("Código"), "{corpo}");
    // Quem não pede HTML recebe o de antes.
    let (status, cab, _) = http(e, "GET", "/nada", &[], "");
    assert_eq!(status, 404);
    assert_ne!(cabecalho(&cab, "content-type"), Some("text/html; charset=utf-8"));

    // O 500 mostra o id e nada do erro.
    let (status, cab, corpo) = http(e, "GET", "/quebra/3", &html, "");
    assert_eq!(status, 500, "{corpo}");
    pagina(&cab);
    let id = cabecalho(&cab, "x-request-id").expect("id").to_string();
    assert!(corpo.contains(&format!("<h1>Ops: Erro interno.</h1><p>Código <code>{id}</code></p>")), "{corpo}");
    assert!(!corpo.contains("índice") && !corpo.contains("vazio"), "{corpo}");

    // `web.status(404)` ganha a página; o JSON que o programa escolheu fica.
    let (status, cab, corpo) = http(e, "GET", "/some", &html, "");
    assert_eq!(status, 404);
    pagina(&cab);
    assert!(corpo.contains("<h1>Ops: Não encontrado.</h1>"), "{corpo}");
    let (status, _, corpo) = http(e, "GET", "/proprio", &html, "");
    assert_eq!((status, corpo.as_str()), (404, "{\"erro\":\"meu\"}"));

    // As `rotas api` respondem JSON a quem quer que peça.
    let (status, cab, corpo) = http(e, "GET", "/api/quebra/3", &html, "");
    assert_eq!(status, 500);
    assert_eq!(cabecalho(&cab, "content-type"), Some("application/json"));
    assert!(corpo.starts_with("{\"erro\":\"erro interno\""), "{corpo}");
    let (status, cab, _) = http(e, "GET", "/api/itens/abc", &html, "");
    assert_eq!((status, cabecalho(&cab, "content-type")), (404, Some("application/json")));
    // O caminho que não existe debaixo do prefixo delas também.
    let (status, cab, _) = http(e, "GET", "/api/nada", &html, "");
    assert_eq!(status, 404);
    assert_ne!(cabecalho(&cab, "content-type"), Some("text/html; charset=utf-8"));

    // A página do programa falhou (o 403 da origem): vale a padrão.
    let (status, cab, corpo) = http(e, "POST", "/grava", &[html[0], ("origin", "https://mal.exemplo")], "");
    assert_eq!(status, 403, "{corpo}");
    pagina(&cab);
    assert!(corpo.contains("<h1>Acesso negado</h1>") && corpo.contains("veio de outro site"), "{corpo}");
    assert!(!corpo.contains("<style") && !corpo.contains("<script"), "{corpo}");
}

/// T167: a suíte de segurança, num programa só — o XSS no texto, no
/// atributo, no URL e nas props de uma tela; o `privado` fora da página,
/// das props e do JSON; o CSRF; o redirecionamento aberto pelo `_volta`; a
/// sessão adulterada e a de outro host; os cabeçalhos, o cookie e os
/// métodos; e as regras de compilação (o GET que escreve, o formulário de
/// alteração numa tela). Os itens do ASVS que cada parte confere estão em
/// `docs/seguranca.md`.
#[test]
fn t167_suite_de_seguranca() {
    let dir = temp_dir("t167-seguranca");
    let app = r#"import web
import sessao
import telas

record Novo
    nome: string  tamanho 1..20
end

function eco(texto: string, url: string): telas.Eco
    return {texto = texto, url = url, conta = {nome = texto, senha = "segredo-da-conta"}}
end

function conta(): telas.Conta
    return {nome = "Ana", senha = "segredo-da-conta"}
end

function token(): string
    return sessao.token_csrf()
end

function cria(novo: Novo): web.Resposta
    sessao.define("papel", "leitor")
    return web.redireciona("/feito")
end

function papel(): string
    local p? = sessao.le("papel")
    if p ~= nil then
        return p
    end
    return "anonimo"
end

rotas web
    get "/eco" -> eco como tela
    get "/token" -> token
    post "/cria" -> cria
end

rotas api "/api"
    get "/conta" -> conta
    get "/papel" -> papel
end
"#;
    let arquivos: &[(&str, &str)] = &[
        ("titan.toml", "[pacote]\nnome = \"site\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ntelas = \"src/telas.titan\"\n"),
        ("src/telas.titan", "modelo Conta\n    nome: string\n    senha: string  privado\nend\n\n\
                             componente Eco\n    prop texto: string\n    prop url: string\n    prop conta: Conta\n    visao \"eco.html\"\nend\n"),
        ("src/eco.html", "<main><p class=\"texto\">{texto}</p><p title=\"{texto}\">atributo</p><a href={url}>link</a><span>{conta.nome}</span></main>\n"),
        ("src/app.titan", app),
    ];
    for (caminho, conteudo) in arquivos {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    }
    let compila = || {
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc")
    };
    let output = compila();
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t167 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();

    // ---- XSS: texto, atributo, URL e props (ASVS V5.3.1, V5.3.3) ----
    let (status, cab, pagina) = http(
        e,
        "GET",
        "/eco?texto=%22%3E%3C%2Fscript%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E&url=%20JavaScript%3Aalert(1)",
        &[],
        "",
    );
    assert_eq!(status, 200, "{pagina}");
    let escapado = "&quot;&gt;&lt;/script&gt;&lt;script&gt;alert(1)&lt;/script&gt;";
    assert!(pagina.contains(&format!(">{escapado}</p>")), "texto: {pagina}");
    assert!(pagina.contains(&format!("title=\"{escapado}\"")), "atributo: {pagina}");
    assert!(pagina.contains("href=\"#\">link</a>"), "URL: {pagina}");
    // (As props levam o URL como dado; o render do navegador o troca também.)
    assert!(!pagina.contains("<script>alert(1)") && !pagina.contains("href=\" JavaScript"), "{pagina}");
    // As props vão num `<script type="application/json">` com `<` escapado:
    // o texto não fecha o bloco.
    assert!(pagina.contains("\\u003c/script\\u003e\\u003cscript\\u003ealert(1)"), "props: {pagina}");
    assert_eq!(pagina.matches("</script>").count(), pagina.matches("<script").count(), "{pagina}");
    // O parâmetro repetido (V5.1.1): vale o primeiro, e cada parâmetro tem
    // uma origem só, a que a rota declara.
    let (_, _, repetido) = http(e, "GET", "/eco?texto=um&texto=dois&url=b", &[], "");
    assert!(repetido.contains(">um</p>") && !repetido.contains("dois"), "{repetido}");
    // A CSP da página não libera script inline nem `eval` (V14.4.3).
    let csp = cabecalho(&cab, "content-security-policy").expect("csp");
    assert!(csp.starts_with("default-src 'self'") && !csp.contains("unsafe-inline") && !csp.contains("unsafe-eval"), "{csp}");

    // ---- `privado` fora da página, das props e do JSON (V8.3.4) ----
    assert!(!pagina.contains("segredo-da-conta") && !pagina.contains("senha"), "{pagina}");
    let (_, _, props) = http(e, "GET", "/eco?texto=a&url=b", &[("accept", "application/vnd.titan.props+json")], "");
    assert!(props.contains("\"conta\":{\"id\":0,\"nome\":\"a\"}") && !props.contains("segredo"), "{props}");
    let (status, cab, json) = http(e, "GET", "/api/conta", &[], "");
    assert_eq!((status, json.as_str()), (200, "{\"id\":0,\"nome\":\"Ana\"}"));
    // O JSON da API vem como anexo (V14.4.2).
    assert_eq!(cabecalho(&cab, "content-disposition"), Some("attachment; filename=\"api.json\""));
    let bundle = std::fs::read_dir(dir.join("build/site/cliente/dist"))
        .expect("dist")
        .filter_map(Result::ok)
        .map(|a| std::fs::read_to_string(a.path()).unwrap_or_default())
        .collect::<String>();
    assert!(!bundle.contains("segredo-da-conta"), "o bundle não leva dado do servidor");

    // ---- CSRF (V4.2.2, V13.2.3) ----
    let (_, cab, token) = http(e, "GET", "/token", &[], "");
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let form = [("content-type", "application/x-www-form-urlencoded"), ("cookie", cookie.as_str())];
    let (status, _, _) = http(e, "POST", "/cria", &form, "nome=Ana");
    assert_eq!(status, 403, "sem token");
    let (status, _, _) = http(e, "POST", "/cria", &form, "nome=Ana&_csrf=AAAA");
    assert_eq!(status, 403, "token errado");
    let (status, _, _) = http(e, "POST", "/cria", &[form[0]], &format!("nome=Ana&_csrf={token}"));
    assert_eq!(status, 403, "token de outra sessão");
    let (status, _, _) = http(e, "POST", "/cria", &[form[0], form[1], ("origin", "https://mal.exemplo")], &format!("nome=Ana&_csrf={token}"));
    assert_eq!(status, 403, "de outro site");

    // ---- O redirecionamento aberto pelo `_volta` (V5.1.5) ----
    for (volta, destino) in [
        ("https%3A%2F%2Fmal.exemplo%2F", "/"),
        ("%2F%2Fmal.exemplo", "/"),
        ("%2F%5Cmal.exemplo", "/"),
        ("javascript%3Aalert(1)", "/"),
        ("%2Feco%3Ftexto%3Da", "/eco?texto=a"),
    ] {
        let (status, cab, _) = http(e, "POST", "/cria", &form, &format!("nome=&_csrf={token}&_volta={volta}"));
        assert_eq!((status, cabecalho(&cab, "location")), (303, Some(destino)), "{volta}");
    }

    // ---- A sessão: cifrada, adulterada, de outro host (V3.4, V6.2.1) ----
    let (status, cab, _) = http(e, "POST", "/cria", &form, &format!("nome=Ana&_csrf={token}"));
    assert_eq!(status, 303);
    let com_papel = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie novo"));
    assert!(!com_papel.contains("leitor"), "o conteúdo vai cifrado");
    let (_, _, p) = http(e, "GET", "/api/papel", &[("cookie", com_papel.as_str())], "");
    assert_eq!(p, "\"leitor\"");
    let meio = com_papel.len() / 2;
    let trocado = if &com_papel[meio..=meio] == "A" { "B" } else { "A" };
    let adulterado = format!("{}{trocado}{}", &com_papel[..meio], &com_papel[meio + 1..]);
    let (status, cab, p) = http(e, "GET", "/api/papel", &[("cookie", adulterado.as_str())], "");
    assert_eq!((status, p.as_str()), (200, "\"anonimo\""), "adulterado vale como sem sessão");
    assert!(cookie_da_sessao(&cab).is_some_and(|c| c.starts_with("titan_sessao=; ")), "e o cookie sai");
    // Fora do loopback, só o `__Host-` vale (V3.4.4): o cookie sem o prefixo
    // (que um subdomínio vizinho poderia plantar) não é lido.
    let fora = ("host", "loja.exemplo");
    let (_, _, p) = http(e, "GET", "/api/papel", &[fora, ("cookie", com_papel.as_str())], "");
    assert_eq!(p, "\"anonimo\"");

    // ---- Os cabeçalhos e o cookie (V3.4, V8.2.1, V14.3.3, V14.4) ----
    let (_, cab, _) = http(e, "GET", "/token", &[fora], "");
    let set_cookie = cabecalho(&cab, "set-cookie").expect("cookie");
    assert!(set_cookie.starts_with("__Host-titan_sessao=") && set_cookie.ends_with("; Path=/; HttpOnly; SameSite=Lax; Secure"), "{set_cookie}");
    assert_eq!(cabecalho(&cab, "strict-transport-security"), Some("max-age=31536000; includeSubDomains"));
    assert_eq!(cabecalho(&cab, "cache-control"), Some("private, no-store"));
    let host_cookie = set_cookie.split(';').next().expect("par").to_string();
    let (_, _, p) = http(e, "GET", "/api/papel", &[fora, ("cookie", host_cookie.as_str())], "");
    assert_eq!(p, "\"anonimo\"");
    for (nome, valor) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        ("cross-origin-opener-policy", "same-origin"),
        ("content-type", "text/html; charset=utf-8"),
    ] {
        assert_eq!(cabecalho(&cab, nome), Some(valor), "{nome}");
    }
    assert!(cabecalho(&cab, "permissions-policy").is_some_and(|p| p.contains("camera=()")));
    assert!(cabecalho(&cab, "content-security-policy").is_some_and(|c| c.contains("frame-ancestors 'none'")), "V14.4.7");
    assert_eq!((cabecalho(&cab, "server"), cabecalho(&cab, "x-powered-by")), (None, None), "sem versão (V14.3.3)");
    // No loopback (o desenvolvimento em HTTP), sem HSTS e sem `Secure`.
    let (_, cab, _) = http(e, "GET", "/token", &[], "");
    assert_eq!(cabecalho(&cab, "strict-transport-security"), None);
    // A página que não usa a sessão pode ir para o cache.
    let (_, cab, _) = http(e, "GET", "/eco?texto=a&url=b", &[], "");
    assert_eq!(cabecalho(&cab, "cache-control"), None);
    // Só os métodos declarados (V14.5.1), sem CORS (V14.5.3).
    // (A alteração de outro site para antes, no 403 da origem.)
    for (metodo, caminho, origem) in [
        ("TRACE", "/eco", true),
        ("OPTIONS", "/api/conta", true),
        ("PUT", "/token", false),
        ("DELETE", "/api/conta", false),
    ] {
        let cab_origem = [("origin", "https://mal.exemplo")];
        let (status, cab, _) = http(e, metodo, caminho, if origem { &cab_origem } else { &[] }, "");
        assert_eq!(status, 405, "{metodo} {caminho}");
        assert_eq!(cabecalho(&cab, "access-control-allow-origin"), None);
    }
    // O caminho que não existe: corpo e `Content-Type` (V14.4.1).
    let (status, cab, corpo) = http(e, "GET", "/nada", &[], "");
    assert_eq!((status, cabecalho(&cab, "content-type"), corpo.as_str()), (404, Some("application/json"), "{\"erro\":\"não encontrado\"}"));
    drop(s);

    // ---- As regras de compilação ----
    let casos: &[(&str, &str, &str)] = &[
        (
            "src/app.titan",
            "modelo Nota\n    texto: string\nend\n\nfunction grava(): integer\n    return Nota.criar({texto = \"a\"}).id\nend\n\nrotas web\n    get \"/grava\" -> grava\nend\n",
            "a rota `get \"/grava\"` chama o controlador 'grava', que escreve no banco: um GET não muda dados",
        ),
        (
            "src/eco.html",
            "<main><form acao={rota(\"cria\")}><input name=\"nome\"></form>{texto}{url}{conta.nome}</main>\n",
            "o formulário de 'cria' altera dados, e o componente 'Eco' roda no navegador",
        ),
    ];
    for (arquivo, conteudo, esperado) in casos {
        let original = std::fs::read_to_string(dir.join(arquivo)).expect("lê");
        let novo = if *arquivo == "src/app.titan" { format!("import web\n{conteudo}") } else { conteudo.to_string() };
        std::fs::write(dir.join(arquivo), novo).expect("grava");
        // `--emit-rust`: o erro é da checagem, e não paga o `cargo` (T90).
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--manifesto")
            .arg(&dir)
            .arg("--out")
            .arg(&dir)
            .output()
            .expect("invoca titanc --emit-rust");
        assert_never_panics(&output);
        let erro = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && erro.contains(esperado), "{arquivo}: {erro}");
        std::fs::write(dir.join(arquivo), original).expect("volta");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// T170: as primitivas da autenticação num servidor de verdade: o resumo
/// argon2id e a conferência, os tokens (o aleatório, o resumo e o
/// assinado), o limite de tentativas, `req:ip()` atrás de um proxy
/// conhecido e `req:bearer()`.
#[test]
fn t170_senha_token_e_limite() {
    let dir = temp_dir("t170-contas");
    let fonte = r#"import web
import senha
import token
import limite

record Par
    segredo: string
    resumo: string
end

record Uma
    segredo: string
end

function resume(d: Uma): string
    return senha.resumo(d.segredo)
end

function confere(d: Par): boolean
    return senha.confere(d.segredo, d.resumo)
end

function refazer(d: Par): boolean
    return senha.refazer(d.resumo)
end

function novo(): string
    return token.novo()
end

function resumo_do_token(t: string): string
    return token.resumo(t)
end

function assina(dados: string): string
    return token.assina("redefinir", dados, 30)
end

function abre(proposito: string, t: string): string
    local dados? = token.confere(proposito, t)
    if dados ~= nil then
        return "ok:" .. dados
    end
    return "invalido"
end

function tenta(chave: string): boolean
    return limite.tenta(chave, 3, 60)
end

function zera(chave: string): boolean
    limite.zera(chave)
    return true
end

function quem(req: web.Requisicao): string
    local b? = req:bearer()
    if b ~= nil then
        return req:ip() .. "|" .. b
    end
    return req:ip() .. "|sem"
end

rotas api "/api"
    post "/resumo" -> resume
    post "/confere" -> confere
    post "/refazer" -> refazer
    get "/token" -> novo
    get "/token/resumo" -> resumo_do_token
    get "/assina" -> assina
    get "/abre" -> abre
    get "/tenta" -> tenta
    get "/zera" -> zera
    get "/quem" -> quem
end
"#;
    let arquivo = dir.join("contas.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    // O `Cargo.toml` leva o `titan-contas` uma vez só, para as três.
    let cargo = std::fs::read_to_string(dir.join("build/contas/Cargo.toml")).expect("Cargo.toml");
    assert_eq!(cargo.matches("titan-contas = ").count(), 1, "{cargo}");
    let binario = dir.join("contas");
    let s = ServidorDeTeste::subir_com(
        &binario,
        &[
            ("TITAN_SEGREDO", "segredo de teste do t170 com mais de 32 caracteres"),
            ("TITAN_PROXIES", "127.0.0.0/8, ::1"),
        ],
    );
    let e = s.endereco.as_str();
    let json = [("content-type", "application/json")];
    // Os textos daqui (base64, PHC, hexadecimal) não têm nada a escapar.
    let texto_json = |corpo: &str| -> String {
        corpo
            .strip_prefix('"')
            .and_then(|c| c.strip_suffix('"'))
            .unwrap_or_else(|| panic!("esperava um texto JSON: {corpo}"))
            .to_string()
    };

    // O resumo e a conferência.
    let (status, _, corpo) = http(e, "POST", "/api/resumo", &json, r#"{"segredo":"correta horse 123"}"#);
    assert_eq!(status, 200, "{corpo}");
    let resumo = texto_json(&corpo);
    assert!(resumo.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{resumo}");
    let par = |segredo: &str, resumo: &str| format!(r#"{{"segredo":"{segredo}","resumo":"{resumo}"}}"#);
    let (_, _, corpo) = http(e, "POST", "/api/confere", &json, &par("correta horse 123", &resumo));
    assert_eq!(corpo, "true");
    let (_, _, corpo) = http(e, "POST", "/api/confere", &json, &par("correta horse 124", &resumo));
    assert_eq!(corpo, "false");
    let (_, _, corpo) = http(e, "POST", "/api/confere", &json, &par("qualquer", ""));
    assert_eq!(corpo, "false");
    let (_, _, corpo) = http(e, "POST", "/api/refazer", &json, &par("", &resumo));
    assert_eq!(corpo, "false");
    let (_, _, corpo) = http(e, "POST", "/api/refazer", &json, &par("", "$2b$12$abc"));
    assert_eq!(corpo, "true");

    // Os tokens.
    let (_, _, a) = http(e, "GET", "/api/token", &[], "");
    let (_, _, b) = http(e, "GET", "/api/token", &[], "");
    let (a, b) = (texto_json(&a), texto_json(&b));
    assert_eq!(a.len(), 43);
    assert_ne!(a, b);
    let (_, _, corpo) = http(e, "GET", "/api/token/resumo?t=abc", &[], "");
    assert_eq!(texto_json(&corpo), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let (_, _, assinado) = http(e, "GET", "/api/assina?dados=42:3", &[], "");
    let assinado = texto_json(&assinado);
    let (_, _, corpo) = http(e, "GET", &format!("/api/abre?proposito=redefinir&t={assinado}"), &[], "");
    assert_eq!(texto_json(&corpo), "ok:42:3");
    let (_, _, corpo) = http(e, "GET", &format!("/api/abre?proposito=confirmar&t={assinado}"), &[], "");
    assert_eq!(texto_json(&corpo), "invalido");
    let mexido = format!("{}x", assinado);
    let (_, _, corpo) = http(e, "GET", &format!("/api/abre?proposito=redefinir&t={mexido}"), &[], "");
    assert_eq!(texto_json(&corpo), "invalido");

    // O limite: 3 por minuto, por chave; zerar libera.
    let tenta = |chave: &str| http(e, "GET", &format!("/api/tenta?chave={chave}"), &[], "").2;
    assert_eq!([tenta("ana"), tenta("ana"), tenta("ana")], ["true", "true", "true"]);
    assert_eq!(tenta("ana"), "false");
    assert_eq!(tenta("bia"), "true");
    let _ = http(e, "GET", "/api/zera?chave=ana", &[], "");
    assert_eq!(tenta("ana"), "true");

    // O endereço: a conexão é de um proxy conhecido (o loopback, aqui), e
    // vale o primeiro endereço que não é de proxy, da direita para a
    // esquerda. O que o cliente escreveu à esquerda não conta.
    let (_, _, corpo) = http(e, "GET", "/api/quem", &[], "");
    assert_eq!(texto_json(&corpo), "127.0.0.1|sem");
    let (_, _, corpo) = http(
        e,
        "GET",
        "/api/quem",
        &[("x-forwarded-for", "6.6.6.6, 198.51.100.7"), ("authorization", "Bearer tok-123")],
        "",
    );
    assert_eq!(texto_json(&corpo), "198.51.100.7|tok-123");
    drop(s);

    // Sem `TITAN_PROXIES`, o cabeçalho é ignorado.
    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_SEGREDO", "segredo de teste do t170 com mais de 32 caracteres")]);
    let (_, _, corpo) = http(&s.endereco, "GET", "/api/quem", &[("x-forwarded-for", "198.51.100.7")], "");
    assert_eq!(texto_json(&corpo), "127.0.0.1|sem");
    // O token assinado com o mesmo segredo vale depois de reiniciar.
    let (_, _, corpo) = http(&s.endereco, "GET", &format!("/api/abre?proposito=redefinir&t={assinado}"), &[], "");
    assert_eq!(texto_json(&corpo), "ok:42:3");
    drop(s);

    // Uma faixa errada não sobe.
    let errado = Command::new(&binario)
        .env("TITAN_ENDERECO", "127.0.0.1:0")
        .env("TITAN_PROXIES", "10.0.0.0/40")
        .output()
        .expect("roda");
    assert_eq!(errado.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&errado.stderr).contains("TITAN_PROXIES: o prefixo de '10.0.0.0/40' vai de 0 a 32."),
        "{}",
        String::from_utf8_lossy(&errado.stderr)
    );
}

/// T171: o login na sessão. `entra` grava o usuário e a versão e troca o
/// segredo do CSRF; com `lembrar`, o cookie ganha `Max-Age`; `sai` apaga a
/// sessão; uma falha desfaz o login, como desfaz o resto.
/// T180: o cache da requisição que deu certo aparece para as outras, o da
/// que falhou não, e `esquece` tira. O teto errado não deixa subir.
#[test]
fn t180_cache() {
    let dir = temp_dir("t180-cache");
    let fonte = r#"import cache
import web

function le(chave: string): string
    local v? = cache.le(chave)
    if v ~= nil then
        return "tem " .. v
    end
    return "nada"
end

function guarda(chave: string, valor: string, segundos: integer): string
    cache.guarda(chave, valor, segundos)
    return "guardou"
end

function guarda_e_falha(chave: string): string
    cache.guarda(chave, "nunca", 60)
    local xs: {integer} = {}
    return "nunca " .. xs[1]
end

function guarda_e_recusa(chave: string): web.Resposta
    cache.guarda(chave, "um", 60)
    return web.status(409)
end

function guarda_e_esquece(chave: string): string
    cache.guarda(chave, "nunca", 60)
    cache.esquece(chave)
    return "esqueceu"
end

rotas web
    get "/le" -> le
    get "/guarda" -> guarda
    get "/guarda-e-falha" -> guarda_e_falha
    get "/guarda-e-recusa" -> guarda_e_recusa
    get "/guarda-e-esquece" -> guarda_e_esquece
end
"#;
    let arquivo = dir.join("guardado.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("guardado");
    {
        let s = ServidorDeTeste::subir_com(&binario, &[]);
        let e = s.endereco.as_str();
        let get = |caminho: &str| {
            let (status, _, corpo) = http(e, "GET", caminho, &[], "");
            (status, corpo)
        };
        assert_eq!(get("/le?chave=a"), (200, "nada".to_string()));
        assert_eq!(get("/guarda?chave=a&valor=um&segundos=60").0, 200);
        assert_eq!(get("/le?chave=a"), (200, "tem um".to_string()));
        assert_eq!(get("/guarda-e-falha?chave=b").0, 500);
        assert_eq!(get("/le?chave=b").1, "nada");
        // A recusa que o controlador responde não é falha: ela confirma o
        // banco, e o cache acompanha.
        assert_eq!(get("/guarda-e-recusa?chave=r").0, 409);
        assert_eq!(get("/le?chave=r").1, "tem um");
        assert_eq!(get("/guarda-e-esquece?chave=a").0, 200);
        assert_eq!(get("/le?chave=a").1, "nada");
        // O prazo.
        get("/guarda?chave=c&valor=dois&segundos=1");
        assert_eq!(get("/le?chave=c").1, "tem dois");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(get("/le?chave=c").1, "nada");
        assert_eq!(get("/guarda?chave=c&valor=x&segundos=0").0, 500, "o prazo de zero é defeito do programa");
    }
    {
        let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_CACHE_MB", "0")]);
        let e = s.endereco.as_str();
        http(e, "GET", "/guarda?chave=a&valor=um&segundos=60", &[], "");
        assert_eq!(http(e, "GET", "/le?chave=a", &[], "").2, "nada", "0 desliga");
    }
    let erro = nao_sobe(&binario, &[("TITAN_CACHE_MB", "muito")]);
    assert!(erro.contains("TITAN_CACHE_MB"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T181: `web.url` começa no `TITAN_URL`, e nunca no `Host` do pedido; sem
/// ele, só um servidor que ouve na própria máquina sobe.
#[test]
fn t181_web_url() {
    let dir = temp_dir("t181-url");
    let fonte = r#"import web as w

function link(): string
    return w.url(rota("link") .. "?a=1")
end

function errado(para: string): string
    return w.url(para)
end

rotas web
    get "/link" -> link
    get "/errado" -> errado
end
"#;
    let arquivo = dir.join("enlace.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("enlace");
    {
        let s = ServidorDeTeste::subir_com(&binario, &[]);
        let e = s.endereco.as_str();
        let (_, _, corpo) = http(e, "GET", "/link", &[], "");
        assert_eq!(corpo, format!("http://{e}/link?a=1"));
        for errado in ["conta", "%2F%2Fmal.exemplo", "https%3A%2F%2Fmal.exemplo"] {
            assert_eq!(http(e, "GET", &format!("/errado?para={errado}"), &[], "").0, 500, "{errado}");
        }
    }
    {
        let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_URL", "https://loja.exemplo.com/")]);
        let (_, _, corpo) = http(&s.endereco, "GET", "/link", &[("x-forwarded-host", "mal.exemplo")], "");
        assert_eq!(corpo, "https://loja.exemplo.com/link?a=1");
    }
    let erro = nao_sobe(&binario, &[("TITAN_ENDERECO", "0.0.0.0:0")]);
    assert!(erro.contains("diga o endereço público dele em TITAN_URL"), "{erro}");
    let erro = nao_sobe(&binario, &[("TITAN_URL", "loja.exemplo.com")]);
    assert!(erro.contains("TITAN_URL é o endereço público do site"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T193: a saúde, a prontidão que cai antes de o servidor parar, o
/// `./app saude` e a documentação que se desliga.
#[test]
fn t193_saude_prontidao_e_docs() {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let dir = temp_dir("t193-operacao");
    write_projeto(
        &dir,
        &[
            (
                "titan.toml",
                "[pacote]\nnome = \"operada\"\nprincipal = \"src/app.titan\"\n\n[web]\nbancos = [\"sqlite\"]\n",
            ),
            (
                "src/app.titan",
                "modelo Nota\n    texto: string\nend\n\nrotas api\n    get \"/notas\" -> notas\n    get \"/saude\" -> saude\nend\n\n\
                 function notas(): {Nota}\n    return Nota.todos()\nend\n\nfunction saude(): string\n    return \"do programa\"\nend\n",
            ),
        ],
    );
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output = Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("operada");
    let banco = format!("sqlite:{}", dir.join("t193.db").display());
    let aplicar = Command::new(&binario).args(["migracao", "aplicar"]).env("TITAN_BANCO_URL", &banco).output().expect("migra");
    assert!(aplicar.status.success(), "{}", String::from_utf8_lossy(&aplicar.stderr));
    let saude = |endereco: &str| {
        let s = Command::new(&binario).arg("saude").env("TITAN_ENDERECO", endereco).output().expect("./operada saude");
        (s.status.code(), String::from_utf8_lossy(&s.stdout).into_owned() + &String::from_utf8_lossy(&s.stderr))
    };

    let mut s = ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", &banco), ("TITAN_ESPERA_AO_PARAR", "2")]);
    let e = s.endereco.clone();
    assert_eq!(http(&e, "GET", "/_titan/saude", &[], "").2, "{\"status\":\"ok\"}");
    let (st, cabecalhos, corpo) = http(&e, "GET", "/_titan/pronto", &[], "");
    assert_eq!((st, corpo.as_str()), (200, "{\"status\":\"pronto\"}"));
    assert_eq!(cabecalho(&cabecalhos, "cache-control"), Some("no-store"));
    // `/saude` é um caminho comum do programa.
    assert!(http(&e, "GET", "/saude", &[], "").2.contains("do programa"));
    assert_eq!((http(&e, "GET", "/docs", &[], "").0, http(&e, "GET", "/openapi.json", &[], "").0), (200, 200));
    assert_eq!(saude(&e), (Some(0), format!("o servidor em http://{e} responde.\n")));
    // Um container ouve em todas as interfaces, e confere a si mesmo.
    let porta = e.rsplit(':').next().expect("a porta");
    assert_eq!(saude(&format!("0.0.0.0:{porta}")).0, Some(0));

    // Uma conexão que o proxy deixou aberta.
    let mut aberta = std::net::TcpStream::connect(&e).expect("conecta");
    aberta.set_read_timeout(Some(Duration::from_secs(5))).expect("prazo");
    let pedido = format!("GET /notas HTTP/1.1\r\nhost: {e}\r\n\r\n");
    let mut lido = [0u8; 4096];
    aberta.write_all(pedido.as_bytes()).expect("envia");
    let n = aberta.read(&mut lido).expect("lê");
    assert!(!String::from_utf8_lossy(&lido[..n]).contains("connection: close"));

    // A ordem de parar: o `pronto` cai, e o resto segue atendendo.
    let parou = Instant::now();
    let st = Command::new("kill").args(["-s", "TERM", "--", &s.filho.id().to_string()]).status().expect("kill");
    assert!(st.success());
    let caiu = loop {
        let (st, _, corpo) = http(&e, "GET", "/_titan/pronto", &[], "");
        if st == 503 {
            break corpo;
        }
        assert!(parou.elapsed() < Duration::from_secs(1), "o pronto não caiu");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(caiu, "{\"status\":\"parando\"}");
    assert_eq!(http(&e, "GET", "/notas", &[], "").0, 200);
    aberta.write_all(pedido.as_bytes()).expect("envia");
    let mut resto = String::new();
    aberta.read_to_string(&mut resto).expect("a conexão fecha depois da resposta");
    assert!(resto.starts_with("HTTP/1.1 200") && resto.contains("connection: close"), "{resto}");
    let fim = s.filho.wait().expect("o fim");
    let levou = parou.elapsed();
    assert!(fim.success() && levou > Duration::from_millis(1500) && levou < Duration::from_secs(6), "{fim} em {levou:?}");
    let (codigo, texto) = saude(&e);
    assert!(codigo == Some(1) && texto.contains("não responde"), "{codigo:?} {texto}");
    let mut log = String::new();
    s.filho.stderr.take().expect("stderr").read_to_string(&mut log).expect("lê");
    assert!(log.contains("\"/notas\"") && !log.contains("_titan"), "a saúde não vai para o log: {log}");
    drop(s);

    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_BANCO_URL", &banco), ("TITAN_DOCS", "0")]);
    for caminho in ["/docs", "/docs/app.js", "/openapi.json"] {
        assert_eq!(http(&s.endereco, "GET", caminho, &[], "").0, 404, "{caminho}");
    }
    assert_eq!(http(&s.endereco, "GET", "/notas", &[], "").0, 200);
    drop(s);
    for (nome, valor) in [("TITAN_DOCS", "nao"), ("TITAN_ESPERA_AO_PARAR", "5s")] {
        let erro = nao_sobe(&binario, &[("TITAN_BANCO_URL", &banco), (nome, valor)]);
        assert!(erro.contains(nome) && erro.contains(&format!("'{valor}'")), "{erro}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn t171_login_na_sessao() {
    let dir = temp_dir("t171-login");
    let fonte = r#"import sessao

function entra(id: integer, lembrar: boolean): string
    sessao.entra(id, 4, lembrar)
    return "entrou"
end

function entra_e_falha(id: integer): string
    sessao.entra(id, 4, false)
    local xs: {integer} = {}
    return "nunca " .. xs[id]
end

function quem(): string
    local u? = sessao.usuario()
    if u ~= nil then
        return "usuario " .. u .. " versao " .. sessao.versao()
    end
    return "ninguem versao " .. sessao.versao()
end

function sai(): string
    sessao.sai()
    sessao.avisa("Você saiu.")
    return "saiu"
end

function aviso(): string
    local a? = sessao.aviso()
    if a ~= nil then
        return a
    end
    return "-"
end

rotas web
    get "/entra" -> entra
    get "/entra-e-falha" -> entra_e_falha
    get "/quem" -> quem
    get "/sai" -> sai
    get "/aviso" -> aviso
end
"#;
    let arquivo = dir.join("login.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(
        &dir.join("login"),
        &[("TITAN_SEGREDO", "segredo de teste do t171 com mais de 32 caracteres")],
    );
    let e = s.endereco.as_str();

    let (_, _, corpo) = http(e, "GET", "/quem", &[], "");
    assert_eq!(corpo, "ninguem versao 0");
    // Sem lembrar: cookie de sessão do navegador.
    let (_, cab, _) = http(e, "GET", "/entra?id=5&lembrar=false", &[], "");
    let c = cookie_da_sessao(&cab).expect("cookie");
    assert!(c.ends_with("; Path=/; HttpOnly; SameSite=Lax"), "{c}");
    let cookie = valor_do_cookie(&c);
    let (_, _, corpo) = http(e, "GET", "/quem", &[("cookie", &cookie)], "");
    assert_eq!(corpo, "usuario 5 versao 4");
    // Com lembrar: 30 dias.
    let (_, cab, _) = http(e, "GET", "/entra?id=6&lembrar=true", &[], "");
    let c = cookie_da_sessao(&cab).expect("cookie");
    assert!(c.ends_with("; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000"), "{c}");
    let lembrado = valor_do_cookie(&c);
    let (_, _, corpo) = http(e, "GET", "/quem", &[("cookie", &lembrado)], "");
    assert_eq!(corpo, "usuario 6 versao 4");
    // A falha desfaz o login.
    let (status, cab, _) = http(e, "GET", "/entra-e-falha?id=9", &[], "");
    assert_eq!(status, 500);
    assert_eq!(cookie_da_sessao(&cab), None);
    // Sair apaga a sessão; o aviso dado depois vale na próxima página.
    let (_, cab, _) = http(e, "GET", "/sai", &[("cookie", &cookie)], "");
    let depois = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie só com o aviso"));
    let (_, _, corpo) = http(e, "GET", "/quem", &[("cookie", &depois)], "");
    assert_eq!(corpo, "ninguem versao 0");
    let (_, _, corpo) = http(e, "GET", "/aviso", &[("cookie", &depois)], "");
    assert_eq!(corpo, "Você saiu.");
    drop(s);

    // `TITAN_SESSAO_LEMBRAR_DIAS` muda a vida do cookie lembrado.
    let s = ServidorDeTeste::subir_com(
        &dir.join("login"),
        &[
            ("TITAN_SEGREDO", "segredo de teste do t171 com mais de 32 caracteres"),
            ("TITAN_SESSAO_LEMBRAR_DIAS", "7"),
        ],
    );
    let (_, cab, _) = http(&s.endereco, "GET", "/entra?id=6&lembrar=true", &[], "");
    assert!(cookie_da_sessao(&cab).expect("cookie").ends_with("; Max-Age=604800"));
}

/// T172: `usuario -> f` e o usuário por tipo. O controlador e o middleware
/// recebem quem fez a requisição pelo tipo; sem ele, a rota web que o
/// exige manda para a de entrar (com `volta` no GET), e a api responde 401.
#[test]
fn t172_usuario_por_tipo() {
    let dir = temp_dir("t172-usuario");
    let fonte = r#"import web
import sessao

record Conta
    id: integer
    nome: string
    admin: boolean
end

function atual(req: web.Requisicao): Conta?
    local t? = req:bearer()
    if t ~= nil then
        if t == "tok-ana" then
            return {id = 1, nome = "ana", admin = false}
        end
        return nil
    end
    local id? = sessao.usuario()
    if id ~= nil then
        if id == 2 then
            return {id = 2, nome = "bia", admin = true}
        end
        return {id = id, nome = "ana", admin = false}
    end
    return nil
end

function entrar(volta: string?): string
    if volta ~= nil then
        return "entrar para " .. volta
    end
    return "entrar"
end

function login(id: integer): string
    sessao.entra(id, 1, false)
    return "ok"
end

function token(): string
    return sessao.token_csrf()
end

function painel(u: Conta, aba: string?): string
    return "painel de " .. u.nome
end

function talvez(u: Conta?): string
    if u ~= nil then
        return "oi " .. u.nome
    end
    return "oi visitante"
end

function exige_admin(req: web.Requisicao, u: Conta): web.Resposta?
    if u.admin then
        return nil
    end
    return web.status(403)
end

function admin_inicio(): string
    return "admin"
end

function grava(u: Conta): string
    return "gravou " .. u.nome
end

function eu(u: Conta): Conta
    return u
end

rotas web
    usuario -> atual
    get "/entrar" -> entrar
    get "/login" -> login
    get "/token" -> token
    get "/painel" -> painel
    get "/talvez" -> talvez
    post "/grava" -> grava
    grupo "/admin" com exige_admin
        get "/" -> admin_inicio
    end
end

rotas api "/api"
    get "/eu" -> eu
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("site");
    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_SEGREDO", "segredo de teste do t172 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let local = |cab: &[(String, String)]| cabecalho(cab, "location").map(str::to_string);

    // Sem usuário: 303 para a rota de entrar, com a volta no GET.
    let (status, cab, _) = http(e, "GET", "/painel", &[], "");
    assert_eq!((status, local(&cab).as_deref()), (303, Some("/entrar?volta=%2Fpainel")));
    let (status, cab, _) = http(e, "GET", "/painel?aba=gastos", &[], "");
    assert_eq!((status, local(&cab).as_deref()), (303, Some("/entrar?volta=%2Fpainel%3Faba%3Dgastos")));
    let (_, _, corpo) = http(e, "GET", "/entrar?volta=%2Fpainel", &[], "");
    assert_eq!(corpo, "entrar para /painel");
    // O opcional recebe `nil`.
    let (_, _, corpo) = http(e, "GET", "/talvez", &[], "");
    assert_eq!(corpo, "oi visitante");
    // O middleware que recebe o usuário também exige o login.
    let (status, cab, _) = http(e, "GET", "/admin", &[], "");
    assert_eq!((status, local(&cab).as_deref()), (303, Some("/entrar?volta=%2Fadmin")));

    // Com a sessão de quem entrou.
    let (_, cab, _) = http(e, "GET", "/login?id=1", &[], "");
    let ana = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (status, _, corpo) = http(e, "GET", "/painel", &[("cookie", &ana)], "");
    assert_eq!((status, corpo.as_str()), (200, "painel de ana"));
    let (_, _, corpo) = http(e, "GET", "/talvez", &[("cookie", &ana)], "");
    assert_eq!(corpo, "oi ana");
    let (status, _, _) = http(e, "GET", "/admin", &[("cookie", &ana)], "");
    assert_eq!(status, 403);
    let (_, cab, _) = http(e, "GET", "/login?id=2", &[], "");
    let bia = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (status, _, corpo) = http(e, "GET", "/admin", &[("cookie", &bia)], "");
    assert_eq!((status, corpo.as_str()), (200, "admin"));

    // O POST sem usuário (com sessão e token, para passar do CSRF) vai para
    // a rota de entrar sem a volta.
    let (_, cab, token) = http(e, "GET", "/token", &[], "");
    let anonimo = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (status, cab, _) = http(e, "POST", "/grava", &[("cookie", &anonimo), ("x-titan-csrf", &token)], "");
    assert_eq!((status, local(&cab).as_deref()), (303, Some("/entrar")));
    let (_, _, token) = http(e, "GET", "/token", &[("cookie", &ana)], "");
    let (status, _, corpo) = http(e, "POST", "/grava", &[("cookie", &ana), ("x-titan-csrf", &token)], "");
    assert_eq!((status, corpo.as_str()), (200, "gravou ana"));

    // A api: 401 com `WWW-Authenticate`, e o token no `Authorization`.
    let (status, cab, corpo) = http(e, "GET", "/api/eu", &[], "");
    assert_eq!(status, 401, "{corpo}");
    assert_eq!(cabecalho(&cab, "www-authenticate"), Some("Bearer"));
    assert!(corpo.contains("\"erro\""), "{corpo}");
    let (status, _, corpo) = http(e, "GET", "/api/eu", &[("authorization", "Bearer tok-ana")], "");
    assert_eq!((status, corpo.as_str()), (200, r#"{"admin":false,"id":1,"nome":"ana"}"#));
    let (status, _, _) = http(e, "GET", "/api/eu", &[("authorization", "Bearer outro")], "");
    assert_eq!(status, 401);
    drop(s);

    // O OpenAPI diz que a rota responde 401.
    let openapi = Command::new(&binario).arg("openapi").output().expect("roda");
    let doc = String::from_utf8_lossy(&openapi.stdout);
    assert!(doc.contains("\"401\"") && doc.contains("Sem usuário: é preciso entrar"), "{doc}");
}

/// T173: `texto.minusculas`, `maiusculas` e `apara` dão o mesmo nos dois
/// alvos (o e-mail normalizado do módulo de contas).
#[test]
fn t173_texto_nos_dois_alvos() {
    let dir = temp_dir("t173-texto");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("normaliza.titan");
    std::fs::write(
        &fonte,
        "import texto\n\nfunction main(args: {string}): integer\n    \
         print(texto.minusculas(texto.apara(\"  Ana@Exemplo.COM \\t\")))\n    \
         print(texto.minusculas(\"ÁÉÎÕÜÇ ΟΔΟΣ\"))\n    \
         print(texto.maiusculas(\"straße ação\"))\n    \
         print(\"[\" .. texto.apara(\"   \") .. \"]\")\n    \
         return 0\nend\n",
    )
    .expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("normaliza")).output().expect("executa ./normaliza");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        "ana@exemplo.com\náéîõüç οδος\nSTRASSE AÇÃO\n[]\n"
    );
    confere_no_node::<&str>(&dir, "normaliza", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T198: procurar, trocar, dividir, juntar e tirar os acentos dão o mesmo
/// nos dois alvos.
#[test]
fn t198_texto_nos_dois_alvos() {
    let dir = temp_dir("t198-texto");
    std::fs::create_dir_all(&dir).expect("cria o diretório");
    let fonte = dir.join("palavras.titan");
    std::fs::write(
        &fonte,
        r#"import texto

function main(args: {string}): integer
    local partes = texto.divide("mercado, Padaria ,Açougue,", ",")
    for parte in partes do
        print("[" .. texto.sem_acentos(texto.apara(parte)) .. "]")
    end
    print(texto.junta(partes, "|") .. " " .. texto.junta({"a", "b"}, "-"))
    print(texto.troca("1.234.5", ".", ",") .. texto.troca("x", "x", "$&") .. texto.troca("abc", "", "-"))
    if texto.contem("abc", "bc") and texto.comeca_com("abc", "a") and not texto.termina_com("abc", "a") then
        print("ok")
    end
    return 0
end
"#,
    )
    .expect("grava a fonte");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--out"])
        .arg(&dir)
        .arg(&fonte)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("palavras")).output().expect("executa ./palavras");
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        "[mercado]\n[Padaria]\n[Acougue]\n[]\nmercado| Padaria |Açougue| a-b\n1,234,5$&abc\nok\n"
    );
    confere_no_node::<&str>(&dir, "palavras", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T174: o middleware que recebe só o usuário (sem a requisição), o que não
/// recebe nada, e o `web.proibido()`: a página "Acesso negado" para o
/// navegador numa rota `web`, e o JSON numa `api`.
#[test]
fn t174_proibido_e_middleware_so_com_o_usuario() {
    let dir = temp_dir("t174-proibido");
    let fonte = r#"import web
import sessao

record Conta
    id: integer
    nome: string
    admin: boolean
end

function atual(req: web.Requisicao): Conta?
    local t? = req:bearer()
    if t ~= nil then
        if t == "tok-bia" then
            return {id = 2, nome = "bia", admin = true}
        end
        return {id = 1, nome = "ana", admin = false}
    end
    local id? = sessao.usuario()
    if id ~= nil then
        return {id = id, nome = "ana", admin = id == 2}
    end
    return nil
end

function login(id: integer): string
    sessao.entra(id, 1, false)
    return "ok"
end

function exige_admin(u: Conta): web.Resposta?
    if u.admin then
        return nil
    end
    return web.proibido()
end

local aberto: boolean = true

function manutencao(): web.Resposta?
    if aberto then
        return nil
    end
    return web.status(503)
end

function painel(): string
    return "painel"
end

function relatorio(u: Conta): string
    return "relatório de " .. u.nome
end

rotas web
    usuario -> atual
    get "/login" -> login
    grupo "/admin" com manutencao, exige_admin
        get "/" -> painel
    end
end

rotas api "/api"
    grupo "/admin" com exige_admin
        get "/relatorio" -> relatorio
    end
end
"#;
    let arquivo = dir.join("site.titan");
    std::fs::write(&arquivo, fonte).expect("grava");
    let output = Command::new(titanc_bin()).arg(&arquivo).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t174 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let html = ("accept", "text/html");

    // Sem login: o middleware que recebe o usuário manda para entrar (aqui
    // não há rota de entrar: 401).
    let (status, _, _) = http(e, "GET", "/admin", &[html], "");
    assert_eq!(status, 401);

    // Ana não é admin: 403, com a página para o navegador.
    let (_, cab, _) = http(e, "GET", "/login?id=1", &[], "");
    let ana = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (status, cab, corpo) = http(e, "GET", "/admin", &[("cookie", &ana), html], "");
    assert_eq!(status, 403, "{corpo}");
    assert!(cabecalho(&cab, "content-type").is_some_and(|c| c.starts_with("text/html")), "{cab:?}");
    assert!(corpo.contains("Acesso negado") && corpo.contains("Você não tem permissão para isto."), "{corpo}");
    let (_, cab, _) = http(e, "GET", "/login?id=2", &[], "");
    let bia = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (status, _, corpo) = http(e, "GET", "/admin", &[("cookie", &bia), html], "");
    assert_eq!((status, corpo.as_str()), (200, "painel"));

    // Na api, o JSON.
    let (status, _, corpo) = http(e, "GET", "/api/admin/relatorio", &[("authorization", "Bearer tok-ana"), html], "");
    assert_eq!((status, corpo.as_str()), (403, r#"{"erro":"você não tem permissão para isto."}"#));
    let (status, _, corpo) = http(e, "GET", "/api/admin/relatorio", &[("authorization", "Bearer tok-bia")], "");
    assert_eq!((status, corpo.as_str()), (200, "\"relatório de bia\""));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T174: a variante de um enum de outro módulo pelo nome do módulo
/// (`contas.AdministrarContas`, `formas.Cartao(3)`), sem payload e com, e o
/// `match` sobre o enum importado, nos dois alvos.
#[test]
fn t174_variante_de_outro_modulo() {
    let dir = temp_dir("t174-variante");
    write_projeto(
        &dir,
        &[
            (
                "src/formas.titan",
                "enum Forma\n    Pix\n    Cartao(integer)\nend\n\n\
                 function descreve(f: Forma): string\n    match f with\n        \
                 Pix then\n            return \"pix\"\n        Cartao(n) then\n            return \"cartão em \" .. n\n    end\nend\n",
            ),
            (
                "src/main.titan",
                "import formas\n\n\
                 function nome(f: formas.Forma): string\n    match f with\n        \
                 Pix then\n            return \"Pix\"\n        Cartao(n) then\n            return \"Cartão \" .. n .. \"x\"\n    end\nend\n\n\
                 function main(args: {string}): integer\n\
                 \x20   local a = formas.Pix\n\
                 \x20   local b: formas.Forma = formas.Cartao(3)\n\
                 \x20   print(nome(a) .. \" / \" .. nome(b))\n\
                 \x20   print(formas.descreve(formas.Cartao(12)))\n\
                 \x20   return 0\nend\n",
            ),
            (
                "titan.toml",
                "[pacote]\nnome = \"prog\"\nprincipal = \"src/main.titan\"\n\n[modulos]\nformas = \"src/formas.titan\"\n",
            ),
        ],
    );
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rust = Command::new(dir.join("prog")).output().expect("executa ./prog");
    assert_eq!(String::from_utf8_lossy(&rust.stdout), "Pix / Cartão 3x\ncartão em 12\n");
    confere_no_node::<&str>(&dir, "prog", &[], None, &rust);

    // A variante que o módulo não tem, e o payload errado.
    for (corpo, esperado) in [
        ("local x = formas.Boleto", "o módulo 'formas' não tem"),
        ("local x = formas.Cartao(\"3\")", "campo incompatível na construção de 'Cartao'"),
        ("local x = formas.Pix(1)", "a variante 'Pix' do enum 'Forma' não tem campos"),
    ] {
        std::fs::write(
            dir.join("src/main.titan"),
            format!("import formas\n\nfunction main(args: {{string}}): integer\n    {corpo}\n    return 0\nend\n"),
        )
        .expect("grava");
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg("--manifesto")
            .arg(&dir)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        assert!(!output.status.success());
        let erro = String::from_utf8_lossy(&output.stderr);
        assert!(erro.contains(esperado), "{corpo}\n→ {erro}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Um envio `multipart/form-data`: (campo, nome do arquivo, conteúdo).
type ParteDeEnvio<'a> = (&'a str, Option<&'a str>, &'a [u8]);

/// O corpo do envio, com a fronteira `----titan`.
fn corpo_do_envio(partes: &[ParteDeEnvio<'_>]) -> Vec<u8> {
    let mut corpo = Vec::new();
    for (campo, arquivo, conteudo) in partes {
        corpo.extend_from_slice(format!("------titan\r\nContent-Disposition: form-data; name=\"{campo}\"").as_bytes());
        if let Some(a) = arquivo {
            // O tipo que o cliente diz não decide nada: mente de propósito.
            corpo.extend_from_slice(format!("; filename=\"{a}\"\r\nContent-Type: image/png").as_bytes());
        }
        corpo.extend_from_slice(b"\r\n\r\n");
        corpo.extend_from_slice(conteudo);
        corpo.extend_from_slice(b"\r\n");
    }
    corpo.extend_from_slice(b"------titan--\r\n");
    corpo
}

const TIPO_DO_ENVIO: (&str, &str) = ("content-type", "multipart/form-data; boundary=----titan");

/// T175: o envio de arquivos. O servidor de verdade, com o formulário
/// (`enctype`, `type="file"`, `accept`, `multiple`), o tipo pelos bytes, as
/// regras, os limites, o PUT pelo `_metodo` e a API com o OpenAPI; e o
/// oráculo: o mesmo envio no `formulario.js` (no Node, com `FormData` e
/// `File`) dá os mesmos erros, sem subir o arquivo.
#[test]
fn t175_envio_de_arquivos() {
    let dir = temp_dir("t175-envio");
    let recibos = r#"import web
import sessao

enum Tipo
    Fixo
    Avulso
end

record NovoRecibo
    descricao: string        tamanho 1..20
    tipo: Tipo
    foto: web.Arquivo        tamanho_maximo "300 KB", tipos "image/png", "application/pdf"
    nota: web.Arquivo?       tipos "text/plain"
    anexos: {web.Arquivo}    tamanho 0..2, tipos "image/png", "text/plain"
end

record Troca
    foto: web.Arquivo
end

record Simples
    texto: string
end

record Recibo
    descricao: string
    arquivo: string
    tipo: string
    bytes: integer
    nota: string
    anexos: integer
end

componente Pagina
    prop x: integer
    visao "pagina.html"
end

function pagina(): Pagina
    return {x = 7}
end

local function resume(r: NovoRecibo): Recibo
    local nota = ""
    local n? = r.nota
    if n ~= nil then
        nota = "?"
        local lido? = n:texto()
        if lido ~= nil then
            nota = lido
        end
    end
    return {
        descricao = r.descricao, arquivo = r.foto:nome(), tipo = r.foto:tipo(),
        bytes = r.foto:tamanho(), nota = nota, anexos = #r.anexos
    }
end

function cria(r: NovoRecibo): web.Resposta
    local x = resume(r)
    sessao.avisa(x.arquivo .. " " .. x.tipo .. " " .. x.bytes .. " nota=" .. x.nota .. " anexos=" .. x.anexos)
    return web.redireciona("/aviso")
end

function aviso(): string
    local a? = sessao.aviso()
    if a ~= nil then
        return a
    end
    return "sem aviso"
end

function troca(id: integer, t: Troca): string
    return "trocou " .. id .. " " .. t.foto:tipo()
end

function simples(s: Simples): string
    return "" .. #s.texto
end

function api_cria(r: NovoRecibo): Recibo
    return resume(r)
end
"#;
    let principal = "import recibos\n\n\
        rotas web\n    get \"/\" -> recibos.pagina\n    get \"/aviso\" -> recibos.aviso\n    \
        post \"/recibos\" -> recibos.cria\n    put \"/recibos/{id}\" -> recibos.troca\n    \
        post \"/simples\" -> recibos.simples\nend\n\n\
        rotas api \"/api\"\n    post \"/recibos\" -> recibos.api_cria\nend\n";
    let pagina = "<!doctype html><html><head><title>t</title></head><body>\
        <form acao={rota(\"recibos.cria\")}><input name=\"descricao\">\
        <select name=\"tipo\"><option value=\"Fixo\">Fixo</option></select>\
        <input name=\"foto\"><input type=\"file\" name=\"nota\"><input name=\"anexos\"></form>\
        <form acao={rota(\"recibos.troca\", x)}><input name=\"foto\"></form></body></html>\n";
    let manifesto = "[pacote]\nnome = \"site\"\nprincipal = \"src/main.titan\"\n\n[modulos]\nrecibos = \"src/recibos.titan\"\n\n\
        [web]\nlimite_de_envio = \"3 MB\"\n";
    std::fs::create_dir_all(dir.join("src")).expect("src");
    std::fs::write(dir.join("titan.toml"), manifesto).expect("grava");
    std::fs::write(dir.join("src/recibos.titan"), recibos).expect("grava");
    std::fs::write(dir.join("src/pagina.html"), pagina).expect("grava");
    std::fs::write(dir.join("src/main.titan"), principal).expect("grava");
    let compila = || {
        let output = Command::new(titanc_bin()).arg(dir.join("titan.toml")).arg("--out").arg(&dir).output().expect("invoca titanc");
        assert_never_panics(&output);
        (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
    };
    let (ok, erro) = compila();
    assert!(ok, "{erro}");

    let temporarios = dir.join("temp");
    std::fs::create_dir_all(&temporarios).expect("temp");
    let s = ServidorDeTeste::subir_com(
        &dir.join("site"),
        &[
            ("TITAN_SEGREDO", "segredo de teste do t175 com mais de 32 caracteres"),
            ("TITAN_TEMP", temporarios.to_str().expect("temp")),
        ],
    );
    let e = s.endereco.as_str();

    // O formulário: o `enctype` sai do record, e o campo, do tipo e das regras.
    let (_, cab, html) = http(e, "GET", "/", &[], "");
    for trecho in [
        "<form action=\"/recibos\" method=\"post\" enctype=\"multipart/form-data\" data-titan-form=\"recibos:NovoRecibo\">",
        "<input name=\"foto\" type=\"file\" required accept=\"image/png,application/pdf\">",
        "<input type=\"file\" name=\"nota\" accept=\"text/plain\">",
        "<input name=\"anexos\" type=\"file\" multiple accept=\"image/png,text/plain\">",
        "<form action=\"/recibos/7\" method=\"post\" enctype=\"multipart/form-data\" data-titan-form=\"recibos:Troca\">\
         <input type=\"hidden\" name=\"_metodo\" value=\"PUT\">",
    ] {
        assert!(html.contains(trecho), "faltou {trecho}\n{html}");
    }
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let marca = "name=\"_csrf\" value=\"";
    let i = html.find(marca).expect("_csrf") + marca.len();
    let token = html[i..].split('"').next().expect("token").to_string();
    let com_cookie = ("cookie", cookie.as_str());

    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR recibo";
    let pdf: &[u8] = b"%PDF-1.7\n1 0 obj";
    let svg: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>";
    let grande: Vec<u8> = [png, &vec![0u8; 300 * 1024][..]].concat();
    let ok_ = [("descricao", None, "Almoço".as_bytes()), ("tipo", None, &b"Fixo"[..])];
    let base = |mais: &[ParteDeEnvio<'static>]| -> Vec<(String, Option<String>, Vec<u8>)> {
        ok_.iter().chain(mais).map(|(c, a, v)| (c.to_string(), a.map(str::to_string), v.to_vec())).collect()
    };
    let png_: &'static [u8] = Box::leak(png.to_vec().into_boxed_slice());
    let pdf_: &'static [u8] = Box::leak(pdf.to_vec().into_boxed_slice());
    let svg_: &'static [u8] = Box::leak(svg.to_vec().into_boxed_slice());
    let grande_: &'static [u8] = Box::leak(grande.into_boxed_slice());
    let mut casos = vec![
        base(&[("foto", Some("recibo.png"), png_)]),
        base(&[("foto", Some("a.pdf"), pdf_), ("nota", Some("n.txt"), "obs: ação".as_bytes()), ("anexos", Some("1.txt"), b"um")]),
        base(&[]),
        base(&[("foto", Some(""), b"")]),
        base(&[("foto", Some("foto.png"), svg_)]),
        base(&[("foto", Some("foto.png"), grande_)]),
        base(&[("foto", Some("foto.png"), png_), ("nota", Some("n.txt"), png_)]),
        base(&[("foto", Some("foto.png"), png_), ("anexos", Some("1"), b"a"), ("anexos", Some("2"), pdf_)]),
        base(&[("foto", Some("f"), png_), ("anexos", Some("1"), b"a"), ("anexos", Some("2"), b"b"), ("anexos", Some("3"), b"c")]),
        base(&[("foto", None, b"um texto no lugar do arquivo")]),
    ];
    casos.push(vec![
        ("descricao".into(), None, "vinte e um caracteres!".into()),
        ("tipo".into(), None, b"Outro".to_vec()),
        ("foto".into(), Some("f.png".into()), svg.to_vec()),
    ]);
    casos.push(vec![
        ("descricao".into(), None, "vinte e um caracteres!".into()),
        ("tipo".into(), None, b"Avulso".to_vec()),
        ("foto".into(), Some("f.png".into()), svg.to_vec()),
    ]);
    let envia = |caso: &[(String, Option<String>, Vec<u8>)]| {
        let partes: Vec<ParteDeEnvio<'_>> = std::iter::once(("_csrf", None, token.as_bytes()))
            .chain(caso.iter().map(|(c, a, v)| (c.as_str(), a.as_deref(), v.as_slice())))
            .collect();
        http_bytes(e, "POST", "/recibos", &[com_cookie, TIPO_DO_ENVIO, ("x-titan-form", "1")], &corpo_do_envio(&partes))
    };
    let mut do_servidor = Vec::new();
    for caso in &casos {
        let (status, cab, corpo) = envia(caso);
        do_servidor.push(match status {
            204 => {
                assert!(cab.iter().any(|(n, v)| n == "x-titan-destino" && v == "/aviso"), "{cab:?}");
                "ok".to_string()
            }
            422 => corpo,
            outro => panic!("{outro} {corpo}"),
        });
    }
    assert_eq!(
        do_servidor,
        [
            "ok",
            "ok",
            r#"{"erros":{"foto":"obrigatório"}}"#,
            r#"{"erros":{"foto":"obrigatório"}}"#,
            r#"{"erros":{"foto":"deve ser PNG ou PDF"}}"#,
            r#"{"erros":{"foto":"deve ter até 300 KB"}}"#,
            r#"{"erros":{"nota":"deve ser texto"}}"#,
            r#"{"erros":{"anexos":"deve ser PNG ou texto"}}"#,
            r#"{"erros":{"anexos":"deve ter entre 0 e 2 itens"}}"#,
            r#"{"erros":{"foto":"obrigatório"}}"#,
            // T198: o `tipo` não se leu, e as regras dos outros valem assim mesmo.
            r#"{"erros":{"descricao":"deve ter entre 1 e 20 caracteres","foto":"deve ser PNG ou PDF","tipo":"esperava Tipo (Fixo ou Avulso), veio \"Outro\""}}"#,
            r#"{"erros":{"descricao":"deve ter entre 1 e 20 caracteres","foto":"deve ser PNG ou PDF"}}"#,
        ]
    );

    // Pelo navegador sem JavaScript: o 303 do controlador, e o PRG do erro
    // (com o que foi digitado, menos o arquivo).
    let envio = |foto: &[u8]| {
        corpo_do_envio(&[
            ("_csrf", None, token.as_bytes()),
            ("_volta", None, b"/"),
            ("descricao", None, "Almoço".as_bytes()),
            ("tipo", None, b"Fixo"),
            ("foto", Some("../../recibo.png"), foto),
        ])
    };
    let (status, cab, _) = http_bytes(e, "POST", "/recibos", &[com_cookie, TIPO_DO_ENVIO], &envio(png));
    assert_eq!((status, location(&cab)), (303, Some("/aviso")));
    let depois = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (_, _, aviso) = http(e, "GET", "/aviso", &[("cookie", &depois)], "");
    assert_eq!(aviso, format!("recibo.png image/png {} nota= anexos=0", png.len()));
    let (status, cab, _) = http_bytes(e, "POST", "/recibos", &[com_cookie, TIPO_DO_ENVIO], &envio(svg));
    assert_eq!((status, location(&cab)), (303, Some("/")));
    let depois = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (_, _, volta) = http(e, "GET", "/", &[("cookie", &depois)], "");
    assert!(volta.contains("deve ser PNG ou PDF</span>") && volta.contains("value=\"Almoço\""), "{volta}");

    // O PUT com arquivo, pelo `_metodo`; sem o token, 403.
    let put = |token: &str| {
        corpo_do_envio(&[("_metodo", None, b"PUT"), ("_csrf", None, token.as_bytes()), ("foto", Some("x"), pdf)])
    };
    let (status, _, corpo) = http_bytes(e, "POST", "/recibos/7", &[com_cookie, TIPO_DO_ENVIO], &put(&token));
    assert_eq!((status, corpo.as_str()), (200, "trocou 7 application/pdf"));
    let (status, _, _) = http_bytes(e, "POST", "/recibos/7", &[com_cookie, TIPO_DO_ENVIO], &put("x"));
    assert_eq!(status, 403);

    // Os limites: 3 MB na rota com arquivo (o `limite_de_envio`), e os 2 MiB
    // de sempre nas outras.
    let meio = vec![b'a'; 2_500_000];
    let (status, _, corpo) = http_bytes(e, "POST", "/recibos", &[com_cookie, TIPO_DO_ENVIO, ("x-titan-form", "1")], &envio(&meio));
    assert_eq!((status, corpo.as_str()), (422, r#"{"erros":{"foto":"deve ter até 300 KB"}}"#));
    let enorme = vec![b'a'; 3 * 1024 * 1024 + 1];
    let (status, _, corpo) = http_bytes(e, "POST", "/recibos", &[com_cookie, TIPO_DO_ENVIO, ("accept", "text/html")], &envio(&enorme));
    assert_eq!(status, 413);
    assert!(corpo.contains("<h1>Envio grande demais</h1>"), "{corpo}");
    let texto = format!("_csrf={token}&texto={}", String::from_utf8_lossy(&meio));
    let formulario = ("content-type", "application/x-www-form-urlencoded");
    let (status, _, _) = http(e, "POST", "/simples", &[com_cookie, formulario], &texto);
    assert_eq!(status, 413);

    // A API: o mesmo record, em multipart; o JSON, 415.
    let partes: Vec<ParteDeEnvio<'_>> = casos[1].iter().map(|(c, a, v)| (c.as_str(), a.as_deref(), v.as_slice())).collect();
    let (status, _, corpo) = http_bytes(e, "POST", "/api/recibos", &[TIPO_DO_ENVIO], &corpo_do_envio(&partes));
    assert_eq!(status, 200, "{corpo}");
    assert_eq!(
        corpo,
        r#"{"anexos":1,"arquivo":"a.pdf","bytes":16,"descricao":"Almoço","nota":"obs: ação","tipo":"application/pdf"}"#
    );
    let (status, _, corpo) = http(e, "POST", "/api/recibos", &[("content-type", "application/json")], "{}");
    assert_eq!(status, 415);
    assert!(corpo.contains("envie o corpo em multipart/form-data"), "{corpo}");
    drop(s);

    // Nenhum arquivo temporário ficou.
    let restaram: Vec<_> = std::fs::read_dir(temporarios.join("titan-envios")).expect("a pasta dos envios").collect();
    assert!(restaram.is_empty(), "{restaram:?}");

    let openapi = Command::new(dir.join("site")).arg("openapi").output().expect("openapi");
    let doc = String::from_utf8_lossy(&openapi.stdout);
    let sem_espacos: String = doc.split_whitespace().collect();
    for trecho in [
        "\"content\":{\"multipart/form-data\":{\"schema\":{\"$ref\":\"#/components/schemas/NovoRecibo\"},\"encoding\":{\"foto\":{\"contentType\":\"image/png,application/pdf\"}",
        "\"foto\":{\"type\":\"string\",\"format\":\"binary\",\"x-tamanho-maximo\":\"300KB\"}",
        // O enum viaja como texto num envio (T182).
        "\"tipo\":{\"type\":\"string\",\"enum\":[\"Fixo\",\"Avulso\"]}",
        "\"413\":", "\"415\":",
    ] {
        assert!(sem_espacos.contains(trecho), "faltou {trecho}\n{doc}");
    }

    // O oráculo: os mesmos envios no `formulario.js`, com `File` de verdade.
    if node_disponivel() {
        let hexa = |v: &[u8]| v.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let json: Vec<String> = casos
            .iter()
            .map(|caso| {
                let partes: Vec<String> = caso
                    .iter()
                    .map(|(c, a, v)| {
                        let a = a.as_ref().map_or("null".to_string(), |a| format!("{a:?}"));
                        format!("[{c:?},{a},{:?}]", hexa(v))
                    })
                    .collect();
                format!("[{}]", partes.join(","))
            })
            .collect();
        std::fs::write(dir.join("envios.json"), format!("[{}]", json.join(","))).expect("grava");
        let src = dir.join("build").join("site").join("cliente").join("src");
        let roteiro = format!(
            "import {{ readFileSync }} from 'node:fs';\n\
             import {{ NovoRecibo }} from {:?};\n\
             import {{ erros_do_envio, le_entradas }} from {:?};\n\
             for (const caso of JSON.parse(readFileSync({:?}, 'utf8'))) {{\n\
               const dados = new FormData();\n\
               for (const [campo, arquivo, hexa] of caso) {{\n\
                 const v = Buffer.from(hexa, 'hex');\n\
                 dados.append(campo, arquivo === null ? v.toString() : new File([v], arquivo, {{ type: 'image/png' }}));\n\
               }}\n\
               const erros = erros_do_envio(NovoRecibo, await le_entradas(dados));\n\
               if (erros.size === 0) {{ console.log('ok'); continue; }}\n\
               const ordem = [...erros].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));\n\
               console.log(JSON.stringify({{ erros: Object.fromEntries(ordem) }}));\n\
             }}\n",
            format!("file://{}", src.join("recibos.js").display()),
            format!("file://{}", src.join("titan").join("formulario.js").display()),
            dir.join("envios.json").display().to_string(),
        );
        std::fs::write(dir.join("oraculo.mjs"), roteiro).expect("grava");
        let node = Command::new("node").arg(dir.join("oraculo.mjs")).output().expect("roda o node");
        assert!(node.status.success(), "{}", String::from_utf8_lossy(&node.stderr));
        let do_navegador: Vec<String> = String::from_utf8_lossy(&node.stdout).lines().map(str::to_string).collect();
        assert_eq!(do_navegador, do_servidor);
    }

    // Os erros de compilação do formulário e do limite.
    for (onde, de, para, mensagem) in [
        ("src/recibos.titan", "\"300 KB\"", "\"5 MB\"",
         "o 'tamanho_maximo' do campo 'foto' de 'NovoRecibo' (5 MB) passa do limite de envio do programa (3 MB): \
          aumente o `limite_de_envio` de [web] no titan.toml"),
        ("src/pagina.html", "<input name=\"descricao\">", "<input name=\"descricao\" type=\"file\">",
         "o `<input type=\"file\">` manda um arquivo, e o campo 'descricao' é string"),
        ("src/pagina.html", "<input name=\"foto\">", "<input name=\"foto\" type=\"text\">",
         "o campo 'foto' é web.Arquivo, e um arquivo só vem de `<input type=\"file\">`"),
        ("src/pagina.html", "<input name=\"foto\">", "<input name=\"foto\" multiple>",
         "o campo 'foto' é web.Arquivo, um arquivo só: para vários (`multiple`), declare-o como `{web.Arquivo}`."),
        ("src/pagina.html", "<form acao={rota(\"recibos.cria\")}>", "<form acao={rota(\"recibos.cria\")} enctype=\"text/plain\">",
         "`enctype` num `<form acao>`: ele sai do record da rota de `acao`"),
    ] {
        let original = std::fs::read_to_string(dir.join(onde)).expect("lê");
        std::fs::write(dir.join(onde), original.replacen(de, para, 1)).expect("grava");
        let (ok, erro) = compila();
        assert!(!ok && erro.contains(mensagem), "{para}:\n{erro}");
        std::fs::write(dir.join(onde), original).expect("grava");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// T176: a capability `arquivos` num servidor de verdade, no disco. Sem
/// `TITAN_ARQUIVOS` ele não sobe; o arquivo guardado por uma requisição que
/// falha some, e o apagado por ela fica; servir não executa nada, responde
/// 304 a quem já tem, e uma chave de fora é 404.
#[test]
fn t176_armazenamento_em_disco() {
    let dir = temp_dir("t176-armazenamento");
    let fonte = r#"import web
import arquivos

record Envio
    foto: web.Arquivo
end

record Foto
    chave: string
    nome: string
end

local guardadas: {Foto} = {}

local function falha_se(pediu: boolean?): nil
    if pediu ~= nil then
        local zero = #guardadas - #guardadas
        local x = 1 // zero
        guardadas[x] = {chave = "", nome = ""}
    end
end

function guarda(e: Envio, falha: boolean?): Foto
    local f: Foto = {chave = arquivos.guarda(e.foto, "fotos/perfil"), nome = e.foto:nome()}
    guardadas[#guardadas + 1] = f
    falha_se(falha)
    return f
end

function baixa(chave: string, nome: string): web.Resposta
    return arquivos.serve(chave, nome)
end

function conteudo(chave: string): string
    local t? = arquivos.le(chave)
    if t ~= nil then
        return t
    end
    return "(não é texto)"
end

function apaga(chave: string, falha: boolean?): integer
    arquivos.apaga(chave)
    falha_se(falha)
    return #guardadas
end

rotas api "/api"
    post   "/fotos"    -> guarda
    get    "/foto"     -> baixa
    get    "/conteudo" -> conteudo
    delete "/foto"     -> apaga
end
"#;
    let caminho = write_source(&dir, "fotos.titan", fonte);
    let output = Command::new(titanc_bin()).arg("--out").arg(&dir).arg(&caminho).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("fotos");

    // Sem destino, ou com um que não serve, o servidor não sobe.
    let ocupado = dir.join("ocupado");
    std::fs::write(&ocupado, "x").expect("grava");
    for (destino, trecho) in [
        (String::new(), "este programa guarda arquivos: diga onde em TITAN_ARQUIVOS"),
        ("/dados".to_string(), "TITAN_ARQUIVOS é `disco:/caminho` ou `s3://balde"),
        (format!("disco:{}/x", ocupado.display()), "TITAN_ARQUIVOS: não dá para gravar em"),
        ("s3://meu-balde?endpoint=http://127.0.0.1:1".to_string(), "TITAN_S3_CHAVE e TITAN_S3_SEGREDO"),
    ] {
        let erro = nao_sobe(&binario, &[("TITAN_ARQUIVOS", &destino), ("TITAN_S3_CHAVE", ""), ("TITAN_S3_SEGREDO", "")]);
        assert!(erro.contains(trecho), "{destino}: {erro}");
    }

    let raiz = dir.join("arquivos");
    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_ARQUIVOS", &format!("disco:{}", raiz.display()))]);
    let e = s.endereco.as_str();
    let no_disco = || -> Vec<String> {
        let mut nomes: Vec<String> = std::fs::read_dir(raiz.join("fotos/perfil"))
            .map(|d| d.map(|f| f.expect("entrada").file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        nomes.sort();
        nomes
    };
    let envia = |caminho: &str, nome: &str, conteudo: &[u8]| {
        http_bytes(e, "POST", caminho, &[TIPO_DO_ENVIO], &corpo_do_envio(&[("foto", Some(nome), conteudo)]))
    };
    let chave_de = |corpo: &str| -> String {
        corpo.split("\"chave\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or_else(|| panic!("{corpo}")).to_string()
    };

    // Guarda: o nome no disco não é o do cliente, e a extensão é a do tipo.
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR foto";
    let (st, _, corpo) = envia("/api/fotos", "../../minha foto.html", png);
    assert_eq!(st, 200, "{corpo}");
    let chave = chave_de(&corpo);
    assert!(chave.starts_with("fotos/perfil/") && chave.ends_with(".png"), "{chave}");
    assert_eq!(no_disco(), [chave.rsplit('/').next().expect("nome")]);
    assert_eq!(std::fs::read(raiz.join(&chave)).expect("no disco"), png);

    // Serve: a imagem abre, sem executar nada.
    let endereco = format!("/api/foto?chave={chave}&nome=f%C3%A9rias.html");
    let (st, cab, corpo) = http(e, "GET", &endereco, &[], "");
    assert_eq!((st, corpo.as_str()), (200, String::from_utf8_lossy(png).as_ref()));
    for (nome, valor) in [
        ("content-type", "image/png"),
        ("content-length", &png.len().to_string()),
        ("content-disposition", "inline; filename=\"f_rias.html.png\"; filename*=UTF-8''f%C3%A9rias.html.png"),
        ("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; sandbox"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "private, no-cache"),
        ("etag", &format!("\"{chave}\"")),
    ] {
        assert_eq!(cabecalho(&cab, nome), Some(valor), "{nome}: {cab:?}");
    }
    let (st, cab, corpo) = http(e, "GET", &endereco, &[("if-none-match", &format!("W/\"{chave}\""))], "");
    assert_eq!((st, corpo.as_str()), (304, ""), "{cab:?}");

    // Um SVG é texto, e desce como anexo.
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>";
    let texto = chave_de(&envia("/api/fotos", "a.svg", svg.as_bytes()).2);
    let (_, cab, _) = http(e, "GET", &format!("/api/foto?chave={texto}&nome=a.svg"), &[], "");
    assert_eq!(cabecalho(&cab, "content-type"), Some("text/plain"));
    assert_eq!(cabecalho(&cab, "content-disposition"), Some("attachment; filename=\"a.svg.txt\"; filename*=UTF-8''a.svg.txt"));
    assert_eq!(http(e, "GET", &format!("/api/conteudo?chave={texto}"), &[], "").2, format!("\"{}\"", svg.replace('"', "\\\"")));
    assert_eq!(http(e, "GET", &format!("/api/conteudo?chave={chave}"), &[], "").2, "\"(não é texto)\"");

    // A chave que não veio de `guarda` não existe.
    std::fs::write(raiz.join("segredo.txt"), "x").expect("grava");
    for fora in ["segredo.txt", "../fotos.titan", "fotos/perfil/../../segredo.txt", "/etc/passwd"] {
        assert_eq!(http(e, "GET", &format!("/api/foto?chave={fora}&nome=x"), &[], "").0, 404, "{fora}");
    }

    // A requisição que falha não guarda nem apaga.
    let antes = no_disco();
    assert_eq!(antes.len(), 2);
    assert_eq!(envia("/api/fotos?falha=true", "b.png", png).0, 500);
    assert_eq!(http(e, "DELETE", &format!("/api/foto?chave={chave}&falha=true"), &[], "").0, 500);
    assert_eq!(no_disco(), antes);
    let (st, _, corpo) = http(e, "DELETE", &format!("/api/foto?chave={chave}"), &[], "");
    assert_eq!((st, corpo.as_str()), (200, "2"));
    assert_eq!(no_disco().len(), 1);
    assert_eq!(http(e, "GET", &endereco, &[], "").0, 404);
    drop(s);

    let _ = std::fs::remove_dir_all(&dir);
}

/// T177: a capability `email` num servidor de verdade. Sem `TITAN_SMTP_URL`
/// ele não sobe; com `log:`, o e-mail sai no log; com SMTP, chega ao
/// servidor; e a recusa dele é um erro da requisição, só no log.
#[test]
fn t177_email_pelo_servidor() {
    use std::io::{BufRead, Read, Write};
    let dir = temp_dir("t177-email");
    let fonte = r#"import web
import email

record Convite
    para: string
    nome: string
end

function convida(c: Convite): web.Resposta
    local m: email.Mensagem = {para = c.para, assunto = "Olá, " .. c.nome, texto = "Bem-vinda!"}
    if c.nome == "Ana" then
        m.html = "<p>Bem-vinda!</p>"
    end
    email.envia(m)
    return web.status(204)
end

rotas api "/api"
    post "/convites" -> convida
end
"#;
    let caminho = write_source(&dir, "convites.titan", fonte);
    let output = Command::new(titanc_bin()).arg("--out").arg(&dir).arg(&caminho).output().expect("invoca titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let binario = dir.join("convites");

    for (url, de, trecho) in [
        ("", "", "este programa envia e-mail: diga por onde em TITAN_SMTP_URL"),
        ("smtps://loja:segredo@smtp.exemplo.com", "", "falta o remetente dos e-mails em TITAN_EMAIL_DE"),
        ("smtp://loja:segredo@smtp.exemplo.com?tls=nao", "a@b.com", "iriam em texto puro"),
    ] {
        let erro = nao_sobe(&binario, &[("TITAN_SMTP_URL", url), ("TITAN_EMAIL_DE", de)]);
        assert!(erro.contains(trecho) && !erro.contains("segredo"), "{url}: {erro}");
    }
    let json = [("content-type", "application/json")];
    let ana = "{\"para\":\"ana@exemplo.com\",\"nome\":\"Ana\"}";
    let log_de = |mut s: ServidorDeTeste| {
        let mut stderr = s.filho.stderr.take().expect("stderr");
        drop(s);
        let mut log = String::new();
        stderr.read_to_string(&mut log).expect("log");
        log
    };

    // No log.
    let s = ServidorDeTeste::subir_com(&binario, &[("TITAN_SMTP_URL", "log:")]);
    assert_eq!(http(&s.endereco, "POST", "/api/convites", &json, ana).0, 204);
    let (st, _, corpo) = http(
        &s.endereco,
        "POST",
        "/api/convites",
        &json,
        "{\"para\":\"ana@exemplo.com, bia@exemplo.com\",\"nome\":\"Bia\"}",
    );
    assert_eq!(st, 500);
    assert!(corpo.contains("erro interno") && !corpo.contains("exemplo.com"), "{corpo}");
    let log = log_de(s);
    assert!(
        log.contains("\"assunto\":\"Olá, Ana\"")
            && log.contains("\"html\":\"<p>Bem-vinda!</p>\"")
            && log.contains("email.envia: o campo 'para' não é um endereço de e-mail"),
        "{log}"
    );

    // Por SMTP: um servidor que ouve uma mensagem.
    let porta = std::net::TcpListener::bind("127.0.0.1:0").expect("porta");
    let url = format!("smtp://{}?tls=nao", porta.local_addr().expect("endereço"));
    let ouvinte = std::thread::spawn(move || {
        let (mut c, _) = porta.accept().expect("conexão");
        let mut leitor = std::io::BufReader::new(c.try_clone().expect("clone"));
        c.write_all(b"220 teste ESMTP\r\n").expect("saudação");
        let (mut recebido, mut na_mensagem) = (String::new(), false);
        loop {
            let mut linha = String::new();
            if leitor.read_line(&mut linha).unwrap_or(0) == 0 {
                return recebido;
            }
            recebido.push_str(&linha);
            if na_mensagem && linha != ".\r\n" {
                continue;
            }
            let resposta: &[u8] = match linha.get(..4).unwrap_or("") {
                "DATA" => b"354 manda\r\n",
                "QUIT" => b"221 tchau\r\n",
                _ => b"250 ok\r\n",
            };
            na_mensagem = linha.starts_with("DATA");
            c.write_all(resposta).expect("responde");
        }
    });
    let s = ServidorDeTeste::subir_com(
        &binario,
        &[("TITAN_SMTP_URL", url.as_str()), ("TITAN_EMAIL_DE", "Loja <nao-responda@loja.com.br>")],
    );
    let (st, _, corpo) = http(&s.endereco, "POST", "/api/convites", &json, ana);
    assert_eq!(st, 204, "{corpo}");
    let recebido = ouvinte.join().expect("servidor SMTP");
    for trecho in [
        "MAIL FROM:<nao-responda@loja.com.br>",
        "RCPT TO:<ana@exemplo.com>",
        "From: Loja <nao-responda@loja.com.br>",
        "multipart/alternative",
        "Bem-vinda!",
    ] {
        assert!(recebido.contains(trecho), "faltou {trecho}\n{recebido}");
    }
    // O servidor de e-mail caiu: 500, com o motivo só no log.
    let (st, _, corpo) = http(&s.endereco, "POST", "/api/convites", &json, ana);
    assert!(st == 500 && !corpo.contains("127.0.0.1"), "{st} {corpo}");
    let log = log_de(s);
    assert!(log.contains("email.envia: o servidor 127.0.0.1:"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

const TOML_T178: &str = "[pacote]\nnome = \"fila\"\nprincipal = \"src/app.titan\"\n\n[modulos]\npedidos = \"src/pedidos.titan\"\n";

const APP_T178: &str = r#"import pedidos

rotas api "/api"
    get "/pedidos/{id}" -> pedidos.mostra
    get "/batidas" -> pedidos.batidas
    post "/pedidos" -> pedidos.cria
end

tarefas
    confirma -> pedidos.confirma
    conta_nota -> pedidos.conta_nota
    demora -> pedidos.demora
    a_cada "1s" -> pedidos.bate
    todo_dia "03:00" -> pedidos.fecha_o_dia
end
"#;

const PEDIDOS_T178: &str = r#"import tempo

modelo Pedido
    tabela "t178_pedido"
    cliente: string  tamanho 1..60
    situacao: string  tamanho 1..200
end

modelo Batida
    tabela "t178_batida"
    quando: data_hora
end

enum Forma
    Pix
    Cartao(integer)
end

record Novo
    cliente: string
end

record Aviso
    pedido: integer
    valor: decimal
    nota: string?
    forma: Forma
end

function mostra(id: integer): Pedido?
    return Pedido.buscar(id)
end

function batidas(): integer
    return Batida.contar()
end

function cria(n: Novo): Pedido
    local p = Pedido.criar({cliente = n.cliente, situacao = "novo"})
    if n.cliente == "devagar" then
        tarefa("demora", p.id)
        return p
    end
    local a: Aviso = {pedido = p.id, valor = 12.50, nota = nil, forma = Cartao(3)}
    tarefa("confirma", a, {"a", "b"})
    if n.cliente == "quebra" then
        local xs: {integer} = {1}
        p.situacao = "x" .. xs[p.id + 5]
    end
    return p
end

local function anota(id: integer, texto: string)
    local p? = Pedido.buscar(id)
    if p ~= nil then
        p.situacao = texto
        p:salvar()
    end
end

function confirma(a: Aviso, partes: {string})
    local parcelas: integer = match a.forma with
        Pix then
            1
        Cartao(n) then
            n
    end
    anota(a.pedido, "confirmado " .. a.valor .. " em " .. parcelas .. " (" .. partes[2] .. ")")
    tarefa("conta_nota", a.pedido, a.nota)
end

function conta_nota(id: integer, nota: string?)
    local p? = Pedido.buscar(id)
    if p ~= nil and nota == nil then
        p.situacao = p.situacao .. ", sem nota"
        p:salvar()
    end
end

function demora(id: integer)
    tempo.esperar(900)
    anota(id, "demorou")
end

function bate()
    Batida.criar({quando = tempo.agora()})
end

function fecha_o_dia()
    print("fechado")
end
"#;

/// T178 e T179 num servidor de verdade: a `migracao aplicar` cria a fila; a
/// tarefa roda depois da requisição que a pôs, com um record, um enum e uma
/// lista de argumentos, e põe outra; a da requisição que falhou não existe;
/// `TITAN_TRABALHADORES=0` só enfileira, e `trabalhar` roda; a ordem de
/// parar espera a tarefa em andamento; e a agendada roda uma vez por
/// instante, com dois processos.
#[test]
fn t178_tarefas_e_agendador() {
    let dir = temp_dir("t178-tarefas");
    let toml = format!("{TOML_T178}\n[web]\nbancos = [\"sqlite\", \"postgres\", \"mysql\"]\n");
    write_projeto(&dir, &[("titan.toml", &toml), ("src/app.titan", APP_T178), ("src/pedidos.titan", PEDIDOS_T178)]);
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning"), "{stderr}");
    let binario = dir.join("fila");
    let mut bancos = vec![("SQLite", format!("sqlite:{}", dir.join("fila.db").display()))];
    for (nome, var) in [("Postgres", "TITAN_TESTE_POSTGRES"), ("MySQL", "TITAN_TESTE_MYSQL")] {
        match std::env::var(var) {
            Ok(url) if !url.is_empty() => bancos.push((nome, url)),
            _ => eprintln!("t178: {var} não definida; o {nome} fica de fora."),
        }
    }
    for (nome, url) in &bancos {
        roteiro_t178(&binario, nome, url);
        eprintln!("t178: conferido no {nome}.");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// O roteiro da T178 num banco.
fn roteiro_t178(binario: &Path, banco: &str, url: &str) {
    use std::io::{BufRead, Read};
    let roda = |args: &[&str]| {
        let out = Command::new(binario).args(args).env("TITAN_BANCO_URL", url).output().expect("./fila");
        assert_never_panics(&out);
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let sobe = |trabalhadores: &str| {
        ServidorDeTeste::subir_com(binario, &[("TITAN_BANCO_URL", url), ("TITAN_TRABALHADORES", trabalhadores)])
    };
    let cria = |s: &ServidorDeTeste, cliente: &str| {
        let corpo = format!("{{\"cliente\":\"{cliente}\"}}");
        http(&s.endereco, "POST", "/api/pedidos", &[("content-type", "application/json")], &corpo)
    };
    let pedido = |s: &ServidorDeTeste, id: i64| http(&s.endereco, "GET", &format!("/api/pedidos/{id}"), &[], "").2;
    let espera = |s: &ServidorDeTeste, id: i64, trecho: &str| {
        let inicio = std::time::Instant::now();
        loop {
            let corpo = pedido(s, id);
            if corpo.contains(trecho) {
                return corpo;
            }
            assert!(inicio.elapsed() < std::time::Duration::from_secs(20), "esperava {trecho}: {corpo}");
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let manda_parar = |filho: &std::process::Child| {
        let st = Command::new("kill").args(["-s", "TERM", "--", &filho.id().to_string()]).status().expect("kill");
        assert!(st.success());
    };

    // A migração e a fila. Num banco de servidor, uma execução interrompida
    // pode ter deixado as tabelas.
    let novo = banco == "SQLite";
    roda(&["migracao", "reverter", "9"]);
    let erro = nao_sobe(binario, &[("TITAN_BANCO_URL", url)]);
    assert!(erro.contains("há 1 migração pendente (0001_inicial)"), "{erro}");
    let (st, saida, _) = roda(&["migracao", "estado"]);
    assert!(st == Some(0) && (!novo || saida.contains("falta a fila de tarefas: rode `")), "{saida}");
    let (st, saida, erro) = roda(&["migracao", "aplicar"]);
    assert!(st == Some(0) && saida.starts_with("aplicada: 0001_inicial\n"), "{banco}: {saida} {erro}");
    assert!(!novo || saida.ends_with("criada: a fila de tarefas (titan_tarefas e titan_agenda)\n"), "{saida}");
    assert_eq!(roda(&["migracao", "aplicar"]).1, "nada a aplicar: o banco está em dia.\n");
    let (_, saida, _) = roda(&["migracao", "estado"]);
    assert!(saida.ends_with("o banco está em dia.\n"), "{saida}");
    for (variavel, valor, trecho) in [
        ("TITAN_TRABALHADORES", "muitos", "TITAN_TRABALHADORES é quantas tarefas rodam ao mesmo tempo"),
        ("TITAN_FUSO", "Sao_Paulo", "TITAN_FUSO: 'Sao_Paulo' não é um fuso conhecido"),
    ] {
        let erro = nao_sobe(binario, &[("TITAN_BANCO_URL", url), (variavel, valor)]);
        assert!(erro.contains(trecho), "{erro}");
    }

    // A tarefa roda depois da requisição, e põe a seguinte.
    let mut s = sobe("2");
    let (st, _, corpo) = cria(&s, "Ana");
    assert!(st == 200 && corpo.contains("\"situacao\":\"novo\""), "{st} {corpo}");
    espera(&s, 1, "confirmado 12.50 em 3 (b), sem nota");
    // A da requisição que falhou não existe, nem o pedido.
    assert_eq!(cria(&s, "quebra").0, 500);
    assert_eq!(http(&s.endereco, "GET", "/api/pedidos/2", &[], "").0, 404);
    // A parada espera a tarefa em andamento.
    let (st, _, corpo) = cria(&s, "devagar");
    assert_eq!(st, 200, "{corpo}");
    let lento: i64 = if corpo.contains("\"id\":2") { 2 } else { 3 };
    std::thread::sleep(std::time::Duration::from_millis(400));
    manda_parar(&s.filho);
    assert!(s.filho.wait().expect("espera").success());
    let mut log = String::new();
    s.filho.stderr.take().expect("stderr").read_to_string(&mut log).expect("log");
    assert_eq!(log.matches("\"tarefa\":\"confirma\"").count(), 1, "{log}");
    assert!(log.contains("\"nivel\":\"info\",\"tarefa\":\"demora\",\"tentativa\":1"), "{log}");

    // Sem trabalhador, o servidor só enfileira; o `trabalhar` roda.
    let s = sobe("0");
    assert!(pedido(&s, lento).contains("demorou"));
    let (_, _, corpo) = cria(&s, "Bia");
    let bia = lento + 1;
    assert!(corpo.contains(&format!("\"id\":{bia}")), "{corpo}");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(pedido(&s, bia).contains("\"novo\""));
    let batidas = || http(&s.endereco, "GET", "/api/batidas", &[], "").2.parse::<i64>().expect("número");
    let antes = batidas();
    let trabalha = || {
        let mut filho = Command::new(binario)
            .arg("trabalhar")
            .envs([("TITAN_BANCO_URL", url), ("TITAN_TRABALHADORES", "0")])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("./fila trabalhar");
        let mut linha = String::new();
        std::io::BufReader::new(filho.stdout.take().expect("stdout")).read_line(&mut linha).expect("linha");
        assert_eq!(linha, "Titan Web trabalhando na fila de tarefas\n");
        filho
    };
    let inicio = std::time::Instant::now();
    let mut dois = [trabalha(), trabalha()];
    espera(&s, bia, "confirmado 12.50 em 3 (b), sem nota");
    std::thread::sleep(std::time::Duration::from_millis(2500));
    // O agendador anda pela hora do relógio, e o do WSL é acertado aos
    // saltos: se ele voltou, a próxima vez demora mais (nenhuma roda de
    // novo).
    while batidas() - antes < 2 && inicio.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let mut log = String::new();
    for filho in &mut dois {
        manda_parar(filho);
        assert!(filho.wait().expect("espera").success());
        filho.stderr.take().expect("stderr").read_to_string(&mut log).expect("log");
    }
    // Nenhum aviso: a fila respondeu sempre, e nenhum derrubou o outro.
    assert!(!log.contains("\"nivel\":\"aviso\"") && !log.contains("\"nivel\":\"erro\""), "{banco}: {log}");
    let feitas = batidas() - antes;
    // Uma por segundo cheio que passou; mais a que o primeiro servidor deixou
    // na fila ao parar e a que venceu enquanto ninguém trabalhava.
    let teto = inicio.elapsed().as_secs() as i64 + 1 + 2;
    assert!((2..=teto).contains(&feitas), "{banco}: {feitas} batidas, com teto de {teto}: {log}");
    drop(s);
    let (st, _, erro) = roda(&["outro"]);
    assert_eq!(st, Some(2));
    assert!(erro.contains("use `servir` (o padrão), `rotas`, `openapi`, `saude`, `migracao` ou `trabalhar`."), "{erro}");
    roda(&["migracao", "reverter", "9"]);
}

/// T178: o que não compila — a tarefa que não existe chamada de outro
/// módulo, a fila sem banco, e o `get` que põe uma tarefa na fila.
#[test]
fn t178_erros_de_compilacao() {
    let sem_banco = "function avisa(id: integer)\n    print(\"oi\")\nend\n\nfunction ve(): integer\n    return 1\nend\n";
    let app = "import pedidos\n\nrotas api\n    get \"/\" -> pedidos.ve\nend\n\ntarefas\n    avisa -> pedidos.avisa\nend\n";
    let casos = [
        (
            sem_banco.to_string(),
            "erro de tipo (linha 7, coluna 1): em 'fila': 'tarefas' guarda a fila no banco, e este programa não tem um: \
             declare um `modelo`, ou `bancos = [\"sqlite\"]` na seção [web] do titan.toml.",
            "",
        ),
        (
            sem_banco.replace("    return 1", "    tarefa(\"avisa\", 1)\n    return 1"),
            "que escreve no banco: um GET não muda dados",
            "\n[web]\nbancos = [\"sqlite\"]\n",
        ),
        (
            format!("{sem_banco}\nfunction pede()\n    tarefa(\"avisar\", 1)\nend\n"),
            "erro de tipo (linha 10, coluna 5): em 'pedidos': não há tarefa com o nome 'avisar' no bloco `tarefas`: quis dizer 'avisa'?",
            "\n[web]\nbancos = [\"sqlite\"]\n",
        ),
    ];
    for (i, (pedidos, esperado, web)) in casos.iter().enumerate() {
        let dir = temp_dir(&format!("t178-erro-{i}"));
        write_projeto(
            &dir,
            &[("titan.toml", &format!("{TOML_T178}{web}")), ("src/app.titan", app), ("src/pedidos.titan", pedidos)],
        );
        let output = Command::new(titanc_bin())
            .args(["--emit-rust", "--manifesto"])
            .arg(&dir)
            .arg("--out")
            .arg(&dir)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains(esperado), "{i}: {stderr}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

const TOML_T182: &str = "[pacote]\nnome = \"painel\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ncontas = \"src/contas.titan\"\n\
                         financas = \"src/financas.titan\"\ntipos = \"src/tipos.titan\"\n\n[web]\nsementes = \"src/sementes.titan\"\n";

const TIPOS_T182: &str = r#"enum Forma
    Pix
    CartaoDeCredito
end
"#;

/// Uma coluna de cada tipo, com nomes que atrapalhariam um módulo gerado
/// sem cuidado (`web`, `texto`, `q`), e o enum de outro módulo.
const FINANCAS_T182: &str = r#"import tipos as t

modelo Categoria tabela "adm_categoria"
    nome: string  tamanho 1..60, unico
    pai: Categoria?
    gastos: {Gasto}
end

modelo Etiqueta tabela "adm_etiqueta"
    texto: string  tamanho 1..30, unico
    gastos: {Gasto}
end

modelo Gasto tabela "adm_gasto"
    descricao: string    tamanho 1..200
    valor: decimal       casas 2, minimo 0.01
    peso: float?
    dia: data
    pago: boolean        padrao true
    conferido: boolean?
    forma: t.Forma
    outra_forma: t.Forma?
    categoria: Categoria
    parcelas: integer    padrao 1, minimo 1, maximo 12
    lembrar_em: data_hora?
    nota: string?
    web: string          tamanho 0..500, padrao ""
    q: string?           tamanho 1..20
    segredo: string      privado, padrao "x"
    criado_em: data_hora automatico
    etiquetas: {Etiqueta}
end

modelo Cofre tabela "adm_cofre"
    dono: string         tamanho 1..40
    chave: string        privado
    dica: string?        privado
end

modelo Leitura tabela "adm_leitura"
    valor: integer
    etiqueta: Etiqueta
    oculto: string?      privado
end
"#;

const CONTAS_T182: &str = r#"import web

modelo Usuario tabela "adm_usuario"
    nome: string     tamanho 1..80
    chefe: boolean   padrao false
    senha: string    privado
end

function atual(req: web.Requisicao): Usuario?
    local b? = req:bearer()
    if b ~= nil then
        return Usuario.onde(nome == b).primeiro()
    end
    return nil
end

function e_admin(u: Usuario): boolean
    return u.chefe
end
"#;

const APP_T182: &str = r#"import contas

function inicio(): string
    return "oi"
end

-- Só para o teste ver a coluna privada.
function senha(u: contas.Usuario): string
    return u.senha
end

rotas web
    usuario -> contas.atual
    get "/" -> inicio
    get "/senha" -> senha
    admin "/admin" -> contas.e_admin
end
"#;

const SEMENTES_T182: &str = r#"import contas
import financas
import tipos
import tempo

function semear()
    contas.Usuario.criar({nome = "ana", chefe = true, senha = "s3nh4"})
    contas.Usuario.criar({nome = "bia", chefe = false, senha = "s3nh4"})
    local c = financas.Categoria.criar({nome = "Casa", pai_id = nil})
    local l = financas.Categoria.criar({nome = "Lazer", pai_id = c.id})
    financas.Etiqueta.criar({texto = "fixo"})
    local e = financas.Etiqueta.criar({texto = "raro"})
    financas.Leitura.criar({valor = 7, oculto = nil, etiqueta_id = e.id})
    financas.Cofre.criar({dono = "ana", chave = "k", dica = nil})
    for i: integer = 1, 60 do
        financas.Gasto.criar({descricao = "Gasto <" .. i .. ">", valor = 10.5 as decimal, dia = tempo.data(2026, 12, 1), pago = i % 2 == 0, forma = tipos.Pix, categoria_id = l.id, peso = nil, conferido = nil, outra_forma = nil, lembrar_em = nil, nota = nil, q = nil})
    end
end
"#;

/// Um navegador mínimo para o admin: o cookie da sessão, e quem é pelo
/// `Authorization`.
struct NavegadorDoAdmin<'a> {
    endereco: &'a str,
    quem: &'a str,
    cookie: String,
}

impl NavegadorDoAdmin<'_> {
    fn pede(&mut self, metodo: &str, caminho: &str, corpo: &str) -> (u16, Option<String>, String) {
        let quem = format!("Bearer {}", self.quem);
        let mut cab = vec![("accept", "text/html"), ("cookie", self.cookie.as_str())];
        if !self.quem.is_empty() {
            cab.push(("authorization", quem.as_str()));
        }
        if metodo == "POST" {
            cab.push(("content-type", "application/x-www-form-urlencoded"));
        }
        let (status, cabecalhos, corpo) = http(self.endereco, metodo, caminho, &cab, corpo);
        if let Some(c) = cookie_da_sessao(&cabecalhos) {
            self.cookie = valor_do_cookie(&c);
        }
        (status, location(&cabecalhos).map(str::to_string), corpo)
    }

    /// Uma página que existe.
    fn abre(&mut self, caminho: &str) -> String {
        let (status, _, corpo) = self.pede("GET", caminho, "");
        assert_eq!(status, 200, "{caminho}: {corpo}");
        corpo
    }

    /// Envia o formulário de `acao` que está em `tela`; devolve o destino do
    /// 303.
    fn envia(&mut self, tela: &str, acao: &str, campos: &str) -> String {
        let pagina = self.abre(tela);
        assert!(pagina.contains(&format!("action=\"{acao}\"")), "{acao} em {tela}: {pagina}");
        let csrf = csrf_da_pagina(&pagina);
        let volta = tela.replace('/', "%2F");
        let (status, destino, corpo) = self.pede("POST", acao, &format!("_csrf={csrf}&_volta={volta}&{campos}"));
        assert_eq!(status, 303, "{acao}: {corpo}");
        destino.expect("location")
    }
}

/// O texto da primeira coluna de cada linha da lista.
fn linhas_do_admin(html: &str) -> Vec<String> {
    html.split("<tr><td><a href=\"")
        .skip(1)
        .map(|l| l.split("<td>").nth(1).and_then(|c| c.split("</td>").next()).expect("célula").to_string())
        .collect()
}

/// `(campo, mensagem)` dos erros que a página mostra.
fn erros_do_admin(html: &str) -> Vec<(String, String)> {
    html.split("id=\"titan-erro-")
        .skip(1)
        .filter_map(|p| {
            let (campo, resto) = p.split_once('"')?;
            let mensagem = resto.split_once('>')?.1.split('<').next()?;
            (!mensagem.is_empty()).then(|| (campo.to_string(), mensagem.to_string()))
        })
        .collect()
}

/// T182 e T183: o admin gerado dos modelos, em cada banco. Quem entra, a
/// lista (busca, filtro, ordem, página), criar e editar com os erros nos
/// campos, as ligações, a exclusão recusada e o `privado`, que não aparece
/// nem se perde.
#[test]
fn t182_admin_dos_modelos() {
    let dir = temp_dir("t182-admin");
    let toml = format!("{TOML_T182}bancos = [\"sqlite\", \"postgres\", \"mysql\"]\n");
    write_projeto(
        &dir,
        &[
            ("titan.toml", &toml),
            ("src/app.titan", APP_T182),
            ("src/contas.titan", CONTAS_T182),
            ("src/financas.titan", FINANCAS_T182),
            ("src/tipos.titan", TIPOS_T182),
            ("src/sementes.titan", SEMENTES_T182),
        ],
    );
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output =
        Command::new(titanc_bin()).arg("--manifesto").arg(&dir).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning") && !stderr.contains("aviso"), "{stderr}");
    // O gerado fica à vista, e o navegador não recebe nada dele.
    let gerado = std::fs::read_to_string(dir.join("build/painel/titan_admin/titan_admin.titan")).expect("o módulo gerado");
    assert!(gerado.contains("function lista_adm_gasto(") && !gerado.contains("segredo"), "{gerado}");
    assert!(dir.join("build/painel/titan_admin/form_adm_gasto.html").is_file());
    let binario = dir.join("painel");
    let mut bancos = vec![("SQLite", format!("sqlite:{}", dir.join("painel.db").display()))];
    for (nome, var) in [("Postgres", "TITAN_TESTE_POSTGRES"), ("MySQL", "TITAN_TESTE_MYSQL")] {
        match std::env::var(var) {
            Ok(url) if !url.is_empty() => bancos.push((nome, url)),
            _ => eprintln!("t182: {var} não definida; o {nome} fica de fora."),
        }
    }
    for (nome, url) in &bancos {
        roteiro_t182(&binario, nome, url);
        eprintln!("t182: conferido no {nome}.");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn roteiro_t182(binario: &Path, banco: &str, url: &str) {
    let ambiente = [("TITAN_BANCO_URL", url), ("TITAN_SEGREDO", "segredo de teste do t182 com mais de 32 caracteres")];
    // Num banco de servidor, uma execução interrompida pode ter deixado as
    // tabelas.
    let _ = Command::new(binario).args(["migracao", "reverter", "9"]).envs(ambiente).output();
    for args in [&["migracao", "aplicar"][..], &["semear"][..]] {
        let out = Command::new(binario).args(args).envs(ambiente).output().expect("./painel");
        assert!(out.status.success(), "{banco} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
    let s = ServidorDeTeste::subir_com(binario, &ambiente);
    let navegador = |quem| NavegadorDoAdmin { endereco: &s.endereco, quem, cookie: String::new() };

    // Quem entra. Sem rota de entrar, quem não entrou recebe 401.
    for (quem, status) in [("", 401), ("bia", 403), ("ana", 200)] {
        for caminho in ["/admin", "/admin/adm_gasto", "/admin/adm_gasto/1", "/admin/adm_gasto/novo"] {
            assert_eq!(navegador(quem).pede("GET", caminho, "").0, status, "{banco} {quem} {caminho}");
        }
    }
    assert_eq!(navegador("bia").pede("POST", "/admin/adm_gasto/1/excluir", "").0, 403);
    let mut ana = navegador("ana");
    assert_eq!(ana.pede("POST", "/admin/adm_gasto/1/excluir", "").0, 403, "sem o token");
    let inicio = ana.abre("/admin");
    assert!(inicio.contains("<a href=\"/admin/adm_usuario\">Usuário</a>"), "{inicio}");
    // O usuário tem a senha, obrigatória e privada: não se cria por aqui.
    assert!(inicio.contains("/admin/adm_gasto/novo") && !inicio.contains("/admin/adm_usuario/novo"), "{inicio}");
    assert_eq!(ana.pede("GET", "/admin/adm_usuario/novo", "").0, 404);

    // A lista: a página, a busca (o `<` é texto), o filtro e a ordem. O
    // formulário manda todos os campos, e os vazios não filtram.
    let lista = ana.abre("/admin/adm_gasto");
    assert_eq!(linhas_do_admin(&lista).len(), 50);
    assert_eq!(linhas_do_admin(&lista)[0], "Gasto &lt;60&gt;");
    assert!(lista.contains("<p class=\"total\">60 registros</p>") && lista.contains("Página 1 de 2"), "{lista}");
    assert!(!lista.to_lowercase().contains("segredo") && !lista.contains("titan_admin"), "{lista}");
    let vazios = "q=&f_pago=&f_conferido=&f_forma=&f_outra_forma=&f_categoria_id=&ordem=";
    let segunda = ana.abre(&format!("/admin/adm_gasto?{vazios}&pagina=2"));
    assert_eq!(linhas_do_admin(&segunda).len(), 10);
    assert!(!segunda.contains(">Próxima<") && segunda.contains(">Anterior<"), "{segunda}");
    assert!(ana.abre("/admin/adm_gasto?pagina=99").contains("Página 2 de 2"));
    assert_eq!(linhas_do_admin(&ana.abre("/admin/adm_gasto?q=%3C6")), ["Gasto &lt;60&gt;", "Gasto &lt;6&gt;"]);
    assert!(linhas_do_admin(&ana.abre("/admin/adm_gasto?q=%25")).is_empty(), "o % é texto");
    // T186: a busca não liga para maiúsculas nem acentos ("GÁSTO <6").
    assert_eq!(linhas_do_admin(&ana.abre("/admin/adm_gasto?q=+G%C3%81STO+%3C6")), ["Gasto &lt;60&gt;", "Gasto &lt;6&gt;"]);
    let filtrada = ana.abre("/admin/adm_gasto?f_pago=true&f_forma=Pix&f_categoria_id=2&ordena=descricao");
    assert_eq!(linhas_do_admin(&filtrada)[..3], ["Gasto &lt;10&gt;", "Gasto &lt;12&gt;", "Gasto &lt;14&gt;"]);
    for trecho in [
        "<p class=\"total\">30 registros</p>",
        "<input name=\"ordem\" type=\"hidden\" value=\"descricao\">",
        "value=\"-descricao\">Descrição ▲</button>",
        "<option value=\"Pix\" selected>Pix</option>",
        "<option value=\"2\" selected>Lazer</option>",
        "<td>01/12/2026</td>",
    ] {
        assert!(filtrada.contains(trecho), "{banco}: falta {trecho} em {filtrada}");
    }
    assert!(linhas_do_admin(&ana.abre("/admin/adm_gasto?f_forma=CartaoDeCredito")).is_empty());
    let (status, _, corpo) = ana.pede("GET", "/admin/adm_gasto?f_forma=Boleto", "");
    assert_eq!(status, 422, "{corpo}");
    // A relação obrigatória numa coluna: o nome do outro, e não o número.
    assert!(ana.abre("/admin/adm_leitura").contains("<td>7</td><td>raro</td></tr>"));
    // Uma ordem que não é coluna da lista (a privada) não vale.
    assert!(ana.abre("/admin/adm_gasto?ordem=segredo").contains("<input name=\"ordem\" type=\"hidden\" value=\"\">"));

    // Criar: o formulário começa com os `padrao`; o envio com erro volta com
    // o que foi enviado, inclusive as opções e a caixa desmarcada.
    let novo = "/admin/adm_gasto/novo";
    let pagina = ana.abre(novo);
    assert!(pagina.contains("name=\"pago\" type=\"checkbox\" checked value=\"true\">"), "{pagina}");
    assert!(pagina.contains("name=\"parcelas\" value=\"1\" type=\"number\" required min=\"1\" max=\"12\""), "{pagina}");
    let campos = |valor: &str, categoria: &str, pago: &str| {
        format!(
            "descricao=Mercado+%26+cia&valor={valor}&peso=&dia=2026-12-22{pago}&conferido=false&forma=CartaoDeCredito\
             &outra_forma=&categoria_id={categoria}&parcelas=3&lembrar_em=2026-12-31T10%3A00%3A00Z&nota=a%0D%0Ab&web=&q="
        )
    };
    assert_eq!(ana.envia(novo, novo, &campos("0", "1", "")), novo);
    let pagina = ana.abre(novo);
    assert_eq!(erros_do_admin(&pagina), [("valor".to_string(), "deve ser no mínimo 0.01".to_string())]);
    for trecho in [
        "value=\"Mercado &amp; cia\"",
        "<option value=\"false\" selected>Não</option>",
        "<option value=\"CartaoDeCredito\" selected>Cartão de crédito</option>",
        "<option value=\"1\" selected>Casa</option>",
        "name=\"pago\" type=\"checkbox\" value=\"true\">",
    ] {
        assert!(pagina.contains(trecho), "{banco}: falta {trecho} em {pagina}");
    }
    let feito = ana.envia(novo, novo, &campos("99.90", "1", ""));
    let id = feito.strip_prefix("/admin/adm_gasto/").and_then(|i| i.parse::<i64>().ok()).expect("o endereço do novo");
    let pagina = ana.abre(&feito);
    for trecho in [
        format!("role=\"status\">Gasto nº {id} criado.</p>").as_str(),
        "<h1>Mercado &amp; cia</h1>",
        "name=\"valor\" value=\"99,90\"",
        "name=\"dia\" value=\"2026-12-22\"",
        "value=\"2026-12-31T10:00:00.000Z\"",
        "<option value=\"CartaoDeCredito\" selected>",
        "name=\"pago\" type=\"checkbox\" value=\"true\">",
    ] {
        assert!(pagina.contains(trecho), "{banco}: falta {trecho} em {pagina}");
    }

    // Editar: a categoria que não existe é erro do campo; depois, grava.
    assert_eq!(ana.envia(&feito, &feito, &campos("1", "77", "&pago=true")), feito);
    let pagina = ana.abre(&feito);
    assert_eq!(erros_do_admin(&pagina), [("categoria_id".to_string(), "não existe &#39;Categoria&#39; com este id".to_string())]);
    assert!(pagina.contains("name=\"pago\" type=\"checkbox\" checked"), "a caixa enviada: {pagina}");
    ana.envia(&feito, &feito, &campos("1", "2", "&pago=true"));
    let pagina = ana.abre(&feito);
    assert!(pagina.contains("Alterações gravadas.") && pagina.contains("<option value=\"2\" selected>Lazer</option>"), "{pagina}");
    // O mesmo de novo, sem mudar nada: também é um sucesso.
    assert_eq!(ana.envia(&feito, &feito, &campos("1", "2", "&pago=true")), feito);
    assert_eq!(ana.pede("GET", "/admin/adm_gasto/999999", "").0, 404);
    let nova = "/admin/adm_categoria/novo";
    ana.envia(nova, nova, "nome=Casa&pai_id=");
    assert_eq!(
        erros_do_admin(&ana.abre(nova)),
        [("nome".to_string(), "já existe outro registro com este valor".to_string())]
    );

    // Muitos para muitos: liga, desliga e fica sem nenhuma.
    let etiquetas = format!("{feito}/etiquetas");
    for (ids, marcadas) in [("ids=1&ids=2", 2), ("ids=2", 1), ("ids=2", 1), ("", 0)] {
        assert_eq!(ana.envia(&feito, &etiquetas, ids), feito);
        let pagina = ana.abre(&feito);
        assert_eq!(pagina.matches("name=\"ids\" type=\"checkbox\" checked").count(), marcadas, "{banco} {ids}: {pagina}");
        assert_eq!(pagina.matches("id=\"titan-erro-ids\"").count(), 1, "{pagina}");
    }

    // Excluir: quem tem alguém apontando não sai.
    let presa = ana.abre("/admin/adm_categoria/2");
    assert!(presa.contains("<a href=\"/admin/adm_gasto?f_categoria_id=2\">Gasto</a> (61)"), "{presa}");
    assert!(presa.contains("Outros registros apontam para este") && !presa.contains("/2/excluir"), "{presa}");
    let csrf = csrf_da_pagina(&presa);
    let (status, destino, _) = ana.pede("POST", "/admin/adm_categoria/2/excluir", &format!("_csrf={csrf}"));
    assert_eq!((status, destino.as_deref()), (303, Some("/admin/adm_categoria/2")));
    assert_eq!(ana.envia(&feito, &etiquetas, "ids=1"), feito);
    assert_eq!(ana.envia(&feito, &format!("{feito}/excluir"), ""), "/admin/adm_gasto");
    assert!(ana.abre("/admin/adm_gasto").contains(&format!("Gasto nº {id} excluído.")));
    assert_eq!(ana.pede("GET", &feito, "").0, 404);

    // O privado: não aparece, e editar o usuário não o apaga.
    let usuario = ana.abre("/admin/adm_usuario/2");
    assert!(!usuario.to_lowercase().contains("senha"), "{usuario}");
    ana.envia("/admin/adm_usuario/2", "/admin/adm_usuario/2", "nome=bia&chefe=true");
    assert_eq!(navegador("bia").pede("GET", "/admin", "").0, 200, "a bia agora é chefe");
    assert_eq!(navegador("bia").pede("GET", "/senha", "").2, "s3nh4");

    drop(s);
    let out = Command::new(binario).args(["migracao", "reverter", "9"]).envs(ambiente).output().expect("reverter");
    assert!(out.status.success(), "{banco}: {}", String::from_utf8_lossy(&out.stderr));
}

/// O que impede o admin, dito com a posição do item.
#[test]
fn t182_erros_do_admin() {
    let sem_modelo = "import web\n\nrecord Usuario\n    chefe: boolean\nend\n\nfunction atual(req: web.Requisicao): Usuario?\n    \
                      return nil\nend\n\nfunction e_admin(u: Usuario): boolean\n    return u.chefe\nend\n";
    let app = |rotas: &str| format!("import contas\n\nfunction inicio(): string\n    return \"oi\"\nend\n\n{rotas}\n");
    let padrao = "rotas web\n    usuario -> contas.atual\n    get \"/\" -> inicio\n    admin \"/admin\" -> contas.e_admin\nend";
    let caixa = |linha: &str| app(&padrao.replace("    admin \"/admin\" -> contas.e_admin", linha));
    let casos: &[(String, &str, &str)] = &[
        (
            app("rotas web\n    get \"/\" -> inicio\n    admin \"/admin\" -> contas.e_admin\nend"),
            CONTAS_T182,
            "o `admin` precisa saber quem fez a requisição: declare `usuario -> f`",
        ),
        (
            app(&format!("{padrao}\n\nrotas api \"/api\"\n    admin \"/x\" -> contas.e_admin\nend")),
            CONTAS_T182,
            "o `admin` é feito de páginas: declare-o em `rotas web`.",
        ),
        (
            caixa("    admin \"/a\" -> contas.e_admin\n    admin \"/b\" -> contas.e_admin"),
            CONTAS_T182,
            "o programa já tem o `admin` da linha 10: declare-o uma vez só.",
        ),
        (caixa("    admin \"/admin\" -> e_admin"), CONTAS_T182, "a função do `admin` fica num módulo, e não no principal"),
        (caixa("    admin \"/admin\" -> contas.sumida"), CONTAS_T182, "e o módulo 'contas' não a tem."),
        (
            caixa("    admin \"/admin\" -> contas.atual"),
            CONTAS_T182,
            "o `admin` pergunta a uma função quem pode entrar: `function atual(u: Usuario): boolean`",
        ),
        (app(padrao), sem_modelo, "o `admin` é feito dos modelos, e o programa não tem nenhum `modelo`."),
        (
            format!("{}\nmodelo Nota\n    texto: string\nend\n", app(padrao)),
            CONTAS_T182,
            "ponha o modelo 'Nota' num módulo do [modulos].",
        ),
        (caixa("    admin -> contas.e_admin"), CONTAS_T182, "(linha 10, coluna 11)"),
    ];
    for (i, (app, contas, esperado)) in casos.iter().enumerate() {
        let dir = temp_dir(&format!("t182-erro-{i}"));
        write_projeto(
            &dir,
            &[
                ("titan.toml", "[pacote]\nnome = \"x\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ncontas = \"src/contas.titan\"\n"),
                ("src/app.titan", app),
                ("src/contas.titan", contas),
            ],
        );
        let output = Command::new(titanc_bin()).arg("--emit-rust").arg("--manifesto").arg(&dir).output().expect("invoca titanc");
        assert_never_panics(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains(esperado), "caso {i}: esperava {esperado}: {stderr}");
        assert!(stderr.contains("(linha "), "caso {i}: sem a posição: {stderr}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// T182: a edição de um registro num `<form acao>`. O `selected` e o
/// `checked` com expressão valem na primeira vez, e depois de um envio que
/// falhou vale o que foi enviado, também na opção de valor dinâmico; numa
/// lista de caixas, o `{@erro}` depois do laço sai uma vez só. No formulário
/// GET, a query traz enums sem dados, o campo em branco vale como não ter
/// vindo, e o navegador desenha a mesma página que o servidor.
#[test]
fn t182_marcas_do_formulario_e_enum_na_query() {
    let dir = temp_dir("t182-marcas");
    let fonte = r#"import web

enum Forma
    Pix
    Cartao
end

record Opcao
    valor: string
    texto: string
    marcada: boolean
end

record Dados
    nome: string      tamanho 1..10
    forma: Forma
    grupo: string
    pago: boolean
    nivel: string
    ids: {integer}
end

record Filtro
    forma: Forma?
    pagina: integer?
    q: string?
end

componente Edita
    prop opcoes: {Opcao}
    prop pago: boolean
    visao "edita.html"
end

componente Lista
    prop opcoes: {Opcao}
    prop pagos: boolean
    prop resumo: string
    visao "lista.html"
end

function opcoes(qual: string): {Opcao}
    return {{valor = "1", texto = "Um", marcada = qual == "1"}, {valor = "2", texto = "Dois", marcada = qual == "2"}}
end

function nome_da_forma(f: Forma?): string
    if f ~= nil then
        match f with
            Pix then
                return "pix"
            Cartao then
                return "cartao"
        end
    end
    return "nada"
end

function edita(): Edita
    return {opcoes = opcoes("2"), pago = true}
end

function grava(d: Dados): web.Resposta
    return web.redireciona("/feito")
end

function lista(f: Filtro): Lista
    local pagina = "sem"
    if f.pagina ~= nil then
        pagina = "com"
    end
    local q = "sem"
    if f.q ~= nil then
        q = "com"
    end
    return {opcoes = opcoes("1"), pagos = f.forma ~= nil, resumo = nome_da_forma(f.forma) .. " " .. pagina .. " " .. q}
end

function so_forma(forma: Forma, outra: Forma?): string
    return nome_da_forma(forma) .. " " .. nome_da_forma(outra)
end

rotas web
    get "/" -> edita
    post "/g" -> grava
    get "/lista" -> lista como tela
end

rotas api
    get "/forma" -> so_forma
end
"#;
    std::fs::write(dir.join("site.titan"), fonte).expect("grava");
    std::fs::write(
        dir.join("edita.html"),
        "<form acao={rota(\"grava\")}><input name=\"nome\">\
         <select name=\"forma\"><option value=\"Pix\">Pix</option><option value=\"Cartao\" selected>Cartão</option></select>\
         <select name=\"grupo\"><option value=\"\">—</option>{#para o em opcoes}<option value={o.valor} selected={o.marcada}>{o.texto}</option>{/para}</select>\
         <input name=\"pago\" type=\"checkbox\" checked={pago}>\
         {#para o em opcoes}<input name=\"nivel\" type=\"radio\" value={o.valor} checked={o.marcada}>{/para}{@erro nivel}\
         {#para o em opcoes}<label><input name=\"ids\" type=\"checkbox\" value={o.valor} checked={o.marcada}>{o.texto}</label>{/para}{@erro ids}\
         </form>\n",
    )
    .expect("grava");
    std::fs::write(
        dir.join("lista.html"),
        "<p>{resumo}</p><form acao={rota(\"lista\")}>\
         <select name=\"forma\"><option value=\"\">todas</option>{#para o em opcoes}<option value={o.valor} selected={o.marcada}>{o.texto}</option>{/para}</select>\
         <input name=\"pagina\"><input name=\"q\"></form>\n",
    )
    .expect("grava");
    let output = Command::new(titanc_bin()).arg(dir.join("site.titan")).arg("--out").arg(&dir).output().expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning"), "{stderr}");

    let s = ServidorDeTeste::subir_com(&dir.join("site"), &[("TITAN_SEGREDO", "segredo de teste do t182 com mais de 32 caracteres")]);
    let e = s.endereco.as_str();
    let mut cookie = String::new();
    let abre = |cookie: &mut String| {
        let (status, cab, corpo) = http(e, "GET", "/", &[("cookie", cookie.as_str())], "");
        assert_eq!(status, 200, "{corpo}");
        if let Some(c) = cookie_da_sessao(&cab) {
            *cookie = valor_do_cookie(&c);
        }
        corpo
    };
    // O que está marcado, na ordem: `valor` das opções, caixas e botões.
    let marcados = |html: &str| -> Vec<String> {
        html.split('<')
            .filter(|t| t.contains(" selected") || t.contains(" checked"))
            .map(|t| t.split("value=\"").nth(1).and_then(|v| v.split('"').next()).unwrap_or("on").to_string())
            .collect()
    };
    let html = abre(&mut cookie);
    assert_eq!(marcados(&html), ["Cartao", "2", "on", "2", "2"], "{html}");
    for campo in ["nivel", "ids"] {
        assert_eq!(html.matches(&format!("id=\"titan-erro-{campo}\"")).count(), 1, "{html}");
    }
    // O envio que falha (o nome vazio) volta com o que foi enviado.
    let csrf = csrf_da_pagina(&html);
    let corpo = format!("_csrf={csrf}&_volta=%2F&nome=&forma=Pix&grupo=1&nivel=1&ids=1");
    let cab = [("cookie", cookie.as_str()), ("content-type", "application/x-www-form-urlencoded"), ("accept", "text/html")];
    let (status, cabecalhos, corpo) = http(e, "POST", "/g", &cab, &corpo);
    assert_eq!((status, location(&cabecalhos)), (303, Some("/")), "{corpo}");
    if let Some(c) = cookie_da_sessao(&cabecalhos) {
        cookie = valor_do_cookie(&c);
    }
    let html = abre(&mut cookie);
    assert_eq!(marcados(&html), ["Pix", "1", "1", "1"], "a caixa desmarcada fica desmarcada: {html}");
    assert_eq!(marcados(&abre(&mut cookie)), ["Cartao", "2", "on", "2", "2"], "o erro vale para uma página");

    // A query: o enum, o campo em branco e o valor que não é variante.
    let resumo = |query: &str| {
        let (status, _, corpo) = http(e, "GET", &format!("/lista{query}"), &[], "");
        assert_eq!(status, 200, "{corpo}");
        corpo.split("<p>").nth(1).and_then(|p| p.split("</p>").next()).expect("o resumo").to_string()
    };
    assert_eq!(resumo(""), "nada sem sem");
    // A string em branco é um valor; os outros tipos, não.
    assert_eq!(resumo("?forma=&pagina=&q="), "nada sem com");
    assert_eq!(resumo("?forma=Cartao&pagina=2&q=x"), "cartao com com");
    assert_eq!(http(e, "GET", "/forma?forma=Pix", &[], "").2, "\"pix nada\"");
    assert_eq!(http(e, "GET", "/forma?forma=Pix&outra=Cartao", &[], "").2, "\"pix cartao\"");
    for query in ["?forma=pix", "?forma=", ""] {
        let (status, _, corpo) = http(e, "GET", &format!("/forma{query}"), &[], "");
        assert!(status == 422 && corpo.contains("\"forma\""), "{query}: {status} {corpo}");
    }
    let (_, _, corpo) = http(e, "GET", "/forma?forma=pix", &[], "");
    assert!(corpo.contains("Forma (Pix ou Cartao)"), "{corpo}");

    // O OpenAPI diz os valores que o enum aceita na query.
    let (_, _, openapi) = http(e, "GET", "/openapi.json", &[], "");
    let openapi: String = openapi.split_whitespace().collect();
    assert!(openapi.contains("\"name\":\"forma\"") && openapi.contains("\"schema\":{\"type\":\"string\",\"enum\":[\"Pix\",\"Cartao\"]}") && !openapi.contains("schemas/Forma"), "{openapi}");

    // O navegador desenha o formulário GET igual ao servidor.
    let (_, _, pagina) = http(e, "GET", "/lista?forma=Pix", &[], "");
    let (_, _, envelope) = http(e, "GET", "/lista?forma=Pix", &[("accept", "application/vnd.titan.props+json")], "");
    assert!(pagina.contains("<option value=\"1\" selected>Um</option><option value=\"2\">Dois</option>"), "{pagina}");
    drop(s);
    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, envelope] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
            process.stdout.write(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/site/cliente/src/titan/tela.js"))
            .arg(&envelope)
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        let desenho = String::from_utf8_lossy(&js.stdout);
        assert!(pagina.contains(desenho.trim_end()), "navegador: {desenho}\nservidor: {pagina}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// A variável do `for` é uma cópia (ADR 0024): escrever num campo dela, em
/// qualquer profundidade, ou passar um pedaço dela a quem o muda não alcança
/// a lista. Antes da T182 isto gerava Rust que não compila.
#[test]
fn t182_escreve_atraves_da_variavel_do_for() {
    let dir = temp_dir("t182-laco");
    std::fs::write(
        dir.join("laco.titan"),
        r#"record Ponto
    x: integer
end

record Caixa
    canto: Ponto
    pontos: {Ponto}
end

function muda(p: Ponto)
    p.x = 9
end

function main(args: {string}): integer
    local caixas: {Caixa} = {{canto = {x = 1}, pontos = {{x = 2}}}}
    for c in caixas do
        c.canto.x = 5
        print(c.canto.x .. "")
    end
    for c in caixas do
        c.pontos[1].x = 6
        print(c.pontos[1].x .. "")
    end
    for c in caixas do
        muda(c.canto)
        print(c.canto.x .. "")
    end
    print(caixas[1].canto.x .. " " .. caixas[1].pontos[1].x)
    return 0
end
"#,
    )
    .expect("grava");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "ambos", "--node"])
        .arg(dir.join("laco.titan"))
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning"), "{stderr}");
    let rust = Command::new(dir.join("laco")).output().expect("executa");
    assert_eq!(String::from_utf8_lossy(&rust.stdout), "5\n6\n9\n1 2\n");
    confere_no_node::<&str>(&dir, "laco", &[], None, &rust);
    let _ = std::fs::remove_dir_all(&dir);
}

const TOML_T184: &str = "[pacote]\nnome = \"traduzida\"\nprincipal = \"src/app.titan\"\n\n[modulos]\navisos = \"src/avisos.titan\"\n\
                         telas = \"src/telas.titan\"\n";

const AVISOS_T184: &str = r#"import idioma

modelo Aviso
    tabela "t184_aviso"
    texto: string
end

function escreve(codigo: string)
    if idioma.usa(codigo) then
        Aviso.criar({texto = t("ola", {nome = "Ana"})})
    end
end

function pede(codigo: string): integer
    tarefa("escreve", codigo)
    return 1
end

function lista(): {Aviso}
    return Aviso.ordenar(id).todos()
end
"#;

const TELAS_T184: &str = r#"import formata
import idioma

componente Contador
    prop inicio: integer
    estado n: integer = inicio
    function soma()
        n = n + 1
    end
    visao "contador.html"
end

componente Pagina
    prop n: integer
    visao "pagina.html"
end

componente Painel
    prop nome: string
    prop itens: {integer}
    prop preco: decimal
    prop dia: data
    prop quando: data_hora
    visao "painel.html"
end

componente Etiqueta
    prop valor: decimal
    visao "etiqueta.html"
end
"#;

const APP_T184: &str = r#"import avisos
import idioma
import sessao
import telas
import tempo
import web

function instante(): data_hora
    local q? = tempo.data_hora_de_texto("2026-03-09T03:05:00Z")
    if q ~= nil then
        return q
    end
    return tempo.agora()
end

function painel(nome: string): telas.Painel
    return {
        nome = nome,
        itens = {0, 1, 2, 1234567},
        preco = -1234.5,
        dia = tempo.data(2026, 3, 9),
        quando = instante()
    }
end

function ilha(): telas.Pagina
    return {n = 7}
end

function ola(): string
    return t("ola", {nome = "Ana"})
end

function fixa(): string
    return "sem texto traduzido"
end

function lista(): string
    local s = idioma.atual() .. ":"
    for i in idioma.disponiveis() do
        s = s .. " " .. i
    end
    return s
end

function so_agora(codigo: string): string
    if idioma.usa(codigo) then
        return t("ola", {nome = "Ana"})
    end
    return "não tem " .. codigo
end

function chave_do_formulario(): string
    return sessao.token_csrf()
end

record Preco
    valor: decimal
end

function etiqueta(): telas.Etiqueta
    return {valor = 1149.9}
end

function etiqueta_nova(p: Preco): string
    return "gravou " .. p.valor
end

function troca(codigo: string): web.Resposta
    if idioma.troca(codigo) then
        return web.redireciona("/ola")
    end
    return web.status(404)
end

function sai(): string
    sessao.define("carrinho", "3")
    sessao.sai()
    return t("ola", {nome = "Ana"})
end

rotas web
    get "/painel/{nome}" -> painel como tela
    get "/ilha" -> ilha
    get "/ola" -> ola
    get "/fixa" -> fixa
    get "/lista" -> lista
    get "/agora/{codigo}" -> so_agora
    get "/token" -> chave_do_formulario
    post "/idioma/{codigo}" -> troca
    post "/sai" -> sai
    get "/etiqueta" -> etiqueta
    post "/etiqueta" -> etiqueta_nova
end

rotas api
    get "/api/avisos" -> avisos.lista
    post "/api/avisos/{codigo}" -> avisos.pede
end

tarefas
    escreve -> avisos.escreve
end
"#;

/// T184: o programa em dez idiomas. O `Accept-Language` escolhe (com o
/// `Vary`), a sessão guarda a troca e sobrevive ao `sai`, o `usa` vale numa
/// requisição e numa tarefa, o `<html lang>` acompanha, e o navegador
/// desenha a mesma página — os números, o dinheiro e as datas inclusive, em
/// cada um deles.
#[test]
fn t184_traducoes_e_idioma_da_requisicao() {
    let dir = temp_dir("t184-traducoes");
    write_projeto(
        &dir,
        &[
            ("titan.toml", &format!("{TOML_T184}\n[web]\nbancos = [\"sqlite\"]\n")),
            ("src/app.titan", APP_T184),
            ("src/avisos.titan", AVISOS_T184),
            ("src/telas.titan", TELAS_T184),
        ],
    );
    let grava = |caminho: &str, conteudo: &str| {
        let destino = dir.join(caminho);
        std::fs::create_dir_all(destino.parent().expect("pai")).expect("cria");
        std::fs::write(destino, conteudo).expect("grava");
    };
    grava("src/contador.html", "<button onclick={soma}>{t(\"painel.itens\", {n = n})}</button>\n");
    grava("src/etiqueta.html", "<form acao={rota(\"etiqueta_nova\")}><input name=\"valor\" value={valor}><button>ok</button></form>\n");
    grava("src/pagina.html", "<!doctype html>\n<html><head><title>x</title></head><body><Contador carregar=\"visivel\" inicio={n} /></body></html>\n");
    grava(
        "src/painel.html",
        "<h1>{t(\"ola\", {nome = nome})}</h1><p>{t(\"chaves\")}</p>\
         <ul>{#para n em itens}<li>{t(\"painel.itens\", {n = n})} {formata.inteiro(n)}</li>{/para}</ul>\
         <p>{formata.numero(preco, 3)} {formata.moeda(preco, \"BRL\")} {formata.moeda(preco, \"JPY\")} {formata.moeda(preco, \"USD\")}</p>\
         <p>{formata.data(dia)} {formata.data_hora(quando, \"America/Sao_Paulo\")} {formata.data_hora(quando, \"UTC\")}</p>\
         <p>{t(\"painel.dois\", {a = 1, b = 2})} {t(\"painel.so\", {a = preco})} {idioma.atual()}</p>\n",
    );
    grava(
        "traducoes/pt-BR.toml",
        "ola = \"Olá, {nome}! <b>\"\nchaves = \"{{x}} \\\"aspas\\\" \\\\ `${y}\"\n\n[painel]\n\
         itens = { zero = \"Nada\", um = \"Um item\", outros = \"{n} itens\" }\ndois = \"{a}{b}\"\nso = \"{a}\"\nsobra = \"ninguém usa\"\n"
            .replace("${y}", "$y")
            .as_str(),
    );
    let outros = [("en", "Hello"), ("en-GB", "Hiya"), ("es", "Hola"), ("es-AR", "Che"), ("es-MX", "Qué onda"), ("fr", "Bonjour"), ("de", "Hallo"), ("it", "Ciao"), ("pt-PT", "Viva")];
    for (idioma, ola) in outros {
        grava(
            &format!("traducoes/{idioma}.toml"),
            &format!(
                "ola = \"{ola}, {{nome}}! <b>\"\nchaves = \"{{{{x}}}}\"\n\n[painel]\nitens = {{ um = \"1 {idioma}\", outros = \"{{n}} {idioma}\" }}\n\
                 dois = \"{{b}}{{a}}\"\nso = \"{{a}}\"\nsobra = \"x\"\n"
            ),
        );
    }
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning"), "{stderr}");
    assert!(stderr.contains("aviso: nenhum `t(...)` usa estas chaves de 'traducoes/': painel.sobra."), "{stderr}");

    let banco = format!("sqlite:{}", dir.join("t184.db").display());
    let ambiente = [("TITAN_BANCO_URL", banco.as_str())];
    let aplicada = Command::new(dir.join("traduzida")).args(["migracao", "aplicar"]).envs(ambiente).output().expect("migra");
    assert!(aplicada.status.success(), "{}", String::from_utf8_lossy(&aplicada.stderr));
    let s = ServidorDeTeste::subir_com(&dir.join("traduzida"), &ambiente);
    let e = &s.endereco;

    // O idioma do navegador, e o `Vary` só de quem dependeu dele.
    let vary = |cab: &[(String, String)]| {
        cab.iter().filter(|(n, _)| n == "vary").map(|(_, v)| v.as_str()).collect::<Vec<_>>().join(", ")
    };
    for (aceita, esperado) in [
        ("", "Olá, Ana! <b>"),
        ("en-US,en;q=0.9,pt;q=0.5", "Hello, Ana! <b>"),
        ("ja, es-CL;q=0.8", "Hola, Ana! <b>"),
        ("ja", "Olá, Ana! <b>"),
        ("pt-AO", "Olá, Ana! <b>"),
        ("PT-pt", "Viva, Ana! <b>"),
    ] {
        let (st, cab, corpo) = http(e, "GET", "/ola", &[("accept-language", aceita)], "");
        assert_eq!((st, corpo.as_str()), (200, esperado), "{aceita}");
        assert!(vary(&cab).contains("accept-language"), "{cab:?}");
        assert!(cookie_da_sessao(&cab).is_none(), "{cab:?}");
    }
    let (_, cab, _) = http(e, "GET", "/fixa", &[("accept-language", "en")], "");
    assert!(!vary(&cab).contains("accept-language"), "{cab:?}");
    assert_eq!(
        http(e, "GET", "/lista", &[("accept-language", "de")], "").2,
        "de: pt-BR de en en-GB es es-AR es-MX fr it pt-PT"
    );
    assert_eq!(http(e, "GET", "/agora/fr", &[("accept-language", "de")], "").2, "Bonjour, Ana! <b>");
    assert_eq!(http(e, "GET", "/agora/ru", &[("accept-language", "de")], "").2, "não tem ru");

    // A troca fica na sessão, vale contra o cabeçalho e fica depois do `sai`.
    let (_, cab, token) = http(e, "GET", "/token", &[], "");
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let (st, cab, corpo) = http(e, "POST", "/idioma/es-mx", &[("cookie", &cookie), ("x-titan-csrf", &token)], "");
    assert_eq!((st, cabecalho(&cab, "location")), (303, Some("/ola")), "{corpo}");
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    let com = [("cookie", cookie.as_str()), ("accept-language", "de"), ("x-titan-csrf", token.as_str())];
    let (_, cab, corpo) = http(e, "GET", "/ola", &com, "");
    assert_eq!(corpo, "Qué onda, Ana! <b>");
    assert!(!vary(&cab).contains("accept-language"), "{cab:?}");
    assert_eq!(http(e, "POST", "/idioma/ru", &com, "").0, 404);
    let (st, cab, corpo) = http(e, "POST", "/sai", &com, "");
    assert_eq!((st, corpo.as_str()), (200, "Qué onda, Ana! <b>"));
    let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
    assert_eq!(http(e, "GET", "/ola", &[("cookie", &cookie), ("accept-language", "de")], "").2, "Qué onda, Ana! <b>");

    // O número com casas de um formulário segue o idioma: a vírgula no `value`
    // e no que se digita, ou o ponto, e aí `1,500` não vira um e meio.
    for (idioma, valor, marca, digitado, esperado) in [
        ("pt-BR", "1149,9", false, "1.500,25", Some("gravou 1500.25")),
        ("pt-BR", "1149,9", false, "1149.90", Some("gravou 1149.90")),
        ("de", "1149,9", false, "0,5", Some("gravou 0.5")),
        ("en", "1149.9", true, "1500.25", Some("gravou 1500.25")),
        ("en", "1149.9", true, "1,500", None),
        ("es-MX", "1149.9", true, "1,500", None),
    ] {
        let (_, cab, pagina) = http(e, "GET", "/etiqueta", &[("accept-language", idioma)], "");
        let campo = format!("name=\"valor\" value=\"{valor}\" type=\"text\" inputmode=\"decimal\" required>");
        assert!(pagina.contains(&campo) && pagina.contains("data-titan-ponto") == marca, "{idioma}: {pagina}");
        let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
        let com = [("cookie", cookie.as_str()), ("accept-language", idioma), ("content-type", "application/x-www-form-urlencoded")];
        let envio = format!("_csrf={}&_volta=%2Fetiqueta&valor={digitado}", csrf_da_pagina(&pagina));
        let (st, _, corpo) = http(e, "POST", "/etiqueta", &com, &envio);
        match esperado {
            Some(texto) => assert_eq!((st, corpo.as_str()), (200, texto), "{idioma} {digitado}"),
            None => assert_eq!(st, 303, "{idioma} {digitado}: {corpo}"),
        }
    }

    // A tarefa começa no pt-BR, e o `usa` dela não passa para a seguinte.
    for codigo in ["it", "pt-BR", "fr"] {
        let (st, _, corpo) = http(e, "POST", &format!("/api/avisos/{codigo}"), &[("accept-language", "de")], "");
        assert_eq!(st, 200, "{corpo}");
    }
    let inicio = std::time::Instant::now();
    let textos = loop {
        let (_, _, corpo) = http(e, "GET", "/api/avisos", &[], "");
        if corpo.matches("\"id\"").count() == 3 {
            break corpo;
        }
        assert!(inicio.elapsed() < std::time::Duration::from_secs(20), "{corpo}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    for ola in ["Ciao, Ana!", "Olá, Ana!", "Bonjour, Ana!"] {
        assert!(textos.contains(ola), "{textos}");
    }

    // A página com ilha diz o idioma ao navegador.
    let (_, _, pagina) = http(e, "GET", "/ilha", &[("accept-language", "en")], "");
    assert!(pagina.contains("<meta name=\"titan-idioma\" content=\"en\">") && pagina.contains(">7 en</button>"), "{pagina}");

    // A tela, em cada idioma: o servidor e o navegador, letra por letra.
    const PROPS: &str = "application/vnd.titan.props+json";
    let mut telas = Vec::new();
    for idioma in std::iter::once("pt-BR").chain(outros.iter().map(|(i, _)| *i)) {
        let (st, _, pagina) = http(e, "GET", "/painel/Z%C3%A9", &[("accept-language", idioma)], "");
        assert!(st == 200 && pagina.contains(&format!("<html lang=\"{idioma}\">")), "{pagina}");
        let (_, _, envelope) = http(e, "GET", "/painel/Z%C3%A9", &[("accept-language", idioma), ("accept", PROPS)], "");
        assert!(envelope.contains(&format!("\"idioma\":\"{idioma}\"")), "{envelope}");
        let corpo = pagina.split_once("<body>").expect("body").1.split_once("</body>").expect("fim").0.to_string();
        telas.push((idioma, envelope, corpo));
    }
    drop(s);
    let da = |idioma: &str| &telas.iter().find(|(i, ..)| *i == idioma).expect("idioma").2;
    let pt = da("pt-BR");
    for trecho in [
        "<h1>Olá, Zé! &lt;b&gt;</h1><p>{x} &quot;aspas&quot; \\ `$y</p>",
        "<li>Nada 0</li><li>Um item 1</li><li>2 itens 2</li><li>1234567 itens 1.234.567</li>",
        "-1.234,500 -R$\u{a0}1.234,50",
        "09/03/2026 09/03/2026 00:05 09/03/2026 03:05",
        "<p>12 -1234.5 pt-BR</p>",
    ] {
        assert!(pt.contains(trecho), "{trecho}\n{pt}");
    }
    assert!(da("en").contains("0 en 0</li><li>1 en 1</li><li>2 en 2</li><li>1234567 en 1,234,567"), "{}", da("en"));
    assert!(da("en").contains("<p>21 -1234.5 en</p>"), "{}", da("en"));
    if node_disponivel() {
        let script = "import { pathToFileURL } from 'node:url';\n\
            const [tela, ...envelopes] = process.argv.slice(1);\n\
            const { abrir } = await import(pathToFileURL(tela));\n\
            const saida = [];\n\
            for (const envelope of envelopes) {\n\
              const { Instancia, props } = await abrir(JSON.parse(envelope), pathToFileURL(tela).href);\n\
              saida.push(Instancia.titan_titan_visao(Instancia.titan_novo(props), ''));\n\
            }\n\
            process.stdout.write(saida.join('\\0'));\n";
        let js = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(dir.join("build/traduzida/cliente/src/titan/tela.js"))
            .args(telas.iter().map(|(_, e, _)| e))
            .output()
            .expect("executa node");
        assert!(js.status.success(), "{}", String::from_utf8_lossy(&js.stderr));
        let saida = String::from_utf8_lossy(&js.stdout).into_owned();
        for ((idioma, _, servidor), navegador) in telas.iter().zip(saida.split('\0')) {
            assert_eq!(servidor.trim_end(), navegador.trim_end(), "{idioma}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// T184: sem servidor, o programa fala pt-BR; e a pasta `traducoes/` fica ao
/// lado do arquivo único.
#[test]
fn t184_arquivo_unico_em_pt_br() {
    let dir = temp_dir("t184-unico");
    std::fs::create_dir_all(dir.join("traducoes")).expect("cria");
    std::fs::write(dir.join("traducoes/pt-BR.toml"), "ola = \"Olá, {nome}: {n}\"\n").expect("grava");
    std::fs::write(dir.join("traducoes/en.toml"), "ola = \"Hello, {nome}: {n}\"\n").expect("grava");
    std::fs::write(
        dir.join("saudacao.titan"),
        "import formata\n\nfunction main(args: {string}): integer\n    print(t(\"ola\", {nome = \"Ana\", n = 2}))\n    \
         print(formata.moeda(1234.5, \"EUR\"))\n    return 0\nend\n",
    )
    .expect("grava");
    let output = Command::new(titanc_bin()).arg(dir.join("saudacao.titan")).arg("--out").arg(&dir).output().expect("titanc");
    assert_never_panics(&output);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let out = Command::new(dir.join("saudacao")).output().expect("roda");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Olá, Ana: 2\n€\u{a0}1.234,50\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T184: o que não compila, cada um com o lugar.
#[test]
fn t184_erros_de_compilacao() {
    let base = "ola = \"Olá, {nome}\"\n\n[carrinho]\nitens = { um = \"Um\", outros = \"{n}\" }\n";
    let en = "ola = \"Hello, {nome}\"\n\n[carrinho]\nitens = { um = \"One\", outros = \"{n}\" }\n";
    let corpo = |c: &str| format!("function main(args: {{string}}): integer\n    {c}\n    return 0\nend\n");
    /// O fonte, os arquivos de `traducoes/` e um trecho do erro.
    type Caso<'a> = (String, Vec<(&'a str, &'a str)>, &'a str);
    let casos: Vec<Caso> = vec![
        (corpo("print(t(\"ola\"))"), vec![], "(linha 2, coluna 11): `t(\"ola\")` mostra uma mensagem traduzida, e o programa não tem nenhuma"),
        (corpo("print(t(\"ols\", {nome = \"x\"}))"), vec![("pt-BR", base)], "a chave 'ols' não está em 'traducoes/pt-BR.toml'. Quis dizer 'ola'?"),
        (corpo("print(t(\"itens\", {n = 1}))"), vec![("pt-BR", base)], "Quis dizer 'carrinho.itens'?"),
        (corpo("print(t(\"ola\"))"), vec![("pt-BR", base)], "a mensagem 'ola' pede 'nome': `t(\"ola\", {nome = ...})`."),
        (corpo("print(t(\"ola\", {nome = \"x\", n = 2}))"), vec![("pt-BR", base)], "a mensagem 'ola' não usa `{n}`."),
        (corpo("print(t(\"carrinho.itens\", {n = 1.5}))"), vec![("pt-BR", base)], "o 'n' de 'carrinho.itens' escolhe a forma do plural, e precisa ser integer, não float."),
        (corpo("print(t(\"ola\", {nome = true}))"), vec![("pt-BR", base)], "o valor 'nome' de `t` precisa ser string, integer, float, decimal, data ou data_hora, não boolean."),
        (corpo("print(t(\"ola\", {\"x\"}))"), vec![("pt-BR", base)], "cada valor de `t` tem um nome"),
        (corpo("print(t(\"ola\", {nome = \"x\", nome = \"y\"}))"), vec![("pt-BR", base)], "o valor 'nome' está duas vezes"),
        (corpo("local c = \"ola\"\n    print(t(c, {nome = \"x\"}))"), vec![("pt-BR", base)], "o primeiro argumento de `t` é a chave da mensagem, entre aspas"),
        (corpo("print(\"x\")"), vec![("pt-BR", base), ("en", "ola = \"Hi, {nome}\"\n")], "en.toml': faltam 1 chave"),
        (corpo("print(\"x\")"), vec![("en", en)], "pt-BR.toml': falta este arquivo"),
        (
            format!("local OI: string = t(\"ola\", {{nome = \"x\"}})\n\n{}", corpo("print(OI)")),
            vec![("pt-BR", base)],
            "`t(\"ola\")` depende do idioma da requisição, e o valor inicial de uma variável de módulo é calculado uma vez",
        ),
        (
            format!("import formata\n\nlocal UM: string = formata.inteiro(1)\n\n{}", corpo("print(UM)")),
            vec![],
            "`formata.inteiro` depende do idioma da requisição",
        ),
        (
            format!("import formata\n\n{}", corpo("print(formata.inteiro(1))")),
            vec![("pt-BR", "a = \"b\"\n"), ("ja", "a = \"c\"\n")],
            "(linha 1, coluna 1): a capability 'formata' não sabe como se escreve em 'ja'",
        ),
    ];
    for (i, (fonte, traducoes, esperado)) in casos.iter().enumerate() {
        let dir = temp_dir(&format!("t184-erro-{i}"));
        std::fs::create_dir_all(dir.join("traducoes")).expect("cria");
        for (idioma, conteudo) in traducoes {
            std::fs::write(dir.join(format!("traducoes/{idioma}.toml")), conteudo).expect("grava");
        }
        std::fs::write(dir.join("p.titan"), fonte).expect("grava");
        let output = Command::new(titanc_bin())
            .arg("--emit-rust")
            .arg(dir.join("p.titan"))
            .arg("--out")
            .arg(&dir)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains(esperado), "{i}: {esperado}\n{stderr}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// O relógio da máquina volta (o WSL acerta a hora sozinho) entre o build de
/// dois programas com o mesmo nome, no diretório compartilhado: o segundo é
/// ele mesmo, e não o binário do primeiro.
#[test]
fn relogio_que_volta_nao_troca_o_binario() {
    // O mesmo instante em todos: com um depois do outro, a dependência ficaria
    // mais nova que o programa, e o cargo compilaria de novo por isso.
    fn no_futuro(dir: &Path, quando: std::time::SystemTime) {
        for e in std::fs::read_dir(dir).expect("lê").map(|e| e.expect("entrada")) {
            if e.path().is_dir() {
                no_futuro(&e.path(), quando);
            } else {
                let f = std::fs::File::options().write(true).open(e.path()).expect("abre");
                f.set_modified(quando).expect("horário");
            }
        }
    }
    let dir = temp_dir("relogio");
    let alvo = dir.join("alvo");
    for (pasta, texto) in [("a", "primeiro"), ("b", "segundo")] {
        let dela = dir.join(pasta);
        std::fs::create_dir_all(&dela).expect("cria");
        let fonte = format!("function main(args: {{string}}): integer\n    print(\"{texto}\")\n    return 0\nend\n");
        let arquivo = write_source(&dela, "mesmo.titan", &fonte);
        let output = Command::new(titanc_bin())
            .arg(&arquivo)
            .arg("--out")
            .arg(&dela)
            .env("TITAN_TARGET_DIR", &alvo)
            .output()
            .expect("invoca titanc");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let roda = Command::new(dela.join("mesmo")).output().expect("roda");
        assert_eq!(String::from_utf8_lossy(&roda.stdout), format!("{texto}\n"));
        no_futuro(&alvo, std::time::SystemTime::now() + std::time::Duration::from_secs(3600));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[path = "../../titan-oidc/tests/apoio/provedor_falso.rs"]
#[allow(dead_code)]
mod provedor_falso;

const TOML_T185: &str = "[pacote]\nnome = \"entrada\"\nprincipal = \"src/app.titan\"\n\n[web]\nbancos = [\"sqlite\"]\n\n\
                         [web.oidc.loja]\ncliente = \"site\"\n";

/// Como um programa liga a pessoa do provedor ao usuário dele: pelo provedor
/// e pelo assunto, e nunca só pelo e-mail.
const APP_T185: &str = r#"import json
import oidc
import sessao
import web

modelo Pessoa
    tabela "t185_pessoa"
    nome: string
    email: string?
end

modelo Acesso
    tabela "t185_acesso"
    provedor: string  tamanho 1..40
    assunto: string   tamanho 1..255
    pessoa: Pessoa
end

record Dados
    grupos: {string}
end

function vai(): web.Resposta
    sessao.define("destino", "/?de=volta")
    return oidc.inicia("loja", rota("volta"))
end

local function da_identidade(i: oidc.Identidade): Pessoa
    local a? = Acesso.onde(provedor == i.provedor and assunto == i.assunto).com(pessoa).primeiro()
    if a ~= nil then
        return a.pessoa
    end
    local nome = "sem nome"
    local dele? = i.nome
    if dele ~= nil then
        nome = dele
    end
    local p = Pessoa.criar({nome = nome, email = i.email})
    Acesso.criar({provedor = i.provedor, assunto = i.assunto, pessoa_id = p.id})
    return p
end

function volta(req: web.Requisicao): web.Resposta
    local i? = oidc.conclui(req)
    if i ~= nil then
        local d = json.decodifica(i.dados) as Dados
        local p = da_identidade(i)
        sessao.entra(p.id, 1, false)
        sessao.avisa("Olá, " .. p.nome .. " de " .. d.grupos[1] .. ".")
        local destino? = sessao.le("destino")
        if destino ~= nil then
            return web.redireciona(destino)
        end
    else
        sessao.avisa("Não deu para entrar.")
    end
    return web.redireciona("/")
end

function inicio(): string
    local quem = "ninguém"
    local id? = sessao.usuario()
    if id ~= nil then
        quem = "pessoa " .. id .. " de " .. Pessoa.contar()
    end
    local a? = sessao.aviso()
    if a ~= nil then
        return quem .. ": " .. a
    end
    return quem
end

rotas web
    get "/" -> inicio
    get "/entrar" -> vai
    -- Um GET que grava: quem o protege é o `state` da tentativa, na sessão.
    get "/entrar/volta" -> volta permite escrita
end
"#;

/// T185: um programa que entra pelo provedor. A pessoa é criada na primeira
/// vez e é a mesma na segunda; quem desiste não entra; e a configuração
/// errada não deixa o servidor subir.
#[test]
fn t185_entra_pelo_provedor() {
    let dir = temp_dir("t185-oidc");
    write_projeto(&dir, &[("titan.toml", TOML_T185), ("src/app.titan", APP_T185)]);
    std::fs::create_dir_all(dir.join("migracoes")).expect("cria migracoes/");
    std::fs::write(dir.join("migracoes/0001_inicial.toml"), migracao_inicial(&dir)).expect("grava a migração");
    let output = Command::new(titanc_bin())
        .args(["--alvo", "rust", "--manifesto"])
        .arg(&dir)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("invoca titanc");
    assert_never_panics(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !stderr.contains("warning"), "{stderr}");

    let provedor = provedor_falso::ProvedorFalso::sobe();
    let banco = format!("sqlite:{}", dir.join("t185.db").display());
    let segredo = provedor.estado().segredo.clone().expect("segredo");
    let ambiente = [
        ("TITAN_BANCO_URL", banco.as_str()),
        ("TITAN_OIDC_LOJA_EMISSOR", provedor.emissor.as_str()),
        ("TITAN_OIDC_LOJA_SEGREDO", segredo.as_str()),
    ];
    let binario = dir.join("entrada");
    let aplicada = Command::new(&binario).args(["migracao", "aplicar"]).envs(ambiente).output().expect("migra");
    assert!(aplicada.status.success(), "{}", String::from_utf8_lossy(&aplicada.stderr));
    let erro = nao_sobe(&binario, &ambiente[..1]);
    assert!(erro.contains("falta o `emissor` do provedor 'loja'") && erro.contains("TITAN_OIDC_LOJA_EMISSOR"), "{erro}");
    let erro = nao_sobe(&binario, &[ambiente[0], ("TITAN_OIDC_LOJA_EMISSOR", "http://conta.exemplo.com")]);
    assert!(erro.contains("não usa HTTPS"), "{erro}");

    let s = ServidorDeTeste::subir_com(&binario, &ambiente);
    let e = &s.endereco;
    let vai = |cookie: &str| {
        let (st, cab, corpo) = http(e, "GET", "/entrar", &[("cookie", cookie)], "");
        assert_eq!(st, 303, "{corpo}");
        let endereco = cabecalho(&cab, "location").expect("location").to_string();
        // A volta é a deste servidor, na porta em que ele subiu.
        assert!(endereco.contains(&format!("redirect_uri=http%3A%2F%2F{}%2Fentrar%2Fvolta&", e.replace(':', "%3A"))), "{endereco}");
        (endereco, valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie")))
    };
    let segue = |caminho: &str, cookie: &str| {
        let (st, cab, corpo) = http(e, "GET", caminho, &[("cookie", cookie)], "");
        assert_eq!(st, 303, "{corpo}");
        let cookie = valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie"));
        let destino = cabecalho(&cab, "location").expect("location").to_string();
        let (_, cab, corpo) = http(e, "GET", &destino, &[("cookie", &cookie)], "");
        (destino, corpo, valor_do_cookie(&cookie_da_sessao(&cab).expect("cookie")))
    };
    let caminho = |volta: &str| volta[volta.find("/entrar/volta").expect("volta")..].to_string();

    let (endereco, cookie) = vai("");
    let (destino, corpo, _) = segue(&caminho(&provedor.entra(&endereco)), &cookie);
    assert_eq!((destino.as_str(), corpo.as_str()), ("/?de=volta", "pessoa 1 de 1: Olá, Ana de vendas."));
    // Em outro navegador, a mesma pessoa; e outra, com o mesmo e-mail.
    let (endereco, cookie) = vai("");
    assert_eq!(segue(&caminho(&provedor.entra(&endereco)), &cookie).1, "pessoa 1 de 1: Olá, Ana de vendas.");
    provedor.estado().ajuste = Box::new(|d| d["sub"] = "pessoa-2".into());
    let (endereco, cookie) = vai("");
    assert_eq!(segue(&caminho(&provedor.entra(&endereco)), &cookie).1, "pessoa 2 de 2: Olá, Ana de vendas.");
    // Desistiu; e a volta sem a ida.
    let (endereco, cookie) = vai("");
    let volta = caminho(&provedor.entra(&endereco)).replace("code=", "error=access_denied&x=");
    assert_eq!(segue(&volta, &cookie).1, "ninguém: Não deu para entrar.");
    assert_eq!(segue(&volta, "").1, "ninguém: Não deu para entrar.");
    // O token de outro cliente: erro, e ninguém entra.
    provedor.estado().ajuste = Box::new(|d| d["aud"] = "outro".into());
    let (endereco, cookie) = vai("");
    let (st, cab, corpo) = http(e, "GET", &caminho(&provedor.entra(&endereco)), &[("cookie", &cookie)], "");
    assert!(st == 500 && cookie_da_sessao(&cab).is_none() && !corpo.contains("cliente"), "{corpo}");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T185: o provedor que não está no titan.toml, e o `oidc` no navegador.
#[test]
fn t185_erros_de_compilacao() {
    let toml = |oidc: &str| format!("[pacote]\nnome = \"p\"\nprincipal = \"src/app.titan\"\n{oidc}");
    let fonte = "import oidc\nimport web\n\nfunction vai(): web.Resposta\n    return oidc.inicia(\"loja\", \"/volta\")\nend\n\nrotas web\n    get \"/\" -> vai\nend\n";
    let tela = "import oidc\nimport web\n\ncomponente Entrar\n    prop x: string\n    function vai()\n        local r = oidc.inicia(\"loja\", x)\n    end\n    visao \"entrar.html\"\nend\n\nfunction inicio(): Entrar\n    return {x = \"/\"}\nend\n\nrotas web\n    get \"/\" -> inicio como tela\nend\n";
    for (i, (oidc, fonte, esperado)) in [
        ("", fonte, "erro de tipo (linha 1, coluna 1): a capability 'oidc' precisa de um provedor"),
        ("[web.oidc.empresa]\n[web.oidc.google]\n", fonte, "erro de tipo (linha 5, coluna 24): o provedor 'loja' não está no titan.toml ([web.oidc.loja]); os declarados são: 'empresa', 'google'."),
        ("[web.oidc.loja]\nsegredo = \"x\"\n", fonte, "ponha-o na variável de ambiente TITAN_OIDC_LOJA_SEGREDO"),
        ("[web.oidc.loja]\n", tela, "a função 'vai' é assíncrona e falível, e usa a sessão: um componente só calcula e desenha"),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = temp_dir(&format!("t185-erro-{i}"));
        write_projeto(&dir, &[("titan.toml", &toml(oidc)), ("src/app.titan", fonte), ("src/entrar.html", "<button onclick={vai}>x</button>")]);
        let output = Command::new(titanc_bin())
            .args(["--emit-rust", "--manifesto"])
            .arg(&dir)
            .arg("--out")
            .arg(&dir)
            .output()
            .expect("invoca titanc");
        assert_never_panics(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains(esperado), "{i}: {stderr}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// T186: um composto opcional que é parâmetro, estreitado por `~= nil` e
/// mudado (passado a uma função, um campo escrito), no ramo e na condição
/// com `and`. O Rust gerado compila sem avisos, e a escrita não se perde.
#[test]
fn t186_opcional_composto_estreitado_e_mudado() {
    let dir = temp_dir("t186-opcional");
    let fonte = r#"record P
    nome: string
    n: integer
end

local function maior(p: P): boolean
    return p.n > 1
end

local function soma(p: P): integer
    p.n = p.n + 1
    return p.n
end

function no_ramo(p: P?): integer
    if p ~= nil then
        return soma(p)
    end
    return 0
end

function no_ramo_sem_retorno(p: P?): integer
    local r = 0
    if p ~= nil then
        r = soma(p)
    end
    return r
end

function na_condicao(p: P?): string
    if p ~= nil and maior(p) then
        return p.nome
    end
    return "não"
end

function na_condicao_e_no_ramo(p: P?): integer
    if p ~= nil and maior(p) then
        return soma(p)
    end
    return 0
end

function local_na_condicao(p: P): string
    local q: P? = {nome = p.nome, n = p.n}
    if q ~= nil and maior(q) then
        return q.nome
    end
    return "não"
end

function campo(p: P?): integer
    if p ~= nil then
        p.n = 10
        return p.n
    end
    return 0
end

function so_le(p: P?): string
    if p ~= nil then
        return p.nome
    end
    return ""
end

function no_laco(p: P?): integer
    local r = 0
    for i: integer = 1, 2 do
        if p ~= nil then
            r = r + soma(p)
        end
    end
    return r
end

function palavra(ref: string?, mod: P?): string
    if mod ~= nil and maior(mod) then
        mod.nome = "m"
        if ref ~= nil then
            return ref .. mod.nome
        end
    end
    return "-"
end

function escrita_fica(): string
    local q: P? = {nome = "q", n = 1}
    if q ~= nil then
        q.n = 41
    end
    if q ~= nil and soma(q) == 42 then
        return "fica " .. q.n
    end
    return "perdeu"
end

function sombra(p: P?): integer
    if p == nil then
        local p: P? = {nome = "outro", n = 7}
        if p ~= nil then
            return soma(p)
        end
    end
    return 0
end

function main(args: {string}): integer
    local a: P = {nome = "a", n = 5}
    print(no_ramo(a) .. " " .. no_ramo_sem_retorno(a) .. " " .. na_condicao(a) .. " " .. na_condicao_e_no_ramo(a))
    print(campo(a) .. " " .. so_le(a) .. " " .. no_laco(a) .. " " .. no_ramo(nil))
    print(local_na_condicao(a))
    print(palavra("r", a) .. " " .. palavra(nil, a) .. " " .. escrita_fica() .. " " .. sombra(nil) .. " " .. sombra(a))
    print(a.nome .. a.n)
    return 0
end
"#;
    let caminho = write_source(&dir, "opcional.titan", fonte);
    let output = Command::new(titanc_bin()).arg("--out").arg(&dir).arg(&caminho).output().expect("invoca titanc");
    assert_never_panics(&output);
    let erros = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && !erros.contains("warning"), "{erros}");
    let saida = Command::new(dir.join("opcional")).output().expect("roda");
    assert_eq!(
        String::from_utf8_lossy(&saida.stdout),
        "6 6 a 6\n10 a 13 0\na\nrm - fica 42 8 0\na5\n",
        "{}",
        String::from_utf8_lossy(&saida.stderr)
    );
}
