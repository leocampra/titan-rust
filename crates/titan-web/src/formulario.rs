//! O `<form acao>` dos templates no servidor (T163).
//!
//! O compilador confere os campos contra o record da rota e calcula, de
//! cada um, os atributos que saem do tipo e das regras (`type`,
//! `required`, `minlength`...): isso chega aqui pronto, como texto. O que
//! depende da requisição fica aqui: o token CSRF, o `_volta` e, depois de
//! um envio que falhou (o PRG da T162), as mensagens e o que foi enviado.
//!
//! Os erros e os valores só aparecem no formulário que os causou: o de
//! `action` igual à do envio que falhou.

use titan_runtime::html::escapa;

use crate::sessao;

/// Os tipos de `<input>` cujo valor não volta depois de um envio que falhou:
/// a senha (nunca volta ao HTML), o arquivo (o navegador não deixa), e os
/// que têm valor fixo do autor.
const SEM_VOLTA: &[&str] = &["password", "file", "hidden", "checkbox", "radio", "submit", "button", "reset", "image"];

/// O envio anterior que falhou foi deste formulário.
fn falhou(acao: &str) -> bool {
    sessao::na_requisicao() && sessao::acao_anterior().as_deref() == Some(acao)
}

fn oculto(nome: &str, valor: &str) -> String {
    format!("<input type=\"hidden\" name=\"{nome}\" value=\"{}\">", escapa(valor))
}

/// O fim da tag `<form>` e os campos ocultos: `method` (o HTML só tem GET e
/// POST), e numa alteração o `_metodo` (PUT, PATCH, DELETE), o `_csrf` e o
/// `_volta` (esta página, para o PRG). `registro` (`modulo:Record`, T164)
/// diz ao `formulario.js` qual record decodifica e valida o envio no
/// navegador; vazio, o formulário vai sempre pelo envio comum. Com `envio`
/// (T175), o record tem arquivo, e o formulário vai em
/// `multipart/form-data`. O `_metodo` é o primeiro campo: é onde o
/// `sobrepoe_metodo` o procura num envio.
pub fn abre(metodo: &str, registro: &str, envio: bool) -> String {
    if metodo == "GET" {
        return " method=\"get\">".to_string();
    }
    let mut s = String::from(" method=\"post\"");
    if envio {
        s.push_str(" enctype=\"multipart/form-data\"");
    }
    if !registro.is_empty() {
        s.push_str(&format!(" data-titan-form=\"{}\"", escapa(registro)));
        // O `formulario.js` lê os números como o servidor: só com o ponto, se
        // é assim no idioma da página.
        if !crate::idioma::virgula() {
            s.push_str(" data-titan-ponto");
        }
    }
    s.push('>');
    if matches!(metodo, "PUT" | "PATCH" | "DELETE") {
        s.push_str(&oculto("_metodo", metodo));
    }
    s.push_str(&oculto("_csrf", &sessao::token_csrf()));
    s.push_str(&oculto("_volta", &sessao::caminho_atual()));
    s
}

/// Os atributos de um campo: os que o compilador calculou (`estatico`) e,
/// depois de um envio deste formulário que falhou, o `aria-invalid` do
/// campo com erro e o que foi enviado (`value` ou `checked`). `escritos`
/// são os atributos que o autor escreveu, separados por espaço: o que ele
/// escreveu fica.
pub fn campo(acao: &str, campo: &str, estatico: &str, tipo: &str, escritos: &str, valor_literal: &str) -> String {
    let mut s = estatico.to_string();
    if !falhou(acao) {
        return s;
    }
    let escreveu = |a: &str| escritos.split(' ').any(|e| e == a);
    if sessao::erro(campo).is_some() && !escreveu("aria-invalid") {
        s.push_str(&format!(" aria-invalid=\"true\" aria-describedby=\"titan-erro-{campo}\""));
    }
    match tipo {
        "checkbox" | "radio" => {
            if !escreveu("checked") && sessao::enviados(campo).iter().any(|v| v == valor_literal) {
                s.push_str(" checked");
            }
        }
        "textarea" | "select" => {}
        t if SEM_VOLTA.contains(&t) => {}
        _ => {
            if !escreveu("value")
                && let Some(v) = sessao::enviado(campo)
            {
                s.push_str(&format!(" value=\"{}\"", escapa(&v)));
            }
        }
    }
    s
}

/// O `value` que o autor escreveu, ou o que foi enviado, depois de um envio
/// deste formulário que falhou (menos a senha e os de valor fixo). O número com
/// casas (`decimal`) sai como a pessoa o digita: `149,90`.
pub fn valor(acao: &str, campo: &str, autor: &str, tipo: &str) -> String {
    let escrito = || {
        let digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        match autor.split_once('.') {
            Some((i, casas)) if tipo == "decimal" && digitos(i.trim_start_matches('-')) && digitos(casas) && crate::idioma::virgula() => {
                format!("{i},{casas}")
            }
            _ => autor.to_string(),
        }
    };
    if SEM_VOLTA.contains(&tipo) || !falhou(acao) {
        return escrito();
    }
    sessao::enviado(campo).unwrap_or_else(escrito)
}

/// `{@erro campo}`: a mensagem do campo no envio deste formulário que
/// falhou, num `<span>` que o `aria-describedby` do campo aponta. Sem erro
/// o `<span>` vem vazio (T164): é onde o `formulario.js` escreve a mensagem
/// do navegador, e a região viva já existe quando ela chega. `escopo` é a
/// classe do CSS do componente (T141), vazia sem `estilo`.
pub fn erro(acao: &str, campo: &str, escopo: &str) -> String {
    let mensagem = if falhou(acao) { sessao::erro(campo).unwrap_or_default() } else { String::new() };
    let classe = if escopo.is_empty() { String::from("titan-erro") } else { format!("titan-erro {escopo}") };
    format!(
        "<span class=\"{classe}\" id=\"titan-erro-{}\" role=\"alert\">{}</span>",
        escapa(campo),
        escapa(&mensagem)
    )
}

/// O `<textarea>` volta com o que foi enviado em vez do texto do autor.
pub fn reenvia(acao: &str, campo: &str) -> bool {
    falhou(acao) && sessao::enviado(campo).is_some()
}

/// O que foi enviado no campo (para o `<textarea>`).
pub fn enviado(acao: &str, campo: &str) -> String {
    if falhou(acao) { sessao::enviado(campo).unwrap_or_default() } else { String::new() }
}

/// ` selected` numa `<option>` ou ` checked` numa caixa (`atributo`): o que
/// o autor disse (`autor`) ou, depois de um envio deste formulário que
/// falhou, se o valor foi enviado. Num formulário de edição, a opção que a
/// pessoa trocou volta trocada, e não a que está gravada (T182).
pub fn marca(acao: &str, campo: &str, valor: &str, autor: bool, atributo: &str) -> String {
    let marcado = if falhou(acao) { sessao::enviados(campo).iter().any(|v| v == valor) } else { autor };
    if marcado { format!(" {atributo}") } else { String::new() }
}
