//! Tipos que atravessam a ponte com o front.
//!
//! Cada um deriva `TS`, então o `cargo test` gera o mesmo tipo em TypeScript
//! em `src/lib/api/types/`. Assim o contrato entre front e back não sai de
//! sincronia.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::blob::Blob;

/// Algo falhou neste PC e a pessoa precisa saber. O texto de cada um, com o motivo e o
/// que fazer, fica no front (`src/lib/problems.ts`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Problem {
    /// A chave que identifica este PC estragou, e o app criou outra.
    IdentityReset,
    /// O perfil estragou: nome, foto e código do grupo voltaram ao zero.
    ProfileReset,
    /// O arquivo dos canais estragou: voltou a ter só o Geral.
    GroupReset,
    /// O arquivo dos canais existe, mas não abriu. O app tenta de novo sozinho.
    GroupUnread,
    /// A lista de grupos guardados estragou ou não abriu.
    GroupsUnread,
    /// Não dá pra gravar no disco.
    NotSaving,
    /// O app fechou por um erro na última vez. Daqui pra baixo, quem avisa é o `src-tauri`.
    Crashed,
    /// O registro em arquivo não ligou.
    NoLog,
    /// Não dá pra perceber quando o microfone padrão do Windows muda.
    MicWatch,
}

/// O próprio perfil: id, nome e foto.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileView {
    /// Id do membro (chave pública do iroh, em z-base-32).
    pub id: String,
    /// `None` até a pessoa passar pela tela de entrada.
    pub name: Option<String>,
    /// Foto em data URL, ou `None`.
    pub avatar: Option<String>,
    /// O banner do perfil em data URL, ou `None`. O front antigo não usa.
    #[serde(skip)]
    pub banner: Option<String>,
    /// Os quadros da foto que se mexe, ou `None`. O front antigo não usa.
    #[serde(skip)]
    pub motion: Option<Blob>,
    /// Código do grupo salvo neste PC, ou `None` antes de digitar.
    pub group_code: Option<String>,
    /// Os outros grupos em que a pessoa já esteve, do mais recente pro mais antigo.
    #[serde(skip)]
    pub groups: Vec<OtherGroup>,
}

impl ProfileView {
    /// Todos os códigos guardados neste PC. Nenhum pode ir no diagnóstico.
    pub fn codes(&self) -> Vec<&str> {
        let others = self.groups.iter().map(|g| g.code.as_str());
        self.group_code
            .as_deref()
            .into_iter()
            .chain(others)
            .collect()
    }
}

/// Um grupo guardado, pra voltar sem digitar o código.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherGroup {
    pub code: String,
    pub name: String,
    /// Os nomes dos canais: dois grupos podem ter o mesmo nome.
    pub channels: Vec<String>,
}

/// Um membro do grupo, como aparece nas listas.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MemberView {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// O banner do perfil em data URL, ou `None`. O front antigo não usa.
    #[serde(skip)]
    pub banner: Option<String>,
    /// Os quadros da foto que se mexe, ou `None`. O front antigo não usa.
    #[serde(skip)]
    pub motion: Option<Blob>,
    pub online: bool,
    pub is_me: bool,
    /// Canal de voz em que está, ou `None`.
    pub channel: Option<String>,
    pub mic: bool,
    pub cam: bool,
    pub screen: bool,
}

/// Estado da conexão com o grupo.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NetStatus {
    /// Abrindo o endpoint do iroh.
    Starting,
    /// Na rede, procurando os amigos na DHT.
    Searching,
    /// Conectado a pelo menos um amigo.
    Connected,
    /// A conexão com o grupo caiu; tentando de novo sozinho.
    Offline,
}

/// Nome do grupo, canais e servidores STUN.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GroupInfo {
    pub name: String,
    pub channels: Vec<ChannelView>,
    pub stun_servers: Vec<String>,
}

/// Mensagem do WebRTC que chegou de outro membro.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SignalFrom {
    pub from: String,
    /// JSON montado pelo front: uma descrição SDP ou um candidato ICE.
    pub payload: String,
}

/// Um canal de voz, como aparece na barra.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChannelView {
    /// Id fixo do canal. Renomear não muda o id.
    pub id: String,
    pub name: String,
}

/// Nome do grupo e canais vivos, como a galera deixou.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GroupView {
    pub name: String,
    pub channels: Vec<ChannelView>,
}

/// Resultado de uma etapa do diagnóstico de conexão.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CheckState {
    /// Ainda testando.
    Pending,
    /// Funcionou.
    Ok,
    /// Falhou.
    Failed,
}

/// O que o núcleo sabe sobre a conexão, pra tela de diagnóstico.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NetReport {
    pub status: NetStatus,
    /// Servidor de reserva do iroh.
    pub relay: CheckState,
    /// Endereço do servidor de reserva, quando conectou.
    pub relay_url: Option<String>,
    /// A DHT do BitTorrent, a "lista telefônica" do grupo.
    pub dht: CheckState,
    /// Quantos nós da DHT responderam.
    pub dht_nodes: u32,
    /// A hora do PC está certa? Errada, ninguém se acha. `Pending` até
    /// algum servidor de hora responder.
    pub clock: CheckState,
    /// Quantos segundos o PC está adiantado (positivo) ou atrasado
    /// (negativo). `None` se ainda não deu pra conferir.
    pub clock_offset_secs: Option<i32>,
    /// Amigos conectados direto a este PC.
    pub neighbors: u32,
    /// Quantas vezes a conexão com o grupo foi refeita.
    pub reconnects: u32,
    /// Segundos até a próxima tentativa, quando está sem conexão.
    pub retry_in_secs: Option<u32>,
    /// Último erro de rede, já em texto.
    pub last_error: Option<String>,
}
