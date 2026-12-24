//! T188: `titan testar`, com um projeto de verdade: os testes que passam, os
//! que falham de cada jeito, o filtro, o isolamento e as recusas do
//! compilador.

use std::path::{Path, PathBuf};
use std::process::Command;

const GASTOS: &str = r#"import json

record Gasto
    descricao: string  tamanho 1..100
    valor: decimal     minimo 0
    nota: string?
end

enum Situacao
    Aberto
    Pago(data)
end

local contador: integer = 0

function total(gastos: {Gasto}): decimal
    local soma: decimal = 0
    for i = 1, #gastos do
        soma = soma + gastos[i].valor
    end
    return soma
end

function proximo(): integer
    contador = contador + 1
    return contador
end

function primeiro(gastos: {Gasto}): Gasto?
    if #gastos > 0 then
        return gastos[1]
    end
    return nil
end

function divide(a: integer, b: integer): integer
    return a // b
end

function para_sempre()
    while true do
        contador = 1
    end
end

function le(texto: string): Gasto
    return json.decodifica(texto) as Gasto
end
"#;

const APOIO: &str = r#"import gastos
import teste

function cafe(): gastos.Gasto
    return {descricao = "Café", valor = 8.50, nota = nil}
end

function confere_total(gs: {gastos.Gasto}, esperado: decimal)
    teste.igual(gastos.total(gs), esperado)
end
"#;

/// Os que passam, no arquivo com o nome do módulo que testam.
const BONS: &str = r#"import gastos
import apoio
import teste

function teste_total()
    teste.igual(gastos.total({}), 0)
    teste.igual(gastos.total({apoio.cafe(), apoio.cafe()}), 17)
    apoio.confere_total({apoio.cafe()}, 8.5)
end

function teste_o_estado_comeca_do_zero()
    teste.igual(gastos.proximo(), 1)
    teste.igual(gastos.proximo(), 2)
end

function teste_e_outra_vez_do_zero()
    teste.igual(gastos.proximo(), 1)
end

function teste_tipos()
    local c = apoio.cafe()
    teste.igual(c, {descricao = "Café", valor = 8.5, nota = nil})
    teste.igual(c.nota, nil)
    teste.igual(c.descricao, "Café")
    teste.igual({1, 2}, {1, 2})
    teste.igual(gastos.primeiro({c}), c)
    teste.igual(1.5, 1.5)
    teste.igual(c.valor > 1, true)
    teste.igual(gastos.Pago("2026-12-22"), gastos.Pago("2026-12-22"))
    teste.confere(c.valor > 1)
    teste.confere(not (c.valor > 100), "caro demais")
    teste.contem(c.descricao .. " preto", "fé p")
    teste.igual(c:validar(), {})
end
"#;

const RUINS: &str = r#"import gastos
import apoio
import teste

function teste_no_record()
    local c = apoio.cafe()
    print("antes da conferência")
    teste.igual({c, c}, {c, {descricao = "Café", valor = 9, nota = nil}})
end

function teste_na_condicao()
    teste.confere(1 > 2, "a conta não fecha")
end

function teste_no_texto()
    teste.contem("uma página", "outra")
end

function teste_aborta()
    teste.igual(gastos.divide(1, 0), 0)
end

function teste_da_erro()
    teste.igual(gastos.le("{}").descricao, "")
end

function teste_nao_termina()
    gastos.para_sempre()
end

function teste_chega_aonde_nao_devia()
    teste.falha("não devia passar por aqui")
end
"#;

