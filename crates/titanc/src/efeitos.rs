//! Efeitos inferidos (T116, decisão D6 do `plano-web.md`).
//!
//! O programador Titan escreve código sequencial, como em Lua: nunca escreve
//! `async`, nunca escreve `await` e nunca trata erro de infraestrutura. Quem
//! decide é o compilador, pelo **grafo de chamadas**:
//!
//! - uma função é **assíncrona** se chama, direta ou indiretamente, algo
//!   assíncrono (hoje, `tempo.esperar`; na F2, rede e banco);
//! - uma função é **falível** se chama, direta ou indiretamente, algo que pode
//!   falhar por causa do mundo lá fora (um arquivo, uma conexão), e não por
//!   erro do programa.
//!
//! No Rust gerado, o primeiro vira `async fn` + `.await`; o segundo,
//! `Result<T, titan_runtime::Erro>` + `?`. O erro sobe sozinho até o `main`
//! (que imprime a mensagem e sai com código 1, como `abortar` sempre fez) ou,
//! na F2, até a rota (que responde 500).
//!
//! **O cálculo.** Os efeitos formam um reticulado de dois bits, e a união é
//! monótona: basta o ponto fixo. Em vez de iterar até parar, as funções são
//! agrupadas em componentes fortemente conexos (Tarjan): dentro de um ciclo,
//! todas têm os mesmos efeitos; entre componentes, a ordem em que o Tarjan
//! os devolve (quem é chamado antes de quem chama) já é a de propagação. O
//! componente que é ciclo de verdade (mais de uma função, ou uma que se
//! chama) ganha um número: o codegen usa esse número para pôr `Box::pin`
//! nas chamadas assíncronas **dentro** do ciclo, que é o que o Rust exige de
//! uma `async fn` recursiva.
//!
//! **Estado (T126).** Quem lê ou escreve uma variável de módulo, ou chama quem
//! o faz, tem o efeito `estado`. No Rust ele vira o parâmetro
//! `estado: &mut Estado` (o último), e no servidor (F2) uma requisição com
//! estado roda sob um lock, com o estado restaurado se ela falhar.
//! [`conferir`] recusa o que o Rust não empresta: a mesma expressão emprestar
//! uma variável de módulo (por referência, a uma função ou como receptor) e
//! chamar quem usa o estado. Ler a variável como valor na mesma expressão é
//! permitido: os dois backends leem uma cópia, tirada na hora da leitura.
//!
//! **Relógio (T147).** Quem lê a hora (`tempo.agora`, `tempo.hoje`), ou
//! chama quem lê, tem o efeito `relogio`. Ele não muda a assinatura gerada:
//! só existe para que o checker recuse o relógio onde o resultado precisa
//! ser o mesmo no servidor e no navegador (o componente) e no valor inicial
//! de uma variável de módulo.
//!
//! **Entre módulos** não há ciclo (o grafo de módulos é acíclico, T80): os
//! efeitos de um módulo importado já estão prontos quando o importador é
//! checado, e entram como efeitos de base, como os de uma capability.

use std::collections::HashMap;

use crate::checker::{
    Callee, Exportacoes, TypedExp, TypedExpKind, TypedLValue, TypedMultiValues, TypedProgram,
    TypedStat, TypedTopLevel,
};
use crate::types::Type;

/// Os efeitos de uma função ou de uma capability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Efeitos {
    /// Precisa esperar por algo (tempo, rede, banco): `async` no Rust.
    pub assincrono: bool,
    /// Pode falhar por causa do mundo lá fora: `Result` no Rust.
    pub falivel: bool,
    /// Lê ou escreve variável de módulo (T126): `estado: &mut Estado` no
    /// Rust.
    pub estado: bool,
    /// Lê o relógio (T147): o resultado muda de uma chamada para outra.
    /// Não muda o código gerado.
    pub relogio: bool,
    /// Usa a sessão da requisição (T160): como o relógio, não muda o código
    /// gerado, e fica fora do componente e do valor inicial.
    pub sessao: bool,
    /// Lê o banco (T152): um fim de consulta, ou chama quem faz.
    pub le: bool,
    /// Escreve no banco (T152): `criar`, `salvar`, `excluir`, `ligar`, as
    /// operações em massa, ou chama quem faz. A rota cujo controlador
    /// escreve roda numa transação, e um `get` não pode escrever.
    pub escreve: bool,
}

impl Efeitos {
    /// Função pura: nem espera, nem falha.
    pub const NENHUM: Efeitos = Efeitos {
        assincrono: false,
        falivel: false,
        estado: false,
        relogio: false,
        sessao: false,
        le: false,
        escreve: false,
    };
    /// Pode falhar, mas responde na hora (`tempo.duracao_ms`).
    pub const FALIVEL: Efeitos = Efeitos {
        assincrono: false,
        falivel: true,
        estado: false,
        relogio: false,
        sessao: false,
        le: false,
        escreve: false,
    };
    /// Espera e pode falhar (`tempo.esperar`).
    pub const ASSINCRONO_FALIVEL: Efeitos = Efeitos {
        assincrono: true,
        falivel: true,
        estado: false,
        relogio: false,
        sessao: false,
        le: false,
        escreve: false,
    };
    /// Só usa o estado do módulo (T126).
    pub const ESTADO: Efeitos = Efeitos {
        assincrono: false,
        falivel: false,
        estado: true,
        relogio: false,
        sessao: false,
        le: false,
        escreve: false,
    };
    /// Lê o banco (T152): espera, pode falhar e lê.
    pub const LE: Efeitos = Efeitos {
        assincrono: true,
        falivel: true,
        estado: false,
        relogio: false,
        sessao: false,
        le: true,
        escreve: false,
    };
    /// Escreve no banco (T152).
    pub const ESCREVE: Efeitos = Efeitos {
        assincrono: true,
        falivel: true,
        estado: false,
        relogio: false,
        sessao: false,
        le: false,
        escreve: true,
    };
    /// Só lê o relógio (T147).
    pub const RELOGIO: Efeitos = Efeitos {
        assincrono: false,
        falivel: false,
        estado: false,
        relogio: true,
        sessao: false,
        le: false,
        escreve: false,
    };

