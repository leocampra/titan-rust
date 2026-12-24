//! Wrappers seguros sobre a FFI de [`crate::sys`]: [`Device`], [`Buffer`] e
//! [`Kernel`], com RAII e erros em português ([`ErroGpu`]).
//!
//! Um `clc_context` não é thread-safe; o [`Device`] serializa todo acesso a
//! ele com um `Mutex`, e por isso pode ser compartilhado entre threads
//! (`Send + Sync`). Buffers são devolvidos ao pool do contexto no `Drop`; o
//! pool é thread-safe e sobrevive ao `Device` (o buffer o mantém vivo).

use std::ffi::{CStr, CString, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::ptr;
use std::sync::Mutex;

use crate::sys;

/// Categoria do erro devolvido pela `OpenCL::Compute`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoErro {
    OpenCl,
    ArgumentoInvalido,
    Compilacao,
    SemDispositivo,
    SemMemoria,
    NaoSuportado,
    Interno,
    Arquivo,
}

/// Erro da camada de GPU. A mensagem da `OpenCL::Compute` (em inglês, do
/// driver) vai em `detalhe`; o `Display` a prefixa em português.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErroGpu {
    pub tipo: TipoErro,
    pub detalhe: String,
}

impl ErroGpu {
    pub fn novo(tipo: TipoErro, detalhe: impl Into<String>) -> Self {
        Self {
            tipo,
            detalhe: detalhe.into(),
        }
    }

    pub fn nao_suportado(detalhe: impl Into<String>) -> Self {
        Self::novo(TipoErro::NaoSuportado, detalhe)
    }
}

impl fmt::Display for ErroGpu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefixo = match self.tipo {
            TipoErro::OpenCl => "erro do OpenCL",
            TipoErro::ArgumentoInvalido => "argumento inválido na GPU",
            TipoErro::Compilacao => "falha ao compilar kernel da GPU",
            TipoErro::SemDispositivo => "nenhum dispositivo OpenCL disponível",
            TipoErro::SemMemoria => "memória insuficiente na GPU",
            TipoErro::NaoSuportado => "operação não suportada na GPU",
            TipoErro::Interno => "erro interno da GPU",
            TipoErro::Arquivo => "erro de arquivo na GPU",
        };
        write!(f, "{prefixo}: {}", self.detalhe)
    }
}

impl std::error::Error for ErroGpu {}

pub type Resultado<T> = Result<T, ErroGpu>;

fn checar(status: sys::clc_status) -> Resultado<()> {
    if status == sys::CLC_SUCCESS {
        return Ok(());
    }
    // SAFETY: clc_last_error devolve uma string C válida até a próxima
    // chamada nesta thread; ela é copiada antes disso.
    let detalhe = unsafe { CStr::from_ptr(sys::clc_last_error()) }
        .to_string_lossy()
        .into_owned();
    let tipo = match status {
        sys::CLC_ERROR_OPENCL => TipoErro::OpenCl,
        sys::CLC_ERROR_INVALID_ARGUMENT => TipoErro::ArgumentoInvalido,
        sys::CLC_ERROR_BUILD => TipoErro::Compilacao,
        sys::CLC_ERROR_NO_DEVICE => TipoErro::SemDispositivo,
        sys::CLC_ERROR_OUT_OF_MEMORY => TipoErro::SemMemoria,
        sys::CLC_ERROR_UNSUPPORTED => TipoErro::NaoSuportado,
        sys::CLC_ERROR_IO => TipoErro::Arquivo,
        _ => TipoErro::Interno,
    };
    Err(ErroGpu { tipo, detalhe })
}

fn cstring(texto: &str) -> Resultado<CString> {
    CString::new(texto)
        .map_err(|_| ErroGpu::novo(TipoErro::ArgumentoInvalido, "texto com byte nulo"))
}