fn projeto(rotulo: &str, testes: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("titan-testar-{rotulo}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("src");
    std::fs::create_dir_all(dir.join("testes")).expect("testes");
    let escreve = |caminho: &str, conteudo: &str| std::fs::write(dir.join(caminho), conteudo).expect("escreve");
    escreve(
        "titan.toml",
        "[pacote]\nnome = \"contas\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ngastos = \"src/gastos.titan\"\n",
    );
    escreve("src/app.titan", "import gastos\n\nfunction main(args: {string}): integer\n    print(\"total: \" .. gastos.total({}))\n    return 0\nend\n");
    escreve("src/gastos.titan", GASTOS);
    for (nome, conteudo) in testes {
        escreve(&format!("testes/{nome}.titan"), conteudo);
    }
    dir
}

/// `(passou, stdout, stderr)`.
fn testar(dir: &Path, filtros: &[&str]) -> (bool, String, String) {
    let saida = Command::new(env!("CARGO_BIN_EXE_titan"))
        .arg("testar")
        .args(filtros)
        .current_dir(dir)
        .env("TITAN_TARGET_DIR", Path::new(env!("CARGO_TARGET_TMPDIR")).join("titan-alvo"))
        .env("TITAN_TESTE_LIMITE", "2")
        .output()
        .expect("roda o titan testar");
    let texto = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (saida.status.success(), texto(&saida.stdout), texto(&saida.stderr))
}

#[test]
fn os_testes_do_programa_rodam_isolados_e_dizem_onde_falharam() {
    let dir = projeto("roda", &[("gastos", BONS), ("ruins", RUINS), ("apoio", APOIO)]);

    // Só os que passam, pelo filtro. O nome visível é o módulo e o teste.
    let (passou, saida, erro) = testar(&dir, &["gastos."]);
    assert!(passou, "{saida}\n{erro}");
    for nome in ["gastos.total", "gastos.o_estado_comeca_do_zero", "gastos.e_outra_vez_do_zero", "gastos.tipos"] {
        assert!(saida.contains(&format!("ok      {nome} (")), "{nome}: {saida}");
    }
    assert!(saida.contains("4 testes passaram em ") && !saida.contains("ruins."), "{saida}");
    // O executável dos testes fica no build, e não na raiz do projeto.
    assert!(!dir.join("contas-testes").exists() && dir.join("build/contas-testes/contas-testes").is_file());

    // Todos: os que falham dizem o arquivo, a linha, o fonte dela e o quê.
    let (passou, saida, _) = testar(&dir, &[]);
    assert!(!passou, "{saida}");
    assert!(saida.contains("\n7 de 11 falharam em "), "{saida}");
    let espera = [
        "---- ruins.no_record (testes/ruins.titan:5)\ntestes/ruins.titan:8\n    teste.igual({c, c}, {c,",
        "diferença: [2].valor: obtido \"8.50\", esperado \"9\"\nsaída do teste:\n    antes da conferência\n",
        "testes/ruins.titan:12\n    teste.confere(1 > 2, \"a conta não fecha\")\na conta não fecha\n",
        "testes/ruins.titan:16\n    teste.contem(\"uma página\", \"outra\")\nnão achei:  \"outra\"\nno texto:   \"uma página\"\n",
        "---- ruins.aborta (testes/ruins.titan:19)\ndivisão inteira por zero\n",
        "---- ruins.da_erro (testes/ruins.titan:23)\no teste parou com o erro: json.decodifica: no campo 'descricao'",
        "---- ruins.nao_termina (testes/ruins.titan:27)\npassou de 2 s e foi parado",
        "não devia passar por aqui",
    ];
    for parte in espera {
        assert!(saida.contains(parte), "falta {parte:?} em:\n{saida}");
    }

    // Um nome que não existe não é sucesso.
    let (passou, _, erro) = testar(&dir, &["nenhum_assim"]);
    assert!(!passou && erro.contains("nenhum teste com esse nome") && erro.contains("  gastos.total\n"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T189: um programa sem `rotas` também tem banco nos testes, e o servidor
/// sobe com o que a configuração dele exige (o provedor de login).
#[test]
fn o_banco_de_cada_teste_e_a_configuracao_do_programa() {
    let banco = projeto("banco", &[]);
    let escreve = |dir: &Path, caminho: &str, conteudo: &str| {
        let caminho = dir.join(caminho);
        std::fs::create_dir_all(caminho.parent().expect("pasta")).expect("cria");
        std::fs::write(caminho, conteudo).expect("escreve");
    };
    escreve(
        &banco,
        "src/gastos.titan",
        "modelo Gasto\n    descricao: string  tamanho 1..100, unico\n    valor: decimal     minimo 0\nend\n\n\
         function total(): decimal\n    local soma: decimal = 0\n    for g in Gasto.todos() do\n        \
         soma = soma + g.valor\n    end\n    return soma\nend\n",
    );
    escreve(
        &banco,
        "src/app.titan",
        "import gastos\n\nfunction main(args: {string}): integer\n    print(\"total: \" .. gastos.total())\n    return 0\nend\n",
    );
    escreve(
        &banco,
        "testes/gastos.titan",
        "import gastos\nimport teste\n\nfunction teste_total()\n    teste.igual(gastos.total(), 0)\n    \
         gastos.Gasto.criar({descricao = \"Café\", valor = 8.50})\n    teste.igual(gastos.total(), 8.5)\nend\n\n\
         function teste_de_novo_do_zero()\n    gastos.Gasto.criar({descricao = \"Café\", valor = 1})\n    \
         teste.igual(gastos.Gasto.contar(), 1)\nend\n\n\
         function teste_pagina()\n    teste.navegador():abre(\"/\")\nend\n",
    );
    // Sem a migração, o aviso diz o que falta.
    let (passou, _, erro) = testar(&banco, &["gastos.total"]);
    assert!(!passou && erro.contains("titan migracao criar"), "{erro}");
    let criou = Command::new(env!("CARGO_BIN_EXE_titan")).args(["migracao", "criar"]).current_dir(&banco).output().expect("migracao");
    assert!(criou.status.success(), "{}", String::from_utf8_lossy(&criou.stderr));
    let (passou, saida, erro) = testar(&banco, &[]);
    assert!(!passou && saida.contains("\n1 de 3 falhou em "), "{saida}\n{erro}");
    assert!(saida.contains("ok      gastos.total (") && saida.contains("ok      gastos.de_novo_do_zero ("), "{saida}");
    assert!(saida.contains("teste.navegador: o programa não tem `rotas`, e não há página para abrir."), "{saida}");
    let _ = std::fs::remove_dir_all(&banco);

    let login = projeto("login", &[]);
    escreve(
        &login,
        "titan.toml",
        "[pacote]\nnome = \"login\"\nprincipal = \"src/app.titan\"\n\n[modulos]\ngastos = \"src/gastos.titan\"\n\n\
         [web.oidc.empresa]\nescopos = \"openid email\"\n",
    );
    escreve(
        &login,
        "src/gastos.titan",
        "import web\nimport oidc\nimport sessao\n\nlocal visitas: integer = 0\n\n\
         function entrar(): web.Resposta\n    return oidc.inicia(\"empresa\", \"/quem\")\nend\n\n\
         function visita(): string\n    visitas = visitas + 1\n    return \"visita \" .. visitas\nend\n\n\
         record Quem\n    nome: string  tamanho 1..20\nend\n\n\
         function lembra(q: Quem): web.Resposta\n    sessao.define(\"nome\", q.nome)\n    return web.redireciona(\"/quem\")\nend\n\n\
         function quem(req: web.Requisicao): string\n    local n? = sessao.le(\"nome\")\n    if n ~= nil then\n        \
         return n .. \" \" .. req:ip()\n    end\n    return \"ninguém\"\nend\n",
    );
    escreve(
        &login,
        "src/app.titan",
        "import gastos\n\nrotas web\n    get \"/entrar\" -> gastos.entrar\n    get \"/visita\" -> gastos.visita\n    \
         get \"/quem\" -> gastos.quem\n    put \"/nome\" -> gastos.lembra\nend\n",
    );
    escreve(
        &login,
        "testes/site.titan",
        "import teste\n\nfunction teste_o_estado_passa_de_um_pedido_ao_outro()\n    local n = teste.navegador()\n    \
         teste.contem(n:abre(\"/visita\").corpo, \"visita 1\")\n    teste.contem(n:abre(\"/visita\").corpo, \"visita 2\")\nend\n\n\
         function teste_cada_navegador_tem_a_sua_sessao()\n    local n = teste.navegador()\n    \
         local r = n:envia_por(\"PUT\", \"/nome\", {[\"nome\"] = \"Zé & Cia\"})\n    teste.igual(r.destino, \"/quem\")\n    \
         teste.contem(n:abre(\"/quem\").corpo, \"Zé & Cia 127.0.0.1\")\n    \
         teste.contem(teste.navegador():abre(\"/quem\").corpo, \"ninguém\")\nend\n\n\
         function teste_recusado()\n    local r = teste.navegador():envia_por(\"PUT\", \"/nome\", {})\n    \
         teste.igual(r.destino, \"/quem\")\nend\n",
    );
    let (_, saida, erro) = testar(&login, &[]);
    assert!(saida.contains("\n1 de 3 falhou em "), "{saida}\n{erro}");
    // A falha mostra a resposta que a causou.
    assert!(
        saida.contains("esperado: \"/quem\"\na última resposta: 422 de PUT /nome\n    {\"erros\":{\"nome\":\"obrigatório\"}}\n"),
        "{saida}"
    );
    let _ = std::fs::remove_dir_all(&login);
}

#[test]
fn o_que_nao_serve_de_teste_e_recusado_na_compilacao() {
    let casos = [
        (
            "import teste\nfunction teste_a(x: integer)\nend\n",
            "em 'testes/erro.titan': um teste não recebe nem devolve nada: `function teste_a()`",
        ),
        (
            "import teste\nlocal function teste_b()\nend\n",
            "em 'testes/erro.titan': o teste 'teste_b' não pode ser `local`",
        ),
        (
            "import teste\nfunction teste_c()\n    teste.igual(1, \"a\")\nend\n",
            "(linha 3, coluna 20): em 'testes/erro.titan': teste.igual compara dois valores do mesmo tipo: o obtido é \
             integer, e o esperado, string.",
        ),
        (
            "import teste\nfunction teste_d()\n    teste.confere(\"a\")\nend\n",
            "teste.confere espera uma condição boolean, e recebeu string.",
        ),
        ("import teste\nfunction teste_e()\n    teste.igual(1)\nend\n", "'teste.igual' espera 2 argumentos"),
        (
            "import nada\nfunction teste_f()\nend\n",
            "em 'testes/erro.titan' (linha 1, coluna 1): o módulo 'nada' não existe",
        ),
    ];
    let dir = projeto("recusa", &[]);
    for (fonte, esperado) in casos {
        std::fs::write(dir.join("testes/erro.titan"), fonte).expect("escreve");
        let (passou, _, erro) = testar(&dir, &[]);
        assert!(!passou && erro.contains(esperado), "esperava {esperado:?} em: {erro}");
    }
    std::fs::remove_file(dir.join("testes/erro.titan")).expect("apaga");

    // Sem teste nenhum, o comando diz como começar.
    let (passou, _, erro) = testar(&dir, &[]);
    assert!(!passou && erro.contains("o projeto não tem testes"), "{erro}");

    // O nome do arquivo é o do módulo.
    std::fs::write(dir.join("testes/com-traco.titan"), "import teste\n").expect("escreve");
    let (_, _, erro) = testar(&dir, &[]);
    assert!(erro.contains("com-traco.titan': o nome do arquivo é o do módulo"), "{erro}");
    std::fs::remove_file(dir.join("testes/com-traco.titan")).expect("apaga");

    // A capability é só dos testes.
    std::fs::write(dir.join("src/gastos.titan"), format!("import teste\n{GASTOS}")).expect("escreve");
    let (_, _, erro) = testar(&dir, &[]);
    assert!(erro.contains("em 'gastos': a capability 'teste' é dos testes"), "{erro}");
    let _ = std::fs::remove_dir_all(&dir);
}
