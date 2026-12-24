//! `titan gerar modelo` e `titan gerar recurso` (T190): o modelo de um
//! cadastro e, no `recurso`, as sete páginas dele (a lista, o formulário
//! novo, a gravação, o detalhe, a edição, a alteração e a exclusão), com os
//! templates, o CSS, a migração e os testes.
//!
//! Com `dono:contas.Usuario`, o registro é de quem entrou: toda consulta
//! começa pelo dono, o registro de outra pessoa responde 404 como o que não
//! existe, e uma relação só oferece (e só aceita) os registros da própria
//! pessoa.

use titanc::admin::{self, titulo};
use titanc::ast::{Formato, Literal, Regra};
use titanc::inventario::Inventario;

use super::campos::{Campo, DONO, Tipo};
use super::nomes;
use super::obra::{Obra, Projeto};
use super::pagina::{self, Moldura};

/// Uma relação do recurso que não é o dono.
struct Relacao {
    campo: Campo,
    /// `categorias.Categoria`.
    tipo: String,
    /// A coluna que diz qual registro é; sem uma, o número dele.
    rotulo: Option<String>,
    /// O modelo do outro lado também tem dono: só valem os de quem entrou.
    do_dono: bool,
}

struct Recurso {
    /// `Gasto`.
    modelo: String,
    /// `gasto`: a variável e a prop.
    um: String,
    /// `gastos`: o módulo, o caminho e os arquivos.
    modulo: String,
    /// `Gastos`: o começo do nome dos componentes.
    componente: String,
    campos: Vec<Campo>,
    /// `contas.Usuario`.
    dono: Option<String>,
    relacoes: Vec<Relacao>,
    /// `contas.Moldura`.
    moldura: String,
}

/// O que veio na linha de comando.
pub struct Pedido {
    pub nome: String,
    pub modulo: Option<String>,
    pub campos: Vec<Campo>,
}

const OPCOES: usize = 200;
const POR_PAGINA: usize = 50;

/// O modelo, o módulo e a migração.
pub fn modelo(projeto: &Projeto, pedido: &Pedido) -> Result<(), String> {
    let modulo = nome_do_modulo(pedido)?;
    projeto.confere_tipos(std::slice::from_ref(&pedido.nome))?;
    confere_campos(projeto, pedido)?;
    let fonte = format!(
        "-- O modelo {} (titan gerar modelo): uma tabela. Mudou aqui, `titan migracao criar`.\n{}{}",
        pedido.nome,
        importa(&modulos_das_relacoes(&pedido.campos), "\n"),
        declara_modelo(&pedido.nome, &pedido.campos)
    );
    let caminho = format!("src/{modulo}.titan");
    projeto.aplica(&Obra {
        arquivos: vec![(caminho.clone(), fonte)],
        modulos: vec![(modulo.clone(), caminho.clone())],
        imports: vec![modulo.clone()],
        migracao: Some(modulo.clone()),
        ..Obra::default()
    })?;
    println!("criado: {caminho}");
    println!("titan.toml: o módulo '{modulo}'");
    println!("{}: `import {modulo}`", projeto.relativo(&projeto.manifesto.principal));
    println!(
        "\nPróximo passo: titan construir && ./{} migracao aplicar. No código, `{modulo}.{nome}.criar({{...}})` e \
         `{modulo}.{nome}.onde(...)`.",
        projeto.manifesto.nome,
        nome = pedido.nome
    );
    Ok(())
}

