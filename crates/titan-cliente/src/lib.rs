//! O runtime JavaScript do Titan (T120).
//!
//! O código de verdade está em `js/`, em ECMAScript puro, testado com
//! `node --test` (`test/`). Este crate só o carrega como texto, para o
//! `titanc` gravar os arquivos ao lado dos módulos ES que gera (T123), sem
//! depender de caminho no disco nem de `npm`.
//!
//! A semântica é a do `titan-runtime` (mesmos nomes, mesmas mensagens). As
//! diferenças que o JavaScript impõe (integer só até ±(2^53 − 1), por
//! exemplo) param o programa com mensagem em vez de mudar o resultado.

/// O núcleo: `print`, aritmética de integer, indexação, `Map`, clone, `value`
/// e o ponto de entrada.
pub const NUCLEO: &str = include_str!("../js/nucleo.js");

/// As regras de validação (T118), as mesmas do `titan_runtime::validacao`.
pub const VALIDACAO: &str = include_str!("../js/validacao.js");

/// Capability `texto` (T123), sobre os bytes UTF-8, como o `titan-texto`.
pub const TEXTO: &str = include_str!("../js/texto.js");

/// Capability `io` (T123): só no Node (usa `node:fs`).
pub const IO: &str = include_str!("../js/io.js");

/// Capability `tempo` (T123), a das funções com efeito.
pub const TEMPO: &str = include_str!("../js/tempo.js");

/// Capability `json` (T123): o espelho do `titan-json` (mesmo texto na
/// codificação, mesma mensagem no erro).
pub const JSON: &str = include_str!("../js/json.js");

/// O cliente dos componentes (T138): `montar`, os eventos `data-t-*` e o
/// morph do DOM. Só roda no navegador (ou num DOM de teste).
pub const COMPONENTE: &str = include_str!("../js/componente.js");

/// O runtime das telas (T139): monta a tela por cima da página do servidor
/// e navega entre as telas sem recarregar. Só no navegador.
pub const TELA: &str = include_str!("../js/tela.js");

/// `json.codifica` (T142: separado do `json.js`, que o importa).
pub const CODIFICA: &str = include_str!("../js/codifica.js");

/// As props de telas e ilhas no navegador (T142): o JSON já lido vira os
/// valores do Titan, sem o porte do `serde_json`.
pub const PROPS: &str = include_str!("../js/props.js");

/// O runtime das ilhas (T140): o elemento `titan-ilha`, que monta o
/// componente no gatilho de `carregar`. Só no navegador.
pub const ILHA: &str = include_str!("../js/ilha.js");

/// O tipo `decimal` (T146): ponto fixo exato, a mesma aritmética do
/// `titan_runtime::decimal`, e a capability `decimal`.
pub const DECIMAL: &str = include_str!("../js/decimal.js");

/// Os tipos `data` e `data_hora` (T147): o calendário do
/// `titan_runtime::datas`, conta por conta, sem `Date`.
pub const DATAS: &str = include_str!("../js/datas.js");

/// O formulário no navegador (T164): o decodificador do envio (o mesmo do
/// servidor) e o aprimoramento progressivo do `<form acao>`.
pub const FORMULARIO: &str = include_str!("../js/formulario.js");

/// O botão de ver a senha e o medidor de força (T195), que o `formulario.js`
/// usa.
pub const SENHA: &str = include_str!("../js/senha.js");

/// O arquivo de um formulário (T175): o tipo pelos bytes, como o servidor.
pub const ARQUIVO: &str = include_str!("../js/arquivo.js");

/// A capability `formata` (T184), com a tabela do `titan_tempo::idioma`.
pub const FORMATA: &str = include_str!("../js/formata.js");

/// Os arquivos do runtime, pelo nome com que o código gerado os importa.
/// Todos são gravados; o navegador só baixa os que um módulo importa.
pub const ARQUIVOS: &[(&str, &str)] = &[
    ("nucleo.js", NUCLEO),
    ("formata.js", FORMATA),
    ("validacao.js", VALIDACAO),
    ("texto.js", TEXTO),
    ("io.js", IO),
    ("tempo.js", TEMPO),
    ("json.js", JSON),
    ("componente.js", COMPONENTE),
    ("tela.js", TELA),
    ("ilha.js", ILHA),
    ("props.js", PROPS),
    ("codifica.js", CODIFICA),
    ("decimal.js", DECIMAL),
    ("datas.js", DATAS),
    ("formulario.js", FORMULARIO),
    ("senha.js", SENHA),
    ("arquivo.js", ARQUIVO),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    #[test]
    fn arquivos_sao_modulos_es_que_exportam() {
        for (nome, texto) in ARQUIVOS {
            assert!(texto.contains("export "), "{nome} não exporta nada");
            assert!(!texto.contains("require("), "{nome} usa CommonJS");
        }
        assert!(VALIDACAO.contains("from \"./nucleo.js\""));
    }

    /// Os testes do JavaScript rodam junto do `cargo test`, para a
    /// regressão por crate não esquecê-los. Sem `node` no PATH o teste avisa
    /// e passa: o `node` é exigido só de quem mexe no runtime JS.
    #[test]
    fn testes_do_node_passam() {
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
        let saida = match Command::new("node").arg("--test").current_dir(raiz).output() {
            Ok(saida) => saida,
            Err(erro) => {
                eprintln!("aviso: `node` não encontrado ({erro}); testes JS não rodaram.");
                return;
            }
        };
        assert!(
            saida.status.success(),
            "node --test falhou:\n{}\n{}",
            String::from_utf8_lossy(&saida.stdout),
            String::from_utf8_lossy(&saida.stderr)
        );
    }
}
