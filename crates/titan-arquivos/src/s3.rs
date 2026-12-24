//! O destino `s3://balde?endpoint=...` (T176): um S3 compatível (AWS, MinIO,
//! Silo...), com a assinatura SigV4 e o endereço no estilo de caminho
//! (`endpoint/balde/chave`), que todos aceitam.
//!
//! São quatro pedidos (`PUT`, `GET`, `DELETE` de um objeto), e por isso não
//! há SDK: o da AWS traria uma centena de crates.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use titan_rede::Corpo;
use titan_web::axum::body::Body;
use tokio::io::AsyncReadExt;

/// Quanto se espera pelo começo da resposta: num `PUT`, ela só vem depois
/// que o arquivo inteiro subiu.
const PRAZO: Duration = Duration::from_secs(120);
/// As tentativas quando o serviço falha por um momento (5xx, conexão).
const TENTATIVAS: u32 = 3;

#[derive(Clone, PartialEq)]
pub struct Balde {
    /// `https://s3.exemplo.com`, sem a barra do fim.
    endpoint: String,
    /// O `Host` do endpoint (com a porta, se não for a padrão).
    host: String,
    balde: String,
    regiao: String,
    /// `""` ou `pasta/`.
    prefixo: String,
    chave: String,
    segredo: String,
}

/// O segredo não aparece num log.
impl std::fmt::Debug for Balde {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "s3://{}/{} em {}", self.balde, self.prefixo, self.endpoint)
    }
}

impl Balde {
    /// O resto de `s3://`: `balde?endpoint=...&regiao=...&prefixo=...`.
    pub(crate) fn de_texto(resto: &str, variavel: impl Fn(&str) -> Option<String>) -> Result<Balde, String> {
        let erro = |m: String| Err(format!("TITAN_ARQUIVOS: {m}"));
        let (balde, opcoes) = resto.split_once('?').unwrap_or((resto, ""));
        let balde = balde.trim_end_matches('/');
        let nome_de_balde = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.');
        if !(3..=63).contains(&balde.len()) || !balde.bytes().all(nome_de_balde) {
            return erro(format!(
                "{balde:?} não é um nome de balde (3 a 63 letras minúsculas, dígitos, '-' e '.'). A pasta \
                 dentro do balde vai em `prefixo`."
            ));
        }
        let (mut endpoint, mut regiao, mut prefixo) = (None, "us-east-1".to_string(), String::new());
        for (nome, valor) in form_urlencoded::parse(opcoes.as_bytes()) {
            match &*nome {
                "endpoint" => endpoint = Some(valor.trim_end_matches('/').to_string()),
                "regiao" => regiao = valor.into_owned(),
                "prefixo" => prefixo = valor.trim_matches('/').to_string(),
                _ => return erro(format!("a opção {nome:?} não existe: há `endpoint`, `regiao` e `prefixo`.")),
            }
        }
        if !prefixo.is_empty() {
            if !crate::pasta_valida(&prefixo) {
                return erro(format!("o prefixo {prefixo:?} só pode ter letras minúsculas, dígitos, '-', '_' e '/'."));
            }
            prefixo.push('/');
        }
        let endpoint = endpoint.unwrap_or_else(|| format!("https://s3.{regiao}.amazonaws.com"));
        let host = endpoint
            .strip_prefix("https://")
            .or_else(|| endpoint.strip_prefix("http://"))
            .filter(|h| !h.is_empty() && !h.contains(['/', '?', '#', '@']))
            .map(str::to_string);
        let Some(host) = host else {
            return erro(format!("o endpoint {endpoint:?} precisa ser `http(s)://servidor[:porta]`, sem caminho."));
        };
        // A porta padrão não vai no `Host`, e a assinatura cobre o `Host`.
        let padrao = if endpoint.starts_with("https://") { ":443" } else { ":80" };
        let host = host.strip_suffix(padrao).unwrap_or(&host).to_string();
        let (Some(chave), Some(segredo)) = (variavel("TITAN_S3_CHAVE"), variavel("TITAN_S3_SEGREDO")) else {
            return erro("um destino s3:// precisa da chave de acesso em TITAN_S3_CHAVE e TITAN_S3_SEGREDO.".to_string());
        };
        Ok(Balde { endpoint, host, balde: balde.to_string(), regiao, prefixo, chave, segredo })
    }

