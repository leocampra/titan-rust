//! `titan gerar implantacao` (T194): o `Dockerfile`, o `.dockerignore` e o
//! `stack.yml` para o Docker Swarm atrás de um Traefik, com as variáveis que
//! o programa usa.
//!
//! - **A imagem** leva só o executável do `titan construir`, sem compilador
//!   nem shell, e roda sem ser root.
//! - **A atualização não derruba requisição:** a réplica nova sobe antes de a
//!   velha sair, e a que sai termina o que faz. O Traefik fala com o endereço
//!   do serviço, e não com o de cada réplica: ele só relê a lista delas de 15
//!   em 15 segundos, e mandaria gente para uma que já saiu.
//! - **Nenhum segredo é escrito:** o que falta é erro no `docker stack
//!   deploy`, com o nome da variável.

use super::obra::{Obra, Projeto};
use titanc::inventario::Necessidades;

const PORTA: u16 = 8000;

/// Quem dá o banco: um serviço da mesma stack, ou um arquivo num volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Banco {
    Postgres,
    Mysql,
    Sqlite,
}

pub fn implantacao(projeto: &Projeto, banco: Option<&str>) -> Result<(), String> {
    let n = titanc::driver::necessidades(&crate::opcoes(projeto.dir)).map_err(|e| e.to_string())?;
    if !n.servidor {
        return Err("o programa não declara `rotas`: não há servidor para implantar.".to_string());
    }
    let banco = escolhe_banco(&n, banco)?;
    let s = Stack::nova(&n, banco);
    let obra = Obra {
        arquivos: vec![
            ("Dockerfile".to_string(), dockerfile(&n.nome, &imagem_base(glibc_daqui()), s.volume())),
            (".dockerignore".to_string(), format!("# Só o executável vai para a imagem.\n*\n!{}\n", n.nome)),
            ("stack.yml".to_string(), s.escreve()),
        ],
        ..Obra::default()
    };
    projeto.aplica(&obra)?;
    println!("criado: Dockerfile\ncriado: .dockerignore\ncriado: stack.yml\n");
    println!("Para pôr no ar, no servidor do Swarm (o começo do stack.yml diz cada variável):\n");
    for linha in s.passos() {
        println!("  {linha}");
    }
    Ok(())
}

fn escolhe_banco(n: &Necessidades, pedido: Option<&str>) -> Result<Option<Banco>, String> {
    let do_build = |nome: &str| if n.bancos.is_empty() { nome == "sqlite" } else { n.bancos.iter().any(|b| b == nome) };
    let nome = match pedido {
        Some(_) if !n.banco => return Err("o programa não usa banco: tire o `--banco`.".to_string()),
        Some(nome) => nome,
        None if !n.banco => return Ok(None),
        None if do_build("postgres") => "postgres",
        None => n.bancos.first().map_or("sqlite", String::as_str),
    };
    let banco = match nome {
        "postgres" => Banco::Postgres,
        "mysql" => Banco::Mysql,
        "sqlite" => Banco::Sqlite,
        outro => return Err(format!("não conheço o banco '{outro}': use postgres, mysql ou sqlite.")),
    };
    if !do_build(nome) {
        return Err(format!(
            "o executável não fala com o {nome}: acrescente \"{nome}\" em `bancos`, na seção [web] do titan.toml \
             (`bancos = [\"sqlite\", \"{nome}\"]`)."
        ));
    }
    Ok(Some(banco))
}

/// A glibc desta máquina, que é a que o executável pede.
fn glibc_daqui() -> Option<(u32, u32)> {
    let saida = std::process::Command::new("getconf").arg("GNU_LIBC_VERSION").output().ok()?;
    let texto = String::from_utf8(saida.stdout).ok()?;
    let (maior, menor) = texto.trim().rsplit(' ').next()?.split_once('.')?;
    Some((maior.parse().ok()?, menor.parse().ok()?))
}

/// A imagem mais enxuta com uma glibc que não seja mais velha que a daqui.
fn imagem_base(glibc: Option<(u32, u32)>) -> String {
    match glibc {
        None | Some((..=2, ..=36)) => "gcr.io/distroless/cc-debian12:nonroot",
        Some((2, ..=41)) => "gcr.io/distroless/cc-debian13:nonroot",
        Some(_) => "ubuntu:26.04",
    }
    .to_string()
}

