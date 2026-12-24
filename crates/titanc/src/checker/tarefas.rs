//! O bloco `tarefas` (Titan Web, T178 e T179) e a chamada
//! `tarefa("nome", args)`.
//!
//! O bloco mora no módulo principal, que é checado por último; as chamadas,
//! em qualquer módulo. Como no `rota(...)`, o checker de cada módulo anota o
//! uso, e o driver o confere contra as tarefas declaradas
//! ([`confere_usos_de_tarefa`]).

use super::rotas::{Alvo, distancia, lista_de_nomes};
use super::*;
use crate::ast::{ItemDeTarefa, QuandoRoda, Referencia, Tarefas};

/// Os parâmetros de uma tarefa viram uma tupla no Rust gerado, e o serde lê
/// tuplas de até 16.
const MAXIMO_DE_PARAMETROS: usize = 16;

/// Uma tarefa do programa, com a função resolvida.
#[derive(Debug, Clone, PartialEq)]
pub struct TarefaChecada {
    pub loc: Loc,
    /// O nome na fila: o declarado, ou o da repetição (`a_cada 1h f`).
    pub nome: String,
    pub quando: QuandoRoda,
    pub alvo: Alvo,
    pub parametros: Vec<(String, Type)>,
}

/// Um `tarefa(nome, ...)` de um módulo, para o driver conferir.
#[derive(Debug, Clone, PartialEq)]
pub struct UsoDeTarefa {
    pub loc: Loc,
    pub nome: String,
    pub args: Vec<(Loc, Type)>,
}

/// O mesmo tipo dos dois lados da fila. O `T` serve a um parâmetro `T?`, e o
/// `nil` também: em JSON são iguais.
fn serve(parametro: &Type, argumento: &Type) -> bool {
    match (parametro, argumento) {
        (Type::Option { base }, Type::Option { base: b }) => serve(base, b),
        (Type::Option { .. }, Type::Nil) => true,
        (Type::Option { base }, outro) => serve(base, outro),
        // Pelo nome: o mesmo record pode chegar com e sem os campos.
        (Type::Record { name: a, .. }, Type::Record { name: b, .. })
        | (Type::Sum { name: a, .. }, Type::Sum { name: b, .. }) => a == b,
        (Type::Array { elem: a }, Type::Array { elem: b }) => serve(a, b) && serve(b, a),
        (Type::Map { keys: ka, values: va }, Type::Map { keys: kb, values: vb }) => {
            ka == kb && serve(va, vb) && serve(vb, va)
        }
        _ => parametro.equals(argumento),
    }
}

/// Confere os `tarefa(...)` de um módulo contra as tarefas do programa.
pub fn confere_usos_de_tarefa(usos: &[UsoDeTarefa], tarefas: &[TarefaChecada]) -> Vec<CheckError> {
    let mut erros = Vec::new();
    let mut erro = |loc: Loc, message: String| erros.push(CheckError { message, loc });
    let nomeadas: Vec<&TarefaChecada> = tarefas.iter().filter(|t| t.quando == QuandoRoda::NaFila).collect();
    for uso in usos {
        if nomeadas.is_empty() {
            erro(
                uso.loc,
                "`tarefa(...)` põe na fila uma tarefa declarada no bloco `tarefas` do módulo principal, e \
                 este programa não declara nenhuma com nome."
                    .to_string(),
            );
            continue;
        }
        let Some(tarefa) = nomeadas.iter().find(|t| t.nome == uso.nome) else {
            let nomes: Vec<&str> = nomeadas.iter().map(|t| t.nome.as_str()).collect();
            let parecidos: Vec<&str> = nomes.iter().copied().filter(|n| distancia(n, &uso.nome) <= 2).collect();
            let dica = if parecidos.is_empty() {
                format!("as tarefas do programa são {}.", lista_de_nomes(&nomes))
            } else {
                format!("quis dizer {}?", lista_de_nomes(&parecidos))
            };
            erro(uso.loc, format!("não há tarefa com o nome '{}' no bloco `tarefas`: {dica}", uso.nome));
            continue;
        };
        if tarefa.parametros.len() != uso.args.len() {
            let recebe = if tarefa.parametros.is_empty() {
                "não recebe argumentos".to_string()
            } else {
                let lista: Vec<String> =
                    tarefa.parametros.iter().map(|(n, t)| format!("{n}: {}", type_name(t))).collect();
                format!("recebe ({})", lista.join(", "))
            };
            erro(
                uso.loc,
                format!(
                    "a tarefa '{}' ({}) {recebe}, e `tarefa` recebeu {} argumento(s) depois do nome.",
                    uso.nome,
                    tarefa.alvo,
                    uso.args.len()
                ),
            );
            continue;
        }
        for (i, ((nome, esperado), (loc, ty))) in tarefa.parametros.iter().zip(&uso.args).enumerate() {
            if !serve(esperado, ty) {
                erro(
                    *loc,
                    format!(
                        "o argumento {} de `tarefa(\"{}\", ...)` é o '{nome}' de '{}', que é {}; veio {}.",
                        i + 1,
                        uso.nome,
                        tarefa.alvo,
                        type_name(esperado),
                        type_name(ty)
                    ),
                );
            }
        }
    }
    erros
}

