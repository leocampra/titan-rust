//! A análise do programa para o editor (Titan Web, T191).
//!
//! O `titanc` para no primeiro arquivo que não lê, porque não há o que
//! compilar sem ele. No editor, o arquivo que não se lê é o que o autor está
//! escrevendo agora, e os outros têm de continuar com os tipos, as definições
//! e os erros **deles**. Aqui o programa inteiro é conferido com o que se tem:
//!
//! - o texto de cada arquivo é o que está aberto no editor, salvo ou não, e o
//!   do disco para os outros ([`Fontes`]);
//! - um arquivo com erro de sintaxe entra no programa como estava antes
//!   ([`Fontes::antes`]), e só o erro novo aparece nele;
//! - cada erro sai com o arquivo em que está, o `.titan`, o `.html`, o
//!   `titan.toml` ou o de `traducoes/`, sem o caminho dentro da mensagem;
//! - um erro que seria só consequência de outro não aparece, como no
//!   compilador.
//!
//! As conferências são as do driver ([`crate::driver::checa`]), e não uma
//! cópia: o editor não aponta um erro que o `titanc` não daria.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::ast::{Componente, Loc, TopLevel};
use crate::checker::{
    Alvo, CheckError, CheckedProgram, Exportacoes, ModuloExportado, RotaChecada, SEM_DEFINICAO, ScopeSnapshot,
    ScopedSymbol, SymbolUse, TarefaChecada, texto_do_tipo, type_name,
};
use crate::codegen;
use crate::driver;
use crate::grafo::{self, Fontes, Grafo, GrafoError, Modulo};
use crate::manifesto::{self, Manifesto};
use crate::traducoes::{self, Traducoes};
use crate::types::Type;
use crate::visao;

/// O que há de errado num arquivo.
#[derive(Debug, Clone, PartialEq)]
pub struct Problema {
    pub caminho: PathBuf,
    pub loc: Loc,
    pub mensagem: String,
    /// Não impede a compilação.
    pub aviso: bool,
}

/// O programa, com o que se sabe dele.
pub struct Analise {
    /// O `titan.toml`; `None` num arquivo único.
    pub manifesto: Option<PathBuf>,
    pub grafo: Grafo,
    /// Na ordem de `grafo.modulos`.
    pub checados: Vec<CheckedProgram>,
    pub exports: Exportacoes,
    pub problemas: Vec<Problema>,
    /// Os arquivos com erro de sintaxe: os tipos deles são os do texto de
    /// antes, e as posições também.
    pub ilegiveis: HashSet<PathBuf>,
}

/// Um arquivo do programa: o módulo dele e, num `.html`, o índice do template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lugar {
    pub modulo: usize,
    pub template: Option<usize>,
}

/// O `titan.toml` do programa a que `arquivo` pode pertencer: o mais próximo,
/// subindo as pastas. O compilador só olha ao lado do arquivo de entrada, e o
/// editor não sabe qual é ele.
pub fn manifesto_de(arquivo: &Path) -> Option<PathBuf> {
    arquivo.ancestors().skip(1).map(|pasta| pasta.join(manifesto::NOME_ARQUIVO)).find(|m| m.is_file())
}

/// O caminho sem `.` nem `..`: é por ele que o editor e o compilador falam do
/// mesmo arquivo.
pub fn normaliza(caminho: &Path) -> PathBuf {
    let mut saida = PathBuf::new();
    for parte in caminho.components() {
        match parte {
            Component::CurDir => {}
            Component::ParentDir if saida.file_name().is_some() => {
                saida.pop();
            }
            outra => saida.push(outra),
        }
    }
    saida
}

/// Analisa o programa de um `titan.toml`. Se nem o texto de agora nem o de
/// antes se leem, só os problemas dele: sem o manifesto não se sabe quais são
/// os módulos.
pub fn do_projeto(manifesto: &Path, fontes: &dyn Fontes) -> Result<Analise, Vec<Problema>> {
    let mut problemas = Vec::new();
    let mut ilegiveis = HashSet::new();
    let lido = match le_manifesto(manifesto, fontes) {
        Ok(m) => Some(m),
        Err(problema) => {
            problemas.push(problema);
            ilegiveis.insert(normaliza(manifesto));
            fontes.antes(manifesto).and_then(|texto| manifesto::analisar(&texto, manifesto).ok())
        }
    };
    let Some(lido) = lido else {
        return Err(problemas);
    };
    Ok(analisa(&lido.principal.clone(), Some((manifesto, &lido)), fontes, problemas, ilegiveis))
}

