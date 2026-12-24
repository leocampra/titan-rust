//! Runtime da linguagem Titan.
//!
//! Este crate reúne as funções que o código Rust gerado pelo `titanc` chama em
//! tempo de execução. Na Fase 0 eram apenas duas: `print` (que o Titan original
//! não possui — aqui ela vem da stdlib, não é palavra-chave) e `concat`, que dá
//! suporte ao operador `..`. A Fase 2 acrescenta a superfície de arrays,
//! records e maps: indexação checada, sem nunca expor o `panic!` cru do Rust.
//! A Fase 5 acrescenta [`idiv`], a divisão com piso do operador `//`, e
//! [`shl`]/[`shr`], os deslocamentos com a semântica do Lua (quantidade de
//! deslocamento arbitrária, inclusive negativa).
//!
//! Arrays em Titan são **1-based** (`coder.lua:1994`); a conversão para o
//! 0-based do `Vec` acontece só aqui dentro, num lugar só.

/// Escreve `s` na saída padrão seguido de uma quebra de linha.
///
/// Equivale ao `print` da stdlib do Titan: recebe uma `string` e devolve `nil`.
///
/// ```
/// titan_runtime::print("Olá, mundo!");
/// ```
pub fn print(s: &str) {
    println!("{s}");
}

/// Concatena duas strings, implementando o operador `..` do Titan.
///
/// ```
/// assert_eq!(titan_runtime::concat("Olá, ", "mundo!"), "Olá, mundo!");
/// ```
pub fn concat(a: &str, b: &str) -> String {
    let mut out = String::with_capacity(a.len() + b.len());
    out.push_str(a);
    out.push_str(b);
    out
}

/// Aborta a execução com uma mensagem em português, sem `panic!` cru.
///
/// Nunca retorna. Num programa comum, imprime em `stderr` e encerra o
/// processo com código 1: é a única forma de erro fatal em tempo de execução
/// do Titan — nunca `thread 'main' panicked`, nunca backtrace.
///
/// **No servidor (F2, T127)** um erro de uma requisição não pode derrubar as
/// outras. Depois de [`ativar_modo_servidor`], o erro sobe como um `panic`
/// com carga [`ErroDeExecucao`], que o handler do `titan-web` apanha: a
/// requisição responde 500, o estado volta ao de antes dela, e o servidor
/// segue. As capabilities (`titan-texto`, `titan-io`, `titan-json`,
/// `titan-data`) abortam por aqui também.
pub fn abortar(msg: &str) -> ! {
    if MODO_SERVIDOR.load(std::sync::atomic::Ordering::Relaxed) {
        std::panic::panic_any(ErroDeExecucao(msg.to_string()));
    }
    eprintln!("{msg}");
    std::process::exit(1);
}

