//! O completar (PRD.md, T50; entre módulos e nos templates desde a T191 e a
//! T192).
//!
//! O que oferecer vem do texto antes do cursor ([`crate::texto`]); os tipos,
//! da análise do programa. **A dificuldade:** o arquivo, no momento em que o
//! autor pede para completar, quase nunca se lê (`produto.` espera um nome).
//! A análise roda então sobre um texto remendado, com um nome no lugar do que
//! falta; se nem assim ele se lê, a linha inteira sai; e, em último caso, vale
//! o arquivo como estava antes. Do remendo só se usam os nomes à vista no
//! ponto do cursor: um erro que ele cause não aparece em lugar nenhum.

use std::path::Path;

use titanc::ast::{Componente, Loc};
use titanc::capabilities::{self, Capability};
use titanc::checker::{FINS, Origem, PASSOS, type_name};
use titanc::editor::{Analise, Especie, Lugar, Nome};
use titanc::types::Type;
use tower_lsp::lsp_types::{CompletionItem, CompletionItemKind};

use crate::analysis::{componente_da_tag, indice, posicao};
use crate::projeto::{Estado, e_html};
use crate::texto::{self, Aspas, Contexto, Cursor, Passo, e_de_nome};

/// O nome que tapa o buraco onde o autor está escrevendo.
const NO_LUGAR: &str = "titan_lsp_cursor";

pub fn completa(estado: &mut Estado, caminho: &Path, texto: &str, cursor: Loc) -> Vec<CompletionItem> {
    let html = e_html(caminho);
    let chars: Vec<char> = texto.chars().collect();
    let em = indice(&chars, cursor);
    let c = if html { texto::no_html(&chars, em) } else { texto::no_titan(&chars, em) };
    // Nem todo contexto depende dos nomes à vista: para os outros, a análise
    // que já existe serve.
    let precisa_do_escopo = matches!(c.contexto, Contexto::Membro(_) | Contexto::Nome { .. });
    let nomes = match &c.contexto {
        Contexto::Nada => return Vec::new(),
        Contexto::Bloco(marca) => return do_bloco(*marca),
        _ if precisa_do_escopo => {
            let Some((analise, ancora)) = remenda(estado, caminho, &chars, em, &c, html) else {
                return Vec::new();
            };
            let Some(lugar) = analise.lugar(caminho) else {
                return Vec::new();
            };
            let vista = Vista { a: &analise, lugar, cursor: ancora };
            match &c.contexto {
                Contexto::Membro(passos) => vista.membros(passos),
                Contexto::Nome { consulta } => vista.nomes(consulta.as_ref(), html),
                _ => unreachable!("conferido acima"),
            }
        }
        outro => {
            let Some(analise) = estado.analise(caminho) else {
                return Vec::new();
            };
            let Some(lugar) = analise.lugar(caminho) else {
                return Vec::new();
            };
            Vista { a: &analise, lugar, cursor }.sem_escopo(outro)
        }
    };
    itens(nomes)
}

