//! Mensagens trocadas entre os PCs pelo gossip.
//!
//! Toda mensagem vai dentro de um [`Envelope`] assinado com a chave de quem
//! mandou. O gossip repassa mensagens de PC em PC, então quem entregou não é
//! necessariamente quem escreveu: a assinatura é o que garante o autor.
//!
//! O formato é binário (postcard), pequeno e rápido. Ele não guarda nome nem
//! quantidade de campos: mexer nos campos ou na ordem de um tipo daqui (ou do
//! [`GroupState`]) impede as versões antigas do app de entender as novas.
//!
//! Tudo o que chega passa por [`open`], que também confere os limites. Daí pra
//! frente o resto do núcleo pode confiar no tamanho das coisas.

use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::{
    channels::{self, GroupState, Lww},
    config::{self, MAX_SIGNAL_BYTES},
    error::{CoreError, Result},
    names,
    parts::{MAX_PARTS, PART_BYTES},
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

/// Número da versão da mídia em [`Abilities`].
pub const ABILITY_MEDIA: u16 = 1;

/// A marca do banner de quem manda ([`crate::parts::mark`]) em [`Abilities`]. Zero é não ter.
pub const ABILITY_BANNER: u16 = 2;

/// O mesmo, da foto que se mexe.
pub const ABILITY_MOTION: u16 = 3;

/// Máximo de itens em [`Abilities`].
const MAX_ABILITIES: usize = 32;

/// Pares de número e valor. Número desconhecido é ignorado, então dá pra acrescentar sem
/// outra mensagem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abilities {
    /// Sem ele duas iguais seriam a mesma pro gossip, e a segunda não sairia.
    pub seq: u64,
    pub items: Vec<(u16, u32)>,
}

impl Abilities {
    pub fn get(&self, ability: u16) -> Option<u32> {
        let mut found = self.items.iter().filter(|(n, _)| *n == ability);
        found.next().map(|(_, value)| *value)
    }
}

/// Um pedaço de algo grande, que só sai quando alguém pede ([`crate::parts`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub seq: u64,
    /// O número de um [`crate::parts::Kind`]. Quem não conhece ignora.
    pub kind: u8,
    pub mark: u32,
    pub index: u16,
    pub total: u16,
    pub bytes: Vec<u8>,
}

/// Pede a um membro os pedaços de `first` até antes de `end`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub seq: u64,
    pub to: [u8; 32],
    pub kind: u8,
    pub mark: u32,
    pub first: u16,
    pub end: u16,
}

/// Os sons de entrada e saída que o grupo escolheu, e se quem manda tem cada um.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupSounds {
    pub seq: u64,
    pub enter: (Lww<u32>, bool),
    pub leave: (Lww<u32>, bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    Presence(Presence),
    Profile(Profile),
    Signal(Signal),
    /// Nome do grupo e canais, pra cada PC fundir com a própria cópia.
    Group(GroupState),
    /// O que o app de quem manda sabe fazer. Até a 0.1.3 não existe: essas versões não
    /// conhecem o número desta mensagem e descartam só ela. Uma nova também entra no fim.
    Abilities(Abilities),
    Piece(Piece),
    Want(Want),
    GroupSounds(GroupSounds),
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

/// Decodifica uma mensagem, confere a assinatura e os limites. Devolve o autor.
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
    Ok((from, check(message)?))
}