/// Tipos de elemento que atravessam a fronteira: plain-old-data com um
/// `clc_type` e o nome do tipo em OpenCL C.
///
/// # Safety
/// Só pode ser implementado para tipos sem padding e válidos para qualquer
/// padrão de bits.
pub unsafe trait Elemento: Copy + Default + Send + Sync + 'static {
    const TIPO: sys::clc_type;
    const NOME_CL: &'static str;
}

macro_rules! elemento {
    ($t:ty, $tipo:ident, $nome:literal) => {
        // SAFETY: inteiros e floats primitivos não têm padding e aceitam
        // qualquer padrão de bits.
        unsafe impl Elemento for $t {
            const TIPO: sys::clc_type = sys::$tipo;
            const NOME_CL: &'static str = $nome;
        }
    };
}
elemento!(i8, CLC_TYPE_I8, "char");
elemento!(u8, CLC_TYPE_U8, "uchar");
elemento!(i16, CLC_TYPE_I16, "short");
elemento!(u16, CLC_TYPE_U16, "ushort");
elemento!(i32, CLC_TYPE_I32, "int");
elemento!(u32, CLC_TYPE_U32, "uint");
elemento!(i64, CLC_TYPE_I64, "long");
elemento!(u64, CLC_TYPE_U64, "ulong");
elemento!(f32, CLC_TYPE_F32, "float");
elemento!(f64, CLC_TYPE_F64, "double");

/// Descrição de um dispositivo OpenCL.
#[derive(Clone, Debug)]
pub struct InfoDispositivo {
    pub nome: String,
    pub plataforma: String,
    pub gpu: bool,
    pub fp64: bool,
    pub memoria_global: u64,
    pub grupo_maximo: usize,
}

