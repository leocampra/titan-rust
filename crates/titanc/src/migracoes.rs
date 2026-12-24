//! As migrações do projeto (T153), do lado do compilador: o esquema que os
//! modelos pedem, a leitura de `migracoes/` e a tabela que o binário leva.
//!
//! A diferença, o replay e o SQL são da `titan-esquema`, a mesma que o
//! `titan-db` usa para aplicar: o que a CLI mostra é o que o binário roda.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use titan_esquema::{
    ColunaDef, Esquema, Fixo, IndiceDef, MigracaoLida, Padroes, TabelaDef, TipoDb, nome_de_restricao,
};

use crate::ast::Literal;
use crate::checker::{MetaModelo, RelacaoDeModelo, TipoDeColuna, TypedProgram, TypedTopLevel};

/// A pasta das migrações, ao lado do `titan.toml`.
pub const PASTA: &str = "migracoes";

fn metas(programa: &TypedProgram) -> impl Iterator<Item = &MetaModelo> {
    programa.iter().filter_map(|t| match t {
        TypedTopLevel::Modelo { meta, .. } => Some(meta),
        _ => None,
    })
}

/// O tipo da coluna no esquema.
pub fn tipo_db(t: &TipoDeColuna) -> TipoDb {
    match t {
        TipoDeColuna::Id => TipoDb::Id,
        TipoDeColuna::Inteiro => TipoDb::Inteiro,
        TipoDeColuna::Float => TipoDb::Float,
        TipoDeColuna::Decimal { casas } => TipoDb::Decimal { casas: *casas as u32 },
        TipoDeColuna::Texto { maximo } => TipoDb::Texto { maximo: maximo.map(|n| n as u32) },
        TipoDeColuna::Booleano => TipoDb::Booleano,
        TipoDeColuna::Data => TipoDb::Data,
        TipoDeColuna::DataHora => TipoDb::DataHora,
        TipoDeColuna::Enum { .. } => TipoDb::Enum,
    }
}

/// O `padrao` do campo como valor de migração.
fn fixo(padrao: &Literal, tipo: TipoDb) -> Option<Fixo> {
    match (padrao, tipo) {
        (Literal::Nil, _) => None,
        (Literal::Boolean(b), _) => Some(Fixo::Booleano(*b)),
        (Literal::Integer(n), TipoDb::Float) => Some(Fixo::Float(*n as f64)),
        (Literal::Integer(n), _) => Some(Fixo::Inteiro(*n)),
        (Literal::Float(_), TipoDb::Decimal { .. }) => {
            crate::regras::literal_como_decimal(padrao).map(|d| Fixo::Texto(d.to_string()))
        }
        (Literal::Float(f), _) => Some(Fixo::Float(*f)),
        (Literal::String(s), _) => Some(Fixo::Texto(s.clone())),
    }
}

