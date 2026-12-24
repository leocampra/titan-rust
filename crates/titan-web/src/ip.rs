//! O endereço de quem fez a requisição (T170): `req:ip()`.
//!
//! O endereço é o da conexão. Atrás de um proxy (o Traefik), a conexão é a
//! do proxy, e o endereço do cliente vem no `X-Forwarded-For`, que qualquer
//! um pode escrever. Por isso o cabeçalho só vale quando a conexão vem de
//! uma faixa de `TITAN_PROXIES` (por exemplo `10.0.0.0/8,172.16.0.0/12`).
//! Nele, a lista é lida da direita para a esquerda, pulando os proxies
//! conhecidos: o primeiro endereço que não é de proxy é o do cliente. O que
//! está à esquerda dele foi escrito pelo próprio cliente, e não conta.
//!
//! Sem `TITAN_PROXIES`, o cabeçalho é ignorado. O endereço IPv4 dentro de
//! IPv6 (`::ffff:10.0.0.1`) vale como o IPv4.

use std::net::{IpAddr, SocketAddr};
use std::sync::LazyLock;

/// Uma faixa de rede: o endereço e quantos bits do prefixo contam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Faixa {
    rede: IpAddr,
    bits: u8,
}

impl Faixa {
    fn contem(&self, ip: IpAddr) -> bool {
        match (self.rede, normaliza(ip)) {
            (IpAddr::V4(rede), IpAddr::V4(ip)) => {
                let mascara = u32::MAX.checked_shl(32 - u32::from(self.bits)).unwrap_or(0);
                u32::from(rede) & mascara == u32::from(ip) & mascara
            }
            (IpAddr::V6(rede), IpAddr::V6(ip)) => {
                let mascara = u128::MAX.checked_shl(128 - u32::from(self.bits)).unwrap_or(0);
                u128::from(rede) & mascara == u128::from(ip) & mascara
            }
            _ => false,
        }
    }
}

/// O IPv4 dentro de IPv6 vale como o IPv4.
fn normaliza(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// Lê a lista de faixas (`10.0.0.0/8, 192.168.1.5`), ou diz o que está
/// errado.
pub(crate) fn le_faixas(texto: &str) -> Result<Vec<Faixa>, String> {
    let mut faixas = Vec::new();
    for parte in texto.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (endereco, bits) = match parte.split_once('/') {
            Some((e, b)) => (e, Some(b)),
            None => (parte, None),
        };
        let rede: IpAddr = endereco
            .parse()
            .map_err(|_| format!("TITAN_PROXIES: '{parte}' não é um endereço IP nem uma faixa (como 10.0.0.0/8)."))?;
        let rede = normaliza(rede);
        let maximo = if rede.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            None => maximo,
            Some(b) => match b.parse::<u8>() {
                Ok(n) if n <= maximo => n,
                _ => return Err(format!("TITAN_PROXIES: o prefixo de '{parte}' vai de 0 a {maximo}.")),
            },
        };
        faixas.push(Faixa { rede, bits });
    }
    Ok(faixas)
}

/// As faixas de `TITAN_PROXIES`. Uma lista errada é recusada ao subir
/// ([`confere_proxies`]); aqui ela vale como vazia.
static PROXIES: LazyLock<Vec<Faixa>> = LazyLock::new(|| {
    std::env::var("TITAN_PROXIES")
        .ok()
        .and_then(|t| le_faixas(&t).ok())
        .unwrap_or_default()
});

/// `TITAN_PROXIES` com erro: a mensagem para quem sobe o servidor.
pub fn confere_proxies() -> Option<String> {
    let texto = std::env::var("TITAN_PROXIES").ok()?;
    le_faixas(&texto).err()
}

/// O endereço do cliente, pela conexão e, vindo de um proxy conhecido, pelo
/// `X-Forwarded-For`. Sem conexão (um teste que chama o app direto), vazio.
pub(crate) fn do_cliente(conexao: Option<SocketAddr>, cabecalhos: &axum::http::HeaderMap) -> String {
    cliente_com(conexao.map(|a| a.ip()), cabecalhos, &PROXIES)
        .map(|ip| ip.to_string())
        .unwrap_or_default()
}