impl Checker {
    /// `tarefa("nome", args)`: o nome é um literal, e cada argumento vai
    /// para a fila como JSON. O resto é conferido pelo driver.
    pub(super) fn check_uso_de_tarefa(&mut self, loc: Loc, args: &[Exp]) -> Option<TypedExp> {
        let Some(Exp::ExpString { value: nome, .. }) = args.first() else {
            self.error(
                loc,
                "o primeiro argumento de `tarefa` é o nome da tarefa, entre aspas, como está no bloco \
                 `tarefas`: `tarefa(\"avisa\", p.id)`.",
            );
            return None;
        };
        let mut typed = Vec::new();
        let mut tipos = Vec::new();
        let mut ok = true;
        for (i, arg) in args[1..].iter().enumerate() {
            let Some(t) = self.check_exp(arg, None) else {
                ok = false;
                continue;
            };
            if let Some(motivo) = self.motivo_fora_da_fila(&t.ty) {
                self.error(t.loc, format!("o argumento {} de `tarefa` não pode ir para a fila: {motivo}.", i + 1));
                ok = false;
                continue;
            }
            tipos.push((t.loc, t.ty.clone()));
            typed.push(t);
        }
        if !ok {
            return None;
        }
        self.tarefas_usadas.push(UsoDeTarefa { loc, nome: nome.clone(), args: tipos });
        Some(TypedExp { loc, ty: Type::Nil, kind: TypedExpKind::Tarefa { nome: nome.clone(), args: typed } })
    }

    /// Por que um valor não espera na fila, ou `None`.
    fn motivo_fora_da_fila(&self, ty: &Type) -> Option<String> {
        if let Some(m) = self.modelo_dentro(ty, &mut HashSet::new()) {
            return Some(format!(
                "'{m}' é um modelo, e o registro pode mudar enquanto a tarefa espera; passe o id e leia-o na \
                 tarefa"
            ));
        }
        self.motivo_sem_json(ty)
    }

    /// Checa os blocos `tarefas` do programa.
    pub(super) fn check_tarefas(&mut self, program: &Program) -> Option<TypedTopLevel> {
        let declaracoes: Vec<&Tarefas> = program
            .iter()
            .filter_map(|n| match n {
                TopLevel::TopLevelTarefas(t) => Some(t),
                _ => None,
            })
            .collect();
        let primeira = declaracoes.first()?.loc;
        if !self.principal {
            for t in &declaracoes {
                self.error(t.loc, "'tarefas' só pode ser declarada no módulo principal do programa, com as 'rotas'.");
            }
            return None;
        }
        if !super::rotas::tem_rotas(program) {
            self.error(
                primeira,
                "'tarefas' precisa de um servidor, que é quem as roda: declare as 'rotas' do programa.",
            );
            return None;
        }
        let mut tarefas: Vec<TarefaChecada> = Vec::new();
        for item in declaracoes.iter().flat_map(|t| &t.itens) {
            let Some(checada) = self.check_tarefa(item, program) else {
                continue;
            };
            if let Some(antes) = tarefas.iter().find(|t| t.nome == checada.nome) {
                self.error(
                    item.loc,
                    format!("a tarefa '{}' já está declarada na linha {}.", checada.nome, antes.loc.line),
                );
                continue;
            }
            tarefas.push(checada);
        }
        Some(TypedTopLevel::Tarefas { loc: primeira, tarefas })
    }

