//! O que o código gerado chama para rodar uma consulta (T150).
//!
//! O `titanc` declara, para cada `modelo`, a [`Tabela`] e o [`Modelo`] (como
//! a linha vira o record), e, para cada enum sem dados de um programa com
//! banco, o [`ParaValor`] e o [`DeValor`] pelo nome da variante. Uma
//! consulta Titan vira uma [`Consulta`] montada passo a passo e, no fim, uma
//! destas funções: [`todos`], [`primeiro`], [`contar`], [`existe`],
//! [`agregado`] e [`selecionar`].
//!
//! O Active Record (T151) também passa por aqui: [`criar`], [`salvar`],
//! [`excluir`], [`buscar`], [`atualizar`] e [`excluir_todos`] (em massa, a
//! partir de uma consulta), e o `com(...)`, que carrega cada relação numa
//! consulta a mais por relação, nunca uma por linha ([`carrega_pertence_a`],
//! [`carrega_tem_muitos`], [`carrega_muitos_para_muitos`]).
//!
//! A conexão é uma só por processo ([`banco`]), aberta na primeira consulta
//! a partir de `TITAN_BANCO_URL`, ou quando o servidor sobe ([`abre`], T152),
//! para que um erro de configuração apareça antes da primeira requisição.
//!
//! T152: a chave estrangeira violada vira o erro do campo que aponta para o
//! que não existe ([`ChaveEstrangeira`]); `excluir` leva junto as ligações
//! de muitos para muitos ([`Ligacao`]), e [`ligar`]/[`desligar`] as criam e
//! desfazem.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use tokio::sync::OnceCell;

use crate::{
    Atualizacao, Banco, Comparacao, Consulta, Dialeto, ErroDeBanco, Exclusao, Expr, Funcao,
    Insercao, Item, Selecao, Tabela, Valor,
};
use titan_runtime::{Data, DataHora, Decimal};

/// O que [`Modelo::carrega`] devolve: o futuro da carga de uma relação.
pub type Carga<'a> = Pin<Box<dyn Future<Output = Result<(), ErroDeBanco>> + Send + 'a>>;

/// Uma coluna "pertence a" (`categoria_id`): o modelo e a tabela de lá.
pub struct ChaveEstrangeira {
    pub coluna: &'static str,
    pub modelo: &'static str,
    pub tabela: &'static Tabela,
}

/// Uma relação muitos para muitos: a tabela de ligação e as duas colunas.
pub struct Ligacao {
    pub relacao: &'static str,
    pub tabela: &'static Tabela,
    pub coluna_daqui: &'static str,
    pub coluna_de_la: &'static str,
}

/// Um `modelo` Titan: a tabela e como a linha (as colunas, na ordem dela)
/// vira o record. As relações saem não carregadas.
pub trait Modelo: Sized + Send {
    /// O nome do modelo no programa, para as mensagens.
    fn nome() -> &'static str;
    fn tabela() -> &'static Tabela;
    fn da_linha(valores: Vec<Valor>) -> Result<Self, ErroDeBanco>;
    /// `0` enquanto o registro não foi gravado.
    fn id(&self) -> i64;
    fn define_id(&mut self, id: i64);
    /// As colunas menos o `id`, na ordem da tabela, para gravar.
    fn valores(&self) -> Vec<(&'static str, Valor)>;
    /// As regras do modelo (o `validar()` gerado): campo → mensagem.
    fn valida(&mut self) -> HashMap<String, String> {
        HashMap::new()
    }
    /// Os campos `automatico` que ainda têm o valor do literal que os
    /// omite (a época) recebem o momento da criação.
    fn preenche_automaticos(&mut self, _agora: DataHora) {}
    /// As colunas "pertence a", para dizer qual campo aponta para o que
    /// não existe quando o banco recusa a chave estrangeira.
    fn chaves_estrangeiras() -> Vec<ChaveEstrangeira> {
        Vec::new()
    }
    /// As relações muitos para muitos daqui: `excluir` apaga as ligações,
    /// e `ligar`/`desligar` as mexem.
    fn ligacoes() -> Vec<Ligacao> {
        Vec::new()
    }
    /// `com(relacao)`: carrega a relação de todas as linhas de uma vez. O
    /// código gerado despacha pelo nome para os `carrega_*` daqui.
    fn carrega<'a>(_b: &'a Banco, _linhas: &'a mut [Self], relacao: &'a str) -> Carga<'a> {
        Box::pin(async move {
            Err(ErroDeBanco::Valor(format!(
                "'{}' não tem a relação '{relacao}'.",
                Self::nome()
            )))
        })
    }
}

