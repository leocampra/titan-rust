//! O que fazer quando a requisição acabar (T176): o que está fora do banco
//! — um arquivo guardado, um arquivo a apagar — acompanha a sorte dela.
//!
//! - [`se_desfizer`]: roda se o controlador falhar (a transação do banco é
//!   desfeita, e o que ele guardou fora do banco também tem de sumir);
//! - [`se_confirmar`]: roda se ela der certo (o que se apaga fora do banco
//!   não volta, e por isso só some depois da confirmação).
//!
//! Se o cliente desiste e o futuro da requisição é largado no meio, vale
//! como falha. As ações rodam numa tarefa própria: a desistência do cliente
//! durante elas não as interrompe.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;

type Acao = Pin<Box<dyn Future<Output = ()> + Send>>;

/// As ações registradas durante um [`escopo`].
#[derive(Default)]
pub struct Pendentes {
    se_confirmar: Vec<Acao>,
    se_desfizer: Vec<Acao>,
}

tokio::task_local! {
    static PENDENTES: RefCell<Pendentes>;
}

impl Pendentes {
    /// Roda as ações do desfecho, na ordem em que foram registradas (as de
    /// desfazer, da última para a primeira).
    pub async fn conclui(mut self, deu_certo: bool) {
        let acoes = self.escolhe(deu_certo);
        if !acoes.is_empty() {
            let _ = tokio::spawn(roda(acoes)).await;
        }
    }

    fn escolhe(&mut self, deu_certo: bool) -> Vec<Acao> {
        let confirmar = std::mem::take(&mut self.se_confirmar);
        let desfazer = std::mem::take(&mut self.se_desfizer);
        if deu_certo { confirmar } else { desfazer.into_iter().rev().collect() }
    }
}

/// Largadas sem desfecho: a requisição foi interrompida.
impl Drop for Pendentes {
    fn drop(&mut self) {
        let acoes = self.escolhe(false);
        if !acoes.is_empty()
            && let Ok(executor) = tokio::runtime::Handle::try_current()
        {
            executor.spawn(roda(acoes));
        }
    }
}

async fn roda(acoes: Vec<Acao>) {
    for acao in acoes {
        acao.await;
    }
}

/// Roda `futuro` guardando as ações que ele registrar; quem chama diz o
/// desfecho em [`Pendentes::conclui`].
pub async fn escopo<T>(futuro: impl Future<Output = T>) -> (T, Pendentes) {
    PENDENTES
        .scope(RefCell::new(Pendentes::default()), async move {
            let r = futuro.await;
            (r, PENDENTES.with(|p| std::mem::take(&mut *p.borrow_mut())))
        })
        .await
}

fn registra(por: impl FnOnce(&mut Pendentes)) -> bool {
    PENDENTES.try_with(|p| por(&mut p.borrow_mut())).is_ok()
}

/// `acao` roda se a requisição falhar. `false` fora de um [`escopo`]: não há
/// o que esperar, e a ação é descartada.
pub fn se_desfizer(acao: impl Future<Output = ()> + Send + 'static) -> bool {
    registra(|p| p.se_desfizer.push(Box::pin(acao)))
}

/// `acao` roda quando a requisição der certo. `false` fora de um
/// [`escopo`]: quem chama faz na hora.
pub fn se_confirmar(acao: impl Future<Output = ()> + Send + 'static) -> bool {
    registra(|p| p.se_confirmar.push(Box::pin(acao)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Feito = Arc<Mutex<Vec<&'static str>>>;

    fn anota(feito: &Feito, o_que: &'static str) -> impl Future<Output = ()> + Send + 'static {
        let feito = Arc::clone(feito);
        async move { feito.lock().expect("lock").push(o_que) }
    }

    async fn registra_quatro(feito: Feito) {
        assert!(se_desfizer(anota(&feito, "desfaz 1")));
        assert!(se_confirmar(anota(&feito, "confirma 1")));
        assert!(se_desfizer(anota(&feito, "desfaz 2")));
        assert!(se_confirmar(anota(&feito, "confirma 2")));
    }

    #[tokio::test]
    async fn cada_desfecho_roda_as_suas() {
        for (deu_certo, esperado) in [(true, ["confirma 1", "confirma 2"]), (false, ["desfaz 2", "desfaz 1"])] {
            let feito = Feito::default();
            let ((), pendentes) = escopo(registra_quatro(Arc::clone(&feito))).await;
            assert!(feito.lock().expect("lock").is_empty());
            pendentes.conclui(deu_certo).await;
            assert_eq!(*feito.lock().expect("lock"), esperado);
        }
    }

    #[tokio::test]
    async fn largada_no_meio_vale_como_falha() {
        let feito = Feito::default();
        let copia = Arc::clone(&feito);
        let futuro = escopo(async move {
            registra_quatro(copia).await;
            std::future::pending::<()>().await;
        });
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), futuro).await.is_err());
        for _ in 0..100 {
            if feito.lock().expect("lock").len() == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(*feito.lock().expect("lock"), ["desfaz 2", "desfaz 1"]);
    }

    #[tokio::test]
    async fn fora_de_um_escopo_avisa() {
        assert!(!se_confirmar(async {}));
        assert!(!se_desfizer(async {}));
    }
}
