//! As placas de rede ligadas, pro diagnóstico: a VPN aparece aqui.
//!
//! Diz o modelo da placa e que tipo de endereço ela tem. Nunca o endereço, nem o nome que a pessoa
//! deu pra rede.

use std::net::Ipv6Addr;

use windows::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS},
    NetworkManagement::{
        IpHelper::{
            GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST,
            GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_IEEE80211, IF_TYPE_PPP,
            IF_TYPE_PROP_VIRTUAL, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL,
            IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN6},
};

/// Pedaços de nome de VPN e de rede de mentira. Muitas dizem ao Windows que são placa de cabo.
const VIRTUAL: [&str; 17] = [
    "vpn",
    "radmin",
    "hamachi",
    "tailscale",
    "zerotier",
    "wireguard",
    "wintun",
    "tap-",
    "tunnel",
    "openvpn",
    "nordlynx",
    "warp",
    "fortinet",
    "virtual",
    "vmware",
    "hyper-v",
    "npcap",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Adapter {
    model: String,
    kind: u32,
    /// Tem um roteador do outro lado: por ela se sai pra internet.
    gateway: bool,
    v4: bool,
    /// Um IPv6 de internet, e não só o da rede de casa.
    v6: bool,
}

impl Adapter {
    fn is_virtual(&self) -> bool {
        let model = self.model.to_lowercase();
        [IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL, IF_TYPE_TUNNEL].contains(&self.kind)
            || VIRTUAL.iter().any(|part| model.contains(part))
    }

    fn line(&self) -> String {
        let kind = match self.kind {
            _ if self.is_virtual() => "VPN ou placa virtual",
            IF_TYPE_IEEE80211 => "Wi-Fi",
            _ => "cabo",
        };
        let mut parts = vec![kind];
        parts.extend(self.v4.then_some("IPv4"));
        parts.extend(self.v6.then_some("IPv6 de internet"));
        parts.extend(self.gateway.then_some("sai pra internet"));
        format!("  {}: {}", self.model, parts.join(", "))
    }
}

/// Uma linha por placa ligada.
pub fn describe() -> String {
    match list() {
        Ok(all) if all.is_empty() => "  (nenhuma ligada)".into(),
        Ok(all) => {
            let lines: Vec<_> = all.iter().map(Adapter::line).collect();
            lines.join("\n")
        }
        Err(code) => format!("  (o Windows não contou: erro {code})"),
    }
}

fn list() -> Result<Vec<Adapter>, u32> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    // A lista pode crescer entre uma pergunta e outra.
    for _ in 0..4 {
        // De 8 em 8 bytes, que é o alinhamento que a estrutura pede.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first: *mut IP_ADAPTER_ADDRESSES_LH = buffer.as_mut_ptr().cast();
        // SAFETY: `first` aponta pra `size` bytes alinhados, e o Windows não escreve além disso.
        let code = unsafe {
            GetAdaptersAddresses(AF_UNSPEC.0.into(), flags, None, Some(first), &mut size)
        };
        if code == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        // Sem nenhuma placa com endereço o Windows devolve erro em vez de lista vazia.
        const NO_DATA: u32 = 232;
        if code == NO_DATA {
            return Ok(Vec::new());
        }
        if code != ERROR_SUCCESS.0 {
            return Err(code);
        }
        // SAFETY: deu certo, então `first` começa uma lista válida, toda dentro de `buffer`, que
        // continua viva até o fim da leitura.
        return Ok(unsafe { read(first) });
    }
    Err(ERROR_BUFFER_OVERFLOW.0)
}

/// # Safety
/// `at` é nulo ou o começo de uma lista que `GetAdaptersAddresses` preencheu.
unsafe fn read(mut at: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
    let mut all = Vec::new();
    // SAFETY: cada ponteiro da lista é nulo ou aponta pra dentro dela.
    while let Some(one) = unsafe { at.as_ref() } {
        at = one.Next;
        if one.OperStatus != IfOperStatusUp || one.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        let mut adapter = Adapter {
            // SAFETY: texto do Windows com zero no fim, dentro da lista.
            model: unsafe { one.Description.to_string() }.unwrap_or_else(|_| "?".into()),
            kind: one.IfType,
            gateway: !one.FirstGatewayAddress.is_null(),
            ..Adapter::default()
        };
        let mut address = one.FirstUnicastAddress;
        // SAFETY: como a lista de fora, esta é nula ou aponta pra dentro do que foi preenchido.
        while let Some(unicast) = unsafe { address.as_ref() } {
            address = unicast.Next;
            let socket = unicast.Address.lpSockaddr;
            // SAFETY: a família diz qual estrutura está ali, e só se lê a que ela diz.
            unsafe {
                match socket.as_ref().map(|s| s.sa_family) {
                    Some(AF_INET) => adapter.v4 = true,
                    Some(AF_INET6) => {
                        let v6 = &*socket.cast::<SOCKADDR_IN6>();
                        adapter.v6 |= is_global(Ipv6Addr::from(v6.sin6_addr.u.Byte));
                    }
                    _ => {}
                }
            }
        }
        all.push(adapter);
    }
    all
}

/// Os endereços de internet do IPv6 começam todos por 2 ou 3.
fn is_global(ip: Ipv6Addr) -> bool {
    ip.segments()[0] & 0xe000 == 0x2000
}

#[cfg(test)]
mod tests {
    use super::*;

    const CABLE: u32 = 6;

    #[test]
    fn a_vpn_aparece_mesmo_dizendo_que_e_cabo() {
        let line = |model: &str, kind| {
            Adapter {
                model: model.into(),
                kind,
                gateway: false,
                v4: true,
                v6: false,
            }
            .line()
        };
        for (model, kind) in [
            ("Famatech Radmin VPN Ethernet Adapter", CABLE),
            ("LogMeIn Hamachi Virtual Ethernet Adapter", CABLE),
            ("Tailscale Tunnel", IF_TYPE_PROP_VIRTUAL),
            ("Empresa", IF_TYPE_PPP),
        ] {
            let line = line(model, kind);
            assert!(line.contains("VPN ou placa virtual"), "{line}");
        }
        assert_eq!(
            line("Realtek PCIe GbE Family Controller", CABLE),
            "  Realtek PCIe GbE Family Controller: cabo, IPv4"
        );
        assert!(line("Intel(R) Wi-Fi 6 AX201", IF_TYPE_IEEE80211).contains("Wi-Fi, IPv4"));
    }

    #[test]
    fn o_windows_conta_as_placas_deste_pc() {
        let all = list().unwrap();
        assert!(all.iter().all(|a| !a.model.is_empty()));
        println!("{}", describe());
    }
}
