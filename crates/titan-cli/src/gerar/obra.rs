//! O que um gerador escreve no projeto (T190), tudo ou nada: os arquivos
//! novos, o `[modulos]` do `titan.toml`, os `import` e as rotas do módulo
//! principal e a migração. O resultado é conferido inteiro, com os testes, e
//! se não compila o projeto volta a ser o que era.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use titanc::inventario::Inventario;
use titanc::manifesto::Manifesto;

/// O projeto antes do gerador: o manifesto e o que o programa declara.
pub struct Projeto<'a> {
    pub dir: &'a Path,
    pub manifesto: Manifesto,
    pub inventario: Inventario,
}

/// O que vai ser escrito.
#[derive(Default)]
pub struct Obra {
    /// `(caminho a partir da raiz, conteúdo)`.
    pub arquivos: Vec<(String, String)>,
    /// `(módulo, caminho do .titan)`, para o `titan.toml`.
    pub modulos: Vec<(String, String)>,
    /// Os módulos que o principal passa a importar.
    pub imports: Vec<String>,
    /// O que vai no fim do módulo principal.
    pub rotas: String,
    /// O nome da migração, se os modelos mudam.
    pub migracao: Option<String>,
}

impl<'a> Projeto<'a> {
    /// Lê o projeto, que tem de compilar e estar com as migrações em dia: o
    /// que falhar depois é do gerador, e a migração nova é só dele.
    pub fn abre(dir: &'a Path) -> Result<Projeto<'a>, String> {
        let manifesto =
            titanc::manifesto::carregar(&dir.join(titanc::manifesto::NOME_ARQUIVO)).map_err(|e| e.to_string())?;
        let inventario = titanc::driver::inventario(&crate::opcoes(dir))
            .map_err(|e| format!("o projeto não compila; corrija-o antes de gerar:\n{e}"))?;
        if let Some(aviso) = crate::migracao::aviso_de_modelos(dir) {
            return Err(format!("{aviso} Assim a migração do que for gerado fica só com ele."));
        }
        Ok(Projeto { dir, manifesto, inventario })
    }

    /// Nenhum destes nomes de tipo pode estar em uso: eles são únicos no
    /// programa.
    pub fn confere_tipos(&self, nomes: &[String]) -> Result<(), String> {
        match nomes.iter().find(|n| self.inventario.tipos.contains(*n)) {
            Some(n) => Err(format!("o programa já tem um tipo ou componente '{n}': escolha outro nome.")),
            None => Ok(()),
        }
    }

    /// Escreve a obra, confere o programa e cria a migração. Um erro em
    /// qualquer passo desfaz tudo.
    pub fn aplica(&self, obra: &Obra) -> Result<(), String> {
        for (modulo, _) in &obra.modulos {
            if self.manifesto.modulo(modulo).is_some() {
                return Err(format!("o projeto já tem um módulo '{modulo}' no titan.toml: o gerador não sobrescreve nada."));
            }
        }
        for (nome, _) in &obra.arquivos {
            if self.dir.join(nome).exists() {
                return Err(format!("'{nome}' já existe: o gerador não sobrescreve nada."));
            }
        }
        let mut feito = Feito::default();
        let resultado = self.escreve(obra, &mut feito);
        if let Err(e) = resultado {
            let sobrou = feito.desfaz();
            let estado = if sobrou.is_empty() {
                "nada foi mudado no projeto".to_string()
            } else {
                format!("não deu para desfazer tudo; confira: {}", sobrou.join(", "))
            };
            return Err(format!("{e}\n({estado})"));
        }
        Ok(())
    }

    fn escreve(&self, obra: &Obra, feito: &mut Feito) -> Result<(), String> {
        for (nome, conteudo) in &obra.arquivos {
            feito.cria(&self.dir.join(nome), conteudo)?;
        }
        if !obra.modulos.is_empty() {
            let caminho = self.dir.join(titanc::manifesto::NOME_ARQUIVO);
            feito.muda(&caminho, |toml| com_os_modulos(toml, &obra.modulos))?;
        }
        if !obra.imports.is_empty() || !obra.rotas.is_empty() {
            feito.muda(&self.manifesto.principal, |fonte| com_as_rotas(fonte, &obra.imports, &obra.rotas))?;
        }
        titanc::driver::confere_com_testes(&crate::opcoes(self.dir))
            .map_err(|e| format!("o que o gerador escreveu não compila com o seu programa:\n{e}"))?;
        if let Some(nome) = &obra.migracao {
            crate::migracao::criar(self.dir, Some(nome))?;
        }
        Ok(())
    }

    pub fn relativo(&self, caminho: &Path) -> String {
        caminho.strip_prefix(self.dir).unwrap_or(caminho).display().to_string()
    }
}

/// O que já foi escrito, para desfazer.
#[derive(Default)]
struct Feito {
    novos: Vec<PathBuf>,
    pastas: Vec<PathBuf>,
    mudados: Vec<(PathBuf, String)>,
}

impl Feito {
    fn cria(&mut self, caminho: &Path, conteudo: &str) -> Result<(), String> {
        let erro = |e: std::io::Error| format!("não deu para escrever '{}': {e}", caminho.display());
        if let Some(pasta) = caminho.parent().filter(|p| !p.as_os_str().is_empty() && !p.exists()) {
            std::fs::create_dir_all(pasta).map_err(erro)?;
            self.pastas.push(pasta.to_path_buf());
        }
        // `create_new`: nem numa corrida um arquivo do programa se perde.
        let mut arquivo = std::fs::OpenOptions::new().write(true).create_new(true).open(caminho).map_err(erro)?;
        self.novos.push(caminho.to_path_buf());
        arquivo.write_all(conteudo.as_bytes()).map_err(erro)
    }

