//! A diferença entre o estado das migrações e os modelos: a próxima
//! migração.

use std::collections::{BTreeMap, BTreeSet};

use crate::operacao::pode_mudar;
use crate::{ColunaDef, Esquema, Fixo, Operacao, TabelaDef, TipoDb};

/// O `padrao` de cada campo, por `(tabela, coluna)`: o valor das linhas que
/// já existem quando a coluna obrigatória entra.
pub type Padroes = BTreeMap<(String, String), Fixo>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diferenca {
    pub operacoes: Vec<Operacao>,
    /// O que quem cria a migração deve conferir antes de aplicá-la.
    pub avisos: Vec<String>,
}

impl Diferenca {
    /// O nome da migração quando quem a cria não dá um: `inicial`, a tabela
    /// que ela toca, ou `alteracoes`.
    pub fn nome_sugerido(&self, primeira: bool) -> String {
        if primeira {
            return "inicial".into();
        }
        let tabelas: BTreeSet<&str> = self.operacoes.iter().map(Operacao::tabela).collect();
        match tabelas.into_iter().collect::<Vec<_>>().as_slice() {
            [uma] => (*uma).to_string(),
            _ => "alteracoes".into(),
        }
    }
}

/// As operações que levam `atual` a `desejado`, em fases, para a ordem valer
/// nos três bancos: os índices saem; as colunas saem ou mudam; as tabelas
/// saem (as dependentes primeiro); as tabelas entram (as referenciadas
/// primeiro); as colunas entram; as chaves estrangeiras para tabelas novas;
/// os índices entram. Num ciclo de chaves estrangeiras, a tabela entra sem a
/// chave, que vem depois, e sai depois de perdê-la.
pub fn diferenca(atual: &Esquema, desejado: &Esquema, padroes: &Padroes) -> Result<Diferenca, String> {
    let mut avisos = Vec::new();
    let [mut tira_indice, mut tira_coluna, mut muda, mut apaga, mut cria, mut poe_coluna, mut muda_depois, mut poe_indice]: [Vec<Operacao>; 8] =
        Default::default();
    let novas: BTreeSet<&str> =
        desejado.tabelas.keys().filter(|t| !atual.tabelas.contains_key(*t)).map(String::as_str).collect();
    let velhas: BTreeSet<&str> =
        atual.tabelas.keys().filter(|t| !desejado.tabelas.contains_key(*t)).map(String::as_str).collect();

    for (nome, b) in &desejado.tabelas {
        let Some(a) = atual.tabela(nome) else { continue };
        if a.chave != b.chave {
            return Err(format!(
                "a chave de '{nome}' mudou de ({}) para ({}): isso não é automático.",
                a.chave.join(", "),
                b.chave.join(", ")
            ));
        }
        for i in &a.indices {
            if b.indice(&i.nome) != Some(i) {
                tira_indice.push(Operacao::RemoverIndice { tabela: nome.clone(), indice: i.clone() });
            }
        }
        for i in &b.indices {
            if a.indice(&i.nome) != Some(i) {
                poe_indice.push(Operacao::CriarIndice { tabela: nome.clone(), indice: i.clone() });
            }
        }
        let saem: Vec<&ColunaDef> = a.colunas.iter().filter(|c| b.coluna(&c.nome).is_none()).collect();
        let entram: Vec<&ColunaDef> = b.colunas.iter().filter(|c| a.coluna(&c.nome).is_none()).collect();
        for c in &saem {
            let preencher = if c.nulo { None } else { zero(c.tipo) };
            tira_coluna.push(Operacao::RemoverColuna { tabela: nome.clone(), coluna: (*c).clone(), preencher });
        }
        for c in &entram {
            let preencher = if c.nulo { None } else { preenche(nome, c, padroes, &mut avisos) };
            poe_coluna.push(Operacao::AdicionarColuna { tabela: nome.clone(), coluna: (*c).clone(), preencher });
        }
        for cb in &b.colunas {
            let Some(ca) = a.coluna(&cb.nome) else { continue };
            if ca == cb {
                continue;
            }
            if ca.tipo == TipoDb::Id || cb.tipo == TipoDb::Id {
                return Err(format!("a coluna '{}' de '{nome}' é o id e não muda.", ca.nome));
            }
            pode_mudar(&ca.nome, ca.tipo, cb.tipo).map_err(|e| format!("em '{nome}': {e}"))?;
            let preencher = match (ca.nulo, cb.nulo) {
                (true, false) => preenche(nome, cb, padroes, &mut avisos),
                // Para a volta, que torna a coluna obrigatória de novo.
                (false, true) if ca.referencia.is_none() => {
                    padroes.get(&(nome.clone(), ca.nome.clone())).cloned().or_else(|| zero(ca.tipo))
                }
                _ => None,
            };
            let vai_para_nova = cb.referencia.as_deref().is_some_and(|r| novas.contains(r));
            let vem_de_velha = ca.referencia.as_deref().is_some_and(|r| velhas.contains(r));
            if vai_para_nova && vem_de_velha {
                // A velha só sai depois de perder a chave, e a nova só
                // recebe a chave depois de existir: duas mudanças.
                let meio = ColunaDef { referencia: None, ..cb.clone() };
                muda.push(Operacao::MudarColuna { tabela: nome.clone(), de: ca.clone(), para: meio.clone(), preencher: preencher.clone() });
                muda_depois.push(Operacao::MudarColuna { tabela: nome.clone(), de: meio, para: cb.clone(), preencher: None });
            } else {
                let op = Operacao::MudarColuna { tabela: nome.clone(), de: ca.clone(), para: cb.clone(), preencher };
                if vai_para_nova { muda_depois.push(op) } else { muda.push(op) }
            }
        }
        // A chave estrangeira não se renomeia (`renomear_coluna` a recusa).
        for s in saem.iter().filter(|s| s.referencia.is_none()) {
            if let Some(e) = entram.iter().find(|e| e.tipo == s.tipo && e.referencia.is_none()) {
                avisos.push(format!(
                    "em '{nome}', '{}' sai e '{}' entra, do mesmo tipo: se for uma renomeação, troque \
                     as duas operações por `renomear_coluna = \"{}\"` com `para = \"{}\"`, ou os dados \
                     de '{}' se perdem.",
                    s.nome, e.nome, s.nome, e.nome, s.nome
                ));
            }
        }
    }

    // As tabelas que saem: os índices antes, as dependentes primeiro.
    let mut saindo: BTreeMap<&str, TabelaDef> =
        velhas.iter().map(|t| (*t, atual.tabelas[*t].clone())).collect();
    for t in saindo.values() {
        for i in &t.indices {
            tira_indice.push(Operacao::RemoverIndice { tabela: t.nome.clone(), indice: i.clone() });
        }
    }
    while !saindo.is_empty() {
        let livre = saindo
            .keys()
            .find(|x| !saindo.values().any(|y| y.nome != **x && aponta(y, x)))
            .copied();
        let x = match livre {
            Some(x) => x,
            None => {
                // Um ciclo: quem aponta para a menor perde a chave antes.
                let x = *saindo.keys().next().unwrap();
                for y in saindo.values_mut().filter(|y| y.nome != x) {
                    for c in y.colunas.iter_mut().filter(|c| c.referencia.as_deref() == Some(x)) {
                        let sem = ColunaDef { referencia: None, ..c.clone() };
                        muda.push(Operacao::MudarColuna { tabela: y.nome.clone(), de: c.clone(), para: sem.clone(), preencher: None });
                        *c = sem;
                    }
                }
                x
            }
        };
        let t = saindo.remove(x).unwrap();
        apaga.push(Operacao::ApagarTabela { tabela: t.nome, colunas: t.colunas, chave: t.chave });
    }

    // As tabelas que entram: as referenciadas primeiro.
    let mut entrando: BTreeMap<&str, &TabelaDef> = novas.iter().map(|t| (*t, &desejado.tabelas[*t])).collect();
    while !entrando.is_empty() {
        let pronta = entrando
            .iter()
            .find(|(_, t)| t.chaves_estrangeiras().all(|(_, r)| r == t.nome || !entrando.contains_key(r)))
            .map(|(n, _)| *n);
        let (x, cortadas) = match pronta {
            Some(x) => (x, Vec::new()),
            None => {
                let x = *entrando.keys().next().unwrap();
                let t = entrando[x];
                let cortadas: Vec<&ColunaDef> = t
                    .colunas
                    .iter()
                    .filter(|c| c.referencia.as_deref().is_some_and(|r| r != x && entrando.contains_key(r)))
                    .collect();
                (x, cortadas)
            }
        };
        let t = entrando.remove(x).unwrap();
        let colunas = t
            .colunas
            .iter()
            .map(|c| if cortadas.contains(&c) { ColunaDef { referencia: None, ..c.clone() } } else { c.clone() })
            .collect();
        for c in cortadas {
            let sem = ColunaDef { referencia: None, ..c.clone() };
            muda_depois.push(Operacao::MudarColuna { tabela: t.nome.clone(), de: sem, para: c.clone(), preencher: None });
        }
        cria.push(Operacao::CriarTabela { tabela: t.nome.clone(), colunas, chave: t.chave.clone() });
        for i in &t.indices {
            poe_indice.push(Operacao::CriarIndice { tabela: t.nome.clone(), indice: i.clone() });
        }
    }

    let operacoes = [tira_indice, tira_coluna, muda, apaga, cria, poe_coluna, muda_depois, poe_indice]
        .into_iter()
        .flatten()
        .collect();
    Ok(Diferenca { operacoes, avisos })
}

