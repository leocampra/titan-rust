//! Tabela de capabilities (PRD.md, T37).
//!
//! `builtins.rs` é a fonte única de verdade para `print`, mas tem dois
//! limites que a Fase 3 encosta: `titan_name` é plano (sem namespace) e
//! `rettype` é escalar (um retorno só) — o bastante para uma função solta,
//! não para um módulo com tipos opacos e métodos. Este arquivo é a fonte
//! única de verdade equivalente para *módulos* (`import data`): checker
//! (popular o símbolo do módulo e resolver `data.DataFrame`/membros),
//! codegen (caminho Rust da função/método) e driver (dependência no
//! `Cargo.toml` gerado) consultam [`CAPABILITIES`]/[`lookup_module`] em vez
//! de conhecer módulos de forma independente.
//!
//! `BUILTINS` (`builtins.rs`) continua existindo sem mudança de
//! comportamento — `print` não é membro de nenhum módulo.

use std::sync::LazyLock;

use crate::efeitos::Efeitos;
use crate::types::Type;

/// Um tipo opaco exportado por um módulo (`data.DataFrame`): o programa
/// carrega e passa adiante, mas não inspeciona os campos.
pub struct OpaqueType {
    /// Nome do tipo como o programa Titan escreve (`DataFrame` em
    /// `data.DataFrame`).
    pub titan_name: &'static str,
    /// Caminho Rust totalmente qualificado do tipo (`titan_data::DataFrame`).
    pub rust_path: &'static str,
}

/// Uma função de módulo (`data.read_csv(...)`) ou método sobre um tipo
/// opaco do módulo (`df.soma(...)`) — mesmo par `params`/`rettype`/
/// `rust_path` de [`crate::builtins::Builtin`], com o nome do receptor a
/// mais quando é método.
pub struct CapabilityFn {
    /// Nome pelo qual o programa Titan chama a função/método (`read_csv`,
    /// `soma`).
    pub titan_name: &'static str,
    /// Para um método, o nome do tipo opaco (`OpaqueType::titan_name`) sobre
    /// o qual ele é chamado. `None` para função de módulo.
    pub receiver: Option<&'static str>,
    /// Caminho Rust totalmente qualificado que o codegen emite
    /// (`titan_data::read_csv`).
    pub rust_path: &'static str,
    pub params: &'static [Type],
    pub rettype: Type,
    /// Efeitos da função (T116): uma capability que espera (rede, tempo) é
    /// `assincrono`, uma que pode falhar por causa do mundo lá fora é
    /// `falivel`. É daqui que a inferência parte — o resto do programa
    /// herda os efeitos pelo grafo de chamadas.
    pub efeitos: Efeitos,
}

/// Um módulo de capability (`import data`): nome Titan, nome/caminho do
/// crate (para o `Cargo.toml` gerado pelo driver), tipos opacos exportados
/// e as funções/métodos do módulo.
pub struct Capability {
    /// Nome pelo qual o programa Titan importa o módulo (`data` em
    /// `import data`).
    pub titan_name: &'static str,
    /// Nome do crate Rust que implementa o módulo (`titan-data`).
    pub crate_name: &'static str,
    /// Caminho do crate relativo à raiz do workspace, para o driver montar
    /// a dependência no `Cargo.toml` gerado (`crates/titan-data`).
    pub crate_path: &'static str,
    pub opaque_types: &'static [OpaqueType],
    pub functions: &'static [CapabilityFn],
}

/// Um record que uma capability declara (T177): `email.Mensagem`. Ao
/// contrário do tipo opaco, o programa o constrói (`email.envia({para = ...,
/// ...})`) e lê os campos dele.
pub struct RecordDeCapability {
    pub modulo: &'static str,
    pub titan_name: &'static str,
    /// A `struct` do Rust, com os mesmos campos.
    pub rust_path: &'static str,
    /// Um campo `T?` pode faltar no literal, e fica `nil`: a capability ganha
    /// campos sem quebrar os programas que já a chamam.
    pub campos: Vec<(&'static str, Type)>,
}

impl RecordDeCapability {
    /// O tipo, com o nome qualificado. O ponto o separa de um record do
    /// programa com o mesmo nome (`Type::Record` é nominal).
    pub fn tipo(&self) -> Type {
        Type::Record {
            name: format!("{}.{}", self.modulo, self.titan_name),
            fields: self.campos.iter().map(|(n, t)| (n.to_string(), t.clone())).collect(),
        }
    }
}

pub static RECORDS: LazyLock<Vec<RecordDeCapability>> = LazyLock::new(|| {
    let opcional = |t: Type| Type::Option { base: Box::new(t) };
    vec![RecordDeCapability {
        // T185: quem entrou, segundo o provedor.
        modulo: "oidc",
        titan_name: "Identidade",
        rust_path: "titan_oidc::Identidade",
        campos: vec![
            ("provedor", Type::String),
            ("assunto", Type::String),
            ("email", opcional(Type::String)),
            ("email_confirmado", Type::Boolean),
            ("nome", opcional(Type::String)),
            ("dados", Type::String),
        ],
    }, RecordDeCapability {
        modulo: "email",
        titan_name: "Mensagem",
        rust_path: "titan_email::Mensagem",
        campos: vec![
            ("para", Type::String),
            ("assunto", Type::String),
            ("texto", Type::String),
            ("html", opcional(Type::String)),
            ("responder_para", opcional(Type::String)),
        ],
    }, RecordDeCapability {
        // T189: o que o navegador dos testes recebeu.
        modulo: TESTE,
        titan_name: "Resposta",
        rust_path: "titan_teste::Resposta",
        campos: vec![
            ("status", Type::Integer),
            ("corpo", Type::String),
            ("destino", opcional(Type::String)),
            ("erros", Type::Map { keys: Box::new(Type::String), values: Box::new(Type::String) }),
        ],
    }, RecordDeCapability {
        modulo: TESTE,
        titan_name: "Email",
        rust_path: "titan_teste::Email",
        campos: vec![
            ("para", Type::String),
            ("assunto", Type::String),
            ("texto", Type::String),
            ("html", opcional(Type::String)),
            ("links", Type::Array { elem: Box::new(Type::String) }),
        ],
    }]
});

/// O record de capability com este nome qualificado (`email.Mensagem`).
pub fn record_pelo_nome(nome: &str) -> Option<&'static RecordDeCapability> {
    let (modulo, record) = nome.split_once('.')?;
    RECORDS.iter().find(|r| r.modulo == modulo && r.titan_name == record)
}