/// O esquema que os modelos de todos os módulos pedem, com os `padrao` dos
/// campos. `modulos` traz cada programa com o nome do módulo (o que os
/// outros importam): é por ele que uma relação acha o modelo de outro
/// arquivo.
pub fn esquema_dos_modelos(modulos: &[(&str, &TypedProgram)]) -> Result<(Esquema, Padroes), String> {
    let mut tabela_de: HashMap<(&str, &str), &str> = HashMap::new();
    let mut donos: BTreeMap<&str, String> = BTreeMap::new();
    for (modulo, programa) in modulos {
        for meta in metas(programa) {
            tabela_de.insert((modulo, meta.nome.as_str()), meta.tabela.as_str());
            let quem = format!("'{}' ({modulo})", meta.nome);
            if let Some(outro) = donos.insert(meta.tabela.as_str(), quem.clone()) {
                return Err(format!(
                    "os modelos {outro} e {quem} usam a mesma tabela '{}': mude o nome de um deles.",
                    meta.tabela
                ));
            }
        }
    }
    let alvo = |modulo: &str, a: &crate::checker::AlvoDeModelo| -> String {
        let m = a.modulo.as_deref().unwrap_or(modulo);
        tabela_de.get(&(m, a.nome.as_str())).map_or_else(|| a.nome.clone(), |t| t.to_string())
    };
    let mut esquema = Esquema::default();
    let mut padroes = Padroes::new();
    let mut ligacoes: BTreeMap<String, TabelaDef> = BTreeMap::new();
    for (modulo, programa) in modulos {
        for meta in metas(programa) {
            let mut t = TabelaDef {
                nome: meta.tabela.clone(),
                colunas: Vec::new(),
                chave: Vec::new(),
                indices: Vec::new(),
            };
            for c in &meta.colunas {
                let tipo = tipo_db(&c.tipo);
                t.colunas.push(ColunaDef {
                    nome: c.campo.clone(),
                    tipo,
                    nulo: c.nulo,
                    referencia: c.referencia.as_ref().map(|r| alvo(modulo, r)),
                });
                // A chave primária já é única, e toda chave estrangeira já
                // tem o índice `fk_` que o DDL cria com ela.
                let prefixo = match c.tipo {
                    TipoDeColuna::Id => None,
                    _ if c.unico => Some("uq"),
                    _ if c.indice && c.referencia.is_none() => Some("ix"),
                    _ => None,
                };
                if let Some(p) = prefixo {
                    t.indices.push(IndiceDef {
                        nome: nome_de_restricao(p, &meta.tabela, &c.campo),
                        colunas: vec![c.campo.clone()],
                        unico: c.unico,
                    });
                }
                if let Some(v) = c.padrao.as_ref().and_then(|p| fixo(p, tipo)) {
                    padroes.insert((meta.tabela.clone(), c.campo.clone()), v);
                }
            }
            for r in &meta.relacoes {
                let RelacaoDeModelo::MuitosParaMuitos { alvo: outro, tabela_de_ligacao, coluna_daqui, coluna_de_la, .. } = r
                else {
                    continue;
                };
                let la = alvo(modulo, outro);
                // A ordem das colunas segue a do nome da tabela de ligação:
                // a dos dois lados dá a mesma tabela.
                let mut lados = [(coluna_daqui, meta.tabela.clone()), (coluna_de_la, la)];
                lados.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(b.0)));
                ligacoes.entry(tabela_de_ligacao.clone()).or_insert_with(|| TabelaDef {
                    nome: tabela_de_ligacao.clone(),
                    colunas: lados
                        .iter()
                        .map(|(c, t)| ColunaDef {
                            nome: (*c).clone(),
                            tipo: TipoDb::Inteiro,
                            nulo: false,
                            referencia: Some(t.clone()),
                        })
                        .collect(),
                    chave: lados.iter().map(|(c, _)| (*c).clone()).collect(),
                    indices: Vec::new(),
                });
            }
            esquema.tabelas.insert(t.nome.clone(), t);
        }
    }
    for (nome, t) in ligacoes {
        if let Some(outro) = donos.get(nome.as_str()) {
            return Err(format!(
                "a tabela de ligação '{nome}' tem o nome da tabela do modelo {outro}: mude o nome do modelo."
            ));
        }
        esquema.tabelas.insert(nome, t);
    }
    Ok((esquema, padroes))
}

/// Os arquivos `.toml` de `raiz/migracoes/`, pelo nome, como `(nome sem o
/// .toml, texto)`. Sem a pasta, nenhum.
pub fn le_da_pasta(raiz: &Path) -> Result<Vec<(String, String)>, String> {
    let pasta = raiz.join(PASTA);
    if !pasta.is_dir() {
        return Ok(Vec::new());
    }
    let entradas = std::fs::read_dir(&pasta).map_err(|e| format!("não deu para ler '{}': {e}", pasta.display()))?;
    let mut arquivos = Vec::new();
    for entrada in entradas {
        let caminho = entrada.map_err(|e| format!("'{}': {e}", pasta.display()))?.path();
        if caminho.extension().is_none_or(|x| x != "toml") || !caminho.is_file() {
            continue;
        }
        let nome = caminho.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let texto = std::fs::read_to_string(&caminho)
            .map_err(|e| format!("não deu para ler '{}': {e}", caminho.display()))?;
        arquivos.push((nome, texto));
    }
    arquivos.sort();
    Ok(arquivos)
}

/// As migrações do projeto, lidas e conferidas pelo replay.
pub fn do_projeto(raiz: &Path) -> Result<Vec<MigracaoLida>, String> {
    let arquivos = le_da_pasta(raiz)?;
    titan_esquema::le_migracoes(arquivos.iter().map(|(n, t)| (n.as_str(), t.as_str())))
        .map_err(|e| format!("{PASTA}/: {e}"))
}

