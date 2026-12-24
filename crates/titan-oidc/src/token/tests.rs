use super::*;
use crate::tests::provedor_falso::{ProvedorFalso, agora};
use serde_json::json;

fn chaves(jwks: &Value) -> Vec<Chave> {
    jwks["keys"].as_array().expect("lista").iter().filter_map(Chave::de_jwk).collect()
}

/// Os exemplos das normas, com as chaves e as assinaturas publicadas: o
/// RS256 da RFC 7515 (A.2) e o PS384 da RFC 7520 (4.2).
#[test]
fn as_assinaturas_rsa_das_normas() {
    let rs256 = concat!(
        "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19",
        "yb290Ijp0cnVlfQ.cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt",
        "_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb",
        "1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI",
        "8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw",
    );
    let n = concat!(
        "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yR",
        "T-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXB",
        "dQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9ia",
        "GNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ",
    );
    let da_7515 = json!({"keys": [{"kty": "RSA", "n": n, "e": "AQAB"}]});
    let dados = confere_assinatura(rs256, &chaves(&da_7515)).expect("RS256");
    assert_eq!(dados["iss"], "joe");

    let ps384 = concat!(
        "eyJhbGciOiJQUzM4NCIsImtpZCI6ImJpbGJvLmJhZ2dpbnNAaG9iYml0b24uZXhhbXBsZSJ9.SXTigJlzIGEgZGFuZ2Vyb3VzIGJ",
        "1c2luZXNzLCBGcm9kbywgZ29pbmcgb3V0IHlvdXIgZG9vci4gWW91IHN0ZXAgb250byB0aGUgcm9hZCwgYW5kIGlmIHlvdSBkb24",
        "ndCBrZWVwIHlvdXIgZmVldCwgdGhlcmXigJlzIG5vIGtub3dpbmcgd2hlcmUgeW91IG1pZ2h0IGJlIHN3ZXB0IG9mZiB0by4.cu2",
        "2eBqkYDKgIlTpzDXGvaFfz6WGoz7fUDcfT0kkOy42miAh2qyBzk1xEsnk2IpN6-tPid6VrklHkqsGqDqHCdP6O8TTB5dDDItllVo",
        "6_1OLPpcbUrhiUSMxbbXUvdvWXzg-UD8biiReQFlfz28zGWVsdiNAUf8ZnyPEgVFn442ZdNqiVJRmBqrYRXe8P_ijQ7p8Vdz0TTr",
        "xUeT3lm8d9shnr2lfJT8ImUjvAA2Xez2Mlp8cBE5awDzT0qI0n6uiP1aCN_2_jLAeQTlqRHtfa64QQSUmFAAjVKPbByi7xho0uTO",
        "cbH510a6GYmJUAfmWjwZ6oD4ifKo8DYM-X72Eaw",
    );
    let n = concat!(
        "n4EPtAOCc9AlkeQHPzHStgAbgs7bTZLwUBZdR8_KuKPEHLd4rHVTeT-O-XV2jRojdNhxJWTDvNd7nqQ0VEiZQHz_AJmSCpMaJMRB",
        "SFKrKb2wqVwGU_NsYOYL-QtiWN2lbzcEe6XC0dApr5ydQLrHqkHHig3RBordaZ6Aj-oBHqFEHYpPe7Tpe-OfVfHd1E6cS6M1FZcD",
        "1NNLYD5lFHpPI9bTwJlsde3uhGqC0ZCuEHg8lhzwOHrtIQbS0FVbb9k3-tVTU4fg_3L_vniUFAKwuCLqKnS2BYwdq_mzSnbLY7h_",
        "qixoR7jig3__kRhuaxwUkRz5iaiQkqgc5gHdrNP5zw",
    );
    let da_7520 = json!({"keys": [{"kty": "RSA", "kid": "bilbo.baggins@hobbiton.example", "use": "sig", "n": n, "e": "AQAB"}]});
    // A assinatura confere; o conteúdo do exemplo é uma frase, e não um token.
    assert_eq!(confere_assinatura(ps384, &chaves(&da_7520)), Err(Falha::Invalido("ele não é um JWT assinado")));

    // Uma letra a menos, a chave do outro, e a chave presa a outro algoritmo.
    let trocada = rs256.replacen(".eyJpc3Mi", ".eyJpc3Nj", 1);
    let nao_confere = Err(Falha::Invalido("a assinatura não confere"));
    assert_eq!(confere_assinatura(&trocada, &chaves(&da_7515)), nao_confere);
    let outra = json!({"keys": [{"kty": "RSA", "n": n, "e": "AQAB"}]});
    assert_eq!(confere_assinatura(rs256, &chaves(&outra)), nao_confere);
    let presa = json!({"keys": [{"kty": "RSA", "alg": "PS256", "n": n, "e": "AQAB"}]});
    assert_eq!(confere_assinatura(rs256, &chaves(&presa)), Err(Falha::ChaveDesconhecida));
}