    /// Só usa a sessão (T160).
    pub const SESSAO: Efeitos = Efeitos {
        assincrono: false,
        falivel: false,
        estado: false,
        relogio: false,
        sessao: true,
        le: false,
        escreve: false,
    };

    /// Os efeitos de quem faz as duas coisas.
    pub fn uniao(self, outro: Efeitos) -> Efeitos {
        Efeitos {
            assincrono: self.assincrono || outro.assincrono,
            falivel: self.falivel || outro.falivel,
            estado: self.estado || outro.estado,
            relogio: self.relogio || outro.relogio,
            sessao: self.sessao || outro.sessao,
            le: self.le || outro.le,
            escreve: self.escreve || outro.escreve,
        }
    }

    /// `true` se não há efeito nenhum.
    pub fn nenhum(self) -> bool {
        self == Efeitos::NENHUM
    }

    /// Os efeitos como predicado de uma frase ("que é falível", "que usa o
    /// estado do módulo"): `None` para função pura.
    pub fn predicado(self) -> Option<String> {
        let mut adjetivos = Vec::new();
        if self.assincrono {
            adjetivos.push("assíncrona");
        }
        if self.falivel {
            adjetivos.push("falível");
        }
        let mut frase = if adjetivos.is_empty() {
            String::new()
        } else {
            format!("é {}", adjetivos.join(" e "))
        };
        if self.estado {
            if !frase.is_empty() {
                frase.push_str(", e ");
            }
            frase.push_str("usa o estado do módulo");
        }
        if self.relogio {
            if !frase.is_empty() {
                frase.push_str(", e ");
            }
            frase.push_str("lê o relógio");
        }
        if self.sessao {
            if !frase.is_empty() {
                frase.push_str(", e ");
            }
            frase.push_str("usa a sessão");
        }
        if let Some(banco) = self.banco() {
            if !frase.is_empty() {
                frase.push_str(", e ");
            }
            frase.push_str(banco);
        }
        (!frase.is_empty()).then_some(frase)
    }

    /// O que a função faz com o banco, para as mensagens.
    fn banco(self) -> Option<&'static str> {
        match (self.le, self.escreve) {
            (false, false) => None,
            (true, false) => Some("lê o banco"),
            (false, true) => Some("escreve no banco"),
            (true, true) => Some("lê e escreve no banco"),
        }
    }

    /// Como as mensagens descrevem os efeitos: `None` para função pura.
    pub fn descricao(self) -> Option<String> {
        let mut partes = Vec::new();
        if self.assincrono {
            partes.push("assíncrona");
        }
        if self.falivel {
            partes.push("falível");
        }
        if self.estado {
            partes.push("usa o estado do módulo");
        }
        if self.relogio {
            partes.push("lê o relógio");
        }
        if self.sessao {
            partes.push("usa a sessão");
        }
        if let Some(banco) = self.banco() {
            partes.push(banco);
        }
        match partes.as_slice() {
            [] => None,
            [uma] => Some((*uma).to_string()),
            [inicio @ .., ultima] => Some(format!("{} e {ultima}", inicio.join(", "))),
        }
    }
}

/// O que a inferência decidiu sobre uma função ou um método do programa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inferido {
    pub efeitos: Efeitos,
    /// O número do ciclo de chamadas de que a função faz parte, se faz
    /// parte de algum. Dois números iguais dentro do mesmo módulo são o
    /// mesmo ciclo.
    pub ciclo: Option<usize>,
}

/// Uma função do programa, vista como vértice do grafo de chamadas.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Alvo {
    Funcao(String),
    /// `(record, nome)`: método ou função associada (T115).
    Metodo(String, String),
}

/// Os efeitos que este módulo oferece a quem o importa.
#[derive(Debug, Clone, Default)]
pub struct Resultado {
    pub funcs: HashMap<String, Efeitos>,
    pub metodos: HashMap<(String, String), Efeitos>,
}