/// Analisa um arquivo que não está em projeto nenhum.
pub fn do_arquivo(caminho: &Path, fontes: &dyn Fontes) -> Analise {
    analisa(caminho, None, fontes, Vec::new(), HashSet::new())
}

fn le_manifesto(caminho: &Path, fontes: &dyn Fontes) -> Result<Manifesto, Problema> {
    let problema = |loc, mensagem| Problema { caminho: normaliza(caminho), loc, mensagem, aviso: false };
    let texto = fontes
        .le(caminho)
        .map_err(|e| problema(COMECO, format!("não foi possível ler o manifesto: {e}")))?;
    manifesto::analisar(&texto, caminho).map_err(|e| {
        let loc = match (e.linha, e.coluna) {
            (Some(line), Some(col)) => Loc { line, col },
            _ => onde_se_fala_de(&texto, &e.message),
        };
        problema(loc, e.message)
    })
}

const COMECO: Loc = Loc { line: 1, col: 1 };

/// Onde o `titan.toml` tem um dos nomes que a mensagem cita entre aspas: a
/// chave ou a seção com esse nome, ou a primeira linha com ele; o começo do
/// arquivo, se nenhuma.
fn onde_se_fala_de(texto: &str, mensagem: &str) -> Loc {
    let linhas = || texto.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with('#'));
    let e_a_chave = |linha: &str, nome: &str| {
        let chave = linha.split(['=', ']']).next().unwrap_or_default();
        chave.trim().trim_start_matches('[') == nome
    };
    mensagem
        .split('\'')
        .skip(1)
        .step_by(2)
        .filter(|citado| !citado.is_empty())
        .find_map(|citado| {
            let (i, linha) = linhas()
                .find(|(_, l)| e_a_chave(l, citado))
                .or_else(|| linhas().find(|(_, l)| l.contains(citado)))?;
            let em = linha.find(citado)?;
            Some(Loc { line: i + 1, col: linha[..em].chars().count() + 1 })
        })
        .unwrap_or(COMECO)
}

fn analisa(
    entrada: &Path,
    manifesto: Option<(&Path, &Manifesto)>,
    fontes: &dyn Fontes,
    mut problemas: Vec<Problema>,
    mut ilegiveis: HashSet<PathBuf>,
) -> Analise {
    let (mut grafo, mut falhas) = grafo::resolver_tolerante(entrada, manifesto.map(|(_, m)| m), fontes);
    for erro in &falhas.erros {
        let problema = da_falha(erro, &grafo, manifesto.map(|(c, _)| c), fontes);
        if matches!(erro, GrafoError::Lex { .. } | GrafoError::Parse { .. } | GrafoError::Io { .. }) {
            ilegiveis.insert(problema.caminho.clone());
        }
        problemas.push(problema);
    }

    let raiz = grafo.raiz.clone().or_else(|| entrada.parent().map(Path::to_path_buf));
    if let Some(raiz) = raiz {
        match traducoes::carrega_de(&raiz, fontes) {
            Ok(lidas) => grafo.traducoes = lidas,
            Err(erros) => {
                falhas.nas_traducoes = true;
                problemas.extend(erros.into_iter().map(|e| Problema {
                    caminho: normaliza(&e.caminho),
                    loc: e.loc,
                    mensagem: e.mensagem,
                    aviso: false,
                }));
            }
        }
    }

    let inteiro = problemas.is_empty();
    let driver::Checagem { checados, mut erros, avisos, exports } = driver::checa(&grafo, Some(&falhas));
    if erros.is_empty() && inteiro {
        erros = driver::testes_do_programa(&grafo, &checados).1;
    }
    if erros.is_empty() && inteiro {
        let sobras = driver::traducoes_sem_uso(&grafo, &checados);
        problemas.extend(sobras.into_iter().filter_map(|chave| {
            let (caminho, posicoes) = grafo.traducoes.onde.as_ref()?;
            Some(Problema {
                caminho: normaliza(caminho),
                loc: *posicoes.get(chave)?,
                mensagem: format!("nenhum `t(...)` usa a chave '{chave}'."),
                aviso: true,
            })
        }));
    }
    let do_checker = |(i, erro): (usize, CheckError), aviso| no_arquivo(&grafo.modulos[i], erro, aviso);
    let do_checker = erros.into_iter().map(|e| do_checker(e, false)).chain(avisos.into_iter().map(|e| do_checker(e, true)));
    // Num arquivo que não se lê, as posições seriam as do texto de antes.
    problemas.extend(do_checker.filter(|p| !ilegiveis.contains(&p.caminho)));
    // Um módulo que o compilador escreveu (o admin) não se abre no editor.
    problemas.retain(|p| !p.caminho.starts_with(format!("<{}>", crate::admin::MODULO)));

    Analise { manifesto: manifesto.map(|(c, _)| normaliza(c)), grafo, checados, exports, problemas, ilegiveis }
}