/// A análise do arquivo com algo no lugar do que falta, e a posição de onde
/// olhar os nomes.
fn remenda(
    estado: &mut Estado,
    caminho: &Path,
    chars: &[char],
    em: usize,
    c: &Cursor,
    html: bool,
) -> Option<(Analise, Loc)> {
    let texto = |partes: &[&[char]]| partes.concat().into_iter().collect::<String>();
    let depois = em + chars[em..].iter().take_while(|c| e_de_nome(**c)).count();
    let antes = &chars[..c.nome];
    let resto = &chars[depois..];
    let nome: Vec<char> = NO_LUGAR.chars().collect();
    let com = |fecho: &str| texto(&[antes, &nome, &fecho.chars().collect::<Vec<char>>(), resto]);
    let da_expressao = posicao(chars, c.expressao);

    let mut remendos: Vec<(String, Loc)> = vec![(com(""), da_expressao)];
    if html {
        // Sem o `}`, sem o fim da tag, e sem a expressão.
        remendos.extend(["}", "}\">", "} />", "}>"].map(|fecho| (com(fecho), da_expressao)));
        if let Some(abertura) = c.abertura {
            let fim = chars[em..].iter().position(|c| matches!(c, '}' | '\n')).map_or(chars.len(), |i| em + i);
            let fim = if chars.get(fim) == Some(&'}') { fim + 1 } else { fim };
            let vazia: Vec<char> = "{\"\"}".chars().collect();
            remendos.push((texto(&[&chars[..abertura], &vazia, &chars[fim..]]), posicao(chars, abertura)));
        }
        for (remendo, ancora) in remendos {
            // Lido não quer dizer aceito: o que o gerador recusa (um `acao`
            // sem rota) também esconde os nomes.
            if titanc::visao::se_le(&remendo)
                && let Some(analise) = estado.com_troca(caminho, &remendo)
                && !analise.ilegiveis.contains(caminho)
            {
                return Some((analise, ancora));
            }
        }
    } else {
        remendos.push((com("()"), da_expressao));
        // A linha inteira por outra que abra o mesmo bloco, ou nenhum.
        let inicio = chars[..em].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
        let fim = chars[em..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| em + i);
        let recuo = chars[inicio..fim].iter().take_while(|c| c.is_whitespace()).count();
        let palavra: String = chars[inicio + recuo..fim].iter().take_while(|c| e_de_nome(**c)).collect();
        let abre = match palavra.as_str() {
            "if" => "if true then",
            "elseif" => "elseif true then",
            "while" => "while true do",
            "for" => "for titan_i = 1, 2 do",
            _ => "",
        };
        for no_lugar in ["local titan_lsp_nome = 0", abre, ""] {
            let linha: Vec<char> = no_lugar.chars().collect();
            let ancora = posicao(chars, inicio + recuo);
            remendos.push((texto(&[&chars[..inicio + recuo], &linha, &chars[fim..]]), ancora));
        }
        let lido = |fonte: &str| titanc::lexer::lex(fonte).is_ok_and(|t| titanc::parser::parse(&t).is_ok());
        if let Some((remendo, ancora)) = remendos.into_iter().find(|(r, _)| lido(r)) {
            return Some((estado.com_troca(caminho, &remendo)?, ancora));
        }
    }
    // O arquivo como estava: a análise já o pôs no lugar do que não se lê.
    Some((estado.com_troca(caminho, &chars.iter().collect::<String>())?, da_expressao))
}

/// O que um caminho (`produto`, `catalogo.busca(...)`) vale.
#[derive(Debug, Clone, PartialEq)]
enum Valor {
    /// Um módulo do programa, pelo nome real.
    Modulo(String),
    Capability(&'static str),
    /// O nome de um record, e não um valor dele.
    Record(String),
    /// Um valor, com o tipo como o checker o escreve.
    De(String),
}

struct Vista<'a> {
    a: &'a Analise,
    lugar: Lugar,
    cursor: Loc,
}

fn sem_opcional(tipo: &str) -> &str {
    tipo.trim_end_matches('?')
}

fn da_consulta(tipo: &str) -> Option<&str> {
    tipo.strip_prefix("consulta de ").map(|r| r.split(' ').next().unwrap_or(r))
}