/// Calcula os efeitos de toda função e todo método de `programa`, grava-os
/// em cada `TypedTopLevel` e devolve os que os importadores vão consultar.
///
/// `exports` são os módulos de usuário já checados (T81): uma chamada a um
/// deles entra com os efeitos que ele exportou. Nunca falha: uma chamada que
/// não se resolve (programa com erro de tipo, no LSP) simplesmente não
/// contribui.
pub fn inferir(programa: &mut TypedProgram, exports: &Exportacoes) -> Resultado {
    // 1. Os vértices: uma entrada por função e método, na ordem do fonte.
    let mut alvos: Vec<Alvo> = Vec::new();
    let mut indice: HashMap<Alvo, usize> = HashMap::new();
    let mut corpos: Vec<&TypedStat> = Vec::new();
    for top in programa.iter() {
        let (alvo, corpo) = match top {
            TypedTopLevel::Func { name, body, .. } => (Alvo::Funcao(name.clone()), body),
            TypedTopLevel::Method {
                record, name, body, ..
            } => (Alvo::Metodo(record.clone(), name.clone()), body),
            _ => continue,
        };
        // Nome duplicado é erro do checker; o primeiro vale.
        if indice.contains_key(&alvo) {
            continue;
        }
        indice.insert(alvo.clone(), alvos.len());
        alvos.push(alvo);
        corpos.push(corpo.as_ref());
    }

    // 2. Arestas e efeitos de base de cada vértice.
    let mut base = vec![Efeitos::NENHUM; alvos.len()];
    let mut arestas: Vec<Vec<usize>> = vec![Vec::new(); alvos.len()];
    for (i, corpo) in corpos.iter().enumerate() {
        let mut coleta = Coleta::default();
        coleta.stat(corpo);
        if !coleta.modvars.is_empty() {
            base[i] = base[i].uniao(Efeitos::ESTADO);
        }
        for (_, escreve) in &coleta.banco {
            base[i] = base[i].uniao(if *escreve { Efeitos::ESCREVE } else { Efeitos::LE });
        }
        for (callee, _) in coleta.chamadas {
            match destino(callee, &indice, exports) {
                Destino::Local(j) => {
                    if !arestas[i].contains(&j) {
                        arestas[i].push(j);
                    }
                }
                Destino::Externo(efeitos) => base[i] = base[i].uniao(efeitos),
            }
        }
    }

    // 3. Componentes fortemente conexos, de quem é chamado para quem chama.
    let componentes = tarjan(&arestas);
    let mut efeitos = vec![Efeitos::NENHUM; alvos.len()];
    let mut ciclo: Vec<Option<usize>> = vec![None; alvos.len()];
    let mut componente_de = vec![usize::MAX; alvos.len()];
    for (c, membros) in componentes.iter().enumerate() {
        for &m in membros {
            componente_de[m] = c;
        }
    }
    let mut proximo_ciclo = 0;
    for (c, membros) in componentes.iter().enumerate() {
        let mut total = Efeitos::NENHUM;
        let mut e_ciclo = membros.len() > 1;
        for &m in membros {
            total = total.uniao(base[m]);
            for &j in &arestas[m] {
                if componente_de[j] == c {
                    e_ciclo |= j == m;
                } else {
                    // Componente já calculado: o Tarjan entrega os chamados
                    // antes de quem os chama.
                    total = total.uniao(efeitos[j]);
                }
            }
        }
        let numero = e_ciclo.then(|| {
            proximo_ciclo += 1;
            proximo_ciclo - 1
        });
        for &m in membros {
            efeitos[m] = total;
            ciclo[m] = numero;
        }
    }

    // 4. Grava no programa e monta o que se exporta.
    let mut resultado = Resultado::default();
    for top in programa.iter_mut() {
        let (alvo, inferido) = match top {
            TypedTopLevel::Func { name, inferido, .. } => (Alvo::Funcao(name.clone()), inferido),
            TypedTopLevel::Method {
                record,
                name,
                inferido,
                ..
            } => (Alvo::Metodo(record.clone(), name.clone()), inferido),
            _ => continue,
        };
        let Some(&i) = indice.get(&alvo) else {
            continue;
        };
        *inferido = Inferido {
            efeitos: efeitos[i],
            ciclo: ciclo[i],
        };
        match alvo {
            Alvo::Funcao(nome) => {
                resultado.funcs.insert(nome, efeitos[i]);
            }
            Alvo::Metodo(record, nome) => {
                resultado.metodos.insert((record, nome), efeitos[i]);
            }
        }
    }
    resultado
}

/// Para onde uma chamada vai, do ponto de vista do grafo deste módulo.
enum Destino {
    /// Uma função ou método deste módulo: vira aresta.
    Local(usize),
    /// Capability, módulo importado ou chamada sem destino conhecido: entra
    /// só com os seus efeitos.
    Externo(Efeitos),
}

fn destino(callee: &Callee, indice: &HashMap<Alvo, usize>, exports: &Exportacoes) -> Destino {
    match callee {
        Callee::Direct(nome) => match indice.get(&Alvo::Funcao(nome.clone())) {
            Some(&j) => Destino::Local(j),
            // `print` e os outros builtins: puros.
            None => Destino::Externo(Efeitos::NENHUM),
        },
        Callee::Foreign(_) => Destino::Externo(Efeitos::NENHUM),
        Callee::Module { module, name } => Destino::Externo(efeitos_de_modulo(module, name, exports)),
        Callee::Method { recv, module, name } => {
            let efeitos = match (&recv.ty, crate::capabilities::lookup_module(module)) {
                (Type::Opaque { name: tipo, .. }, Some(capability)) => capability
                    .find_method(tipo, name)
                    .map_or(Efeitos::NENHUM, |m| m.efeitos),
                _ => Efeitos::NENHUM,
            };
            Destino::Externo(efeitos)
        }
        Callee::RecordMethod { record, name, .. } | Callee::Static { record, name } => {
            match indice.get(&Alvo::Metodo(record.clone(), name.clone())) {
                Some(&j) => Destino::Local(j),
                None => Destino::Externo(
                    exports
                        .values()
                        .find_map(|m| m.metodos.get(record).and_then(|ms| ms.get(name)))
                        .map_or(Efeitos::NENHUM, |m| m.efeitos),
                ),
            }
        }
    }
}

/// `módulo.f(...)`: capability ou módulo de usuário.
fn efeitos_de_modulo(module: &str, name: &str, exports: &Exportacoes) -> Efeitos {
    if let Some(capability) = crate::capabilities::lookup_module(module) {
        return capability
            .find_function(name)
            .map_or(Efeitos::NENHUM, |f| f.efeitos);
    }
    exports
        .get(module)
        .and_then(|m| m.efeitos.get(name).copied())
        .unwrap_or(Efeitos::NENHUM)
}

/// Tarjan recursivo: a profundidade é a da cadeia de chamadas do próprio
/// programa, e um programa com milhares de funções encadeadas em linha não é
/// o caso que este compilador precisa servir. Devolve os componentes na
/// ordem em que fecham, que é a dos chamados antes de quem os chama.
fn tarjan(arestas: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct Estado<'a> {
        arestas: &'a [Vec<usize>],
        indice: Vec<Option<usize>>,
        baixo: Vec<usize>,
        na_pilha: Vec<bool>,
        pilha: Vec<usize>,
        proximo: usize,
        componentes: Vec<Vec<usize>>,
    }

    fn visitar(e: &mut Estado<'_>, v: usize) {
        e.indice[v] = Some(e.proximo);
        e.baixo[v] = e.proximo;
        e.proximo += 1;
        e.pilha.push(v);
        e.na_pilha[v] = true;
        for k in 0..e.arestas[v].len() {
            let w = e.arestas[v][k];
            match e.indice[w] {
                None => {
                    visitar(e, w);
                    e.baixo[v] = e.baixo[v].min(e.baixo[w]);
                }
                Some(iw) if e.na_pilha[w] => e.baixo[v] = e.baixo[v].min(iw),
                Some(_) => {}
            }
        }
        if Some(e.baixo[v]) == e.indice[v] {
            let mut componente = Vec::new();
            while let Some(w) = e.pilha.pop() {
                e.na_pilha[w] = false;
                componente.push(w);
                if w == v {
                    break;
                }
            }
            componente.sort_unstable();
            e.componentes.push(componente);
        }
    }

    let n = arestas.len();
    let mut estado = Estado {
        arestas,
        indice: vec![None; n],
        baixo: vec![0; n],
        na_pilha: vec![false; n],
        pilha: Vec::new(),
        proximo: 0,
        componentes: Vec::new(),
    };
    for v in 0..n {
        if estado.indice[v].is_none() {
            visitar(&mut estado, v);
        }
    }
    estado.componentes
}

