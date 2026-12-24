//! `titan gerar`: o código que o programa teria de escrever sempre.
//!
//! - `autenticacao` (T173), aqui;
//! - `modelo` e `recurso` (T190), em [`recurso`];
//! - `controlador` e `componente` (T190), em [`pagina`];
//! - `implantacao` (T194), em [`implantacao`].
//!
//! O que é escrito, e como volta atrás se não compila, é de [`obra`].
//!
//! # `titan gerar autenticacao`
//!
//! Como o `rails generate authentication` do Rails 8 e o Breeze do
//! Laravel: o gerador escreve o código no projeto, e o programa passa a ser
//! dono dele. Não há tabela escondida nem retorno de chamada: o modelo
//! `Usuario` é um modelo do programa, e a migração dele é a próxima do
//! projeto.
//!
//! O que ele faz:
//! - escreve `src/contas.titan`, os templates (`src/contas_*.html`), o
//!   `src/contas.css` e os testes deles (`testes/contas.titan`, T189);
//! - declara o módulo no `[modulos]` do `titan.toml`;
//! - no módulo principal, acrescenta `import contas` e um bloco `rotas web`
//!   com o `usuario -> contas.atual` e as rotas das contas;
//! - cria a migração do `Usuario` (`titan migracao criar contas`).
//!
//! Antes de escrever, confere que nada disso existe: o gerador não
//! sobrescreve arquivo nenhum.

mod campos;
mod implantacao;
mod nomes;
mod obra;
mod pagina;
mod recurso;

use std::path::Path;

use campos::Campo;
use obra::{Obra, Projeto};

const CONTAS: &str = include_str!("../modelos/autenticacao/contas.titan");

/// Os arquivos, a partir da pasta do projeto, com o conteúdo.
const ARQUIVOS: [(&str, &str); 10] = [
    ("src/contas.titan", CONTAS),
    ("testes/contas.titan", include_str!("../modelos/autenticacao/testes_contas.titan")),
    ("src/contas_moldura.html", include_str!("../modelos/autenticacao/contas_moldura.html")),
    ("src/contas_entrar.html", include_str!("../modelos/autenticacao/contas_entrar.html")),
    ("src/contas_cadastrar.html", include_str!("../modelos/autenticacao/contas_cadastrar.html")),
    ("src/contas_conta.html", include_str!("../modelos/autenticacao/contas_conta.html")),
    ("src/contas_esqueci.html", include_str!("../modelos/autenticacao/contas_esqueci.html")),
    ("src/contas_redefinir.html", include_str!("../modelos/autenticacao/contas_redefinir.html")),
    ("src/contas_confirmar.html", include_str!("../modelos/autenticacao/contas_confirmar.html")),
    ("src/contas.css", include_str!("../modelos/autenticacao/contas.css")),
];

/// As rotas e as tarefas que vão no fim do módulo principal.
const ROTAS: &str = "
-- As contas (titan gerar autenticacao): quem não entrou e abre uma rota que
-- recebe o `contas.Usuario` vai para /entrar, e volta depois.
rotas web
    usuario -> contas.atual
    get \"/entrar\" -> contas.entrar
    post \"/entrar\" -> contas.entra
    get \"/cadastrar\" -> contas.cadastrar
    post \"/cadastrar\" -> contas.cadastra
    post \"/sair\" -> contas.sai
    get \"/conta\" -> contas.conta
    post \"/conta/senha\" -> contas.troca_senha
    post \"/conta/sair-de-todos\" -> contas.sai_de_todos
    post \"/conta/confirmacao\" -> contas.reenvia
    get \"/esqueci\" -> contas.esqueci
    post \"/esqueci\" -> contas.pede_senha
    get \"/redefinir\" -> contas.redefinir
    post \"/redefinir\" -> contas.redefine
    get \"/confirmar\" -> contas.confirmar
    post \"/confirmar\" -> contas.confirma
end

-- Os e-mails das contas, pela fila.
tarefas
    contas_confirmacao -> contas.envia_confirmacao
    contas_redefinicao -> contas.envia_redefinicao
    contas_senha_trocada -> contas.avisa_senha_trocada
end
";

