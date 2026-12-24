//! O corredor: chama o próprio executável uma vez por teste, tantos ao mesmo
//! tempo quantos são os núcleos, e conta o resultado na ordem dos arquivos.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use titan_runtime::ErroDeExecucao;

use crate::{Programa, Teste};

impl Teste {
    /// `gastos.soma_do_mes`: o nome que se vê e que o filtro procura.
    fn titulo(&self) -> String {
        let modulo = Path::new(self.arquivo).file_stem().and_then(|s| s.to_str()).unwrap_or(self.arquivo);
        format!("{modulo}.{}", self.nome.strip_prefix("teste_").unwrap_or(self.nome))
    }
}

/// Os argumentos com que o corredor chama a si mesmo: rodar um teste, e
/// aplicar as migrações no banco que os outros copiam.
const UM: &str = "--um-teste";
const MIGRA: &str = "--migra-o-banco";
/// Os arquivos da pasta de um processo: o que ele escreveu, a falha dele e o
/// banco.
pub(crate) const SAIDA: &str = "saida";
const RESULTADO: &str = "resultado";
const BANCO: &str = "banco.sqlite";
/// Depois disto, o teste é parado: 60 segundos, ou `TITAN_TESTE_LIMITE`.
static LIMITE: LazyLock<Duration> = LazyLock::new(|| {
    let segundos = std::env::var("TITAN_TESTE_LIMITE").ok().and_then(|v| v.parse().ok()).filter(|s| *s > 0);
    Duration::from_secs(segundos.unwrap_or(60))
});

/// O `main` do executável de testes. Com argumentos, só os testes cujo nome
/// (`gastos.soma_do_mes`) contém algum deles.
pub fn principal(programa: Programa) -> ! {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let codigo = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [UM, indice] => {
            let teste = indice.parse().ok().and_then(|i: usize| programa.testes.get(i));
            let prepara = programa.prepara;
            let _ = crate::PROGRAMA.set(programa);
            roda_um(teste, prepara)
        }
        [MIGRA] => programa.migra.map_or(0, |migra| migra()),
        _ => corre(&programa, &args),
    };
    std::process::exit(codigo);
}

/// No processo filho: roda o teste e deixa o resultado na pasta dele.
fn roda_um(teste: Option<&Teste>, prepara: crate::Prepara) -> ! {
    let (Some(teste), Some(pasta)) = (teste, std::env::var_os(crate::PASTA).map(PathBuf::from)) else {
        eprintln!("'{UM}' é do próprio corredor: rode `titan testar`.");
        std::process::exit(2);
    };
    // Um erro de execução vira um `panic` que se apanha, e não o fim do
    // processo: é o que deixa a mensagem ir para o resultado.
    titan_runtime::ativar_modo_servidor();
    std::panic::set_hook(Box::new(|info| {
        if info.payload().downcast_ref::<ErroDeExecucao>().is_none() {
            eprintln!("{info}");
        }
    }));
    let roda = std::panic::AssertUnwindSafe(|| {
        let executor = tokio::runtime::Builder::new_multi_thread().enable_all().build();
        match executor {
            Ok(e) => e.block_on(async {
                prepara().await.map_err(|e| format!("o programa não subiria: {e}"))?;
                (teste.roda)().await.map_err(|e| format!("o teste parou com o erro: {e}"))
            }),
            Err(e) => Err(format!("não foi possível iniciar o executor: {e}")),
        }
    });
    let resultado = std::panic::catch_unwind(roda).unwrap_or_else(|carga| {
        Err(match carga.downcast::<ErroDeExecucao>() {
            Ok(e) => e.0,
            Err(_) => "o teste parou com um defeito do compilador ou do runtime (veja a saída)".to_string(),
        })
    });
    let (texto, codigo) = match resultado {
        Ok(()) => (String::new(), 0),
        Err(mensagem) => match crate::navegador::ultima_recusa() {
            Some(recusa) => (format!("{mensagem}\n{recusa}"), 1),
            None => (mensagem, 1),
        },
    };
    if let Err(e) = std::fs::write(pasta.join(RESULTADO), texto) {
        eprintln!("não foi possível escrever o resultado: {e}");
        std::process::exit(2);
    }
    // Sem esperar o que o teste deixou em segundo plano.
    std::process::exit(codigo);
}

/// [`Programa::ambiente`].
type Ambiente = &'static [(&'static str, &'static str)];

/// O que se soube de um teste.
struct Resultado {
    /// `None`, passou.
    falha: Option<String>,
    /// O que ele escreveu (o `print` e o log).
    saida: String,
    tempo: Duration,
}