    #[cfg(test)]
    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Grava e apaga um objeto pequeno: prova o endereço, o balde e as
    /// permissões que o programa vai usar, e nenhuma a mais.
    pub(crate) async fn confere(&self) -> Result<(), String> {
        let falha = |e: String| format!("TITAN_ARQUIVOS: o balde '{}' não aceita arquivos: {e}", self.balde);
        let mut aleatorio = [0u8; 8];
        getrandom::fill(&mut aleatorio).map_err(|e| falha(e.to_string()))?;
        let chave = format!("teste-{}", hex(&aleatorio));
        self.pede("PUT", &chave, None, Envio::Bytes(b"titan")).await.map_err(falha)?;
        self.apaga(&chave).await.map_err(falha)
    }

    pub(crate) async fn grava(&self, chave: &str, de: &Path, tamanho: u64, tipo: &str) -> Result<(), String> {
        let resumo = resumo_do_arquivo(de).await.map_err(|e| format!("não deu para ler o arquivo enviado: {e}"))?;
        self.pede("PUT", chave, Some(tipo), Envio::Arquivo { de, tamanho, resumo }).await?;
        Ok(())
    }

    pub(crate) async fn abre(&self, chave: &str) -> Result<Option<(Body, u64)>, String> {
        let Some(r) = self.pede("GET", chave, None, Envio::Nada).await? else {
            return Ok(None);
        };
        let tamanho = r
            .cabecalho("content-length")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("o S3 não disse o tamanho de '{chave}'"))?;
        Ok(Some((Body::new(r.em_pedacos()), tamanho)))
    }

    pub(crate) async fn apaga(&self, chave: &str) -> Result<(), String> {
        self.pede("DELETE", chave, None, Envio::Nada).await.map(|_| ())
    }

    /// Um pedido assinado, com as tentativas. `None` é o objeto que não
    /// existe (404 num GET ou DELETE); um balde que não existe é erro.
    async fn pede(
        &self,
        metodo: &str,
        chave: &str,
        tipo: Option<&str>,
        envio: Envio<'_>,
    ) -> Result<Option<titan_rede::Resposta>, String> {
        // O balde e a chave só têm caracteres que não se escapam num caminho.
        let caminho = format!("/{}/{}{chave}", self.balde, self.prefixo);
        let resumo = envio.resumo();
        let mut tentativa = 1;
        loop {
            let corpo = envio.corpo().await.map_err(|e| format!("não deu para ler o arquivo enviado: {e}"))?;
            let data = data_iso(SystemTime::now());
            let mut cabecalhos = vec![("x-amz-content-sha256", resumo.as_str()), ("x-amz-date", data.as_str())];
            if let Some(tipo) = tipo {
                cabecalhos.push(("content-type", tipo));
            }
            let autorizacao = self.assina(metodo, &caminho, &cabecalhos, &resumo, &data);
            cabecalhos.push(("authorization", &autorizacao));
            let url = format!("{}{caminho}", self.endpoint);
            let falha = match titan_rede::envia(metodo, &url, &cabecalhos, corpo, PRAZO).await {
                Ok(r) if (200..300).contains(&r.status) => return Ok(Some(r)),
                Ok(r) => {
                    let status = r.status;
                    let codigo = codigo_do_erro(&r.bytes(64 * 1024).await.unwrap_or_default());
                    if status == 404 && metodo != "PUT" && codigo.as_deref() != Some("NoSuchBucket") {
                        return Ok(None);
                    }
                    let texto = format!("{metodo} {url}: {status} {}", codigo.unwrap_or_default());
                    let texto = texto.trim_end().to_string();
                    if status < 500 && status != 429 {
                        return Err(texto);
                    }
                    texto
                }
                Err(e) => e,
            };
            if tentativa == TENTATIVAS {
                return Err(falha);
            }
            tokio::time::sleep(Duration::from_millis(200 * u64::from(tentativa))).await;
            tentativa += 1;
        }
    }

    /// O `Authorization` do SigV4: todos os `cabecalhos` e o `Host` entram
    /// na assinatura.
    fn assina(&self, metodo: &str, caminho: &str, cabecalhos: &[(&str, &str)], resumo: &str, data: &str) -> String {
        let mut assinados: Vec<(&str, &str)> = cabecalhos.to_vec();
        assinados.push(("host", &self.host));
        assinados.sort_unstable();
        let nomes = assinados.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(";");
        let linhas: String = assinados.iter().map(|(n, v)| format!("{n}:{}\n", v.trim())).collect();
        // A query fica vazia: nenhum dos pedidos tem.
        let canonico = format!("{metodo}\n{caminho}\n\n{linhas}\n{nomes}\n{resumo}");
        let dia = &data[..8];
        let escopo = format!("{dia}/{}/s3/aws4_request", self.regiao);
        let a_assinar = format!("AWS4-HMAC-SHA256\n{data}\n{escopo}\n{}", hex(&Sha256::digest(canonico)));
        let mut chave = hmac(format!("AWS4{}", self.segredo).as_bytes(), dia);
        for parte in [self.regiao.as_str(), "s3", "aws4_request"] {
            chave = hmac(&chave, parte);
        }
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{escopo},SignedHeaders={nomes},Signature={}",
            self.chave,
            hex(&hmac(&chave, &a_assinar))
        )
    }
}