// ---- percorrer o corpo atrás das chamadas ---------------------------------

/// As chamadas e as leituras de variável de módulo de um trecho do corpo.
#[derive(Default)]
struct Coleta<'a> {
    /// Cada chamada, com a `Loc` da expressão de chamada.
    chamadas: Vec<(&'a Callee, crate::ast::Loc)>,
    /// Cada variável de módulo citada (lida, ou raiz de um lugar), com a
    /// `Loc` da citação.
    modvars: Vec<(&'a str, crate::ast::Loc)>,
    /// As variáveis de módulo **emprestadas** a uma função Titan: argumento
    /// composto (que vai por referência, ADR 0007) ou receptor de método.
    emprestimos: Vec<(&'a str, &'a Callee)>,
    /// Cada fim de consulta (T150) e cada método de registro (T151), que
    /// vão ao banco: espera e pode falhar. O `bool` diz se escreve (T152).
    banco: Vec<(crate::ast::Loc, bool)>,
}

/// As chamadas de um corpo inteiro (o `codegen` as usa para achar quem
/// precisa do executor assíncrono).
pub(crate) fn chamadas_do_stat<'a>(stat: &'a TypedStat, out: &mut Vec<&'a Callee>) {
    let mut coleta = Coleta::default();
    coleta.stat(stat);
    out.extend(coleta.chamadas.into_iter().map(|(c, _)| c));
}

/// As chamadas e as variáveis de módulo citadas num corpo (T139): o que a
/// fatia do cliente segue para saber o que o navegador precisa.
pub(crate) fn referencias_do_stat(stat: &TypedStat) -> (Vec<&Callee>, Vec<&str>) {
    let mut coleta = Coleta::default();
    coleta.stat(stat);
    (
        coleta.chamadas.into_iter().map(|(c, _)| c).collect(),
        coleta.modvars.into_iter().map(|(v, _)| v).collect(),
    )
}

/// [`referencias_do_stat`] para uma expressão solta (o valor inicial de
/// uma variável de módulo).
pub(crate) fn referencias_da_exp(exp: &TypedExp) -> (Vec<&Callee>, Vec<&str>) {
    let mut coleta = Coleta::default();
    coleta.exp(exp);
    (
        coleta.chamadas.into_iter().map(|(c, _)| c).collect(),
        coleta.modvars.into_iter().map(|(v, _)| v).collect(),
    )
}

impl<'a> Coleta<'a> {
    fn stat(&mut self, stat: &'a TypedStat) {
        for exp in exps_diretas(stat) {
            self.exp(exp);
        }
        if let TypedStat::Assign { target, .. } = stat {
            self.lvalue(target);
        }
        if let TypedStat::AssignMulti { targets, .. } = stat {
            for alvo in targets {
                self.lvalue(alvo);
            }
        }
        for filho in stats_filhos(stat) {
            self.stat(filho);
        }
    }

    fn lvalue(&mut self, alvo: &'a TypedLValue) {
        match alvo {
            TypedLValue::Name(_) => {}
            // Sem `Loc` própria: a atribuição inteira já é o lugar.
            TypedLValue::ModVar(nome) => self.modvars.push((nome, crate::ast::Loc { line: 0, col: 0 })),
            TypedLValue::Index { base, index } => {
                self.exp(base);
                self.exp(index);
            }
            TypedLValue::Field { base, .. } => self.exp(base),
        }
    }

    fn exp(&mut self, exp: &'a TypedExp) {
        match &exp.kind {
            TypedExpKind::Nil
            | TypedExpKind::Bool(_)
            | TypedExpKind::Integer(_)
            | TypedExpKind::Float(_)
            | TypedExpKind::Decimal(_)
            | TypedExpKind::Data(_)
            | TypedExpKind::DataHora(_)
            | TypedExpKind::RelacaoVazia
            | TypedExpKind::String(_)
            | TypedExpKind::Var(_) => {}
            TypedExpKind::LeRelacao { exp, .. } => self.exp(exp),
            TypedExpKind::ConsultaDe { .. } => {}
            TypedExpKind::PassoDeConsulta { base, passo } => {
                self.exp(base);
                for v in passo.valores() {
                    self.exp(v);
                }
            }
            TypedExpKind::FimDeConsulta { base, fim } => {
                self.banco.push((exp.loc, fim.escreve()));
                self.exp(base);
                for v in fim.valores() {
                    self.exp(v);
                }
            }
            TypedExpKind::MetodoDeRegistro { alvo, metodo, .. } => {
                self.banco.push((exp.loc, true));
                self.exp(alvo);
                for v in metodo.valores() {
                    self.exp(v);
                }
            }
            TypedExpKind::ModVar(nome) => self.modvars.push((nome, exp.loc)),
            TypedExpKind::Call { callee, args } => {
                self.chamadas.push((callee, exp.loc));
                if let Callee::Method { recv, .. } | Callee::RecordMethod { recv, .. } = callee {
                    if let (Callee::RecordMethod { .. }, Some(nome)) = (callee, raiz_modvar(recv)) {
                        self.emprestimos.push((nome, callee));
                    }
                    self.exp(recv);
                }
                for a in args {
                    if e_funcao_titan(callee)
                        && matches!(a.ty, Type::Array { .. } | Type::Map { .. } | Type::Record { .. })
                        && let Some(nome) = raiz_modvar(a)
                    {
                        self.emprestimos.push((nome, callee));
                    }
                    self.exp(a);
                }
            }
            // `tarefa(...)` (T178) grava na fila do banco.
            TypedExpKind::Tarefa { args, .. } => {
                self.banco.push((exp.loc, true));
                for a in args {
                    self.exp(a);
                }
            }
            TypedExpKind::Concat(es)
            | TypedExpKind::ArrayLit(es)
            | TypedExpKind::Rota { args: es, .. }
            | TypedExpKind::Formulario { args: es, .. } => {
                for e in es {
                    self.exp(e);
                }
            }
            TypedExpKind::Traducao { valores, .. } => {
                for (_, e) in valores {
                    self.exp(e);
                }
            }
            TypedExpKind::Binop { lhs, rhs, .. } => {
                self.exp(lhs);
                self.exp(rhs);
            }
            TypedExpKind::Index { base, index } => {
                self.exp(base);
                self.exp(index);
            }
            TypedExpKind::Unop { exp, .. }
            | TypedExpKind::Field { base: exp, .. }
            | TypedExpKind::Adjust(exp)
            | TypedExpKind::Extra { exp, .. }
            | TypedExpKind::SomeOf(exp)
            | TypedExpKind::Cast { exp, .. } => self.exp(exp),
            TypedExpKind::RecordLit { fields, .. } => {
                for (_, e) in fields {
                    self.exp(e);
                }
            }
            TypedExpKind::MapLit(pares) => {
                for (k, v) in pares {
                    self.exp(k);
                    self.exp(v);
                }
            }
            TypedExpKind::VariantLit { args, .. } => {
                for a in args {
                    self.exp(a);
                }
            }
            TypedExpKind::Match { exp, arms } => {
                self.exp(exp);
                for arm in arms {
                    self.exp(&arm.body);
                }
            }
        }
    }
}

