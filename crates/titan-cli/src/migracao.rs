//! `titan migracao` (T153): cria a próxima migração a partir dos modelos,
//! mostra o SQL de uma e o estado das migrações do projeto.
//!
//! A CLI não fala com o banco: aplicar, reverter e ver o que um banco tem é
//! com o binário do servidor (`./app migracao ...`), que leva as migrações
//! embutidas e lê `TITAN_BANCO_URL`.

use std::path::Path;

use titan_esquema::{Dialeto, Esquema, MigracaoLida};
use titanc::migracoes::PASTA;

const USO: &str = "\
uso, na pasta do projeto:
  titan migracao criar [nome]                         a próxima migração, pelos modelos
  titan migracao sql <nome ou número> [--banco b] [--reverter]
                                                      o SQL que ela roda (b: postgres, mysql ou sqlite)
  titan migracao estado                               as migrações e se os modelos mudaram

Para aplicar e reverter, use o binário do servidor: ./<programa> migracao aplicar.";

pub fn comando(dir: &Path, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("criar") if args.len() <= 2 => criar(dir, args.get(1).map(String::as_str)),
        Some("sql") => sql(dir, &args[1..]),
        Some("estado") if args.len() == 1 => estado(dir),
        _ => Err(USO.to_string()),
    }
}

/// As migrações do projeto e o esquema a que elas chegam.
fn lidas(dir: &Path) -> Result<(Vec<MigracaoLida>, Esquema), String> {
    let lidas = titanc::migracoes::do_projeto(dir)?;
    let atual = lidas.last().map(|m| m.depois.clone()).unwrap_or_default();
    Ok((lidas, atual))
}

/// A diferença entre as migrações e os modelos.
fn diferenca(dir: &Path, atual: &Esquema) -> Result<titan_esquema::Diferenca, String> {
    let (desejado, padroes) = titanc::driver::esquema_do_projeto(&super::opcoes(dir)).map_err(|e| e.to_string())?;
    titan_esquema::diferenca(atual, &desejado, &padroes)
}

pub(crate) fn criar(dir: &Path, nome: Option<&str>) -> Result<(), String> {
    let ruim = || format!("'{}' não serve de nome de migração: use letras minúsculas, dígitos e '_'.", nome.unwrap_or(""));
    if let Some(n) = nome {
        titan_esquema::confere_nome_de_migracao(&format!("0001_{n}")).map_err(|_| ruim())?;
    }
    let (lidas, atual) = lidas(dir)?;
    let dif = diferenca(dir, &atual)?;
    for aviso in &dif.avisos {
        eprintln!("titan: aviso: {aviso}");
    }
    if dif.operacoes.is_empty() {
        println!("os modelos batem com as migrações: nenhuma migração criada.");
        return Ok(());
    }
    let numero = match lidas.last() {
        Some(m) => titan_esquema::confere_nome_de_migracao(&m.nome)? + 1,
        None => 1,
    };
    let nome = nome.map_or_else(|| dif.nome_sugerido(lidas.is_empty()), str::to_string);
    let completo = format!("{numero:04}_{nome}");
    titan_esquema::confere_nome_de_migracao(&completo).map_err(|_| ruim())?;
    let pasta = dir.join(PASTA);
    std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar '{}': {e}", pasta.display()))?;
    let caminho = pasta.join(format!("{completo}.toml"));
    std::fs::write(&caminho, titan_esquema::escreve_migracao(&completo, &dif.operacoes))
        .map_err(|e| format!("não deu para escrever '{}': {e}", caminho.display()))?;
    println!("criada: {PASTA}/{completo}.toml");
    for op in &dif.operacoes {
        println!("  {}", op.descricao());
    }
    Ok(())
}

fn sql(dir: &Path, args: &[String]) -> Result<(), String> {
    let mut qual = None;
    let mut banco = None;
    let mut reverter = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--reverter" => reverter = true,
            "--banco" => {
                i += 1;
                let nome = args.get(i).ok_or("`--banco` pede o banco: postgres, mysql ou sqlite.")?;
                banco = Some(
                    Dialeto::de_nome(nome).ok_or_else(|| format!("'{nome}' não é banco: postgres, mysql ou sqlite."))?,
                );
            }
            outro if qual.is_none() && !outro.starts_with('-') => qual = Some(outro),
            outro => return Err(format!("argumento inesperado: '{outro}'.\n\n{USO}")),
        }
        i += 1;
    }
    let qual = qual.ok_or_else(|| format!("diga a migração: `titan migracao sql <nome ou número>`.\n\n{USO}"))?;
    let (lidas, _) = lidas(dir)?;
    let m = titan_esquema::acha(&lidas, qual)?;
    // Sem `--banco`, os do `[web] bancos` (o SQLite, se o manifesto não diz).
    let bancos = match banco {
        Some(d) => vec![d],
        None => {
            let manifesto = titanc::manifesto::carregar(&dir.join(titanc::manifesto::NOME_ARQUIVO))
                .map_err(|e| e.to_string())?;
            let mut bancos: Vec<Dialeto> = manifesto.bancos.iter().filter_map(|b| Dialeto::de_nome(b)).collect();
            if bancos.is_empty() {
                bancos.push(Dialeto::Sqlite);
            }
            bancos
        }
    };
    let mut textos = Vec::new();
    for d in bancos {
        textos.push(titan_esquema::texto_do_sql(&m.nome, &m.comandos(d, reverter)?, d, reverter));
    }
    print!("{}", textos.join("\n"));
    Ok(())
}

fn estado(dir: &Path) -> Result<(), String> {
    let (lidas, atual) = lidas(dir)?;
    if lidas.is_empty() {
        println!("o projeto não tem migrações.");
    }
    for m in &lidas {
        let n = m.operacoes.len();
        println!("{PASTA}/{}.toml  ({n} operaç{})", m.nome, if n == 1 { "ão" } else { "ões" });
    }
    let dif = diferenca(dir, &atual)?;
    match dif.operacoes.len() {
        0 => println!("os modelos batem com as migrações."),
        n => {
            println!(
                "os modelos mudaram desde a última migração ({n} operaç{}): rode `titan migracao criar`.",
                if n == 1 { "ão" } else { "ões" }
            );
            for op in &dif.operacoes {
                println!("  {}", op.descricao());
            }
        }
    }
    println!("O que cada banco tem aplicado: `./<programa> migracao estado`, com TITAN_BANCO_URL.");
    Ok(())
}

/// O aviso de `construir` e `servir` quando os modelos mudaram e a migração
/// não foi criada. Uma falha aqui não impede o build: o erro dela aparece
/// em `titan migracao estado`.
pub fn aviso_de_modelos(dir: &Path) -> Option<String> {
    let (_, atual) = lidas(dir).ok()?;
    let dif = diferenca(dir, &atual).ok()?;
    (!dif.operacoes.is_empty()).then(|| {
        format!(
            "os modelos mudaram e a migração não foi criada ({} operaç{}): rode `titan migracao criar`.",
            dif.operacoes.len(),
            if dif.operacoes.len() == 1 { "ão" } else { "ões" }
        )
    })
}
