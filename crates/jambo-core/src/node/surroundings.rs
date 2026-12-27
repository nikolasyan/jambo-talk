//! Que tipo de rede este PC tem, pro diagnóstico. Nunca diz endereço nenhum.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
};

use iroh::{Endpoint, Watcher};

use super::inner::Inner;
use crate::views::{Nat, OwnAddress, Surroundings};

/// Olha a rede a cada medição do iroh, e registra quando algo muda.
pub(super) async fn watch_surroundings(inner: Arc<Inner>) {
    let mut reports = inner.endpoint.net_report();
    let mut last = None;
    while !inner.is_closed() {
        if let Some(report) = reports.get() {
            let now = look(&inner.endpoint, &report);
            if last != Some(now) {
                last = Some(now);
                tracing::info!(
                    roteador = ?now.nat,
                    mesma_porta = ?now.same_port,
                    endereco_do_pc = ?now.own_v4,
                    udp_ipv4 = now.udp_v4,
                    udp_ipv6 = now.udp_v6,
                    ipv4 = now.public_v4,
                    ipv6 = now.public_v6,
                    de_vpn = now.vpn,
                    roteador_abriu_porta = now.router_opened,
                    "a rede deste PC"
                );
                inner.update_report(|r| r.surroundings = Some(now));
            }
        }
        if reports.updated().await.is_err() {
            return;
        }
    }
}

fn look(endpoint: &Endpoint, report: &iroh::unstable_net_report::NetReport) -> Surroundings {
    let own = own_v4();
    let seen = report.global_v4;
    let port = endpoint
        .bound_sockets()
        .iter()
        .find(|at| at.is_ipv4())
        .map(SocketAddr::port);
    let addr = endpoint.addr();
    let ips: Vec<_> = addr.ip_addrs().map(|at| at.ip().to_canonical()).collect();
    let count = |is: fn(&IpAddr) -> bool| ips.iter().filter(|ip| is(ip)).count() as u32;
    Surroundings {
        nat: nat(
            own,
            seen.map(|at| *at.ip()),
            report.mapping_varies_by_dest_ipv4,
        ),
        same_port: seen.zip(port).map(|(seen, port)| seen.port() == port),
        own_v4: own.map(kind),
        udp_v4: report.udp_v4,
        udp_v6: report.udp_v6,
        public_v4: count(|ip| matches!(ip, IpAddr::V4(ip) if kind(*ip) == OwnAddress::Public)),
        public_v6: count(|ip| matches!(ip, IpAddr::V6(ip) if is_global_v6(ip))),
        vpn: count(|ip| matches!(ip, IpAddr::V4(ip) if kind(*ip) == OwnAddress::Vpn)),
        router_opened: endpoint
            .metrics()
            .net_report
            .portmap_external_address_updated
            .get()
            > 0,
    }
}

/// `varies`: servidores diferentes viram portas diferentes?
fn nat(own: Option<Ipv4Addr>, seen: Option<Ipv4Addr>, varies: Option<bool>) -> Nat {
    match (seen, varies) {
        (None, _) => Nat::Unknown,
        (seen, _) if seen == own => Nat::None,
        (_, Some(true)) => Nat::ChangesPort,
        (_, Some(false)) => Nat::KeepsPort,
        (_, None) => Nat::Unknown,
    }
}

/// O endereço por onde este PC sai pra internet. Só pergunta ao Windows: não manda nada.
fn own_v4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Reservado pra exemplos: não é de ninguém.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

fn kind(ip: Ipv4Addr) -> OwnAddress {
    match ip.octets() {
        _ if ip.is_private() || ip.is_loopback() || ip.is_link_local() => OwnAddress::Home,
        // O provedor divide um endereço entre vários clientes. O Tailscale usa a mesma faixa.
        [100, 64..=127, ..] => OwnAddress::Shared,
        // Hamachi e Radmin usam faixas da internet que não são deles.
        [25 | 26, ..] => OwnAddress::Vpn,
        _ => OwnAddress::Public,
    }
}

/// Os endereços de internet do IPv6 começam todos por 2 ou 3.
fn is_global_v6(ip: &std::net::Ipv6Addr) -> bool {
    ip.segments()[0] & 0xe000 == 0x2000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_o_tipo_de_cada_endereco() {
        for (ip, expected) in [
            ("192.168.0.7", OwnAddress::Home),
            ("10.8.0.2", OwnAddress::Home),
            ("100.64.0.1", OwnAddress::Shared),
            ("100.127.9.9", OwnAddress::Shared),
            ("100.128.0.1", OwnAddress::Public),
            ("26.1.2.3", OwnAddress::Vpn),
            ("25.1.2.3", OwnAddress::Vpn),
            ("200.150.10.1", OwnAddress::Public),
        ] {
            assert_eq!(kind(ip.parse().unwrap()), expected, "{ip}");
        }
        for (ip, global) in [
            ("2804:14d::1", true),
            ("fe80::1", false),
            ("fd12::1", false),
            ("::1", false),
        ] {
            assert_eq!(is_global_v6(&ip.parse().unwrap()), global, "{ip}");
        }
    }

    #[tokio::test]
    #[ignore = "usa a internet e mostra a rede deste PC"]
    async fn mostra_a_rede_deste_pc() {
        let endpoint = Endpoint::bind(iroh::endpoint::presets::N0).await.unwrap();
        let mut reports = endpoint.net_report();
        for _ in 0..3 {
            let wait = std::time::Duration::from_secs(12);
            let Ok(Ok(Some(report))) = tokio::time::timeout(wait, reports.updated()).await else {
                continue;
            };
            println!("{:?}", look(&endpoint, &report));
        }
        endpoint.close().await;
    }

    #[test]
    fn diz_o_que_o_roteador_faz_com_a_porta() {
        let [home, out] = ["192.168.0.7", "200.150.10.1"].map(|ip| ip.parse().ok());
        assert_eq!(nat(home, out, Some(true)), Nat::ChangesPort);
        assert_eq!(nat(home, out, Some(false)), Nat::KeepsPort);
        // Um servidor só respondeu: não dá pra comparar.
        assert_eq!(nat(home, out, None), Nat::Unknown);
        assert_eq!(nat(out, out, None), Nat::None);
        assert_eq!(nat(home, None, None), Nat::Unknown);
        assert_eq!(nat(None, None, None), Nat::Unknown);
    }
}