/// A chave de uma relação (`categoria_id`), obrigatória ou opcional: o que
/// os `carrega_*` leem das linhas.
pub trait Chave {
    fn chave(&self) -> Option<i64>;
}

impl Chave for i64 {
    fn chave(&self) -> Option<i64> {
        Some(*self)
    }
}

impl Chave for Option<i64> {
    fn chave(&self) -> Option<i64> {
        *self
    }
}

/// Um valor do programa que vai ao banco como parâmetro.
pub trait ParaValor {
    fn para_valor(&self) -> Valor;
}

/// Um valor lido do banco que vira um valor do programa.
pub trait DeValor: Sized {
    fn de_valor(v: Valor) -> Result<Self, ErroDeBanco>;
}

fn tipo_errado(esperado: &str, v: &Valor) -> ErroDeBanco {
    ErroDeBanco::Valor(format!(
        "o banco devolveu {}, e o campo é {esperado}.",
        v.genero()
    ))
}

macro_rules! valor_simples {
    ($t:ty, $variante:ident, $nome:literal) => {
        impl ParaValor for $t {
            fn para_valor(&self) -> Valor {
                Valor::$variante(self.clone())
            }
        }
        impl DeValor for $t {
            fn de_valor(v: Valor) -> Result<Self, ErroDeBanco> {
                match v {
                    Valor::$variante(x) => Ok(x),
                    outro => Err(tipo_errado($nome, &outro)),
                }
            }
        }
    };
}

valor_simples!(i64, Inteiro, "integer");
valor_simples!(String, Texto, "string");
valor_simples!(bool, Booleano, "boolean");
valor_simples!(Decimal, Decimal, "decimal");
valor_simples!(Data, Data, "data");
valor_simples!(DataHora, DataHora, "data_hora");

impl ParaValor for f64 {
    fn para_valor(&self) -> Valor {
        Valor::Float(*self)
    }
}

impl DeValor for f64 {
    fn de_valor(v: Valor) -> Result<Self, ErroDeBanco> {
        match v {
            Valor::Float(x) => Ok(x),
            outro => Err(tipo_errado("float", &outro)),
        }
    }
}

impl<T: ParaValor> ParaValor for Option<T> {
    fn para_valor(&self) -> Valor {
        match self {
            Some(x) => x.para_valor(),
            None => Valor::Nulo,
        }
    }
}

impl<T: DeValor> DeValor for Option<T> {
    fn de_valor(v: Valor) -> Result<Self, ErroDeBanco> {
        match v {
            Valor::Nulo => Ok(None),
            outro => T::de_valor(outro).map(Some),
        }
    }
}

/// O nome da variante de um enum lido do banco (o `DeValor` gerado compara
/// com as variantes).
pub fn texto_da_variante(v: Valor, nome_do_enum: &str) -> Result<String, ErroDeBanco> {
    match v {
        Valor::Texto(s) => Ok(s),
        outro => Err(tipo_errado(nome_do_enum, &outro)),
    }
}

/// O texto gravado não é variante do enum (a coluna foi escrita por fora).
pub fn variante_desconhecida(nome_do_enum: &str, texto: &str) -> ErroDeBanco {
    ErroDeBanco::Valor(format!(
        "o banco devolveu '{texto}', que não é variante de '{nome_do_enum}'."
    ))
}

/// O próximo valor da linha, na ordem das colunas.
pub fn proximo(valores: &mut std::vec::IntoIter<Valor>) -> Result<Valor, ErroDeBanco> {
    valores
        .next()
        .ok_or_else(|| ErroDeBanco::Valor("a linha veio com menos colunas que a tabela.".into()))
}

impl From<ErroDeBanco> for titan_runtime::Erro {
    fn from(e: ErroDeBanco) -> Self {
        match e {
            ErroDeBanco::Invalido { modelo, campos } => titan_runtime::Erro::invalido(&modelo, campos),
            outro => titan_runtime::Erro::novo(outro.to_string()),
        }
    }
}

static BANCO: OnceCell<Banco> = OnceCell::const_new();

/// A conexão do processo, aberta na primeira vez a partir do ambiente
/// (`TITAN_BANCO_URL`, `TITAN_BANCO_POOL`).
pub async fn banco() -> Result<&'static Banco, ErroDeBanco> {
    BANCO.get_or_try_init(Banco::do_ambiente).await
}