/// A variável de módulo na raiz de uma expressão-lugar (`xs` em `xs[1].a`).
fn raiz_modvar(exp: &TypedExp) -> Option<&str> {
    match &exp.kind {
        TypedExpKind::ModVar(nome) => Some(nome),
        TypedExpKind::Index { base, .. } | TypedExpKind::Field { base, .. } => raiz_modvar(base),
        _ => None,
    }
}

/// `true` para a chamada a uma função escrita em Titan, cujos argumentos
/// compostos vão por referência; `false` para builtin, capability e C.
fn e_funcao_titan(callee: &Callee) -> bool {
    match callee {
        Callee::Direct(nome) => crate::builtins::lookup(nome).is_none(),
        Callee::Module { module, .. } => crate::capabilities::lookup_module(module).is_none(),
        Callee::RecordMethod { .. } | Callee::Static { .. } => true,
        Callee::Foreign(_) | Callee::Method { .. } => false,
    }
}

/// As chamadas que um statement faz **ele mesmo** (nas suas expressões e
/// nas partes dos seus alvos), sem as dos blocos que contém. Os dois
/// backends as usam para decidir se as leituras de variável de módulo do
/// statement saem como cópia (T126).
pub(crate) fn chamadas_diretas(stat: &TypedStat) -> Vec<&Callee> {
    let mut coleta = Coleta::default();
    for exp in exps_diretas(stat) {
        coleta.exp(exp);
    }
    let alvos: Vec<&TypedLValue> = match stat {
        TypedStat::Assign { target, .. } => vec![target],
        TypedStat::AssignMulti { targets, .. } => targets.iter().collect(),
        _ => Vec::new(),
    };
    for alvo in alvos {
        coleta.lvalue(alvo);
    }
    coleta.chamadas.into_iter().map(|(c, _)| c).collect()
}

/// As expressões que um statement avalia **ele mesmo**, sem as dos blocos
/// que ele contém (nem as dos alvos de atribuição).
fn exps_diretas(stat: &TypedStat) -> Vec<&TypedExp> {
    fn valores(v: &TypedMultiValues) -> Vec<&TypedExp> {
        match v {
            TypedMultiValues::Call(e) => vec![e],
            TypedMultiValues::List(es) => es.iter().collect(),
        }
    }
    match stat {
        TypedStat::Block { .. } | TypedStat::Break { .. } | TypedStat::Continue { .. } => {
            Vec::new()
        }
        TypedStat::Decl { value, .. } | TypedStat::Assign { value, .. } => vec![value],
        TypedStat::DeclMulti { values, .. } | TypedStat::AssignMulti { values, .. } => {
            valores(values)
        }
        TypedStat::Call { call, .. } => vec![call],
        TypedStat::Return { exps, .. } => exps.iter().collect(),
        TypedStat::If { thens, .. } => thens.iter().map(|t| &t.condition).collect(),
        TypedStat::While { condition, .. } | TypedStat::Repeat { condition, .. } => {
            vec![condition]
        }
        TypedStat::For {
            start, finish, inc, ..
        } => vec![start, finish, inc],
        TypedStat::ForIn { container, .. } => vec![container],
        TypedStat::Match { exp, .. } => vec![exp],
    }
}

/// Os statements que um statement contém (os blocos e os braços).
fn stats_filhos(stat: &TypedStat) -> Vec<&TypedStat> {
    match stat {
        TypedStat::Block { stats, .. } => stats.iter().collect(),
        TypedStat::If {
            thens, elsestat, ..
        } => thens
            .iter()
            .map(|t| &t.block)
            .chain(elsestat.as_deref())
            .collect(),
        TypedStat::While { block, .. }
        | TypedStat::Repeat { block, .. }
        | TypedStat::For { block, .. }
        | TypedStat::ForIn { block, .. } => vec![block],
        TypedStat::Match { arms, .. } => arms.iter().map(|a| &a.body).collect(),
        _ => Vec::new(),
    }
}

// ---- T126: o que o Rust não empresta ----------------------------------------

/// Um erro de [`conferir`]: onde e o quê.
pub struct Recusa {
    pub loc: crate::ast::Loc,
    pub mensagem: String,
}