/// O cadastro inteiro.
pub fn recurso(projeto: &Projeto, pedido: &Pedido) -> Result<(), String> {
    let modulo = nome_do_modulo(pedido)?;
    confere_campos(projeto, pedido)?;
    let dono = dono(projeto, pedido)?;
    let relacoes = relacoes(projeto, pedido, dono.is_some())?;
    if pedido.campos.iter().all(|c| c.nome == DONO) {
        return Err("um recurso precisa de pelo menos um campo além do dono.".to_string());
    }
    if let Some(c) = pedido.campos.iter().find(|c| c.unico && dono.is_some()) {
        return Err(format!(
            "com `{DONO}`, o `unico` de '{}' valeria entre todas as pessoas, e uma não poderia repetir o que outra \
             já usou: tire o `unico`.",
            c.nome
        ));
    }
    let snake = titanc::checker::snake_case(&pedido.nome);
    let componente = nomes::camelo(&modulo);
    let moldura = Moldura::do_projeto(projeto)?;
    let r = Recurso {
        // A variável não pode esconder um módulo que o código usa.
        um: if nomes::reservado(&snake) || snake == modulo || projeto.manifesto.modulo(&snake).is_some() {
            format!("um_{snake}")
        } else {
            snake
        },
        modelo: pedido.nome.clone(),
        modulo,
        componente,
        campos: pedido.campos.clone(),
        dono,
        relacoes,
        moldura: moldura.tipo(),
    };
    projeto.confere_tipos(&r.tipos())?;
    let testes = r.testes(&projeto.inventario);
    let mut obra = Obra {
        arquivos: vec![
            (format!("src/{}.titan", r.modulo), r.fonte()),
            (format!("src/{}_lista.html", r.modulo), r.lista_html()),
            (format!("src/{}_mostra.html", r.modulo), r.mostra_html()),
            (format!("src/{}_novo.html", r.modulo), r.formulario_html(false)),
            (format!("src/{}_edita.html", r.modulo), r.formulario_html(true)),
            (format!("src/{}.css", r.modulo), pagina::CSS_DO_RECURSO.to_string()),
        ],
        modulos: vec![(r.modulo.clone(), format!("src/{}.titan", r.modulo))],
        imports: vec![r.modulo.clone()],
        rotas: format!(
            "\n-- {} (titan gerar recurso): lista, novo, cria, mostra, edita, atualiza e remove.\nrotas web\n    \
             recurso \"/{m}\" -> {m}\nend\n",
            titulo(&r.modulo),
            m = r.modulo
        ),
        migracao: Some(r.modulo.clone()),
    };
    moldura.entra(&mut obra);
    if let Ok(texto) = &testes {
        obra.arquivos.push((format!("testes/{}.titan", r.modulo), texto.clone()));
    }
    projeto.aplica(&obra)?;
    println!("criados: {}", obra.arquivos.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "));
    println!("titan.toml: {}", obra.modulos.iter().map(|(n, _)| format!("o módulo '{n}'")).collect::<Vec<_>>().join(" e "));
    println!("{}: `import {m}` e `recurso \"/{m}\" -> {m}`", projeto.relativo(&projeto.manifesto.principal), m = r.modulo);
    if let Err(porque) = &testes {
        println!("os testes não foram escritos: {porque}. Escreva-os em testes/{}.titan.", r.modulo);
    }
    println!("\nPróximos passos:\n  1. aplique a migração: titan construir && ./{} migracao aplicar;", projeto.manifesto.nome);
    if testes.is_ok() {
        println!("  2. rode os testes: titan testar {};", r.modulo);
    }
    println!("  {}. abra /{} (e ponha um link para ela na página inicial).", if testes.is_ok() { 3 } else { 2 }, r.modulo);
    if r.dono.is_none() {
        println!(
            "\nAtenção: qualquer visitante lê, altera e exclui em /{}. Para que cada pessoa veja só o que é dela, gere \
             com `{DONO}:contas.Usuario`; para fechar as páginas, ponha o `recurso` num `grupo` com um middleware.",
            r.modulo
        );
    }
    Ok(())
}

fn nome_do_modulo(pedido: &Pedido) -> Result<String, String> {
    nomes::confere_tipo(&pedido.nome)?;
    let modulo =
        pedido.modulo.clone().unwrap_or_else(|| nomes::plural(&titanc::checker::snake_case(&pedido.nome)));
    nomes::confere_modulo(&modulo)?;
    Ok(modulo)
}

/// Os campos não se repetem, e as relações apontam para modelos do projeto.
fn confere_campos(projeto: &Projeto, pedido: &Pedido) -> Result<(), String> {
    if pedido.campos.is_empty() {
        return Err(format!(
            "diga os campos: titan gerar recurso {} descricao:string valor:decimal dia:data",
            pedido.nome
        ));
    }
    let mut colunas = std::collections::BTreeSet::new();
    for c in &pedido.campos {
        if !colunas.insert(c.coluna()) || (c.coluna() != c.nome && pedido.campos.iter().any(|o| o.nome == c.coluna())) {
            return Err(format!("o campo '{}' aparece duas vezes.", c.nome));
        }
        if let Tipo::Relacao { modulo, modelo } = &c.tipo
            && projeto.inventario.modelo(modulo, modelo).is_none()
        {
            let ha: Vec<String> =
                projeto.inventario.modelos.iter().map(|m| format!("{}.{}", m.nome.0, m.nome.1)).collect();
            return Err(format!(
                "não achei o modelo '{modulo}.{modelo}', do campo '{}'. Os do projeto: {}. Gere-o antes com `titan \
                 gerar modelo`.",
                c.nome,
                if ha.is_empty() { "nenhum".to_string() } else { ha.join(", ") }
            ));
        }
    }
    Ok(())
}

/// O tipo de quem é o dono, conferido com o `usuario -> f` das rotas.
fn dono(projeto: &Projeto, pedido: &Pedido) -> Result<Option<String>, String> {
    let Some(campo) = pedido.campos.iter().find(|c| c.nome == DONO) else {
        return Ok(None);
    };
    let Tipo::Relacao { modulo, modelo } = &campo.tipo else {
        return Err(format!("`{DONO}` é uma relação: `{DONO}:contas.Usuario`."));
    };
    match &projeto.inventario.usuario {
        Some((m, n)) if m == modulo && n == modelo => Ok(Some(format!("{modulo}.{modelo}"))),
        Some((m, n)) => Err(format!(
            "o usuário das rotas (`usuario -> f`) é `{m}.{n}`, e o `{DONO}` tem de ser ele: `{DONO}:{m}.{n}`."
        )),
        None => Err(format!(
            "o `{DONO}` é quem entrou no site, e as rotas não dizem quem é (`usuario -> f`): rode antes `titan gerar \
             autenticacao`."
        )),
    }
}

fn relacoes(projeto: &Projeto, pedido: &Pedido, tem_dono: bool) -> Result<Vec<Relacao>, String> {
    let usuario = projeto.inventario.usuario.as_ref();
    let mut saida = Vec::new();
    for campo in pedido.campos.iter().filter(|c| c.nome != DONO) {
        let Tipo::Relacao { modulo, modelo } = &campo.tipo else { continue };
        let alvo = (modulo.clone(), modelo.clone());
        if usuario == Some(&alvo) {
            return Err(format!(
                "o formulário de '{}' mostraria o nome de todas as pessoas do site a quem o abrisse. Se o registro é de \
                 quem o cria, chame o campo de `{DONO}`; senão, gere sem ele e escreva essa parte.",
                campo.nome
            ));
        }
        let modelo_do_alvo = projeto.inventario.modelo(modulo, modelo).expect("conferido em confere_campos");
        let do_dono = usuario.is_some_and(|u| {
            modelo_do_alvo.campos.iter().any(|c| c.relacao == DONO && c.tipo == admin::Tipo::Relacao { alvo: u.clone() })
        });
        if do_dono && !tem_dono {
            return Err(format!(
                "cada '{modulo}.{modelo}' é de uma pessoa, e este recurso não tem dono: o formulário mostraria os de \
                 todas. Acrescente `{DONO}:{}`.",
                usuario.map(|(m, n)| format!("{m}.{n}")).unwrap_or_default()
            ));
        }
        saida.push(Relacao {
            campo: campo.clone(),
            tipo: format!("{modulo}.{modelo}"),
            rotulo: modelo_do_alvo.rotulo().map(|c| c.nome.clone()),
            do_dono,
        });
    }
    Ok(saida)
}

fn modulos_das_relacoes(campos: &[Campo]) -> Vec<String> {
    let mut modulos: Vec<String> = campos
        .iter()
        .filter_map(|c| match &c.tipo {
            Tipo::Relacao { modulo, .. } => Some(modulo.clone()),
            _ => None,
        })
        .collect();
    modulos.sort();
    modulos.dedup();
    modulos
}

fn importa(modulos: &[String], fim: &str) -> String {
    let linhas: String = modulos.iter().map(|m| format!("import {m}\n")).collect();
    if linhas.is_empty() { linhas } else { format!("{linhas}{fim}") }
}

/// Linhas `nome: tipo   regras`, com as regras alinhadas.
fn alinhadas(linhas: &[(String, Vec<String>)]) -> String {
    let largura = linhas.iter().filter(|(_, r)| !r.is_empty()).map(|(l, _)| l.chars().count()).max().unwrap_or(0);
    linhas
        .iter()
        .map(|(l, r)| {
            if r.is_empty() {
                format!("    {l}\n")
            } else {
                format!("    {l}{}  {}\n", " ".repeat(largura - l.chars().count()), r.join(", "))
            }
        })
        .collect()
}

fn declara_modelo(nome: &str, campos: &[Campo]) -> String {
    let mut linhas: Vec<(String, Vec<String>)> = campos
        .iter()
        .map(|c| (format!("{}: {}", c.nome, c.no_modelo()), c.regras().into_iter().chain(c.modificadores()).collect()))
        .collect();
    linhas.push(("criado_em: data_hora".to_string(), vec!["automatico".to_string()]));
    format!("modelo {nome}\n{}end\n", alinhadas(&linhas))
}

/// O literal de texto do Titan (o que o gerador põe não tem aspas).
fn aspas(texto: &str) -> String {
    format!("\"{texto}\"")
}

impl Recurso {
    /// Os nomes de tipo que o módulo declara.
    fn tipos(&self) -> Vec<String> {
        let mut tipos = vec![self.modelo.clone(), format!("DadosDe{}", self.modelo)];
        if !self.relacoes.is_empty() {
            tipos.push(format!("OpcaoDe{}", self.modelo));
        }
        tipos.extend(["Lista", "Mostra", "Novo", "Edita"].map(|a| format!("{}{a}", self.componente)));
        tipos
    }

    /// Troca as marcas de um molde pelos nomes do recurso.
    fn troca(&self, molde: &str) -> String {
        molde
            .replace("«Modelo»", &self.modelo)
            .replace("«um»", &self.um)
            .replace("«modulo»", &self.modulo)
            .replace("«Componente»", &self.componente)
            .replace("«Moldura»", &self.moldura)
            .replace("«Varios»", &titulo(&self.modulo))
            .replace("«Titulo»", &titulo(&self.modelo))
            .replace("«OPCOES»", &OPCOES.to_string())
            .replace("«POR_PAGINA»", &POR_PAGINA.to_string())
            .replace("«ATE_A_PROXIMA»", &(POR_PAGINA - 1).to_string())
            // O primeiro parâmetro de cada ação, com dono.
            .replace("«u, »", &self.dono.as_ref().map_or_else(String::new, |d| format!("u: {d}, ")))
            .replace("«u»", &self.dono.as_ref().map_or_else(String::new, |d| format!("u: {d}")))
            .replace("«passa u, »", if self.dono.is_some() { "u, " } else { "" })
            .replace("«passa u»", if self.dono.is_some() { "u" } else { "" })
            .replace("«do dono»", if self.dono.is_some() { ".onde(dono_id == u.id)" } else { "" })
            .replace("«e do dono»", if self.dono.is_some() { "dono_id == u.id and " } else { "" })
    }

    fn do_formulario(&self) -> impl Iterator<Item = &Campo> {
        self.campos.iter().filter(|c| c.nome != DONO)
    }

    /// As colunas da lista: as cinco primeiras que cabem numa linha.
    fn da_lista(&self) -> Vec<&Campo> {
        self.do_formulario()
            .filter(|c| match c.tipo {
                Tipo::Texto { longo } => !longo,
                // O nome da relação opcional pede uma conta por linha.
                Tipo::Relacao { .. } => !c.opcional && self.relacao(c).rotulo.is_some(),
                _ => true,
            })
            .take(5)
            .collect()
    }

    fn relacao(&self, campo: &Campo) -> &Relacao {
        self.relacoes.iter().find(|r| r.campo == *campo).expect("a relação do campo")
    }

    /// `.com(categoria, conta)`, com as relações de `campos`.
    fn com<'a>(&self, campos: impl Iterator<Item = &'a Campo>) -> String {
        let nomes: Vec<&str> =
            campos.filter(|c| matches!(c.tipo, Tipo::Relacao { .. })).map(|c| c.nome.as_str()).collect();
        if nomes.is_empty() { String::new() } else { format!(".com({})", nomes.join(", ")) }
    }

    /// As props com as opções dos `<select>`.
    fn props_das_opcoes(&self) -> String {
        self.relacoes.iter().map(|r| format!("    prop opcoes_de_{}: {{OpcaoDe{}}}\n", r.campo.nome, self.modelo)).collect()
    }

    /// `opcoes_de_categoria = opcoes_de_categoria(u, gasto.categoria_id)`.
    fn passa_opcoes(&self, com_o_registro: bool) -> Vec<String> {
        self.relacoes
            .iter()
            .map(|r| {
                let atual = if com_o_registro { format!("{}.{}", self.um, r.campo.coluna()) } else { "nil".to_string() };
                let u = if r.do_dono { "u, " } else { "" };
                format!("opcoes_de_{n} = lista_de_{n}({u}{atual})", n = r.campo.nome)
            })
            .collect()
    }

    fn fonte(&self) -> String {
        let mut s = String::new();
        s.push_str(&self.troca(
            "-- «Varios» (titan gerar recurso): a lista, o cadastro, o detalhe, a edição e a\n-- exclusão, em /«modulo». O \
             módulo é do programa: mude o que quiser.\n",
        ));
        if self.dono.is_some() {
            s.push_str(
                "--\n-- Cada registro é de quem o criou: toda consulta começa pelo dono, e o de outra\n-- pessoa \
                 responde 404, como o que não existe.\n",
            );
        }
        let mut modulos = modulos_das_relacoes(&self.campos);
        let da_moldura = self.moldura.split('.').next().unwrap_or_default().to_string();
        modulos.push(da_moldura);
        modulos.sort();
        modulos.dedup();
        s.push_str("import web\nimport sessao\n");
        s.push_str(&importa(&modulos, "\n"));
        s.push_str(&declara_modelo(&self.modelo, &self.campos));

        // O record do formulário.
        s.push_str(if self.dono.is_some() {
            "\n-- O que o formulário manda. O dono não está aqui: é quem entrou, e nunca vem de\n-- fora.\n"
        } else {
            "\n-- O que o formulário manda.\n"
        });
        let linhas: Vec<(String, Vec<String>)> =
            self.do_formulario().map(|c| (format!("{}: {}", c.coluna(), c.no_formulario()), c.regras())).collect();
        s.push_str(&self.troca("record DadosDe«Modelo»\n"));
        s.push_str(&alinhadas(&linhas));
        s.push_str("end\n");
        if !self.relacoes.is_empty() {
            s.push_str(&self.troca(
                "\n-- Uma opção de um <select>.\nrecord OpcaoDe«Modelo»\n    id: integer\n    texto: string\n    escolhida: \
                 boolean\nend\n",
            ));
        }

        // Os componentes.
        s.push_str(&self.troca(
            "\ncomponente «Componente»Lista\n    prop «modulo»: {«Modelo»}\n    prop aviso: string?\n    prop pagina: \
             integer\n    prop paginas: integer\n    visao \"«modulo»_lista.html\"\n    estilo \"«modulo».css\"\nend\n\n\
             componente «Componente»Mostra\n    prop «um»: «Modelo»\n",
        ));
        for r in self.relacoes.iter().filter(|r| r.precisa_do_nome()) {
            s.push_str(&format!("    prop nome_de_{}: string?\n", r.campo.nome));
        }
        s.push_str(&self.troca(
            "    prop aviso: string?\n    visao \"«modulo»_mostra.html\"\n    estilo \"«modulo».css\"\nend\n\ncomponente \
             «Componente»Novo\n",
        ));
        s.push_str(&self.props_das_opcoes());
        s.push_str(&self.troca(
            "    visao \"«modulo»_novo.html\"\n    estilo \"«modulo».css\"\nend\n\ncomponente «Componente»Edita\n    prop \
             «um»: «Modelo»\n",
        ));
        s.push_str(&self.props_das_opcoes());
        s.push_str(&self.troca("    visao \"«modulo»_edita.html\"\n    estilo \"«modulo».css\"\nend\n"));

        // As funções de apoio.
        if self.dono.is_some() {
            s.push_str("\n-- O registro `qual`, se é de quem entrou.\n");
        } else {
            s.push_str("\n-- O registro `qual`, se existe.\n");
        }
        s.push_str(&self.troca("local function acha(«u, »qual: integer): «Modelo»?\n    return «Modelo».onde(«e do dono»id == qual)"));
        s.push_str(&self.com(self.do_formulario()));
        s.push_str(".primeiro()\nend\n");
        for r in &self.relacoes {
            s.push_str(&self.lista_de_opcoes(r));
        }
        let conferidas: Vec<&Relacao> = self.relacoes.iter().filter(|r| r.do_dono).collect();
        if !conferidas.is_empty() {
            s.push_str(&self.recusa(&conferidas));
        }
        s.push_str(&self.acoes(!conferidas.is_empty()));
        s
    }

    /// A função com as opções do `<select>` de uma relação.
    fn lista_de_opcoes(&self, r: &Relacao) -> String {
        let (n, tipo) = (&r.campo.nome, &r.tipo);
        let u = match &self.dono {
            Some(d) if r.do_dono => format!("u: {d}, "),
            _ => String::new(),
        };
        let filtro = if r.do_dono { ".onde(dono_id == u.id)" } else { "" };
        let (ordem, texto) = match &r.rotulo {
            Some(c) => (c.clone(), format!("item.{c}")),
            None => ("id".to_string(), "\"nº \" .. item.id".to_string()),
        };
        format!(
            "\n-- As opções de `{n}`{}: até {OPCOES}. Com mais que isso, troque o\n-- <select> por uma busca.\nlocal \
             function lista_de_{n}({u}atual: integer?): {{OpcaoDe{modelo}}}\n    local opcoes: {{OpcaoDe{modelo}}} = {{}}\n    \
             for item in {tipo}{filtro}.ordenar({ordem}).limite({OPCOES}).todos() do\n        local escolhida = false\n        \
             if atual ~= nil then\n            escolhida = item.id == atual\n        end\n        opcoes[#opcoes + 1] = {{id = \
             item.id, texto = {texto}, escolhida = escolhida}}\n    end\n    return opcoes\nend\n",
            if r.do_dono { ", de quem entrou" } else { "" },
            modelo = self.modelo,
        )
    }

    /// A conferência das relações com dono.
    fn recusa(&self, conferidas: &[&Relacao]) -> String {
        let mut s = self.troca(
            "\n-- O número de uma relação vem do navegador, e pode ser o de outra pessoa: só vale\n-- o que é de quem \
             entrou.\nlocal function recusa(«u, »d: DadosDe«Modelo»): web.Resposta?\n",
        );
        for r in conferidas {
            let (coluna, tipo) = (r.campo.coluna(), &r.tipo);
            let erro = format!("return web.invalido({{[\"{coluna}\"] = \"escolha uma das opções\"}})");
            if r.campo.opcional {
                s.push_str(&format!(
                    "    local {coluna}_enviado? = d.{coluna}\n    if {coluna}_enviado ~= nil and not {tipo}.onde(dono_id \
                     == u.id and id == {coluna}_enviado).existe() then\n        {erro}\n    end\n"
                ));
            } else {
                s.push_str(&format!(
                    "    if not {tipo}.onde(dono_id == u.id and id == d.{coluna}).existe() then\n        {erro}\n    end\n"
                ));
            }
        }
        s.push_str("    return nil\nend\n");
        s
    }

    /// As sete funções das rotas.
    fn acoes(&self, confere: bool) -> String {
        let mut s = self.troca(
            "\nfunction lista(«u, »pagina: integer?): «Componente»Lista\n    local desta = 1\n    if pagina ~= nil and pagina \
             > 1 then\n        desta = pagina\n    end\n    local total = «Modelo»«do dono».contar()\n    return {\n        \
             «modulo» = «Modelo»«do dono».ordenar_desc(id)",
        );
        s.push_str(&self.com(self.da_lista().into_iter()));
        s.push_str(&self.troca(
            ".pagina(desta, «POR_PAGINA»).todos(),\n        aviso = sessao.aviso(),\n        pagina = desta,\n        paginas = \
             (total + «ATE_A_PROXIMA») // «POR_PAGINA»\n    }\nend\n",
        ));

        s.push_str(&self.troca("\nfunction novo(«u»): «Componente»Novo\n    return "));
        s.push_str(&format!("{{{}}}\nend\n", self.passa_opcoes(false).join(", ")));

        s.push_str(&self.troca("\nfunction cria(«u, »d: DadosDe«Modelo»): web.Resposta\n"));
        let recusa = |recuo: &str| {
            let t = "if recusada ~= nil then\n    return recusada\nend\n";
            let mut s = format!("{recuo}local recusada? = recusa(u, d)\n");
            for l in t.lines() {
                s.push_str(&format!("{recuo}{l}\n"));
            }
            s
        };
        if confere {
            s.push_str(&recusa("    "));
        }
        let mut campos: Vec<String> = self.dono.iter().map(|_| "dono_id = u.id".to_string()).collect();
        campos.extend(self.do_formulario().map(|c| format!("{c} = d.{c}", c = c.coluna())));
        s.push_str(&self.troca("    local «um» = «Modelo».criar({\n        "));
        s.push_str(&campos.join(",\n        "));
        s.push_str(&self.troca(
            "\n    })\n    sessao.avisa(\"Gravado.\")\n    return web.redireciona(rota(\"«modulo».mostra\", «um».id))\nend\n",
        ));

        s.push_str(&self.troca(
            "\nfunction mostra(«u, »id: integer): «Componente»Mostra?\n    local «um»? = acha(«passa u, »id)\n    if «um» ~= nil \
             then\n",
        ));
        let mut props = vec![format!("{u} = {u}", u = self.um)];
        for r in self.relacoes.iter().filter(|r| r.precisa_do_nome()) {
            let n = &r.campo.nome;
            props.push(format!("nome_de_{n} = nome_de_{n}"));
            s.push_str(&format!("        local nome_de_{n}: string? = nil\n"));
            let texto = |v: &str| match &r.rotulo {
                Some(c) => format!("{v}.{c}"),
                None => format!("\"nº \" .. {v}.id"),
            };
            if r.campo.opcional {
                s.push_str(&format!(
                    "        local {n}_dele? = {um}.{n}\n        if {n}_dele ~= nil then\n            nome_de_{n} = \
                     {t}\n        end\n",
                    um = self.um,
                    t = texto(&format!("{n}_dele"))
                ));
            } else {
                s.push_str(&format!("        nome_de_{n} = {}\n", texto(&format!("{}.{n}", self.um))));
            }
        }
        props.push("aviso = sessao.aviso()".to_string());
        s.push_str(&format!("        return {{{}}}\n    end\n    return nil\nend\n", props.join(", ")));

        s.push_str(&self.troca(
            "\nfunction edita(«u, »id: integer): «Componente»Edita?\n    local «um»? = acha(«passa u, »id)\n    if «um» ~= nil \
             then\n        return {",
        ));
        let mut props = vec![format!("{u} = {u}", u = self.um)];
        props.extend(self.passa_opcoes(true));
        s.push_str(&format!("{}}}\n    end\n    return nil\nend\n", props.join(", ")));

        s.push_str(&self.troca(
            "\nfunction atualiza(«u, »id: integer, d: DadosDe«Modelo»): web.Resposta?\n    local «um»? = acha(«passa u, \
             »id)\n    if «um» ~= nil then\n",
        ));
        if confere {
            s.push_str(&recusa("        "));
        }
        for c in self.do_formulario() {
            s.push_str(&format!("        {}.{c} = d.{c}\n", self.um, c = c.coluna()));
        }
        s.push_str(&self.troca(
            "        «um»:salvar()\n        sessao.avisa(\"Alterações gravadas.\")\n        return \
             web.redireciona(rota(\"«modulo».mostra\", «um».id))\n    end\n    return nil\nend\n",
        ));

        s.push_str(&self.troca(
            "\nfunction remove(«u, »id: integer): web.Resposta?\n    local «um»? = acha(«passa u, »id)\n    if «um» ~= nil \
             then\n        «um»:excluir()\n        sessao.avisa(\"Excluído.\")\n        return \
             web.redireciona(rota(\"«modulo».lista\"))\n    end\n    return nil\nend\n",
        ));
        s
    }

    fn lista_html(&self) -> String {
        let campos = self.da_lista();
        let mut s = self.troca(
            "<«Moldura» titulo=\"«Varios»\">\n<section class=\"recurso\">\n  <h1>«Varios»</h1>\n  {#se aviso ~= nil}<p \
             class=\"aviso\" role=\"status\">{aviso}</p>{/se}\n  <p><a class=\"botao\" \
             href={rota(\"«modulo».novo\")}>Novo</a></p>\n  {#se #«modulo» == 0}\n    <p>Nada por aqui ainda.</p>\n  {:senao}\n    \
             <table>\n      <thead><tr>",
        );
        let titulos: Vec<String> =
            campos.iter().map(|c| format!("<th scope=\"col\">{}</th>", titulo(&c.nome))).collect();
        // Sem coluna que caiba na lista, o número do registro leva a ele.
        s.push_str(if titulos.is_empty() { "<th scope=\"col\">Número</th>" } else { "" });
        s.push_str(&titulos.concat());
        s.push_str("</tr></thead>\n      <tbody>\n");
        s.push_str(&self.troca("        {#para «um» em «modulo»}\n          <tr>"));
        let link = |dentro: &str| self.troca(&format!("<td><a href={{rota(\"«modulo».mostra\", «um».id)}}>{dentro}</a></td>"));
        if campos.is_empty() {
            s.push_str(&link(&format!("{{{}.id}}", self.um)));
        }
        for (i, c) in campos.iter().enumerate() {
            let valor = match &c.tipo {
                Tipo::Booleano => format!("{{#se {}.{}}}Sim{{:senao}}Não{{/se}}", self.um, c.nome),
                Tipo::Relacao { .. } => {
                    format!("{{{}.{}.{}}}", self.um, c.nome, self.relacao(c).rotulo.as_deref().unwrap_or("id"))
                }
                _ => format!("{{{}.{}}}", self.um, c.nome),
            };
            if i > 0 {
                s.push_str(&format!("<td>{valor}</td>"));
            } else if c.opcional {
                // O link precisa de um texto, e o campo pode estar vazio.
                s.push_str(&link(&format!("{{#se {}.{} ~= nil}}{valor}{{:senao}}nº {{{}.id}}{{/se}}", self.um, c.nome, self.um)));
            } else {
                s.push_str(&link(&valor));
            }
        }
        s.push_str(&self.troca(
            "</tr>\n        {/para}\n      </tbody>\n    </table>\n    {#se paginas > 1}\n    <nav class=\"paginas\" \
             aria-label=\"Páginas\">\n      {#se pagina > 1}<a href={rota(\"«modulo».lista\") .. \"?pagina=\" .. (pagina - \
             1)}>Anterior</a>{/se}\n      <span>Página {pagina} de {paginas}</span>\n      {#se pagina < paginas}<a \
             href={rota(\"«modulo».lista\") .. \"?pagina=\" .. (pagina + 1)}>Próxima</a>{/se}\n    </nav>\n    {/se}\n  \
             {/se}\n</section>\n</«Moldura»>\n",
        ));
        s
    }

    fn mostra_html(&self) -> String {
        let mut s = self.troca(
            "<«Moldura» titulo=\"«Titulo»\">\n<section class=\"recurso\">\n  <p><a \
             href={rota(\"«modulo».lista\")}>«Varios»</a></p>\n  <h1>«Titulo»</h1>\n  {#se aviso ~= nil}<p class=\"aviso\" \
             role=\"status\">{aviso}</p>{/se}\n  <dl>\n",
        );
        for c in self.do_formulario() {
            let valor = match &c.tipo {
                Tipo::Booleano => format!("{{#se {}.{}}}Sim{{:senao}}Não{{/se}}", self.um, c.nome),
                Tipo::Relacao { .. } => match self.relacao(c) {
                    r if r.precisa_do_nome() => format!("{{nome_de_{}}}", c.nome),
                    r => format!("{{{}.{}.{}}}", self.um, c.nome, r.rotulo.as_deref().unwrap_or("id")),
                },
                _ => format!("{{{}.{}}}", self.um, c.nome),
            };
            let classe = if c.tipo == (Tipo::Texto { longo: true }) { " class=\"texto\"" } else { "" };
            s.push_str(&format!("    <dt>{}</dt><dd{classe}>{valor}</dd>\n", titulo(&c.nome)));
        }
        s.push_str(&self.troca(
            "  </dl>\n  <p><a class=\"botao\" href={rota(\"«modulo».edita\", «um».id)}>Editar</a></p>\n  <details>\n    \
             <summary>Excluir</summary>\n    <form acao={rota(\"«modulo».remove\", «um».id)}>\n      <p>Não há como \
             desfazer.</p>\n      {@erro id}\n      <button class=\"perigo\">Excluir de vez</button>\n    </form>\n  \
             </details>\n</section>\n</«Moldura»>\n",
        ));
        s
    }

    fn formulario_html(&self, edita: bool) -> String {
        let mut s = self.troca(if edita {
            "<«Moldura» titulo=\"Editar\">\n<section class=\"recurso\">\n  <p><a href={rota(\"«modulo».mostra\", \
             «um».id)}>Voltar</a></p>\n  <h1>Editar</h1>\n  <form acao={rota(\"«modulo».atualiza\", «um».id)}>\n"
        } else {
            "<«Moldura» titulo=\"Novo\">\n<section class=\"recurso\">\n  <p><a \
             href={rota(\"«modulo».lista\")}>«Varios»</a></p>\n  <h1>Novo</h1>\n  <form acao={rota(\"«modulo».cria\")}>\n"
        });
        for c in self.do_formulario() {
            s.push_str(&self.campo_html(c, edita));
        }
        s.push_str(&self.troca("    <button>Gravar</button>\n  </form>\n</section>\n</«Moldura»>\n"));
        s
    }

    fn campo_html(&self, c: &Campo, edita: bool) -> String {
        let nome = c.coluna();
        let rotulo = format!("{}{}", titulo(&c.nome), if c.opcional { " (opcional)" } else { "" });
        let valor = if edita { format!(" value={{{}.{nome}}}", self.um) } else { String::new() };
        let campo = match &c.tipo {
            Tipo::Booleano => {
                let marcado = if edita { format!(" checked={{{}.{nome}}}", self.um) } else { String::new() };
                return format!(
                    "    <label class=\"caixa\"><input name=\"{nome}\" type=\"checkbox\" value=\"true\"{marcado}> \
                     {rotulo}</label>\n"
                );
            }
            Tipo::Texto { longo: true } => {
                let dentro = if edita { format!("{{{}.{nome}}}", self.um) } else { String::new() };
                format!("<textarea id=\"{nome}\" name=\"{nome}\" rows=\"4\">{dentro}</textarea>")
            }
            Tipo::Relacao { .. } => format!(
                "<select id=\"{nome}\" name=\"{nome}\"><option value=\"\">{}</option>{{#para o em opcoes_de_{}}}<option \
                 value={{o.id}} selected={{o.escolhida}}>{{o.texto}}</option>{{/para}}</select>",
                if c.opcional { "—" } else { "Escolha" },
                c.nome
            ),
            Tipo::DataHora => format!(
                "<input id=\"{nome}\" name=\"{nome}\" placeholder=\"2026-12-31T23:59:59Z\"{valor}>\n    <small>Em UTC, como \
                 2026-12-31T23:59:59Z.</small>"
            ),
            _ => format!("<input id=\"{nome}\" name=\"{nome}\"{valor}>"),
        };
        format!("    <label for=\"{nome}\">{rotulo}</label>\n    {campo}\n")
    }
}