fn dockerfile(nome: &str, base: &str, volume: bool) -> String {
    let dados = if volume {
        "\n# A pasta do volume, já com o dono certo.\nWORKDIR /dados\n"
    } else {
        ""
    };
    // A distroless já vem com o usuário; a do Ubuntu, não.
    let usuario = if base.starts_with("ubuntu") { "USER 65532:65532\n" } else { "" };
    format!(
        "\
# A imagem de produção: só o executável, sem compilador nem shell, e sem ser
# root. Escrito por `titan gerar implantacao`: é do projeto, mude o que quiser.
#
#   titan construir
#   docker build -t {imagem}:1 .
#
# A base precisa de uma glibc igual à da máquina do `titan construir`, ou mais
# nova.
FROM {base}
{usuario}COPY {nome} /{nome}
{dados}
ENV TITAN_ENDERECO=0.0.0.0:{PORTA}
EXPOSE {PORTA}
HEALTHCHECK --interval=5s --timeout=4s --start-period=60s --start-interval=1s CMD [\"/{nome}\", \"saude\"]
ENTRYPOINT [\"/{nome}\"]
",
        imagem = nome.to_lowercase(),
    )
}

struct Stack<'a> {
    n: &'a Necessidades,
    banco: Option<Banco>,
    /// O nome do serviço, do banco e do usuário dele: o do programa, no que o
    /// DNS aceita.
    servico: String,
}

impl<'a> Stack<'a> {
    fn nova(n: &'a Necessidades, banco: Option<Banco>) -> Stack<'a> {
        Stack { n, banco, servico: n.nome.to_lowercase().replace('_', "-") }
    }

    /// O programa guarda algo em `/dados`.
    fn volume(&self) -> bool {
        self.n.arquivos || self.banco == Some(Banco::Sqlite)
    }

    fn com_servico_de_banco(&self) -> bool {
        matches!(self.banco, Some(Banco::Postgres | Banco::Mysql))
    }

    /// As variáveis que quem implanta tem de dar: o nome, como conseguir uma
    /// e o que o erro diz.
    fn variaveis(&self) -> Vec<(String, String, &'static str)> {
        let nome = &self.servico;
        let imagem = self.n.nome.to_lowercase();
        let mut v = vec![
            ("IMAGEM".to_string(), format!("{imagem}:1"), "a imagem do docker build"),
            ("DOMINIO".to_string(), format!("{nome}.exemplo.com"), "o endereço do site, sem https"),
            ("REDE_DO_TRAEFIK".to_string(), "traefik".to_string(), "a rede em que o Traefik está"),
        ];
        let mut junta = |n: &str, exemplo: &str, o_que: &'static str| v.push((n.to_string(), exemplo.to_string(), o_que));
        if self.com_servico_de_banco() {
            junta("SENHA_DO_BANCO", "$(openssl rand -hex 24)", "a senha do banco");
        }
        if self.n.segredo {
            junta("TITAN_SEGREDO", "$(openssl rand -base64 48)", "a chave da sessão");
        }
        if self.n.email {
            junta("TITAN_SMTP_URL", "'smtps://usuario:senha@smtp.exemplo.com'", "o endereço do SMTP");
            junta("TITAN_EMAIL_DE", &format!("'Site <nao-responda@{nome}.exemplo.com>'"), "o remetente das mensagens");
        }
        for p in &self.n.oidc {
            let base = format!("TITAN_OIDC_{}", p.nome.to_ascii_uppercase());
            if p.emissor.is_none() {
                junta(&format!("{base}_EMISSOR"), "https://login.exemplo.com/realms/site", "o endereço do provedor");
            }
            if p.cliente.is_none() {
                junta(&format!("{base}_CLIENTE"), "site", "o cliente no provedor");
            }
            junta(&format!("{base}_SEGREDO"), "...", "o segredo do cliente no provedor");
        }
        v
    }

    fn passos(&self) -> Vec<String> {
        let mut passos = vec![
            "titan construir".to_string(),
            format!("docker build -t {}:1 .", self.n.nome.to_lowercase()),
        ];
        passos.extend(self.variaveis().iter().map(|(nome, exemplo, _)| format!("export {nome}={exemplo}")));
        passos.push(format!("docker stack deploy -c stack.yml {}", self.servico));
        passos
    }

    /// `${NOME:?...}`: sem a variável, o `docker stack deploy` para e diz
    /// qual falta. O texto não pode ter `-`: o Docker o leria como o
    /// `${NOME-padrão}`, e o serviço subiria com um pedaço da frase.
    fn exige(&self, nome: &str) -> String {
        let variaveis = self.variaveis();
        let (_, _, o_que) = variaveis.iter().find(|(n, ..)| n == nome).expect("uma das variáveis");
        format!("${{{nome}:?{o_que}}}")
    }

    fn escreve(&self) -> String {
        let nome = &self.servico;
        let mut s = String::from(
            "\
# O programa no Docker Swarm, atrás de um Traefik que já está no ar. Escrito por
# `titan gerar implantacao`: é do projeto, mude o que quiser.
#
",
        );
        for passo in self.passos() {
            s.push_str(&format!("#   {passo}\n"));
        }
        s.push_str(
            "\
#
# Guarde os segredos: são os mesmos em toda atualização. Para atualizar, faça
# outra imagem, com outra etiqueta (IMAGEM=...:2), e rode o mesmo `deploy`: a
# réplica nova sobe antes de a velha sair. Se a nova não fica de pé, o Swarm
# volta à anterior.
",
        );
        if self.banco.is_some() {
            s.push_str(
                "\
#
# As migrações rodam quando a versão nova sobe, com a velha ainda atendendo:
# apague uma coluna só na versão seguinte à que parou de usá-la.
",
            );
        }
        if self.n.sementes {
            s.push_str(&format!(
                "#\n# As sementes, uma vez:\n#   docker exec $(docker ps -qf name={nome}_{nome}. | head -1) /{} semear\n",
                self.n.nome
            ));
        }
        s.push_str(&format!("\nservices:\n  {nome}:\n    image: {}\n    environment:\n", self.exige("IMAGEM")));
        for (variavel, valor) in self.ambiente() {
            s.push_str(&format!("      {variavel}: {valor}\n"));
        }
        s.push_str("    volumes:\n");
        if self.volume() {
            s.push_str("      - dados:/dados\n");
        }
        s.push_str(
            "\x20     # O resto do sistema de arquivos é só de leitura.
      - type: tmpfs
        target: /tmp
    read_only: true
    cap_drop: [ALL]
    networks: [traefik, interna]
    # Mais que os TITAN_ESPERA_AO_PARAR segundos e o fim das requisições.
    stop_grace_period: 30s
    deploy:
",
        );
        let um_no = self.volume();
        let replicas = if self.banco == Some(Banco::Sqlite) { 1 } else { 2 };
        s.push_str(&format!("      replicas: {replicas}\n"));
        if um_no {
            s.push_str(
                "      # O volume é da máquina: num Swarm com mais de uma, prenda o serviço à dela.\n\
                 \x20     # placement:\n\
                 \x20     #   constraints: [node.hostname == servidor-1]\n",
            );
        }
        s.push_str(&format!(
            "\x20     update_config:
        order: start-first
        parallelism: 1
        delay: 5s
        monitor: 15s
        failure_action: rollback
      rollback_config:
        order: start-first
      restart_policy:
        condition: any
        delay: 3s
      labels:
        - traefik.enable=true
        - traefik.swarm.network={rede}
        # Pelo endereço do serviço: o Swarm tira dele a réplica que vai sair.
        - traefik.swarm.lbswarm=true
        - traefik.http.routers.{nome}.rule=Host(`{dominio}`)
        - traefik.http.routers.{nome}.entrypoints=websecure
        - traefik.http.routers.{nome}.tls=true
        # O nome do resolvedor de certificados do seu Traefik, se ele tem um:
        # - traefik.http.routers.{nome}.tls.certresolver=letsencrypt
        - traefik.http.services.{nome}.loadbalancer.server.port={PORTA}
",
            rede = self.exige("REDE_DO_TRAEFIK"),
            dominio = self.exige("DOMINIO"),
        ));
        s.push_str(&self.servico_do_banco());
        s.push_str(&format!(
            "\nnetworks:\n  interna:\n  traefik:\n    external: true\n    name: {}\n",
            self.exige("REDE_DO_TRAEFIK")
        ));
        let mut volumes = Vec::new();
        if self.volume() {
            volumes.push("dados");
        }
        if self.com_servico_de_banco() {
            volumes.push("banco");
        }
        if !volumes.is_empty() {
            s.push_str("\nvolumes:\n");
            for v in volumes {
                s.push_str(&format!("  {v}:\n"));
            }
        }
        s
    }

    /// As variáveis do servidor, com o valor em YAML.
    fn ambiente(&self) -> Vec<(String, String)> {
        let nome = &self.servico;
        let mut v: Vec<(String, String)> = Vec::new();
        let mut junta = |n: &str, valor: String| v.push((n.to_string(), valor));
        let senha = || self.exige("SENHA_DO_BANCO");
        match self.banco {
            Some(Banco::Postgres) => {
                junta("TITAN_BANCO_URL", format!("postgres://{nome}:{}@{nome}-banco:5432/{nome}", senha()));
            }
            Some(Banco::Mysql) => {
                junta("TITAN_BANCO_URL", format!("mysql://{nome}:{}@{nome}-banco:3306/{nome}", senha()));
            }
            Some(Banco::Sqlite) => junta("TITAN_BANCO_URL", format!("sqlite:///dados/{nome}.db")),
            None => {}
        }
        if self.banco.is_some() {
            junta("TITAN_MIGRAR", "\"1\"".to_string());
        }
        if self.n.segredo {
            junta("TITAN_SEGREDO", self.exige("TITAN_SEGREDO"));
        }
        if self.n.url {
            junta("TITAN_URL", format!("https://{}", self.exige("DOMINIO")));
        }
        if self.n.arquivos {
            // `s3://balde?endpoint=...`, com TITAN_S3_CHAVE e TITAN_S3_SEGREDO.
            junta("TITAN_ARQUIVOS", "disco:/dados/arquivos".to_string());
        }
        if self.n.email {
            junta("TITAN_SMTP_URL", self.exige("TITAN_SMTP_URL"));
            junta("TITAN_EMAIL_DE", self.exige("TITAN_EMAIL_DE"));
        }
        for p in &self.n.oidc {
            let base = format!("TITAN_OIDC_{}", p.nome.to_ascii_uppercase());
            for (campo, falta) in [("EMISSOR", p.emissor.is_none()), ("CLIENTE", p.cliente.is_none()), ("SEGREDO", true)] {
                if falta {
                    let nome = format!("{base}_{campo}");
                    junta(&nome, self.exige(&nome));
                }
            }
        }
        if self.n.hora_marcada {
            junta("TITAN_FUSO", "America/Sao_Paulo".to_string());
        }
        // As redes do Swarm: é de lá que o Traefik fala, com o IP de quem
        // pediu no `X-Forwarded-For`.
        junta("TITAN_PROXIES", "10.0.0.0/8".to_string());
        if self.n.api {
            junta("TITAN_DOCS", "\"0\"".to_string());
        }
        junta("TITAN_ESPERA_AO_PARAR", "\"5\"".to_string());
        v
    }

    fn servico_do_banco(&self) -> String {
        let nome = &self.servico;
        let (imagem, variaveis, pasta, confere) = match self.banco {
            Some(Banco::Postgres) => (
                "postgres:18-alpine",
                format!(
                    "      POSTGRES_USER: {nome}\n      POSTGRES_DB: {nome}\n      POSTGRES_PASSWORD: {}\n",
                    self.exige("SENHA_DO_BANCO")
                ),
                "/var/lib/postgresql",
                format!("[\"CMD\", \"pg_isready\", \"-U\", \"{nome}\", \"-d\", \"{nome}\"]"),
            ),
            Some(Banco::Mysql) => (
                "mysql:8.4",
                format!(
                    "      MYSQL_USER: {nome}\n      MYSQL_DATABASE: {nome}\n      MYSQL_PASSWORD: {}\n      \
                     MYSQL_RANDOM_ROOT_PASSWORD: \"yes\"\n",
                    self.exige("SENHA_DO_BANCO")
                ),
                "/var/lib/mysql",
                "[\"CMD\", \"mysqladmin\", \"ping\", \"-h\", \"127.0.0.1\", \"--silent\"]".to_string(),
            ),
            _ => return String::new(),
        };
        format!(
            "
  # O banco, só na rede da stack. Para usar um que já existe, apague este
  # serviço e aponte o TITAN_BANCO_URL para ele. O volume é da máquina, e o
  # backup é por sua conta.
  {nome}-banco:
    image: {imagem}
    environment:
{variaveis}    volumes:
      - banco:{pasta}
    networks: [interna]
    healthcheck:
      test: {confere}
      interval: 5s
      timeout: 3s
      retries: 10
    deploy:
      # Nunca dois bancos no mesmo volume.
      update_config:
        order: stop-first
"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n() -> Necessidades {
        Necessidades { nome: "minha_loja".to_string(), servidor: true, ..Necessidades::default() }
    }

    #[test]
    fn t194_o_banco_da_implantacao() {
        let com = |bancos: &[&str]| Necessidades {
            banco: true,
            bancos: bancos.iter().map(|b| b.to_string()).collect(),
            ..n()
        };
        assert_eq!(escolhe_banco(&n(), None), Ok(None));
        assert!(escolhe_banco(&n(), Some("postgres")).expect_err("sem banco").contains("não usa banco"));
        assert_eq!(escolhe_banco(&com(&[]), None), Ok(Some(Banco::Sqlite)));
        assert!(escolhe_banco(&com(&[]), Some("postgres")).expect_err("fora do build").contains("[\"sqlite\", \"postgres\"]"));
        assert_eq!(escolhe_banco(&com(&["sqlite", "postgres"]), None), Ok(Some(Banco::Postgres)));
        assert_eq!(escolhe_banco(&com(&["sqlite"]), None), Ok(Some(Banco::Sqlite)));
        assert_eq!(escolhe_banco(&com(&["postgres", "mysql"]), Some("mysql")), Ok(Some(Banco::Mysql)));
        assert!(escolhe_banco(&com(&[]), Some("oracle")).expect_err("não existe").contains("'oracle'"));
    }

    #[test]
    fn t194_a_base_acompanha_a_glibc() {
        assert!(imagem_base(Some((2, 35))).contains("cc-debian12"));
        assert!(imagem_base(Some((2, 36))).contains("cc-debian12"));
        assert!(imagem_base(Some((2, 39))).contains("cc-debian13"));
        assert!(imagem_base(Some((2, 43))).contains("ubuntu:26.04"));
        assert!(imagem_base(None).contains("distroless"));
        let ubuntu = dockerfile("loja", "ubuntu:26.04", false);
        assert!(ubuntu.contains("\nUSER 65532:65532\n") && !ubuntu.contains("/dados"), "{ubuntu}");
    }

    #[test]
    fn t194_so_o_que_o_programa_usa() {
        let simples = Stack::nova(&n(), None).escreve();
        for ausente in ["TITAN_SEGREDO", "BANCO", "TITAN_MIGRAR", "SMTP", "/dados", "\nvolumes:", "TITAN_DOCS", "TITAN_URL", "FUSO"] {
            assert!(!simples.contains(ausente), "{ausente}: {simples}");
        }
        assert!(simples.contains("\n  minha-loja:\n"), "o nome que o DNS aceita: {simples}");

        let oidc = titanc::manifesto::ProvedorOidc {
            nome: "empresa".to_string(),
            emissor: None,
            cliente: Some("site".to_string()),
            escopos: "openid".to_string(),
        };
        let tudo = Necessidades {
            api: true,
            banco: true,
            arquivos: true,
            email: true,
            url: true,
            segredo: true,
            hora_marcada: true,
            sementes: true,
            oidc: vec![oidc],
            ..n()
        };
        for (_, _, o_que) in Stack::nova(&tudo, Some(Banco::Mysql)).variaveis() {
            assert!(!o_que.contains(['-', '}', '$']), "{o_que}");
        }
        let s = Stack::nova(&tudo, Some(Banco::Mysql)).escreve();
        for presente in [
            "TITAN_BANCO_URL: mysql://minha-loja:${SENHA_DO_BANCO:?a senha do banco}@minha-loja-banco:3306/minha-loja\n",
            "TITAN_MIGRAR: \"1\"\n",
            "TITAN_URL: https://${DOMINIO:?o endereço do site, sem https}\n",
            "TITAN_ARQUIVOS: disco:/dados/arquivos\n",
            "TITAN_OIDC_EMPRESA_EMISSOR: ${TITAN_OIDC_EMPRESA_EMISSOR:?",
            "TITAN_OIDC_EMPRESA_SEGREDO: ${TITAN_OIDC_EMPRESA_SEGREDO:?",
            "TITAN_FUSO: America/Sao_Paulo\n",
            "TITAN_DOCS: \"0\"\n",
            "  dados:\n  banco:\n",
            "/minha_loja semear\n",
        ] {
            assert!(s.contains(presente), "{presente}: {s}");
        }
        assert!(!s.contains("OIDC_EMPRESA_CLIENTE"), "o cliente já está no titan.toml: {s}");
        for (n, banco) in [(&tudo, Some(Banco::Mysql)), (&tudo, Some(Banco::Postgres)), (&tudo, Some(Banco::Sqlite))] {
            let s = Stack::nova(n, banco).escreve();
            let (_, corpo) = s.split_once("\nservices:\n").expect("os serviços");
            let na_raiz: Vec<&str> = corpo.lines().filter(|l| !l.is_empty() && !l.starts_with("  ")).collect();
            assert_eq!(na_raiz, ["networks:", "volumes:"], "o recuo é a estrutura do YAML: {s}");
            for de_dentro in ["\n      - type: tmpfs\n", "\n      update_config:\n", "\n      labels:\n"] {
                assert!(s.contains(de_dentro), "{de_dentro}: {s}");
            }
        }
        let sqlite = Stack::nova(&tudo, Some(Banco::Sqlite)).escreve();
        assert!(sqlite.contains("sqlite:///dados/minha-loja.db\n") && sqlite.contains("replicas: 1\n"), "{sqlite}");
        assert!(!sqlite.contains("SENHA_DO_BANCO"), "{sqlite}");
    }
}