const USO: &str = "\
uso, na pasta do projeto:
  titan gerar autenticacao
        o módulo de contas: cadastro, entrar, sair, trocar a senha e esqueci a senha
  titan gerar recurso Gasto descricao:string valor:decimal dia:data nota:texto:opcional
        o cadastro inteiro: o modelo, a lista, o formulário, o detalhe, a edição, a exclusão, a
        migração e os testes. Com `dono:contas.Usuario`, cada pessoa só vê e só muda o que é dela
  titan gerar modelo Categoria nome:string:unico
        só o modelo e a migração
  titan gerar controlador painel inicio mes
        uma página por ação, com as rotas e os testes
  titan gerar componente Cartao titulo:string [--ilha]
        um componente com o template e o CSS; a ilha tem estado no navegador
  titan gerar implantacao [--banco postgres|mysql|sqlite]
        o Dockerfile, o .dockerignore e o stack.yml para o Docker Swarm atrás do Traefik

Um campo é nome:tipo[:opcional][:unico][:indice]; o que tem parênteses vai entre aspas, como
'valor:decimal(12,2)'. O módulo é o plural do nome (`gastos`); para outro,
`--modulo nome`. Nenhum gerador sobrescreve arquivo, e o que não compila é desfeito.";

pub fn comando(dir: &Path, args: &[String]) -> Result<(), String> {
    let uso = |porque: String| format!("{porque}\n\n{USO}\nOs tipos: {}.", campos::TIPOS);
    let Some((qual, resto)) = args.split_first() else {
        return Err(uso("diga o que gerar.".to_string()));
    };
    let Argumentos { nomes, modulo, ilha, banco } = Argumentos::le(resto).map_err(uso)?;
    let sem = |tem: bool, opcao: &str| {
        if tem { Err(uso(format!("`titan gerar {qual}` não tem a opção `{opcao}`."))) } else { Ok(()) }
    };
    if qual != "implantacao" {
        sem(banco.is_some(), "--banco")?;
    }
    let nome_e_campos = |exemplo: &str| -> Result<(String, Vec<Campo>), String> {
        let (nome, campos) =
            nomes.split_first().ok_or_else(|| uso(format!("falta o nome: titan gerar {qual} {exemplo}")))?;
        Ok((nome.clone(), campos.iter().map(|c| Campo::le(c)).collect::<Result<_, _>>()?))
    };
    match qual.as_str() {
        "autenticacao" => {
            sem(ilha, "--ilha")?;
            sem(modulo.is_some(), "--modulo")?;
            if let Some(sobra) = nomes.first() {
                return Err(uso(format!("argumento inesperado: '{sobra}'.")));
            }
            autenticacao(&Projeto::abre(dir)?)
        }
        "modelo" | "recurso" => {
            sem(ilha, "--ilha")?;
            let (nome, campos) = nome_e_campos("Gasto descricao:string valor:decimal")?;
            let pedido = recurso::Pedido { nome, modulo, campos };
            let projeto = Projeto::abre(dir)?;
            if qual == "modelo" { recurso::modelo(&projeto, &pedido) } else { recurso::recurso(&projeto, &pedido) }
        }
        "controlador" => {
            sem(ilha, "--ilha")?;
            sem(modulo.is_some(), "--modulo")?;
            let (modulo, acoes) =
                nomes.split_first().ok_or_else(|| uso("falta o nome: titan gerar controlador painel inicio".to_string()))?;
            pagina::controlador(&Projeto::abre(dir)?, modulo, acoes)
        }
        "componente" => {
            let (nome, props) = nome_e_campos("Cartao titulo:string")?;
            pagina::componente(&Projeto::abre(dir)?, &nome, modulo.as_deref(), &props, ilha)
        }
        "implantacao" => {
            sem(ilha, "--ilha")?;
            sem(modulo.is_some(), "--modulo")?;
            if let Some(sobra) = nomes.first() {
                return Err(uso(format!("argumento inesperado: '{sobra}'.")));
            }
            implantacao::implantacao(&Projeto::abre(dir)?, banco.as_deref())
        }
        outro => Err(uso(format!("não sei gerar '{outro}'."))),
    }
}

/// Os argumentos depois do que se gera.
struct Argumentos {
    nomes: Vec<String>,
    modulo: Option<String>,
    ilha: bool,
    banco: Option<String>,
}

impl Argumentos {
    fn le(args: &[String]) -> Result<Argumentos, String> {
        let mut lidos = Argumentos { nomes: Vec::new(), modulo: None, ilha: false, banco: None };
        let mut args = args.iter();
        while let Some(a) = args.next() {
            match a.as_str() {
                "--ilha" => lidos.ilha = true,
                "--modulo" => {
                    let nome = args.next().ok_or("`--modulo` pede o nome do módulo.")?;
                    lidos.modulo = Some(nome.clone());
                }
                "--banco" => {
                    let nome = args.next().ok_or("`--banco` pede postgres, mysql ou sqlite.")?;
                    lidos.banco = Some(nome.clone());
                }
                outra if outra.starts_with('-') => return Err(format!("opção desconhecida: '{outra}'.")),
                nome => lidos.nomes.push(nome.to_string()),
            }
        }
        Ok(lidos)
    }
}