fn corre(programa: &Programa, filtros: &[String]) -> i32 {
    let testes = programa.testes;
    let escolhidos: Vec<usize> = (0..testes.len())
        .filter(|&i| filtros.is_empty() || filtros.iter().any(|f| testes[i].titulo().contains(f.as_str())))
        .collect();
    if escolhidos.is_empty() {
        eprintln!("nenhum teste com esse nome; os que existem:");
        for t in testes {
            eprintln!("  {}", t.titulo());
        }
        return 1;
    }
    let raiz = match Pasta::nova() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("não foi possível criar a pasta dos testes: {e}");
            return 1;
        }
    };
    let inicio = Instant::now();
    // As migrações uma vez só: cada teste começa com uma cópia deste banco.
    let modelo = raiz.0.join("modelo");
    if programa.migra.is_some()
        && let Err(e) = prepara_o_modelo(&modelo, programa.ambiente)
    {
        eprintln!("não foi possível preparar o banco dos testes:\n{e}");
        return 1;
    }
    let proximo = AtomicUsize::new(0);
    let mut prontos: Vec<Option<Resultado>> = escolhidos.iter().map(|_| None).collect();
    let mut mostrados = 0;
    let nucleos = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        let (envia, recebe) = std::sync::mpsc::channel();
        for _ in 0..nucleos.min(escolhidos.len()) {
            let envia = envia.clone();
            let (raiz, modelo, escolhidos, proximo) = (&raiz.0, &modelo, &escolhidos, &proximo);
            s.spawn(move || {
                loop {
                    let n = proximo.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = escolhidos.get(n) else { return };
                    let _ = envia.send((n, roda_no_filho(i, &raiz.join(i.to_string()), modelo, programa.ambiente)));
                }
            });
        }
        drop(envia);
        // Na ordem dos arquivos, cada um assim que os de antes terminam.
        for (n, resultado) in recebe {
            prontos[n] = Some(resultado);
            while let Some(Some(r)) = prontos.get(mostrados) {
                let titulo = testes[escolhidos[mostrados]].titulo();
                match r.falha {
                    None => println!("ok      {titulo} ({})", tempo(r.tempo)),
                    Some(_) => println!("FALHOU  {titulo} ({})", tempo(r.tempo)),
                }
                mostrados += 1;
            }
        }
    });
    let falhas: Vec<(usize, &Resultado)> = escolhidos
        .iter()
        .zip(&prontos)
        .filter_map(|(&i, r)| r.as_ref().filter(|r| r.falha.is_some()).map(|r| (i, r)))
        .collect();
    for (i, r) in &falhas {
        let t = &testes[*i];
        println!("\n---- {} ({}:{})", t.titulo(), t.arquivo, t.linha);
        println!("{}", r.falha.as_deref().unwrap_or_default());
        if !r.saida.trim().is_empty() {
            println!("saída do teste:\n{}", recuada(&r.saida));
        }
    }
    let (total, ruins) = (escolhidos.len(), falhas.len());
    let boas = total - ruins;
    println!(
        "\n{} em {}",
        match ruins {
            0 => format!("{boas} {}", if boas == 1 { "teste passou" } else { "testes passaram" }),
            _ => format!("{ruins} de {total} {}", if ruins == 1 { "falhou" } else { "falharam" }),
        },
        tempo(inicio.elapsed())
    );
    i32::from(ruins > 0)
}

/// Um SQLite vazio com as migrações do projeto, em `modelo`.
fn prepara_o_modelo(modelo: &Path, ambiente: Ambiente) -> Result<(), String> {
    std::fs::create_dir_all(modelo).map_err(|e| e.to_string())?;
    match processo(&[MIGRA], modelo, ambiente).map_err(|e| e.to_string())? {
        Some(s) if s.success() => Ok(()),
        Some(_) => Err(std::fs::read_to_string(modelo.join(SAIDA)).unwrap_or_default().trim_end().to_string()),
        None => Err(format!("as migrações passaram de {} s (TITAN_TESTE_LIMITE muda o limite)", LIMITE.as_secs())),
    }
}

/// A pasta de um teste, com a cópia do banco (e do `-wal`, se ficou um).
fn prepara_a_pasta(pasta: &Path, modelo: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    if !modelo.is_dir() {
        return Ok(());
    }
    for arquivo in std::fs::read_dir(modelo)? {
        let arquivo = arquivo?;
        if arquivo.file_name().to_str().is_some_and(|n| n.starts_with(BANCO)) {
            std::fs::copy(arquivo.path(), pasta.join(arquivo.file_name()))?;
        }
    }
    Ok(())
}