/// Um erro do checker, no `.titan` ou no `.html` em que está.
fn no_arquivo(modulo: &Modulo, erro: CheckError, aviso: bool) -> Problema {
    if let Some((k, loc)) = visao::posicao_no_template(erro.loc)
        && let Some(caminho) = modulo.templates.get(k)
    {
        return Problema {
            caminho: normaliza(caminho),
            loc,
            mensagem: visao::traduz_mensagem(&erro.message),
            aviso,
        };
    }
    Problema { caminho: normaliza(&modulo.caminho), loc: erro.loc, mensagem: erro.message, aviso }
}

/// Uma falha do grafo, no arquivo que o autor tem de mudar.
fn da_falha(erro: &GrafoError, grafo: &Grafo, manifesto: Option<&Path>, fontes: &dyn Fontes) -> Problema {
    let problema = |caminho: &Path, loc, mensagem| Problema { caminho: normaliza(caminho), loc, mensagem, aviso: false };
    // O que não tem arquivo próprio é do titan.toml, se há um.
    let geral = |mensagem: String| match manifesto {
        Some(toml) => {
            let texto = fontes.le(toml).unwrap_or_default();
            problema(toml, onde_se_fala_de(&texto, &mensagem), mensagem)
        }
        None => problema(&grafo.principal().caminho, COMECO, mensagem),
    };
    let importa = |modulo: &Modulo, nome: &str| {
        modulo.programa.iter().find_map(|top| match top {
            TopLevel::TopLevelImport { loc, modname, .. } if modname == nome => Some(*loc),
            _ => None,
        })
    };
    match erro {
        GrafoError::Lex { caminho, source, .. } => problema(caminho, source.loc, source.message.clone()),
        GrafoError::Parse { caminho, source, .. } => problema(caminho, source.loc, source.message.clone()),
        GrafoError::ModuloNaoDeclarado { de, nome, loc, declarados } => {
            let dono = grafo.modulos.iter().find(|m| grafo.nome_visivel(m) == *de);
            let caminho = dono.map_or(&grafo.principal().caminho, |m| &m.caminho);
            let declarados = if declarados.is_empty() {
                "o titan.toml não declara nenhum".to_string()
            } else {
                format!("os do titan.toml são {}", declarados.join(", "))
            };
            problema(
                caminho,
                *loc,
                format!("o módulo '{nome}' não existe: não é uma capability, e {declarados}. Declare-o em [modulos]."),
            )
        }
        GrafoError::Ciclo { caminho } => {
            let de = grafo.modulo(&caminho[0]);
            match de.and_then(|m| Some((m, importa(m, &caminho[1])?))) {
                Some((m, loc)) => problema(&m.caminho, loc, erro.to_string()),
                None => geral(erro.to_string()),
            }
        }
        GrafoError::Manifesto(_) | GrafoError::Io { .. } | GrafoError::Teste(_) => geral(erro.to_string()),
    }
}

impl Analise {
    /// Todos os arquivos em que um problema pode aparecer.
    pub fn arquivos(&self) -> HashSet<PathBuf> {
        let dos_modulos = self.grafo.modulos.iter().flat_map(|m| std::iter::once(&m.caminho).chain(&m.templates));
        dos_modulos
            .map(|c| normaliza(c))
            .chain(self.manifesto.clone())
            .chain(self.problemas.iter().map(|p| p.caminho.clone()))
            .collect()
    }

    /// O módulo do arquivo, e qual dos templates dele, se é um `.html`.
    pub fn lugar(&self, caminho: &Path) -> Option<Lugar> {
        self.grafo.modulos.iter().enumerate().find_map(|(i, m)| {
            if normaliza(&m.caminho) == caminho {
                return Some(Lugar { modulo: i, template: None });
            }
            let k = m.templates.iter().position(|t| normaliza(t) == caminho)?;
            Some(Lugar { modulo: i, template: Some(k) })
        })
    }

    pub fn traducoes(&self) -> &Traducoes {
        &self.grafo.traducoes
    }