/// Confere, depois da inferência, as regras do estado (T126):
///
/// - o valor inicial de uma variável de módulo não tem efeito nenhum: ele
///   roda uma vez, antes do programa, fora de qualquer requisição;
/// - uma expressão não **empresta** uma variável de módulo (argumento
///   composto, que vai por referência, ou receptor de método) e chama quem
///   usa o estado. No Rust, o empréstimo e a chamada disputariam o mesmo
///   `estado` (o `rustc` recusaria, em inglês, código que o usuário não
///   escreveu); no JS, a chamada poderia mudar o que já foi emprestado;
/// - o índice de um lugar dentro de uma variável de módulo
///   (`xs[f()] = 1`) não chama quem usa o estado, pelo mesmo motivo.
///
/// Ler a variável como **valor** na mesma expressão é permitido: os dois
/// backends leem uma cópia, tirada na hora da leitura. No lado esquerdo de
/// uma atribuição, o valor é calculado antes do lugar (os dois backends o
/// guardam numa temporária), então o alvo e o valor são conferidos cada um
/// por si.
pub fn conferir(programa: &TypedProgram, exports: &Exportacoes) -> Vec<Recusa> {
    let mut locais: HashMap<Alvo, Efeitos> = HashMap::new();
    for top in programa {
        match top {
            TypedTopLevel::Func { name, inferido, .. } => {
                locais.insert(Alvo::Funcao(name.clone()), inferido.efeitos);
            }
            TypedTopLevel::Method {
                record,
                name,
                inferido,
                ..
            } => {
                locais.insert(Alvo::Metodo(record.clone(), name.clone()), inferido.efeitos);
            }
            _ => {}
        }
    }
    let efeitos_de = |callee: &Callee| -> Efeitos {
        match callee {
            Callee::Direct(nome) => locais
                .get(&Alvo::Funcao(nome.clone()))
                .copied()
                .unwrap_or(Efeitos::NENHUM),
            Callee::RecordMethod { record, name, .. } | Callee::Static { record, name } => locais
                .get(&Alvo::Metodo(record.clone(), name.clone()))
                .copied()
                .unwrap_or_else(|| {
                    exports
                        .values()
                        .find_map(|m| m.metodos.get(record).and_then(|ms| ms.get(name)))
                        .map_or(Efeitos::NENHUM, |m| m.efeitos)
                }),
            Callee::Module { module, name } => efeitos_de_modulo(module, name, exports),
            Callee::Foreign(_) | Callee::Method { .. } => match destino(callee, &HashMap::new(), exports) {
                Destino::Externo(e) => e,
                Destino::Local(_) => Efeitos::NENHUM,
            },
        }
    };

    let mut recusas = Vec::new();
    for top in programa {
        match top {
            TypedTopLevel::Var { name, value, .. } => {
                let mut coleta = Coleta::default();
                coleta.exp(value);
                for (callee, loc) in coleta.chamadas {
                    if let Some(predicado) = efeitos_de(callee).predicado() {
                        recusas.push(Recusa {
                            loc,
                            mensagem: format!(
                                "o valor inicial de '{name}' chama '{}', que {predicado}: o valor inicial de uma variável de módulo não pode ter efeitos.",
                                nome_da_chamada(callee)
                            ),
                        });
                    }
                }
                if let Some((loc, _)) = coleta.banco.first() {
                    recusas.push(Recusa {
                        loc: *loc,
                        mensagem: format!(
                            "o valor inicial de '{name}' consulta o banco: o valor inicial de uma variável de módulo não pode ter efeitos."
                        ),
                    });
                }
                if matches!(value.ty, Type::Consulta { .. }) {
                    recusas.push(Recusa {
                        loc: value.loc,
                        mensagem: format!(
                            "'{name}' guardaria uma consulta no módulo: a consulta vive numa local, dentro da função que a usa."
                        ),
                    });
                }
            }
            TypedTopLevel::Func { body, .. } | TypedTopLevel::Method { body, .. } => {
                conferir_stat(body, &efeitos_de, &mut recusas);
            }
            _ => {}
        }
    }
    recusas
}

fn conferir_stat(stat: &TypedStat, efeitos_de: &dyn Fn(&Callee) -> Efeitos, out: &mut Vec<Recusa>) {
    let mut valor = Coleta::default();
    for exp in exps_diretas(stat) {
        valor.exp(exp);
    }
    if let Some((_, loc)) = valor.chamadas.iter().find(|(c, _)| efeitos_de(c).estado) {
        let f = valor
            .chamadas
            .iter()
            .find(|(c, _)| efeitos_de(c).estado)
            .map(|(c, _)| nome_da_chamada(c))
            .unwrap_or_default();
        if let Some((x, g)) = valor.emprestimos.first() {
            let g_nome = nome_da_chamada(g);
            let mensagem = if efeitos_de(g).estado {
                format!(
                    "'{g_nome}' usa o estado do módulo e recebe a variável de módulo '{x}' por referência: os dois apontariam para o mesmo estado. Passe uma cópia (`local c = {x}`, e então `{g_nome}(c)`) ou deixe '{g_nome}' usar '{x}' diretamente."
                )
            } else {
                format!(
                    "esta expressão passa a variável de módulo '{x}' por referência a '{g_nome}' e chama '{f}', que usa o estado do módulo: separe os dois passos, guardando antes o resultado de '{f}' numa local."
                )
            };
            out.push(Recusa { loc: *loc, mensagem });
        }
    }
    let alvos: Vec<&TypedLValue> = match stat {
        TypedStat::Assign { target, .. } => vec![target],
        TypedStat::AssignMulti { targets, .. } => targets.iter().collect(),
        _ => Vec::new(),
    };
    for alvo in alvos {
        let base = match alvo {
            TypedLValue::Index { base, .. } | TypedLValue::Field { base, .. } => base,
            TypedLValue::Name(_) | TypedLValue::ModVar(_) => continue,
        };
        let Some(x) = raiz_modvar(base) else {
            continue;
        };
        let mut parte = Coleta::default();
        parte.lvalue(alvo);
        if let Some((c, loc)) = parte.chamadas.iter().find(|(c, _)| efeitos_de(c).estado) {
            let f = nome_da_chamada(c);
            out.push(Recusa {
                loc: *loc,
                mensagem: format!(
                    "o lugar onde esta atribuição escreve fica na variável de módulo '{x}', e o índice dele chama '{f}', que usa o estado do módulo: calcule o índice numa local antes (`local i = {f}(...)`)."
                ),
            });
        }
    }
    for filho in stats_filhos(stat) {
        conferir_stat(filho, efeitos_de, out);
    }
}

