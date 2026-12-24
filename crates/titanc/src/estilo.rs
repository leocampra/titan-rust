//! O CSS com escopo dos componentes (Titan Web, T141).
//!
//! `estilo "lista.css"` num componente: cada elemento do template dele
//! ganha a classe do componente (`t-` mais um hash curto do módulo e do
//! nome, estável entre builds), e cada seletor do CSS passa a exigi-la em
//! **todos** os seus compostos, como no Svelte. `.lista li:hover` vira
//! `.lista.t-x li.t-x:hover`, então o estilo não vaza para outro componente,
//! nem para os filhos que este desenha com outro componente.
//!
//! O resto é do lightningcss: o aninhamento (`&`) é achatado, as regras
//! ganham os prefixos dos navegadores-alvo e tudo sai minificado. `@media`,
//! `@layer` e `@container` ficam, com os seletores de dentro reescritos.
//!
//! Um composto com `&` já está no escopo de quem o contém e não ganha a
//! classe de novo. O pseudoelemento fica depois dela
//! (`p.t-x::before`).

use lightningcss::rules::CssRule;
use lightningcss::selector::{Combinator, Component, Selector};
use lightningcss::stylesheet::{MinifyOptions, ParserOptions, PrinterOptions, StyleSheet};
use lightningcss::targets::{Browsers, Targets};
use lightningcss::visitor::{Visit, VisitTypes, Visitor};

use crate::ast::Loc;