/// A `static` que o binário do servidor leva: o texto de cada migração.
/// Fica sem uso num programa com modelo que não lê nem escreve.
pub fn tabela_de_migracoes(arquivos: &[(String, String)]) -> String {
    let mut out = String::from(
        "\n/// As migrações do projeto (T153), conferidas na compilação: `migracao aplicar`,\n\
         /// `reverter`, `estado` e `sql`.\n\
         #[allow(dead_code)]\n\
         pub static TITAN_MIGRACOES: &[titan_db::Migracao] = &[\n",
    );
    for (nome, texto) in arquivos {
        out.push_str(&format!("    titan_db::Migracao {{ nome: {nome:?}, texto: {texto:?} }},\n"));
    }
    out.push_str("];\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::check;
    use crate::lexer::lex;
    use crate::parser::parse;

    const MAIN: &str = "function main(args: {string}): integer\n    return 0\nend\n";

    fn programa(fonte: &str) -> TypedProgram {
        let fonte = format!("{fonte}{MAIN}");
        let tokens = lex(&fonte).expect("léxico");
        let p = parse(&tokens).expect("sintaxe");
        check(&p).unwrap_or_else(|e| panic!("{e:?}")).program
    }

    const FONTE: &str = "enum Forma\n    Pix\n    Cartao\nend\n\
        modelo Categoria\n    nome: string  tamanho 1..60, unico\n    gastos: {Gasto}\nend\n\
        modelo Tag\n    tabela \"etiqueta\"\n    nome: string  tamanho 1..20, indice\n    gastos: {Gasto}\nend\n\
        modelo Gasto\n    valor: decimal  casas 3, padrao 1.5\n    taxa: float  padrao 2.5\n    vezes: integer  padrao 3\n\
        \x20   pago: boolean  padrao true\n    obs: string?  tamanho 0..50, padrao \"-\"\n    forma: Forma\n\
        \x20   dia: data  indice\n    categoria: Categoria  indice\n    tags: {Tag}\nend\n";

    #[test]
    fn t153_esquema_dos_modelos() {
        let p = programa(FONTE);
        let (e, padroes) = esquema_dos_modelos(&[("app", &p)]).expect("o esquema");
        let nomes: Vec<&str> = e.tabelas.keys().map(String::as_str).collect();
        assert_eq!(nomes, ["categoria", "etiqueta", "etiqueta_gasto", "gasto"]);
        let gasto = e.tabela("gasto").unwrap();
        let colunas: Vec<String> = gasto.colunas.iter().map(|c| format!("{} {}", c.nome, c.descricao())).collect();
        assert_eq!(
            colunas,
            [
                "id id",
                "valor decimal com 3 casas",
                "taxa float",
                "vezes inteiro",
                "pago booleano",
                "obs texto até 50?",
                "forma enum",
                "dia data",
                "categoria_id inteiro → categoria",
            ]
        );
        // Sem `chave`, a chave é o `id`.
        assert!(gasto.chave.is_empty());
        // O `id` não ganha índice (é a chave), nem a chave estrangeira com
        // `indice` (o `fk_` já é o índice dela).
        let indices: Vec<(&str, bool)> = e
            .tabelas
            .values()
            .flat_map(|t| t.indices.iter().map(|i| (i.nome.as_str(), i.unico)))
            .collect();
        assert_eq!(indices, [("uq_categoria_nome", true), ("ix_etiqueta_nome", false), ("ix_gasto_dia", false)]);
        // A tabela de ligação: as colunas na ordem das tabelas, a chave composta.
        let ligacao = e.tabela("etiqueta_gasto").unwrap();
        let colunas: Vec<String> = ligacao.colunas.iter().map(|c| format!("{} {}", c.nome, c.descricao())).collect();
        assert_eq!(colunas, ["etiqueta_id inteiro → etiqueta", "gasto_id inteiro → gasto"]);
        assert_eq!(ligacao.chave, ["etiqueta_id", "gasto_id"]);
        let padroes: Vec<String> = padroes.iter().map(|((t, c), v)| format!("{t}.{c} = {v:?}")).collect();
        assert_eq!(
            padroes,
            [
                "gasto.obs = Texto(\"-\")",
                "gasto.pago = Booleano(true)",
                "gasto.taxa = Float(2.5)",
                "gasto.valor = Texto(\"1.5\")",
                "gasto.vezes = Inteiro(3)",
            ]
        );
    }

    #[test]
    fn t153_tabela_repetida_entre_modulos() {
        let a = programa("modelo Nota\n    texto: string\nend\n");
        let b = programa("modelo Nota\n    texto: string\nend\n");
        assert_eq!(
            esquema_dos_modelos(&[("a", &a), ("b", &b)]).unwrap_err(),
            "os modelos 'Nota' (a) e 'Nota' (b) usam a mesma tabela 'nota': mude o nome de um deles."
        );
    }

    #[test]
    fn t153_tabela_do_binario() {
        let t = tabela_de_migracoes(&[("0001_inicial".into(), "[[operacao]]\nx = \"y\"\n".into())]);
        assert!(
            t.ends_with(
                "pub static TITAN_MIGRACOES: &[titan_db::Migracao] = &[\n    titan_db::Migracao { nome: \"0001_inicial\", \
                 texto: \"[[operacao]]\\nx = \\\"y\\\"\\n\" },\n];\n"
            ),
            "{t}"
        );
    }
}