static MODO_SERVIDOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Liga o modo servidor de [`abortar`] para o resto do processo.
pub fn ativar_modo_servidor() {
    MODO_SERVIDOR.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// A carga do `panic` de [`abortar`] no modo servidor: a mensagem que o
/// programa comum imprimiria.
#[derive(Debug, Clone, PartialEq)]
pub struct ErroDeExecucao(pub String);

/// Divisão inteira com piso — o `//` do Titan (PRD.md, T61).
///
/// **Não** é o `/` do Rust: o Rust trunca em direção a zero e o Titan/Lua
/// arredonda para menos infinito, então `-7 // 2` é `-4`, não `-3`
/// (`coder.lua:1716-1746`, que inlineia o `luaV_div` do Lua).
///
/// Três detalhes, todos vindos do original:
///
/// - **Divisão por zero aborta** com mensagem em português (o original lança
///   "divide by zero"), em vez de deixar o `panic!` do Rust escapar.
/// - **`b == -1` sai por negação com wrap**, porque `i64::MIN / -1`
///   transborda.
/// - **`div_euclid` não serve**: para divisor negativo ele mantém o resto
///   não-negativo em vez de arredondar para baixo — `(-7).div_euclid(-2)` é
///   `4`, e `-7 // -2` no Titan é `3`. Daí a correção explícita abaixo.
///
/// ```
/// assert_eq!(titan_runtime::idiv(7, 2), 3);
/// assert_eq!(titan_runtime::idiv(-7, 2), -4);
/// ```
pub fn idiv(a: i64, b: i64) -> i64 {
    match idiv_checked(a, b) {
        Ok(q) => q,
        Err(msg) => abortar(&msg),
    }
}

/// `a // b` devolvendo o erro em português em vez de abortar — base
/// testável de [`idiv`], mesmo par `*_checked`/aborta de
/// [`array_get_checked`]/[`array_get`].
pub fn idiv_checked(a: i64, b: i64) -> Result<i64, String> {
    if b == 0 {
        return Err("divisão inteira por zero".to_string());
    }
    if b == -1 {
        // `i64::MIN / -1` transborda; `wrapping_neg` reproduz o
        // `intop(-, 0, m)` do original, que é aritmética com wrap-around.
        return Ok(a.wrapping_neg());
    }
    let q = a / b;
    // Sinais opostos e divisão não exata: o truncamento do Rust ficou uma
    // unidade acima do piso.
    if (a % b != 0) && ((a < 0) != (b < 0)) {
        Ok(q - 1)
    } else {
        Ok(q)
    }
}

/// `a % b` com dois `integer`: o resto truncado (com o sinal de `a`), o mesmo
/// do `%` do Rust — o mapeamento que o PRD fixou na T14 —, mas sem o
/// `panic!` dele. Resto por zero aborta em português, e `i64::MIN % -1`, que
/// transborda no Rust, dá 0. Achado pelo oráculo Rust × JS da T124: antes o
/// `%` saía cru, e `1 % 0` derrubava o programa com uma mensagem em inglês.
///
/// ```
/// assert_eq!(titan_runtime::imod(7, 2), 1);
/// assert_eq!(titan_runtime::imod(-7, 2), -1);
/// ```
pub fn imod(a: i64, b: i64) -> i64 {
    match imod_checked(a, b) {
        Ok(r) => r,
        Err(msg) => abortar(&msg),
    }
}

/// `a % b` devolvendo o erro em português em vez de abortar — base testável
/// de [`imod`].
pub fn imod_checked(a: i64, b: i64) -> Result<i64, String> {
    if b == 0 {
        return Err("resto de divisão inteira por zero".to_string());
    }
    Ok(a.wrapping_rem(b))
}

/// `a << b` com a semântica do Titan (PRD.md, T61).
///
/// **Não** é o `<<` do Rust, que exige `0 <= b < 64` e transborda fora
/// disso — `1 << 64` sequer compila em Rust, e o erro chegaria em inglês
/// sobre código que o usuário não escreveu. No Titan/Lua a quantidade de
/// deslocamento é um inteiro qualquer (`coder.lua:1670-1710`, que reordena o
/// `luaV_shiftl`): deslocamento **negativo inverte a direção** e
/// deslocamento de 64 ou mais zera o resultado.
///
/// O deslocamento é sempre **lógico**, não aritmético: o bit de sinal não se
/// propaga, daí a conta passar por `u64` (`>>` sobre `i64` no Rust
/// propagaria o sinal, divergindo do Lua).
///
/// ```
/// assert_eq!(titan_runtime::shl(1, 10), 1024);
/// assert_eq!(titan_runtime::shl(1, 64), 0);
/// assert_eq!(titan_runtime::shl(1024, -10), 1);
/// ```
pub fn shl(a: i64, b: i64) -> i64 {
    if b <= -64 || b >= 64 {
        return 0;
    }
    if b >= 0 {
        ((a as u64) << b) as i64
    } else {
        ((a as u64) >> -b) as i64
    }
}

/// `a >> b` com a semântica do Titan — [`shl`] com a direção invertida
/// (`coder.lua:1916`), incluindo o deslocamento lógico e o zero fora da
/// faixa.
///
/// ```
/// assert_eq!(titan_runtime::shr(1024, 10), 1);
/// assert_eq!(titan_runtime::shr(1, 64), 0);
/// assert_eq!(titan_runtime::shr(-1, 63), 1);
/// ```
pub fn shr(a: i64, b: i64) -> i64 {
    // `-b` transbordaria só para `i64::MIN`, que já saiu como 0 acima por
    // estar fora da faixa — mas o `wrapping_neg` deixa isso explícito.
    if b <= -64 || b >= 64 {
        return 0;
    }
    shl(a, b.wrapping_neg())
}

/// Lê `v[indice]` (1-based) checando a faixa; devolve o erro em português em
/// vez de abortar. Base para [`array_get`].
pub fn array_get_checked<T: Clone>(v: &[T], indice: i64) -> Result<T, String> {
    if indice == 0 {
        return Err("índice 0 inválido: arrays em Titan começam em 1".to_string());
    }
    if indice < 0 || (indice as usize) > v.len() {
        return Err(format!(
            "índice {indice} fora da faixa (array tem {} elementos)",
            v.len()
        ));
    }
    Ok(v[(indice - 1) as usize].clone())
}

/// Lê `v[indice]` (1-based). Aborta com mensagem em português se `indice` for
/// 0, negativo ou além do fim do array.
pub fn array_get<T: Clone>(v: &[T], indice: i64) -> T {
    match array_get_checked(v, indice) {
        Ok(val) => val,
        Err(msg) => abortar(&msg),
    }
}

/// Referência mutável a `v[indice]` (1-based) checando a faixa. Base para
/// [`array_get_mut`].
pub fn array_get_mut_checked<T>(v: &mut [T], indice: i64) -> Result<&mut T, String> {
    if indice == 0 {
        return Err("índice 0 inválido: arrays em Titan começam em 1".to_string());
    }
    if indice < 0 || (indice as usize) > v.len() {
        return Err(format!(
            "índice {indice} fora da faixa (array tem {} elementos)",
            v.len()
        ));
    }
    Ok(&mut v[(indice - 1) as usize])
}

/// Referência mutável a `v[indice]` (1-based). Aborta com mensagem em
/// português se `indice` for 0, negativo ou além do fim do array.
pub fn array_get_mut<T>(v: &mut [T], indice: i64) -> &mut T {
    match array_get_mut_checked(v, indice) {
        Ok(val) => val,
        Err(msg) => abortar(&msg),
    }
}

/// Escreve `v[indice] = valor` (1-based) checando a faixa; devolve o erro em
/// português em vez de abortar. Base para [`array_set`].
///
/// Implementa a decisão 5 do plano: escreve em `1..#v`, faz **push** em
/// `#v + 1`, rejeita o resto.
pub fn array_set_checked<T>(v: &mut Vec<T>, indice: i64, valor: T) -> Result<(), String> {
    if indice == 0 {
        return Err("índice 0 inválido: arrays em Titan começam em 1".to_string());
    }
    if indice < 0 || (indice as usize) > v.len() + 1 {
        return Err(format!(
            "índice {indice} fora da faixa (array tem {} elementos; só é possível escrever em \
             1..{} ou fazer append em {})",
            v.len(),
            v.len(),
            v.len() + 1
        ));
    }
    if indice as usize == v.len() + 1 {
        v.push(valor);
    } else {
        v[(indice - 1) as usize] = valor;
    }
    Ok(())
}

/// Escreve `v[indice] = valor` (1-based). Aborta com mensagem em português se
/// `indice` for 0, negativo ou for além de `#v + 1`.
pub fn array_set<T>(v: &mut Vec<T>, indice: i64, valor: T) {
    if let Err(msg) = array_set_checked(v, indice, valor) {
        abortar(&msg);
    }
}

/// Tamanho do array — implementa o operador `#` do Titan sobre arrays.
pub fn array_len<T>(v: &[T]) -> i64 {
    v.len() as i64
}

/// `#m` sobre um map (T118): o número de entradas.
pub fn map_len<K, V>(m: &std::collections::HashMap<K, V>) -> i64 {
    m.len() as i64
}

/// Tamanho da string em bytes — implementa o operador `#` do Titan sobre
/// strings.
pub fn string_len(s: &str) -> i64 {
    s.len() as i64
}

/// Lê `m[chave]`, devolvendo o erro em português em vez de abortar. Base para
/// [`map_get`].
pub fn map_get_checked<K, V>(m: &std::collections::HashMap<K, V>, chave: &K) -> Result<V, String>
where
    K: std::hash::Hash + Eq,
    V: Clone,
{
    m.get(chave)
        .cloned()
        .ok_or_else(|| "chave não encontrada no map".to_string())
}

/// Lê `m[chave]`. Aborta com mensagem em português se a chave não existir.
pub fn map_get<K, V>(m: &std::collections::HashMap<K, V>, chave: &K) -> V
where
    K: std::hash::Hash + Eq,
    V: Clone,
{
    match map_get_checked(m, chave) {
        Ok(val) => val,
        Err(msg) => abortar(&msg),
    }
}

/// Escreve `m[chave] = valor`. Maps em Titan não têm noção de faixa — sempre
/// insere ou substitui, nunca falha.
pub fn map_set<K, V>(m: &mut std::collections::HashMap<K, V>, chave: K, valor: V)
where
    K: std::hash::Hash + Eq,
{
    m.insert(chave, valor);
}

/// Referência mutável a `m[chave]`, devolvendo o erro em português em vez de
/// abortar. Base para [`map_get_mut`] — mesmo papel de
/// [`array_get_mut_checked`], necessário para escrever através de um `v` que
/// é ele mesmo o valor de outro composto (`m[chave][i] = x`,
/// `f(m[chave])` quando o parâmetro é composto): sem uma referência real ao
/// lugar dentro do `HashMap`, a escrita só alcançaria uma cópia.
pub fn map_get_mut_checked<'a, K, V>(
    m: &'a mut std::collections::HashMap<K, V>,
    chave: &K,
) -> Result<&'a mut V, String>
where
    K: std::hash::Hash + Eq,
{
    m.get_mut(chave)
        .ok_or_else(|| "chave não encontrada no map".to_string())
}

/// Referência mutável a `m[chave]`. Aborta com mensagem em português se a
/// chave não existir.
pub fn map_get_mut<'a, K, V>(m: &'a mut std::collections::HashMap<K, V>, chave: &K) -> &'a mut V
where
    K: std::hash::Hash + Eq,
{
    match map_get_mut_checked(m, chave) {
        Ok(val) => val,
        Err(msg) => abortar(&msg),
    }
}

// ---- `value`: o tipo dinâmico do gradual typing (T70) -------------------

