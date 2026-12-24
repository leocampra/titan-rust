//! Os arquivos abertos e o que se sabe dos programas deles (Titan Web, T191).
//!
//! Cada documento é de um **programa**: o do `titan.toml` mais próximo, ou o
//! arquivo sozinho. Uma mudança em qualquer arquivo do programa (um módulo, um
//! template, o manifesto, uma tradução) refaz a análise dele inteiro, porque
//! um tipo que muda aqui é um erro que aparece lá.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use titanc::ast::Loc;
use titanc::editor::{self, Analise, Problema, normaliza};
use titanc::grafo::Fontes;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Url};

use crate::diagnostics::diagnostico;

struct Aberto {
    /// Como o editor escreve o endereço: a resposta volta igual.
    uri: Url,
    texto: String,
}

/// O programa a que um documento pertence.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Programa {
    Projeto(PathBuf),
    Arquivo(PathBuf),
}

#[derive(Default)]
struct DoPrograma {
    /// A última análise; `None` depois de uma mudança.
    analise: Option<Arc<Analise>>,
    /// Os arquivos com problemas à mostra no editor.
    mostrados: HashSet<PathBuf>,
}

#[derive(Default)]
pub struct Estado {
    abertos: HashMap<PathBuf, Aberto>,
    /// O último texto sem erro de sintaxe de cada arquivo aberto.
    bons: HashMap<PathBuf, String>,
    programas: HashMap<Programa, DoPrograma>,
    /// Quantas mudanças já chegaram: só a última analisa.
    pub mudancas: u64,
}

/// Os textos da análise: os abertos no editor, com `troca` por cima, e o
/// disco para o resto.
struct Textos<'a> {
    estado: &'a Estado,
    troca: Option<(&'a Path, &'a str)>,
}

impl Fontes for Textos<'_> {
    fn le(&self, caminho: &Path) -> std::io::Result<String> {
        let caminho = normaliza(caminho);
        if let Some((trocado, texto)) = self.troca
            && trocado == caminho
        {
            return Ok(texto.to_string());
        }
        match self.estado.abertos.get(&caminho) {
            Some(aberto) => Ok(aberto.texto.clone()),
            None => std::fs::read_to_string(caminho),
        }
    }

    /// O último texto que se lia; se o arquivo já abriu com erro, o do disco.
    fn antes(&self, caminho: &Path) -> Option<String> {
        let caminho = normaliza(caminho);
        let agora = self.le(&caminho).ok()?;
        let bom = self.estado.bons.get(&caminho).cloned();
        bom.into_iter().chain(std::fs::read_to_string(&caminho).ok()).find(|texto| *texto != agora)
    }
}

pub fn caminho_de(uri: &Url) -> PathBuf {
    // `untitled:` e outros: um nome que não existe no disco.
    uri.to_file_path().map_or_else(|()| PathBuf::from(format!("/<{}>", uri.as_str())), |c| normaliza(&c))
}

fn tem_extensao(caminho: &Path, extensao: &str) -> bool {
    caminho.extension().is_some_and(|e| e == extensao)
}

pub fn e_html(caminho: &Path) -> bool {
    tem_extensao(caminho, "html")
}

/// Uma análise que não derruba o servidor: um defeito do compilador num
/// programa pela metade custa os tipos dele, e não o editor.
fn sem_cair<T>(analisa: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(analisa)).ok()
}

impl Estado {
    pub fn abre(&mut self, uri: Url, texto: String) -> PathBuf {
        let caminho = caminho_de(&uri);
        self.abertos.insert(caminho.clone(), Aberto { uri, texto });
        self.mudou(&caminho);
        caminho
    }

    pub fn fecha(&mut self, uri: &Url) -> PathBuf {
        let caminho = caminho_de(uri);
        self.abertos.remove(&caminho);
        self.bons.remove(&caminho);
        self.mudou(&caminho);
        caminho
    }

    fn mudou(&mut self, caminho: &Path) {
        self.mudancas += 1;
        let programa = programa_de(caminho);
        self.programas.entry(programa).or_default().analise = None;
    }

    /// Algo mudou no disco, fora do editor.
    pub fn mudou_o_disco(&mut self) {
        self.mudancas += 1;
        for programa in self.programas.values_mut() {
            programa.analise = None;
        }
    }

    /// O texto do arquivo, aberto ou não.
    pub fn texto(&self, caminho: &Path) -> Option<String> {
        Textos { estado: self, troca: None }.le(caminho).ok()
    }

    pub fn uri(&self, caminho: &Path) -> Option<Url> {
        match self.abertos.get(caminho) {
            Some(aberto) => Some(aberto.uri.clone()),
            None => Url::from_file_path(caminho).ok(),
        }
    }

    /// Os documentos abertos, um por programa: por eles se republica tudo.
    pub fn um_por_programa(&self) -> Vec<PathBuf> {
        let mut vistos = HashSet::new();
        self.abertos.keys().filter(|c| vistos.insert(programa_de(c))).cloned().collect()
    }

    /// Analisa o programa do arquivo com `texto` no lugar dele: o que o
    /// completar precisa, com um nome onde o autor ainda não escreveu.
    pub fn com_troca(&self, caminho: &Path, texto: &str) -> Option<Analise> {
        let textos = Textos { estado: self, troca: Some((caminho, texto)) };
        if let Programa::Projeto(manifesto) = programa_de(caminho) {
            let do_projeto = sem_cair(|| editor::do_projeto(&manifesto, &textos)).and_then(Result::ok);
            if let Some(analise) = do_projeto.filter(|a| a.lugar(caminho).is_some()) {
                return Some(analise);
            }
        }
        if e_html(caminho) { None } else { sem_cair(|| editor::do_arquivo(caminho, &textos)) }
    }

