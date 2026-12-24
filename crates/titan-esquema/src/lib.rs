//! O esquema do banco do Titan Web (T153), sem conexão.
//!
//! O `titanc` e a CLI usam esta crate para comparar os modelos com as
//! migrações e gravar a próxima; o `titan-db`, para aplicá-las. Tudo o que
//! decide o esquema mora aqui, num lugar só:
//!
//! - o [`Dialeto`] e o [`TipoDb`] (o `titan-db` os reexporta);
//! - o [`Esquema`]: tabelas, colunas, chave e índices;
//! - as [`Operacao`]es de uma migração, cada uma com a sua inversa, e o
//!   replay ([`Operacao::aplica`]), que confere o que cada uma pede;
//! - o arquivo TOML de uma migração ([`le_migracao`], [`escreve_migracao`]);
//! - a [`diferenca`] entre o estado das migrações e os modelos;
//! - o DDL de cada banco ([`sql`]), com a recriação de tabela no SQLite;
//! - o conjunto de migrações de um projeto ([`le_migracoes`]).

mod arquivo;
mod ddl;
mod diferenca;
mod dialeto;
mod esquema;
mod migracoes;
mod operacao;

pub use arquivo::{escreve_migracao, le_migracao};
pub use ddl::{sql, sql_da_migracao};
pub use diferenca::{Diferenca, Padroes, diferenca};
pub use dialeto::{Dialeto, TipoDb};
pub use esquema::{ColunaDef, Esquema, IndiceDef, TabelaDef, nome_de_restricao};
pub use migracoes::{MigracaoLida, acha, confere_nome_de_migracao, le_migracoes, texto_do_sql};
pub use operacao::{Fixo, Operacao, replay};