    fn check_tarefa(&mut self, item: &ItemDeTarefa, program: &Program) -> Option<TarefaChecada> {
        let destino: &Referencia = &item.destino;
        let funcao = self.resolve_funcao(destino, program, super::rotas::PAPEL_DE_TAREFA)?;
        let nome = match &item.quando {
            QuandoRoda::NaFila => item.nome.clone(),
            _ => format!("{} {destino}", item.nome),
        };
        if nome.chars().count() > 255 {
            self.error(item.loc, format!("o nome da tarefa '{nome}' passa de 255 caracteres."));
            return None;
        }
        if !matches!(funcao.retornos.as_slice(), [] | [Type::Nil]) {
            let tipos: Vec<String> = funcao.retornos.iter().map(type_name).collect();
            self.error(
                destino.loc,
                format!(
                    "a função de uma tarefa não devolve nada (não há quem receba), e '{destino}' devolve {}.",
                    tipos.join(", ")
                ),
            );
            return None;
        }
        if item.quando != QuandoRoda::NaFila && !funcao.parametros.is_empty() {
            self.error(
                destino.loc,
                format!("uma tarefa agendada roda sem argumentos, e '{destino}' recebe {}.", funcao.parametros.len()),
            );
            return None;
        }
        if funcao.parametros.len() > MAXIMO_DE_PARAMETROS {
            self.error(
                destino.loc,
                format!(
                    "uma tarefa recebe até {MAXIMO_DE_PARAMETROS} argumentos, e '{destino}' recebe {}: junte-os \
                     num record.",
                    funcao.parametros.len()
                ),
            );
            return None;
        }
        for (parametro, ty) in &funcao.parametros {
            if let Some(motivo) = self.motivo_fora_da_fila(ty) {
                self.error(
                    destino.loc,
                    format!("o parâmetro '{parametro}' da tarefa '{destino}' não pode vir da fila: {motivo}."),
                );
                return None;
            }
        }
        Some(TarefaChecada {
            loc: item.loc,
            nome,
            quando: item.quando.clone(),
            alvo: funcao.alvo,
            parametros: funcao.parametros,
        })
    }