    /// O que se sabe do programa de um arquivo; `None` num que não é de
    /// programa nenhum.
    pub fn analise(&mut self, caminho: &Path) -> Option<Arc<Analise>> {
        let programa = programa_de(caminho);
        if let Some(pronta) = self.programas.get(&programa).and_then(|p| p.analise.clone())
            && pronta.lugar(caminho).is_some()
        {
            return Some(pronta);
        }
        let texto = self.texto(caminho)?;
        self.com_troca(caminho, &texto).map(Arc::new)
    }

    /// Analisa o programa do arquivo, e devolve os problemas a mostrar em cada
    /// arquivo dele. Os que não têm mais nenhum vêm com a lista vazia.
    pub fn confere(&mut self, caminho: &Path) -> Vec<(Url, Vec<Diagnostic>)> {
        let programa = programa_de(caminho);
        let mut problemas: Vec<Problema> = Vec::new();
        let mut analise = None;
        let textos = Textos { estado: self, troca: None };
        match &programa {
            Programa::Projeto(manifesto) => match sem_cair(|| editor::do_projeto(manifesto, &textos)) {
                Some(Ok(a)) => {
                    problemas.extend(a.problemas.iter().cloned());
                    analise = Some(a);
                }
                Some(Err(p)) => problemas = p,
                None => {}
            },
            Programa::Arquivo(arquivo) if tem_extensao(arquivo, "titan") => {
                analise = sem_cair(|| editor::do_arquivo(arquivo, &textos));
                problemas.extend(analise.iter().flat_map(|a| a.problemas.iter().cloned()));
            }
            Programa::Arquivo(_) => {}
        }

        // Os `.titan` abertos que o titan.toml não declara: não são do
        // programa, e só a sintaxe deles se confere.
        let mut avisos = Vec::new();
        if let (Programa::Projeto(_), Some(a)) = (&programa, &analise) {
            let soltos = self.abertos.keys().filter(|c| {
                tem_extensao(c, "titan") && programa_de(c) == programa && a.lugar(c).is_none()
            });
            for solto in soltos {
                match sem_cair(|| editor::do_arquivo(solto, &textos)) {
                    Some(so) if so.ilegiveis.contains(solto) => {
                        problemas.extend(so.problemas.into_iter().filter(|p| p.caminho == *solto).take(1));
                    }
                    _ => avisos.push(solto.clone()),
                }
            }
        }

        if let Some(a) = &analise {
            let lidos: Vec<(PathBuf, String)> = self
                .abertos
                .iter()
                .filter(|(c, _)| programa_de(c) == programa && !a.ilegiveis.contains(*c) && a.lugar(c).is_some())
                .map(|(c, aberto)| (c.clone(), aberto.texto.clone()))
                .collect();
            self.bons.extend(lidos);
        }

        let mut por_arquivo: HashMap<PathBuf, Vec<Problema>> = HashMap::new();
        for problema in problemas {
            por_arquivo.entry(problema.caminho.clone()).or_default().push(problema);
        }
        let com_problema: HashSet<PathBuf> = por_arquivo.keys().cloned().chain(avisos.iter().cloned()).collect();
        let abertos = self.abertos.keys().filter(|c| programa_de(c) == programa).cloned();
        let abertos: HashSet<PathBuf> = abertos.collect();
        let do_programa = self.programas.entry(programa.clone()).or_default();
        do_programa.analise = analise.map(Arc::new);
        // Com o programa todo fechado, o editor não mostra nada dele.
        let mostrar = if abertos.is_empty() { HashSet::new() } else { com_problema };
        let antes = std::mem::replace(&mut do_programa.mostrados, mostrar.clone());
        if abertos.is_empty() {
            self.programas.remove(&programa);
        }

        let mut arquivos: Vec<PathBuf> = antes.union(&mostrar).cloned().chain(abertos).collect();
        arquivos.push(caminho.to_path_buf());
        // O que o autor está escrevendo vem por último: quando ele chega, os
        // outros já estão em dia.
        arquivos.sort_by_key(|c| (c == caminho, c.clone()));
        arquivos.dedup();
        arquivos
            .into_iter()
            .filter_map(|arquivo| {
                let texto = self.texto(&arquivo).unwrap_or_default();
                let deste = por_arquivo.get(&arquivo).filter(|_| mostrar.contains(&arquivo));
                let mut lista: Vec<Diagnostic> =
                    deste.into_iter().flatten().map(|p| diagnostico(&texto, p)).collect();
                if avisos.contains(&arquivo) {
                    lista.push(fora_do_programa(&arquivo, &texto));
                }
                Some((self.uri(&arquivo)?, lista))
            })
            .collect()
    }
}

fn fora_do_programa(arquivo: &Path, texto: &str) -> Diagnostic {
    let nome = arquivo.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
    let problema = Problema {
        caminho: arquivo.to_path_buf(),
        loc: Loc { line: 1, col: 1 },
        mensagem: format!(
            "este arquivo não é do programa: para importá-lo, declare-o em [modulos] do titan.toml, como \
             `{nome} = \"...\"`."
        ),
        aviso: true,
    };
    Diagnostic { severity: Some(DiagnosticSeverity::INFORMATION), ..diagnostico(texto, &problema) }
}

fn programa_de(caminho: &Path) -> Programa {
    if caminho.file_name().is_some_and(|n| n == titanc::manifesto::NOME_ARQUIVO) {
        return Programa::Projeto(caminho.to_path_buf());
    }
    match editor::manifesto_de(caminho) {
        Some(manifesto) => Programa::Projeto(manifesto),
        None => Programa::Arquivo(caminho.to_path_buf()),
    }
}
