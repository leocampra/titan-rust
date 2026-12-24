//! O idioma da requisição (T184): a capability `idioma`, e o que o `t(...)`
//! e o `formata` perguntam.
//!
//! Os idiomas são os dos arquivos de `traducoes/`, e o primeiro é o pt-BR.
//! O de uma requisição é, nesta ordem:
//!
//! 1. o que o programa disse com `idioma.usa(...)`, só para ela;
//! 2. o que a pessoa escolheu, guardado na sessão pelo `idioma.troca(...)`;
//! 3. o `Accept-Language` do navegador, entre os que o programa tem;
//! 4. o pt-BR.
//!
//! A resposta que dependeu do `Accept-Language` diz isso no `Vary`, para um
//! cache não entregar a página de um idioma a quem pediu outro.

use std::cell::RefCell;
use std::sync::OnceLock;

/// A chave da escolha na sessão. Com `_`, para não ser a de um programa.
pub(crate) const NA_SESSAO: &str = "_idioma";

/// Do `Accept-Language`, só o começo: um navegador manda poucos.
const MAXIMO_DO_CABECALHO: usize = 1000;

static DISPONIVEIS: OnceLock<&'static [&'static str]> = OnceLock::new();

/// O programa diz os idiomas dele, ao subir.
pub fn define_disponiveis(idiomas: &'static [&'static str]) {
    let _ = DISPONIVEIS.set(idiomas);
}

fn lista() -> &'static [&'static str] {
    DISPONIVEIS.get().copied().filter(|l| !l.is_empty()).unwrap_or(&["pt-BR"])
}

#[derive(Default)]
struct Pedido {
    aceita: String,
    atual: Option<&'static str>,
    pelo_cabecalho: bool,
}

tokio::task_local! {
    static PEDIDO: RefCell<Pedido>;
}

/// Roda a requisição com o `Accept-Language` dela. O segundo valor diz se a
/// resposta dependeu dele.
pub(crate) async fn escopo<F: Future>(aceita: Option<&str>, futuro: F) -> (F::Output, bool) {
    let aceita = aceita.unwrap_or("").chars().take(MAXIMO_DO_CABECALHO).collect();
    PEDIDO
        .scope(RefCell::new(Pedido { aceita, ..Pedido::default() }), async move {
            let saida = futuro.await;
            (saida, PEDIDO.with(|p| p.borrow().pelo_cabecalho))
        })
        .await
}

/// Uma tarefa (T178) não tem requisição: começa no pt-BR, e o
/// `idioma.usa(...)` vale até o fim dela.
pub async fn na_tarefa<F: Future>(futuro: F) -> F::Output {
    PEDIDO.scope(RefCell::new(Pedido { atual: Some(lista()[0]), ..Pedido::default() }), futuro).await
}

/// Um dos idiomas do programa, sem ligar para as maiúsculas.
fn acha(codigo: &str) -> Option<&'static str> {
    lista().iter().copied().find(|i| i.eq_ignore_ascii_case(codigo.trim()))
}

fn lingua(codigo: &str) -> &str {
    codigo.split('-').next().unwrap_or(codigo)
}

/// O melhor idioma do programa para um `Accept-Language`: o pedido, ou outro
/// da mesma língua (`pt-PT` serve o `pt-BR`), na ordem do `q`.
fn negocia(aceita: &str, idiomas: &[&'static str]) -> &'static str {
    let mut pedidos: Vec<(&str, f32)> = aceita
        .split(',')
        .filter_map(|p| {
            let mut partes = p.split(';');
            let codigo = partes.next()?.trim();
            let q = partes
                .find_map(|x| x.trim().strip_prefix("q=").map(|q| q.trim().parse::<f32>().unwrap_or(0.0)))
                .unwrap_or(1.0);
            (!codigo.is_empty() && q > 0.0).then_some((codigo, q))
        })
        .collect();
    // Estável: com o mesmo `q`, vale a ordem em que vieram.
    pedidos.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (codigo, _) in pedidos {
        if codigo == "*" {
            return idiomas[0];
        }
        let exato = idiomas.iter().find(|i| i.eq_ignore_ascii_case(codigo));
        let da_lingua = || idiomas.iter().find(|i| i.eq_ignore_ascii_case(lingua(codigo)));
        let irmao = || idiomas.iter().find(|i| lingua(i).eq_ignore_ascii_case(lingua(codigo)));
        if let Some(i) = exato.or_else(da_lingua).or_else(irmao) {
            return i;
        }
    }
    idiomas[0]
}

/// O idioma de agora, para o `t(...)` e o `formata`; fora de uma requisição,
/// o pt-BR.
pub fn atual() -> &'static str {
    let idiomas = lista();
    if idiomas.len() == 1 {
        return idiomas[0];
    }
    let ja = PEDIDO.try_with(|p| p.borrow().atual).ok();
    match ja {
        None => idiomas[0],
        Some(Some(i)) => i,
        Some(None) => {
            let da_sessao = crate::sessao::idioma().and_then(|i| acha(&i));
            PEDIDO.with(|p| {
                let mut p = p.borrow_mut();
                let i = da_sessao.unwrap_or_else(|| {
                    p.pelo_cabecalho = true;
                    negocia(&p.aceita, idiomas)
                });
                p.atual = Some(i);
                i
            })
        }
    }
}

/// Neste idioma, as casas de um número vêm depois da vírgula (o `decimal` do
/// `titan_tempo::idioma`).
pub(crate) fn virgula() -> bool {
    let i = atual();
    i != "es-MX" && lingua(i) != "en"
}

/// O programa tem mais de um idioma: o navegador precisa saber qual é.
pub(crate) fn do_navegador() -> Option<&'static str> {
    (lista().len() > 1).then(atual)
}

/// `idioma.disponiveis()`: os idiomas do programa, o pt-BR primeiro.
pub fn disponiveis() -> Vec<String> {
    lista().iter().map(|i| i.to_string()).collect()
}

/// `idioma.usa(codigo)`: só até o fim desta requisição, ou desta tarefa.
/// `false` se o programa não tem o idioma.
pub fn usa(codigo: &str) -> bool {
    let Some(i) = acha(codigo) else {
        return false;
    };
    PEDIDO.try_with(|p| p.borrow_mut().atual = Some(i)).is_ok()
}

/// `idioma.troca(codigo)`: a escolha da pessoa, que fica na sessão. `false`
/// se o programa não tem o idioma.
pub fn troca(codigo: &str) -> bool {
    let Some(i) = acha(codigo) else {
        return false;
    };
    crate::sessao::define(NA_SESSAO, i);
    usa(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_accept_language_entre_os_do_programa() {
        let tem: &[&'static str] = &["pt-BR", "en", "es-MX"];
        for (aceita, esperado) in [
            ("", "pt-BR"),
            ("en", "en"),
            ("EN-us,en;q=0.9", "en"),
            ("pt-PT", "pt-BR"),
            ("es", "es-MX"),
            ("fr, de;q=0.8", "pt-BR"),
            ("fr, es-AR;q=0.8, en;q=0.9", "en"),
            ("pt;q=0, en;q=0.1", "en"),
            ("*, en;q=0.5", "pt-BR"),
            ("en;q=abc, es;q=0.2", "es-MX"),
            (";;,,;q=", "pt-BR"),
        ] {
            assert_eq!(negocia(aceita, tem), esperado, "{aceita}");
        }
        // O da língua, sem região, antes do de outra região.
        assert_eq!(negocia("en-US", &["pt-BR", "en-GB", "en"]), "en");
        assert_eq!(negocia("en-US", &["pt-BR", "en-GB"]), "en-GB");
    }
}
