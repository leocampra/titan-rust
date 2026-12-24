//! Testes do alvo JS: o programa é tipado pelo pipeline de sempre, o módulo
//! ES gerado roda no `node` com o runtime `titan-cliente` ao lado, e a saída
//! é conferida. Sem `node` no PATH os testes de execução avisam e passam.

use super::*;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tipa(fonte: &str) -> TypedProgram {
    let tokens = crate::lexer::lex(fonte).unwrap_or_else(|e| panic!("erro léxico: {e}"));
    let programa = crate::parser::parse(&tokens).unwrap_or_else(|e| panic!("erro sintático: {e}"));
    crate::checker::check(&programa)
        .unwrap_or_else(|errs| {
            panic!(
                "erro de tipo: {}",
                errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; ")
            )
        })
        .program
}

fn js(fonte: &str) -> String {
    gerar_unico(
        &tipa(fonte),
        &OpcoesJs {
            runtime: "./titan",
            principal: true,
            plataforma: Plataforma::Node,
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

struct Execucao {
    stdout: String,
    stderr: String,
    codigo: i32,
}

/// Gera, grava num diretório temporário com o runtime e roda no `node`.
fn roda(fonte: &str) -> Option<Execucao> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let modulo = js(fonte);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "titanc-js-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(dir.join("titan")).expect("cria o diretório");
    for (nome, texto) in titan_cliente::ARQUIVOS {
        std::fs::write(dir.join("titan").join(nome), texto).expect("grava o runtime");
    }
    std::fs::write(dir.join("package.json"), "{\"type\": \"module\"}").expect("package.json");
    std::fs::write(dir.join("main.js"), &modulo).expect("grava o módulo");
    let saida = match Command::new("node").arg("main.js").current_dir(&dir).output() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("aviso: `node` não encontrado ({e}); teste de execução JS pulado.");
            let _ = std::fs::remove_dir_all(&dir);
            return None;
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    Some(Execucao {
        stdout: String::from_utf8_lossy(&saida.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&saida.stderr).into_owned(),
        codigo: saida.status.code().unwrap_or(-1),
    })
}

/// Roda e confere stdout e código de saída 0.
fn confere(fonte: &str, esperado: &str) {
    let Some(e) = roda(fonte) else { return };
    assert_eq!(e.stderr, "", "stderr inesperado; JS gerado:\n{}", js(fonte));
    assert_eq!(e.stdout, esperado, "JS gerado:\n{}", js(fonte));
    assert_eq!(e.codigo, 0);
}

fn main_com(corpo: &str) -> String {
    format!("function main(args: {{string}}): integer\n{corpo}\n    return 0\nend\n")
}

// ---- T121: núcleo ---------------------------------------------------------

#[test]
fn t121_hello_e_codigo_de_saida() {
    confere(
        "function main(args: {string}): integer\n    print(\"Olá, mundo!\")\n    return 0\nend",
        "Olá, mundo!\n",
    );
    let Some(e) = roda("function main(args: {string}): integer\n    return 3\nend") else {
        return;
    };
    assert_eq!(e.codigo, 3);
}

#[test]
fn t121_funcoes_recursao_e_controle_de_fluxo() {
    let fonte = concat!(
        "function fatorial(n: integer): integer\n",
        "    if n <= 1 then\n        return 1\n    end\n",
        "    return n * fatorial(n - 1)\nend\n",
        "function classifica(n: integer): string\n",
        "    if n < 0 then\n        return \"negativo\"\n",
        "    elseif n == 0 then\n        return \"zero\"\n",
        "    else\n        return \"positivo\"\n    end\nend\n",
        "function main(args: {string}): integer\n",
        "    print(\"fat \" .. fatorial(10))\n",
        "    print(classifica(-2) .. \" \" .. classifica(0) .. \" \" .. classifica(7))\n",
        "    local i = 0\n    local soma = 0\n",
        "    while i < 10 do\n        i = i + 1\n",
        "        if i % 2 == 0 then\n            continue\n        end\n",
        "        if i > 7 then\n            break\n        end\n",
        "        soma = soma + i\n    end\n",
        "    print(\"while \" .. soma)\n",
        "    local n = 0\n",
        "    repeat\n        local dobro = n * 2\n        n = n + 1\n    until dobro >= 6\n",
        "    print(\"repeat \" .. n)\n",
        "    local s = \"\"\n",
        "    for k = 10, 1, -3 do\n        s = s .. k .. \",\"\n    end\n",
        "    for k = 1, 5 do\n        if k == 3 then\n            continue\n        end\n        s = s .. k\n    end\n",
        "    print(\"for \" .. s)\n",
        "    local f = 0.0\n    for x = 0.5, 2.0, 0.5 do\n        f = f + x\n    end\n",
        "    print(\"for float \" .. f)\n",
        "    return 0\nend",
    );
    confere(
        fonte,
        "fat 3628800\nnegativo zero positivo\nwhile 16\nrepeat 4\nfor 10,7,4,1,1245\nfor float 5\n",
    );
}

#[test]
fn t121_operadores_com_a_semantica_do_rust() {
    // A saída esperada foi conferida contra o binário Rust do mesmo programa.
    let fonte = main_com(concat!(
        "    print((7 // 2) .. \" \" .. (-7 // 2) .. \" \" .. (7 // -2) .. \" \" .. (-7 // -2))\n",
        "    print((7 / 2) .. \" \" .. (-7 / 2) .. \" \" .. (-7 % 2) .. \" \" .. (7 % -2))\n",
        "    print((7.0 / 2) .. \" \" .. (7.5 // 2.0) .. \" \" .. (2 ^ 10) .. \" \" .. (-7.5 % 2.0))\n",
        "    print((1 << 10) .. \" \" .. (1024 >> 3) .. \" \" .. (-1 >> 60) .. \" \" .. (6 & 3) .. \" \" .. (6 | 3) .. \" \" .. (6 ~ 3) .. \" \" .. (~0))\n",
        "    print((0.1 + 0.2) .. \" \" .. (1.0 / 3.0) .. \" \" .. 1e21 .. \" \" .. (-0.0) .. \" \" .. 2.5)\n",
        "    print(#\"ação\" .. \" \" .. tostr(\"b\" < \"a\") .. \" \" .. tostr(\"abc\" <= \"abd\"))\n",
        "    local a = true\n    local b = false\n",
        "    if a and not b or false then\n        print(\"lógica\")\n    end\n",
        "    print(\"igual \" .. tostr(3 == 3.0) .. \" \" .. tostr(\"x\" ~= \"y\") .. \" \" .. tostr(2 >= 2))",
    ));
    let fonte = format!(
        "function tostr(b: boolean): string\n    if b then\n        return \"sim\"\n    end\n    return \"não\"\nend\n{fonte}"
    );
    confere(
        &fonte,
        concat!(
            "3 -4 -4 3\n",
            "3.5 -3.5 -1 1\n",
            "3.5 3 1024 -1.5\n",
            "1024 128 15 2 7 5 -1\n",
            "0.30000000000000004 0.3333333333333333 1000000000000000000000 -0 2.5\n",
            "6 não sim\n",
            "lógica\n",
            "igual sim sim sim\n",
        ),
    );
}

#[test]
fn t121_erros_de_execucao_saem_em_portugues_com_codigo_1() {
    let Some(e) = roda(&main_com("    local z = 0\n    print(\"\" .. (1 // z))")) else {
        return;
    };
    assert_eq!(e.stderr, "divisão inteira por zero\n");
    assert_eq!(e.codigo, 1);
    let Some(e) = roda(&main_com(
        "    local x = 9007199254740991\n    print(\"antes\")\n    print(\"\" .. (x + 1))",
    )) else {
        return;
    };
    assert_eq!(e.stdout, "antes\n", "a saída anterior ao erro é descarregada");
    assert!(e.stderr.starts_with("integer fora da faixa"), "{}", e.stderr);
    assert_eq!(e.codigo, 1);
}

#[test]
fn t121_nomes_reservados_e_sombreamento() {
    let fonte = main_com(concat!(
        "    local var = 1\n    local new = 2\n    local class = var + new\n",
        "    local x = 1\n",
        "    if x > 0 then\n        local x = x + 10\n        print(\"dentro \" .. x)\n    end\n",
        "    local x = x * 100\n",
        "    print(\"fora \" .. x .. \" \" .. class)",
    ));
    confere(&fonte, "dentro 11\nfora 100 3\n");
    let gerado = js(&fonte);
    assert!(gerado.contains("let var$ = 1;"), "{gerado}");
    assert!(gerado.contains("let x$2 = $.inteiro(x + 10);"), "{gerado}");
    assert!(gerado.contains("if (x > 0) {"), "condição sem parênteses dobrados: {gerado}");
}

#[test]
fn t121_literal_fora_da_faixa_e_erro_de_compilacao() {
    let programa = tipa(&main_com("    local x = 9007199254740992\n    print(\"\" .. x)"));
    let erro = gerar_unico(
        &programa,
        &OpcoesJs {
            runtime: "./titan",
            principal: true,
            plataforma: Plataforma::Node,
        },
    )
    .unwrap_err();
    assert!(
        erro.mensagem.contains("o literal 9007199254740992 passa de ±9007199254740991"),
        "{erro}"
    );
}

// ---- T122: compostos e o resto da linguagem ---------------------------------
//
// As saídas esperadas abaixo são as do binário Rust dos mesmos programas.

const COMPOSTOS: &str = r#"record Ponto
    x: integer
    y: integer
end

record Caixa
    nome: string
    pontos: {Ponto}
    tags: {string: integer}
    dono: string?
end

function move(p: Ponto, dx: integer)
    p.x = p.x + dx
end

function soma_e_produto(a: integer, b: integer): integer, integer
    return a + b, a * b
end

function main(args: {string}): integer
    local v: {integer} = {10, 20, 30}
    local w = v
    w[1] = 99
    v[#v + 1] = 40
    print(v[1] .. " " .. w[1] .. " " .. #v .. " " .. #w)

    local p: Ponto = {x = 1, y = 2}
    local q = p
    q.x = 50
    move(p, 5)
    print(p.x .. " " .. q.x)

    local c: Caixa = {nome = "c", pontos = {p, {x = 7, y = 8}}, tags = {}, dono = nil}
    c.pontos[2].y = 80
    move(c.pontos[1], 100)
    local primeiro = c.pontos[1]
    primeiro.x = -1
    c.tags["a"] = 1
    c.tags["b"] = c.tags["a"] + 1
    print(c.pontos[1].x .. " " .. c.pontos[2].y .. " " .. c.tags["b"] .. " " .. #c.tags)
    if c.dono == nil then
        print("sem dono")
    end
    c.dono = "ana"
    local dono: string? = c.dono
    if dono ~= nil then
        print("dono " .. dono)
    end

    local s, pr = soma_e_produto(3, 4)
    print(s .. " " .. pr)
    local a = 1
    local b = 2
    a, b = b, a
    print(a .. " " .. b)
    local i = 1
    local z: {integer} = {0, 0}
    i, z[i] = 2, 999
    print(i .. " " .. z[1] .. " " .. z[2])

    local total = 0
    for x in v do
        total = total + x
    end
    local nomes: {string: integer} = {["um"] = 1}
    for k, val in nomes do
        print(k .. "=" .. val)
    end
    print("total " .. total)

    return 0
end

function tostring(b: boolean): string
    if b then
        return "sim"
    end
    return "não"
end
"#;

#[test]
fn t122_semantica_de_valor_retornos_multiplos_e_for_in() {
    confere(
        COMPOSTOS,
        "10 99 4 3\n6 50\n106 80 2 2\nsem dono\ndono ana\n7 12\n2 1\n2 999 0\num=1\ntotal 100\n",
    );
}

const SOMAS: &str = r#"enum Forma
    Ponto
    Circulo(float)
    Retangulo(float, float)
    Grupo({Forma})
end

function area(f: Forma): float
    match f with
        Ponto then return 0.0
        Circulo(r) then return 3.0 * r * r
        Retangulo(l, a) then return l * a
        Grupo(fs) then
            local t = 0.0
            for g in fs do
                t = t + area(g)
            end
            return t
    end
end

function nome(f: Forma): string
    return match f with
        Ponto then "ponto"
        Circulo(r) then "círculo " .. r
        _ then "outra"
    end
end

function main(args: {string}): integer
    local fs: {Forma} = {Ponto, Circulo(2.0), Retangulo(2.0, 3.5)}
    local g = Grupo(fs)
    print(area(g) .. " " .. nome(fs[2]) .. " " .. nome(g) .. " " .. nome(Ponto))
    for i = 1, 3 do
        match fs[i] with
            Ponto then continue
            _ then print("forma " .. i)
        end
        if i == 2 then
            break
        end
    end
    local v = 42 as value
    local s = "oi" as value
    local xs: {integer} = {1, 2}
    local arr = xs as value
    print((v as integer) .. " " .. (s as string))
    local m: {string: integer} = {["a"] = 1}
    local mv = m as value
    local mv2 = m as value
    print("valor ok")
    local f = 3.9
    local n = f as integer
    local ff = n as float
    print(n .. " " .. ff .. " " .. (-3.9 as integer))
    local opt: integer? = nil
    if opt == nil then
        opt = 5
    end
    if opt ~= nil then
        print("opt " .. opt)
    end
    return 0
end

function tostring(b: boolean): string
    if b then
        return "sim"
    end
    return "não"
end
"#;

#[test]
fn t122_enum_match_value_cast_e_opcional() {
    confere(
        SOMAS,
        "19 círculo 2 outra ponto\nforma 2\n42 oi\nvalor ok\n3 3 -3\nopt 5\n",
    );
}

const VALIDACAO: &str = r#"record Item
    nome: string        tamanho 1..20
    preco: float        minimo 0, maximo 1000
    qtd: integer        minimo 1, padrao 1
end

record Pedido
    cliente: string     tamanho 3..60
    email: string?      formato email
    site: string?       formato url
    cep: string         formato "[0-9]{5}-[0-9]{3}"
    tipo: string        um_de("balcao", "entrega"), padrao "balcao"
    prioridade: integer um_de(1, 2, 3), padrao 2
    itens: {Item}       tamanho 1..10
    tags: {string: integer}
end

record Envelope
    pedido: Pedido
    nota: Item?
end

function mostra(erros: {string: string})
    local chaves: {string} = {}
    for k, v in erros do
        chaves[#chaves + 1] = k .. ": " .. v
    end
    -- ordem do map não é fixa: imprime ordenado
    for i = 1, #chaves do
        for j = i + 1, #chaves do
            if chaves[j] < chaves[i] then
                local t = chaves[i]
                chaves[i] = chaves[j]
                chaves[j] = t
            end
        end
    end
    for i = 1, #chaves do
        print("  " .. chaves[i])
    end
end

function main(args: {string}): integer
    local bom: Pedido = {
        cliente = "Ana",
        email = "ana@exemplo.com",
        site = nil,
        cep = "01234-567",
        itens = {{nome = "caneta", preco = 2.5}},
        tags = {}
    }
    print("bom: " .. #bom.validar() .. " erro(s); tipo " .. bom.tipo .. ", prioridade " .. bom.prioridade .. ", qtd " .. bom.itens[1].qtd)
    local ruim: Pedido = {
        cliente = "Al",
        email = "ana@",
        site = "ftp://x",
        cep = "1234-567",
        tipo = "voo",
        prioridade = 9,
        itens = {{nome = "", preco = -1.0, qtd = 0}, {nome = "ok", preco = 1001.0}},
        tags = {}
    }
    print("ruim:")
    mostra(ruim.validar())
    local env: Envelope = {pedido = ruim, nota = {nome = "nota", preco = 5000.0}}
    print("envelope:")
    mostra(env.validar())
    return 0
end
"#;

#[test]
fn t122_metodos_gerados_validar_e_padrao() {
    confere(
        VALIDACAO,
        concat!(
            "bom: 0 erro(s); tipo balcao, prioridade 2, qtd 1\n",
            "ruim:\n",
            "  cep: não está no formato esperado\n",
            "  cliente: deve ter entre 3 e 60 caracteres\n",
            "  email: deve ser um e-mail válido\n",
            "  itens[1].nome: deve ter entre 1 e 20 caracteres\n",
            "  itens[1].preco: deve ser no mínimo 0\n",
            "  itens[1].qtd: deve ser no mínimo 1\n",
            "  itens[2].preco: deve ser no máximo 1000\n",
            "  prioridade: deve ser um destes: 1, 2, 3\n",
            "  site: deve ser uma URL válida (http:// ou https://)\n",
            "  tipo: deve ser um destes: balcao, entrega\n",
            "envelope:\n",
            "  nota.preco: deve ser no máximo 1000\n",
            "  pedido.cep: não está no formato esperado\n",
            "  pedido.cliente: deve ter entre 3 e 60 caracteres\n",
            "  pedido.email: deve ser um e-mail válido\n",
            "  pedido.itens[1].nome: deve ter entre 1 e 20 caracteres\n",
            "  pedido.itens[1].preco: deve ser no mínimo 0\n",
            "  pedido.itens[1].qtd: deve ser no mínimo 1\n",
            "  pedido.itens[2].preco: deve ser no máximo 1000\n",
            "  pedido.prioridade: deve ser um destes: 1, 2, 3\n",
            "  pedido.site: deve ser uma URL válida (http:// ou https://)\n",
            "  pedido.tipo: deve ser um destes: balcao, entrega\n",
        ),
    );
}

#[test]
fn t122_metodos_de_record_com_self_e_funcao_associada() {
    confere(
        concat!(
            "record Conta\n    titular: string\n    saldo: integer\nend\n",
            "function Conta.nova(titular: string): Conta\n    return {titular = titular, saldo = 0}\nend\n",
            "function Conta:deposita(n: integer)\n    self.saldo = self.saldo + n\nend\n",
            "function Conta:resumo(): string\n    return self.titular .. \": \" .. self.saldo\nend\n",
            "function main(args: {string}): integer\n",
            "    local c = Conta.nova(\"Ana\")\n    c.deposita(10)\n    c:deposita(5)\n",
            "    local copia = c\n    copia.deposita(100)\n",
            "    local contas: {Conta} = {c, Conta.nova(\"Bia\")}\n",
            "    contas[2].deposita(7)\n",
            "    print(c.resumo() .. \" | \" .. copia.resumo() .. \" | \" .. contas[2].resumo())\n",
            "    return 0\nend",
        ),
        "Ana: 15 | Ana: 115 | Bia: 7\n",
    );
}

// ---- T123: capabilities -----------------------------------------------------

fn gera_para(fonte: &str, plataforma: Plataforma) -> Result<String, ErroJs> {
    gerar_unico(
        &tipa(fonte),
        &OpcoesJs {
            runtime: "./titan",
            principal: true,
            plataforma,
        },
    )
}

/// `texto`, `tempo` e `json` juntos. A saída esperada (stdout, stderr e o
/// código 1 do erro de decodificação) é a do binário Rust do mesmo programa.
const CAPABILITIES: &str = r#"import texto
import tempo
import json

record Item
    nome: string
    qtd: integer padrao 1
    preco: float?
end

enum Forma
    Ponto
    Circulo(float)
    Ret(float, float)
    Grupo({Forma})
end

function main(args: {string}): integer
    local it = json.decodifica("{\"nome\":\"lápis\",\"extra\":[1]}") as Item
    print(json.codifica(it) .. " " .. it.qtd)
    local fs: {Forma} = {Ponto, Circulo(1.5), Ret(2.0, 3.0), Grupo({Ponto})}
    local texto_fs = json.codifica(fs)
    print(texto_fs)
    local volta = json.decodifica(texto_fs) as {Forma}
    print(#volta .. " " .. tostring(json.codifica(volta) == texto_fs))
    local m: {integer: string} = {[10] = "a", [2] = "b", [-1] = "c"}
    print(json.codifica(m))
    print(json.codifica(1e16) .. " " .. json.codifica(0.00001) .. " " .. json.codifica(-0.0) .. " " .. json.codifica(1.5e-7))
    print(texto.sub("ação", 1, 3) .. " " .. texto.byte("a", 1) .. " " .. texto.para_inteiro(" 42 ") .. " " .. texto.tamanho("ç"))
    tempo.esperar(1)
    print("ms " .. tempo.duracao_ms("2s"))
    local ruim = json.decodifica("{\"nome\":\"x\",\"qtd\":\"1\"}") as Item
    print("não chega " .. ruim.nome)
    return 0
end

function tostring(b: boolean): string
    if b then
        return "sim"
    end
    return "não"
end
"#;

#[test]
fn t123_texto_tempo_e_json_rodam_como_no_rust() {
    let Some(e) = roda(CAPABILITIES) else { return };
    assert_eq!(
        e.stdout,
        concat!(
            "{\"nome\":\"lápis\",\"preco\":null,\"qtd\":1} 1\n",
            "[{\"tipo\":\"Ponto\"},{\"dados\":1.5,\"tipo\":\"Circulo\"},{\"dados\":[2.0,3.0],\"tipo\":\"Ret\"},",
            "{\"dados\":[{\"tipo\":\"Ponto\"}],\"tipo\":\"Grupo\"}]\n",
            "4 sim\n",
            "{\"-1\":\"c\",\"10\":\"a\",\"2\":\"b\"}\n",
            "1e+16 0.00001 -0.0 1.5e-7\n",
            "aç 97 42 2\n",
            "ms 2000\n",
        ),
        "JS gerado:\n{}",
        js(CAPABILITIES)
    );
    assert_eq!(
        e.stderr,
        "json.decodifica: no campo 'qtd': esperava integer, veio a string \"1\".\n"
    );
    assert_eq!(e.codigo, 1);
}

#[test]
fn t142_modulo_que_so_codifica_importa_o_codifica_js() {
    let gerado = js("import json\nrecord P\n    x: integer\nend\nfunction main(args: {string}): integer\n    \
                     local p: P = {x = 1}\n    print(json.codifica(p))\n    return 0\nend\n");
    assert!(gerado.contains("import * as $c_json from \"./titan/codifica.js\";"), "{gerado}");
    assert!(!gerado.contains("titan/json.js"), "{gerado}");
}

#[test]
fn t142_o_codifica_js_roda_sozinho() {
    confere(
        "import json\nrecord P\n    x: integer\n    y: float\nend\nfunction main(args: {string}): integer\n    \
         local p: P = {x = 1, y = 0.5}\n    print(json.codifica(p))\n    return 0\nend\n",
        "{\"x\":1,\"y\":0.5}\n",
    );
}

#[test]
fn t123_capabilities_viram_imports_e_o_json_leva_a_forma_dos_tipos() {
    let gerado = js(CAPABILITIES);
    for import in [
        "import * as $c_json from \"./titan/json.js\";",
        "import * as $c_tempo from \"./titan/tempo.js\";",
        "import * as $c_texto from \"./titan/texto.js\";",
    ] {
        assert!(gerado.contains(import), "falta `{import}`:\n{gerado}");
    }
    // `tempo.esperar` tem efeito assíncrono: o main vira `async` e a chamada, `await`.
    assert!(gerado.contains("export async function titan_main(args)"), "{gerado}");
    assert!(gerado.contains("(await $c_tempo.esperar(1));"), "{gerado}");
    // O tipo de destino vai junto da chamada; records e enums levam `$json`.
    assert!(
        gerado.contains("$c_json.decodifica([\"array\", [\"enum\", () => Forma]], texto_fs)"),
        "{gerado}"
    );
    assert!(gerado.contains("[\"qtd\", \"qtd\", \"integer\", () => 1],"), "{gerado}");
    assert!(
        gerado.contains("[\"preco\", \"preco\", [\"opcional\", \"float\"], null],"),
        "{gerado}"
    );
    assert!(gerado.contains("[\"Grupo\", [[\"array\", [\"enum\", () => Forma]]]]"), "{gerado}");
    // Sem `import json`, nada de `$json` nas classes.
    let sem_json = js("record P\n    x: integer\nend\nfunction main(args: {string}): integer\n    local p: P = {x = 1}\n    print(\"\" .. p.x)\n    return 0\nend\n");
    assert!(!sem_json.contains("$json"), "{sem_json}");
}

#[test]
fn t123_io_so_existe_no_node() {
    let fonte = "import io\nfunction main(args: {string}): integer\n    io.escrever_arquivo(\"x.txt\", \"oi\")\n    return 0\nend\n";
    let no_node = gera_para(fonte, Plataforma::Node).unwrap_or_else(|e| panic!("{e}"));
    assert!(no_node.contains("import * as $c_io from \"./titan/io.js\";"), "{no_node}");
    let erro = gera_para(fonte, Plataforma::Navegador).unwrap_err();
    assert_eq!(
        erro.mensagem,
        "a capability 'io' lê e grava arquivos, e o navegador não tem sistema de arquivos: \
         no alvo JS ela só existe para o Node (`--node`, usado nos testes)."
    );
    assert!(erro.to_string().starts_with("alvo JS: "), "{erro}");
}

#[test]
fn t123_data_fica_no_servidor() {
    let fonte = "import data\nfunction main(args: {string}): integer\n    local df: data.DataFrame = data.read_csv(\"x.csv\")\n    print(\"\" .. df.linhas() .. \" \" .. data.soma(df, \"v\"))\n    return 0\nend\n";
    for plataforma in [Plataforma::Node, Plataforma::Navegador] {
        let erro = gera_para(fonte, plataforma).unwrap_err();
        assert!(
            erro.mensagem.starts_with(
                "a capability 'data' (DataFrame, sobre o Polars) só existe no alvo Rust; \
                 no cliente, peça os dados ao servidor."
            ),
            "{erro}"
        );
        // Uma recusa por capability, não uma por chamada.
        assert_eq!(erro.mensagem.matches("capability 'data'").count(), 1, "{erro}");
    }
}

// ---- T126: variáveis de módulo ---------------------------------------------

const ESTADO: &str = r#"record Tarefa
    id: integer
    titulo: string
    feita: boolean
end

local tarefas: {Tarefa} = {}
local proximo = 1
local ultima: Tarefa? = nil

function cria(titulo: string): Tarefa
    local t: Tarefa = {id = proximo, titulo = titulo, feita = false}
    proximo = proximo + 1
    tarefas[#tarefas + 1] = t
    ultima = t
    return t
end

function zera()
    tarefas = {}
end

function main(args: {string}): integer
    cria("a")
    local b = cria("b")
    b.titulo = "só a cópia"
    tarefas[1].feita = true
    for t in tarefas do
        if t.feita then
            print(t.titulo .. " feita")
        else
            print(t.titulo)
        end
        zera()
    end
    print("" .. #tarefas)
    local u: Tarefa? = ultima
    if u ~= nil then
        print(u.titulo)
    end
    return proximo
end
"#;

#[test]
fn t126_variaveis_de_modulo_viram_let_do_modulo() {
    let modulo = js(ESTADO);
    assert!(modulo.contains("let $e_tarefas = [];\n"), "{modulo}");
    assert!(modulo.contains("let $e_proximo = 1;\n"), "{modulo}");
    assert!(modulo.contains(" of $.clonar($e_tarefas)) {"), "{modulo}");
    // Depois da classe, que o valor inicial pode construir.
    assert!(modulo.find("let $e_tarefas").unwrap() > modulo.find("class Tarefa").unwrap());
    let Some(e) = roda(ESTADO) else { return };
    assert_eq!(e.stdout, "a feita\nb\n0\nb\n", "{modulo}");
    assert_eq!(e.stderr, "");
    assert_eq!(e.codigo, 3);
}

/// T139: a fatia do cliente leva o que o componente alcança (os métodos da
/// instância e as funções que eles chamam, até o fim) e os records que
/// existem no navegador; deixa de fora as rotas, o controlador, a variável
/// de módulo (que um componente não pode ler: é estado) e o record com
/// valor opaco de capability.
#[test]
fn t139_a_fatia_do_cliente_leva_so_o_que_o_componente_alcanca() {
    use super::fatia::{fatiar, ModuloDaFatia, Raiz};
    let programa = tipa(
        "import web\n\
         record Item\n    nome: string\nend\n\
         record Pedido\n    req: web.Requisicao\nend\n\
         local prefixo: string = rotulo(\"> \")\n\
         function rotulo(s: string): string\n    return s\nend\n\
         function mostra(i: Item): string\n    return rotulo(\"> \") .. i.nome\nend\n\
         function so_do_servidor(r: web.Requisicao): string\n    return r:caminho()\nend\n\
         componente Lista\n    prop itens: {Item}\n    estado n: integer = 0\n\
         \x20   function primeiro(): string\n        n = n + 1\n        return mostra(itens[1])\n    end\nend\n\
         function pagina(): Lista\n    return {itens = {}}\nend\n\
         rotas web\n    get \"/\" -> pagina\nend\n",
    );
    let modulos = [ModuloDaFatia { nome: "app", programa: &programa, dependencias: &[] }];
    let fatia = fatiar(&modulos, &[Raiz { modulo: "app".into(), componente: "Lista".into() }]);
    assert_eq!(fatia.len(), 1);
    let nomes: Vec<String> = fatia[0]
        .1
        .iter()
        .map(|top| match top {
            TypedTopLevel::Record { name, .. } => format!("record {name}"),
            TypedTopLevel::Func { name, .. } => format!("function {name}"),
            TypedTopLevel::Method { record, name, .. } => format!("method {record}.{name}"),
            TypedTopLevel::Var { name, .. } => format!("var {name}"),
            outro => format!("{outro:?}"),
        })
        .collect();
    assert_eq!(
        nomes,
        [
            "record Item",
            "function rotulo",
            "function mostra",
            "record Lista",
            "record ListaInstancia",
            "method ListaInstancia.novo",
            "method ListaInstancia.primeiro",
        ]
    );
    // E o JS da fatia sai, sem a capability `web` que o módulo importa.
    let arquivos = gerar_cliente(&[ModuloJs { nome: "app", programa: &fatia[0].1, capabilities: Vec::new() }])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(arquivos[0].conteudo.contains("static $json"), "{}", arquivos[0].conteudo);
    assert!(!arquivos[0].conteudo.contains("so_do_servidor"));
}

#[test]
fn t176_os_arquivos_ficam_no_servidor() {
    let fonte = "import arquivos\nfunction main(args: {string}): integer\n    arquivos.apaga(\"x\")\n    return 0\nend\n";
    for plataforma in [Plataforma::Node, Plataforma::Navegador] {
        let erro = gera_para(fonte, plataforma).unwrap_err();
        assert!(erro.mensagem.starts_with("a capability 'arquivos' guarda e serve os arquivos enviados"), "{erro}");
    }
}

#[test]
fn t177_o_email_fica_no_servidor() {
    let fonte = "import email\nfunction main(args: {string}): integer\n    email.envia({para = \"p\", assunto = \"a\", texto = \"t\"})\n    return 0\nend\n";
    for plataforma in [Plataforma::Node, Plataforma::Navegador] {
        let erro = gera_para(fonte, plataforma).unwrap_err();
        assert!(erro.mensagem.starts_with("a capability 'email' fala com o servidor de e-mail"), "{erro}");
    }
}

#[test]
fn t180_o_cache_fica_no_servidor() {
    let fonte = "import cache\nfunction main(args: {string}): integer\n    cache.esquece(\"x\")\n    return 0\nend\n";
    for plataforma in [Plataforma::Node, Plataforma::Navegador] {
        let erro = gera_para(fonte, plataforma).unwrap_err();
        assert!(erro.mensagem.starts_with("a capability 'cache' guarda na memória do servidor"), "{erro}");
    }
}

#[test]
fn t170_a_autenticacao_fica_no_servidor() {
    for (capability, chamada) in [
        ("senha", "senha.refazer(\"x\")"),
        ("token", "token.resumo(\"x\") == \"\""),
        ("limite", "limite.tenta(\"x\", 1, 1)"),
    ] {
        let fonte = format!(
            "import {capability}\nfunction main(args: {{string}}): integer\n    if {chamada} then\n        return 1\n    end\n    return 0\nend\n"
        );
        for plataforma in [Plataforma::Node, Plataforma::Navegador] {
            let erro = gera_para(&fonte, plataforma).unwrap_err();
            assert!(
                erro.mensagem.starts_with(&format!(
                    "a capability '{capability}' é da autenticação, que mora no servidor, e só \
                     existe no alvo Rust: o navegador manda o formulário, e o servidor confere."
                )),
                "{erro}"
            );
        }
    }
}