impl Vista<'_> {
    fn modulo(&self) -> &str {
        &self.a.grafo.modulos[self.lugar.modulo].nome
    }

    /// Os nomes à vista, sem os do código gerado.
    fn a_vista(&self) -> Vec<(String, String, Option<String>)> {
        let mut nomes: Vec<_> = self
            .a
            .a_vista(self.lugar, self.cursor)
            .into_iter()
            .filter(|s| !s.name.starts_with("titan_"))
            .map(|s| (s.name.clone(), s.type_name.clone(), s.module.clone()))
            .collect();
        // Dentro de um componente, as props e o estado são nomes soltos.
        if let Some(instancia) = self.instancia() {
            nomes.retain(|(n, ..)| n != "self");
            nomes.extend(self.a.campos(self.lugar.modulo, &instancia).into_iter().map(|(n, t)| (n, t, None)));
        }
        nomes
    }

    /// O record do componente em que o cursor está.
    fn instancia(&self) -> Option<String> {
        if let Some(c) = self.a.componente(self.lugar) {
            return Some(c.instancia.clone());
        }
        let eu = self.a.a_vista(self.lugar, self.cursor).into_iter().find(|s| s.name == "self")?;
        let componentes = self.a.componentes(self.lugar.modulo);
        componentes.map(|c| Componente::nome_da_instancia(&c.nome)).find(|i| *i == eu.type_name)
    }

    fn avalia(&self, passos: &[Passo]) -> Option<Valor> {
        let (primeiro, resto) = passos.split_first()?;
        let mut valor = match primeiro {
            Passo::Nome(n) => match self.a_vista().into_iter().find(|(nome, ..)| nome == n) {
                Some((_, _, Some(modulo))) => match capabilities::lookup_module(&modulo) {
                    Some(c) => Valor::Capability(c.titan_name),
                    None => Valor::Modulo(modulo),
                },
                Some((_, tipo, None)) => Valor::De(tipo),
                None => Valor::Record(n.clone()),
            },
            Passo::Chamada(f) => Valor::De(self.a.retorno(self.lugar.modulo, f)?),
            Passo::Indice => return None,
        };
        for passo in resto {
            valor = self.passo(&valor, passo)?;
        }
        Some(valor)
    }

    fn passo(&self, valor: &Valor, passo: &Passo) -> Option<Valor> {
        let modulo = self.lugar.modulo;
        match (valor, passo) {
            (Valor::Modulo(m), Passo::Nome(n)) => {
                self.a.exports.get(m)?.records.contains_key(n).then(|| Valor::Record(n.clone()))
            }
            (Valor::Modulo(m), Passo::Chamada(f)) => {
                let i = self.a.grafo.modulos.iter().position(|x| x.nome == *m)?;
                self.a.retorno(i, f).map(Valor::De)
            }
            (Valor::Capability(c), Passo::Chamada(f)) => {
                Some(Valor::De(tipo_da_capability(c, &capabilities::lookup_module(c)?.find_function(f)?.rettype)))
            }
            (Valor::Record(r), Passo::Chamada(f)) => match self.depois_da_operacao(r, f) {
                Some(tipo) if self.a.e_modelo(modulo, r) => Some(Valor::De(tipo)),
                _ => self.a.retorno_do_metodo(modulo, r, f).map(Valor::De),
            },
            (Valor::De(tipo), passo) => {
                let tipo = sem_opcional(tipo);
                match passo {
                    Passo::Indice => {
                        let dentro = tipo.strip_suffix('}')?;
                        let elemento = match dentro.strip_prefix("map {") {
                            Some(mapa) => mapa.split_once(": ")?.1,
                            None => dentro.strip_prefix('{')?,
                        };
                        Some(Valor::De(elemento.to_string()))
                    }
                    Passo::Nome(campo) => {
                        let campos = self.a.campos(modulo, tipo);
                        campos.into_iter().find(|(n, _)| n == campo).map(|(_, t)| Valor::De(t))
                    }
                    Passo::Chamada(f) => match (da_consulta(tipo), tipo.split_once('.')) {
                        (Some(modelo), _) => self.depois_da_operacao(modelo, f).map(Valor::De),
                        (None, Some((c, opaco))) => {
                            let metodo = capabilities::lookup_module(c)?.find_method(opaco, f)?;
                            Some(Valor::De(tipo_da_capability(c, &metodo.rettype)))
                        }
                        _ => self.a.retorno_do_metodo(modulo, tipo, f).map(Valor::De),
                    },
                }
            }
            _ => None,
        }
    }

    /// O tipo depois de um passo ou de um fim de consulta do modelo.
    fn depois_da_operacao(&self, modelo: &str, operacao: &str) -> Option<String> {
        Some(match operacao {
            "todos" => format!("{{{modelo}}}"),
            "primeiro" | "buscar" => format!("{modelo}?"),
            "criar" => modelo.to_string(),
            passo if PASSOS.contains(&passo) => format!("consulta de {modelo}"),
            _ => return None,
        })
    }

    fn membros(&self, passos: &[Passo]) -> Vec<Nome> {
        let modulo = self.lugar.modulo;
        let consulta = || {
            let passos = PASSOS.iter().map(|p| Nome::novo(*p, "passo da consulta", Especie::Metodo));
            passos.chain(FINS.iter().map(|f| Nome::novo(*f, "fim da consulta", Especie::Metodo)))
        };
        match self.avalia(passos) {
            Some(Valor::Modulo(m)) => self.a.membros_do_modulo(&m),
            Some(Valor::Capability(c)) => {
                capabilities::lookup_module(c).map(da_capability).unwrap_or_default()
            }
            Some(Valor::Record(r)) => {
                let mut nomes = self.a.metodos(modulo, &r, true);
                if self.a.e_modelo(modulo, &r) {
                    nomes.extend(consulta());
                }
                nomes
            }
            Some(Valor::De(tipo)) => {
                let tipo = sem_opcional(&tipo);
                if da_consulta(tipo).is_some() {
                    return consulta().collect();
                }
                if let Some((c, opaco)) = tipo.split_once('.')
                    && let Some(capability) = capabilities::lookup_module(c)
                {
                    return do_opaco(capability, opaco);
                }
                let campos = self.a.campos(modulo, tipo).into_iter();
                let mut nomes: Vec<Nome> = campos.map(|(n, t)| Nome::novo(n, t, Especie::Campo)).collect();
                nomes.extend(self.a.metodos(modulo, tipo, false));
                if self.a.e_modelo(modulo, tipo) {
                    nomes.push(Nome::novo("salvar", "grava o registro", Especie::Metodo));
                    nomes.push(Nome::novo("excluir", "apaga o registro", Especie::Metodo));
                }
                nomes
            }
            None => Vec::new(),
        }
    }

    /// Os nomes soltos: numa consulta, as colunas primeiro.
    fn nomes(&self, consulta: Option<&(Vec<Passo>, String)>, html: bool) -> Vec<Nome> {
        let modulo = self.lugar.modulo;
        let mut nomes = Vec::new();
        if let Some((passos, passo)) = consulta {
            let modelo = match self.avalia(passos) {
                Some(Valor::Record(r)) => Some(r),
                Some(Valor::De(t)) => da_consulta(&t).map(str::to_string),
                _ => None,
            };
            if let Some(modelo) = modelo.filter(|m| self.a.e_modelo(modulo, m)) {
                let relacoes = self.a.relacoes(modulo, &modelo);
                if passo == "com" {
                    return relacoes.into_iter().map(|r| Nome::novo(r, "relação", Especie::Campo)).collect();
                }
                let colunas = self.a.campos(modulo, &modelo).into_iter().filter(|(n, _)| !relacoes.contains(n));
                nomes.extend(colunas.map(|(n, t)| Nome::novo(n, t, Especie::Campo)));
            }
        }
        for (nome, tipo, real) in self.a_vista() {
            nomes.push(match real {
                Some(m) if capabilities::lookup_module(&m).is_some() => Nome::novo(nome, "capability", Especie::Modulo),
                Some(_) => Nome::novo(nome, "módulo", Especie::Modulo),
                None if tipo.starts_with('(') => Nome::novo(nome, tipo, Especie::Funcao),
                None => Nome::novo(nome, tipo, Especie::Variavel),
            });
        }
        // O que só se chama com o nome entre aspas.
        if !self.a.rotas().is_empty() {
            nomes.push(Nome::novo("rota", "o endereço de uma rota: rota(\"nome\", ...)", Especie::Funcao));
        }
        if !self.a.traducoes().mensagens.is_empty() {
            nomes.push(Nome::novo("t", "a mensagem no idioma de quem pede: t(\"chave\")", Especie::Funcao));
        }
        if html {
            nomes.extend(["and", "or", "not", "true", "false", "nil"].map(palavra));
            return nomes;
        }
        if !self.a.tarefas().is_empty() {
            nomes.push(Nome::novo("tarefa", "põe uma tarefa na fila: tarefa(\"nome\", ...)", Especie::Funcao));
        }
        let e_tipo = |n: &Nome| !matches!(n.especie, Especie::Funcao);
        nomes.extend(self.a.membros_do_modulo(self.modulo()).into_iter().filter(e_tipo));
        let builtins = titanc::builtins::BUILTINS.iter().filter(|b| !b.titan_name.starts_with("titan_"));
        nomes.extend(builtins.map(|b| {
            let params: Vec<String> = (b.params)().iter().map(type_name).collect();
            Nome::novo(b.titan_name, format!("({})", params.join(", ")), Especie::Funcao)
        }));
        nomes.extend(titanc::lexer::KEYWORDS.iter().map(|(k, _)| palavra(k)));
        nomes
    }

    /// O que não depende dos nomes à vista.
    fn sem_escopo(&self, contexto: &Contexto) -> Vec<Nome> {
        let modulo = self.lugar.modulo;
        match contexto {
            Contexto::Aspas(Aspas::Rota) => {
                let rotas = self.a.rotas();
                rotas
                    .iter()
                    .map(|r| Nome::novo(&r.nome, format!("{} {}", r.metodo.http(), r.caminho), Especie::Funcao))
                    .collect()
            }
            Contexto::Aspas(Aspas::Tarefa) => {
                let tarefas = self.a.tarefas().iter();
                tarefas.map(|t| Nome::novo(&t.nome, "tarefa", Especie::Funcao)).collect()
            }
            Contexto::Aspas(Aspas::Traducao) => {
                let traducoes = self.a.traducoes();
                let texto = |chave: &str| traducoes.textos(chave).into_iter().next().map(|(_, m)| m).unwrap_or_default();
                traducoes.mensagens.keys().map(|c| Nome::novo(c, texto(c), Especie::Variavel)).collect()
            }
            Contexto::Tipo => {
                let da_linguagem =
                    ["integer", "float", "decimal", "string", "boolean", "data", "data_hora", "value"].map(palavra);
                let e_tipo = |n: &Nome| matches!(n.especie, Especie::Record | Especie::Enum | Especie::Componente);
                let daqui = self.a.membros_do_modulo(self.modulo()).into_iter().filter(e_tipo);
                let importados = self.a.importados(modulo).into_iter();
                let modulos = importados.map(|(local, _)| Nome::novo(local, "módulo", Especie::Modulo));
                da_linguagem.into_iter().chain(daqui).chain(modulos).collect()
            }
            Contexto::Tag(None) => {
                let nome = |c: &Componente| Nome::novo(&c.nome, "componente", Especie::Componente);
                let daqui: Vec<Nome> = self.a.componentes(modulo).map(nome).collect();
                let de_fora = self.a.importados(modulo).into_iter().flat_map(|(local, i)| {
                    let deste = self.a.componentes(i);
                    deste.map(|c| Nome::novo(format!("{local}.{}", c.nome), "componente", Especie::Componente)).collect::<Vec<_>>()
                });
                daqui.into_iter().chain(de_fora).collect()
            }
            Contexto::Tag(Some(local)) => {
                let Some((_, i)) = self.a.importados(modulo).into_iter().find(|(l, _)| l == local) else {
                    return Vec::new();
                };
                self.a.componentes(i).map(|c| Nome::novo(&c.nome, "componente", Especie::Componente)).collect()
            }
            Contexto::Atributo { tag, escritos } => {
                let Some((dono, componente)) = componente_da_tag(self.a, modulo, tag) else {
                    return Vec::new();
                };
                let props = self.a.campos(dono, &componente.nome).into_iter();
                let mut nomes: Vec<Nome> = props.map(|(n, t)| Nome::novo(n, t, Especie::Campo)).collect();
                nomes.push(Nome::novo("carregar", "monta como ilha: imediato, visivel, ocioso, interacao", Especie::Campo));
                nomes.retain(|n| !escritos.contains(&n.nome));
                nomes
            }
            Contexto::CampoDoForm(rota) => {
                let rotas = self.a.rotas();
                let record = rotas.iter().filter(|r| r.nome == *rota).flat_map(|r| &r.parametros).find_map(|p| {
                    match &p.ty {
                        Type::Record { name, .. } if p.origem == Origem::Corpo => Some(name.clone()),
                        _ => None,
                    }
                });
                let campos = record.map(|r| self.a.campos(modulo, &r)).unwrap_or_default();
                campos.into_iter().map(|(n, t)| Nome::novo(n, t, Especie::Campo)).collect()
            }
            _ => Vec::new(),
        }
    }
}

