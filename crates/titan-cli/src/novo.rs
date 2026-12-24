//! `titan novo <nome>` (T132): o esqueleto de um projeto web.

use std::path::Path;

const APP: &str = r#"-- O módulo principal: as rotas do servidor. Um programa com `rotas` não
-- declara `main` — o servidor gerado é o ponto de entrada.
import saudacoes

rotas api "/api"
    get "/saudacoes/{nome}" -> saudacoes.para
    post "/saudacoes" -> saudacoes.cria
end

rotas web
    get "/" -> inicio
end

function inicio(): string
    return "<h1>{NOME}</h1><p>Veja a API em <a href=\"/docs\">/docs</a>.</p>"
end
"#;

const SAUDACOES: &str = r#"-- Um controlador: funções Titan comuns. O que elas recebem vem do caminho,
-- da query ou do corpo JSON; o que devolvem vira a resposta.
record Saudacao
    nome: string  tamanho 1..40
    texto: string
end

record NovaSaudacao
    nome: string  tamanho 1..40
end

local feitas: integer = 0

function para(nome: string): Saudacao
    feitas = feitas + 1
    return {nome = nome, texto = "Olá, " .. nome .. "!"}
end

function cria(nova: NovaSaudacao): Saudacao
    return para(nova.nome)
end
"#;

/// Cria `base/<nome>` com o `titan.toml`, dois módulos e o `.gitignore`.
pub fn criar(base: &Path, nome: &str) -> Result<(), String> {
    let valido = nome.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && nome
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valido {
        return Err(format!(
            "'{nome}' não serve de nome de projeto: use minúsculas, dígitos e '_', começando por letra."
        ));
    }
    if nome == "saudacoes" {
        return Err(
            "'saudacoes' é o nome do módulo de exemplo do esqueleto; escolha outro.".to_string(),
        );
    }
    let dir = base.join(nome);
    if dir.exists() {
        return Err(format!("'{}' já existe.", dir.display()));
    }
    let src = dir.join("src");
    std::fs::create_dir_all(&src)
        .map_err(|e| format!("não foi possível criar '{}': {e}", src.display()))?;
    let arquivos = [
        (
            dir.join("titan.toml"),
            format!(
                "[pacote]\nnome = \"{nome}\"\nprincipal = \"src/app.titan\"\n\n[modulos]\nsaudacoes = \"src/saudacoes.titan\"\n"
            ),
        ),
        (src.join("app.titan"), APP.replace("{NOME}", nome)),
        (src.join("saudacoes.titan"), SAUDACOES.to_string()),
        (dir.join(".gitignore"), format!("/build/\n/.titan/\n/{nome}\n*.db\n*.db-*\n")),
    ];
    for (caminho, conteudo) in arquivos {
        std::fs::write(&caminho, conteudo)
            .map_err(|e| format!("não foi possível gravar '{}': {e}", caminho.display()))?;
    }
    println!(
        "Criado '{}'. Para começar:\n\n  cd {nome}\n  titan servir\n",
        dir.display()
    );
    Ok(())
}
