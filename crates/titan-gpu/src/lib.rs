//! Executor de GPU do Data Runtime do Titan (Fase 6, ADR 0028).
//!
//! É o cudf reescrito em Rust, só no que o Titan precisa: colunas com máscara
//! de nulos na memória do dispositivo ([`column`]), kernels ([`ops`]) e um
//! executor que recebe o plano otimizado do Polars e roda na GPU a parte que
//! sabe executar ([`engine`]), devolvendo a consulta inteira para a CPU
//! quando não sabe. A GPU é acessada por OpenCL, via a interface C da
//! `OpenCL::Compute` ([`sys`], [`device`]).

pub mod column;
pub mod device;
pub mod engine;
pub mod expr;
pub mod ndarray;
pub mod ops;
pub mod residencia;
pub mod sys;

pub use column::{Column, DType, Ordenacao, Table};
pub use engine::{Motor, coletar};

pub use device::{Buffer, Device, Elemento, ErroGpu, InfoDispositivo, Kernel, Resultado, TipoErro};