/// O que vai no corpo. Uma tentativa nova o monta de novo.
enum Envio<'a> {
    Nada,
    Bytes(&'static [u8]),
    Arquivo { de: &'a Path, tamanho: u64, resumo: String },
}

impl Envio<'_> {
    fn resumo(&self) -> String {
        match self {
            Envio::Nada => hex(&Sha256::digest(b"")),
            Envio::Bytes(b) => hex(&Sha256::digest(b)),
            Envio::Arquivo { resumo, .. } => resumo.clone(),
        }
    }

    async fn corpo(&self) -> std::io::Result<Corpo> {
        Ok(match self {
            Envio::Nada => Corpo::Vazio,
            Envio::Bytes(b) => Corpo::Bytes((*b).into()),
            Envio::Arquivo { de, tamanho, .. } => {
                Corpo::Arquivo { arquivo: tokio::fs::File::open(de).await?, tamanho: *tamanho }
            }
        })
    }
}

async fn resumo_do_arquivo(de: &Path) -> std::io::Result<String> {
    let mut arquivo = tokio::fs::File::open(de).await?;
    let mut soma = Sha256::new();
    let mut espaco = vec![0u8; 64 * 1024];
    loop {
        let n = arquivo.read(&mut espaco).await?;
        if n == 0 {
            return Ok(hex(&soma.finalize()));
        }
        soma.update(&espaco[..n]);
    }
}