impl InfoDispositivo {
    fn de(info: &sys::clc_device_info) -> Self {
        // SAFETY: a lib sempre termina os dois campos com '\0'.
        let texto = |campo: &[std::os::raw::c_char; 256]| {
            unsafe { CStr::from_ptr(campo.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        };
        Self {
            nome: texto(&info.name),
            plataforma: texto(&info.platform),
            gpu: info.is_gpu != 0,
            fp64: info.has_fp64 != 0,
            memoria_global: info.global_memory,
            grupo_maximo: info.max_work_group_size,
        }
    }
}

fn info_vazia() -> sys::clc_device_info {
    sys::clc_device_info {
        name: [0; 256],
        platform: [0; 256],
        is_gpu: 0,
        has_fp64: 0,
        global_memory: 0,
        max_work_group_size: 0,
    }
}

/// Lista os dispositivos de todas as plataformas OpenCL, na ordem em que
/// [`Device::novo`] os indexa. Lista vazia quando não há plataforma.
pub fn dispositivos() -> Resultado<Vec<InfoDispositivo>> {
    let mut n = 0usize;
    // SAFETY: ponteiro válido para um usize.
    checar(unsafe { sys::clc_device_count(&mut n) })?;
    (0..n)
        .map(|i| {
            let mut info = info_vazia();
            // SAFETY: `info` é um clc_device_info válido e mutável.
            checar(unsafe { sys::clc_device_get_info(i, &mut info) })?;
            Ok(InfoDispositivo::de(&info))
        })
        .collect()
}

/// Diretório do cache de kernels compilados: `TITAN_GPU_CACHE_DIR` (vazio
/// desliga), senão `$XDG_CACHE_HOME/titan-gpu`, senão `~/.cache/titan-gpu`.
/// `None` quando não há diretório utilizável.
pub fn diretorio_cache() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let dir = match std::env::var_os("TITAN_GPU_CACHE_DIR") {
        Some(d) if d.is_empty() => return None,
        Some(d) => PathBuf::from(d),
        None => match std::env::var_os("XDG_CACHE_HOME") {
            Some(x) if !x.is_empty() => PathBuf::from(x).join("titan-gpu"),
            _ => PathBuf::from(std::env::var_os("HOME")?).join(".cache/titan-gpu"),
        },
    };
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

struct Contexto(sys::clc_context);

// SAFETY: o contexto só é usado sob o Mutex de Device.
unsafe impl Send for Contexto {}

/// Um dispositivo OpenCL com fila, pool de memória e cache de programas.
pub struct Device {
    ctx: Mutex<Contexto>,
    info: InfoDispositivo,
    id: u64,
}

impl Device {
    /// Abre o dispositivo `indice` da lista de [`dispositivos`], ou o padrão
    /// (primeira GPU, senão o primeiro dispositivo) com `None`.
    ///
    /// Os kernels compilados ficam em disco em [`diretorio_cache`], para que a
    /// compilação (cara, sobretudo no PoCL) aconteça uma vez por máquina.
    pub fn novo(indice: Option<usize>) -> Resultado<Device> {
        let mut ctx: sys::clc_context = ptr::null_mut();
        let indice = indice.unwrap_or(sys::CLC_DEFAULT_DEVICE);
        let cache =
            diretorio_cache().and_then(|d| CString::new(d.to_string_lossy().into_owned()).ok());
        let p_cache = cache.as_ref().map_or(ptr::null(), |c| c.as_ptr());
        // SAFETY: ponteiro de saída válido; `cache` vive durante a chamada.
        checar(unsafe { sys::clc_context_create_with_cache(indice, p_cache, &mut ctx) })?;
        let mut info = info_vazia();
        // SAFETY: ctx acabou de ser criado com sucesso.
        let r = checar(unsafe { sys::clc_context_get_info(ctx, &mut info) });
        if let Err(e) = r {
            // SAFETY: ctx é válido e não foi entregue a ninguém.
            unsafe { sys::clc_context_release(ctx) };
            return Err(e);
        }
        static PROXIMO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ok(Device {
            ctx: Mutex::new(Contexto(ctx)),
            info: InfoDispositivo::de(&info),
            id: PROXIMO.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        })
    }

    pub fn info(&self) -> &InfoDispositivo {
        &self.info
    }

    /// Identificador único do dispositivo aberto neste processo (buffers de
    /// um contexto não valem em outro).
    pub fn id(&self) -> u64 {
        self.id
    }

    fn com<R>(&self, f: impl FnOnce(sys::clc_context) -> R) -> R {
        let guarda = self.ctx.lock().unwrap_or_else(|e| e.into_inner());
        f(guarda.0)
    }

    /// Aloca `bytes` do pool do dispositivo (conteúdo indefinido).
    pub fn alocar(&self, bytes: usize) -> Resultado<Buffer> {
        let mut buf: sys::clc_buffer = ptr::null_mut();
        // SAFETY: contexto válido sob o lock; ponteiro de saída válido.
        self.com(|ctx| checar(unsafe { sys::clc_buffer_alloc(ctx, bytes, &mut buf) }))?;
        Ok(Buffer { raw: buf, bytes })
    }

    /// Aloca espaço para `n` elementos de `T`.
    pub fn alocar_de<T: Elemento>(&self, n: usize) -> Resultado<Buffer> {
        let bytes = n
            .checked_mul(size_of::<T>())
            .ok_or_else(|| ErroGpu::novo(TipoErro::SemMemoria, "tamanho excede usize"))?;
        self.alocar(bytes)
    }

    /// Copia `dados` para um buffer novo.
    pub fn enviar<T: Elemento>(&self, dados: &[T]) -> Resultado<Buffer> {
        let buf = self.alocar_de::<T>(dados.len())?;
        self.escrever(&buf, 0, dados)?;
        Ok(buf)
    }

    /// Escreve `dados` a partir do elemento `offset` de `buf`.
    pub fn escrever<T: Elemento>(&self, buf: &Buffer, offset: usize, dados: &[T]) -> Resultado<()> {
        let bytes = std::mem::size_of_val(dados);
        // SAFETY: a lib confere os limites; `dados` vale por `bytes`.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_buffer_write(
                    ctx,
                    buf.raw,
                    offset * size_of::<T>(),
                    bytes,
                    dados.as_ptr().cast::<c_void>(),
                )
            })
        })
    }

    /// Lê `n` elementos de `T` a partir do elemento `offset` de `buf`.
    pub fn ler<T: Elemento>(&self, buf: &Buffer, offset: usize, n: usize) -> Resultado<Vec<T>> {
        let mut saida = vec![T::default(); n];
        // SAFETY: a lib confere os limites; `saida` tem `n` elementos.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_buffer_read(
                    ctx,
                    buf.raw,
                    offset * size_of::<T>(),
                    n * size_of::<T>(),
                    saida.as_mut_ptr().cast::<c_void>(),
                )
            })
        })?;
        Ok(saida)
    }

    /// Copia `bytes` de `origem[de..]` para `destino[para..]` no dispositivo.
    pub fn copiar(
        &self,
        origem: &Buffer,
        de: usize,
        destino: &Buffer,
        para: usize,
        bytes: usize,
    ) -> Resultado<()> {
        // SAFETY: a lib confere os limites.
        self.com(|ctx| {
            checar(unsafe { sys::clc_buffer_copy(ctx, origem.raw, de, destino.raw, para, bytes) })
        })
    }

    /// Preenche `n` elementos de `buf` com `valor`.
    pub fn preencher<T: Elemento>(&self, buf: &Buffer, n: usize, valor: T) -> Resultado<()> {
        // SAFETY: `valor` vive durante a chamada; a lib confere os limites.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_fill(
                    ctx,
                    buf.raw,
                    n,
                    T::TIPO,
                    (&raw const valor).cast::<c_void>(),
                )
            })
        })
    }

    /// Tamanho em bytes do arquivo em `caminho`.
    pub fn tamanho_arquivo(caminho: &str) -> Resultado<usize> {
        let c = cstring(caminho)?;
        let mut n = 0usize;
        // SAFETY: string e ponteiro de saída válidos.
        checar(unsafe { sys::clc_file_size(c.as_ptr(), &mut n) })?;
        Ok(n)
    }

    /// Lê `bytes` do arquivo a partir de `offset` direto para um buffer novo
    /// (leitura paralela com `pread`, sem passar por um `Vec` no host).
    /// Devolve o buffer e quantos bytes vieram (menos só no fim do arquivo).
    pub fn ler_arquivo(
        &self,
        caminho: &str,
        offset: usize,
        bytes: usize,
    ) -> Resultado<(Buffer, usize)> {
        let c = cstring(caminho)?;
        let buf = self.alocar(bytes)?;
        let mut lidos = 0usize;
        // SAFETY: handles e strings válidos; a lib confere os limites.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_file_read(ctx, c.as_ptr(), offset, buf.raw, 0, bytes, &mut lidos)
            })
        })?;
        Ok((buf, lidos))
    }

    /// Grava `bytes` de `buf` no arquivo a partir de `offset`. Com `truncar`,
    /// cria ou zera o arquivo; senão ele precisa existir.
    pub fn gravar_arquivo(
        &self,
        caminho: &str,
        buf: &Buffer,
        bytes: usize,
        offset: usize,
        truncar: bool,
    ) -> Resultado<usize> {
        let c = cstring(caminho)?;
        let mut gravados = 0usize;
        // SAFETY: handles e strings válidos; a lib confere os limites.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_file_write(
                    ctx,
                    c.as_ptr(),
                    i32::from(truncar),
                    offset,
                    buf.raw,
                    0,
                    bytes,
                    &mut gravados,
                )
            })
        })?;
        Ok(gravados)
    }

    /// Preenche `n` elementos de `buf` com `inicio, inicio + passo, ...`.
    pub fn sequencia<T: Elemento>(
        &self,
        buf: &Buffer,
        n: usize,
        inicio: T,
        passo: T,
    ) -> Resultado<()> {
        // SAFETY: valores vivem durante a chamada; a lib confere os limites.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_sequence(
                    ctx,
                    buf.raw,
                    n,
                    T::TIPO,
                    (&raw const inicio).cast::<c_void>(),
                    (&raw const passo).cast::<c_void>(),
                )
            })
        })
    }

    /// Redução com operador associativo e comutativo em OpenCL C (`a`, `b`).
    pub fn reduzir<T: Elemento>(
        &self,
        buf: &Buffer,
        n: usize,
        op: &str,
        identidade: &str,
        inicial: T,
    ) -> Resultado<T> {
        let op = cstring(op)?;
        let identidade = cstring(identidade)?;
        let mut resultado = T::default();
        // SAFETY: strings e ponteiros válidos durante a chamada.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_reduce(
                    ctx,
                    buf.raw,
                    n,
                    T::TIPO,
                    op.as_ptr(),
                    identidade.as_ptr(),
                    (&raw const inicial).cast::<c_void>(),
                    (&raw mut resultado).cast::<c_void>(),
                )
            })
        })?;
        Ok(resultado)
    }

    /// Scan (inclusivo ou exclusivo) de `n` elementos de `entrada` em `saida`.
    pub fn scan<T: Elemento>(
        &self,
        entrada: &Buffer,
        saida: &Buffer,
        n: usize,
        op: &str,
        identidade: &str,
        exclusivo: bool,
    ) -> Resultado<()> {
        let op = cstring(op)?;
        let identidade = cstring(identidade)?;
        // SAFETY: strings válidas durante a chamada; limites conferidos.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_scan(
                    ctx,
                    entrada.raw,
                    saida.raw,
                    n,
                    T::TIPO,
                    op.as_ptr(),
                    identidade.as_ptr(),
                    exclusivo as i32,
                )
            })
        })
    }

    /// Ordenação radix estável de chaves de 32 bits, carregando `valores`
    /// (32 bits) junto quando dados.
    pub fn ordenar<K: Elemento>(
        &self,
        chaves: &Buffer,
        valores: Option<&Buffer>,
        n: usize,
        decrescente: bool,
    ) -> Resultado<()> {
        let valores = valores.map_or(ptr::null_mut(), |v| v.raw);
        // SAFETY: handles válidos; limites e tipos conferidos pela lib.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_sort(ctx, chaves.raw, K::TIPO, valores, n, decrescente as i32)
            })
        })
    }

    /// Registra um header para `#include` nos kernels deste dispositivo.
    pub fn registrar_header(&self, nome: &str, conteudo: &str) -> Resultado<()> {
        let nome = cstring(nome)?;
        let conteudo = cstring(conteudo)?;
        // SAFETY: strings válidas durante a chamada.
        self.com(|ctx| {
            checar(unsafe { sys::clc_add_header(ctx, nome.as_ptr(), conteudo.as_ptr()) })
        })
    }

    /// Compila (ou pega do cache) `fonte` especializada por `defines` e
    /// devolve o kernel `nome`.
    pub fn kernel(&self, fonte: &str, nome: &str, defines: &[(&str, &str)]) -> Resultado<Kernel> {
        let fonte = cstring(fonte)?;
        let nome = cstring(nome)?;
        let nomes: Vec<CString> = defines
            .iter()
            .map(|d| cstring(d.0))
            .collect::<Resultado<_>>()?;
        let valores: Vec<CString> = defines
            .iter()
            .map(|d| cstring(d.1))
            .collect::<Resultado<_>>()?;
        let p_nomes: Vec<*const std::os::raw::c_char> = nomes.iter().map(|s| s.as_ptr()).collect();
        let p_valores: Vec<*const std::os::raw::c_char> =
            valores.iter().map(|s| s.as_ptr()).collect();
        let mut k: sys::clc_kernel = ptr::null_mut();
        // SAFETY: todas as strings e vetores vivem durante a chamada.
        self.com(|ctx| {
            checar(unsafe {
                sys::clc_kernel_create(
                    ctx,
                    fonte.as_ptr(),
                    nome.as_ptr(),
                    ptr::null(),
                    p_nomes.as_ptr(),
                    p_valores.as_ptr(),
                    defines.len(),
                    &mut k,
                )
            })
        })?;
        Ok(Kernel {
            raw: k,
            _nao_sync: PhantomData,
        })
    }

    /// Maior tamanho de work-group potência de dois usável com `kernel`,
    /// limitado a `limite`.
    pub fn tamanho_grupo(&self, kernel: &Kernel, limite: usize) -> Resultado<usize> {
        let mut wg = 0usize;
        // SAFETY: handles válidos; ponteiro de saída válido.
        self.com(|ctx| {
            checar(unsafe { sys::clc_kernel_work_group_size(ctx, kernel.raw, limite, &mut wg) })
        })?;
        Ok(wg)
    }

    /// Lança `kernel` em 1-D. `global` precisa ser múltiplo de `local`
    /// (`local = 0` deixa a implementação escolher).
    pub fn lancar(&self, kernel: &Kernel, global: usize, local: usize) -> Resultado<()> {
        // SAFETY: handles válidos.
        self.com(|ctx| checar(unsafe { sys::clc_kernel_launch(ctx, kernel.raw, global, local) }))
    }

    /// Espera todo o trabalho enfileirado terminar.
    pub fn sincronizar(&self) -> Resultado<()> {
        // SAFETY: contexto válido sob o lock.
        self.com(|ctx| checar(unsafe { sys::clc_finish(ctx) }))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let ctx = self.ctx.get_mut().unwrap_or_else(|e| e.into_inner());
        // SAFETY: único dono do contexto; buffers vivos mantêm o pool.
        unsafe { sys::clc_context_release(ctx.0) };
    }
}