fn cliente_com(conexao: Option<IpAddr>, cabecalhos: &axum::http::HeaderMap, proxies: &[Faixa]) -> Option<IpAddr> {
    let conexao = normaliza(conexao?);
    let de_proxy = |ip: IpAddr| proxies.iter().any(|f| f.contem(ip));
    if !de_proxy(conexao) {
        return Some(conexao);
    }
    // Todas as linhas do cabeçalho, na ordem, como uma lista só.
    let lista: Vec<IpAddr> = cabecalhos
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|p| p.trim().parse::<IpAddr>().map(normaliza))
        .collect::<Result<_, _>>()
        // Um item que não é endereço estraga a lista: vale a conexão.
        .unwrap_or_default();
    let mut cliente = conexao;
    for ip in lista.into_iter().rev() {
        cliente = ip;
        if !de_proxy(ip) {
            break;
        }
    }
    Some(cliente)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    fn ip(t: &str) -> IpAddr {
        t.parse().expect("ip")
    }

    fn com_xff(valores: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in valores {
            h.append("x-forwarded-for", v.parse().expect("valor"));
        }
        h
    }

    #[test]
    fn faixas() {
        let f = le_faixas("10.0.0.0/8, 192.168.1.5 ,fd00::/8,").expect("faixas");
        assert_eq!(f.len(), 3);
        assert!(f[0].contem(ip("10.255.0.1")));
        assert!(!f[0].contem(ip("11.0.0.1")));
        assert!(f[1].contem(ip("192.168.1.5")) && !f[1].contem(ip("192.168.1.6")));
        assert!(f[2].contem(ip("fd12::1")) && !f[2].contem(ip("fe80::1")));
        // O IPv4 dentro de IPv6.
        assert!(f[0].contem(ip("::ffff:10.0.0.9")));
        // A faixa /0 contém tudo da família.
        assert!(le_faixas("0.0.0.0/0").expect("ok")[0].contem(ip("8.8.8.8")));
        for errado in ["10.0.0.0/33", "abc", "10.0.0.0/x", "::/129"] {
            assert!(le_faixas(errado).is_err(), "{errado}");
        }
    }

    #[test]
    fn sem_proxy_o_cabecalho_nao_conta() {
        let h = com_xff(&["1.2.3.4"]);
        assert_eq!(cliente_com(Some(ip("203.0.113.9")), &h, &[]), Some(ip("203.0.113.9")));
        // Mesmo com proxies configurados, a conexão de fora deles manda.
        let proxies = le_faixas("10.0.0.0/8").expect("ok");
        assert_eq!(cliente_com(Some(ip("203.0.113.9")), &h, &proxies), Some(ip("203.0.113.9")));
        assert_eq!(cliente_com(None, &h, &proxies), None);
    }

    #[test]
    fn de_um_proxy_conhecido_vale_o_primeiro_que_nao_e_proxy() {
        let proxies = le_faixas("10.0.0.0/8").expect("ok");
        // O cliente escreveu um endereço falso à esquerda; o proxy acrescentou
        // o de verdade.
        let h = com_xff(&["6.6.6.6, 198.51.100.7"]);
        assert_eq!(cliente_com(Some(ip("10.0.0.2")), &h, &proxies), Some(ip("198.51.100.7")));
        // Dois proxies, em linhas separadas.
        let h = com_xff(&["198.51.100.7", "10.0.0.5"]);
        assert_eq!(cliente_com(Some(ip("10.0.0.2")), &h, &proxies), Some(ip("198.51.100.7")));
        // Sem cabeçalho, a conexão.
        assert_eq!(cliente_com(Some(ip("10.0.0.2")), &HeaderMap::new(), &proxies), Some(ip("10.0.0.2")));
        // Lixo no cabeçalho: a conexão.
        let h = com_xff(&["nao-e-ip, 198.51.100.7"]);
        assert_eq!(cliente_com(Some(ip("10.0.0.2")), &h, &proxies), Some(ip("10.0.0.2")));
        // Todos são proxies: o mais à esquerda.
        let h = com_xff(&["10.1.1.1, 10.2.2.2"]);
        assert_eq!(cliente_com(Some(ip("10.0.0.2")), &h, &proxies), Some(ip("10.1.1.1")));
        // A conexão em IPv6 com o IPv4 dentro.
        let h = com_xff(&["198.51.100.7"]);
        assert_eq!(cliente_com(Some(ip("::ffff:10.0.0.2")), &h, &proxies), Some(ip("198.51.100.7")));
    }
}