/// Os arquivos das contas. Se o site já tem uma moldura, as páginas usam
/// ela, e a que viria junto não é escrita.
fn na_moldura(projeto: &Projeto) -> Vec<(String, String)> {
    let Some(modulo) = projeto.inventario.molduras.first() else {
        return ARQUIVOS.iter().map(|(nome, texto)| (nome.to_string(), texto.to_string())).collect();
    };
    ARQUIVOS
        .iter()
        .filter(|(nome, _)| *nome != "src/contas_moldura.html")
        .map(|(nome, texto)| {
            let texto = if nome.ends_with(".html") {
                texto.replace("<Moldura", &format!("<{modulo}.Moldura")).replace("</Moldura>", &format!("</{modulo}.Moldura>"))
            } else {
                texto.replacen(COMPONENTE_DA_MOLDURA, "", 1).replacen("import web\n", &format!("import web\nimport {modulo}\n"), 1)
            };
            (nome.to_string(), texto)
        })
        .collect()
}

/// A moldura que vem com as contas, como está no `contas.titan`.
const COMPONENTE_DA_MOLDURA: &str =
    "componente Moldura\n    prop titulo: string\n    visao \"contas_moldura.html\"\nend\n\n";

fn autenticacao(projeto: &Projeto) -> Result<(), String> {
    if projeto.inventario.usuario.is_some() {
        return Err(format!(
            "'{}' já declara `usuario -> f`: o programa já tem quem diga o usuário, e o gerador não o troca.",
            projeto.manifesto.principal.display()
        ));
    }
    projeto.aplica(&Obra {
        arquivos: na_moldura(projeto),
        modulos: vec![("contas".to_string(), "src/contas.titan".to_string())],
        imports: vec!["contas".to_string()],
        rotas: ROTAS.to_string(),
        migracao: Some("contas".to_string()),
    })?;
    println!("criados: src/contas.titan, os templates src/contas_*.html, src/contas.css e testes/contas.titan");
    println!("titan.toml: o módulo 'contas'");
    println!("{}: `import contas`, as rotas e as tarefas das contas", projeto.relativo(&projeto.manifesto.principal));
    println!(
        "\nPróximos passos:\n  \
         1. defina TITAN_SEGREDO (pelo menos 32 caracteres: `openssl rand -base64 48`);\n  \
         2. aplique a migração: titan construir && ./{nome} migracao aplicar;\n  \
         3. os e-mails (confirmar e trocar a senha) saem no log com o `titan servir`; para mandá-los, \
         defina TITAN_SMTP_URL, TITAN_EMAIL_DE e TITAN_URL (o endereço público do site, que começa os links);\n  \
         4. rode os testes das contas: titan testar contas;\n  \
         5. abra /cadastrar. Uma rota que recebe `u: contas.Usuario` passa a exigir o login;\n  \
         6. o primeiro administrador sai das sementes, com `contas.concede(u, \"administradores\", \
         contas.AdministrarContas)` e `./{nome} semear`; as rotas dele usam `com contas.exige_admin`;\n  \
         7. a administração dos modelos do programa é uma linha em `rotas web`: \
         `admin \"/admin\" -> contas.e_admin`.",
        nome = projeto.manifesto.nome
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A moldura que o gerador tira do `contas.titan` é a que está lá.
    #[test]
    fn a_moldura_das_contas() {
        assert_eq!(CONTAS.matches(COMPONENTE_DA_MOLDURA).count(), 1);
        assert_eq!(CONTAS.matches("import web\n").count(), 1);
        assert!(!CONTAS.replacen(COMPONENTE_DA_MOLDURA, "", 1).contains("Moldura"));
    }

    #[test]
    fn os_argumentos() {
        let le = |a: &[&str]| Argumentos::le(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let a = le(&["Gasto", "--modulo", "despesas", "valor:decimal"]).expect("argumentos");
        assert_eq!((a.nomes, a.modulo, a.ilha), (vec!["Gasto".into(), "valor:decimal".into()], Some("despesas".into()), false));
        assert!(le(&["Cartao", "--ilha"]).expect("ilha").ilha);
        assert_eq!(le(&["--modulo"]).err().as_deref(), Some("`--modulo` pede o nome do módulo."));
        assert_eq!(le(&["--forca"]).err().as_deref(), Some("opção desconhecida: '--forca'."));
    }
}