/// Abre a conexão do processo agora (o servidor, ao subir).
pub async fn abre() -> Result<(), ErroDeBanco> {
    banco().await.map(|_| ())
}

/// Se o banco responde (T193, o `/_titan/pronto`): uma conexão do pool, que
/// ele confere com uma ida ao banco antes de entregar.
pub async fn responde() -> Result<(), String> {
    let conexao = async { banco().await?.conexao().await };
    conexao.await.map(|_| ()).map_err(|e: ErroDeBanco| e.to_string())
}

async fn linhas(b: &Banco, c: &Consulta) -> Result<Vec<Vec<Valor>>, ErroDeBanco> {
    let sql = c.sql(b.dialeto())?;
    b.busca(&sql)
        .await?
        .iter()
        .map(|l| c.le_linha(l, b.dialeto()))
        .collect()
}

/// As linhas como modelos, sem carregar relação: o que os `carrega_*`
/// usam do outro lado (assim a carga não é recursiva).
async fn modelos<M: Modelo>(b: &Banco, mut c: Consulta) -> Result<Vec<M>, ErroDeBanco> {
    c.selecao = Selecao::Linhas;
    linhas(b, &c).await?.into_iter().map(M::da_linha).collect()
}

/// `consulta.todos()`, com as relações de `com(...)`.
pub async fn todos_em<M: Modelo>(b: &Banco, c: Consulta) -> Result<Vec<M>, ErroDeBanco> {
    let com = c.com.clone();
    let mut ms = modelos::<M>(b, c).await?;
    for relacao in com {
        if !ms.is_empty() {
            M::carrega(b, &mut ms, relacao).await?;
        }
    }
    Ok(ms)
}

/// `consulta.primeiro()`: a primeira linha na ordem pedida, ou `nil`.
pub async fn primeiro_em<M: Modelo>(b: &Banco, c: Consulta) -> Result<Option<M>, ErroDeBanco> {
    Ok(todos_em(b, c.limite(1)).await?.into_iter().next())
}

/// `consulta.contar()`: as linhas, sem olhar `limite` nem `pagina`.
pub async fn contar_em(b: &Banco, mut c: Consulta) -> Result<i64, ErroDeBanco> {
    c.selecao = Selecao::Contar;
    let mut l = linhas(b, &c).await?;
    match l.pop().and_then(|mut v| v.pop()) {
        Some(Valor::Inteiro(n)) => Ok(n),
        outro => Err(ErroDeBanco::Valor(format!("COUNT devolveu {outro:?}."))),
    }
}

/// `consulta.existe()`.
pub async fn existe_em(b: &Banco, mut c: Consulta) -> Result<bool, ErroDeBanco> {
    c.selecao = Selecao::Existe;
    Ok(!linhas(b, &c).await?.is_empty())
}

/// `consulta.soma(valor)` e as outras agregações soltas: uma linha, um
/// valor. A soma sem linhas é 0; a média, o mínimo e o máximo, `nil`.
pub async fn agregado_em<T: DeValor>(
    b: &Banco,
    mut c: Consulta,
    f: Funcao,
    e: Expr,
) -> Result<T, ErroDeBanco> {
    c.selecao = Selecao::Itens(vec![Item::Agregado(f, Some(e))]);
    c.ordem.clear();
    let mut l = linhas(b, &c).await?;
    let v = l.pop().and_then(|mut v| v.pop()).unwrap_or(Valor::Nulo);
    T::de_valor(v)
}

/// `consulta.selecionar({...})`: os itens, e `monta` faz o record de cada
/// linha.
pub async fn selecionar_em<R>(
    b: &Banco,
    mut c: Consulta,
    itens: Vec<Item>,
    monta: fn(std::vec::IntoIter<Valor>) -> Result<R, ErroDeBanco>,
) -> Result<Vec<R>, ErroDeBanco> {
    c.selecao = Selecao::Itens(itens);
    linhas(b, &c)
        .await?
        .into_iter()
        .map(|v| monta(v.into_iter()))
        .collect()
}

pub async fn todos<M: Modelo>(c: Consulta) -> Result<Vec<M>, ErroDeBanco> {
    todos_em(banco().await?, c).await
}

pub async fn primeiro<M: Modelo>(c: Consulta) -> Result<Option<M>, ErroDeBanco> {
    primeiro_em(banco().await?, c).await
}

pub async fn contar(c: Consulta) -> Result<i64, ErroDeBanco> {
    contar_em(banco().await?, c).await
}