impl Relacao {
    /// O detalhe recebe o nome já pronto: o da relação opcional, que pode
    /// faltar, e o da que só tem número.
    fn precisa_do_nome(&self) -> bool {
        self.campo.opcional || self.rotulo.is_none()
    }
}

// ---- Os testes que o recurso escreve --------------------------------------

/// Os registros de exemplo dos testes, pelos modelos do projeto.
struct Exemplos<'a> {
    inventario: &'a Inventario,
    /// Os módulos que os exemplos usam, para os `import`.
    modulos: std::collections::BTreeSet<String>,
}

impl Exemplos<'_> {
    /// `categorias.Categoria.criar({dono_id = u.id, nome = nome})`. O texto
    /// dos campos é a variável `nome` do teste, com três letras, e a pessoa é
    /// a `u`.
    fn modelo(&mut self, m: &admin::Modelo, nivel: u32) -> Result<String, String> {
        let mut campos = Vec::new();
        for c in m.campos.iter().filter(|c| !c.automatico && c.padrao.is_none()) {
            let valor = if c.opcional { "nil".to_string() } else { self.campo(c, nivel)? };
            campos.push(format!("{} = {valor}", c.nome));
        }
        self.modulos.insert(m.nome.0.clone());
        Ok(format!("{}.{}.criar({{{}}})", m.nome.0, m.nome.1, campos.join(", ")))
    }

    /// O literal Titan de um campo obrigatório.
    fn campo(&mut self, c: &admin::Campo, nivel: u32) -> Result<String, String> {
        let nao_sei = || format!("não sei inventar um valor para '{}'", c.nome);
        let minimo = c.regras.iter().find_map(|r| match r {
            Regra::Minimo { valor, .. } => Some(valor),
            _ => None,
        });
        if let Some(valores) = c.regras.iter().find_map(|r| match r {
            Regra::UmDe { valores, .. } => Some(valores),
            _ => None,
        }) {
            return match valores.first() {
                Some(Literal::String(s)) => Ok(aspas(s)),
                Some(Literal::Integer(n)) => Ok(n.to_string()),
                _ => Err(nao_sei()),
            };
        }
        Ok(match (&c.tipo, minimo) {
            (admin::Tipo::Inteiro | admin::Tipo::Decimal, Some(Literal::Integer(n))) => n.to_string(),
            (admin::Tipo::Decimal, Some(Literal::Float(f))) => f.to_string(),
            (admin::Tipo::Float, Some(Literal::Float(f))) => format!("{f:?}"),
            (admin::Tipo::Float, Some(Literal::Integer(n))) => format!("{n}.0"),
            (admin::Tipo::Inteiro | admin::Tipo::Decimal, _) => "1".to_string(),
            (admin::Tipo::Float, _) => "1.0".to_string(),
            (admin::Tipo::Booleano, _) => "false".to_string(),
            (admin::Tipo::Data, _) => aspas("2026-01-31"),
            (admin::Tipo::DataHora, _) => aspas("2026-01-31T12:00:00Z"),
            (admin::Tipo::Texto { .. }, _) => {
                let (mut min, mut max) = (0, i64::MAX);
                for r in &c.regras {
                    match r {
                        Regra::Tamanho { min: a, max: b, .. } => (min, max) = (*a, *b),
                        Regra::Formato { formato: Formato::Email, .. } => {
                            return Ok("nome .. \"@exemplo.com\"".to_string());
                        }
                        Regra::Formato { .. } => return Err(nao_sei()),
                        _ => {}
                    }
                }
                match (min, max) {
                    (..=3, 3..) => "nome".to_string(),
                    (4..=60, _) => format!("nome .. \"{}\"", "x".repeat((min - 3) as usize)),
                    _ => return Err(nao_sei()),
                }
            }
            (admin::Tipo::Enum { tipo: (modulo, _), variantes }, _) => {
                self.modulos.insert(modulo.clone());
                format!("{modulo}.{}", variantes.first().ok_or_else(nao_sei)?)
            }
            (admin::Tipo::Relacao { alvo }, _) => {
                if c.relacao == DONO && self.inventario.usuario.as_ref() == Some(alvo) {
                    return Ok("u.id".to_string());
                }
                let modelo = self.inventario.modelo(&alvo.0, &alvo.1).ok_or_else(nao_sei)?;
                if nivel == 0 {
                    return Err(nao_sei());
                }
                format!("{}.id", self.modelo(modelo, nivel - 1)?)
            }
        })
    }
}

