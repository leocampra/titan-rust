//! O esquema: as tabelas como o replay das migrações as deixa, ou como os
//! modelos as querem.

use std::collections::BTreeMap;

use crate::TipoDb;

/// Uma coluna. A chave estrangeira aponta sempre para o `id` da
/// `referencia`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColunaDef {
    pub nome: String,
    pub tipo: TipoDb,
    pub nulo: bool,
    pub referencia: Option<String>,
}

impl ColunaDef {
    pub fn nova(nome: &str, tipo: TipoDb) -> ColunaDef {
        ColunaDef { nome: nome.to_string(), tipo, nulo: false, referencia: None }
    }

    /// `texto até 60?`, `inteiro → categoria`: para o `estado` e os erros.
    pub fn descricao(&self) -> String {
        let mut s = descricao_do_tipo(self.tipo);
        if self.nulo {
            s.push('?');
        }
        if let Some(r) = &self.referencia {
            s.push_str(&format!(" → {r}"));
        }
        s
    }
}

pub fn descricao_do_tipo(tipo: TipoDb) -> String {
    match tipo {
        TipoDb::Id => "id".into(),
        TipoDb::Inteiro => "inteiro".into(),
        TipoDb::Float => "float".into(),
        TipoDb::Decimal { casas } => format!("decimal com {casas} casas"),
        TipoDb::Texto { maximo: Some(n) } => format!("texto até {n}"),
        TipoDb::Texto { maximo: None } => "texto".into(),
        TipoDb::Booleano => "booleano".into(),
        TipoDb::Data => "data".into(),
        TipoDb::DataHora => "data_hora".into(),
        TipoDb::Enum => "enum".into(),
    }
}

/// Um índice que o modelo declarou (`unico` ou `indice`). O índice de cada
/// chave estrangeira não entra aqui: vem com ela ([`nome_de_restricao`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndiceDef {
    pub nome: String,
    pub colunas: Vec<String>,
    pub unico: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabelaDef {
    pub nome: String,
    /// Na ordem do `CREATE TABLE`; a coluna que entra depois vai ao fim.
    pub colunas: Vec<ColunaDef>,
    /// A chave primária composta (a tabela de ligação). Vazia: a coluna
    /// `id`.
    pub chave: Vec<String>,
    pub indices: Vec<IndiceDef>,
}

impl TabelaDef {
    pub fn coluna(&self, nome: &str) -> Option<&ColunaDef> {
        self.colunas.iter().find(|c| c.nome == nome)
    }

    pub fn indice(&self, nome: &str) -> Option<&IndiceDef> {
        self.indices.iter().find(|i| i.nome == nome)
    }

    /// As chaves estrangeiras, na ordem das colunas.
    pub fn chaves_estrangeiras(&self) -> impl Iterator<Item = (&ColunaDef, &str)> {
        self.colunas.iter().filter_map(|c| c.referencia.as_deref().map(|r| (c, r)))
    }
}

/// O banco inteiro, pelo nome de cada tabela.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Esquema {
    pub tabelas: BTreeMap<String, TabelaDef>,
}

impl Esquema {
    pub fn tabela(&self, nome: &str) -> Option<&TabelaDef> {
        self.tabelas.get(nome)
    }

    /// As tabelas cujas colunas apontam para `alvo`, menos ela mesma.
    pub fn dependentes(&self, alvo: &str) -> Vec<&str> {
        self.tabelas
            .values()
            .filter(|t| t.nome != alvo && t.chaves_estrangeiras().any(|(_, r)| r == alvo))
            .map(|t| t.nome.as_str())
            .collect()
    }
}

/// O nome de um índice ou restrição: `uq_gasto_nome` (`unico`),
/// `ix_gasto_data` (`indice`), `fk_gasto_categoria_id` (a chave estrangeira
/// e o índice dela). O Postgres corta nomes acima de 63 bytes calado, e o
/// MySQL os recusa acima de 64: o nome longo é cortado aqui, com um hash do
/// nome inteiro, para continuar único e estável.
pub fn nome_de_restricao(prefixo: &str, tabela: &str, coluna: &str) -> String {
    let nome = format!("{prefixo}_{tabela}_{coluna}");
    if nome.len() <= 63 {
        return nome;
    }
    let mut corte = 54;
    while !nome.is_char_boundary(corte) {
        corte -= 1;
    }
    format!("{}_{:08x}", &nome[..corte], fnv(&nome) as u32)
}

fn fnv(texto: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in texto.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_restricao_cabem_em_63_bytes() {
        assert_eq!(nome_de_restricao("uq", "categoria", "nome"), "uq_categoria_nome");
        let longo = nome_de_restricao("fk", "item_do_pedido_com_um_nome_bem_comprido", "categoria_de_produto_id");
        assert_eq!(longo.len(), 63, "{longo}");
        assert!(longo.starts_with("fk_item_do_pedido_com_um_nome_bem_comprido_categoria_"), "{longo}");
        // Estável, e diferente para nomes que só diferem no fim.
        assert_eq!(longo, nome_de_restricao("fk", "item_do_pedido_com_um_nome_bem_comprido", "categoria_de_produto_id"));
        assert_ne!(longo, nome_de_restricao("fk", "item_do_pedido_com_um_nome_bem_comprido", "categoria_de_produto_ix"));
    }

    #[test]
    fn descricoes() {
        let mut c = ColunaDef::nova("categoria_id", TipoDb::Inteiro);
        c.nulo = true;
        c.referencia = Some("categoria".into());
        assert_eq!(c.descricao(), "inteiro? → categoria");
        assert_eq!(ColunaDef::nova("v", TipoDb::Decimal { casas: 2 }).descricao(), "decimal com 2 casas");
        assert_eq!(ColunaDef::nova("n", TipoDb::Texto { maximo: Some(60) }).descricao(), "texto até 60");
    }
}