/// Como a mensagem cita quem foi chamado.
fn nome_da_chamada(callee: &Callee) -> String {
    match callee {
        Callee::Direct(nome) | Callee::Foreign(nome) => nome.clone(),
        Callee::Module { module, name } => format!("{module}.{name}"),
        Callee::Method { name, .. } => name.clone(),
        Callee::RecordMethod { record, name, .. } => format!("{record}:{name}"),
        Callee::Static { record, name } => format!("{record}.{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarjan_separa_ciclos_e_ordena_chamados_antes() {
        // 0 → 1 → 2 → 1 ; 3 → 3 ; 4 isolado
        let arestas = vec![vec![1], vec![2], vec![1], vec![3], vec![]];
        let comps = tarjan(&arestas);
        let pos = |v: usize| comps.iter().position(|c| c.contains(&v)).unwrap();
        assert_eq!(comps[pos(1)], vec![1, 2]);
        assert!(pos(1) < pos(0), "o ciclo 1-2 fecha antes de quem o chama");
        assert_eq!(comps[pos(3)], vec![3]);
        assert_eq!(comps.len(), 4);
    }

    #[test]
    fn uniao_e_descricao() {
        let e = Efeitos::FALIVEL.uniao(Efeitos {
            assincrono: true,
            falivel: false,
            estado: false,
            relogio: false,
            sessao: false,
            le: false,
            escreve: false,
        });
        assert_eq!(e, Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(e.descricao().as_deref(), Some("assíncrona e falível"));
        assert_eq!(
            e.uniao(Efeitos::ESTADO).descricao().as_deref(),
            Some("assíncrona, falível e usa o estado do módulo")
        );
        assert_eq!(Efeitos::ESTADO.descricao().as_deref(), Some("usa o estado do módulo"));
        assert_eq!(Efeitos::FALIVEL.predicado().as_deref(), Some("é falível"));
        assert_eq!(
            Efeitos::ASSINCRONO_FALIVEL.uniao(Efeitos::ESTADO).predicado().as_deref(),
            Some("é assíncrona e falível, e usa o estado do módulo")
        );
        assert_eq!(Efeitos::NENHUM.predicado(), None);
        assert_eq!(Efeitos::NENHUM.descricao(), None);
        assert_eq!(Efeitos::RELOGIO.predicado().as_deref(), Some("lê o relógio"));
        assert_eq!(
            Efeitos::FALIVEL.uniao(Efeitos::RELOGIO).predicado().as_deref(),
            Some("é falível, e lê o relógio")
        );
        assert_eq!(Efeitos::LE.predicado().as_deref(), Some("é assíncrona e falível, e lê o banco"));
        assert_eq!(
            Efeitos::LE.uniao(Efeitos::ESCREVE).descricao().as_deref(),
            Some("assíncrona, falível e lê e escreve no banco")
        );
        assert_eq!(Efeitos::ESCREVE.uniao(Efeitos::ASSINCRONO_FALIVEL), Efeitos::ESCREVE);
        assert!(Efeitos::NENHUM.nenhum());
    }

    // ---- inferência sobre programas de verdade ---------------------------

    use crate::checker::{Contexto, Exportacoes, check, check_com};
    use crate::lexer::lex;
    use crate::parser::parse;

    fn inferidos(fonte: &str) -> HashMap<String, Inferido> {
        let programa = parse(&lex(fonte).expect("léxico")).expect("sintaxe");
        let checado = check(&programa).unwrap_or_else(|e| panic!("tipo: {e:?}"));
        checado
            .program
            .iter()
            .filter_map(|top| match top {
                TypedTopLevel::Func { name, inferido, .. } => Some((name.clone(), *inferido)),
                TypedTopLevel::Method {
                    record,
                    name,
                    inferido,
                    ..
                } => Some((format!("{record}.{name}"), *inferido)),
                _ => None,
            })
            .collect()
    }

    const MAIN: &str = "function main(args: {string}): integer\n    return 0\nend\n";

    #[test]
    fn efeito_sobe_pelo_grafo_de_chamadas() {
        let r = inferidos(&format!(
            "import tempo\n\
             function c()\n    tempo.esperar(1)\nend\n\
             function b()\n    c()\nend\n\
             function a(): integer\n    b()\n    return 1\nend\n\
             function so_falha(): integer\n    return tempo.duracao_ms(\"1s\")\nend\n\
             function pura(x: integer): integer\n    return x + 1\nend\n{MAIN}"
        ));
        for nome in ["a", "b", "c"] {
            assert_eq!(r[nome].efeitos, Efeitos::ASSINCRONO_FALIVEL, "{nome}");
            assert_eq!(r[nome].ciclo, None, "{nome}");
        }
        assert_eq!(r["so_falha"].efeitos, Efeitos::FALIVEL);
        assert_eq!(r["pura"].efeitos, Efeitos::NENHUM);
        assert_eq!(r["main"].efeitos, Efeitos::NENHUM);
    }

    #[test]
    fn chamada_declarada_depois_e_dentro_de_expressao_tambem_conta() {
        // `main` chama `depois` dentro de um `print(.. ..)`, num índice de
        // array e num `if`; `depois` só é declarada mais abaixo.
        let r = inferidos(
            "import tempo\n\
             function main(args: {string}): integer\n\
             \x20   local v: {integer} = {1, 2}\n\
             \x20   if v[depois()] > 0 then\n        print(\"x\" .. depois())\n    end\n\
             \x20   return 0\nend\n\
             function depois(): integer\n    return tempo.duracao_ms(\"1ms\")\nend\n",
        );
        assert_eq!(r["main"].efeitos, Efeitos::FALIVEL);
    }

    #[test]
    fn recursao_direta_e_mutua_ganham_numero_de_ciclo() {
        let r = inferidos(&format!(
            "import tempo\n\
             function fat(n: integer): integer\n    if n == 0 then\n        return 1\n    end\n    return n * fat(n - 1)\nend\n\
             function par(n: integer): boolean\n    if n == 0 then\n        return true\n    end\n    return impar(n - 1)\nend\n\
             function impar(n: integer): boolean\n    if n == 0 then\n        return false\n    end\n    tempo.esperar(0)\n    return par(n - 1)\nend\n\
             function usa(): boolean\n    return par(2)\nend\n{MAIN}"
        ));
        // Recursão pura: tem ciclo, não tem efeito.
        assert!(r["fat"].ciclo.is_some());
        assert_eq!(r["fat"].efeitos, Efeitos::NENHUM);
        // O efeito de `impar` contamina o ciclo inteiro.
        assert_eq!(r["par"].efeitos, Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(r["par"].ciclo, r["impar"].ciclo);
        assert_ne!(r["par"].ciclo, r["fat"].ciclo);
        // Quem chama o ciclo de fora herda o efeito, mas não o ciclo.
        assert_eq!(r["usa"].efeitos, Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(r["usa"].ciclo, None);
    }

    #[test]
    fn metodos_entram_no_grafo() {
        let r = inferidos(&format!(
            "import tempo\n\
             record Fila\n    n: integer\nend\n\
             function Fila.nova(): Fila\n    tempo.esperar(0)\n    return {{n = 0}}\nend\n\
             function Fila:anda()\n    self.n = self.n + 1\nend\n\
             function Fila:anda_devagar()\n    tempo.esperar(1)\n    self.anda()\nend\n\
             function usa(): integer\n    local f = Fila.nova()\n    f.anda()\n    return f.n\nend\n\
             function usa_metodo(f: Fila)\n    f:anda_devagar()\nend\n{MAIN}"
        ));
        assert_eq!(r["Fila.nova"].efeitos, Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(r["Fila.anda"].efeitos, Efeitos::NENHUM);
        assert_eq!(r["Fila.anda_devagar"].efeitos, Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(r["usa"].efeitos, Efeitos::ASSINCRONO_FALIVEL, "pela função associada");
        assert_eq!(r["usa_metodo"].efeitos, Efeitos::ASSINCRONO_FALIVEL, "pelo método");
    }

    #[test]
    fn efeitos_atravessam_modulos_pelos_exports() {
        let fonte_dep = "import tempo\n\
             record Conexao\n    id: integer\nend\n\
             function Conexao:ping()\n    tempo.esperar(1)\nend\n\
             function abre(): Conexao\n    return {id = tempo.duracao_ms(\"1ms\")}\nend\n\
             function pura(): integer\n    return 1\nend\n";
        let dep = parse(&lex(fonte_dep).unwrap()).unwrap();
        let (_, exportado) =
            check_com(&dep, Contexto::importado(Exportacoes::new())).expect("dep tipa");
        assert_eq!(exportado.efeitos["abre"], Efeitos::FALIVEL);
        assert_eq!(exportado.efeitos["pura"], Efeitos::NENHUM);
        assert_eq!(
            exportado.metodos["Conexao"]["ping"].efeitos,
            Efeitos::ASSINCRONO_FALIVEL
        );

        let mut exports = Exportacoes::new();
        exports.insert("rede".to_string(), exportado);
        let fonte = "import rede\n\
             function usa_abre(): integer\n    return rede.abre().id\nend\n\
             function usa_ping(c: rede.Conexao)\n    c.ping()\nend\n\
             function usa_pura(): integer\n    return rede.pura()\nend\n\
             function main(args: {string}): integer\n    return 0\nend\n";
        let programa = parse(&lex(fonte).unwrap()).unwrap();
        let (checado, _) =
            check_com(&programa, Contexto::principal(exports)).expect("principal tipa");
        let efeitos_de = |nome: &str| {
            checado
                .program
                .iter()
                .find_map(|t| match t {
                    TypedTopLevel::Func { name, inferido, .. } if name == nome => {
                        Some(inferido.efeitos)
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(efeitos_de("usa_abre"), Efeitos::FALIVEL);
        assert_eq!(efeitos_de("usa_ping"), Efeitos::ASSINCRONO_FALIVEL);
        assert_eq!(efeitos_de("usa_pura"), Efeitos::NENHUM);
    }

    #[test]
    fn t126_estado_sobe_pelo_grafo_e_entre_modulos() {
        let r = inferidos(&format!(
            "local total = 0\n\
             function incrementa()\n    total = total + 1\nend\n\
             function via()\n    incrementa()\nend\n\
             function so_le(): integer\n    return total\nend\n\
             function sombra(): integer\n    local total = 3\n    return total\nend\n{MAIN}"
        ));
        for nome in ["incrementa", "via", "so_le"] {
            assert_eq!(r[nome].efeitos, Efeitos::ESTADO, "{nome}");
        }
        assert_eq!(r["sombra"].efeitos, Efeitos::NENHUM);

        let contador = parse(&lex("local n = 0\nfunction conta(): integer\n    n = n + 1\n    return n\nend\n").unwrap()).unwrap();
        let (_, exportado) = check_com(&contador, Contexto::importado(Exportacoes::new())).unwrap();
        assert_eq!(exportado.efeitos["conta"], Efeitos::ESTADO);
        let mut exports = Exportacoes::new();
        exports.insert("contador".to_string(), exportado);
        let principal = parse(
            &lex("import contador\nfunction main(args: {string}): integer\n    return contador.conta()\nend\n").unwrap(),
        )
        .unwrap();
        let (checado, _) = check_com(&principal, Contexto::principal(exports)).unwrap();
        assert!(crate::codegen::efeitos_do_main(&checado.program).estado);
    }
}
