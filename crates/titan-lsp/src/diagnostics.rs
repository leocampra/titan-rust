//! Os problemas da análise como `Diagnostic` do LSP (PRD.md, T48; por
//! arquivo do projeto desde a T191).

use titanc::editor::Problema;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Range};

use crate::position::loc_to_position;
use crate::texto::e_de_nome;

/// O problema, sublinhado até o fim do nome em que está. A `Loc` só diz onde
/// ele começa.
pub fn diagnostico(texto: &str, problema: &Problema) -> Diagnostic {
    // Severidades diferentes: sublinhar em vermelho o que compila diria o
    // contrário (T76).
    let severidade = if problema.aviso { DiagnosticSeverity::WARNING } else { DiagnosticSeverity::ERROR };
    let linha = texto.split('\n').nth(problema.loc.line.saturating_sub(1)).unwrap_or("");
    let nome = linha.chars().skip(problema.loc.col.saturating_sub(1)).take_while(|c| e_de_nome(*c)).count();
    let fim = titanc::ast::Loc { line: problema.loc.line, col: problema.loc.col + nome.max(1) };
    Diagnostic {
        range: Range { start: loc_to_position(texto, &problema.loc), end: loc_to_position(texto, &fim) },
        severity: Some(severidade),
        source: Some("titanc".to_string()),
        message: problema.mensagem.clone(),
        ..Diagnostic::default()
    }
}
