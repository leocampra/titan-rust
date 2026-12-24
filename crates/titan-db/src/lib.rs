//! O banco do Titan Web (T149): um pool por dialeto sobre o sqlx, a árvore
//! de consulta e o SQL de Postgres, MySQL e SQLite.
//!
//! O código que o `titanc` gera para um `modelo` declara a [`Tabela`] e monta
//! [`Consulta`], [`Insercao`], [`Atualizacao`] e [`Exclusao`]; daqui sai o
//! SQL do banco da conexão, com todo valor como parâmetro, e as linhas voltam
//! como [`Valor`]es dos tipos do Titan. O que muda de banco para banco:
//!
//! | | Postgres | MySQL | SQLite |
//! |---|---|---|---|
//! | nome | `"x"` | `` `x` `` | `"x"` |
//! | parâmetro | `$1` | `?` | `?` |
//! | id gerado | `RETURNING` | `LAST_INSERT_ID` | `RETURNING` |
//! | `boolean` | `BOOLEAN` | `TINYINT(1)` | `INTEGER` |
//! | `decimal` | `NUMERIC(28, c)` | `DECIMAL(28, c)` | inteiro escalado |
//! | `data` | `DATE` | `DATE` | texto ISO |
//! | `data_hora` | `TIMESTAMPTZ(3)` | `DATETIME(3)` em UTC | milissegundos |
//! | `contem` | `LIKE ... ESCAPE '!'` | `LIKE ... ESCAPE '!'` | `GLOB` |
//! | `procura` | `~` | `REGEXP_LIKE` | `GLOB` |
//!
//! O texto compara byte a byte nos três, e o decimal com mais casas do que a
//! coluna é erro nos três (o Postgres e o MySQL arredondariam calados).

#[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
compile_error!("o titan-db precisa de ao menos um banco: as features sqlite, postgres ou mysql.");

mod banco;
mod consulta;
mod dialeto;
mod executa;
pub mod fila;
mod migracao;
mod tipos;
mod transacao;

pub use banco::{Banco, Linha, POOL_PADRAO};
pub use consulta::{
    Alvo, Atualizacao, Comparacao, Consulta, Exclusao, Expr, Funcao, Insercao, Item, Ordem,
    Selecao, Sql,
};
pub use dialeto::Parte;
pub use executa::{
    Carga, Chave, ChaveEstrangeira, DeValor, JA_EXISTE, Ligacao, Modelo, ParaValor, TEM_DEPENDENTES,
    abre, responde, agregado, agregado_em, atualizar, atualizar_em, banco, buscar, buscar_em,
    carrega_muitos_para_muitos, carrega_pertence_a, carrega_tem_muitos, coluna_do_unico, contar,
    contar_em, criar, criar_em, desligar, desligar_em, excluir, excluir_em, excluir_todos,
    excluir_todos_em, existe, existe_em, ligar, ligar_em, primeiro, primeiro_em, proximo, salvar,
    salvar_em, selecionar, selecionar_em, texto_da_variante, todos, todos_em, variante_desconhecida,
};
pub use migracao::{Estado, Migracao, aplicar_em, confere_migracoes, estado_em, pendentes, reverter_em, sql_de};
pub use tipos::{Coluna, Param, Tabela, Valor};

/// `./app migracao ...` (T153).
pub use migracao::{comando as comando_de_migracao, comando_com_fila as comando_de_migracao_com_fila, confere_fila};
pub use titan_esquema::{Dialeto, TipoDb};
pub use transacao::{Aberta, em_transacao, transacao, transacao_em};

/// O que deu errado no banco, já em português.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErroDeBanco {
    /// A URL, o pool, um driver que não entrou no build.
    Configuracao(String),
    /// Um valor que não cabe na coluna, ou uma consulta mal montada.
    Valor(String),
    /// A violação de um índice único. `restricao` é o nome dele, quando o
    /// banco diz (a T151 traduz para o campo).
    Unico {
        restricao: Option<String>,
        mensagem: String,
    },
    /// A violação de uma chave estrangeira.
    Referencia { mensagem: String },
    /// O registro não passou (T151): as regras do modelo antes de gravar,
    /// ou o `unico` já traduzido para o campo. Vira o erro com campos do
    /// runtime, que a rota responde com 422.
    Invalido {
        modelo: String,
        campos: std::collections::BTreeMap<String, String>,
    },
    /// O resto: a conexão caiu, o SQL falhou.
    Banco(String),
}

impl std::fmt::Display for ErroDeBanco {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErroDeBanco::Configuracao(m) | ErroDeBanco::Valor(m) => write!(f, "{m}"),
            ErroDeBanco::Unico { mensagem, .. } => {
                write!(f, "valor repetido num campo único: {mensagem}")
            }
            ErroDeBanco::Referencia { mensagem } => {
                write!(f, "referência a um registro que não existe: {mensagem}")
            }
            ErroDeBanco::Invalido { modelo, campos } => write!(
                f,
                "{}",
                titan_runtime::Erro::invalido(modelo, campos.clone()).mensagem
            ),
            ErroDeBanco::Banco(m) => write!(f, "erro do banco: {m}"),
        }
    }
}

impl std::error::Error for ErroDeBanco {}

impl ErroDeBanco {
    pub(crate) fn do_sqlx(e: sqlx::Error) -> ErroDeBanco {
        match e {
            sqlx::Error::Database(e) => {
                let mensagem = e.message().to_string();
                match e.kind() {
                    sqlx::error::ErrorKind::UniqueViolation => ErroDeBanco::Unico {
                        restricao: e.constraint().map(str::to_string),
                        mensagem,
                    },
                    sqlx::error::ErrorKind::ForeignKeyViolation => {
                        ErroDeBanco::Referencia { mensagem }
                    }
                    _ => ErroDeBanco::Banco(mensagem),
                }
            }
            sqlx::Error::PoolTimedOut => ErroDeBanco::Banco(
                "nenhuma conexão livre no pool a tempo (TITAN_BANCO_POOL).".into(),
            ),
            sqlx::Error::Configuration(e) => {
                ErroDeBanco::Configuracao(format!("URL do banco inválida: {e}"))
            }
            outro => ErroDeBanco::Banco(outro.to_string()),
        }
    }
}