/// Cada afirmação do token, uma por vez.
#[test]
fn o_que_o_token_precisa_dizer() {
    let p = ProvedorFalso::sobe();
    let esperado = Esperado { emissor: &p.emissor, cliente: "site", nonce: "n1", agora: agora() };
    type Ajuste = fn(&mut Value);
    let com = |ajuste: Ajuste| {
        p.estado().ajuste = Box::new(ajuste);
        let estado = p.estado();
        confere(&estado.token(&p.emissor, "n1"), &chaves(&estado.jwks()), &esperado)
    };
    let bons: [Ajuste; 5] = [
        |_| {},
        |d| d["aud"] = json!(["site"]),
        |d| {
            d["aud"] = json!(["outro", "site"]);
            d["azp"] = json!("site");
        },
        // Dentro da folga do relógio, e com fração.
        |d| d["exp"] = json!(agora() - 30),
        |d| d["iat"] = json!(agora() as f64 + 30.5),
    ];
    for (i, bom) in bons.into_iter().enumerate() {
        assert_eq!(com(bom).expect("vale")["sub"], "pessoa-1", "{i}");
    }
    let ruins: [(Ajuste, &str); 15] = [
        (|d| d["iss"] = json!("http://outro"), "outro emissor"),
        (|d| d["aud"] = json!("outro"), "outro cliente"),
        (|d| d["aud"] = json!([]), "outro cliente"),
        (|d| d["aud"] = Value::Null, "outro cliente"),
        (|d| d["aud"] = json!(["site", "outro"]), "vários clientes"),
        (|d| d["azp"] = json!("outro"), "pedido por outro cliente"),
        (|d| d["exp"] = json!(agora() - 61), "venceu"),
        (|d| d["exp"] = json!("amanhã"), "venceu"),
        (|d| d["iat"] = json!(agora() + 120), "ainda não chegou"),
        (|d| d["iat"] = Value::Null, "ainda não chegou"),
        (|d| d["nbf"] = json!(agora() + 120), "ainda não chegou"),
        (|d| d["nonce"] = json!("n2"), "esta tentativa"),
        (|d| d["nonce"] = Value::Null, "esta tentativa"),
        (|d| d["sub"] = json!(""), "de quem é"),
        (|d| d["sub"] = json!(7), "de quem é"),
    ];
    for (ruim, trecho) in ruins {
        let falha = com(ruim).expect_err(trecho).to_string();
        assert!(falha.contains(trecho), "{trecho}: {falha}");
    }
}

/// O cabeçalho é de quem mandou o token: ele não escolhe o algoritmo fora da
/// lista, nem faz a chave pública virar segredo.
#[test]
fn o_cabecalho_nao_manda() {
    let p = ProvedorFalso::sobe();
    let estado = p.estado();
    let jwks = estado.jwks();
    let as_chaves = chaves(&jwks);
    let dados = json!({"sub": "x"});
    let com = |cabecalho: Value| confere_assinatura(&estado.assina(&cabecalho, &dados), &as_chaves);
    assert_eq!(com(json!({"alg": "ES256", "kid": "k1"})), Ok(dados.clone()));
    assert_eq!(com(json!({"alg": "ES256"})), Ok(dados.clone()));
    assert_eq!(com(json!({"alg": "ES256", "kid": "k2"})), Err(Falha::ChaveDesconhecida));
    assert_eq!(com(json!({"alg": "RS256", "kid": "k1"})), Err(Falha::ChaveDesconhecida));
    let nao_aceito = Err(Falha::Invalido("o algoritmo da assinatura não é aceito"));
    for alg in ["none", "None", "HS256", "ES512", ""] {
        assert_eq!(com(json!({"alg": alg, "kid": "k1"})), nao_aceito, "{alg}");
    }
    assert!(com(json!({"alg": "ES256", "crit": ["b64"], "b64": false})).is_err());

    // O HMAC com a chave pública, e o token sem assinatura.
    let publica = B64.decode(jwks["keys"][1]["x"].as_str().expect("x")).expect("base64");
    let mensagem = format!("{}.{}", B64.encode(r#"{"alg":"HS256","kid":"k1"}"#), B64.encode(dados.to_string()));
    let hmac = ring::hmac::sign(&ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &publica), mensagem.as_bytes());
    assert_eq!(confere_assinatura(&format!("{mensagem}.{}", B64.encode(hmac)), &as_chaves), nao_aceito);
    let bom = estado.assina(&json!({"alg": "ES256", "kid": "k1"}), &dados);
    let sem = &bom[..=bom.rfind('.').expect("ponto")];
    assert_eq!(confere_assinatura(sem, &as_chaves), Err(Falha::Invalido("a assinatura não confere")));
    for torto in ["", "a.b", "a.b.c.d", "...", "é.é.é", &"x".repeat(70_000)] {
        assert!(confere_assinatura(torto, &as_chaves).is_err());
    }
}