fn palavra(nome: &str) -> Nome {
    Nome::novo(nome, "", Especie::Enum)
}

/// O tipo que uma capability devolve, com o nome dela no opaco.
fn tipo_da_capability(capability: &str, tipo: &Type) -> String {
    match tipo {
        Type::Opaque { name, .. } => format!("{capability}.{name}"),
        Type::Option { base } => format!("{}?", tipo_da_capability(capability, base)),
        Type::Array { elem } => format!("{{{}}}", tipo_da_capability(capability, elem)),
        outro => type_name(outro),
    }
}

fn assinatura(capability: &str, params: &[Type], retorno: &Type) -> String {
    let params: Vec<String> = params.iter().map(type_name).collect();
    let retorno = match retorno {
        Type::Nil => String::new(),
        tipo => format!(": {}", tipo_da_capability(capability, tipo)),
    };
    format!("({}){retorno}", params.join(", "))
}

fn da_capability(c: &'static Capability) -> Vec<Nome> {
    let funcoes = c.functions.iter().filter(|f| f.receiver.is_none());
    let funcoes = funcoes.map(|f| Nome::novo(f.titan_name, assinatura(c.titan_name, f.params, &f.rettype), Especie::Funcao));
    let opacos = c.opaque_types.iter().map(|t| Nome::novo(t.titan_name, "tipo", Especie::Record));
    let records = c.records().map(|r| Nome::novo(r.titan_name, "record", Especie::Record));
    funcoes.chain(opacos).chain(records).collect()
}

