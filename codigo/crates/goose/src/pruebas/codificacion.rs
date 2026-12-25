use super::*;
use crate::{ber, trama::*};
use std::time::UNIX_EPOCH;

fn codificado(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = vec![];
    f(&mut v);
    v
}

#[test]
fn longitudes_ber_minimas() {
    for (n, cab) in [
        (0, vec![0x80, 0]),
        (127, vec![0x80, 0x7F]),
        (128, vec![0x80, 0x81, 0x80]),
        (255, vec![0x80, 0x81, 0xFF]),
        (256, vec![0x80, 0x82, 0x01, 0x00]),
        (1492, vec![0x80, 0x82, 0x05, 0xD4]),
    ] {
        let v = codificado(|s| ber::tlv(s, 0x80, &vec![7; n]));
        assert_eq!(v[..cab.len()], cab[..]);
        assert_eq!(v.len(), cab.len() + n);
    }
}

#[test]
fn enteros() {
    for (n, esperado) in [
        (0u32, vec![0x85, 1, 0]),
        (1, vec![0x85, 1, 1]),
        (127, vec![0x85, 1, 0x7F]),
        (128, vec![0x85, 2, 0, 0x80]),
        (255, vec![0x85, 2, 0, 0xFF]),
        (256, vec![0x85, 2, 1, 0]),
        (32768, vec![0x85, 3, 0, 0x80, 0]),
        (123752, vec![0x85, 3, 0x01, 0xE3, 0x68]),
        (0x7FFF_FFFF, vec![0x85, 4, 0x7F, 0xFF, 0xFF, 0xFF]),
        (u32::MAX, vec![0x85, 5, 0, 0xFF, 0xFF, 0xFF, 0xFF]),
    ] {
        assert_eq!(codificado(|s| ber::entero(s, 0x85, n)), esperado, "{n}");
    }
}

#[test]
fn flotantes_y_booleanos() {
    assert_eq!(codificado(|s| ber::flotante(s, 1.0)), [0x87, 5, 8, 0x3F, 0x80, 0, 0]);
    assert_eq!(codificado(|s| ber::flotante(s, -2.5)), [0x87, 5, 8, 0xC0, 0x20, 0, 0]);
    assert_eq!(codificado(|s| ber::booleano(s, 0x87, false)), [0x87, 1, 0]);
    assert_eq!(codificado(|s| ber::booleano(s, 0x87, true)), [0x87, 1, 0xFF]);
}

#[test]
fn marca_de_tiempo() {
    let hora = |s, ns| UNIX_EPOCH + Duration::new(s, ns);
    assert_eq!(marca_tiempo(hora(0, 0)).unwrap(), [0, 0, 0, 0, 0, 0, 0, 0x20]);
    assert_eq!(
        marca_tiempo(hora(0x6543_2100, 500_000_000)).unwrap(),
        [0x65, 0x43, 0x21, 0x00, 0x80, 0, 0, 0x20]
    );
    assert_eq!(marca_tiempo(hora(1, 999_999_900)).unwrap(), [0, 0, 0, 1, 0xFF, 0xFF, 0xFE, 0x20]);
    assert!(marca_tiempo(UNIX_EPOCH - Duration::from_secs(1)).is_err());
    assert!(marca_tiempo(hora(1 << 32, 0)).is_err());
}

const PDU_CORTO: [u8; 51] = [
    0x61, 49, 0x80, 1, b'A', 0x81, 1, 40, 0x82, 1, b'B', 0x83, 1, b'C', //
    0x84, 8, 0, 0, 0, 1, 0x80, 0, 0, 0x20, 0x85, 1, 1, 0x86, 1, 0, 0x87, 1, 0, //
    0x88, 1, 1, 0x89, 1, 0, 0x8A, 1, 1, 0xAB, 7, 0x87, 5, 8, 0x3F, 0x80, 0, 0,
];