    /// Com os efeitos prontos: a tarefa roda sem requisição e, com
    /// `./app trabalhar`, em outro processo.
    pub(super) fn confere_tarefas(&mut self, programa: &TypedProgram) {
        let tarefas: Vec<TarefaChecada> = programa
            .iter()
            .filter_map(|top| match top {
                TypedTopLevel::Tarefas { tarefas, .. } => Some(tarefas.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        for t in tarefas {
            let efeitos = self.efeitos_do_alvo(&t.alvo);
            if efeitos.sessao {
                self.error(
                    t.loc,
                    format!(
                        "a tarefa '{}' usa a sessão, e ela roda sem requisição nenhuma: passe o que precisa como \
                         argumento.",
                        t.alvo
                    ),
                );
            }
            if efeitos.estado {
                self.error(
                    t.loc,
                    format!(
                        "a tarefa '{}' usa variável de módulo, e ela pode rodar em outro processo (`trabalhar`), \
                         onde a variável é outra: guarde o valor no banco.",
                        t.alvo
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;

    const ROTAS: &str = "import web\n\
        function inicio(): web.Resposta\n    return web.texto(\"oi\")\nend\n\
        rotas web\n    get \"/\" -> inicio\nend\n";

    /// Checa o programa e os `tarefa(...)` dele; devolve as tarefas e os
    /// textos dos erros.
    fn checa(resto: &str) -> (Vec<TarefaChecada>, String) {
        let fonte = format!("{ROTAS}{resto}");
        let tokens = lex(&fonte).expect("léxico");
        let programa = match parse(&tokens) {
            Ok(p) => p,
            Err(e) => return (Vec::new(), e.message),
        };
        match check(&programa) {
            Err(erros) => (Vec::new(), erros.iter().map(|e| format!("{}: {}\n", e.loc.line, e.message)).collect()),
            Ok(c) => {
                let tarefas: Vec<TarefaChecada> = c
                    .program
                    .iter()
                    .filter_map(|t| match t {
                        TypedTopLevel::Tarefas { tarefas, .. } => Some(tarefas.clone()),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                let erros = confere_usos_de_tarefa(&c.tarefas_usadas, &tarefas);
                (tarefas, erros.iter().map(|e| format!("{}\n", e.message)).collect())
            }
        }
    }

    #[test]
    fn t178_tarefas_e_usos() {
        let (tarefas, erros) = checa(
            "record Item\n    nome: string\n    preco: decimal\nend\n\
             enum Forma\n    Pix\n    Cartao(integer)\nend\n\
             function avisa(id: integer, nota: string?, itens: {Item}, f: Forma)\n    print(\"x\")\nend\n\
             function limpa()\n    print(\"x\")\nend\n\
             tarefas\n    avisa -> avisa\n    a_cada \"90min\" -> limpa\n    todo_dia \"03:05\" -> limpa; varre -> limpa\nend\n\
             function pede(x: Item)\n\
             \x20   local n: string? = nil\n\
             \x20   tarefa(\"avisa\", 1, \"oi\", {x}, Pix)\n\
             \x20   tarefa(\"avisa\", 1, nil, {x, x}, Cartao(2))\n\
             \x20   tarefa(\"avisa\", 1, n, {x}, Pix)\n\
             \x20   tarefa(\"varre\")\nend\n",
        );
        assert_eq!(erros, "");
        let resumo: Vec<(&str, &QuandoRoda, String)> =
            tarefas.iter().map(|t| (t.nome.as_str(), &t.quando, t.alvo.to_string())).collect();
        assert_eq!(
            resumo,
            [
                ("avisa", &QuandoRoda::NaFila, "avisa".to_string()),
                ("a_cada 90min limpa", &QuandoRoda::ACada(5400), "limpa".to_string()),
                ("todo_dia 03:05 limpa", &QuandoRoda::TodoDia(3, 5), "limpa".to_string()),
                ("varre", &QuandoRoda::NaFila, "limpa".to_string()),
            ]
        );
    }

    #[test]
    fn t178_usos_errados() {
        let base = "function avisa(id: integer, nota: string?)\n    print(\"x\")\nend\n\
                    function limpa()\n    print(\"x\")\nend\n\
                    tarefas\n    avisa -> avisa\n    limpa -> limpa\nend\n";
        for (uso, trecho) in [
            ("tarefa(\"avissa\", 1)", "não há tarefa com o nome 'avissa' no bloco `tarefas`: quis dizer 'avisa'?"),
            ("tarefa(\"some\", 1)", "as tarefas do programa são 'avisa' ou 'limpa'."),
            ("tarefa(\"avisa\")", "recebe (id: integer, nota: string?), e `tarefa` recebeu 0 argumento(s)"),
            ("tarefa(\"limpa\", 1)", "não recebe argumentos, e `tarefa` recebeu 1"),
            ("tarefa(\"avisa\", \"1\", nil)", "o argumento 1 de `tarefa(\"avisa\", ...)` é o 'id' de 'avisa', que é integer; veio string."),
            ("tarefa(\"avisa\", 1, 2)", "o argumento 2 de `tarefa(\"avisa\", ...)` é o 'nota'"),
            ("tarefa(1)", "o primeiro argumento de `tarefa` é o nome da tarefa, entre aspas"),
            ("tarefa(\"avisa\", limpa, nil)", "o argumento 1 de `tarefa` não pode ir para a fila: uma função não tem forma JSON."),
            ("local x: integer = tarefa(\"limpa\")", "integer"),
        ] {
            let (_, erros) = checa(&format!("{base}function pede()\n    {uso}\nend\n"));
            assert!(erros.contains(trecho), "{uso}: {erros}");
        }
        let (_, erros) = checa("function pede()\n    tarefa(\"x\")\nend\n");
        assert!(erros.contains("este programa não declara nenhuma"), "{erros}");
        // Uma função do programa com o mesmo nome continua dela.
        let (_, erros) = checa("function tarefa(x: integer)\n    print(\"x\")\nend\nfunction pede()\n    tarefa(3)\nend\n");
        assert_eq!(erros, "");
    }

    #[test]
    fn t178_declaracoes_erradas() {
        for (declara, trecho) in [
            ("tarefas\nend\n", "precisa de pelo menos uma tarefa"),
            ("tarefas\n    a -> \nend\n", "Esperava a função da tarefa depois de '->'"),
            ("tarefas\n    a f\nend\n", "Esperava '->' e a função da tarefa 'a'."),
            ("tarefas\n    3 -> f\nend\n", "Esperava uma tarefa (`nome -> funcao`"),
            ("tarefas\n    a \"1h\" -> f\nend\n", "só `a_cada` e `todo_dia` levam um texto"),
            ("tarefas\n    a_cada \"1 hora\" -> f\nend\n", "o intervalo de `a_cada` é um número com a unidade"),
            ("tarefas\n    a_cada \"0s\" -> f\nend\n", "veio '0s'"),
            ("tarefas\n    a_cada \"99999999999999999999d\" -> f\nend\n", "até 366d"),
            ("tarefas\n    a_cada \"-1h\" -> f\nend\n", "veio '-1h'"),
            ("tarefas\n    todo_dia \"24:00\" -> f\nend\n", "a hora de `todo_dia` é `hh:mm`"),
            ("tarefas\n    todo_dia \"3:00\" -> f\nend\n", "veio '3:00'"),
            ("tarefas\n    todo_dia \"+3:00\" -> f\nend\n", "veio '+3:00'"),
            ("tarefas\n    a -> nada\nend\n", "a função de uma tarefa 'nada' não foi declarada"),
            ("tarefas\n    a -> f\n    a -> g\nend\n", "a tarefa 'a' já está declarada na linha 28."),
            ("tarefas\n    a_cada \"1h\" -> f\n    a_cada \"1h\" -> f\nend\n", "a tarefa 'a_cada 1h f' já está declarada"),
            ("tarefas\n    todo_dia \"03:00\" -> g\nend\n", "uma tarefa agendada roda sem argumentos, e 'g' recebe 1."),
            ("tarefas\n    a -> devolve\nend\n", "a função de uma tarefa não devolve nada (não há quem receba), e 'devolve' devolve integer."),
            ("tarefas\n    a -> opaca\nend\n", "o parâmetro 'r' da tarefa 'opaca' não pode vir da fila: o tipo opaco 'web.Resposta' não tem forma JSON."),
            ("tarefas\n    a -> oculta\nend\n", "'oculta' é `local` e não pode ser a função de uma tarefa; tire o `local`."),
            ("tarefas\n    a -> web.texto\nend\n", "a função de uma tarefa é uma função Titan do programa"),
            ("tarefas\n    a -> soma\nend\n", "a tarefa 'soma' usa variável de módulo"),
        ] {
            let (_, erros) = checa(&format!(
                "local total: integer = 0\n\
                 function f()\n    print(\"x\")\nend\nfunction g(x: integer)\n    print(\"x\")\nend\n\
                 function devolve(): integer\n    return 1\nend\nfunction opaca(r: web.Resposta)\n    print(\"x\")\nend\n\
                 function soma()\n    total = total + 1\nend\nlocal function oculta()\n    print(\"x\")\nend\n{declara}"
            ));
            assert!(erros.contains(trecho), "{declara}: {erros}");
        }
    }

    #[test]
    fn t178_so_com_rotas() {
        let fonte = "function f()\n    print(\"x\")\nend\ntarefas\n    a -> f\nend\nfunction main(args: {string}): integer\n    return 0\nend\n";
        let programa = parse(&lex(fonte).expect("léxico")).expect("sintaxe");
        let erros = check(&programa).expect_err("sem rotas");
        assert!(erros[0].message.contains("precisa de um servidor"), "{erros:?}");
    }
}
