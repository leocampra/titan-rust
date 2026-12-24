//! As tarefas em segundo plano (T178) e o agendador (T179) do Titan Web.
//!
//! O bloco `tarefas` do módulo principal vira uma tabela de [`Tarefa`]s, e
//! `tarefa("nome", args)` vira [`poe`]: uma linha na fila do banco
//! ([`titan_db::fila`]), na transação da requisição. Se a requisição
//! falhar, a tarefa nunca existiu.
//!
//! Os trabalhadores ([`trabalha`]) rodam no processo do servidor
//! (`TITAN_TRABALHADORES`, 1 se não dito; 0 deixa só o servidor) ou em
//! `./app trabalhar`. Cada um toma uma tarefa vencida por vez, e a tarefa
//! roda protegida como uma requisição: o erro de execução não derruba o
//! processo. Se ela escreve no banco, o que ela gravou e a saída dela da
//! fila são uma transação só.
//!
//! **Uma tarefa pode rodar mais de uma vez.** O que está fora do banco (um
//! e-mail que saiu) não volta quando ela falha depois.
//!
//! O agendador roda junto com os trabalhadores. Cada vez de uma tarefa
//! agendada é tomada por uma réplica só. Se ninguém estava no ar na hora,
//! ela roda ao voltar, uma vez, por mais vezes que tenha perdido.

mod agenda;

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use agenda::Quando;
use titan_db::Banco;
pub use titan_db::fila::Tomada;
use titan_db::fila::{self, Depois};
use tokio::sync::Notify;

/// Quanto um trabalhador sem nada a fazer espera para olhar a fila de novo.
/// A tarefa posta por este processo o acorda antes.
const OLHA_A_CADA: Duration = Duration::from_secs(1);

/// De quanto em quanto tempo quem trabalha renova o prazo da tarefa.
const RENOVA_A_CADA: Duration = Duration::from_millis(fila::PRAZO_MS as u64 / 3);

/// A espera depois de um erro do banco.
const DEPOIS_DO_ERRO: Duration = Duration::from_secs(5);

/// O maior sono do agendador: o relógio do computador pode ser acertado
/// enquanto ele dorme.
const SONO_MAXIMO: Duration = Duration::from_secs(60);

/// O resultado de uma tarefa: o erro de execução, ou o que a função e a
/// saída da fila deram.
pub type Resultado = Result<Result<(), titan_runtime::Erro>, String>;

/// Uma tarefa em andamento.
pub type Andamento = Pin<Box<dyn Future<Output = Resultado> + Send>>;

/// Uma tarefa do programa: a entrada do bloco `tarefas`.
#[derive(Clone, Copy)]
pub struct Tarefa {
    pub nome: &'static str,
    pub quando: Quando,
    /// Lê os argumentos, chama a função e, se der certo, [`conclui`].
    pub roda: fn(Tomada) -> Andamento,
}

/// Acorda um trabalhador deste processo.
static ACORDA: Notify = Notify::const_new();

fn agora() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64)
}

/// `tarefa("nome", args)`: põe a tarefa na fila. `argumentos` é a lista
/// JSON deles.
pub async fn poe(nome: &str, argumentos: String) -> Result<(), titan_runtime::Erro> {
    fila::poe_em(titan_db::banco().await?, nome, &argumentos, agora()).await?;
    // O trabalhador só acha a tarefa depois da confirmação da transação.
    if !titan_web::ao_fim::se_confirmar(async { ACORDA.notify_one() }) {
        ACORDA.notify_one();
    }
    Ok(())
}

/// Os argumentos de uma tarefa, na tupla dos parâmetros da função.
pub fn argumentos<T: titan_json::serde::de::DeserializeOwned>(t: &Tomada) -> Result<T, titan_runtime::Erro> {
    titan_json::decodifica(&t.argumentos).map_err(|e| {
        titan_runtime::Erro::novo(format!("os argumentos na fila não servem para a tarefa: {}", e.mensagem))
    })
}

/// O fim da tarefa que deu certo, na transação dela.
pub async fn conclui(t: &Tomada) -> Result<(), titan_runtime::Erro> {
    Ok(fila::conclui_em(titan_db::banco().await?, t).await?)
}

