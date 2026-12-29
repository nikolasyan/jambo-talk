//! A trilha de controle: o que dois PCs dizem um pro outro, em ordem e sem perder nada.
//!
//! Cada mensagem vai com o tamanho na frente (2 bytes). O formato é o postcard, que não
//! guarda nomes: **mensagem nova entra no fim do [`Control`], e as que existem não mudam**.
//! Quem é mais antigo não conhece o número dela, pula e continua ouvindo.

use std::net::SocketAddr;

use iroh::endpoint::{RecvStream, SendStream};
use postcard::from_bytes;
use serde::{Deserialize, Serialize};

use super::{packet::Malformed, VideoTrack, MAX_CONTROL_BYTES, MAX_VIEWING};

/// Quantas mensagens esta versão conhece.
const KNOWN: u32 = 10;

/// Máximo de itens na lista do que o PC sabe fazer.
const MAX_ABILITIES: usize = 32;

/// Máximo de endereços num pedido de passagem.
pub(super) const MAX_DOORS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Control {
    /// A primeira de cada lado.
    Hello(Hello),
    /// Dita por quem tem o id menor: é esta conexão que vale.
    Welcome,
    /// Quais vídeos seus quero receber. Vale a última.
    Want { camera: bool, screen: bool },
    /// Não consigo seguir este vídeo sem um quadro-chave.
    NeedKey(VideoTrack),
    /// Como estou recebendo o que você manda.
    Receiving(Receiving),
    /// O que estou fazendo. Vale a última.
    Activity {
        talking: bool,
        viewing: Vec<[u8; 32]>,
    },
    /// Acertei um jambo em alguém.
    Jambo {
        at: [u8; 32],
        on: VideoTrack,
        x: f32,
        y: f32,
    },
    /// O que estou mandando, com a época de cada trilha. Vale a última.
    Sending(Sending),
    /// Vou procurar o caminho direto: bata antes de mim nestes endereços meus (ADR 0027).
    Knock(Vec<SocketAddr>),
    /// Abri uma porta nova só pra você, com esta chave: ligue nela (ADR 0029).
    Side([u8; 32]),
}

/// Número da versão da mídia, na lista do que o PC sabe fazer.
pub(super) const ABILITY_MEDIA: u16 = 1;

/// Muda cada vez que o app abre: diz se a pessoa reabriu o dela.
pub(super) const ABILITY_RUN: u16 = 2;

/// Abre porta nova e liga na dos outros.
pub(super) const ABILITY_SIDE: u16 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Hello {
    /// Pares de número e valor. Número desconhecido é ignorado.
    pub(super) abilities: Vec<(u16, u32)>,
}

impl Hello {
    pub(super) fn get(&self, ability: u16) -> Option<u32> {
        let mut found = self.abilities.iter().filter(|(n, _)| *n == ability);
        found.next().map(|(_, value)| *value)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Receiving {
    /// Som perdido desde o último aviso, em milésimos.
    pub(super) lost: u16,
    /// Último quadro inteiro que chegou da câmera e da tela.
    pub(super) camera: Option<u32>,
    pub(super) screen: Option<u32>,
}

/// As trilhas ligadas, cada uma com a sua época.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Sending {
    pub(super) voice: Option<u16>,
    pub(super) camera: Option<u16>,
    pub(super) screen: Option<u16>,
    pub(super) screen_sound: Option<u16>,
}

/// Abre uma mensagem. `None` é uma que esta versão não conhece.
pub(super) fn decode(bytes: &[u8]) -> Result<Option<Control>, Malformed> {
    // O número da mensagem vem primeiro, do mesmo jeito que o postcard escreve.
    let (number, _) = postcard::take_from_bytes::<u32>(bytes).map_err(|_| Malformed)?;
    if number >= KNOWN {
        return Ok(None);
    }
    let message = from_bytes(bytes).map_err(|_| Malformed)?;
    let fine = match &message {
        Control::Hello(hello) => hello.abilities.len() <= MAX_ABILITIES,
        Control::Activity { viewing, .. } => viewing.len() <= MAX_VIEWING,
        Control::Knock(at) => at.len() <= MAX_DOORS,
        Control::Jambo { x, y, .. } => [x, y].iter().all(|v| (0.0..=1.0).contains(*v)),
        _ => true,
    };
    fine.then_some(Some(message)).ok_or(Malformed)
}

pub(super) fn encode(message: &Control) -> Result<Vec<u8>, Malformed> {
    let body = postcard::to_stdvec(message).map_err(|_| Malformed)?;
    let size = u16::try_from(body.len()).map_err(|_| Malformed)?;
    if body.len() > MAX_CONTROL_BYTES {
        return Err(Malformed);
    }
    let mut out = size.to_le_bytes().to_vec();
    out.extend(body);
    Ok(out)
}

/// Por que a trilha de controle parou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Broken {
    /// A conexão ou a trilha acabou.
    Closed,
    /// O tamanho anunciado passa do limite: não dá pra saber onde começa a próxima.
    Garbage,
}

pub(super) async fn write(stream: &mut SendStream, message: &Control) -> Result<(), Broken> {
    let bytes = encode(message).map_err(|_| Broken::Garbage)?;
    stream.write_all(&bytes).await.map_err(|_| Broken::Closed)
}

