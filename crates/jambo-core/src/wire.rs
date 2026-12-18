//! Mensagens trocadas entre os PCs pelo gossip.
//!
//! Toda mensagem vai dentro de um [`Envelope`] assinado com a chave de quem
//! mandou. O gossip repassa mensagens de PC em PC, então quem entregou não é
//! necessariamente quem escreveu: a assinatura é o que garante o autor.
//!
//! O formato é binário (postcard), pequeno e rápido.

use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::{
    channels::GroupState,
    error::{CoreError, Result},
};

/// O que cada PC anuncia a cada poucos segundos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub seq: u64,
    pub channel: Option<String>,
    pub mic: bool,
    pub cam: bool,
    pub screen: bool,
}

/// Nome e foto. Vai de tempos em tempos, porque é maior que a presença.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub seq: u64,
    pub name: String,
    pub avatar: Option<String>,
}

/// Mensagem do WebRTC endereçada a um membro só.
///
/// Na v1 a sinalização passa pelo gossip: todo mundo recebe, mas só o
/// destinatário usa. No grupo de amigos isso custa pouco e evita abrir outra
/// conexão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signal {
    pub seq: u64,
    pub to: [u8; 32],
    pub payload: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    Presence(Presence),
    Profile(Profile),
    Signal(Signal),
    /// Nome do grupo e canais, pra cada PC fundir com a própria cópia.
    Group(GroupState),
}

/// Mensagem assinada.
#[derive(Debug, Serialize, Deserialize)]
struct Envelope {
    from: [u8; 32],
    data: Vec<u8>,
    signature: Vec<u8>,
}

/// Assina e codifica uma mensagem.
pub fn seal(key: &SecretKey, message: &Message) -> Result<Vec<u8>> {
    let data = postcard::to_stdvec(message).map_err(|_| CoreError::Decode)?;
    let signature = key.sign(&data).to_bytes().to_vec();
    let envelope = Envelope {
        from: *key.public().as_bytes(),
        data,
        signature,
    };
    postcard::to_stdvec(&envelope).map_err(|_| CoreError::Decode)
}

/// Decodifica uma mensagem e confere a assinatura. Devolve o autor.
pub fn open(bytes: &[u8]) -> Result<(PublicKey, Message)> {
    let envelope: Envelope = postcard::from_bytes(bytes).map_err(|_| CoreError::Decode)?;
    let from = PublicKey::from_bytes(&envelope.from).map_err(|_| CoreError::Decode)?;
    let signature: [u8; 64] = envelope
        .signature
        .as_slice()
        .try_into()
        .map_err(|_| CoreError::Decode)?;
    from.verify(&envelope.data, &Signature::from_bytes(&signature))
        .map_err(|_| CoreError::BadSignature)?;
    let message = postcard::from_bytes(&envelope.data).map_err(|_| CoreError::Decode)?;
    Ok((from, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presence() -> Message {
        Message::Presence(Presence {
            seq: 1,
            channel: Some("geral".into()),
            mic: true,
            cam: false,
            screen: false,
        })
    }

    #[test]
    fn mensagem_assinada_volta_igual() {
        let key = SecretKey::generate();
        let bytes = seal(&key, &presence()).unwrap();
        let (from, message) = open(&bytes).unwrap();
        assert_eq!(from, key.public());
        assert_eq!(message, presence());
    }

    #[test]
    fn sinalizacao_e_canais_atravessam_a_rede() {
        let key = SecretKey::generate();
        let mut group = GroupState::default();
        group
            .create("Jogatina", crate::channels::Stamp::new(10, "ana"))
            .unwrap();
        for message in [
            Message::Signal(Signal {
                seq: 7,
                to: [3; 32],
                payload: r#"{"description":{"type":"offer","sdp":"v=0"}}"#.into(),
            }),
            Message::Group(group),
        ] {
            let (_, opened) = open(&seal(&key, &message).unwrap()).unwrap();
            assert_eq!(opened, message);
        }
    }

    #[test]
    fn mensagem_adulterada_e_recusada() {
        let key = SecretKey::generate();
        let mut bytes = seal(&key, &presence()).unwrap();
        let meio = bytes.len() / 2;
        bytes[meio] ^= 0xff;
        assert!(open(&bytes).is_err());
    }
}