/// `TITAN_TRABALHADORES`: quantos rodam no processo do servidor.
fn trabalhadores_do_ambiente() -> Result<usize, String> {
    match std::env::var("TITAN_TRABALHADORES") {
        Err(_) => Ok(1),
        Ok(s) => s.trim().parse().ok().filter(|n| *n <= 256).ok_or_else(|| {
            format!("TITAN_TRABALHADORES é quantas tarefas rodam ao mesmo tempo (0 a 256), e é '{s}'.")
        }),
    }
}

/// Ao subir: a fila está no banco, e o ambiente faz sentido.
pub async fn confere() -> Result<(), String> {
    trabalhadores_do_ambiente()?;
    agenda::fuso_do_ambiente()?;
    titan_db::confere_fila().await
}

/// Os trabalhadores do processo do servidor, até a parada.
pub async fn trabalha(tarefas: &'static [Tarefa]) {
    // O `confere` já recusou o valor errado.
    roda_trabalhadores(tarefas, trabalhadores_do_ambiente().unwrap_or(1)).await;
}

/// Os de `./app trabalhar`: ao menos um.
pub async fn trabalha_so(tarefas: &'static [Tarefa]) {
    roda_trabalhadores(tarefas, trabalhadores_do_ambiente().unwrap_or(1).max(1)).await;
}

async fn roda_trabalhadores(tarefas: &'static [Tarefa], quantos: usize) {
    if quantos == 0 {
        return;
    }
    let b = match titan_db::banco().await {
        Ok(b) => b,
        Err(e) => return titan_web::registra_aviso(&format!("as tarefas não rodam: {e}")),
    };
    let mut todos = tokio::task::JoinSet::new();
    for _ in 0..quantos {
        todos.spawn(trabalhador(b, tarefas));
    }
    if tarefas.iter().any(|t| t.quando != Quando::Fila) {
        todos.spawn(agendador(b, tarefas));
    }
    while todos.join_next().await.is_some() {}
}

/// Quanto o relógio pode ter voltado entre a tarefa entrar na fila e o teste
/// a rodar (o de uma máquina virtual volta segundos num ajuste). Menos que a
/// espera de uma tarefa que falhou, que o teste não roda.
const FOLGA_DO_RELOGIO_MS: i64 = 10_000;

/// Roda agora o que está na fila e devolve quantas rodou (T189, o
/// `teste.roda_tarefas()`): também as que estas põem. A que falha encerra
/// com o nome e o motivo, em vez de ficar para outra tentativa.
pub async fn roda_a_fila(tarefas: &'static [Tarefa]) -> Result<i64, String> {
    let b = titan_db::banco().await.map_err(|e| e.to_string())?;
    let nomes: Vec<&str> = tarefas.iter().map(|t| t.nome).collect();
    let mut rodadas = 0;
    while let Some(tomada) =
        fila::toma_em(b, &nomes, agora() + FOLGA_DO_RELOGIO_MS).await.map_err(|e| e.to_string())?
    {
        let nome = tomada.nome.clone();
        roda_uma(b, tarefas, tomada).await.map_err(|e| format!("a tarefa '{nome}' falhou: {e}"))?;
        rodadas += 1;
    }
    Ok(rodadas)
}

/// Um trabalhador: uma tarefa por vez, até a parada. A que está em
/// andamento termina.
async fn trabalhador(b: &'static Banco, tarefas: &'static [Tarefa]) {
    let nomes: Vec<&str> = tarefas.iter().map(|t| t.nome).collect();
    let mut parada = std::pin::pin!(titan_web::parada());
    loop {
        let espera = match fila::toma_em(b, &nomes, agora()).await {
            Ok(Some(tomada)) => {
                // Pode haver mais: outro trabalhador parado ajuda.
                ACORDA.notify_one();
                // A falha já foi ao log e à fila.
                let _ = roda_uma(b, tarefas, tomada).await;
                Duration::ZERO
            }
            Ok(None) => OLHA_A_CADA,
            Err(e) => {
                titan_web::registra_aviso(&format!("a fila de tarefas não respondeu: {e}"));
                DEPOIS_DO_ERRO
            }
        };
        tokio::select! {
            biased;
            () = &mut parada => return,
            () = tokio::time::sleep(espera) => {}
            () = ACORDA.notified(), if espera == OLHA_A_CADA => {}
        }
    }
}

