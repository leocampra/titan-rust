//! Os nomes que os geradores (T190) tiram do nome do modelo: o módulo, a
//! rota e a tabela saem do plural em português.

/// `NotaFiscal` → `notas_fiscais`; `ItemDePedido` → `itens_de_pedido`. O que
/// a regra errar se diz com `--modulo`.
pub fn plural(snake: &str) -> String {
    let palavras: Vec<&str> = snake.split('_').collect();
    // Depois de "de", o nome não muda: itens de pedido.
    let ate = palavras.iter().position(|p| matches!(*p, "de" | "da" | "do" | "das" | "dos")).unwrap_or(palavras.len());
    let postas: Vec<String> =
        palavras.iter().enumerate().map(|(i, p)| if i < ate { palavra(p) } else { (*p).to_string() }).collect();
    postas.join("_")
}

fn palavra(p: &str) -> String {
    const IRREGULARES: &[(&str, &str)] = &[
        ("mao", "maos"),
        ("irmao", "irmaos"),
        ("cidadao", "cidadaos"),
        ("orgao", "orgaos"),
        ("pao", "paes"),
        ("cao", "caes"),
        ("capitao", "capitaes"),
        ("mes", "meses"),
        ("pais", "paises"),
        ("gas", "gases"),
        ("mal", "males"),
        ("email", "emails"),
        ("consul", "consules"),
    ];
    if let Some((_, plural)) = IRREGULARES.iter().find(|(s, _)| *s == p) {
        return (*plural).to_string();
    }
    for (fim, novo) in [("ao", "oes"), ("il", "is"), ("al", "ais"), ("el", "eis"), ("ol", "ois"), ("ul", "uis"), ("m", "ns")] {
        if let Some(raiz) = p.strip_suffix(fim).filter(|r| !r.is_empty()) {
            return format!("{raiz}{novo}");
        }
    }
    match p.chars().last() {
        Some('r' | 'z') => format!("{p}es"),
        // Ônibus, lápis, tórax.
        Some('s' | 'x') => p.to_string(),
        _ => format!("{p}s"),
    }
}

/// `notas_fiscais` → `NotasFiscais`.
pub fn camelo(snake: &str) -> String {
    snake
        .split('_')
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|a| a.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

/// O nome de um modelo ou componente: `Gasto`, `NotaFiscal`.
pub fn confere_tipo(nome: &str) -> Result<(), String> {
    let bom = nome.starts_with(|c: char| c.is_ascii_uppercase()) && nome.chars().all(|c| c.is_ascii_alphanumeric());
    if bom {
        return Ok(());
    }
    Err(format!("'{nome}' não serve de nome: comece por maiúscula, só com letras sem acento e dígitos, como Gasto ou NotaFiscal."))
}

/// O nome é uma palavra da linguagem ou um módulo dela (`sessao`, `email`)?
pub fn reservado(nome: &str) -> bool {
    titanc::lexer::KEYWORDS.iter().any(|(p, _)| *p == nome)
        || titanc::capabilities::available_module_names().contains(&nome)
        || nome == "teste"
}

/// O nome de um módulo do programa.
pub fn confere_modulo(nome: &str) -> Result<(), String> {
    confere_nome(nome)?;
    if reservado(nome) {
        return Err(format!("'{nome}' já é um nome da linguagem: escolha outro para o módulo, com `--modulo`."));
    }
    Ok(())
}

/// O nome de um módulo, campo ou ação: `gastos`, `nota_fiscal`.
pub fn confere_nome(nome: &str) -> Result<(), String> {
    let bom = nome.starts_with(|c: char| c.is_ascii_lowercase())
        && nome.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !nome.starts_with("titan_");
    if bom && titanc::lexer::KEYWORDS.iter().any(|(p, _)| *p == nome) {
        return Err(format!("'{nome}' é uma palavra da linguagem: escolha outro nome."));
    }
    if bom {
        return Ok(());
    }
    Err(format!("'{nome}' não serve de nome: use minúsculas sem acento, dígitos e '_', começando por letra."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_plurais() {
        for (s, p) in [
            ("gasto", "gastos"),
            ("categoria", "categorias"),
            ("avaliacao", "avaliacoes"),
            ("cartao", "cartoes"),
            ("animal", "animais"),
            ("papel", "papeis"),
            ("email", "emails"),
            ("perfil", "perfis"),
            ("item", "itens"),
            ("cor", "cores"),
            ("mes", "meses"),
            ("onibus", "onibus"),
            ("post", "posts"),
            ("nota_fiscal", "notas_fiscais"),
            ("item_de_pedido", "itens_de_pedido"),
        ] {
            assert_eq!(plural(s), p);
        }
    }

    #[test]
    fn os_nomes_que_servem() {
        assert!(confere_tipo("NotaFiscal").is_ok() && confere_nome("nota_fiscal2").is_ok());
        for ruim in ["gasto", "Ação", "Nota_Fiscal", ""] {
            assert!(confere_tipo(ruim).is_err(), "{ruim}");
        }
        assert!(confere_modulo("gastos").is_ok() && confere_modulo("sessao").is_err() && confere_modulo("teste").is_err());
        for ruim in ["Gasto", "ação", "1a", "titan_x", "end", ""] {
            assert!(confere_nome(ruim).is_err(), "{ruim}");
        }
    }
}