impl Capability {
    /// Os records que o módulo declara.
    pub fn records(&self) -> impl Iterator<Item = &'static RecordDeCapability> {
        let nome = self.titan_name;
        RECORDS.iter().filter(move |r| r.modulo == nome)
    }

    /// Busca um tipo opaco do módulo pelo nome Titan (`DataFrame` em
    /// `data.DataFrame`).
    pub fn find_opaque(&self, name: &str) -> Option<&'static OpaqueType> {
        self.opaque_types.iter().find(|t| t.titan_name == name)
    }

    /// Busca uma função **de módulo** (sem receptor) pelo nome
    /// (`data.read_csv`).
    pub fn find_function(&self, name: &str) -> Option<&'static CapabilityFn> {
        self.functions
            .iter()
            .find(|f| f.receiver.is_none() && f.titan_name == name)
    }

    /// Busca um **método** (com receptor do tipo opaco dado) pelo nome
    /// (`df.soma`, onde `df: data.DataFrame`).
    pub fn find_method(&self, receiver_type: &str, name: &str) -> Option<&'static CapabilityFn> {
        self.functions
            .iter()
            .find(|f| f.receiver == Some(receiver_type) && f.titan_name == name)
    }
}

/// Módulo `data`, com um único tipo opaco `DataFrame` — o suficiente para o
/// checker (T38) resolver `import data` e `data.DataFrame`. T41 é quem
/// acrescenta o crate real `titan-data` por trás deste stub.
const DATA_OPAQUE_TYPES: &[OpaqueType] = &[OpaqueType {
    titan_name: "DataFrame",
    rust_path: "titan_data::DataFrame",
}];

/// Tipo do parâmetro `data.DataFrame` em `data.soma(df, ...)` e similares —
/// `rust_path` vazio porque só `module`+`name` entram em `Type::equals`
/// (`types.rs:76-86`), mas `module` precisa ser `"data"` de verdade: é
/// exatamente isso que `Type::equals` compara contra o valor real (que tem
/// `module` preenchido por `requalify_rettype`, T39).
fn df_param() -> Type {
    Type::Opaque {
        module: "data".to_string(),
        name: "DataFrame".to_string(),
        rust_path: String::new(),
    }
}

/// Toda a superfície do `titan-data` (T41): `read_csv` (função de módulo,
/// devolve o opaco), `linhas`/`colunas`/`coluna_integer`/`coluna_float`
/// (inspeção, só método — não fazem sentido como função solta) e as quatro
/// agregações (`soma`/`media`/`minimo`/`maximo`) **nas duas formas** exigidas
/// pela T45 (`data.soma(df, "valor")` e `df.soma("valor")`): uma entrada sem
/// receptor com o `DataFrame` como primeiro parâmetro posicional, e uma com
/// receptor — mesmo `rust_path`, porque `Callee::Method` (`codegen.rs:995`)
/// já antepõe o receptor aos demais argumentos antes de chamar.
///
/// `rettype` de um `Opaque` fica com `module`/`rust_path` vazios pela mesma
/// razão de `df_param`: o checker (`requalify_rettype`, T39) preenche o
/// placeholder com o módulo real da chamada antes de devolvê-lo — mesmo
/// espírito do `FAKE_FUNCTIONS` de teste abaixo. Agregações devolvem sempre
/// `float` (decisão 9 do PRD.md, T41).
fn data_functions() -> Vec<CapabilityFn> {
    let agregacoes: [(&'static str, &'static str); 4] = [
        ("soma", "titan_data::soma"),
        ("media", "titan_data::media"),
        ("minimo", "titan_data::minimo"),
        ("maximo", "titan_data::maximo"),
    ];

    let mut functions = vec![
        CapabilityFn {
            titan_name: "read_csv",
            receiver: None,
            rust_path: "titan_data::read_csv",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Opaque {
                module: String::new(),
                name: String::new(),
                rust_path: String::new(),
            },
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "linhas",
            receiver: Some("DataFrame"),
            rust_path: "titan_data::linhas",
            params: &[],
            rettype: Type::Integer,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "colunas",
            receiver: Some("DataFrame"),
            rust_path: "titan_data::colunas",
            params: &[],
            rettype: Type::Array {
                elem: Box::new(Type::String),
            },
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "coluna_integer",
            receiver: Some("DataFrame"),
            rust_path: "titan_data::coluna_integer",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Array {
                elem: Box::new(Type::Integer),
            },
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "coluna_float",
            receiver: Some("DataFrame"),
            rust_path: "titan_data::coluna_float",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Array {
                elem: Box::new(Type::Float),
            },
            efeitos: Efeitos::NENHUM,
        },
    ];

    for (titan_name, rust_path) in agregacoes {
        functions.push(CapabilityFn {
            titan_name,
            receiver: None,
            rust_path,
            params: Box::leak(Box::new([df_param(), Type::String])),
            rettype: Type::Float,
            efeitos: Efeitos::NENHUM,
        });
        functions.push(CapabilityFn {
            titan_name,
            receiver: Some("DataFrame"),
            rust_path,
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Float,
            efeitos: Efeitos::NENHUM,
        });
    }

    functions
}

/// Toda a superfície do `titan-texto` (T53): cinco funções de módulo, sem
/// receptor e sem tipo opaco — o mínimo que um lexer precisa para andar
/// sobre o fonte. Nenhuma mudança em checker ou codegen: o caminho de função
/// de módulo (`Capability::find_function`) já existe desde `data.read_csv`
/// (T38/T41).
/// A capability `decimal` (T146): o que não é operador. `/` não existe entre
/// decimais; a divisão diz as casas, e o arredondamento é meio para o par.
fn decimal_functions() -> Vec<CapabilityFn> {
    fn funcao(
        titan_name: &'static str,
        rust_path: &'static str,
        params: Vec<Type>,
        rettype: Type,
    ) -> CapabilityFn {
        CapabilityFn {
            titan_name,
            receiver: None,
            rust_path,
            params: Box::leak(params.into_boxed_slice()),
            rettype,
            efeitos: Efeitos::NENHUM,
        }
    }
    vec![
        funcao(
            "arredonda",
            "titan_runtime::decimal::arredonda",
            vec![Type::Decimal, Type::Integer],
            Type::Decimal,
        ),
        funcao(
            "divide",
            "titan_runtime::decimal::divide",
            vec![Type::Decimal, Type::Decimal, Type::Integer],
            Type::Decimal,
        ),
        funcao(
            "de_texto",
            "titan_runtime::decimal::de_texto",
            vec![Type::String],
            Type::Option {
                base: Box::new(Type::Decimal),
            },
        ),
        funcao(
            "para_inteiro",
            "titan_runtime::decimal::para_inteiro",
            vec![Type::Decimal],
            Type::Integer,
        ),
        funcao(
            "formata",
            "titan_runtime::decimal::formata",
            vec![Type::Decimal, Type::Integer, Type::String, Type::String],
            Type::String,
        ),
    ]
}