/// Confere os limites do que chegou. O que só serve inteiro é recusado; nomes
/// e canais são arrumados, porque a 0.1.1 não conferia tudo e repassa o que
/// recebeu.
fn check(message: Message) -> Result<Message> {
    Ok(match message {
        Message::Presence(p) => {
            if p.channel.as_ref().is_some_and(|c| !channels::valid_id(c)) {
                return Err(CoreError::OutOfLimits("canal da presença"));
            }
            Message::Presence(p)
        }
        Message::Profile(p) => {
            if p.avatar
                .as_ref()
                .is_some_and(|a| !config::is_valid_avatar(a))
            {
                return Err(CoreError::OutOfLimits("foto"));
            }
            Message::Profile(Profile {
                name: names::fit(&p.name),
                ..p
            })
        }
        Message::Signal(s) => {
            if s.payload.len() > MAX_SIGNAL_BYTES {
                return Err(CoreError::OutOfLimits("sinalização"));
            }
            Message::Signal(s)
        }
        Message::Group(state) => Message::Group(state.clean()),
        Message::Abilities(a) => {
            if a.items.len() > MAX_ABILITIES {
                return Err(CoreError::OutOfLimits("o que o app sabe fazer"));
            }
            Message::Abilities(a)
        }
        Message::Piece(p) => {
            if p.bytes.len() > PART_BYTES || p.total > MAX_PARTS || p.index >= p.total {
                return Err(CoreError::OutOfLimits("pedaço"));
            }
            Message::Piece(p)
        }
        Message::Want(w) => Message::Want(w),
        // Quem confere os carimbos é quem funde.
        Message::GroupSounds(s) => Message::GroupSounds(s),
    })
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

    /// Os bytes da 0.1.1. Se este teste quebrar, os amigos que ainda não
    /// atualizaram param de entender este PC: não ajuste os números.
    #[test]
    fn o_formato_e_o_da_0_1_1() {
        let encode = |m: &Message| postcard::to_stdvec(m).unwrap();
        let mut left = presence();
        assert_eq!(encode(&left), b"\x00\x01\x01\x05geral\x01\x00\x00");
        if let Message::Presence(p) = &mut left {
            p.channel = None;
        }
        assert_eq!(encode(&left), b"\x00\x01\x00\x01\x00\x00");
        let profile = Message::Profile(Profile {
            seq: 2,
            name: "Bia".into(),
            avatar: None,
        });
        assert_eq!(encode(&profile), b"\x01\x02\x03Bia\x00");
        let mut to = vec![2, 3];
        to.extend([9; 32]);
        to.extend(b"\x02oi");
        let signal = Message::Signal(Signal {
            seq: 3,
            to: [9; 32],
            payload: "oi".into(),
        });
        assert_eq!(encode(&signal), to);
        let mut group = GroupState::default();
        group
            .rename_group("G", crate::channels::Stamp::new(4, "a"))
            .unwrap();
        assert_eq!(
            encode(&Message::Group(group)),
            b"\x03\x01G\x04\x01a\x01\x05geral\x05Geral\x00\x00\x00\x00\x00\x00"
        );
    }

    /// As mensagens que a 0.1.3 conhece, copiadas dela.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum OldMessage {
        Presence(Presence),
        Profile(Profile),
        Signal(Signal),
        Group(GroupState),
    }

    #[test]
    fn a_0_1_3_descarta_so_a_mensagem_nova() {
        let new = Message::Abilities(Abilities {
            seq: 5,
            items: vec![(ABILITY_MEDIA, 1), (900, u32::MAX)],
        });
        let bytes = postcard::to_stdvec(&new).unwrap();
        assert_eq!(bytes[0], 4, "a mensagem nova tem que ficar no fim");
        assert!(postcard::from_bytes::<OldMessage>(&bytes).is_err());
        // As outras continuam iguais nos dois sentidos.
        let bytes = postcard::to_stdvec(&presence()).unwrap();
        let old: OldMessage = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(postcard::to_stdvec(&old).unwrap(), bytes);

        let key = SecretKey::generate();
        let (_, opened) = open(&seal(&key, &new).unwrap()).unwrap();
        let Message::Abilities(abilities) = opened else {
            panic!("{opened:?}");
        };
        assert_eq!(abilities.get(ABILITY_MEDIA), Some(1));
        assert_eq!(abilities.get(2), None);
        let crowd = Message::Abilities(Abilities {
            seq: 1,
            items: vec![(1, 1); MAX_ABILITIES + 1],
        });
        assert!(open(&seal(&key, &crowd).unwrap()).is_err());
    }

    #[test]
    fn os_pedacos_e_os_sons_vao_no_fim_e_so_passam_nos_limites() {
        let key = SecretKey::generate();
        let piece = |size, index, total| {
            Message::Piece(Piece {
                seq: 1,
                kind: 200,
                mark: 9,
                index,
                total,
                bytes: vec![1; size],
            })
        };
        let want = Message::Want(Want {
            seq: 1,
            to: [7; 32],
            kind: 1,
            mark: 9,
            first: 0,
            end: MAX_PARTS,
        });
        let pick = (Lww::new(3, channels::Stamp::new(5, "ana")), true);
        let sounds = Message::GroupSounds(GroupSounds {
            seq: 1,
            enter: pick.clone(),
            leave: pick,
        });
        let good = piece(PART_BYTES, MAX_PARTS - 1, MAX_PARTS);
        for (message, number) in [(&good, 5), (&want, 6), (&sounds, 7)] {
            let bytes = postcard::to_stdvec(message).unwrap();
            assert_eq!(bytes[0], number, "o número não pode mudar");
            assert!(postcard::from_bytes::<OldMessage>(&bytes).is_err());
            assert_eq!(&open(&seal(&key, message).unwrap()).unwrap().1, message);
        }
        for bad in [
            piece(PART_BYTES + 1, 0, 1),
            piece(1, 0, MAX_PARTS + 1),
            piece(1, 1, 1),
            piece(1, 0, 0),
        ] {
            assert!(open(&seal(&key, &bad).unwrap()).is_err());
        }
    }

    #[test]
    fn mensagem_fora_dos_limites_e_recusada_ou_cortada() {
        let key = SecretKey::generate();
        let reopen = |m: &Message| open(&seal(&key, m).unwrap()).map(|(_, m)| m);
        for channel in ["", "a b", "<b>", &"a".repeat(65)] {
            let message = Message::Presence(Presence {
                seq: 1,
                channel: Some(channel.into()),
                mic: true,
                cam: false,
                screen: false,
            });
            assert!(reopen(&message).is_err(), "{channel}");
        }
        let signal = |size| {
            Message::Signal(Signal {
                seq: 1,
                to: [3; 32],
                payload: "x".repeat(size),
            })
        };
        assert!(reopen(&signal(MAX_SIGNAL_BYTES)).is_ok());
        assert!(reopen(&signal(MAX_SIGNAL_BYTES + 1)).is_err());

        let profile = |name: String, avatar: Option<String>| {
            Message::Profile(Profile {
                seq: 1,
                name,
                avatar,
            })
        };
        assert!(reopen(&profile("Bia".into(), Some("javascript:1".into()))).is_err());
        assert_eq!(
            reopen(&profile("B".repeat(9_000), None)).unwrap(),
            profile("B".repeat(names::MAX_NAME_CHARS), None)
        );
    }
}