    fn muda(&mut self, caminho: &Path, f: impl Fn(&str) -> String) -> Result<(), String> {
        let antes = std::fs::read_to_string(caminho).map_err(|e| format!("não deu para ler '{}': {e}", caminho.display()))?;
        let depois = f(&antes);
        self.mudados.push((caminho.to_path_buf(), antes));
        std::fs::write(caminho, depois).map_err(|e| format!("não deu para escrever '{}': {e}", caminho.display()))
    }

    /// Volta tudo ao que era; devolve o que não conseguiu.
    fn desfaz(&self) -> Vec<String> {
        let mut sobrou = BTreeSet::new();
        for (caminho, antes) in &self.mudados {
            if std::fs::write(caminho, antes).is_err() {
                sobrou.insert(caminho.display().to_string());
            }
        }
        for caminho in &self.novos {
            if std::fs::remove_file(caminho).is_err() {
                sobrou.insert(caminho.display().to_string());
            }
        }
        for pasta in &self.pastas {
            // Só a pasta que ficou vazia.
            let _ = std::fs::remove_dir(pasta);
        }
        sobrou.into_iter().collect()
    }
}

/// O `titan.toml` com os módulos no fim do `[modulos]` (criado no fim do
/// arquivo, se não existe).
fn com_os_modulos(toml: &str, modulos: &[(String, String)]) -> String {
    let novas: String = modulos.iter().map(|(n, c)| format!("{n} = \"{c}\"\n")).collect();
    let mut linhas: Vec<&str> = toml.split_inclusive('\n').collect();
    let Some(inicio) = linhas.iter().position(|l| l.trim() == "[modulos]") else {
        let mut saida = toml.to_string();
        if !saida.is_empty() && !saida.ends_with('\n') {
            saida.push('\n');
        }
        return format!("{saida}\n[modulos]\n{novas}");
    };
    // Depois do último módulo, antes da linha em branco da seção seguinte.
    let fim = linhas[inicio + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(linhas.len(), |i| inicio + 1 + i);
    let depois = linhas[..fim]
        .iter()
        .rposition(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map_or(inicio + 1, |i| i + 1);
    let quebra = if linhas[depois - 1].ends_with('\n') { "" } else { "\n" };
    let texto = format!("{quebra}{novas}");
    linhas.insert(depois, &texto);
    linhas.concat()
}

/// O módulo principal com os `import` que faltam depois do último (ou no
/// começo, depois dos comentários) e as rotas no fim.
fn com_as_rotas(fonte: &str, imports: &[String], rotas: &str) -> String {
    let linhas: Vec<&str> = fonte.split_inclusive('\n').collect();
    let importa = |l: &str| l.trim_start().starts_with("import ");
    let ja = |m: &str| linhas.iter().any(|l| importa(l) && l.split_whitespace().nth(1) == Some(m));
    let novos: String = imports.iter().filter(|m| !ja(m)).map(|m| format!("import {m}\n")).collect();
    let depois = linhas
        .iter()
        .rposition(|l| importa(l))
        .map(|i| i + 1)
        .unwrap_or_else(|| linhas.iter().position(|l| !l.trim_start().starts_with("--")).unwrap_or(linhas.len()));
    let mut saida = linhas[..depois].concat();
    if !saida.is_empty() && !saida.ends_with('\n') {
        saida.push('\n');
    }
    saida.push_str(&novos);
    saida.push_str(&linhas[depois..].concat());
    if !saida.ends_with('\n') {
        saida.push('\n');
    }
    saida.push_str(rotas);
    saida
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modulos(nomes: &[&str]) -> Vec<(String, String)> {
        nomes.iter().map(|n| (n.to_string(), format!("src/{n}.titan"))).collect()
    }

    #[test]
    fn os_modulos_entram_no_toml() {
        assert_eq!(
            com_os_modulos(
                "[pacote]\nnome = \"x\"\n\n[modulos]\na = \"src/a.titan\"\n\n# do site\n[web]\nsementes = \"s\"\n",
                &modulos(&["b", "c"])
            ),
            "[pacote]\nnome = \"x\"\n\n[modulos]\na = \"src/a.titan\"\nb = \"src/b.titan\"\nc = \"src/c.titan\"\n\n# do \
             site\n[web]\nsementes = \"s\"\n"
        );
        assert_eq!(com_os_modulos("[modulos]\na = \"src/a.titan\"", &modulos(&["b"])), "[modulos]\na = \"src/a.titan\"\nb = \"src/b.titan\"\n");
        assert_eq!(com_os_modulos("[modulos]\n[web]\n", &modulos(&["b"])), "[modulos]\nb = \"src/b.titan\"\n[web]\n");
        assert_eq!(
            com_os_modulos("[pacote]\nnome = \"x\"", &modulos(&["contas"])),
            "[pacote]\nnome = \"x\"\n\n[modulos]\ncontas = \"src/contas.titan\"\n"
        );
    }

    #[test]
    fn o_import_vai_depois_do_ultimo_e_nao_se_repete() {
        let i = |nomes: &[&str]| nomes.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            com_as_rotas("-- topo\nimport a\nimport b\n\nrotas web\nend\n", &i(&["b", "contas"]), "\nR\n"),
            "-- topo\nimport a\nimport b\nimport contas\n\nrotas web\nend\n\nR\n"
        );
        assert_eq!(
            com_as_rotas("-- só comentário\nfunction f(): integer\n    return 1\nend", &i(&["contas"]), "R\n"),
            "-- só comentário\nimport contas\nfunction f(): integer\n    return 1\nend\nR\n"
        );
        assert_eq!(com_as_rotas("import a", &i(&["b"]), ""), "import a\nimport b\n");
    }

    #[test]
    fn desfazer_deixa_o_projeto_como_estava() {
        let dir = std::env::temp_dir().join(format!("titan-obra-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("pasta");
        std::fs::write(dir.join("a.txt"), "antes").expect("grava");
        let mut feito = Feito::default();
        feito.cria(&dir.join("testes/b.txt"), "b").expect("cria");
        feito.muda(&dir.join("a.txt"), |t| format!("{t} depois")).expect("muda");
        assert!(feito.cria(&dir.join("a.txt"), "x").is_err(), "nunca por cima");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).expect("lê"), "antes depois");
        assert!(feito.desfaz().is_empty());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).expect("lê"), "antes");
        assert!(!dir.join("testes").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