/// O tipo `value` do Titan — o topo do gradual typing, para onde **qualquer**
/// tipo pode ser convertido com `as` (PRD.md, T70).
///
/// É um `enum` boxado, e não um ponteiro cru ou um `Box<dyn Any>`, por três
/// razões que se sustentam juntas:
///
/// - **`PartialEq` estrutural sai de graça** — `value` precisa comparar
///   valores, não endereços, e `dyn Any` não dá isso sem downcast manual
///   variante a variante.
/// - **A conversão de volta erra com mensagem em português.** Um downcast de
///   `Any` falha com `None` e sem contexto; aqui a variante errada vira texto
///   que diz qual tipo estava guardado.
/// - **O conjunto de tipos é fechado.** Titan não tem tipos abertos em tempo
///   de execução, então enumerar as variantes é fiel à linguagem e ainda
///   deixa o `match` do runtime exaustivo.
///
/// Os compostos entram **por valor** (`Vec<Value>`, `HashMap<..>`,
/// `Box<Value>`), homogeneizados para `Value` em vez de genéricos sobre `T`:
/// um `{integer}` e um `{string}` precisam caber no mesmo `value`, e um
/// `Value` genérico não seria um tipo só. Isso é coerente com o ADR 0006 —
/// converter para `value` **copia** o composto, não o aliasa.
///
/// `Record` guarda o nome do tipo ao lado dos campos porque o `equals` de
/// records é nominal (`types.rs`), então dois records de campos iguais e
/// nomes diferentes não podem sair iguais aqui.
#[derive(Clone, Debug)]
pub enum Value {
    Nil,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Record {
        nome: String,
        campos: Vec<(String, Value)>,
    },
    /// `T?` já preenchido. O `nil` de um opcional vazio é [`Value::Nil`], e
    /// não `Option(None)`: `value` já tem um "ausente" só, e ter dois
    /// faria `nil as value` diferir de `(nil as integer?) as value`.
    Option(Box<Value>),
}

/// Igualdade **estrutural**, com um cuidado que o `derive` não teria:
/// `Value::Map` guarda os pares num `Vec` e a ordem em que eles saíram do
/// `HashMap` de origem é não especificada, então dois maps iguais podem ter
/// vetores em ordens diferentes. A comparação é feita como **conjunto de
/// pares** — mesmo tamanho e cada par do primeiro presente no segundo.
///
/// É quadrática, e de propósito: a chave é um `Value`, que não é `Hash` (um
/// `f64` dentro impediria), e maps convertidos para `value` são pequenos por
/// natureza — comparar dois deles não é caminho quente.
///
/// `Record` compara **nominalmente** primeiro (o `nome`), fiel ao `equals` de
/// records do checker: dois records de campos idênticos e nomes diferentes
/// não são iguais.
impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Nil, Value::Nil) => true,
            (Value::Boolean(a), Value::Boolean(b)) => a == b,
            (Value::Integer(a), Value::Integer(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::String(a), Value::String(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => a == b,
            (Value::Map(a), Value::Map(b)) => {
                a.len() == b.len() && a.iter().all(|par| b.contains(par))
            }
            (
                Value::Record {
                    nome: n1,
                    campos: c1,
                },
                Value::Record {
                    nome: n2,
                    campos: c2,
                },
            ) => n1 == n2 && c1 == c2,
            (Value::Option(a), Value::Option(b)) => a == b,
            _ => false,
        }
    }
}

/// Nome Titan do tipo guardado — o mesmo texto que `checker::type_name`
/// usa, para a mensagem de erro falar a língua do programa e não a do Rust.
pub fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::Nil => "nil",
        Value::Boolean(_) => "boolean",
        Value::Integer(_) => "integer",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Map(_) => "map",
        Value::Record { .. } => "record",
        Value::Option(_) => "opcional",
    }
}

/// Erro padrão de descida de `value`: diz o tipo pedido e o guardado, em
/// português, como toda falha de execução do Titan.
fn erro_de_value(esperado: &str, v: &Value) -> String {
    format!(
        "`value` não guarda um {esperado}: guarda um {}",
        value_type_name(v)
    )
}

/// `v as boolean` sobre um `value`. Base checada de [`value_to_boolean`].
pub fn value_to_boolean_checked(v: &Value) -> Result<bool, String> {
    match v {
        Value::Boolean(b) => Ok(*b),
        outro => Err(erro_de_value("boolean", outro)),
    }
}

/// `v as boolean`. Aborta com mensagem em português se o `value` guardar
/// outro tipo.
pub fn value_to_boolean(v: &Value) -> bool {
    match value_to_boolean_checked(v) {
        Ok(b) => b,
        Err(msg) => abortar(&msg),
    }
}

/// `v as integer` sobre um `value`. Base checada de [`value_to_integer`].
///
/// **Não** aceita um `Value::Float` guardado: `value` preserva o tipo que
/// entrou, e converter float→integer aqui em silêncio esconderia a truncagem
/// atrás de um cast que o programador escreveu como se fosse seguro. Quem
/// quer os dois passos escreve os dois: `v as float as integer`.
pub fn value_to_integer_checked(v: &Value) -> Result<i64, String> {
    match v {
        Value::Integer(i) => Ok(*i),
        outro => Err(erro_de_value("integer", outro)),
    }
}

/// `v as integer`. Aborta com mensagem em português se o `value` guardar
/// outro tipo.
pub fn value_to_integer(v: &Value) -> i64 {
    match value_to_integer_checked(v) {
        Ok(i) => i,
        Err(msg) => abortar(&msg),
    }
}

/// `v as float` sobre um `value`. Base checada de [`value_to_float`].
///
/// Simétrico a [`value_to_integer_checked`]: um `Value::Integer` guardado
/// **não** vira float sozinho.
pub fn value_to_float_checked(v: &Value) -> Result<f64, String> {
    match v {
        Value::Float(f) => Ok(*f),
        outro => Err(erro_de_value("float", outro)),
    }
}

/// `v as float`. Aborta com mensagem em português se o `value` guardar outro
/// tipo.
pub fn value_to_float(v: &Value) -> f64 {
    match value_to_float_checked(v) {
        Ok(f) => f,
        Err(msg) => abortar(&msg),
    }
}

/// `v as string` sobre um `value`. Base checada de [`value_to_string`].
///
/// **Não** formata o valor guardado: `value` não é `tostring`. Um
/// `Value::Integer` aqui é erro, não `"42"` — converter em silêncio faria o
/// cast mentir sobre o que aconteceu (ADR 0010: `string` é sempre `string`).
pub fn value_to_string_checked(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        outro => Err(erro_de_value("string", outro)),
    }
}

/// `v as string`. Aborta com mensagem em português se o `value` guardar outro
/// tipo.
pub fn value_to_string(v: &Value) -> String {
    match value_to_string_checked(v) {
        Ok(s) => s,
        Err(msg) => abortar(&msg),
    }
}

// ---- Fronteira de FFI (T73) --------------------------------------------
//
// `foreign function` (ADR 0025) deixa passar escalares e `string`. Escalares
// atravessam sem conversão nenhuma (`i64`/`f64`/`bool` já são o que a ABI C
// espera); `string` é a única que precisa de trabalho, porque o Titan usa
// `String` (UTF-8, tamanho conhecido) e o C usa `char*` (terminado em zero).
// As duas direções dessa conversão moram aqui, e não inline no Rust gerado,
// pelo mesmo motivo de `array_get`: o caso de erro tem de sair em português,
// e não como um `panic!` cru ou uma leitura de memória inválida.

/// `string` do Titan → `CString`, para passar como argumento de uma
/// `foreign function`.
///
/// O valor devolvido é o **dono** dos bytes: o Rust gerado o mantém vivo numa
/// ligação `let` durante toda a chamada, e só então passa `.as_ptr()`. Ligar
/// o ponteiro a um temporário seria um dangling pointer clássico.
///
/// Uma `string` Titan com byte zero no meio não tem representação em C —
/// o `char*` terminaria cedo, e a função externa leria menos do que o
/// programa escreveu. Abortar é a única saída honesta.
pub fn ffi_cstring(s: &str) -> std::ffi::CString {
    match std::ffi::CString::new(s) {
        Ok(c) => c,
        Err(_) => abortar(
            "erro: string com byte zero no meio não pode ser passada a uma `foreign function` \
             (em C a string termina no primeiro zero).",
        ),
    }
}