/// Roda o teste `i` num processo só dele, com a pasta `pasta`.
fn roda_no_filho(i: usize, pasta: &Path, modelo: &Path, ambiente: Ambiente) -> Resultado {
    let inicio = Instant::now();
    let falhou = |mensagem: String| Resultado { falha: Some(mensagem), saida: String::new(), tempo: inicio.elapsed() };
    match prepara_a_pasta(pasta, modelo).and_then(|()| processo(&[UM, &i.to_string()], pasta, ambiente)) {
        Err(e) => falhou(format!("não foi possível rodar o teste: {e}")),
        Ok(fim) => {
            let saida = std::fs::read(pasta.join(SAIDA)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let resultado = std::fs::read_to_string(pasta.join(RESULTADO));
            let falha = match (fim, resultado) {
                (None, _) => Some(format!("passou de {} s e foi parado (TITAN_TESTE_LIMITE muda o limite)", LIMITE.as_secs())),
                (Some(s), Ok(_)) if s.success() => None,
                (Some(_), Ok(mensagem)) => Some(mensagem),
                // Saiu sem deixar o resultado: chamou o fim do processo, ou
                // foi morto (falta de memória, estouro da pilha).
                (Some(s), Err(_)) => Some(format!("o processo do teste terminou antes da hora ({s})")),
            };
            Resultado { falha, saida, tempo: inicio.elapsed() }
        }
    }
}

/// Este executável com `args`, na pasta dele, até o fim, ou `None` se passou
/// do limite.
fn processo(args: &[&str], pasta: &Path, ambiente: Ambiente) -> std::io::Result<Option<std::process::ExitStatus>> {
    // As duas saídas num arquivo, na ordem em que saíram.
    let saida = std::fs::File::create(pasta.join(SAIDA))?;
    let mut comando = Command::new(std::env::current_exe()?);
    comando.args(args).stdin(Stdio::null()).stdout(saida.try_clone()?).stderr(saida);
    // As variáveis do servidor de quem chama não chegam aos testes: o
    // `TITAN_BANCO_URL` do desenvolvimento não é para um teste escrever.
    for (nome, _) in std::env::vars_os() {
        if nome.to_str().is_some_and(|n| n.starts_with("TITAN_")) {
            comando.env_remove(nome);
        }
    }
    comando.env(crate::PASTA, pasta);
    // O que o servidor pede para subir, tudo na pasta do teste.
    comando.env("TITAN_BANCO_URL", format!("sqlite://{}", pasta.join(BANCO).display()));
    comando.env("TITAN_ARQUIVOS", format!("disco:{}", pasta.join("arquivos").display()));
    comando.env("TITAN_SEGREDO", "o segredo dos testes, que não protege nada");
    comando.env("TITAN_URL", crate::URL);
    comando.env("TITAN_SMTP_URL", "log:");
    comando.envs(ambiente.iter().copied());
    let mut filho = comando.spawn()?;
    let prazo = Instant::now() + *LIMITE;
    // Curto no começo: quase todo teste acaba em milissegundos.
    let mut espera = Duration::from_micros(500);
    loop {
        if let Some(fim) = filho.try_wait()? {
            return Ok(Some(fim));
        }
        if Instant::now() > prazo {
            let _ = filho.kill();
            filho.wait()?;
            return Ok(None);
        }
        std::thread::sleep(espera);
        espera = (espera * 2).min(Duration::from_millis(20));
    }
}

/// A pasta de todos os testes, que some no fim.
struct Pasta(PathBuf);

impl Pasta {
    fn nova() -> std::io::Result<Pasta> {
        let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let pasta = std::env::temp_dir().join(format!("titan-testes-{}-{agora}", std::process::id()));
        // `create_dir`, e não `_all`: se já existe, não é nossa.
        std::fs::create_dir(&pasta)?;
        Ok(Pasta(pasta))
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn recuada(texto: &str) -> String {
    texto.trim_end().lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")
}

/// `12 ms`, `1,4 s`.
fn tempo(d: Duration) -> String {
    if d < Duration::from_secs(1) {
        return format!("{} ms", d.as_millis());
    }
    format!("{:.1} s", d.as_secs_f64()).replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_titulo_e_o_modulo_e_o_nome_sem_o_prefixo() {
        let t = Teste { arquivo: "testes/gastos.titan", nome: "teste_soma_do_mes", linha: 3, roda: || Box::pin(async { Ok(()) }) };
        assert_eq!(t.titulo(), "gastos.soma_do_mes");
        assert_eq!(tempo(Duration::from_millis(12)), "12 ms");
        assert_eq!(tempo(Duration::from_millis(1440)), "1,4 s");
        assert_eq!(recuada("a\nb\n"), "    a\n    b");
    }
}