pub async fn existe(c: Consulta) -> Result<bool, ErroDeBanco> {
    existe_em(banco().await?, c).await
}

pub async fn agregado<T: DeValor>(c: Consulta, f: Funcao, e: Expr) -> Result<T, ErroDeBanco> {
    agregado_em(banco().await?, c, f, e).await
}

pub async fn selecionar<R>(
    c: Consulta,
    itens: Vec<Item>,
    monta: fn(std::vec::IntoIter<Valor>) -> Result<R, ErroDeBanco>,
) -> Result<Vec<R>, ErroDeBanco> {
    selecionar_em(banco().await?, c, itens, monta).await
}

// ---- Active Record (T151) -------------------------------------------------

/// A mensagem do `unico` violado, no campo.
pub const JA_EXISTE: &str = "já existe outro registro com este valor";

fn id_igual(id: i64) -> Expr {
    Expr::Compara(
        Box::new(Expr::Coluna("id")),
        Comparacao::Igual,
        Box::new(Expr::Valor(Valor::Inteiro(id))),
    )
}

fn agora() -> DataHora {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    DataHora::de_ms(ms).unwrap_or(DataHora::lit(0))
}

fn valida<M: Modelo>(m: &mut M) -> Result<(), ErroDeBanco> {
    let erros = m.valida();
    if erros.is_empty() {
        return Ok(());
    }
    Err(ErroDeBanco::Invalido {
        modelo: M::nome().to_string(),
        campos: erros.into_iter().collect(),
    })
}

/// A coluna de um índice único violado, pelo que cada banco diz: o
/// Postgres dá o nome da restrição (`tabela_coluna_key`, o padrão dele, ou
/// `uq_tabela_coluna`, o das migrações, cortado com hash acima de 63 bytes), o MySQL o põe na mensagem
/// (`for key 'tabela.nome_do_indice'`, que por padrão é o da coluna) e o
/// SQLite diz as colunas (`UNIQUE constraint failed: tabela.coluna`).
pub fn coluna_do_unico(tabela: &Tabela, restricao: Option<&str>, mensagem: &str) -> Option<&'static str> {
    let mut nomes: Vec<&str> = restricao.into_iter().collect();
    if let Some(i) = mensagem.rfind("for key '") {
        let resto = &mensagem[i + "for key '".len()..];
        if let Some(fim) = resto.find('\'') {
            nomes.extend(resto[..fim].rsplit('.').next());
        }
    }
    if let Some(i) = mensagem.find("constraint failed: ") {
        for parte in mensagem[i + "constraint failed: ".len()..].split(',') {
            nomes.extend(parte.trim().rsplit('.').next());
        }
    }
    let t = tabela.nome;
    nomes.into_iter().find_map(|n| {
        tabela.colunas.iter().map(|c| c.nome).find(|c| {
            n == *c || n == titan_esquema::nome_de_restricao("uq", t, c) || n == format!("{t}_{c}_key")
        })
    })
}

/// A mensagem da chave estrangeira que aponta para o que não existe.
fn nao_existe(modelo: &str) -> String {
    format!("não existe '{modelo}' com este id")
}

/// A mensagem de excluir um registro de que outros dependem.
pub const TEM_DEPENDENTES: &str =
    "outros registros apontam para este: exclua-os ou mude-os antes";

fn invalido<M: Modelo>(campos: impl IntoIterator<Item = (String, String)>) -> ErroDeBanco {
    ErroDeBanco::Invalido {
        modelo: M::nome().to_string(),
        campos: campos.into_iter().collect(),
    }
}