fn texto_functions() -> Vec<CapabilityFn> {
    let lista_de_textos = || Type::Array { elem: Box::new(Type::String) };
    vec![
        CapabilityFn {
            titan_name: "byte",
            receiver: None,
            rust_path: "titan_texto::byte",
            params: Box::leak(Box::new([Type::String, Type::Integer])),
            rettype: Type::Integer,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "sub",
            receiver: None,
            rust_path: "titan_texto::sub",
            params: Box::leak(Box::new([Type::String, Type::Integer, Type::Integer])),
            rettype: Type::String,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "para_inteiro",
            receiver: None,
            rust_path: "titan_texto::para_inteiro",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Integer,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "de_inteiro",
            receiver: None,
            rust_path: "titan_texto::de_inteiro",
            params: Box::leak(Box::new([Type::Integer])),
            rettype: Type::String,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "tamanho",
            receiver: None,
            rust_path: "titan_texto::tamanho",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Integer,
            efeitos: Efeitos::NENHUM,
        },
        // T173: o e-mail normalizado do módulo de contas; nos dois alvos.
        funcao_de_modulo("minusculas", "titan_texto::minusculas", vec![Type::String], Type::String, Efeitos::NENHUM),
        funcao_de_modulo("maiusculas", "titan_texto::maiusculas", vec![Type::String], Type::String, Efeitos::NENHUM),
        funcao_de_modulo("apara", "titan_texto::apara", vec![Type::String], Type::String, Efeitos::NENHUM),
        // T198: procurar, trocar, dividir e juntar; também nos dois alvos.
        funcao_de_modulo("contem", "titan_texto::contem", vec![Type::String, Type::String], Type::Boolean, Efeitos::NENHUM),
        funcao_de_modulo("comeca_com", "titan_texto::comeca_com", vec![Type::String, Type::String], Type::Boolean, Efeitos::NENHUM),
        funcao_de_modulo("termina_com", "titan_texto::termina_com", vec![Type::String, Type::String], Type::Boolean, Efeitos::NENHUM),
        funcao_de_modulo("troca", "titan_texto::troca", vec![Type::String; 3], Type::String, Efeitos::NENHUM),
        funcao_de_modulo("divide", "titan_texto::divide", vec![Type::String; 2], lista_de_textos(), Efeitos::NENHUM),
        funcao_de_modulo("junta", "titan_texto::junta", vec![lista_de_textos(), Type::String], Type::String, Efeitos::NENHUM),
        funcao_de_modulo("sem_acentos", "titan_texto::sem_acentos", vec![Type::String], Type::String, Efeitos::NENHUM),
    ]
}

/// Toda a superfície do `titan-io` (T54): `ler_arquivo` e `escrever_arquivo`,
/// ambas função de módulo, sem receptor e sem tipo opaco — o mínimo para um
/// compilador alcançar o próprio fonte. `texto` é puro; `io` toca o sistema
/// (decisão 3 do PRD.md, Fase 4). Nenhuma mudança em checker ou codegen: o
/// caminho de função de módulo já existe desde `data.read_csv` (T38/T41).
fn io_functions() -> Vec<CapabilityFn> {
    vec![
        CapabilityFn {
            titan_name: "ler_arquivo",
            receiver: None,
            rust_path: "titan_io::ler_arquivo",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::String,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "escrever_arquivo",
            receiver: None,
            rust_path: "titan_io::escrever_arquivo",
            params: Box::leak(Box::new([Type::String, Type::String])),
            rettype: Type::Nil,
            efeitos: Efeitos::NENHUM,
        },
    ]
}

/// A capability `tempo` (T116): a primeira com efeitos. `esperar` é
/// assíncrona e falível (tempo negativo é erro, não `panic`); `duracao_ms`
/// só é falível (texto que não é duração). Serve de prova dos dois efeitos
/// em execução real antes de a F2 trazer rede e banco.
fn tempo_functions() -> Vec<CapabilityFn> {
    let mut funcoes = vec![
        CapabilityFn {
            titan_name: "esperar",
            receiver: None,
            rust_path: "titan_tempo::esperar",
            params: Box::leak(Box::new([Type::Integer])),
            rettype: Type::Nil,
            efeitos: Efeitos::ASSINCRONO_FALIVEL,
        },
        CapabilityFn {
            titan_name: "duracao_ms",
            receiver: None,
            rust_path: "titan_tempo::duracao_ms",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Integer,
            efeitos: Efeitos::FALIVEL,
        },
    ];
    // T147: as datas. Só `agora` e `hoje` leem o relógio; o resto é
    // calendário puro, e o que recebe uma data impossível ou um fuso
    // desconhecido aborta com a mensagem (é erro do programa, como o
    // `decimal.divide` por zero).
    fn f(
        titan_name: &'static str,
        rust_path: &'static str,
        params: Vec<Type>,
        rettype: Type,
        efeitos: Efeitos,
    ) -> CapabilityFn {
        CapabilityFn {
            titan_name,
            receiver: None,
            rust_path,
            params: Box::leak(params.into_boxed_slice()),
            rettype,
            efeitos,
        }
    }
    use Type::{Data as D, DataHora as T, Integer as I, String as S};
    let puro = Efeitos::NENHUM;
    let opcional = |t: Type| Type::Option { base: Box::new(t) };
    funcoes.extend([
        f("agora", "titan_tempo::agora", vec![], T, Efeitos::RELOGIO),
        f("hoje", "titan_tempo::hoje", vec![S], D, Efeitos::RELOGIO),
        f("data", "titan_tempo::data", vec![I, I, I], D, puro),
        f("data_de_texto", "titan_tempo::data_de_texto", vec![S], opcional(D), puro),
        f("data_hora_de_texto", "titan_tempo::data_hora_de_texto", vec![S], opcional(T), puro),
        f("ano", "titan_tempo::ano", vec![D], I, puro),
        f("mes", "titan_tempo::mes", vec![D], I, puro),
        f("dia", "titan_tempo::dia", vec![D], I, puro),
        f("dia_da_semana", "titan_tempo::dia_da_semana", vec![D], I, puro),
        f("soma_dias", "titan_tempo::soma_dias", vec![D, I], D, puro),
        f("soma_meses", "titan_tempo::soma_meses", vec![D, I], D, puro),
        f("dias_entre", "titan_tempo::dias_entre", vec![D, D], I, puro),
        f("inicio_do_mes", "titan_tempo::inicio_do_mes", vec![D], D, puro),
        f("formata", "titan_tempo::formata", vec![D, S], S, puro),
        f("data_local", "titan_tempo::data_local", vec![T, S], D, puro),
        f("formata_local", "titan_tempo::formata_local", vec![T, S, S], S, puro),
        f("soma_segundos", "titan_tempo::soma_segundos", vec![T, I], T, puro),
        f("segundos_entre", "titan_tempo::segundos_entre", vec![T, T], I, puro),
    ]);
    funcoes
}