/// A classe de escopo de um componente: `t-` e 7 caracteres de base 36 do
/// FNV-1a de `modulo.Nome`. Curta, estável e sem depender da ordem dos
/// componentes no programa.
pub fn classe_do_componente(modulo: &str, nome: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in modulo.bytes().chain(std::iter::once(b'.')).chain(nome.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let mut s = String::new();
    for _ in 0..7 {
        let d = (h % 36) as u32;
        s.push(char::from_digit(d, 36).expect("dígito de base 36"));
        h /= 36;
    }
    format!("t-{s}")
}

/// Os navegadores-alvo: os de 2022 para cá. Antes do aninhamento nativo,
/// então o `&` sai achatado em todos.
fn alvos() -> Targets {
    Targets::from(Browsers {
        chrome: Some(100 << 16),
        edge: Some(100 << 16),
        firefox: Some(100 << 16),
        safari: Some(15 << 16),
        ios_saf: Some(15 << 16),
        ..Browsers::default()
    })
}

/// O CSS de um componente com o escopo de `classe`, pronto para servir.
/// No erro, a posição no `.css` (linha e coluna a partir de 1) e a
/// mensagem.
pub fn escopa(css: &str, classe: &str) -> Result<String, (Loc, String)> {
    let mut folha = StyleSheet::parse(css, ParserOptions::default()).map_err(|e| {
        let loc = e.loc.map_or(Loc { line: 1, col: 1 }, |l| Loc {
            line: l.line as usize + 1,
            col: (l.column as usize).max(1),
        });
        (loc, format!("CSS inválido: {}.", e.kind))
    })?;
    let mut escopo = Escopo { classe: classe.to_string() };
    let Ok(()) = folha.visit(&mut escopo);
    let targets = alvos();
    folha
        .minify(MinifyOptions { targets, ..MinifyOptions::default() })
        .map_err(|e| (Loc { line: 1, col: 1 }, format!("CSS inválido: {}.", e.kind)))?;
    folha
        .to_css(PrinterOptions { minify: true, targets, ..PrinterOptions::default() })
        .map(|saida| saida.code)
        .map_err(|e| (Loc { line: 1, col: 1 }, format!("CSS inválido: {}.", e.kind)))
}

struct Escopo {
    classe: String,
}

impl<'i> Visitor<'i> for Escopo {
    type Error = std::convert::Infallible;

    fn visit_types(&self) -> VisitTypes {
        lightningcss::visit_types!(RULES)
    }

    fn visit_rule(&mut self, regra: &mut CssRule<'i>) -> Result<(), Self::Error> {
        if let CssRule::Style(estilo) = regra {
            for seletor in estilo.selectors.0.iter_mut() {
                *seletor = com_escopo(seletor, &self.classe);
            }
        }
        regra.visit_children(self)
    }
}

/// O seletor com a classe no fim de cada composto (antes do
/// pseudoelemento), menos nos que têm `&`.
///
/// O `Selector` guarda os compostos da direita para a esquerda, mas cada
/// composto na ordem em que foi escrito: corta nos combinadores e inverte só
/// os compostos, para remontar na ordem de leitura.
fn com_escopo<'i>(seletor: &Selector<'i>, classe: &str) -> Selector<'i> {
    let mut compostos: Vec<(Option<Combinator>, Vec<Component<'i>>)> = vec![(None, Vec::new())];
    for c in seletor.iter_raw_match_order() {
        match c {
            // O combinador fica entre este composto e o da esquerda.
            Component::Combinator(comb) => compostos.push((Some(*comb), Vec::new())),
            _ => compostos.last_mut().expect("um composto").1.push(c.clone()),
        }
    }
    // `compostos[i].0` é o combinador entre o composto `i` e o da direita
    // (`i - 1`). Da esquerda para a direita: cada composto, a classe e esse
    // combinador.
    let mut saida: Vec<Component<'i>> = Vec::new();
    let n = compostos.len();
    for i in (0..n).rev() {
        let partes = &compostos[i].1;
        saida.extend(partes.iter().cloned());
        let escopado = partes.iter().any(|c| matches!(c, Component::Nesting))
            // `p::before` é o composto `p`, um combinador próprio e o
            // pseudoelemento: a classe vai em `p`, e o pseudoelemento segue
            // sem ela.
            || (i + 1 < n
                && matches!(compostos[i + 1].0, Some(Combinator::PseudoElement | Combinator::SlotAssignment | Combinator::Part)));
        if !escopado {
            saida.push(Component::Class(classe.to_string().into()));
        }
        if i > 0
            && let Some(comb) = compostos[i].0
        {
            saida.push(Component::Combinator(comb));
        }
    }
    Selector::from(saida)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escopado(css: &str) -> String {
        escopa(css, "t-x").unwrap_or_else(|(loc, m)| panic!("{}:{}: {m}", loc.line, loc.col))
    }

    #[test]
    fn t141_cada_composto_exige_a_classe() {
        assert_eq!(escopado(".a { color: red }"), ".a.t-x{color:red}");
        assert_eq!(escopado(".a .b > p { margin: 0 }"), ".a.t-x .b.t-x>p.t-x{margin:0}");
        assert_eq!(escopado("li + li, h1 ~ p { gap: 0 }"), "li.t-x+li.t-x,h1.t-x~p.t-x{gap:0}");
        assert_eq!(escopado("* { margin: 0 }"), ".t-x{margin:0}");
        assert_eq!(escopado("p::before { content: \"x\" }"), "p.t-x:before{content:\"x\"}");
        assert_eq!(escopado("a:hover::after { content: \"\" }"), "a:hover.t-x:after{content:\"\"}");
        assert_eq!(escopado(":is(.c, .d):hover, :not(p) { gap: 0 }"), ":is(.c,.d):hover.t-x,:not(p).t-x{gap:0}");
    }

    #[test]
    fn t141_aninhamento_media_layer_container_e_prefixos() {
        assert_eq!(
            escopado(".lista { display: flex; & li { color: blue } &:hover { opacity: .5 } }"),
            ".lista.t-x{display:flex}.lista.t-x li.t-x{color:#00f}.lista.t-x:hover{opacity:.5}"
        );
        assert_eq!(
            escopado("@media (min-width: 600px) { .x { margin: 0 } } @layer base { p { color: red } }"),
            "@media (min-width:600px){.x.t-x{margin:0}}@layer base{p.t-x{color:red}}"
        );
        assert_eq!(escopado("@container (width > 400px) { .y { gap: 1rem } }"), "@container (width>400px){.y.t-x{gap:1rem}}");
        assert_eq!(escopado(".s { user-select: none }"), ".s.t-x{-webkit-user-select:none;user-select:none}");
    }

    #[test]
    fn t141_erro_com_posicao() {
        let (loc, msg) = escopa(".a { color: red }\n.b { }\n}", "t-x").expect_err("CSS inválido");
        assert_eq!((loc.line, msg.starts_with("CSS inválido:")), (3, true), "{msg}");
    }

    #[test]
    fn t141_a_classe_e_estavel_e_distingue_modulo_e_nome() {
        let a = classe_do_componente("ui", "Botao");
        assert_eq!(a, classe_do_componente("ui", "Botao"));
        assert_ne!(a, classe_do_componente("telas", "Botao"));
        assert_ne!(a, classe_do_componente("ui", "Lista"));
        assert!(a.starts_with("t-") && a.len() == 9, "{a}");
    }
}