/// O erro de gravar `valores`: o `unico` de uma coluna conhecida e a chave
/// estrangeira que aponta para o que não existe viram o erro do campo.
/// Quem não existe é conferido depois do erro, campo a campo.
async fn de_gravacao<M: Modelo>(b: &Banco, e: ErroDeBanco, valores: &[(&'static str, Valor)]) -> ErroDeBanco {
    match &e {
        ErroDeBanco::Unico { restricao, mensagem } => {
            match coluna_do_unico(M::tabela(), restricao.as_deref(), mensagem) {
                Some(coluna) => invalido::<M>([(coluna.to_string(), JA_EXISTE.to_string())]),
                None => e,
            }
        }
        ErroDeBanco::Referencia { .. } => {
            let mut campos = Vec::new();
            for fk in M::chaves_estrangeiras() {
                let Some((_, Valor::Inteiro(id))) = valores.iter().find(|(c, _)| *c == fk.coluna) else {
                    continue;
                };
                match existe_em(b, Consulta::de(fk.tabela).onde(id_igual(*id))).await {
                    Ok(false) => campos.push((fk.coluna.to_string(), nao_existe(fk.modelo))),
                    Ok(true) => {}
                    Err(_) => return e,
                }
            }
            if campos.is_empty() { e } else { invalido::<M>(campos) }
        }
        _ => e,
    }
}

/// Uma escrita de `valores` em `M`, com os erros de [`de_gravacao`].
///
/// No Postgres, um erro dentro de uma transação a invalida até o fim: para
/// conferir quem não existe depois de uma chave estrangeira recusada, a
/// escrita vai num `SAVEPOINT`, desfeito no erro. Os outros bancos seguem
/// com a transação depois de um comando recusado.
async fn grava<M: Modelo, T>(
    b: &Banco,
    valores: &[(&'static str, Valor)],
    escrita: impl Future<Output = Result<T, ErroDeBanco>>,
) -> Result<T, ErroDeBanco> {
    let ponto = b.dialeto() == Dialeto::Postgres
        && crate::em_transacao()
        && !M::chaves_estrangeiras().is_empty();
    if ponto {
        b.executa_texto("SAVEPOINT titan_gravacao").await?;
    }
    match escrita.await {
        Ok(v) => {
            if ponto {
                b.executa_texto("RELEASE SAVEPOINT titan_gravacao").await?;
            }
            Ok(v)
        }
        Err(e) => {
            if ponto {
                b.executa_texto("ROLLBACK TO SAVEPOINT titan_gravacao").await?;
            }
            Err(de_gravacao::<M>(b, e, valores).await)
        }
    }
}

/// O erro de excluir: a chave estrangeira de quem depende do registro vira
/// o erro do `id`.
fn de_exclusao<M: Modelo>(e: ErroDeBanco) -> ErroDeBanco {
    match e {
        ErroDeBanco::Referencia { .. } => invalido::<M>([("id".to_string(), TEM_DEPENDENTES.to_string())]),
        outro => outro,
    }
}

async fn insere<M: Modelo>(b: &Banco, m: &mut M) -> Result<(), ErroDeBanco> {
    valida(m)?;
    m.preenche_automaticos(agora());
    let valores = m.valores();
    let sql = Insercao {
        tabela: M::tabela(),
        valores: valores.clone(),
    }
    .sql(b.dialeto())?;
    let id = grava::<M, _>(b, &valores, b.insere(&sql)).await?;
    m.define_id(id);
    Ok(())
}

/// `Gasto.criar(dados)`: valida, preenche os `automatico`, grava e devolve
/// o registro com o `id`.
pub async fn criar_em<M: Modelo>(b: &Banco, mut m: M) -> Result<M, ErroDeBanco> {
    insere(b, &mut m).await?;
    Ok(m)
}

/// `p:salvar()`: grava um registro novo (`id` 0) ou as colunas de um que
/// já existe. As regras valem nos dois casos.
pub async fn salvar_em<M: Modelo>(b: &Banco, m: &mut M) -> Result<(), ErroDeBanco> {
    if m.id() == 0 {
        return insere(b, m).await;
    }
    valida(m)?;
    let valores = m.valores();
    let sql = Atualizacao {
        tabela: M::tabela(),
        valores: valores.clone(),
        filtro: Some(id_igual(m.id())),
    }
    .sql(b.dialeto())?;
    let mudou = grava::<M, _>(b, &valores, b.executa(&sql)).await?;
    // O MySQL conta só as linhas que mudaram: sem mudança, confere se a
    // linha ainda existe.
    if mudou == 0 && !existe_em(b, Consulta::de(M::tabela()).onde(id_igual(m.id()))).await? {
        return Err(ErroDeBanco::Valor(format!(
            "o registro {} de '{}' não existe mais: foi excluído?",
            m.id(),
            M::nome()
        )));
    }
    Ok(())
}

/// `p:excluir()`, com as ligações de muitos para muitos dele, numa
/// transação. Excluir o que já não existe não é erro.
pub async fn excluir_em<M: Modelo>(b: &Banco, m: &M) -> Result<(), ErroDeBanco> {
    if m.id() == 0 {
        return Err(ErroDeBanco::Valor(format!(
            "o registro de '{}' ainda não foi gravado: não há o que excluir.",
            M::nome()
        )));
    }
    exclui_ids::<M>(b, &[m.id()]).await.map(|_| ())
}

/// Exclui as linhas de `ids` e as ligações delas: as linhas excluídas.
async fn exclui_ids<M: Modelo>(b: &Banco, ids: &[i64]) -> Result<u64, ErroDeBanco> {
    let ligacoes = M::ligacoes();
    let exclui = async {
        let mut total = 0;
        for lote in ids.chunks(IDS_POR_CONSULTA) {
            for l in &ligacoes {
                let sql = Exclusao {
                    tabela: l.tabela,
                    filtro: Some(em(l.coluna_daqui, lote)),
                }
                .sql(b.dialeto())?;
                b.executa(&sql).await?;
            }
            let sql = Exclusao {
                tabela: M::tabela(),
                filtro: Some(em("id", lote)),
            }
            .sql(b.dialeto())?;
            total += b.executa(&sql).await.map_err(de_exclusao::<M>)?;
        }
        Ok(total)
    };
    if ligacoes.is_empty() && ids.len() <= IDS_POR_CONSULTA {
        exclui.await
    } else {
        crate::transacao_em(b, exclui).await
    }
}

/// `Gasto.buscar(id)`, ou `consulta.buscar(id)` (com o `com` dela).
pub async fn buscar_em<M: Modelo>(b: &Banco, c: Consulta, id: i64) -> Result<Option<M>, ErroDeBanco> {
    primeiro_em(b, c.onde(id_igual(id))).await
}

/// A consulta de uma operação em massa: só o filtro conta.
fn so_filtro(c: &Consulta, operacao: &str) -> Result<(), ErroDeBanco> {
    if c.ordem.is_empty() && c.limite.is_none() && c.deslocamento.is_none() && c.grupos.is_empty() {
        return Ok(());
    }
    Err(ErroDeBanco::Valor(format!(
        "`{operacao}` em massa vale para uma consulta com `onde`, sem `ordenar`, `limite`, \
         `pagina` nem `agrupar`."
    )))
}

/// `consulta.atualizar({...})`: as linhas mudadas. As regras dos campos
/// já foram conferidas pelo código gerado, antes daqui.
pub async fn atualizar_em<M: Modelo>(
    b: &Banco,
    c: Consulta,
    valores: Vec<(&'static str, Valor)>,
) -> Result<i64, ErroDeBanco> {
    so_filtro(&c, "atualizar")?;
    let sql = Atualizacao {
        tabela: M::tabela(),
        valores: valores.clone(),
        filtro: c.filtro,
    }
    .sql(b.dialeto())?;
    Ok(grava::<M, _>(b, &valores, b.executa(&sql)).await? as i64)
}

/// `consulta.excluir()`: as linhas excluídas. Com ligações de muitos para
/// muitos, os ids primeiro, e as ligações e as linhas por eles, numa
/// transação.
pub async fn excluir_todos_em<M: Modelo>(b: &Banco, c: Consulta) -> Result<i64, ErroDeBanco> {
    so_filtro(&c, "excluir")?;
    if M::ligacoes().is_empty() {
        let sql = Exclusao {
            tabela: M::tabela(),
            filtro: c.filtro,
        }
        .sql(b.dialeto())?;
        return Ok(b.executa(&sql).await.map_err(de_exclusao::<M>)? as i64);
    }
    crate::transacao_em(b, async {
        let mut c = c;
        c.selecao = Selecao::Itens(vec![Item::Expr(Expr::Coluna("id"))]);
        let ids: Vec<i64> = linhas(b, &c)
            .await?
            .into_iter()
            .filter_map(|l| match l[..] {
                [Valor::Inteiro(id)] => Some(id),
                _ => None,
            })
            .collect();
        Ok(exclui_ids::<M>(b, &ids).await? as i64)
    })
    .await
}

/// A ligação de muitos para muitos de `relacao`, e os dois ids gravados.
fn par_da_ligacao<M: Modelo, O: Modelo>(
    m: &M,
    relacao: &str,
    o: &O,
    verbo: &str,
) -> Result<(Ligacao, i64, i64), ErroDeBanco> {
    let ligacao = M::ligacoes()
        .into_iter()
        .find(|l| l.relacao == relacao)
        .ok_or_else(|| {
            ErroDeBanco::Valor(format!(
                "'{}' não tem a relação muitos para muitos '{relacao}'.",
                M::nome()
            ))
        })?;
    for (id, nome) in [(m.id(), M::nome()), (o.id(), O::nome())] {
        if id == 0 {
            return Err(ErroDeBanco::Valor(format!(
                "o registro de '{nome}' ainda não foi gravado: salve-o antes de {verbo}."
            )));
        }
    }
    Ok((ligacao, m.id(), o.id()))
}

fn do_par(l: &Ligacao, daqui: i64, de_la: i64) -> Expr {
    let igual = |coluna, id| {
        Expr::Compara(
            Box::new(Expr::Coluna(coluna)),
            Comparacao::Igual,
            Box::new(Expr::Valor(Valor::Inteiro(id))),
        )
    };
    Expr::E(vec![igual(l.coluna_daqui, daqui), igual(l.coluna_de_la, de_la)])
}

/// `g:ligar(tags, t)`: grava o par na tabela de ligação. Ligar de novo não
/// muda nada.
pub async fn ligar_em<M: Modelo, O: Modelo>(b: &Banco, m: &M, relacao: &str, o: &O) -> Result<(), ErroDeBanco> {
    let (l, daqui, de_la) = par_da_ligacao(m, relacao, o, "ligá-lo")?;
    if existe_em(b, Consulta::de(l.tabela).onde(do_par(&l, daqui, de_la))).await? {
        return Ok(());
    }
    let sql = Insercao {
        tabela: l.tabela,
        valores: vec![(l.coluna_daqui, Valor::Inteiro(daqui)), (l.coluna_de_la, Valor::Inteiro(de_la))],
    }
    .sql(b.dialeto())?;
    match b.executa(&sql).await {
        // Outra requisição ligou o mesmo par no meio tempo.
        Ok(_) | Err(ErroDeBanco::Unico { .. }) => Ok(()),
        Err(ErroDeBanco::Referencia { .. }) => Err(invalido::<M>([(relacao.to_string(), nao_existe(O::nome()))])),
        Err(e) => Err(e),
    }
}

/// `g:desligar(tags, t)`: apaga o par. Desligar o que não está ligado não é
/// erro.
pub async fn desligar_em<M: Modelo, O: Modelo>(b: &Banco, m: &M, relacao: &str, o: &O) -> Result<(), ErroDeBanco> {
    let (l, daqui, de_la) = par_da_ligacao(m, relacao, o, "desligá-lo")?;
    let sql = Exclusao {
        tabela: l.tabela,
        filtro: Some(do_par(&l, daqui, de_la)),
    }
    .sql(b.dialeto())?;
    b.executa(&sql).await.map(|_| ())
}

pub async fn criar<M: Modelo>(m: M) -> Result<M, ErroDeBanco> {
    criar_em(banco().await?, m).await
}

pub async fn salvar<M: Modelo>(m: &mut M) -> Result<(), ErroDeBanco> {
    salvar_em(banco().await?, m).await
}

pub async fn excluir<M: Modelo>(m: &M) -> Result<(), ErroDeBanco> {
    excluir_em(banco().await?, m).await
}

pub async fn buscar<M: Modelo>(c: Consulta, id: i64) -> Result<Option<M>, ErroDeBanco> {
    buscar_em(banco().await?, c, id).await
}

pub async fn atualizar<M: Modelo>(c: Consulta, valores: Vec<(&'static str, Valor)>) -> Result<i64, ErroDeBanco> {
    atualizar_em::<M>(banco().await?, c, valores).await
}

pub async fn excluir_todos<M: Modelo>(c: Consulta) -> Result<i64, ErroDeBanco> {
    excluir_todos_em::<M>(banco().await?, c).await
}

pub async fn ligar<M: Modelo, O: Modelo>(m: &M, relacao: &str, o: &O) -> Result<(), ErroDeBanco> {
    ligar_em(banco().await?, m, relacao, o).await
}

pub async fn desligar<M: Modelo, O: Modelo>(m: &M, relacao: &str, o: &O) -> Result<(), ErroDeBanco> {
    desligar_em(banco().await?, m, relacao, o).await
}

// ---- As relações de `com(...)` --------------------------------------------

/// Os ids de um `IN` por consulta: os bancos limitam os parâmetros (o
/// SQLite, a 32766).
const IDS_POR_CONSULTA: usize = 1000;

fn em(coluna: &'static str, ids: &[i64]) -> Expr {
    Expr::Em(
        Box::new(Expr::Coluna(coluna)),
        ids.iter().map(|i| Valor::Inteiro(*i)).collect(),
    )
}

fn distintos(mut ids: Vec<i64>) -> Vec<i64> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// "Pertence a" (`com(categoria)`): os registros de lá pelos ids das
/// colunas daqui. `chave` lê a coluna (`None` numa relação opcional
/// vazia); `poe` guarda o carregado (`None` quando a coluna é nula).
pub async fn carrega_pertence_a<M: Send, A: Modelo + Clone>(
    b: &Banco,
    linhas: &mut [M],
    chave: fn(&M) -> Option<i64>,
    poe: fn(&mut M, Option<A>),
) -> Result<(), ErroDeBanco> {
    let ids = distintos(linhas.iter().filter_map(chave).collect());
    let mut alvos: HashMap<i64, A> = HashMap::new();
    for lote in ids.chunks(IDS_POR_CONSULTA) {
        for a in modelos::<A>(b, Consulta::de(A::tabela()).onde(em("id", lote))).await? {
            alvos.insert(a.id(), a);
        }
    }
    for l in linhas.iter_mut() {
        let alvo = match chave(l) {
            None => None,
            Some(k) => Some(alvos.get(&k).cloned().ok_or_else(|| ErroDeBanco::Referencia {
                mensagem: format!("o registro {k} de '{}' não existe.", A::nome()),
            })?),
        };
        poe(l, alvo);
    }
    Ok(())
}

/// "Tem muitos" (`com(gastos)`): os de lá cuja `coluna_de_la` aponta para
/// cada linha daqui, na ordem do `id`.
pub async fn carrega_tem_muitos<M: Modelo, F: Modelo>(
    b: &Banco,
    linhas: &mut [M],
    coluna_de_la: &'static str,
    chave_de_la: fn(&F) -> Option<i64>,
    poe: fn(&mut M, Vec<F>),
) -> Result<(), ErroDeBanco> {
    let ids = distintos(linhas.iter().map(|l| l.id()).collect());
    let mut grupos: HashMap<i64, Vec<F>> = HashMap::new();
    for lote in ids.chunks(IDS_POR_CONSULTA) {
        let c = Consulta::de(F::tabela())
            .onde(em(coluna_de_la, lote))
            .ordenar(crate::Alvo::Coluna("id"), false);
        for f in modelos::<F>(b, c).await? {
            if let Some(k) = chave_de_la(&f) {
                grupos.entry(k).or_default().push(f);
            }
        }
    }
    for l in linhas.iter_mut() {
        let id = l.id();
        poe(l, grupos.remove(&id).unwrap_or_default());
    }
    Ok(())
}

/// "Muitos para muitos" (`com(tags)`): os pares da tabela de ligação, e
/// depois os de lá, na ordem do `id`.
pub async fn carrega_muitos_para_muitos<M: Modelo, O: Modelo + Clone>(
    b: &Banco,
    linhas: &mut [M],
    ligacao: &'static Tabela,
    coluna_daqui: &'static str,
    coluna_de_la: &'static str,
    poe: fn(&mut M, Vec<O>),
) -> Result<(), ErroDeBanco> {
    let ids = distintos(linhas.iter().map(|l| l.id()).collect());
    let mut pares: Vec<(i64, i64)> = Vec::new();
    for lote in ids.chunks(IDS_POR_CONSULTA) {
        let mut c = Consulta::de(ligacao).onde(em(coluna_daqui, lote));
        c.selecao = Selecao::Itens(vec![
            Item::Expr(Expr::Coluna(coluna_daqui)),
            Item::Expr(Expr::Coluna(coluna_de_la)),
        ]);
        for linha in self::linhas(b, &c).await? {
            if let [Valor::Inteiro(a), Valor::Inteiro(o)] = linha[..] {
                pares.push((a, o));
            }
        }
    }
    let outros_ids = distintos(pares.iter().map(|(_, o)| *o).collect());
    let mut outros: HashMap<i64, O> = HashMap::new();
    for lote in outros_ids.chunks(IDS_POR_CONSULTA) {
        for o in modelos::<O>(b, Consulta::de(O::tabela()).onde(em("id", lote))).await? {
            outros.insert(o.id(), o);
        }
    }
    pares.sort_unstable_by_key(|(a, o)| (*a, *o));
    let mut grupos: HashMap<i64, Vec<O>> = HashMap::new();
    for (a, o) in pares {
        if let Some(outro) = outros.get(&o) {
            grupos.entry(a).or_default().push(outro.clone());
        }
    }
    for l in linhas.iter_mut() {
        let id = l.id();
        poe(l, grupos.remove(&id).unwrap_or_default());
    }
    Ok(())
}