impl Recurso {
    /// O valor de um campo no formulário do teste, em texto.
    fn enviado(c: &Campo, outro: bool) -> String {
        match &c.tipo {
            Tipo::Texto { .. } => if outro { "Outro texto" } else { "Um exemplo" }.to_string(),
            Tipo::Inteiro => if outro { "2" } else { "1" }.to_string(),
            Tipo::Float => if outro { "2.5" } else { "1.5" }.to_string(),
            Tipo::Decimal { casas, .. } => {
                let n = if outro { 2 } else { 1 };
                if *casas == 0 { n.to_string() } else { format!("{n}.5{}", "0".repeat(*casas as usize - 1)) }
            }
            Tipo::Booleano => "true".to_string(),
            Tipo::Data => if outro { "2026-02-28" } else { "2026-01-31" }.to_string(),
            Tipo::DataHora => if outro { "2026-02-28T12:00:00Z" } else { "2026-01-31T12:00:00Z" }.to_string(),
            Tipo::Relacao { .. } => String::new(),
        }
    }

    /// O literal Titan do que [`Recurso::enviado`] manda.
    fn gravado(c: &Campo, outro: bool) -> String {
        let v = Self::enviado(c, outro);
        match c.tipo {
            Tipo::Inteiro | Tipo::Float | Tipo::Decimal { .. } => v,
            _ => aspas(&v),
        }
    }