    /// O nome sob o cursor. `None` num arquivo com erro de sintaxe, em que as
    /// posições são as do texto de antes.
    pub fn uso_em(&self, caminho: &Path, cursor: Loc) -> Option<&SymbolUse> {
        if self.ilegiveis.contains(caminho) {
            return None;
        }
        let lugar = self.lugar(caminho)?;
        self.checados[lugar.modulo].uses.iter().find(|u| {
            no_lugar(u.use_loc, lugar).is_some_and(|loc| {
                loc.line == cursor.line && (loc.col..loc.col + u.name.chars().count()).contains(&cursor.col)
            })
        })
    }

    /// Onde o nome foi declarado; `None` no que é da linguagem.
    pub fn definicao(&self, caminho: &Path, uso: &SymbolUse) -> Option<(PathBuf, Loc)> {
        if uso.def_loc == SEM_DEFINICAO {
            return None;
        }
        let modulo = match &uso.modulo {
            Some(nome) => self.grafo.modulo(nome)?,
            None => &self.grafo.modulos[self.lugar(caminho)?.modulo],
        };
        // A variável de um `{#para}` é declarada no próprio template.
        match visao::posicao_no_template(uso.def_loc) {
            Some((k, loc)) => Some((normaliza(modulo.templates.get(k)?), loc)),
            None => Some((normaliza(&modulo.caminho), uso.def_loc)),
        }
    }
}

/// Um membro que o editor oferece depois do ponto, ou um nome à vista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nome {
    pub nome: String,
    /// O tipo, a assinatura, ou o que o nome é.
    pub detalhe: String,
    pub especie: Especie,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Especie {
    Variavel,
    Campo,
    Funcao,
    Metodo,
    Modulo,
    Record,
    Enum,
    Variante,
    Componente,
}

impl Nome {
    pub fn novo(nome: impl Into<String>, detalhe: impl Into<String>, especie: Especie) -> Nome {
        Nome { nome: nome.into(), detalhe: detalhe.into(), especie }
    }
}

impl Analise {
    /// Os nomes à vista no cursor, os de dentro antes dos de fora.
    pub fn a_vista(&self, lugar: Lugar, cursor: Loc) -> Vec<&ScopedSymbol> {
        let do_bloco = self.escopo(lugar, cursor);
        let do_arquivo = self.checados.get(lugar.modulo).and_then(|c| c.scopes.last());
        let mut vistos = HashSet::new();
        do_bloco.into_iter().chain(do_arquivo).flat_map(|s| &s.symbols).filter(|s| vistos.insert(&s.name)).collect()
    }

    /// O menor bloco que contém o cursor.
    ///
    /// Num template, os blocos do componente começam no `.titan` e terminam
    /// na última expressão do `.html`: depois dela, vale o maior deles.
    fn escopo(&self, lugar: Lugar, cursor: Loc) -> Option<&ScopeSnapshot> {
        let escopos = &self.checados.get(lugar.modulo)?.scopes;
        let extensao = |s: &&ScopeSnapshot| (s.end.line.saturating_sub(s.start.line), s.end.col.saturating_sub(s.start.col));
        let contem = |s: &&ScopeSnapshot, c: Loc| {
            (s.start.line, s.start.col) <= (c.line, c.col) && (c.line, c.col) <= (s.end.line, s.end.col)
        };
        let Some(k) = lugar.template else {
            return escopos.iter().filter(|s| contem(s, cursor)).min_by_key(extensao);
        };
        let deslocado = Loc { line: cursor.line + visao::BASE_DE_LINHA * (k + 1), col: cursor.col };
        let do_template = || {
            escopos.iter().filter(|s| visao::posicao_no_template(s.end).is_some_and(|(outro, _)| outro == k))
        };
        do_template().filter(|s| contem(s, deslocado)).min_by_key(extensao).or_else(|| do_template().max_by_key(extensao))
    }

    /// O componente que um template desenha.
    pub fn componente(&self, lugar: Lugar) -> Option<&Componente> {
        self.componentes(lugar.modulo).filter(|c| c.visao.is_some()).nth(lugar.template?)
    }

    /// Os componentes que um módulo declara.
    pub fn componentes(&self, modulo: usize) -> impl Iterator<Item = &Componente> {
        self.grafo.modulos[modulo].programa.iter().filter_map(|top| match top {
            TopLevel::TopLevelComponente(c) => Some(c),
            _ => None,
        })
    }

