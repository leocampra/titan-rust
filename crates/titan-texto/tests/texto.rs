//! Testes de integração do Texto Runtime (PRD.md, T53).

#[test]
fn byte_le_o_byte_no_indice_1_based() {
    assert_eq!(titan_texto::byte("abc", 1), b'a' as i64);
    assert_eq!(titan_texto::byte("abc", 3), b'c' as i64);
}

#[test]
fn byte_indice_fora_da_faixa_devolve_erro_em_portugues() {
    let erro = titan_texto::byte_checked("abc", 0).expect_err("índice 0 deveria falhar");
    assert!(erro.contains('0'), "erro: {erro}");

    let erro = titan_texto::byte_checked("abc", -1).expect_err("índice negativo deveria falhar");
    assert!(erro.contains("-1"), "erro: {erro}");

    let erro = titan_texto::byte_checked("abc", 4).expect_err("índice além do fim deveria falhar");
    assert!(erro.contains('4'), "erro: {erro}");
}

#[test]
fn sub_fatia_com_i_e_j_inclusivos() {
    assert_eq!(titan_texto::sub("hello world", 1, 5), "hello");
    assert_eq!(titan_texto::sub("hello world", 7, 11), "world");
    assert_eq!(titan_texto::sub("hello world", 1, 11), "hello world");
}

#[test]
fn sub_j_alem_do_fim_trunca_no_fim_da_string() {
    assert_eq!(titan_texto::sub("abc", 1, 99), "abc");
}

#[test]
fn sub_j_menor_que_i_devolve_string_vazia() {
    assert_eq!(titan_texto::sub("abc", 3, 1), "");
}

#[test]
fn sub_indice_invalido_devolve_erro_em_portugues() {
    let erro = titan_texto::sub_checked("abc", 0, 2).expect_err("índice 0 deveria falhar");
    assert!(erro.contains('0'), "erro: {erro}");

    let erro = titan_texto::sub_checked("abc", 5, 6)
        .expect_err("índice inicial fora da faixa deveria falhar");
    assert!(erro.contains('5'), "erro: {erro}");
}

#[test]
fn para_inteiro_converte_string_valida() {
    assert_eq!(titan_texto::para_inteiro("42"), 42);
    assert_eq!(titan_texto::para_inteiro("-7"), -7);
}

#[test]
fn para_inteiro_string_invalida_devolve_erro_em_portugues() {
    let erro = titan_texto::para_inteiro_checked("abc").expect_err("'abc' não é inteiro");
    assert!(erro.contains("abc"), "erro: {erro}");

    let erro = titan_texto::para_inteiro_checked("").expect_err("string vazia não é inteiro");
    assert!(!erro.is_empty());
}

#[test]
fn de_inteiro_converte_para_string() {
    assert_eq!(titan_texto::de_inteiro(42), "42");
    assert_eq!(titan_texto::de_inteiro(-7), "-7");
    assert_eq!(titan_texto::de_inteiro(0), "0");
}

#[test]
fn tamanho_conta_bytes_como_o_operador_length() {
    assert_eq!(titan_texto::tamanho("abc"), 3);
    assert_eq!(titan_texto::tamanho(""), 0);
    // "á" em UTF-8 são 2 bytes — a limitação documentada: bytes, não
    // caracteres.
    assert_eq!(titan_texto::tamanho("á"), 2);
}

/// T173: os mesmos casos de `titan-cliente/test/texto.test.js`.
#[test]
fn minusculas_maiusculas_e_apara() {
    assert_eq!(titan_texto::minusculas("  Ana@Exemplo.COM "), "  ana@exemplo.com ");
    assert_eq!(titan_texto::minusculas("ΟΔΟΣ"), "οδος");
    assert_eq!(titan_texto::minusculas("ÁÉÎÕÜÇ"), "áéîõüç");
    assert_eq!(titan_texto::maiusculas("straße"), "STRASSE");
    assert_eq!(titan_texto::maiusculas("ação"), "AÇÃO");
    assert_eq!(titan_texto::apara("\u{a0}\t ana \n\u{2003}"), "ana");
    assert_eq!(titan_texto::apara("   "), "");
    assert_eq!(titan_texto::apara("a b"), "a b");
}

#[test]
fn contem_comeca_e_termina() {
    assert!(titan_texto::contem("padaria da esquina", "da esq"));
    assert!(titan_texto::contem("abc", ""));
    assert!(!titan_texto::contem("abc", "B"));
    assert!(titan_texto::comeca_com("abc", "ab") && !titan_texto::comeca_com("abc", "bc"));
    assert!(titan_texto::termina_com("abc", "bc") && !titan_texto::termina_com("abc", "ab"));
}

#[test]
fn troca_divide_e_junta() {
    assert_eq!(titan_texto::troca("a.b.c", ".", ", "), "a, b, c");
    assert_eq!(titan_texto::troca("aaa", "aa", "b"), "ba");
    assert_eq!(titan_texto::troca("abc", "", "x"), "abc");
    assert_eq!(titan_texto::troca("a", "a", "$&"), "$&");
    assert_eq!(titan_texto::divide("a,,b,", ","), ["a", "", "b", ""]);
    assert_eq!(titan_texto::divide("", ","), [""]);
    assert!(titan_texto::divide_checked("abc", "").unwrap_err().contains("separador"));
    assert_eq!(titan_texto::junta(&["a".to_string(), String::new(), "b".to_string()], ", "), "a, , b");
    assert_eq!(titan_texto::junta(&[], ","), "");
}

#[test]
fn sem_acentos_tira_so_os_acentos() {
    assert_eq!(titan_texto::sem_acentos("São João, AÇÚCAR e pingüim"), "Sao Joao, ACUCAR e pinguim");
    assert_eq!(titan_texto::sem_acentos("Sa\u{303}o"), "Sao");
    assert_eq!(titan_texto::sem_acentos("Łódź Århus ıİ"), "Lodz Arhus iI");
    assert_eq!(titan_texto::sem_acentos("ß 日本 😀 Ω"), "ß 日本 😀 Ω");
}

/// O navegador usa a mesma tabela: cada linha daqui está no `texto.js`.
#[test]
fn a_tabela_e_a_do_javascript() {
    let raiz = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let rust = std::fs::read_to_string(format!("{raiz}/titan-texto/src/lib.rs")).expect("lê o lib.rs");
    let js = std::fs::read_to_string(format!("{raiz}/titan-cliente/js/texto.js")).expect("lê o texto.js");
    let linhas = |fonte: &str, abre: &str, fecha: &str| -> Vec<String> {
        fonte
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix(abre)?.strip_suffix(fecha))
            .map(|l| l.replace(['\'', '"'], ""))
            .collect()
    };
    let daqui = linhas(&rust, "('", "\"),");
    assert_eq!(daqui.len(), 38);
    assert_eq!(daqui, linhas(&js, "[\"", "\"],"));
}