/// A capability `json` (T117). As duas funções são **genéricas** — `codifica`
/// aceita qualquer tipo com forma JSON e `decodifica` devolve o tipo escrito
/// no `as` —, e por isso o checker as trata à parte (`check_json`): `params`
/// e `rettype` aqui só servem à listagem do autocomplete.
fn json_functions() -> Vec<CapabilityFn> {
    vec![
        CapabilityFn {
            titan_name: "codifica",
            receiver: None,
            rust_path: "titan_json::codifica",
            params: &[],
            rettype: Type::String,
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "decodifica",
            receiver: None,
            rust_path: "titan_json::decodifica",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::Nil,
            efeitos: Efeitos::FALIVEL,
        },
    ]
}

pub static CAPABILITIES: LazyLock<Vec<Capability>> = LazyLock::new(|| {
    vec![
        Capability {
            titan_name: "data",
            crate_name: "titan-data",
            crate_path: "crates/titan-data",
            opaque_types: DATA_OPAQUE_TYPES,
            functions: Box::leak(data_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "texto",
            crate_name: "titan-texto",
            crate_path: "crates/titan-texto",
            opaque_types: &[],
            functions: Box::leak(texto_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "io",
            crate_name: "titan-io",
            crate_path: "crates/titan-io",
            opaque_types: &[],
            functions: Box::leak(io_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "tempo",
            crate_name: "titan-tempo",
            crate_path: "crates/titan-tempo",
            opaque_types: &[],
            functions: Box::leak(tempo_functions().into_boxed_slice()),
        },
        // T146: as funções do `decimal` moram no próprio `titan-runtime`
        // (o tipo existe sem `import`); o driver não repete a dependência.
        Capability {
            titan_name: "decimal",
            crate_name: "titan-runtime",
            crate_path: "crates/titan-runtime",
            opaque_types: &[],
            functions: Box::leak(decimal_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "json",
            crate_name: "titan-json",
            crate_path: "crates/titan-json",
            opaque_types: &[],
            functions: Box::leak(json_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "web",
            crate_name: "titan-web",
            crate_path: "crates/titan-web",
            opaque_types: WEB_OPAQUE_TYPES,
            functions: Box::leak(web_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "sessao",
            crate_name: "titan-web",
            crate_path: "crates/titan-web",
            opaque_types: &[],
            functions: Box::leak(sessao_functions().into_boxed_slice()),
        },
        // T170: as primitivas da autenticação, num crate só delas: um
        // programa sem servidor também resume senhas.
        Capability {
            titan_name: "senha",
            crate_name: "titan-contas",
            crate_path: "crates/titan-contas",
            opaque_types: &[],
            functions: Box::leak(senha_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "token",
            crate_name: "titan-contas",
            crate_path: "crates/titan-contas",
            opaque_types: &[],
            functions: Box::leak(token_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "limite",
            crate_name: "titan-contas",
            crate_path: "crates/titan-contas",
            opaque_types: &[],
            functions: Box::leak(limite_functions().into_boxed_slice()),
        },
        // T176: o armazenamento dos arquivos enviados.
        Capability {
            titan_name: "arquivos",
            crate_name: "titan-arquivos",
            crate_path: "crates/titan-arquivos",
            opaque_types: &[],
            functions: Box::leak(arquivos_functions().into_boxed_slice()),
        },
        // T177: o e-mail.
        Capability {
            titan_name: "email",
            crate_name: "titan-email",
            crate_path: "crates/titan-email",
            opaque_types: &[],
            functions: Box::leak(email_functions().into_boxed_slice()),
        },
        // T180: o cache, que mora com o servidor.
        Capability {
            titan_name: "cache",
            crate_name: "titan-web",
            crate_path: "crates/titan-web",
            opaque_types: &[],
            functions: Box::leak(cache_functions().into_boxed_slice()),
        },
        // T184: o idioma da requisição, e como cada um escreve.
        Capability {
            titan_name: "idioma",
            crate_name: "titan-web",
            crate_path: "crates/titan-web",
            opaque_types: &[],
            functions: Box::leak(idioma_functions().into_boxed_slice()),
        },
        Capability {
            titan_name: "formata",
            crate_name: "titan-tempo",
            crate_path: "crates/titan-tempo",
            opaque_types: &[],
            functions: Box::leak(formata_functions().into_boxed_slice()),
        },
        // T185: entrar com a conta de um provedor.
        Capability {
            titan_name: "oidc",
            crate_name: "titan-oidc",
            crate_path: "crates/titan-oidc",
            opaque_types: &[],
            functions: Box::leak(oidc_functions().into_boxed_slice()),
        },
        // T188: as conferências dos testes. Só um módulo de `testes/` a
        // importa, e por isso ela não aparece nas listas de disponíveis.
        Capability {
            titan_name: TESTE,
            crate_name: "titan-teste",
            crate_path: "crates/titan-teste",
            opaque_types: &[OpaqueType { titan_name: "Navegador", rust_path: "titan_teste::Navegador" }],
            functions: Box::leak(teste_functions().into_boxed_slice()),
        },
    ]
});

/// Uma função de módulo com os seus efeitos.
fn funcao_de_modulo(
    titan_name: &'static str,
    rust_path: &'static str,
    params: Vec<Type>,
    rettype: Type,
    efeitos: Efeitos,
) -> CapabilityFn {
    CapabilityFn {
        titan_name,
        receiver: None,
        rust_path,
        params: Box::leak(params.into_boxed_slice()),
        rettype,
        efeitos,
    }
}

/// A capability `arquivos` (T176): o destino é o disco ou a rede, e por
/// isso toda função espera e pode falhar.
fn arquivos_functions() -> Vec<CapabilityFn> {
    use Type::{Nil as N, String as S};
    let efeitos = Efeitos { assincrono: true, falivel: true, ..Efeitos::NENHUM };
    vec![
        funcao_de_modulo("guarda", "titan_arquivos::guarda", vec![web_arquivo(), S], S, efeitos),
        funcao_de_modulo("le", "titan_arquivos::le", vec![S], Type::Option { base: Box::new(S) }, efeitos),
        funcao_de_modulo("apaga", "titan_arquivos::apaga", vec![S], N, efeitos),
        funcao_de_modulo("serve", "titan_arquivos::serve", vec![S, S], web_resposta(), efeitos),
    ]
}

/// A capability `email` (T177): entregar ao servidor SMTP espera e pode
/// falhar.
fn email_functions() -> Vec<CapabilityFn> {
    let efeitos = Efeitos { assincrono: true, falivel: true, ..Efeitos::NENHUM };
    let mensagem = record_pelo_nome("email.Mensagem").expect("declarado em RECORDS").tipo();
    vec![funcao_de_modulo("envia", "titan_email::envia", vec![mensagem], Type::Nil, efeitos)]
}

/// A capability `cache` (T180): na memória do processo; o que ela responde
/// muda com o tempo.
fn cache_functions() -> Vec<CapabilityFn> {
    use Type::{Integer as I, Nil as N, String as S};
    let opcional = Type::Option { base: Box::new(S) };
    vec![
        funcao_de_modulo("le", "titan_web::cache::le", vec![S], opcional, Efeitos::RELOGIO),
        funcao_de_modulo("guarda", "titan_web::cache::guarda", vec![S, S, I], N, Efeitos::RELOGIO),
        funcao_de_modulo("esquece", "titan_web::cache::esquece", vec![S], N, Efeitos::NENHUM),
    ]
}

/// A capability `oidc` (T185): as duas falam com o provedor e usam a sessão.
fn oidc_functions() -> Vec<CapabilityFn> {
    use Type::String as S;
    let efeitos = Efeitos { assincrono: true, falivel: true, ..Efeitos::SESSAO };
    let identidade = record_pelo_nome("oidc.Identidade").expect("declarado em RECORDS").tipo();
    let opaco = |nome: &str| Type::Opaque {
        module: "web".to_string(),
        name: nome.to_string(),
        rust_path: format!("titan_web::{nome}"),
    };
    vec![
        funcao_de_modulo("inicia", "titan_oidc::inicia", vec![S, S], opaco("Resposta"), efeitos),
        funcao_de_modulo(
            "conclui",
            "titan_oidc::conclui",
            vec![opaco("Requisicao")],
            Type::Option { base: Box::new(identidade) },
            efeitos,
        ),
    ]
}

/// O nome da capability dos testes (T188).
pub const TESTE: &str = "teste";

/// A capability `teste` (T188). `igual` e `confere` não passam pela
/// conferência por assinatura (`check_teste`): um aceita qualquer tipo com
/// forma JSON, e o outro tem a mensagem opcional. O gerador põe o lugar da
/// chamada antes dos argumentos.
fn teste_functions() -> Vec<CapabilityFn> {
    use Type::{Boolean as B, Integer as I, Nil as N, String as S, Value as V};
    let puro = Efeitos::NENHUM;
    let espera = Efeitos { assincrono: true, ..Efeitos::NENHUM };
    let navegador = Type::Opaque {
        module: TESTE.to_string(),
        name: "Navegador".to_string(),
        rust_path: "titan_teste::Navegador".to_string(),
    };
    let campos = || Type::Map { keys: Box::new(S), values: Box::new(S) };
    let resposta = || record_pelo_nome("teste.Resposta").expect("declarado em RECORDS").tipo();
    let do_navegador = |nome, caminho, params, volta, efeitos| CapabilityFn {
        receiver: Some("Navegador"),
        ..funcao_de_modulo(nome, caminho, params, volta, efeitos)
    };
    vec![
        funcao_de_modulo("igual", "titan_teste::igual", vec![V, V], N, puro),
        funcao_de_modulo("confere", "titan_teste::confere", vec![B, S], N, puro),
        funcao_de_modulo("contem", "titan_teste::contem", vec![S, S], N, puro),
        funcao_de_modulo("falha", "titan_teste::falha", vec![S], N, puro),
        funcao_de_modulo("campo", "titan_teste::campo", vec![S, S], S, puro),
        // T189: o programa visto de fora.
        funcao_de_modulo("navegador", "titan_teste::navegador", vec![], navegador, puro),
        do_navegador("entra", "titan_teste::Navegador::entra", vec![I, I], N, puro),
        do_navegador("cabecalho", "titan_teste::Navegador::cabecalho", vec![S, S], N, puro),
        do_navegador("abre", "titan_teste::Navegador::abre", vec![S], resposta(), espera),
        do_navegador("envia", "titan_teste::Navegador::envia", vec![S, campos()], resposta(), espera),
        do_navegador("envia_por", "titan_teste::Navegador::envia_por", vec![S, S, campos()], resposta(), espera),
        do_navegador("envia_json", "titan_teste::Navegador::envia_json", vec![S, S, S], resposta(), espera),
        do_navegador("envia_arquivo", "titan_teste::Navegador::envia_arquivo", vec![S, campos(), S, S], resposta(), espera),
        funcao_de_modulo("roda_tarefas", "titan_teste::roda_tarefas", vec![], I, espera),
        funcao_de_modulo(
            "emails",
            "titan_teste::emails",
            vec![],
            Type::Array { elem: Box::new(record_pelo_nome("teste.Email").expect("declarado em RECORDS").tipo()) },
            puro,
        ),
    ]
}

/// A capability `idioma` (T184). Só o `troca` grava na sessão; o idioma de
/// agora não é um efeito: numa requisição ele é um só, e o componente o usa.
fn idioma_functions() -> Vec<CapabilityFn> {
    use Type::{Boolean as B, String as S};
    let puro = Efeitos::NENHUM;
    vec![
        funcao_de_modulo("atual", "titan_web::idioma::atual", vec![], S, puro),
        funcao_de_modulo("disponiveis", "titan_web::idioma::disponiveis", vec![], Type::Array { elem: Box::new(S) }, puro),
        funcao_de_modulo("usa", "titan_web::idioma::usa", vec![S], B, puro),
        funcao_de_modulo("troca", "titan_web::idioma::troca", vec![S], B, Efeitos::SESSAO),
    ]
}

/// A capability `formata` (T184). O codegen põe o idioma de agora antes dos
/// argumentos: `titan_tempo::idioma::moeda(idioma, x, "BRL")`.
fn formata_functions() -> Vec<CapabilityFn> {
    use Type::{Data as D, DataHora as T, Decimal as N, Integer as I, String as S};
    let puro = Efeitos::NENHUM;
    vec![
        funcao_de_modulo("numero", "titan_tempo::idioma::numero", vec![N, I], S, puro),
        funcao_de_modulo("inteiro", "titan_tempo::idioma::inteiro", vec![I], S, puro),
        funcao_de_modulo("moeda", "titan_tempo::idioma::moeda", vec![N, S], S, puro),
        funcao_de_modulo("data", "titan_tempo::idioma::data", vec![D], S, puro),
        funcao_de_modulo("data_hora", "titan_tempo::idioma::data_hora", vec![T, S], S, puro),
    ]
}

/// A capability `senha` (T170): o resumo com argon2id. O cálculo roda fora
/// do executor, e por isso o resumo e a conferência esperam.
fn senha_functions() -> Vec<CapabilityFn> {
    use Type::{Boolean as B, String as S};
    let espera = Efeitos { assincrono: true, ..Efeitos::NENHUM };
    vec![
        funcao_de_modulo("resumo", "titan_contas::senha::resumo", vec![S], S, espera),
        funcao_de_modulo("confere", "titan_contas::senha::confere", vec![S, S], B, espera),
        funcao_de_modulo("refazer", "titan_contas::senha::refazer", vec![S], B, Efeitos::NENHUM),
        funcao_de_modulo("comum", "titan_contas::senha::comum", vec![S], B, Efeitos::NENHUM),
    ]
}

/// A capability `token` (T170): o aleatório, o resumo que se guarda e o
/// assinado com propósito e validade, que lê o relógio.
fn token_functions() -> Vec<CapabilityFn> {
    use Type::{Integer as I, String as S};
    let opcional = Type::Option { base: Box::new(S) };
    vec![
        funcao_de_modulo("novo", "titan_contas::token::novo", vec![], S, Efeitos::NENHUM),
        funcao_de_modulo("resumo", "titan_contas::token::resumo", vec![S], S, Efeitos::NENHUM),
        funcao_de_modulo("assina", "titan_contas::token::assina", vec![S, S, I], S, Efeitos::RELOGIO),
        funcao_de_modulo("confere", "titan_contas::token::confere", vec![S, S], opcional, Efeitos::RELOGIO),
    ]
}

/// A capability `limite` (T170): as tentativas numa janela, na memória do
/// processo.
fn limite_functions() -> Vec<CapabilityFn> {
    use Type::{Boolean as B, Integer as I, Nil as N, String as S};
    vec![
        funcao_de_modulo("tenta", "titan_contas::limite::tenta", vec![S, I, I], B, Efeitos::RELOGIO),
        funcao_de_modulo("zera", "titan_contas::limite::zera", vec![S], N, Efeitos::NENHUM),
    ]
}

/// A capability `sessao` (T160): a sessão da requisição, num cookie
/// cifrado. Só do servidor, e com o efeito `sessao`, que a deixa fora do
/// componente e do valor inicial de uma variável de módulo.
fn sessao_functions() -> Vec<CapabilityFn> {
    fn f(titan_name: &'static str, rust_path: &'static str, params: Vec<Type>, rettype: Type) -> CapabilityFn {
        CapabilityFn {
            titan_name,
            receiver: None,
            rust_path,
            params: Box::leak(params.into_boxed_slice()),
            rettype,
            efeitos: Efeitos::SESSAO,
        }
    }
    use Type::{Nil as N, String as S};
    let opcional = || Type::Option { base: Box::new(Type::String) };
    vec![
        f("le", "titan_web::sessao::le", vec![S], opcional()),
        f("define", "titan_web::sessao::define", vec![S, S], N),
        f("remove", "titan_web::sessao::remove", vec![S], N),
        f("limpa", "titan_web::sessao::limpa", vec![], N),
        f("renova", "titan_web::sessao::renova", vec![], N),
        f("token_csrf", "titan_web::sessao::token_csrf", vec![], S),
        f("avisa", "titan_web::sessao::avisa", vec![S], N),
        f("aviso", "titan_web::sessao::aviso", vec![], opcional()),
        f("erro", "titan_web::sessao::erro", vec![S], opcional()),
        f("enviado", "titan_web::sessao::enviado", vec![S], opcional()),
        // T171: o login. `entra(id, versao, lembrar)`, `sai()`, e o que foi
        // gravado: `usuario()` (o id, ou `nil`) e `versao()`.
        f("entra", "titan_web::sessao::entra", vec![Type::Integer, Type::Integer, Type::Boolean], N),
        f("sai", "titan_web::sessao::sai", vec![], N),
        f("usuario", "titan_web::sessao::usuario", vec![], Type::Option { base: Box::new(Type::Integer) }),
        f("versao", "titan_web::sessao::versao", vec![], Type::Integer),
    ]
}

/// A capability `web` (Titan Web, T127): os tipos opacos da requisição e da
/// resposta, e as funções que montam uma resposta explícita. Só existe no
/// alvo Rust: é o servidor.
const WEB_OPAQUE_TYPES: &[OpaqueType] = &[
    OpaqueType {
        titan_name: "Requisicao",
        rust_path: "titan_web::Requisicao",
    },
    OpaqueType {
        titan_name: "Resposta",
        rust_path: "titan_web::Resposta",
    },
    // T175: um arquivo enviado, num campo de record (`multipart/form-data`).
    OpaqueType {
        titan_name: "Arquivo",
        rust_path: "titan_web::Arquivo",
    },
];

fn web_resposta() -> Type {
    Type::Opaque {
        module: "web".to_string(),
        name: "Resposta".to_string(),
        rust_path: "titan_web::Resposta".to_string(),
    }
}

fn web_arquivo() -> Type {
    Type::Opaque {
        module: "web".to_string(),
        name: "Arquivo".to_string(),
        rust_path: "titan_web::Arquivo".to_string(),
    }
}

fn web_functions() -> Vec<CapabilityFn> {
    fn funcao(titan_name: &'static str, rust_path: &'static str, params: Vec<Type>) -> CapabilityFn {
        CapabilityFn {
            titan_name,
            receiver: None,
            rust_path,
            params: Box::leak(params.into_boxed_slice()),
            rettype: web_resposta(),
            efeitos: Efeitos::NENHUM,
        }
    }
    fn metodo(
        receiver: &'static str,
        titan_name: &'static str,
        rust_path: &'static str,
        params: Vec<Type>,
        rettype: Type,
    ) -> CapabilityFn {
        CapabilityFn {
            titan_name,
            receiver: Some(receiver),
            rust_path,
            params: Box::leak(params.into_boxed_slice()),
            rettype,
            efeitos: Efeitos::NENHUM,
        }
    }
    let texto_opcional = || Type::Option {
        base: Box::new(Type::String),
    };
    vec![
        funcao("texto", "titan_web::texto", vec![Type::String]),
        funcao("html", "titan_web::html", vec![Type::String]),
        funcao("json", "titan_web::json", vec![Type::Integer, Type::String]),
        funcao("resposta", "titan_web::resposta", vec![Type::Integer, Type::String]),
        funcao("redireciona", "titan_web::redireciona", vec![Type::String]),
        funcao("status", "titan_web::status", vec![Type::Integer]),
        // T174: o 403 da autorização, com a página de erro na web.
        funcao("proibido", "titan_web::proibido", vec![]),
        // T173: o destino de um `volta` que veio de fora, só se for deste
        // site (senão, `/`): o redirecionamento aberto não passa.
        CapabilityFn {
            titan_name: "caminho_local",
            receiver: None,
            rust_path: "titan_web::caminho_local_ou_inicio",
            params: Box::leak(Box::new([Type::String])),
            rettype: Type::String,
            efeitos: Efeitos::NENHUM,
        },
        // T181: o endereço inteiro de uma página, para um link num e-mail.
        funcao_de_modulo("url", "titan_web::url", vec![Type::String], Type::String, Efeitos::NENHUM),
        // T164: um erro de campo que só o controlador sabe (já existe, não
        // pertence a quem envia): o 422 dos erros do record, e num
        // formulário a volta à página com os erros (o PRG da T162).
        funcao(
            "invalido",
            "titan_web::invalido",
            vec![Type::Map { keys: Box::new(Type::String), values: Box::new(Type::String) }],
        ),
        metodo(
            "Resposta",
            "define_cabecalho",
            "titan_web::resposta_define_cabecalho",
            vec![Type::String, Type::String],
            Type::Nil,
        ),
        metodo("Resposta", "status", "titan_web::resposta_status", vec![], Type::Integer),
        metodo("Requisicao", "metodo", "titan_web::req_metodo", vec![], Type::String),
        metodo("Requisicao", "caminho", "titan_web::req_caminho", vec![], Type::String),
        metodo(
            "Requisicao",
            "cabecalho",
            "titan_web::req_cabecalho",
            vec![Type::String],
            texto_opcional(),
        ),
        metodo(
            "Requisicao",
            "query",
            "titan_web::req_query",
            vec![Type::String],
            texto_opcional(),
        ),
        metodo("Requisicao", "corpo", "titan_web::req_corpo", vec![], Type::String),
        metodo("Requisicao", "id", "titan_web::req_id", vec![], Type::String),
        // T170: o endereço do cliente (pelos proxies de `TITAN_PROXIES`) e o
        // token do `Authorization: Bearer`.
        metodo("Requisicao", "ip", "titan_web::req_ip", vec![], Type::String),
        metodo("Requisicao", "bearer", "titan_web::req_bearer", vec![], texto_opcional()),
        // T175: o arquivo enviado. O tipo é o dos bytes; o nome é o que o
        // cliente mandou, limpo, só para mostrar.
        metodo("Arquivo", "nome", "titan_web::arquivo::arquivo_nome", vec![], Type::String),
        metodo("Arquivo", "tipo", "titan_web::arquivo::arquivo_tipo", vec![], Type::String),
        metodo("Arquivo", "tamanho", "titan_web::arquivo::arquivo_tamanho", vec![], Type::Integer),
        metodo("Arquivo", "texto", "titan_web::arquivo::arquivo_texto", vec![], texto_opcional()),
    ]
}

/// Busca um módulo de capability pelo nome usado em `import`.
pub fn lookup_module(titan_name: &str) -> Option<&'static Capability> {
    CAPABILITIES.iter().find(|c| c.titan_name == titan_name)
}

/// Lista os nomes de todos os módulos disponíveis, na ordem da tabela — usada
/// para compor a mensagem de erro de capability inexistente ("disponíveis:
/// ..."). Sem a `teste`, que um módulo do programa não importa.
pub fn available_module_names() -> Vec<&'static str> {
    CAPABILITIES.iter().map(|c| c.titan_name).filter(|n| *n != TESTE).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_OPAQUE: OpaqueType = OpaqueType {
        titan_name: "DataFrame",
        rust_path: "titan_data::DataFrame",
    };

    const FAKE_FUNCTIONS: &[CapabilityFn] = &[
        CapabilityFn {
            titan_name: "read_csv",
            receiver: None,
            rust_path: "titan_data::read_csv",
            params: &[Type::String],
            rettype: Type::Opaque {
                module: String::new(),
                name: String::new(),
                rust_path: String::new(),
            },
            efeitos: Efeitos::NENHUM,
        },
        CapabilityFn {
            titan_name: "soma",
            receiver: Some("DataFrame"),
            rust_path: "titan_data::soma",
            params: &[Type::String],
            rettype: Type::Float,
            efeitos: Efeitos::NENHUM,
        },
    ];

    const FAKE_CAPABILITY: Capability = Capability {
        titan_name: "data",
        crate_name: "titan-data",
        crate_path: "crates/titan-data",
        opaque_types: std::slice::from_ref(&FAKE_OPAQUE),
        functions: FAKE_FUNCTIONS,
    };

    #[test]
    fn encontra_tipo_opaco_por_nome() {
        assert!(FAKE_CAPABILITY.find_opaque("DataFrame").is_some());
        assert!(FAKE_CAPABILITY.find_opaque("Series").is_none());
    }

    #[test]
    fn encontra_funcao_de_modulo_por_nome() {
        let f = FAKE_CAPABILITY
            .find_function("read_csv")
            .expect("read_csv deveria existir");
        assert_eq!(f.rust_path, "titan_data::read_csv");
        // `soma` é método, não função de módulo — não deve aparecer aqui.
        assert!(FAKE_CAPABILITY.find_function("soma").is_none());
    }

    #[test]
    fn encontra_metodo_por_tipo_receptor_e_nome() {
        let m = FAKE_CAPABILITY
            .find_method("DataFrame", "soma")
            .expect("soma deveria existir para DataFrame");
        assert_eq!(m.rust_path, "titan_data::soma");
        // Tipo receptor errado não encontra o método.
        assert!(FAKE_CAPABILITY.find_method("Series", "soma").is_none());
        // `read_csv` é função de módulo, não método.
        assert!(
            FAKE_CAPABILITY
                .find_method("DataFrame", "read_csv")
                .is_none()
        );
    }

    #[test]
    fn lookup_module_por_nome_titan() {
        // `data` é o stub real que o checker (T38) já enxerga; T41 é quem
        // acrescenta o crate de verdade por trás dele.
        assert!(lookup_module("data").is_some());
        assert!(lookup_module("inexistente").is_none());
    }

    #[test]
    fn capability_inexistente_reporta_lista_de_disponiveis() {
        // Mesma função de listagem que o checker (T38) usa para montar a
        // mensagem de erro "capability 'foo' não existe; disponíveis: ...".
        assert_eq!(
            available_module_names(),
            vec![
                "data", "texto", "io", "tempo", "decimal", "json", "web", "sessao", "senha", "token",
                "limite", "arquivos", "email", "cache", "idioma", "formata", "oidc"
            ]
        );
    }

    #[test]
    fn web_expoe_requisicao_resposta_e_os_metodos_por_receptor() {
        // T127: os dois tipos opacos, as funções que montam a resposta e os
        // métodos de cada tipo, sem efeitos (o servidor é quem espera).
        let web = lookup_module("web").expect("módulo web deveria existir");
        assert_eq!(web.crate_name, "titan-web");
        assert!(web.find_opaque("Requisicao").is_some());
        assert!(web.find_opaque("Resposta").is_some());
        let json = web.find_function("json").expect("web.json");
        assert_eq!(json.params, &[Type::Integer, Type::String]);
        assert!(matches!(&json.rettype, Type::Opaque { name, .. } if name == "Resposta"));
        // `status` é função (`web.status(204)`) e método (`r.status()`).
        assert!(web.find_function("status").is_some());
        assert_eq!(web.find_method("Resposta", "status").map(|m| &m.rettype), Some(&Type::Integer));
        let cabecalho = web.find_method("Requisicao", "cabecalho").expect("req.cabecalho");
        assert!(matches!(&cabecalho.rettype, Type::Option { base } if **base == Type::String));
        assert!(web.find_method("Resposta", "cabecalho").is_none());
        assert!(web.functions.iter().all(|f| f.efeitos == Efeitos::NENHUM));
    }

    #[test]
    fn lookup_module_texto_por_nome_titan() {
        // Módulo real da T53: só funções, sem tipo opaco.
        let texto = lookup_module("texto").expect("módulo texto deveria existir");
        assert!(texto.opaque_types.is_empty());
        assert!(texto.find_function("byte").is_some());
        assert!(texto.find_function("sub").is_some());
        assert!(texto.find_function("para_inteiro").is_some());
        assert!(texto.find_function("de_inteiro").is_some());
        assert!(texto.find_function("tamanho").is_some());
    }

    #[test]
    fn lookup_module_io_por_nome_titan() {
        // Módulo real da T54: só funções, sem tipo opaco.
        let io = lookup_module("io").expect("módulo io deveria existir");
        assert!(io.opaque_types.is_empty());
        assert!(io.find_function("ler_arquivo").is_some());
        assert!(io.find_function("escrever_arquivo").is_some());
    }

    #[test]
    fn membro_inexistente_no_modulo_fake_e_reportado() {
        assert!(FAKE_CAPABILITY.find_function("inexistente").is_none());
        assert!(
            FAKE_CAPABILITY
                .find_method("DataFrame", "inexistente")
                .is_none()
        );
    }

    #[test]
    fn tempo_tem_os_dois_efeitos() {
        let tempo = lookup_module("tempo").expect("módulo tempo deveria existir");
        let esperar = tempo.find_function("esperar").expect("esperar");
        assert_eq!(esperar.efeitos, Efeitos::ASSINCRONO_FALIVEL);
        let duracao = tempo.find_function("duracao_ms").expect("duracao_ms");
        assert_eq!(duracao.efeitos, Efeitos::FALIVEL);
        // T147: só o relógio tem efeito entre as funções de data.
        for f in tempo.functions {
            let esperado = match f.titan_name {
                "esperar" => Efeitos::ASSINCRONO_FALIVEL,
                "duracao_ms" => Efeitos::FALIVEL,
                "agora" | "hoje" => Efeitos::RELOGIO,
                _ => Efeitos::NENHUM,
            };
            assert_eq!(f.efeitos, esperado, "{}", f.titan_name);
        }
        // As capabilities de antes continuam puras: é o que mantém o Rust
        // dos `examples/` igual ao de antes da T116.
        for nome in ["data", "texto", "io"] {
            let c = lookup_module(nome).unwrap();
            assert!(c.functions.iter().all(|f| f.efeitos.nenhum()), "{nome}");
        }
    }
}