/// Roda uma tarefa tomada, registra o desfecho e o devolve.
async fn roda_uma(b: &'static Banco, tarefas: &'static [Tarefa], t: Tomada) -> Result<(), String> {
    let Some(tarefa) = tarefas.iter().find(|x| x.nome == t.nome) else {
        return Ok(());
    };
    let inicio = std::time::Instant::now();
    let resultado = if t.tentativa > fila::TENTATIVAS {
        // As outras acabaram sem registrar a falha: o processo morreu nelas.
        Err("o processo parou no meio desta tarefa em todas as tentativas.".to_string())
    } else {
        let renovacao = tokio::spawn(renova(b, t.clone()));
        let (resultado, pendentes) = titan_web::ao_fim::escopo((tarefa.roda)(t.clone())).await;
        renovacao.abort();
        pendentes.conclui(matches!(resultado, Ok(Ok(())))).await;
        resultado
    };
    let ms = (inicio.elapsed().as_secs_f64() * 100_000.0).round() / 100.0;
    let erro = match resultado {
        Ok(Ok(())) => {
            titan_web::registra_tarefa("info", &t.nome, t.id, t.tentativa, &[("ms", ms.into())]);
            return Ok(());
        }
        Ok(Err(e)) => e.mensagem,
        Err(mensagem) => mensagem,
    };
    let (nivel, depois) = match fila::falha_em(b, &t, &erro, agora()).await {
        Ok(Depois::TentaEm(ms)) => ("aviso", format!("tenta de novo em {} s", ms / 1000)),
        Ok(Depois::Desistiu) => ("erro", "desistiu; a tarefa fica em titan_tarefas, com o erro".to_string()),
        Ok(Depois::DeOutro) => ("aviso", "outro trabalhador já tem a tarefa".to_string()),
        Err(e) => ("aviso", format!("a falha não foi gravada ({e}); tenta de novo quando o prazo vencer")),
    };
    titan_web::registra_tarefa(
        nivel,
        &t.nome,
        t.id,
        t.tentativa,
        &[("ms", ms.into()), ("erro", erro.clone().into()), ("depois", depois.into())],
    );
    Err(erro)
}

/// Empurra o prazo enquanto a tarefa roda. Um erro do banco não para a
/// tarefa: a volta seguinte tenta de novo.
async fn renova(b: &'static Banco, t: Tomada) {
    loop {
        tokio::time::sleep(RENOVA_A_CADA).await;
        if let Ok(false) = fila::renova_em(b, &t, agora()).await {
            return;
        }
    }
}

/// Põe na fila as tarefas agendadas, cada uma na sua hora.
async fn agendador(b: &'static Banco, tarefas: &'static [Tarefa]) {
    let fuso = match agenda::fuso_do_ambiente() {
        Ok(f) => f,
        Err(m) => return titan_web::registra_aviso(&m),
    };
    let agendadas: Vec<&Tarefa> = tarefas.iter().filter(|t| t.quando != Quando::Fila).collect();
    // A última vez que este processo já tratou, para não ir ao banco à toa.
    let mut tratadas: Vec<Option<i64>> = vec![None; agendadas.len()];
    let mut parada = std::pin::pin!(titan_web::parada());
    loop {
        let agora_ms = agora();
        let mut sono = SONO_MAXIMO;
        for (tarefa, tratada) in agendadas.iter().zip(&mut tratadas) {
            let Some((ultima, proxima)) = tarefa.quando.vezes(agora_ms, &fuso) else {
                continue;
            };
            sono = sono.min(Duration::from_millis((proxima - agora_ms).max(1) as u64));
            if *tratada == Some(ultima) {
                continue;
            }
            match fila::agenda_em(b, tarefa.nome, ultima, agora_ms).await {
                Ok(posta) => {
                    *tratada = Some(ultima);
                    if posta {
                        ACORDA.notify_one();
                    }
                }
                Err(e) => {
                    titan_web::registra_aviso(&format!("o agendador não gravou a vez de '{}': {e}", tarefa.nome));
                    sono = sono.min(DEPOIS_DO_ERRO);
                }
            }
        }
        tokio::select! {
            biased;
            () = &mut parada => return,
            () = tokio::time::sleep(sono) => {}
        }
    }
}