/// `char*` devolvido por uma `foreign function` → `string` do Titan.
///
/// Bytes que não formam UTF-8 válido viram `U+FFFD` (`to_string_lossy`), no
/// mesmo espírito do ADR 0010: uma `string` Titan é sempre uma `string`
/// válida, nunca bytes crus que estouram mais adiante.
///
/// # Safety
///
/// `p` precisa ser nulo ou apontar para uma sequência de bytes terminada em
/// zero, válida durante esta chamada. É a garantia que o programador assume
/// ao escrever `foreign function` — o compilador não pode verificá-la, e é
/// exatamente por isso que a declaração é explícita.
pub unsafe fn ffi_string(p: *const std::os::raw::c_char) -> String {
    if p.is_null() {
        abortar(
            "erro: `foreign function` devolveu um ponteiro nulo onde o programa esperava \
             uma string.",
        );
    }
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

// ---- T116: efeitos `falivel` e `assincrono` ------------------------------

/// Um erro de infraestrutura (T116): arquivo que não abre, conexão que cai,
/// tempo negativo. É o `E` de todo `Result` que o código gerado devolve
/// quando a função tem o efeito `falivel`, e o programa Titan nunca o vê:
/// o `?` o leva até o `main` ([`encerrar`]) ou, na F2, até a rota.
///
/// A mensagem é sempre em português e já diz o que aconteceu — ela vai
/// direto para o usuário.
///
/// `campos` (T151) não é vazio quando o erro é de dado inválido: as regras
/// de um modelo que falharam antes de gravar, ou o `unico` que o banco
/// recusou. É o mapa campo → mensagem do `validar()` (T118), e na rota vira
/// o 422 da F2, e não o 500.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Erro {
    pub mensagem: String,
    pub campos: std::collections::BTreeMap<String, String>,
}

impl Erro {
    pub fn novo(mensagem: impl Into<String>) -> Self {
        Erro {
            mensagem: mensagem.into(),
            campos: std::collections::BTreeMap::new(),
        }
    }

    /// O registro de `modelo` não passou: a mensagem junta os campos, na
    /// ordem do nome, para o `main` que não trata o erro.
    pub fn invalido(
        modelo: &str,
        campos: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let campos: std::collections::BTreeMap<String, String> = campos.into_iter().collect();
        let lista: Vec<String> = campos.iter().map(|(c, m)| format!("{c}: {m}")).collect();
        Erro {
            mensagem: format!("o registro de '{modelo}' é inválido: {}.", lista.join("; ")),
            campos,
        }
    }
}

impl std::fmt::Display for Erro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.mensagem)
    }
}

impl std::error::Error for Erro {}

/// O fim de um `main` falível: o código de saída do programa, ou — se um
/// erro subiu até aqui — a mensagem dele em stderr e o código 1. É o mesmo
/// comportamento que `abortar` dava a um erro de capability antes da T116.
pub fn encerrar(resultado: Result<i64, Erro>) -> i64 {
    match resultado {
        Ok(codigo) => codigo,
        Err(erro) => {
            eprintln!("{erro}");
            1
        }
    }
}

/// Roda o `main` assíncrono até o fim, num executor de uma thread só — o
/// equivalente ao `#[tokio::main(flavor = "current_thread")]`, sem a macro
/// (e sem compilar `syn` em todo programa). Só existe com a feature
/// `assincrono`, que o titanc liga quando a `main` tem esse efeito.
#[cfg(feature = "assincrono")]
pub fn executar<F: std::future::Future>(futuro: F) -> F::Output {
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|e| {
            eprintln!("não foi possível iniciar o executor assíncrono: {e}");
            std::process::exit(1);
        });
    executor.block_on(futuro)
}

/// O tipo `decimal` (T146): ponto fixo exato, o mesmo do `decimal.js`.
pub mod decimal;
pub use decimal::Decimal;
pub mod datas;
pub use datas::{Data, DataHora};
pub mod relacao;
pub use relacao::Relacao;