fn hmac(chave: &[u8], texto: &str) -> Vec<u8> {
    let mut m = Hmac::<Sha256>::new_from_slice(chave).expect("o HMAC aceita qualquer chave");
    m.update(texto.as_bytes());
    m.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// O `<Code>` do XML de erro do S3.
fn codigo_do_erro(corpo: &[u8]) -> Option<String> {
    let texto = std::str::from_utf8(corpo).ok()?;
    let codigo = texto.split_once("<Code>")?.1.split_once("</Code>")?.0;
    codigo.bytes().all(|b| b.is_ascii_alphanumeric()).then(|| codigo.to_string())
}

/// `20130524T000000Z`.
fn data_iso(quando: SystemTime) -> String {
    let s = quando.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (dias, resto) = (s / 86_400, s % 86_400);
    // De dias desde 1970 para a data civil (Howard Hinnant), com o ano
    // começando em março.
    let z = dias + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + u64::from(mes <= 2);
    format!("{ano:04}{mes:02}{dia:02}T{:02}{:02}{:02}Z", resto / 3600, resto / 60 % 60, resto % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O balde dos exemplos da documentação do SigV4 (o host é o do estilo
    /// de domínio, que a assinatura não distingue).
    fn exemplo() -> Balde {
        Balde {
            endpoint: "https://examplebucket.s3.amazonaws.com".to_string(),
            host: "examplebucket.s3.amazonaws.com".to_string(),
            balde: "examplebucket".to_string(),
            regiao: "us-east-1".to_string(),
            prefixo: String::new(),
            chave: "AKIAIOSFODNN7EXAMPLE".to_string(),
            segredo: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
        }
    }

    #[test]
    fn assinatura_dos_exemplos_da_aws() {
        let data = "20130524T000000Z";
        let vazio = hex(&Sha256::digest(b""));
        let a = exemplo().assina(
            "GET",
            "/test.txt",
            &[("range", "bytes=0-9"), ("x-amz-content-sha256", &vazio), ("x-amz-date", data)],
            &vazio,
            data,
        );
        assert_eq!(
            a,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request,\
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date,\
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
        let resumo = hex(&Sha256::digest(b"Welcome to Amazon S3."));
        let a = exemplo().assina(
            "PUT",
            "/test%24file.text",
            &[
                ("date", "Fri, 24 May 2013 00:00:00 GMT"),
                ("x-amz-content-sha256", &resumo),
                ("x-amz-date", data),
                ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
            ],
            &resumo,
            data,
        );
        assert!(a.ends_with("Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"), "{a}");
    }

    #[test]
    fn datas() {
        for (s, esperada) in [
            (0, "19700101T000000Z"),
            (1_369_353_600, "20130524T000000Z"),
            (1_709_208_000, "20240229T120000Z"),
            (1_735_689_599, "20241231T235959Z"),
            (4_107_542_400, "21000301T000000Z"),
        ] {
            assert_eq!(data_iso(UNIX_EPOCH + Duration::from_secs(s)), esperada);
        }
    }

    #[test]
    fn a_configuracao() {
        let com_chave = |n: &str| Some(format!("v-{n}"));
        let b = Balde::de_texto("meu-balde?endpoint=http://10.0.0.1:9500/&prefixo=/app/fotos/", com_chave).expect("lê");
        assert_eq!((b.endpoint.as_str(), b.host.as_str()), ("http://10.0.0.1:9500", "10.0.0.1:9500"));
        assert_eq!((b.prefixo.as_str(), b.regiao.as_str()), ("app/fotos/", "us-east-1"));
        assert!(!format!("{b:?}").contains("v-TITAN_S3_SEGREDO"));
        let b = Balde::de_texto("meu-balde?regiao=sa-east-1", com_chave).expect("lê");
        assert_eq!(b.host, "s3.sa-east-1.amazonaws.com");
        let b = Balde::de_texto("meu-balde?endpoint=https://s3.exemplo.com:443", com_chave).expect("lê");
        assert_eq!(b.host, "s3.exemplo.com");
        for (texto, trecho) in [
            ("Balde", "não é um nome de balde"),
            ("balde/pasta", "não é um nome de balde"),
            ("balde?endpoint=s3.exemplo.com", "precisa ser `http(s)://servidor[:porta]`"),
            ("balde?endpoint=https://a.com/b", "sem caminho"),
            ("balde?regiao=x&chave=y", "a opção \"chave\" não existe"),
            ("balde?prefixo=../x", "o prefixo"),
        ] {
            let e = Balde::de_texto(texto, com_chave).expect_err(texto);
            assert!(e.starts_with("TITAN_ARQUIVOS: ") && e.contains(trecho), "{texto}: {e}");
        }
        let e = Balde::de_texto("balde", |_| None).expect_err("sem chave");
        assert!(e.contains("TITAN_S3_CHAVE e TITAN_S3_SEGREDO"), "{e}");
    }
}
