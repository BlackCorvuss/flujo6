//! Tarjetas de red del equipo, con el nombre que usa Npcap.
use serde::Serialize;
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

#[derive(Debug, Serialize)]
pub struct Interfaz {
    pub nombre: String,
    pub titulo: String,
    pub descripcion: String,
    pub mac: String,
    pub ip: String,
    pub activa: bool,
}

pub fn interfaces() -> Vec<Interfaz> {
    let mut tam = 32 * 1024u32;
    let mut b: Vec<u64> = Vec::new();
    for _ in 0..4 {
        // u64 para que el búfer quede alineado como exige la estructura.
        b.resize(tam as usize / 8 + 1, 0);
        // SAFETY: el búfer tiene al menos `tam` octetos; si falta sitio, la API indica cuántos.
        let r = unsafe {
            let f = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
            GetAdaptersAddresses(AF_INET.0.into(), f, None, Some(b.as_mut_ptr().cast()), &mut tam)
        };
        match r {
            0 => break,
            111 => continue, // ERROR_BUFFER_OVERFLOW
            _ => return vec![],
        }
    }
    let mut v = Vec::new();
    let mut p = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    // SAFETY: lista enlazada dentro de `b`, que sigue vivo; los textos terminan en NUL y se copian.
    unsafe {
        while let Some(a) = p.as_ref() {
            p = a.Next;
            // Solo Ethernet (6) y Wi-Fi (71): son las que admiten tramas GOOSE.
            if a.PhysicalAddressLength != 6 || !matches!(a.IfType, 6 | 71) {
                continue;
            }
            let ip = a.FirstUnicastAddress.as_ref().and_then(|u| (u.Address.lpSockaddr as *const SOCKADDR_IN).as_ref());
            v.push(Interfaz {
                nombre: format!("\\Device\\NPF_{}", a.AdapterName.to_string().unwrap_or_default()),
                titulo: a.FriendlyName.to_string().unwrap_or_default(),
                descripcion: a.Description.to_string().unwrap_or_default(),
                mac: a.PhysicalAddress[..6].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("-"),
                ip: ip.map(|i| std::net::Ipv4Addr::from(i.sin_addr.S_un.S_addr.to_ne_bytes()).to_string()).unwrap_or_default(),
                activa: a.OperStatus == IfOperStatusUp,
            });
        }
    }
    v.sort_by_key(|i| !i.activa);
    v
}