fn aponta(t: &TabelaDef, alvo: &str) -> bool {
    t.chaves_estrangeiras().any(|(_, r)| r == alvo)
}

/// O zero do tipo, onde há um que sirva.
fn zero(tipo: TipoDb) -> Option<Fixo> {
    match tipo {
        TipoDb::Inteiro => Some(Fixo::Inteiro(0)),
        TipoDb::Float => Some(Fixo::Float(0.0)),
        TipoDb::Decimal { .. } => Some(Fixo::Texto("0".into())),
        TipoDb::Texto { .. } => Some(Fixo::Texto(String::new())),
        TipoDb::Booleano => Some(Fixo::Booleano(false)),
        TipoDb::Id | TipoDb::Data | TipoDb::DataHora | TipoDb::Enum => None,
    }
}

/// O valor das linhas que já existem para a coluna que fica obrigatória: o
/// `padrao` do campo, ou o zero do tipo (com aviso). Sem nenhum dos dois, a
/// migração só passa com a tabela vazia, e o aviso diz isso.
fn preenche(tabela: &str, c: &ColunaDef, padroes: &Padroes, avisos: &mut Vec<String>) -> Option<Fixo> {
    if let Some(r) = &c.referencia {
        avisos.push(format!(
            "'{tabela}.{}' é obrigatória e aponta para '{r}': a migração só passa com '{tabela}' \
             vazia. Se já há linhas, faça a relação opcional, preencha e depois a torne obrigatória.",
            c.nome
        ));
        return None;
    }
    if let Some(p) = padroes.get(&(tabela.to_string(), c.nome.clone())) {
        return Some(p.clone());
    }
    match zero(c.tipo) {
        Some(z) => {
            avisos.push(format!(
                "as linhas que já existem em '{tabela}' recebem '{}' = {}: confira o `preencher`, \
                 ou dê um `padrao` ao campo e crie a migração de novo.",
                c.nome,
                match &z {
                    Fixo::Texto(s) if s.is_empty() => "\"\"".to_string(),
                    Fixo::Texto(s) => s.clone(),
                    Fixo::Inteiro(n) => n.to_string(),
                    Fixo::Float(x) => format!("{x:?}"),
                    Fixo::Booleano(b) => b.to_string(),
                }
            ));
            Some(z)
        }
        None => {
            avisos.push(format!(
                "'{tabela}.{}' é obrigatória e não tem `padrao`: a migração só passa com '{tabela}' \
                 vazia. Dê um `padrao` ao campo, ou escreva o `preencher` na migração.",
                c.nome
            ));
            None
        }
    }
}
