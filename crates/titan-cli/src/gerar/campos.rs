//! Os campos como a linha de comando os escreve: `nome:tipo[?][:unico]`. O
//! `:opcional` é o mesmo que o `?`, que alguns shells não deixam passar sem
//! aspas.

use super::nomes;

/// O tipo de um campo gerado.
#[derive(Clone, Debug, PartialEq)]
pub enum Tipo {
    /// `string` cabe numa linha; `texto` ganha uma caixa maior.
    Texto { longo: bool },
    Inteiro,
    Float,
    /// As casas na coluna e, em `decimal(12,2)`, quantos dígitos ao todo.
    Decimal { casas: u32, digitos: Option<u32> },
    Booleano,
    Data,
    DataHora,
    /// `categorias.Categoria`: o módulo e o modelo.
    Relacao { modulo: String, modelo: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Campo {
    pub nome: String,
    pub tipo: Tipo,
    pub opcional: bool,
    pub unico: bool,
    pub indice: bool,
}

pub const TIPOS: &str = "string, texto, integer, float, decimal, decimal(12,2), boolean, data, data_hora ou \
                         modulo.Modelo (com `?` no fim, o campo é opcional)";

/// O tamanho máximo de um `string` e de um `texto`.
pub const CURTO: usize = 200;
pub const LONGO: usize = 2000;

impl Campo {
    pub fn le(texto: &str) -> Result<Campo, String> {
        let mut partes = texto.split(':');
        let nome = partes.next().unwrap_or_default();
        nomes::confere_nome(nome)?;
        let Some(tipo) = partes.next().filter(|t| !t.is_empty()) else {
            return Err(format!("falta o tipo do campo '{nome}': escreva `{nome}:tipo`. Os tipos: {TIPOS}."));
        };
        let (tipo, opcional) = match tipo.strip_suffix('?') {
            Some(t) => (t, true),
            None => (tipo, false),
        };
        let mut campo = Campo { nome: nome.to_string(), tipo: le_tipo(nome, tipo)?, opcional, unico: false, indice: false };
        for m in partes {
            match m {
                "unico" => campo.unico = true,
                "indice" => campo.indice = true,
                "opcional" => campo.opcional = true,
                _ => return Err(format!("'{m}' em '{texto}': depois do tipo, só `opcional`, `unico` ou `indice`.")),
            }
        }
        if ["id", "criado_em", "u", "d", "qual"].contains(&nome) {
            return Err(format!("o nome '{nome}' já é usado no módulo gerado: escolha outro para o campo."));
        }
        if campo.nome == DONO && (!matches!(campo.tipo, Tipo::Relacao { .. }) || campo.opcional) {
            return Err(format!("`{DONO}` é quem entrou no site: `{DONO}:contas.Usuario`, sem o `?`."));
        }
        if campo.opcional && campo.tipo == Tipo::Booleano {
            return Err(format!("o campo '{nome}' não pode ser `boolean?`: a caixa do formulário só diz sim ou não."));
        }
        if campo.unico && matches!(campo.tipo, Tipo::Texto { longo: true } | Tipo::Booleano) {
            return Err(format!("o campo '{nome}' não pode ser `unico`: isso é de um valor curto, como um código."));
        }
        Ok(campo)
    }

    /// O nome da coluna, que é o do campo no formulário.
    pub fn coluna(&self) -> String {
        match self.tipo {
            Tipo::Relacao { .. } => format!("{}_id", self.nome),
            _ => self.nome.clone(),
        }
    }

    /// O tipo em Titan, no modelo.
    pub fn no_modelo(&self) -> String {
        let tipo = match &self.tipo {
            Tipo::Relacao { modulo, modelo } => format!("{modulo}.{modelo}"),
            _ => self.no_formulario(),
        };
        if self.opcional && matches!(self.tipo, Tipo::Relacao { .. }) { format!("{tipo}?") } else { tipo }
    }

    /// O tipo em Titan, numa prop de componente: `catalogo.Produto` é o
    /// próprio record, e não o número dele.
    pub fn no_modelo_da_prop(&self) -> String {
        match &self.tipo {
            Tipo::Relacao { .. } => self.no_modelo(),
            _ => self.no_formulario(),
        }
    }

    /// O tipo em Titan, no record do formulário.
    pub fn no_formulario(&self) -> String {
        let tipo = match &self.tipo {
            Tipo::Texto { .. } => "string",
            Tipo::Inteiro | Tipo::Relacao { .. } => "integer",
            Tipo::Float => "float",
            Tipo::Decimal { .. } => "decimal",
            Tipo::Booleano => "boolean",
            Tipo::Data => "data",
            Tipo::DataHora => "data_hora",
        };
        format!("{tipo}{}", if self.opcional { "?" } else { "" })
    }

    /// As regras de validação, que valem no modelo e no formulário.
    pub fn regras(&self) -> Vec<String> {
        match self.tipo {
            Tipo::Texto { longo } => vec![format!("tamanho 1..{}", if longo { LONGO } else { CURTO })],
            Tipo::Decimal { casas, digitos: Some(d) } => {
                let maximo = format!("{}.{}", "9".repeat((d - casas) as usize), "9".repeat(casas as usize));
                let maximo = maximo.trim_end_matches('.').to_string();
                vec![format!("minimo -{maximo}"), format!("maximo {maximo}")]
            }
            _ => Vec::new(),
        }
    }

    /// Os modificadores da coluna, só do modelo.
    pub fn modificadores(&self) -> Vec<String> {
        let mut m = Vec::new();
        if let Tipo::Decimal { casas, .. } = self.tipo {
            m.push(format!("casas {casas}"));
        }
        if self.unico {
            m.push("unico".to_string());
        }
        if self.indice {
            m.push("indice".to_string());
        }
        m
    }
}

/// O campo que faz de cada registro o de uma pessoa.
pub const DONO: &str = "dono";

fn le_tipo(nome: &str, tipo: &str) -> Result<Tipo, String> {
    Ok(match tipo {
        "string" => Tipo::Texto { longo: false },
        "texto" => Tipo::Texto { longo: true },
        "integer" | "inteiro" => Tipo::Inteiro,
        "float" => Tipo::Float,
        "decimal" => Tipo::Decimal { casas: 2, digitos: None },
        "boolean" | "booleano" => Tipo::Booleano,
        "data" => Tipo::Data,
        "data_hora" => Tipo::DataHora,
        _ => {
            if let Some(dentro) = tipo.strip_prefix("decimal(").and_then(|t| t.strip_suffix(')')) {
                return decimal(dentro).ok_or_else(|| {
                    format!("'{tipo}' no campo '{nome}': escreva `decimal(casas)` ou `decimal(dígitos,casas)`, como decimal(12,2).")
                });
            }
            if let Some((modulo, modelo)) = tipo.split_once('.')
                && nomes::confere_nome(modulo).is_ok()
                && nomes::confere_tipo(modelo).is_ok()
            {
                return Ok(Tipo::Relacao { modulo: modulo.to_string(), modelo: modelo.to_string() });
            }
            return Err(format!("não conheço o tipo '{tipo}', do campo '{nome}'. Os tipos: {TIPOS}."));
        }
    })
}

fn decimal(dentro: &str) -> Option<Tipo> {
    let numero = |t: &str| t.trim().parse::<u32>().ok();
    let (digitos, casas) = match dentro.split_once(',') {
        Some((d, c)) => (Some(numero(d)?), numero(c)?),
        None => (None, numero(dentro)?),
    };
    // O `decimal` da linguagem tem 28 dígitos.
    let cabe = casas <= 28 && digitos.is_none_or(|d| d > casas && d <= 28);
    cabe.then_some(Tipo::Decimal { casas, digitos })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn erro(texto: &str) -> String {
        Campo::le(texto).expect_err(texto)
    }

    #[test]
    fn os_campos_da_linha_de_comando() {
        let c = Campo::le("descricao:string:unico").expect("campo");
        assert_eq!((c.no_modelo().as_str(), c.regras().join(", "), c.modificadores().join(", ")), ("string", "tamanho 1..200".into(), "unico".into()));
        let c = Campo::le("valor:decimal(12,2)").expect("campo");
        assert_eq!(c.regras(), ["minimo -9999999999.99", "maximo 9999999999.99"]);
        assert_eq!(c.modificadores(), ["casas 2"]);
        assert_eq!(Campo::le("cotas:decimal(3)").expect("campo").modificadores(), ["casas 3"]);
        let c = Campo::le("categoria:categorias.Categoria?:indice").expect("campo");
        assert_eq!((c.no_modelo().as_str(), c.no_formulario().as_str(), c.coluna().as_str()), ("categorias.Categoria?", "integer?", "categoria_id"));
        assert_eq!(Campo::le("nota:texto:opcional"), Campo::le("nota:texto?"));
        let c = Campo::le("nota:texto?").expect("campo");
        assert_eq!((c.no_modelo().as_str(), c.regras()), ("string?", vec!["tamanho 1..2000".to_string()]));
    }

    #[test]
    fn os_erros_dizem_o_que_escrever() {
        assert!(erro("nome").starts_with("falta o tipo do campo 'nome': escreva `nome:tipo`"));
        assert!(erro("nome:money").starts_with("não conheço o tipo 'money', do campo 'nome'. Os tipos: string, texto"));
        assert!(erro("valor:decimal(2,2)").contains("como decimal(12,2)"));
        assert!(erro("Nome:string").contains("use minúsculas"));
        assert!(erro("nome:string:grande").contains("só `opcional`, `unico` ou `indice`"));
        assert!(erro("dono:string").contains("`dono:contas.Usuario`"));
        assert!(erro("nota:texto:unico").contains("não pode ser `unico`"));
        assert!(erro("pago:boolean?").contains("não pode ser `boolean?`"));
        assert!(erro("id:integer").contains("já é usado"));
    }
}