#[test]
fn trama_con_y_sin_vlan() {
    let datos = codificado(|s| ber::flotante(s, 1.0));
    let pdu = Pdu {
        gocb_ref: "A",
        ttl_ms: 40,
        dat_set: "B",
        go_id: "C",
        t: [0, 0, 0, 1, 0x80, 0, 0, 0x20],
        st_num: 1,
        sq_num: 0,
        conf_rev: 1,
        entradas: 1,
        datos: &datos,
    }
    .codificar();
    assert_eq!(pdu, PDU_CORTO);

    let mut e = Enlace {
        destino: [1, 0x0C, 0xCD, 1, 0, 1],
        origen: [2, 0, 0, 0, 0, 6],
        vlan: None,
        appid: 0x3FFF,
    };
    let macs = [1, 0x0C, 0xCD, 1, 0, 1, 2, 0, 0, 0, 0, 6];
    let cola = [&[0x88, 0xB8, 0x3F, 0xFF, 0, 59, 0, 0, 0, 0][..], &pdu].concat();
    assert_eq!(ethernet(&e, &pdu).unwrap(), [&macs[..], &cola].concat());
    e.vlan = Some((4, 0));
    assert_eq!(ethernet(&e, &pdu).unwrap(), [&macs[..], &[0x81, 0, 0x80, 0], &cola].concat());
    e.vlan = Some((7, 0xABC));
    assert_eq!(ethernet(&e, &pdu).unwrap()[12..16], [0x81, 0, 0xEA, 0xBC]);
}

#[test]
fn limite_mtu() {
    let e = Enlace { destino: [1; 6], origen: [2; 6], vlan: Some((4, 1)), appid: 1 };
    assert_eq!(ethernet(&e, &[0; 1492]).unwrap().len(), 1518);
    assert!(ethernet(&e, &[0; 1493]).is_err());
}

/// Captura publicada en osqa-ask.wireshark.org/questions/18452. Su autor omitió el texto de
/// gocbRef (26 octetos), datSet (24) y goID (14): aquí van rellenos de la misma longitud. Todo
/// lo demás se compara con los octetos publicados.
#[test]
fn vector_publicado() {
    let mut datos = vec![0x84, 0x09, 0x00];
    datos.extend([0x55; 8]);
    datos.extend([0x84, 0x11, 0x00]);
    datos.extend([0x55; 16]);
    let (gocb, dat, id) = ("G".repeat(26), "D".repeat(24), "I".repeat(14));
    let pdu = Pdu {
        gocb_ref: &gocb,
        ttl_ms: 9000,
        dat_set: &dat,
        go_id: &id,
        t: [0, 0, 0, 0, 0, 0, 0, 0x3F],
        st_num: 1,
        sq_num: 123752,
        conf_rev: 1,
        entradas: 2,
        datos: &datos,
    }
    .codificar();
    let e = Enlace {
        destino: [0x01, 0xA0, 0xF4, 0x04, 0x9C, 0x5F],
        origen: [0x00, 0xA0, 0xF4, 0x04, 0x9C, 0x5F],
        vlan: None,
        appid: 0,
    };
    let esperado = [
        &[0x01, 0xA0, 0xF4, 0x04, 0x9C, 0x5F, 0x00, 0xA0, 0xF4, 0x04, 0x9C, 0x5F][..],
        &[0x88, 0xB8, 0, 0, 0, 0x93, 0, 0, 0, 0, 0x61, 0x81, 0x88, 0x80, 0x1A],
        gocb.as_bytes(),
        &[0x81, 0x02, 0x23, 0x28, 0x82, 0x18],
        dat.as_bytes(),
        &[0x83, 0x0E],
        id.as_bytes(),
        &[0x84, 8, 0, 0, 0, 0, 0, 0, 0, 0x3F, 0x85, 1, 1, 0x86, 3, 0x01, 0xE3, 0x68],
        &[0x87, 1, 0, 0x88, 1, 1, 0x89, 1, 0, 0x8A, 1, 2, 0xAB, 0x1E],
        &datos,
    ]
    .concat();
    assert_eq!(pdu.len(), 136 + 3);
    assert_eq!(ethernet(&e, &pdu).unwrap(), esperado);
}

#[test]
fn archivo_pcap() {
    let mut f = vec![];
    pcap::cabecera(&mut f).unwrap();
    assert_eq!(
        f,
        [0xD4, 0xC3, 0xB2, 0xA1, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0, 0, 1, 0, 0, 0]
    );
    pcap::registro(&mut f, UNIX_EPOCH + Duration::new(0x0102_0304, 5_999), &[9, 8, 7]).unwrap();
    assert_eq!(f[24..], [4, 3, 2, 1, 5, 0, 0, 0, 3, 0, 0, 0, 3, 0, 0, 0, 9, 8, 7]);
    assert!(pcap::registro(&mut f, UNIX_EPOCH - Duration::from_secs(1), &[1]).is_err());
    assert!(pcap::registro(&mut f, UNIX_EPOCH, &[0; 65536]).is_err());
}