fn do_opaco(c: &'static Capability, tipo: &str) -> Vec<Nome> {
    let metodos = c.functions.iter().filter(|f| f.receiver == Some(tipo));
    metodos.map(|f| Nome::novo(f.titan_name, assinatura(c.titan_name, f.params, &f.rettype), Especie::Metodo)).collect()
}

/// `{#se`, `{:senao`, `{/para`, `{@filhos`.
fn do_bloco(marca: char) -> Vec<CompletionItem> {
    let nomes: &[&str] = match marca {
        '#' | '/' => &["se", "para"],
        ':' => &["senao", "vazio"],
        _ => &["filhos", "erro"],
    };
    itens(nomes.iter().map(|n| palavra(n)).collect())
}

/// Os itens do LSP, na ordem dada e sem repetir um nome (o de dentro esconde o
/// de fora).
fn itens(nomes: Vec<Nome>) -> Vec<CompletionItem> {
    let mut vistos = std::collections::HashSet::new();
    nomes
        .into_iter()
        .filter(|n| vistos.insert(n.nome.clone()))
        .enumerate()
        .map(|(i, n)| CompletionItem {
            kind: Some(match n.especie {
                Especie::Enum if n.detalhe.is_empty() => CompletionItemKind::KEYWORD,
                Especie::Variavel => CompletionItemKind::VARIABLE,
                Especie::Campo => CompletionItemKind::FIELD,
                Especie::Funcao => CompletionItemKind::FUNCTION,
                Especie::Metodo => CompletionItemKind::METHOD,
                Especie::Modulo => CompletionItemKind::MODULE,
                Especie::Record => CompletionItemKind::STRUCT,
                Especie::Enum => CompletionItemKind::ENUM,
                Especie::Variante => CompletionItemKind::ENUM_MEMBER,
                Especie::Componente => CompletionItemKind::CLASS,
            }),
            detail: Some(n.detalhe).filter(|d| !d.is_empty()),
            sort_text: Some(format!("{i:05}")),
            label: n.nome,
            ..CompletionItem::default()
        })
        .collect()
}
