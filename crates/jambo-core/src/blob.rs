//! Um punhado de bytes que se copia de graça: a animação da foto e os sons do grupo passam
//! por muitas listas, e copiar tudo a cada uma pesaria.

use std::{ops::Deref, sync::Arc};

use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

use crate::photo;

/// No disco vira texto em base64.
#[derive(Clone, PartialEq, Eq)]
pub struct Blob(Arc<[u8]>);

impl From<Vec<u8>> for Blob {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes.into())
    }
}

impl Deref for Blob {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

/// Só o tamanho: o conteúdo encheria o registro.
impl std::fmt::Debug for Blob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

impl Serialize for Blob {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&photo::to_base64(&self.0))
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let bytes = photo::from_base64(&text).ok_or_else(|| D::Error::custom("base64 inválido"))?;
        Ok(bytes.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vai_pro_disco_e_volta_igual() {
        for size in 0..8 {
            let blob = Blob::from((0..size).map(|n| n * 37).collect::<Vec<u8>>());
            let text = serde_json::to_string(&blob).unwrap();
            assert_eq!(serde_json::from_str::<Blob>(&text).unwrap(), blob);
        }
        assert!(serde_json::from_str::<Blob>("\"a b\"").is_err());
    }
}
