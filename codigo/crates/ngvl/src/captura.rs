//! Trama Ethernet/IPv4/UDP equivalente a un envío NGVL, para guardarla en un .pcap.
//! El sistema operativo construye las cabeceras reales; estas son una reconstrucción.
use std::net::Ipv4Addr;

pub struct Extremo {
    pub mac: [u8; 6],
    pub ip: Ipv4Addr,
    pub puerto: u16,
}

/// Suma en complemento a uno de 16 bits (RFC 1071).
fn suma(trozos: &[&[u8]]) -> u16 {
    let mut s = 0u32;
    // Solo el último trozo puede tener longitud impar.
    for t in trozos {
        for p in t.chunks(2) {
            s += u32::from(u16::from_be_bytes([p[0], *p.get(1).unwrap_or(&0)]));
        }
    }
    while s >> 16 != 0 {
        s = (s & 0xFFFF) + (s >> 16);
    }
    !(s as u16)
}

pub fn trama_udp(origen: &Extremo, destino: &Extremo, ident: u16, datos: &[u8]) -> Result<Vec<u8>, String> {
    let udp_len = u16::try_from(8 + datos.len()).map_err(|_| "Telegrama demasiado largo")?;
    let ip_len = udp_len.checked_add(20).ok_or("Telegrama demasiado largo")?;

    let mut ip = vec![0x45, 0];
    ip.extend(ip_len.to_be_bytes());
    ip.extend(ident.to_be_bytes());
    ip.extend([0, 0, 128, 17, 0, 0]); // sin fragmentar, TTL 128, UDP, suma a 0
    ip.extend(origen.ip.octets());
    ip.extend(destino.ip.octets());
    let c = suma(&[&ip]);
    ip[10..12].copy_from_slice(&c.to_be_bytes());

    let mut udp = Vec::with_capacity(usize::from(udp_len));
    udp.extend(origen.puerto.to_be_bytes());
    udp.extend(destino.puerto.to_be_bytes());
    udp.extend(udp_len.to_be_bytes());
    udp.extend([0, 0]);
    udp.extend(datos);
    let l = udp_len.to_be_bytes();
    let c = suma(&[&ip[12..20], &[0, 17, l[0], l[1]], &udp]);
    // En UDP una suma 0 significa "sin suma": se transmite como FFFF.
    udp[6..8].copy_from_slice(&if c == 0 { 0xFFFF } else { c }.to_be_bytes());

    let mut t = Vec::with_capacity(14 + usize::from(ip_len));
    t.extend(destino.mac);
    t.extend(origen.mac);
    t.extend([0x08, 0x00]);
    t.extend(ip);
    t.extend(udp);
    Ok(t)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn suma_del_ejemplo_del_rfc_1071() {
        // RFC 1071, sección 3: la suma es ddf2 y se transmite su complemento.
        assert_eq!(suma(&[&[0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7]]), !0xddf2);
    }

    #[test]
    fn cabeceras_y_sumas_se_verifican() {
        let o = Extremo { mac: [2, 0, 0, 0, 0, 6], ip: Ipv4Addr::new(192, 0, 2, 6), puerto: 50000 };
        let d = Extremo { mac: [2, 0, 0, 0, 0, 1], ip: Ipv4Addr::new(192, 0, 2, 1), puerto: 1202 };
        for datos in [&b"abc"[..], b"abcd", b""] {
            let t = trama_udp(&o, &d, 7, datos).unwrap();
            assert_eq!(t.len(), 42 + datos.len());
            assert_eq!(&t[12..14], [8, 0]);
            assert_eq!(suma(&[&t[14..34]]), 0);
            let l = ((8 + datos.len()) as u16).to_be_bytes();
            assert_eq!(suma(&[&t[26..34], &[0, 17, l[0], l[1]], &t[34..]]), 0);
            assert_eq!(&t[36..38], 1202u16.to_be_bytes());
            assert_eq!(&t[42..], datos);
        }
        assert!(trama_udp(&o, &d, 0, &vec![0; 65_520]).is_err());
    }
}