    /// Os módulos do programa que o `modulo` importa: o nome local e o índice.
    pub fn importados(&self, modulo: usize) -> Vec<(String, usize)> {
        let programa = &self.grafo.modulos[modulo].programa;
        programa
            .iter()
            .filter_map(|top| match top {
                TopLevel::TopLevelImport { localname, modname, .. } => {
                    let i = self.grafo.modulos.iter().position(|m| m.nome == *modname)?;
                    Some((localname.clone(), i))
                }
                _ => None,
            })
            .collect()
    }

    /// O que um módulo do programa oferece depois do ponto: as funções, os
    /// tipos e as variantes. Sem o que o compilador escreveu nele.
    pub fn membros_do_modulo(&self, modulo: &str) -> Vec<Nome> {
        let Some(e) = self.exports.get(modulo) else {
            return Vec::new();
        };
        let componentes: HashSet<&str> = match self.grafo.modulos.iter().position(|m| m.nome == modulo) {
            Some(i) => self.componentes(i).map(|c| c.nome.as_str()).collect(),
            None => HashSet::new(),
        };
        let mut nomes: Vec<Nome> = Vec::new();
        for (nome, ty) in &e.funcs {
            let parametros = e.parametros.get(nome).map(Vec::as_slice).unwrap_or_default();
            nomes.push(Nome::novo(nome, assinatura(ty, parametros), Especie::Funcao));
        }
        for nome in e.records.keys() {
            nomes.push(match (componentes.contains(nome.as_str()), e.modelos.contains_key(nome)) {
                (true, _) => Nome::novo(nome, "componente", Especie::Componente),
                (_, true) => Nome::novo(nome, "modelo", Especie::Record),
                _ => Nome::novo(nome, "record", Especie::Record),
            });
        }
        for (nome, ty) in &e.enums {
            nomes.push(Nome::novo(nome, "enum", Especie::Enum));
            if let Type::Sum { variants, .. } = ty {
                nomes.extend(variants.iter().map(|(v, _)| Nome::novo(v, format!("variante de {nome}"), Especie::Variante)));
            }
        }
        let instancias: HashSet<String> = componentes.iter().map(|c| Componente::nome_da_instancia(c)).collect();
        nomes.retain(|n| !n.nome.starts_with("titan_") && !instancias.contains(&n.nome));
        nomes.sort_by(|a, b| a.nome.cmp(&b.nome));
        nomes
    }

    /// O módulo que declara o record: o próprio, ou o de um tipo importado.
    fn dono_do_record(&self, modulo: usize, record: &str) -> Option<&ModuloExportado> {
        let nome = &self.grafo.modulos.get(modulo)?.nome;
        let tem = |e: &&ModuloExportado| e.records.contains_key(record);
        self.exports.get(nome).filter(tem).or_else(|| self.exports.values().find(tem))
    }

    /// Os campos de um record, na ordem da declaração, com o tipo de cada um.
    pub fn campos(&self, modulo: usize, record: &str) -> Vec<(String, String)> {
        match self.dono_do_record(modulo, record).and_then(|e| e.records.get(record)) {
            Some(Type::Record { fields, .. }) => fields.iter().map(|(n, t)| (n.clone(), type_name(t))).collect(),
            _ => Vec::new(),
        }
    }

    /// Os métodos de um record ou, com `estaticos`, as funções associadas.
    pub fn metodos(&self, modulo: usize, record: &str, estaticos: bool) -> Vec<Nome> {
        let Some(metodos) = self.dono_do_record(modulo, record).and_then(|e| e.metodos.get(record)) else {
            return Vec::new();
        };
        let especie = if estaticos { Especie::Funcao } else { Especie::Metodo };
        let mut nomes: Vec<Nome> = metodos
            .iter()
            .filter(|(nome, m)| m.estatico == estaticos && !nome.starts_with("titan_"))
            .map(|(nome, m)| {
                let ty = Type::Function { params: m.params.clone(), rettypes: m.rettypes.clone() };
                Nome::novo(nome, texto_do_tipo(&ty), especie)
            })
            .collect();
        nomes.sort_by(|a, b| a.nome.cmp(&b.nome));
        nomes
    }

    /// O que um método ou uma função associada devolve.
    pub fn retorno_do_metodo(&self, modulo: usize, record: &str, metodo: &str) -> Option<String> {
        let metodos = self.dono_do_record(modulo, record)?.metodos.get(record)?;
        metodos.get(metodo)?.rettypes.first().map(type_name)
    }

