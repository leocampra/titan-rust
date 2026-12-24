//! O erro de uma requisição não derruba o servidor (T127).
//!
//! O `titan_runtime::abortar` do modo servidor sobe como `panic` (com carga
//! [`titan_runtime::ErroDeExecucao`]); [`protegido`] o apanha no futuro do
//! controlador e devolve a mensagem, para o handler responder 500 e, se a
//! requisição usava o estado, devolvê-lo ao que era antes dela.

use std::any::Any;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::task::{Context, Poll};

/// Roda `futuro` apanhando um `panic`: `Ok` com o resultado, ou `Err` com a
/// mensagem — a do `abortar` do Titan, ou a de um `panic` do Rust.
///
/// `AssertUnwindSafe` é seguro aqui porque quem segura dado compartilhado
/// (o estado do programa) o restaura depois de um `Err`; nada mais
/// sobrevive à requisição.
pub async fn protegido<F: Future>(futuro: F) -> Result<F::Output, String> {
    Protegido(Box::pin(futuro)).await
}

struct Protegido<F: Future>(Pin<Box<F>>);

impl<F: Future> Future for Protegido<F> {
    type Output = Result<F::Output, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let futuro = self.0.as_mut();
        match std::panic::catch_unwind(AssertUnwindSafe(move || futuro.poll(cx))) {
            Ok(Poll::Ready(valor)) => Poll::Ready(Ok(valor)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(carga) => Poll::Ready(Err(mensagem_do_panico(carga.as_ref()))),
        }
    }
}

/// O texto de um `panic`: a mensagem do `abortar`, ou a do Rust.
pub(crate) fn mensagem_do_panico(carga: &(dyn Any + Send)) -> String {
    if let Some(erro) = carga.downcast_ref::<titan_runtime::ErroDeExecucao>() {
        erro.0.clone()
    } else if let Some(texto) = carga.downcast_ref::<&str>() {
        format!("pânico: {texto}")
    } else if let Some(texto) = carga.downcast_ref::<String>() {
        format!("pânico: {texto}")
    } else {
        "pânico sem mensagem".to_string()
    }
}

/// Roda um controlador que usa o estado do programa (T126): sob o lock (uma
/// requisição com estado por vez) e protegido. Se ele falhar — erro falível
/// ou de execução —, o estado volta ao que era antes da requisição, e a
/// próxima não vê nada pela metade.
///
/// O custo é uma cópia do estado por requisição que o usa; as que não usam
/// não pagam nem o lock.
pub async fn com_estado<S: Clone, T>(
    estado: &crate::Compartilhado<S>,
    controlador: impl AsyncFnOnce(&mut S) -> Result<T, titan_runtime::Erro>,
) -> Result<Result<T, titan_runtime::Erro>, String> {
    let mut guarda = estado.lock().await;
    let antes = guarda.clone();
    let resultado = protegido(controlador(&mut guarda)).await;
    if !matches!(resultado, Ok(Ok(_))) {
        *guarda = antes;
    }
    resultado
}