// SAFETY: todo uso do clc_context passa pelo Mutex.
unsafe impl Sync for Device {}

/// Memória do dispositivo, devolvida ao pool no `Drop`. Não carrega tipo:
/// quem a usa ([`crate::column::Column`]) sabe o dtype e o tamanho.
pub struct Buffer {
    raw: sys::clc_buffer,
    bytes: usize,
}

impl Buffer {
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

impl fmt::Debug for Buffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Buffer({} bytes)", self.bytes)
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: único dono; o pool é thread-safe.
        unsafe { sys::clc_buffer_release(self.raw) };
    }
}

// SAFETY: o handle só é lido; a liberação passa pelo pool, que tem lock.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

/// Kernel com estado de argumentos próprio. `Send` mas não `Sync`: crie um
/// por uso concorrente.
pub struct Kernel {
    raw: sys::clc_kernel,
    _nao_sync: PhantomData<std::cell::Cell<()>>,
}

impl Kernel {
    pub fn arg_buffer(&mut self, indice: u32, buf: &Buffer) -> Resultado<&mut Self> {
        // SAFETY: handles válidos.
        checar(unsafe { sys::clc_kernel_set_buffer(self.raw, indice, buf.raw) })?;
        Ok(self)
    }

    pub fn arg<T: Elemento>(&mut self, indice: u32, valor: T) -> Resultado<&mut Self> {
        // SAFETY: `valor` vive durante a chamada; o OpenCL copia o valor.
        checar(unsafe {
            sys::clc_kernel_set_value(
                self.raw,
                indice,
                size_of::<T>(),
                (&raw const valor).cast::<c_void>(),
            )
        })?;
        Ok(self)
    }

    pub fn arg_local(&mut self, indice: u32, bytes: usize) -> Resultado<&mut Self> {
        // SAFETY: handle válido.
        checar(unsafe { sys::clc_kernel_set_local(self.raw, indice, bytes) })?;
        Ok(self)
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY: único dono.
        unsafe { sys::clc_kernel_release(self.raw) };
    }
}

// SAFETY: o cl::Kernel por trás pode trocar de thread; não é compartilhado.
unsafe impl Send for Kernel {}