    /// As relações de um modelo, para o `com(...)`.
    pub fn relacoes(&self, modulo: usize, record: &str) -> Vec<String> {
        let modelo = self.dono_do_record(modulo, record).and_then(|e| e.modelos.get(record));
        modelo.iter().flat_map(|m| &m.relacoes).map(|r| r.campo().to_string()).collect()
    }

    /// O record é um `modelo`: `Produto.` começa uma consulta.
    pub fn e_modelo(&self, modulo: usize, record: &str) -> bool {
        self.dono_do_record(modulo, record).is_some_and(|e| e.modelos.contains_key(record))
    }

    /// O tipo que uma função do módulo devolve.
    pub fn retorno(&self, modulo: usize, funcao: &str) -> Option<String> {
        let e = self.exports.get(&self.grafo.modulos.get(modulo)?.nome)?;
        match e.funcs.get(funcao)? {
            Type::Function { rettypes, .. } => rettypes.first().map(type_name),
            _ => None,
        }
    }

    /// As rotas do programa, sem as do admin.
    pub fn rotas(&self) -> Vec<&RotaChecada> {
        let rotas = self.checados.get(self.grafo.principal).and_then(|c| codegen::rotas_de(&c.program));
        rotas.unwrap_or_default().iter().filter(|r| !r.nome.starts_with(crate::admin::MODULO)).collect()
    }

    pub fn tarefas(&self) -> &[TarefaChecada] {
        self.checados.get(self.grafo.principal).map(|c| codegen::tarefas_de(&c.program)).unwrap_or_default()
    }

    /// Onde está a função de uma rota ou de uma tarefa.
    pub fn onde_do_alvo(&self, alvo: &Alvo) -> Option<(PathBuf, Loc)> {
        let modulo = match &alvo.modulo {
            Some(nome) => self.grafo.modulo(nome)?,
            None => self.grafo.principal(),
        };
        Some((normaliza(&modulo.caminho), *self.exports.get(&modulo.nome)?.onde.nomes.get(&alvo.nome)?))
    }
}

/// `(id: integer, u: Usuario?): Pagina`.
fn assinatura(ty: &Type, nomes: &[String]) -> String {
    let Type::Function { params, rettypes } = ty else {
        return type_name(ty);
    };
    if nomes.len() != params.len() {
        return texto_do_tipo(ty);
    }
    let params: Vec<String> = nomes.iter().zip(params).map(|(n, t)| format!("{n}: {}", type_name(t))).collect();
    let retorno = match rettypes.as_slice() {
        [] | [Type::Nil] => String::new(),
        varios => format!(": {}", varios.iter().map(type_name).collect::<Vec<_>>().join(", ")),
    };
    format!("({}){retorno}", params.join(", "))
}

impl Traducoes {
    /// A mensagem em cada idioma, como está escrita.
    pub fn textos(&self, chave: &str) -> Vec<(String, String)> {
        let escreve = |partes: &[traducoes::Parte]| {
            partes.iter().fold(String::new(), |s, p| match p {
                traducoes::Parte::Texto(t) => s + t,
                traducoes::Parte::Valor(n) => s + "{" + n + "}",
            })
        };
        let mensagens = self.mensagens.get(chave).map(Vec::as_slice).unwrap_or_default();
        mensagens
            .iter()
            .map(|(idioma, m)| {
                let texto = match m {
                    traducoes::Mensagem::Simples(p) => escreve(p),
                    traducoes::Mensagem::Plural { um, outros, .. } => format!("{} / {}", escreve(um), escreve(outros)),
                };
                (idioma.clone(), texto)
            })
            .collect()
    }
}