    /// `testes/<modulo>.titan`, ou por que não deu para escrevê-lo.
    fn testes(&self, inventario: &Inventario) -> Result<String, String> {
        let m = &self.modulo;
        let mut exemplos = Exemplos { inventario, modulos: modulos_das_relacoes(&self.campos).into_iter().collect() };
        exemplos.modulos.insert(m.clone());
        let mut s = String::new();

        // Quem entra, e o navegador de cada pessoa.
        let (navegador, u) = match &self.dono {
            Some(dono) => {
                let (modulo, nome) = dono.split_once('.').unwrap_or_default();
                let modelo = inventario.modelo(modulo, nome).ok_or("não achei o modelo do usuário")?;
                let cria = exemplos.modelo(modelo, 3)?;
                let versao = if modelo.campos.iter().any(|c| c.nome == "versao_da_sessao") { "u.versao_da_sessao" } else { "1" };
                s.push_str(&format!(
                    "\n-- Uma pessoa, com um nome de três letras.\nlocal function pessoa(nome: string): {dono}\n    return \
                     {cria}\nend\n\nlocal function navegador_de(u: {dono}): teste.Navegador\n    local n = teste.navegador()\n    \
                     n:entra(u.id, {versao})\n    return n\nend\n"
                ));
                ("navegador_de(u)", true)
            }
            None => ("teste.navegador()", false),
        };
        for r in &self.relacoes {
            let (modulo, nome) = r.tipo.split_once('.').unwrap_or_default();
            let modelo = inventario.modelo(modulo, nome).ok_or("não achei o modelo da relação")?;
            let cria = exemplos.modelo(modelo, 3)?;
            s.push_str(&format!(
                "\nlocal function {n}_de_exemplo({p}nome: string): {tipo}\n    return {cria}\nend\n",
                n = r.campo.nome,
                p = if r.do_dono { self.troca("«u, »") } else { String::new() },
                tipo = r.tipo
            ));
        }

        // O formulário preenchido.
        let campos: Vec<String> = self
            .do_formulario()
            .map(|c| {
                let valor = match &c.tipo {
                    Tipo::Relacao { .. } => {
                        // Um nome para cada uma: o do outro lado pode ser `unico`.
                        let i = self.relacoes.iter().position(|r| r.campo == *c).unwrap_or_default();
                        let nome = ["Ana", "Eva", "Lia", "Rui", "Leo"].get(i).map_or(format!("R{i:02}"), |n| n.to_string());
                        let u = if self.relacao(c).do_dono { "u, " } else { "" };
                        format!("{}_de_exemplo({u}\"{nome}\").id .. \"\"", c.nome)
                    }
                    _ => aspas(&Self::enviado(c, false)),
                };
                format!("[\"{}\"] = {valor}", c.coluna())
            })
            .collect();
        s.push_str(&self.troca("\nlocal function preenchido(«u»): {string: string}\n    return {\n        "));
        s.push_str(&campos.join(",\n        "));
        s.push_str("\n    }\nend\n");
        let ana = if u { "    local u = pessoa(\"Ana\")\n" } else { "" };
        let preenchido = if u { "preenchido(u)" } else { "preenchido()" };
        let tipo = format!("{m}.{}", self.modelo);

        s.push_str(&format!(
            "\nfunction teste_cria_e_mostra()\n{ana}    local n = {navegador}\n    teste.igual(n:abre(\"/{m}/novo\").status, \
             200)\n    local r = n:envia(\"/{m}\", {preenchido})\n    teste.igual(r.destino, \"/{m}/1\")\n    teste.igual({tipo}.contar(), \
             1)\n    r = n:abre(\"/{m}/1\")\n    teste.igual(r.status, 200)\n    teste.contem(r.corpo, \"Gravado.\")\n"
        ));
        if let Some(c) = self.do_formulario().find(|c| matches!(c.tipo, Tipo::Texto { .. })) {
            s.push_str(&format!("    teste.contem(r.corpo, \"{}\")\n", Self::enviado(c, false)));
        }
        s.push_str(&format!("    teste.igual(n:abre(\"/{m}\").status, 200)\nend\n"));

        // Um campo que não pode faltar.
        if let Some(c) = self.do_formulario().find(|c| !c.opcional && c.tipo != Tipo::Booleano) {
            s.push_str(&format!(
                "\nfunction teste_recusa_o_que_falta()\n{ana}    local n = {navegador}\n    local campos = {preenchido}\n    \
                 campos[\"{c}\"] = \"\"\n    local r = n:envia(\"/{m}\", campos)\n    teste.igual(r.status, 422)\n    \
                 teste.confere(r.erros[\"{c}\"] ~= \"\")\n    teste.igual({tipo}.contar(), 0)\nend\n",
                c = c.coluna()
            ));
        }

        s.push_str(&format!(
            "\nfunction teste_edita_e_exclui()\n{ana}    local n = {navegador}\n    local campos = {preenchido}\n    \
             n:envia(\"/{m}\", campos)\n    teste.igual(n:abre(\"/{m}/1/editar\").status, 200)\n"
        ));
        // O que muda na edição e se confere no banco.
        let muda = self
            .do_formulario()
            .find(|c| !matches!(c.tipo, Tipo::Relacao { .. } | Tipo::Booleano | Tipo::Float | Tipo::DataHora));
        if let Some(c) = muda {
            s.push_str(&format!("    campos[\"{}\"] = \"{}\"\n", c.nome, Self::enviado(c, true)));
        }
        s.push_str(&format!(
            "    local r = n:envia_por(\"PUT\", \"/{m}/1\", campos)\n    teste.igual(r.destino, \"/{m}/1\")\n"
        ));
        if let Some(c) = muda {
            s.push_str(&format!("    teste.igual({tipo}.onde({} == {}).contar(), 1)\n", c.nome, Self::gravado(c, true)));
        }
        s.push_str(&format!(
            "\n    r = n:envia_por(\"DELETE\", \"/{m}/1\", {{}})\n    teste.igual(r.destino, \"/{m}\")\n    \
             teste.igual({tipo}.contar(), 0)\n    teste.igual(n:abre(\"/{m}/1\").status, 404)\nend\n"
        ));

        let cabeca = format!(
            "-- Os testes de /{m} (titan gerar recurso): `titan testar {m}`. São do programa,\n-- como o módulo: mudou uma \
             regra, mude o teste dela.\n{}import teste\n",
            importa(&exemplos.modulos.into_iter().collect::<Vec<_>>(), "")
        );
        if !u {
            return Ok(cabeca + &s);
        }
        s.push_str(&format!(
            "\nfunction teste_quem_nao_entrou_nao_ve_nada()\n    local r = teste.navegador():abre(\"/{m}\")\n    \
             teste.confere(r.status == 303 or r.status == 401, \"a página abriu sem entrar\")\nend\n\n-- O registro da Ana não \
             existe para a Bia: nem para ver, nem para mudar.\nfunction teste_o_de_outra_pessoa_e_404()\n    local u = \
             pessoa(\"Ana\")\n    navegador_de(u):envia(\"/{m}\", preenchido(u))\n    \
             teste.igual({tipo}.contar(), 1)\n    local bia = pessoa(\"Bia\")\n    local n = navegador_de(bia)\n    teste.igual(n:abre(\"/{m}/1\").status, \
             404)\n    teste.igual(n:abre(\"/{m}/1/editar\").status, 404)\n    teste.igual(n:envia_por(\"PUT\", \"/{m}/1\", \
             preenchido(bia)).status, 404)\n    teste.igual(n:envia_por(\"DELETE\", \"/{m}/1\", {{}}).status, 404)\n    \
             teste.igual({tipo}.onde(dono_id == u.id).contar(), 1)\n    teste.contem(n:abre(\"/{m}\").corpo, \"Nada por aqui \
             ainda.\")\nend\n"
        ));
        for r in self.relacoes.iter().filter(|r| r.do_dono) {
            let (n, coluna) = (&r.campo.nome, r.campo.coluna());
            s.push_str(&format!(
                "\n-- O número de `{n}` de outra pessoa, posto à mão no formulário, não passa.\nfunction \
                 teste_{n}_de_outra_pessoa_nao_vale()\n    local u = pessoa(\"Ana\")\n    local campos = preenchido(u)\n    \
                 campos[\"{coluna}\"] = {n}_de_exemplo(pessoa(\"Bia\"), \"Bia\").id .. \"\"\n    local r = \
                 navegador_de(u):envia(\"/{m}\", campos)\n    teste.igual(r.erros[\"{coluna}\"], \"escolha uma das opções\")\n    \
                 teste.igual({tipo}.contar(), 0)\nend\n"
            ));
        }
        Ok(cabeca + &s)
    }
}