/// O render dos templates (Titan Web, T136): o código que o desaçúcar da
/// `visao` gera chama estas três funções. O alvo JS tem as mesmas, com o
/// mesmo resultado, em `titan-cliente/js/nucleo.js`.
pub mod html {
    /// Escapa texto para dentro de um elemento ou de um atributo entre
    /// aspas: `&`, `<`, `>`, `"` e `'`.
    pub fn escapa(s: &str) -> String {
        let mut saida = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '&' => saida.push_str("&amp;"),
                '<' => saida.push_str("&lt;"),
                '>' => saida.push_str("&gt;"),
                '"' => saida.push_str("&quot;"),
                '\'' => saida.push_str("&#39;"),
                c => saida.push(c),
            }
        }
        saida
    }

    /// `{x}` de um `T?` no template (T190): o `nil` não escreve nada.
    pub fn opcional<T: ToString>(v: &Option<T>) -> String {
        v.as_ref().map_or_else(String::new, T::to_string)
    }

    /// Um URL vindo de dado (`href={x}`, `src={x}`): `javascript:`,
    /// `vbscript:` e `data:` viram `#`. O navegador ignora tabulação e
    /// quebra de linha dentro do URL e os espaços e controles do começo, e
    /// por isso a conferência também ignora.
    pub fn url_segura(s: &str) -> String {
        let limpo: String = s
            .chars()
            .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
            .collect();
        let limpo = limpo.trim_start_matches(|c: char| c <= ' ');
        let fim = limpo.find([':', '/', '?', '#']).unwrap_or(limpo.len());
        if limpo[fim..].starts_with(':') {
            let esquema = limpo[..fim].to_ascii_lowercase();
            if matches!(esquema.as_str(), "javascript" | "vbscript" | "data") {
                return "#".to_string();
            }
        }
        s.to_string()
    }

    /// Um argumento de `rota(nome, args)` (T158) como segmento de caminho:
    /// fora as letras e os dígitos ASCII e `-`, `.`, `_` e `~` (os "não
    /// reservados" da RFC 3986), cada byte do UTF-8 vira `%XX`. Assim uma
    /// `/`, um `?` ou um `..` do dado não mudam a rota. O `segmento` do
    /// `nucleo.js` faz o mesmo.
    pub fn segmento<T: std::fmt::Display + ?Sized>(valor: &T) -> String {
        let texto = valor.to_string();
        let mut saida = String::with_capacity(texto.len());
        for b in texto.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                saida.push(b as char);
            } else {
                saida.push_str(&format!("%{b:02X}"));
            }
        }
        // `.` e `..` sozinhos seriam lidos como o diretório atual e o de
        // cima: codificados, o roteador os recebe como texto.
        match saida.as_str() {
            "." => "%2E".to_string(),
            ".." => "%2E%2E".to_string(),
            _ => saida,
        }
    }

    /// As partes do HTML, numa string só.
    pub fn junta(partes: &mut [String]) -> String {
        partes.concat()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn escapa_os_cinco_caracteres() {
            assert_eq!(escapa("<a href=\"x\">'&'</a> ç"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt; ç");
        }

        #[test]
        fn url_segura_bloqueia_os_esquemas_perigosos() {
            for ruim in ["javascript:alert(1)", " JavaScript:x", "java\tscript:x", "\u{1}vbscript:x", "data:text/html,x"] {
                assert_eq!(url_segura(ruim), "#", "{ruim:?}");
            }
            for bom in ["/a/b?c=javascript:x", "https://x.com", "mailto:a@b.c", "#topo", "a:b/c", "rel/javascript:x"] {
                assert_eq!(url_segura(bom), bom);
            }
        }

        #[test]
        fn segmento_codifica_o_que_nao_e_reservado() {
            assert_eq!(segmento(&42i64), "42");
            assert_eq!(segmento(&-7i64), "-7");
            assert_eq!(segmento("a b/c?d#e%f"), "a%20b%2Fc%3Fd%23e%25f");
            assert_eq!(segmento("pão"), "p%C3%A3o");
            assert_eq!(segmento("A-z_0.9~"), "A-z_0.9~");
            assert_eq!(segmento(".."), "%2E%2E");
            assert_eq!(segmento("."), "%2E");
            assert_eq!(segmento(""), "");
        }

        #[test]
        fn junta_concatena() {
            assert_eq!(junta(&mut ["<p>".into(), "x".into(), "</p>".into()]), "<p>x</p>");
        }
    }
}

// ---- T118: validação de campos ------------------------------------------

/// As conferências que o `validar()` gerado chama (T118). Cada uma registra
/// no mapa caminho do campo → mensagem, em português, e só a **primeira**
/// falha de cada caminho fica — é a que o formulário mostra ao lado do campo.
pub mod validacao {
    use std::collections::HashMap;

    pub type Erros = HashMap<String, String>;

    fn registra(erros: &mut Erros, campo: &str, mensagem: String) {
        erros.entry(campo.to_string()).or_insert(mensagem);
    }

    fn quantidade(min: i64, max: i64, singular: &str, plural: &str) -> String {
        if min == max {
            let unidade = if min == 1 { singular } else { plural };
            format!("deve ter exatamente {min} {unidade}")
        } else {
            format!("deve ter entre {min} e {max} {plural}")
        }
    }

    /// `tamanho a..b` numa string: conta caracteres, não bytes.
    pub fn tamanho_texto(erros: &mut Erros, campo: &str, valor: &str, min: i64, max: i64) {
        let n = valor.chars().count() as i64;
        if n < min || n > max {
            registra(erros, campo, quantidade(min, max, "caractere", "caracteres"));
        }
    }

    /// `tamanho a..b` num array ou map.
    pub fn tamanho_itens(
        erros: &mut Erros,
        campo: &str,
        n: usize,
        min: i64,
        max: i64,
        singular: &str,
        plural: &str,
    ) {
        let n = n as i64;
        if n < min || n > max {
            registra(erros, campo, quantidade(min, max, singular, plural));
        }
    }

    pub fn minimo_inteiro(erros: &mut Erros, campo: &str, valor: i64, min: i64) {
        if valor < min {
            registra(erros, campo, format!("deve ser no mínimo {min}"));
        }
    }

    pub fn maximo_inteiro(erros: &mut Erros, campo: &str, valor: i64, max: i64) {
        if valor > max {
            registra(erros, campo, format!("deve ser no máximo {max}"));
        }
    }

    /// `NaN` nunca passa: não é "no mínimo" nada.
    pub fn minimo_float(erros: &mut Erros, campo: &str, valor: f64, min: f64) {
        if valor.is_nan() || valor < min {
            registra(erros, campo, format!("deve ser no mínimo {min}"));
        }
    }

    pub fn maximo_float(erros: &mut Erros, campo: &str, valor: f64, max: f64) {
        if valor.is_nan() || valor > max {
            registra(erros, campo, format!("deve ser no máximo {max}"));
        }
    }

    /// `minimo` num `decimal` (T146): pelo valor, com o limite como foi
    /// escrito.
    pub fn minimo_decimal(erros: &mut Erros, campo: &str, valor: crate::Decimal, min: crate::Decimal) {
        if valor < min {
            registra(erros, campo, format!("deve ser no mínimo {min}"));
        }
    }

    pub fn maximo_decimal(erros: &mut Erros, campo: &str, valor: crate::Decimal, max: crate::Decimal) {
        if valor > max {
            registra(erros, campo, format!("deve ser no máximo {max}"));
        }
    }

    /// `formato email`: uma `@`, parte local e domínio não vazios, domínio
    /// com ponto e rótulos não vazios, sem espaço; até 254 caracteres. É a
    /// conferência de forma — se a caixa existe, só um e-mail de verdade diz.
    pub fn email(erros: &mut Erros, campo: &str, valor: &str) {
        if !e_email(valor) {
            registra(erros, campo, "deve ser um e-mail válido".to_string());
        }
    }

    pub fn e_email(v: &str) -> bool {
        if v.len() > 254 || v.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return false;
        }
        let Some((local, dominio)) = v.split_once('@') else {
            return false;
        };
        !local.is_empty()
            && !dominio.contains('@')
            && dominio.contains('.')
            && dominio.split('.').all(|rotulo| {
                !rotulo.is_empty() && !rotulo.starts_with('-') && !rotulo.ends_with('-')
            })
    }

    /// `formato url`: `http://` ou `https://` seguido de um host sem espaço.
    pub fn url(erros: &mut Erros, campo: &str, valor: &str) {
        if !e_url(valor) {
            registra(
                erros,
                campo,
                "deve ser uma URL válida (http:// ou https://)".to_string(),
            );
        }
    }

    pub fn e_url(v: &str) -> bool {
        let resto = v
            .strip_prefix("https://")
            .or_else(|| v.strip_prefix("http://"));
        let Some(resto) = resto else {
            return false;
        };
        let host = resto.split(['/', '?', '#']).next().unwrap_or("");
        !host.is_empty()
            && !v.chars().any(|c| c.is_whitespace() || c.is_control())
            && !host.starts_with('.')
            && !host.ends_with('.')
    }

    pub fn um_de_texto(erros: &mut Erros, campo: &str, valor: &str, opcoes: &[&str]) {
        if !opcoes.contains(&valor) {
            registra(
                erros,
                campo,
                format!("deve ser um destes: {}", opcoes.join(", ")),
            );
        }
    }

    pub fn um_de_inteiro(erros: &mut Erros, campo: &str, valor: i64, opcoes: &[i64]) {
        if !opcoes.contains(&valor) {
            let lista: Vec<String> = opcoes.iter().map(|n| n.to_string()).collect();
            registra(
                erros,
                campo,
                format!("deve ser um destes: {}", lista.join(", ")),
            );
        }
    }

    /// `formato "regex"`: a expressão tem de casar com o valor **inteiro**.
    /// Cada padrão é compilado uma vez por processo.
    #[cfg(feature = "regex")]
    pub fn formato(erros: &mut Erros, campo: &str, valor: &str, padrao: &str) {
        use std::sync::{LazyLock, Mutex};
        static CACHE: LazyLock<Mutex<HashMap<String, Option<regex::Regex>>>> =
            LazyLock::new(|| Mutex::new(HashMap::new()));
        let casa = {
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            cache
                .entry(padrao.to_string())
                .or_insert_with(|| regex::Regex::new(&format!("^(?:{padrao})$")).ok())
                .as_ref()
                .is_some_and(|re| re.is_match(valor))
        };
        if !casa {
            registra(erros, campo, "não está no formato esperado".to_string());
        }
    }

    /// Os erros de um record aninhado, com o caminho do campo na frente.
    pub fn aninhado(erros: &mut Erros, prefixo: &str, sub: Erros) {
        for (campo, mensagem) in sub {
            erros
                .entry(format!("{prefixo}.{campo}"))
                .or_insert(mensagem);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// T127: no modo servidor, o erro fatal sobe como `panic` com a
    /// mensagem, para o servidor responder 500 e seguir. Nenhum outro teste
    /// deste módulo aborta, então ligar o modo aqui não muda os outros.
    #[test]
    fn abortar_no_modo_servidor_sobe_com_a_mensagem() {
        ativar_modo_servidor();
        let carga = std::panic::catch_unwind(|| array_get(&[1_i64], 5)).expect_err("aborta");
        let erro = carga.downcast_ref::<ErroDeExecucao>().expect("carga do abortar");
        assert_eq!(erro.0, "índice 5 fora da faixa (array tem 1 elementos)");
    }

    #[test]
    fn concat_junta_as_duas_partes() {
        assert_eq!(concat("Olá, ", "mundo!"), "Olá, mundo!");
    }

    #[test]
    fn concat_preserva_utf8_multibyte() {
        // `len()` é em bytes: "ção" ocupa 5 bytes, não 3.
        let s = concat("informa", "ção");
        assert_eq!(s, "informação");
        assert_eq!(s.chars().count(), 10);
    }

    #[test]
    fn concat_com_string_vazia_e_identidade() {
        assert_eq!(concat("", "titan"), "titan");
        assert_eq!(concat("titan", ""), "titan");
    }

    #[test]
    fn print_aceita_str_e_nao_entra_em_panico() {
        print("linha de teste do runtime");
    }

    // --- array_get_checked ---------------------------------------------

    #[test]
    fn array_get_checked_faixa_valida() {
        let v = vec![10, 20, 30];
        assert_eq!(array_get_checked(&v, 1), Ok(10));
        assert_eq!(array_get_checked(&v, 2), Ok(20));
        assert_eq!(array_get_checked(&v, 3), Ok(30));
    }

    #[test]
    fn array_get_checked_indice_zero() {
        let v = vec![10, 20, 30];
        assert_eq!(
            array_get_checked(&v, 0),
            Err("índice 0 inválido: arrays em Titan começam em 1".to_string())
        );
    }

    #[test]
    fn array_get_checked_indice_negativo() {
        let v = vec![10, 20, 30];
        assert_eq!(
            array_get_checked(&v, -1),
            Err("índice -1 fora da faixa (array tem 3 elementos)".to_string())
        );
    }

    #[test]
    fn array_get_checked_alem_do_fim() {
        let v = vec![10, 20, 30];
        assert_eq!(
            array_get_checked(&v, 99),
            Err("índice 99 fora da faixa (array tem 3 elementos)".to_string())
        );
    }

    #[test]
    fn array_get_checked_no_limite_do_fim_falha() {
        // `#v` é válido para leitura, `#v + 1` não é (isso é só para `array_set`).
        let v = vec![10, 20, 30];
        assert_eq!(
            array_get_checked(&v, 4),
            Err("índice 4 fora da faixa (array tem 3 elementos)".to_string())
        );
    }

    // --- array_get_mut_checked ------------------------------------------

    #[test]
    fn array_get_mut_checked_permite_escrever() {
        let mut v = vec![10, 20, 30];
        *array_get_mut_checked(&mut v, 2).unwrap() = 99;
        assert_eq!(v, vec![10, 99, 30]);
    }

    #[test]
    fn array_get_mut_checked_indice_zero() {
        let mut v = vec![10, 20, 30];
        assert_eq!(
            array_get_mut_checked(&mut v, 0),
            Err("índice 0 inválido: arrays em Titan começam em 1".to_string())
        );
    }

    #[test]
    fn array_get_mut_checked_alem_do_fim() {
        let mut v = vec![10, 20, 30];
        assert_eq!(
            array_get_mut_checked(&mut v, 4),
            Err("índice 4 fora da faixa (array tem 3 elementos)".to_string())
        );
    }

    // --- array_set_checked ------------------------------------------------

    #[test]
    fn array_set_checked_escreve_em_faixa_valida() {
        let mut v = vec![10, 20, 30];
        assert_eq!(array_set_checked(&mut v, 1, 100), Ok(()));
        assert_eq!(v, vec![100, 20, 30]);
    }

    #[test]
    fn array_set_checked_escreve_no_limite_do_fim() {
        let mut v = vec![10, 20, 30];
        assert_eq!(array_set_checked(&mut v, 3, 300), Ok(()));
        assert_eq!(v, vec![10, 20, 300]);
    }

    #[test]
    fn array_set_checked_append_em_len_mais_um() {
        let mut v = vec![10, 20, 30];
        assert_eq!(array_set_checked(&mut v, 4, 40), Ok(()));
        assert_eq!(v, vec![10, 20, 30, 40]);
    }

    #[test]
    fn array_set_checked_indice_zero() {
        let mut v = vec![10, 20, 30];
        assert_eq!(
            array_set_checked(&mut v, 0, 1),
            Err("índice 0 inválido: arrays em Titan começam em 1".to_string())
        );
    }

    #[test]
    fn array_set_checked_indice_negativo() {
        let mut v = vec![10, 20, 30];
        assert_eq!(
            array_set_checked(&mut v, -1, 1),
            Err(
                "índice -1 fora da faixa (array tem 3 elementos; só é possível escrever em \
                 1..3 ou fazer append em 4)"
                    .to_string()
            )
        );
    }

    #[test]
    fn array_set_checked_alem_do_fim() {
        let mut v = vec![10, 20, 30];
        assert_eq!(
            array_set_checked(&mut v, 5, 1),
            Err(
                "índice 5 fora da faixa (array tem 3 elementos; só é possível escrever em \
                 1..3 ou fazer append em 4)"
                    .to_string()
            )
        );
    }

    #[test]
    fn array_set_checked_em_array_vazio_faz_append_no_indice_1() {
        let mut v: Vec<i64> = vec![];
        assert_eq!(array_set_checked(&mut v, 1, 42), Ok(()));
        assert_eq!(v, vec![42]);
    }

    // --- array_len / string_len -------------------------------------------

    #[test]
    fn array_len_conta_elementos() {
        assert_eq!(array_len(&[1, 2, 3]), 3);
        assert_eq!(array_len::<i64>(&[]), 0);
    }

    #[test]
    fn string_len_conta_bytes_nao_caracteres() {
        assert_eq!(string_len("abc"), 3);
        assert_eq!(string_len("ção"), 5); // 5 bytes, 3 caracteres.
    }

    // --- map_get_checked / map_set -----------------------------------------

    #[test]
    fn map_set_e_get_com_chave_string() {
        let mut m: HashMap<String, i64> = HashMap::new();
        map_set(&mut m, "a".to_string(), 1);
        assert_eq!(map_get_checked(&m, &"a".to_string()), Ok(1));
    }

    #[test]
    fn map_get_checked_chave_ausente() {
        let m: HashMap<String, i64> = HashMap::new();
        assert_eq!(
            map_get_checked(&m, &"faltando".to_string()),
            Err("chave não encontrada no map".to_string())
        );
    }

    #[test]
    fn map_set_sobrescreve_valor_existente() {
        let mut m: HashMap<String, i64> = HashMap::new();
        map_set(&mut m, "a".to_string(), 1);
        map_set(&mut m, "a".to_string(), 2);
        assert_eq!(map_get_checked(&m, &"a".to_string()), Ok(2));
    }

    #[test]
    fn map_com_chave_integer() {
        let mut m: HashMap<i64, String> = HashMap::new();
        map_set(&mut m, 1, "um".to_string());
        assert_eq!(map_get_checked(&m, &1), Ok("um".to_string()));
        assert_eq!(
            map_get_checked(&m, &2),
            Err("chave não encontrada no map".to_string())
        );
    }

    // --- map_get_mut_checked ------------------------------------------------

    #[test]
    fn map_get_mut_checked_permite_escrever() {
        let mut m: HashMap<String, i64> = HashMap::new();
        map_set(&mut m, "a".to_string(), 1);
        *map_get_mut_checked(&mut m, &"a".to_string()).unwrap() = 99;
        assert_eq!(map_get_checked(&m, &"a".to_string()), Ok(99));
    }

    #[test]
    fn map_get_mut_checked_chave_ausente() {
        let mut m: HashMap<String, i64> = HashMap::new();
        assert_eq!(
            map_get_mut_checked(&mut m, &"faltando".to_string()),
            Err("chave não encontrada no map".to_string())
        );
    }

    // --- idiv ---------------------------------------------------------------

    #[test]
    fn idiv_com_operandos_positivos_e_a_divisao_usual() {
        assert_eq!(idiv(7, 2), 3);
        assert_eq!(idiv(6, 3), 2);
        assert_eq!(idiv(0, 5), 0);
    }

    /// A propriedade que separa `//` do `/` do Rust: sinais opostos
    /// arredondam **para baixo**, não em direção a zero.
    #[test]
    fn idiv_com_sinais_opostos_arredonda_para_baixo() {
        assert_eq!(idiv(-7, 2), -4);
        assert_eq!(idiv(7, -2), -4);
        // Divisão exata não tem o que arredondar, mesmo com sinais opostos.
        assert_eq!(idiv(-6, 2), -3);
        assert_eq!(idiv(6, -2), -3);
    }

    #[test]
    fn idiv_com_dois_negativos_da_quociente_positivo() {
        assert_eq!(idiv(-7, -2), 3);
        assert_eq!(idiv(-6, -3), 2);
    }

    /// `div_euclid` seria a escolha óbvia e está errada para divisor
    /// negativo — este teste fixa a divergência.
    #[test]
    fn idiv_diverge_de_div_euclid_quando_o_divisor_e_negativo() {
        assert_eq!(idiv(-7, -2), 3);
        assert_eq!((-7i64).div_euclid(-2), 4);
    }

    #[test]
    fn idiv_por_menos_um_nao_transborda() {
        assert_eq!(idiv(10, -1), -10);
        assert_eq!(idiv(i64::MIN, -1), i64::MIN);
    }

    // --- shl / shr ---------------------------------------------------------

    #[test]
    fn imod_e_o_resto_truncado_com_o_sinal_do_dividendo() {
        assert_eq!(imod(7, 2), 1);
        assert_eq!(imod(-7, 2), -1);
        assert_eq!(imod(7, -2), 1);
        assert_eq!(imod(-7, -2), -1);
        assert_eq!(imod(0, 5), 0);
    }

    #[test]
    fn imod_por_zero_e_erro_e_por_menos_um_nao_transborda() {
        assert_eq!(
            imod_checked(1, 0),
            Err("resto de divisão inteira por zero".to_string())
        );
        assert_eq!(imod(i64::MIN, -1), 0);
        assert_eq!(imod(i64::MAX, -1), 0);
    }

    #[test]
    fn shift_com_deslocamento_usual() {
        assert_eq!(shl(1, 10), 1024);
        assert_eq!(shr(1024, 10), 1);
        assert_eq!(shl(5, 0), 5);
        assert_eq!(shr(5, 0), 5);
    }

    /// No Titan/Lua um deslocamento negativo inverte a direção — no Rust
    /// nem sequer é representável.
    #[test]
    fn shift_com_deslocamento_negativo_inverte_a_direcao() {
        assert_eq!(shl(1024, -10), 1);
        assert_eq!(shr(1, -10), 1024);
    }

    /// Deslocar 64 ou mais zera; no Rust isso seria overflow — e o rustc
    /// recusa a compilação quando consegue provar, com mensagem em inglês.
    #[test]
    fn shift_fora_da_faixa_zera_em_vez_de_transbordar() {
        assert_eq!(shl(1, 64), 0);
        assert_eq!(shl(1, 1000), 0);
        assert_eq!(shr(1, 64), 0);
        assert_eq!(shl(1, -64), 0);
        assert_eq!(shr(-1, -1000), 0);
        assert_eq!(shl(1, i64::MIN), 0);
        assert_eq!(shr(1, i64::MIN), 0);
    }

    /// O deslocamento do Lua é lógico: o bit de sinal não se propaga, ao
    /// contrário do `>>` do Rust sobre `i64`.
    #[test]
    fn shift_a_direita_e_logico_nao_aritmetico() {
        assert_eq!(shr(-1, 63), 1);
        // O `>>` do Rust sobre i64 propagaria o sinal e daria -1.
        assert_eq!(-1i64 >> 63, -1);
    }

    /// O original lança "divide by zero" em vez de deixar a UB acontecer;
    /// aqui a mensagem chega em português, e [`idiv`] a transforma em
    /// aborto sem `panic!` cru.
    #[test]
    fn idiv_por_zero_devolve_erro_em_portugues() {
        assert_eq!(
            idiv_checked(1, 0),
            Err("divisão inteira por zero".to_string())
        );
    }

    // --- `value` (T70) ----------------------------------------------------

    #[test]
    fn value_desce_para_a_variante_guardada() {
        assert_eq!(value_to_integer_checked(&Value::Integer(42)), Ok(42));
        assert_eq!(value_to_float_checked(&Value::Float(2.5)), Ok(2.5));
        assert_eq!(value_to_boolean_checked(&Value::Boolean(true)), Ok(true));
        assert_eq!(
            value_to_string_checked(&Value::String("oi".to_string())),
            Ok("oi".to_string())
        );
    }

    /// A mensagem nomeia os dois tipos em português — é o que o programa
    /// imprime antes de abortar, e sem ela o usuário só saberia que "deu
    /// errado".
    #[test]
    fn value_de_variante_errada_erra_em_portugues() {
        assert_eq!(
            value_to_integer_checked(&Value::String("oi".to_string())),
            Err("`value` não guarda um integer: guarda um string".to_string())
        );
        assert_eq!(
            value_to_string_checked(&Value::Nil),
            Err("`value` não guarda um string: guarda um nil".to_string())
        );
    }

    /// Descer não converte: um `integer` guardado **não** sai como float, nem
    /// vice-versa. Quem quer a conversão escreve os dois passos, e aí a
    /// truncagem fica visível no fonte.
    #[test]
    fn value_nao_converte_numero_na_descida() {
        assert!(value_to_float_checked(&Value::Integer(3)).is_err());
        assert!(value_to_integer_checked(&Value::Float(3.0)).is_err());
    }

    /// `value` não é `tostring`: um número guardado não vira texto sozinho
    /// (ADR 0010).
    #[test]
    fn value_nao_formata_numero_como_string() {
        assert_eq!(
            value_to_string_checked(&Value::Integer(42)),
            Err("`value` não guarda um string: guarda um integer".to_string())
        );
    }

    /// A ordem do `Vec` de pares de um `Value::Map` vem da iteração de um
    /// `HashMap`, que é não especificada — comparar como lista daria falsos
    /// negativos dependentes do acaso.
    #[test]
    fn value_map_compara_como_conjunto_ignorando_a_ordem() {
        let a = Value::Map(vec![
            (Value::String("a".to_string()), Value::Integer(1)),
            (Value::String("b".to_string()), Value::Integer(2)),
        ]);
        let b = Value::Map(vec![
            (Value::String("b".to_string()), Value::Integer(2)),
            (Value::String("a".to_string()), Value::Integer(1)),
        ]);
        assert_eq!(a, b);
    }

    #[test]
    fn value_map_de_tamanhos_diferentes_nao_e_igual() {
        let a = Value::Map(vec![(Value::String("a".to_string()), Value::Integer(1))]);
        let b = Value::Map(vec![
            (Value::String("a".to_string()), Value::Integer(1)),
            (Value::String("b".to_string()), Value::Integer(2)),
        ]);
        assert_ne!(a, b);
    }

    /// Record é **nominal**, como o `equals` do checker: mesmos campos com
    /// nome de tipo diferente não são o mesmo valor.
    #[test]
    fn value_record_compara_pelo_nome_do_tipo() {
        let campos = vec![("x".to_string(), Value::Integer(1))];
        let p = Value::Record {
            nome: "Ponto".to_string(),
            campos: campos.clone(),
        };
        let q = Value::Record {
            nome: "Outro".to_string(),
            campos,
        };
        assert_ne!(p, q);
    }

    /// Array continua **ordenado** — diferente do map, a ordem é parte do
    /// valor.
    #[test]
    fn value_array_respeita_a_ordem() {
        assert_ne!(
            Value::Array(vec![Value::Integer(1), Value::Integer(2)]),
            Value::Array(vec![Value::Integer(2), Value::Integer(1)])
        );
    }

    #[test]
    fn value_type_name_cobre_as_variantes() {
        assert_eq!(value_type_name(&Value::Nil), "nil");
        assert_eq!(value_type_name(&Value::Integer(1)), "integer");
        assert_eq!(
            value_type_name(&Value::Option(Box::new(Value::Integer(1)))),
            "opcional"
        );
    }

    // ---- T73: fronteira de FFI -------------------------------------------

    #[test]
    fn ffi_cstring_termina_em_zero() {
        let c = ffi_cstring("titan");
        assert_eq!(c.as_bytes(), b"titan");
        assert_eq!(c.as_bytes_with_nul(), b"titan\0");
    }

    /// A ida e a volta compõem: o que `ffi_cstring` produz, `ffi_string`
    /// devolve igual.
    #[test]
    fn ffi_string_le_de_volta_o_que_ffi_cstring_escreveu() {
        let c = ffi_cstring("olá, mundo");
        let de_volta = unsafe { ffi_string(c.as_ptr()) };
        assert_eq!(de_volta, "olá, mundo");
    }

    #[test]
    fn ffi_cstring_aceita_string_vazia() {
        let c = ffi_cstring("");
        assert_eq!(c.as_bytes_with_nul(), b"\0");
        assert_eq!(unsafe { ffi_string(c.as_ptr()) }, "");
    }

    /// Bytes que não formam UTF-8 válido viram `U+FFFD` em vez de escapar
    /// como bytes crus (ADR 0010).
    #[test]
    fn ffi_string_troca_byte_invalido_por_replacement() {
        // `0xFF` nunca é UTF-8 válido; o `\0` final é o terminador do C.
        let bytes: &[u8] = &[b'a', 0xFF, b'b', 0];
        let s = unsafe { ffi_string(bytes.as_ptr() as *const std::os::raw::c_char) };
        assert_eq!(s, "a\u{FFFD}b");
    }

    #[test]
    fn encerrar_devolve_o_codigo_ou_1_no_erro() {
        assert_eq!(encerrar(Ok(7)), 7);
        assert_eq!(encerrar(Err(Erro::novo("o arquivo sumiu"))), 1);
        assert_eq!(Erro::novo("x").to_string(), "x");
    }

    #[cfg(feature = "assincrono")]
    #[test]
    fn executar_roda_um_futuro_ate_o_fim() {
        assert_eq!(executar(async { 40 + 2 }), 42);
    }

    #[test]
    fn validacao_nos_limites() {
        use validacao::*;
        let mut e = Erros::new();
        tamanho_texto(&mut e, "a", "x", 1, 3);
        tamanho_texto(&mut e, "b", "xyz", 1, 3);
        tamanho_texto(&mut e, "c", "ação", 1, 4); // 4 caracteres, 6 bytes
        assert!(e.is_empty(), "{e:?}");
        tamanho_texto(&mut e, "a", "", 1, 3);
        tamanho_texto(&mut e, "b", "wxyz", 1, 3);
        tamanho_texto(&mut e, "c", "ab", 3, 3);
        tamanho_texto(&mut e, "d", "ab", 1, 1);
        assert_eq!(e["a"], "deve ter entre 1 e 3 caracteres");
        assert_eq!(e["b"], "deve ter entre 1 e 3 caracteres");
        assert_eq!(e["c"], "deve ter exatamente 3 caracteres");
        assert_eq!(e["d"], "deve ter exatamente 1 caractere");

        let mut e = Erros::new();
        minimo_inteiro(&mut e, "a", 0, 0);
        maximo_inteiro(&mut e, "b", 10, 10);
        minimo_float(&mut e, "c", 0.5, 0.5);
        assert!(e.is_empty());
        minimo_inteiro(&mut e, "a", -1, 0);
        maximo_inteiro(&mut e, "b", 11, 10);
        minimo_float(&mut e, "c", f64::NAN, 0.0);
        maximo_float(&mut e, "d", 2.5, 2.0);
        assert_eq!(e["a"], "deve ser no mínimo 0");
        assert_eq!(e["b"], "deve ser no máximo 10");
        assert_eq!(e["c"], "deve ser no mínimo 0");
        assert_eq!(e["d"], "deve ser no máximo 2");
    }

    #[test]
    fn email_url_e_um_de() {
        use validacao::*;
        for ok in ["a@b.co", "nome.sobrenome+tag@sub.exemplo.com.br"] {
            assert!(e_email(ok), "{ok}");
        }
        for ruim in ["", "a", "a@", "@b.co", "a@b", "a@@b.co", "a b@c.co", "a@b..co", "a@-b.co"] {
            assert!(!e_email(ruim), "{ruim}");
        }
        for ok in ["https://exemplo.com", "http://localhost:3000/x?y=1"] {
            assert!(e_url(ok), "{ok}");
        }
        for ruim in ["exemplo.com", "ftp://x.com", "https://", "https:// x.com", "https://.x"] {
            assert!(!e_url(ruim), "{ruim}");
        }
        let mut e = Erros::new();
        um_de_texto(&mut e, "t", "fisico", &["fisico", "digital"]);
        um_de_inteiro(&mut e, "n", 2, &[1, 2]);
        assert!(e.is_empty());
        um_de_texto(&mut e, "t", "outro", &["fisico", "digital"]);
        um_de_inteiro(&mut e, "n", 3, &[1, 2]);
        assert_eq!(e["t"], "deve ser um destes: fisico, digital");
        assert_eq!(e["n"], "deve ser um destes: 1, 2");
    }

    #[test]
    fn primeira_falha_fica_e_aninhado_prefixa() {
        use validacao::*;
        let mut e = Erros::new();
        minimo_inteiro(&mut e, "x", -1, 0);
        maximo_inteiro(&mut e, "x", -1, -5);
        assert_eq!(e["x"], "deve ser no mínimo 0");
        let mut sub = Erros::new();
        minimo_float(&mut sub, "preco", -1.0, 0.0);
        aninhado(&mut e, "itens[2]", sub);
        assert_eq!(e["itens[2].preco"], "deve ser no mínimo 0");
    }

    #[cfg(feature = "regex")]
    #[test]
    fn formato_regex_casa_o_valor_inteiro() {
        use validacao::*;
        let mut e = Erros::new();
        formato(&mut e, "cep", "01234-567", "[0-9]{5}-[0-9]{3}");
        assert!(e.is_empty());
        formato(&mut e, "cep", "x01234-567", "[0-9]{5}-[0-9]{3}");
        assert_eq!(e["cep"], "não está no formato esperado");
    }
}