/// A posição no arquivo do `lugar`; `None` se a `Loc` é de outro arquivo do
/// mesmo módulo.
pub fn no_lugar(loc: Loc, lugar: Lugar) -> Option<Loc> {
    match (visao::posicao_no_template(loc), lugar.template) {
        (Some((k, real)), Some(deste)) if k == deste => Some(real),
        (None, None) => Some(loc),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// O disco, com alguns arquivos abertos no editor por cima.
    #[derive(Default)]
    struct Abertos {
        agora: HashMap<PathBuf, String>,
        antes: HashMap<PathBuf, String>,
    }

    impl Fontes for Abertos {
        fn le(&self, caminho: &Path) -> std::io::Result<String> {
            match self.agora.get(&normaliza(caminho)) {
                Some(texto) => Ok(texto.clone()),
                None => std::fs::read_to_string(caminho),
            }
        }

        fn antes(&self, caminho: &Path) -> Option<String> {
            self.antes.get(&normaliza(caminho)).cloned()
        }
    }

    fn raiz() -> PathBuf {
        normaliza(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    fn da_loja(arquivo: &str) -> PathBuf {
        raiz().join("examples/web/loja").join(arquivo)
    }

    /// A loja com uma troca em cada arquivo; `antes` guarda o do disco.
    fn loja(trocas: &[(&str, &str, &str)], com_antes: bool) -> Analise {
        let mut abertos = Abertos::default();
        for (arquivo, de, para) in trocas {
            let caminho = da_loja(arquivo);
            let disco = std::fs::read_to_string(&caminho).expect("o arquivo da loja");
            assert_eq!(disco.matches(de).count(), 1, "{arquivo}: {de}");
            if com_antes {
                abertos.antes.insert(caminho.clone(), disco.clone());
            }
            abertos.agora.insert(caminho, disco.replace(de, para));
        }
        do_projeto(&da_loja("titan.toml"), &abertos).unwrap_or_else(|p| panic!("{p:?}"))
    }

    /// `arquivo:linha:coluna mensagem`, com `!` num aviso.
    fn mostra(a: &Analise) -> Vec<String> {
        a.problemas
            .iter()
            .map(|p| {
                let nome = p.caminho.strip_prefix(da_loja("")).unwrap_or(&p.caminho).display();
                format!("{}{nome}:{}:{} {}", if p.aviso { "!" } else { "" }, p.loc.line, p.loc.col, p.mensagem)
            })
            .collect()
    }

    /// A posição de `trecho` no arquivo da loja.
    fn posicao(arquivo: &str, trecho: &str) -> Loc {
        let texto = std::fs::read_to_string(da_loja(arquivo)).expect("lê");
        let em = texto.find(trecho).unwrap_or_else(|| panic!("{arquivo} não tem {trecho}"));
        let inicio = texto[..em].rfind('\n').map_or(0, |i| i + 1);
        Loc { line: texto[..em].matches('\n').count() + 1, col: texto[inicio..em].chars().count() + 1 }
    }

    #[test]
    fn t191_os_projetos_do_repositorio_nao_tem_problema() {
        for projeto in ["examples/web/loja", "examples/web/tarefas", "selfhost", "crates/titan-cliente/oraculo/render"] {
            let toml = raiz().join(projeto).join("titan.toml");
            let a = do_projeto(&toml, &grafo::Disco).unwrap_or_else(|p| panic!("{projeto}: {p:?}"));
            assert_eq!(mostra(&a), Vec::<String>::new(), "{projeto}");
        }
    }

    #[test]
    fn t191_o_erro_de_tipo_aparece_no_arquivo_dele_e_so_nele() {
        let a = loja(&[("src/catalogo.titan", "local resto = centavos % 100", "local resto: string = centavos % 100")], false);
        // `ui`, `telas` e o principal importam o catálogo, e não repetem nada.
        let m = mostra(&a);
        assert!(m[0].starts_with("src/catalogo.titan:29:11 tipos incompatíveis"), "{m:?}");
        assert!(m.iter().all(|m| m.starts_with("src/catalogo.titan:")), "{m:?}");

        // Numa expressão de um template, no `.html`.
        let a = loja(&[("src/cartao.html", "{produto.categoria}", "{produto.tipo}")], false);
        assert_eq!(mostra(&a), ["src/cartao.html:4:33 o record 'Produto' não tem campo 'tipo'."]);

        // O que só se confere com o programa inteiro.
        let a = loja(&[("src/cartao.html", "rota(\"detalhe\", produto.id)", "rota(\"detalhes\", produto.id)")], false);
        assert!(matches!(mostra(&a).as_slice(), [m] if m.starts_with("src/cartao.html:3:") && m.contains("quis dizer 'detalhe'?")));
    }

    #[test]
    fn t191_o_erro_de_sintaxe_nao_derruba_os_outros() {
        let quebra = ("src/catalogo.titan", "return Produto.buscar(i)", "return Produto.");
        // Com o texto de antes, o resto do programa continua conferido: o
        // erro do principal aparece junto.
        let no_principal = ("src/app.titan", "{versao = \"0.1\"}", "{versao = 1}");
        let a = loja(&[quebra, no_principal], true);
        let m = mostra(&a);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].starts_with("src/catalogo.titan:19:"), "{m:?}");
        assert!(m[1].starts_with("src/app.titan:95:"), "{m:?}");
        assert_eq!(a.ilegiveis, HashSet::from([da_loja("src/catalogo.titan")]));

        // Sem ele (o arquivo já abriu assim), não se sabe o que o catálogo
        // tem, e quem o importa não ganha erro nenhum por isso.
        let a = loja(&[quebra], false);
        let m = mostra(&a);
        assert!(matches!(m.as_slice(), [m] if m.starts_with("src/catalogo.titan:19:")), "{m:?}");

        // Num template: os outros do mesmo módulo continuam valendo.
        let sem_fim = ("src/preco.html", "</", "<");
        let no_cartao = ("src/cartao.html", "{produto.categoria}", "{produto.tipo}");
        for com_antes in [true, false] {
            let m = mostra(&loja(&[sem_fim, no_cartao], com_antes));
            assert_eq!(m.len(), 2, "{m:?}");
            assert!(m[0].starts_with("src/preco.html:"), "{m:?}");
            assert!(m[1].starts_with("src/cartao.html:4:33 "), "{m:?}");
        }
    }

    #[test]
    fn t191_os_erros_do_projeto() {
        let a = loja(&[("src/ui.titan", "import catalogo\n", "import catalago\nimport telas\n")], false);
        let m = mostra(&a);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].starts_with("src/ui.titan:4:1 o módulo 'catalago' não existe"), "{m:?}");
        assert!(m[1].contains("os imports formam um ciclo"), "{m:?}");

        // O titan.toml: na linha do que está errado, e com o de antes no
        // lugar para o resto.
        let toml = ("titan.toml", "ui = \"src/ui.titan\"", "ui = \"src/iu.titan\"");
        let a = loja(&[toml, ("src/app.titan", "{versao = \"0.1\"}", "{versao = 1}")], true);
        let m = mostra(&a);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].starts_with("titan.toml:41:1 o módulo 'ui' aponta para"), "{m:?}");
        assert!(m[1].starts_with("src/app.titan:95:"), "{m:?}");
    }

    #[test]
    fn t191_a_definicao_esta_no_arquivo_que_declara() {
        let a = loja(&[], false);
        let vai = |arquivo: &str, trecho: &str, pula: usize| {
            let mut loc = posicao(arquivo, trecho);
            loc.col += pula;
            let caminho = da_loja(arquivo);
            let uso = a.uso_em(&caminho, loc).unwrap_or_else(|| panic!("nada em {arquivo}: {trecho}"));
            let onde = a.definicao(&caminho, uso).map(|(c, l)| {
                format!("{}:{}:{}", c.strip_prefix(da_loja("")).expect("da loja").display(), l.line, l.col)
            });
            (uso.type_name.clone(), onde.unwrap_or_default())
        };
        let em = |arquivo: &str, trecho: &str| {
            let l = posicao(arquivo, trecho);
            format!("{arquivo}:{}:{}", l.line, l.col)
        };
        // A função de outro módulo, e o módulo.
        let (tipo, onde) = vai("src/app.titan", "catalogo.todos()", 9);
        assert_eq!((tipo.as_str(), onde), ("(): {Produto}", em("src/catalogo.titan", "todos(): {Produto}")));
        assert_eq!(vai("src/app.titan", "catalogo.todos()", 0), ("módulo".to_string(), "src/catalogo.titan:1:1".to_string()));
        // O tipo numa assinatura, o campo e o controlador de uma rota.
        assert_eq!(vai("src/app.titan", "telas.Detalhe?", 6).1, em("src/telas.titan", "componente Detalhe"));
        assert_eq!(vai("src/app.titan", "u.nome", 2).1, em("src/contas.titan", "nome: string"));
        assert_eq!(vai("src/app.titan", "fotos.trocar", 6).1, em("src/fotos.titan", "trocar("));
        // A coluna numa consulta.
        assert_eq!(vai("src/catalogo.titan", "categoria == p", 0).1, em("src/catalogo.titan", "categoria: string"));
        // Num template: a prop, o campo de um modelo e a variável do `{#para}`.
        assert_eq!(vai("src/cartao.html", "produto.categoria", 8).1, em("src/catalogo.titan", "categoria: string"));
        assert_eq!(vai("src/inicio.html", "p.id", 0).1, em("src/inicio.html", "p em produtos"));
        // A capability não tem arquivo, e mostra a assinatura.
        let (tipo, onde) = vai("src/app.titan", "sessao.avisa(", 7);
        assert_eq!((tipo.as_str(), onde.as_str()), ("(string)", ""));
    }
}
