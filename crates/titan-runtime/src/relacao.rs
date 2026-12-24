//! A relação de um modelo (T148): `categoria: Categoria` num `modelo Gasto`.
//!
//! A relação só tem valor se a consulta a carregou (`com(categoria)`). Não
//! há carga preguiçosa escondida: ler sem ter carregado aborta com o que
//! fazer, como o `NotLoaded` do Ecto, e por isso não existe N+1 por
//! descuido. A coluna (`categoria_id`) é outro campo do record e sempre
//! está lá.
//!
//! O valor fica numa `Box`: um modelo que pertence a outro, que por sua vez
//! tem muitos do primeiro, é um tipo recursivo.

/// O valor de uma relação, carregado ou não.
#[derive(Clone, Debug, PartialEq)]
pub struct Relacao<T>(Option<Box<T>>);

impl<T> Default for Relacao<T> {
    fn default() -> Self {
        Relacao(None)
    }
}

impl<T> Relacao<T> {
    /// O valor de um modelo que acabou de ser montado ou lido sem `com`.
    pub const fn nao_carregada() -> Self {
        Relacao(None)
    }

    /// O que a consulta trouxe.
    pub fn carregada(valor: T) -> Self {
        Relacao(Some(Box::new(valor)))
    }

    pub fn esta_carregada(&self) -> bool {
        self.0.is_some()
    }

    /// Para o `skip_serializing_if` do JSON: a relação não carregada fica
    /// de fora.
    pub fn nao_esta_carregada(&self) -> bool {
        self.0.is_none()
    }

    /// `g.categoria` no programa: o valor, ou o aborto com o que fazer.
    pub fn le(&self, modelo: &str, campo: &str) -> &T {
        match &self.0 {
            Some(valor) => valor,
            None => nao_carregada(modelo, campo),
        }
    }

    /// `g.categoria` como lugar de escrita (passado a quem muta o record).
    pub fn le_mut(&mut self, modelo: &str, campo: &str) -> &mut T {
        match &mut self.0 {
            Some(valor) => valor,
            None => nao_carregada(modelo, campo),
        }
    }
}

fn nao_carregada(modelo: &str, campo: &str) -> ! {
    crate::abortar(&format!(
        "a relação '{campo}' de '{modelo}' não foi carregada: busque com `com({campo})`."
    ))
}

#[cfg(feature = "serde")]
mod serde_impl {
    use super::Relacao;

    impl<T: serde::Serialize> serde::Serialize for Relacao<T> {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match &self.0 {
                Some(valor) => valor.serialize(s),
                // O campo tem `skip_serializing_if`; sem ele, `null`.
                None => s.serialize_none(),
            }
        }
    }

    impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Relacao<T> {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            Option::<T>::deserialize(d).map(|v| Relacao(v.map(Box::new)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Relacao;

    #[test]
    fn carregada_e_nao_carregada() {
        let mut r: Relacao<Vec<i64>> = Relacao::default();
        assert!(r.nao_esta_carregada() && !r.esta_carregada());
        assert_eq!(r, Relacao::nao_carregada());
        r = Relacao::carregada(vec![1, 2]);
        assert!(r.esta_carregada());
        assert_eq!(r.le("Categoria", "gastos"), &vec![1, 2]);
        r.le_mut("Categoria", "gastos").push(3);
        assert_eq!(r.clone().le("Categoria", "gastos").len(), 3);
        // Carregada com `nil` (pertence a opcional) é um valor.
        let opcional: Relacao<Option<i64>> = Relacao::carregada(None);
        assert_eq!(opcional.le("Gasto", "conta"), &None);
    }
}
