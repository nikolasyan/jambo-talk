//! O que o núcleo conta pro resto do app: a lista de pessoas, os canais, o estado da rede.

use serde::{Deserialize, Serialize};

use crate::blob::Blob;

/// Algo falhou neste PC e a pessoa precisa saber. O texto de cada um, com o motivo e o
/// que fazer, fica em `jambo-app` (`problems.rs`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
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
    /// O app fechou por um erro na última vez. Daqui pra baixo, quem avisa é o programa.
    Crashed,
    /// O registro em arquivo não ligou.
    NoLog,
    /// Não dá pra perceber quando o microfone padrão do Windows muda.
    MicWatch,
}

/// O próprio perfil: id, nome e foto.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupInfo {
    pub name: String,
    pub channels: Vec<ChannelView>,
    pub stun_servers: Vec<String>,
}

/// Mensagem do WebRTC que chegou de outro membro.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignalFrom {
    pub from: String,
    /// JSON montado pelo front: uma descrição SDP ou um candidato ICE.
    pub payload: String,
}

/// Um canal de voz, como aparece na barra.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelView {
    /// Id fixo do canal. Renomear não muda o id.
    pub id: String,
    pub name: String,
}

/// Nome do grupo e canais vivos, como a galera deixou.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub name: String,
    pub channels: Vec<ChannelView>,
}

/// Resultado de uma etapa do diagnóstico de conexão.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CheckState {
    /// Ainda testando.
    Pending,
    /// Funcionou.
    Ok,
    /// Falhou.
    Failed,
}

/// O que o núcleo sabe sobre a conexão, pra tela de diagnóstico.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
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
    /// `None` enquanto a rede não foi medida.
    pub surroundings: Option<Surroundings>,
}

/// Que tipo de rede este PC tem. Sem endereços: vai no diagnóstico que a pessoa manda.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Surroundings {
    pub nat: Nat,
    /// O roteador manteve a mesma porta que o app usa neste PC.
    pub same_port: Option<bool>,
    /// O endereço por onde este PC sai pra internet.
    pub own_v4: Option<OwnAddress>,
    /// Um servidor de fora respondeu direto, sem intermediário.
    pub udp_v4: bool,
    pub udp_v6: bool,
    /// Quantos endereços de internet este PC oferece aos outros.
    pub public_v4: u32,
    pub public_v6: u32,
    /// Quantos endereços das faixas do Hamachi e do Radmin.
    pub vpn: u32,
    /// O roteador já abriu uma porta a pedido do app (UPnP e parecidos).
    pub router_opened: bool,
}

/// O que o roteador faz com a porta de quem sai pra internet.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Nat {
    Unknown,
    /// O PC está direto na internet.
    None,
    /// A mesma porta pra todo mundo: dá pra ser achado.
    KeepsPort,
    /// Uma porta pra cada destino: é o mais difícil de ligar direto.
    ChangesPort,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OwnAddress {
    Home,
    /// Da faixa em que o provedor divide um endereço entre clientes. O Tailscale usa a mesma.
    Shared,
    Vpn,
    Public,
}