/// Lê os bytes da próxima mensagem, ainda fechada.
pub(super) async fn read(stream: &mut RecvStream) -> Result<Vec<u8>, Broken> {
    let mut size = [0; 2];
    stream
        .read_exact(&mut size)
        .await
        .map_err(|_| Broken::Closed)?;
    let size = usize::from(u16::from_le_bytes(size));
    if size == 0 || size > MAX_CONTROL_BYTES {
        return Err(Broken::Garbage);
    }
    let mut body = vec![0; size];
    stream
        .read_exact(&mut body)
        .await
        .map_err(|_| Broken::Closed)?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Control> {
        vec![
            Control::Hello(Hello {
                abilities: vec![(1, 1)],
            }),
            Control::Welcome,
            Control::Want {
                camera: true,
                screen: false,
            },
            Control::NeedKey(VideoTrack::Screen),
            Control::Receiving(Receiving {
                screen: Some(4),
                ..Receiving::default()
            }),
            Control::Activity {
                talking: true,
                viewing: vec![[7; 32]; MAX_VIEWING],
            },
            Control::Jambo {
                at: [1; 32],
                on: VideoTrack::Camera,
                x: 0.5,
                y: 1.0,
            },
            Control::Sending(Sending {
                voice: Some(3),
                ..Sending::default()
            }),
            Control::Knock(vec![([203, 0, 113, 9], 4_000).into(); MAX_DOORS]),
            Control::Side([7; 32]),
        ]
    }

    #[test]
    fn todas_vao_e_voltam_e_o_numero_de_cada_uma_nao_muda() {
        assert_eq!(all().len(), KNOWN as usize);
        for (number, message) in all().into_iter().enumerate() {
            let bytes = encode(&message).unwrap();
            assert_eq!(bytes[2] as usize, number, "mudou a ordem do Control");
            assert_eq!(decode(&bytes[2..]), Ok(Some(message)));
        }
    }

    /// Os bytes da 0.2.0. Se este teste quebrar, quem ainda não atualizou para de entender este
    /// PC na chamada: não ajuste os números.
    #[test]
    fn o_formato_e_o_da_0_2_0() {
        let body = |message: &Control| encode(message).unwrap()[2..].to_vec();
        let key = |bytes: &[u8]| [bytes, &[7; 32]].concat();
        let sending = Control::Sending(Sending {
            voice: Some(300),
            camera: None,
            screen: Some(1),
            screen_sound: None,
        });
        let receiving = Control::Receiving(Receiving {
            lost: 5,
            camera: None,
            screen: Some(300),
        });
        let activity = Control::Activity {
            talking: true,
            viewing: vec![[7; 32]],
        };
        let jambo = Control::Jambo {
            at: [7; 32],
            on: VideoTrack::Screen,
            x: 0.5,
            y: 1.0,
        };
        let want = Control::Want {
            camera: true,
            screen: false,
        };
        let hello = Control::Hello(Hello {
            abilities: vec![(ABILITY_MEDIA, 1), (ABILITY_RUN, 300)],
        });
        let expected = [
            (hello, b"\x00\x02\x01\x01\x02\xac\x02".to_vec()),
            (Control::Welcome, vec![1]),
            (want, vec![2, 1, 0]),
            (Control::NeedKey(VideoTrack::Camera), vec![3, 0]),
            (Control::NeedKey(VideoTrack::Screen), vec![3, 1]),
            (receiving, b"\x04\x05\x00\x01\xac\x02".to_vec()),
            (activity, key(&[5, 1, 1])),
            (
                jambo,
                [&key(&[6])[..], b"\x01\x00\x00\x00\x3f\x00\x00\x80\x3f"].concat(),
            ),
            (sending, b"\x07\x01\xac\x02\x00\x01\x01\x00".to_vec()),
        ];
        for (message, bytes) in expected {
            assert_eq!(body(&message), bytes, "{message:?}");
        }
        assert_eq!(encode(&Control::Welcome).unwrap(), [1, 0, 1], "o tamanho");
    }

    #[test]
    fn mensagem_nova_e_pulada_e_a_estragada_e_recusada() {
        assert_eq!(decode(&[KNOWN as u8, 1, 2, 3]), Ok(None));
        assert_eq!(decode(&[200, 1, 9]), Ok(None));
        assert_eq!(decode(&[]), Err(Malformed));
        assert_eq!(decode(&[0]), Err(Malformed));
        let doors = Control::Knock(vec![([203, 0, 113, 9], 1).into(); MAX_DOORS + 1]);
        assert_eq!(
            decode(&postcard::to_stdvec(&doors).unwrap()),
            Err(Malformed)
        );
        let crowd = Control::Activity {
            talking: false,
            viewing: vec![[0; 32]; MAX_VIEWING + 1],
        };
        assert_eq!(
            decode(&postcard::to_stdvec(&crowd).unwrap()),
            Err(Malformed)
        );
        for x in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
            let jambo = Control::Jambo {
                at: [0; 32],
                on: VideoTrack::Screen,
                x,
                y: 0.0,
            };
            assert_eq!(
                decode(&postcard::to_stdvec(&jambo).unwrap()),
                Err(Malformed)
            );
        }
    }
}
