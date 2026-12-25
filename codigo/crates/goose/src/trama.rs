//! Composición de la trama Ethernet GOOSE.
use crate::ber;
use std::time::{SystemTime, UNIX_EPOCH};

/// Mayor Length admisible: la carga Ethernet no puede superar 1500 octetos.
const MTU: usize = 1500;
/// Calidad del tiempo: reloj no sincronizado.
const RELOJ_NO_SINCRONIZADO: u8 = 0x20;

pub(crate) struct Pdu<'a> {
    pub gocb_ref: &'a str,
    pub ttl_ms: u32,
    pub dat_set: &'a str,
    pub go_id: &'a str,
    pub t: [u8; 8],
    pub st_num: u32,
    pub sq_num: u32,
    pub conf_rev: u32,
    pub entradas: u32,
    /// Datos ya codificados, sin la etiqueta allData.
    pub datos: &'a [u8],
}

impl Pdu<'_> {
    pub fn codificar(&self) -> Vec<u8> {
        let mut c = Vec::with_capacity(self.datos.len() + 256);
        ber::tlv(&mut c, 0x80, self.gocb_ref.as_bytes());
        ber::entero(&mut c, 0x81, self.ttl_ms);
        ber::tlv(&mut c, 0x82, self.dat_set.as_bytes());
        ber::tlv(&mut c, 0x83, self.go_id.as_bytes());
        ber::tlv(&mut c, 0x84, &self.t);
        ber::entero(&mut c, 0x85, self.st_num);
        ber::entero(&mut c, 0x86, self.sq_num);
        // El RTAC descarta los mensajes con simulation o ndsCom en true.
        ber::booleano(&mut c, 0x87, false);
        ber::entero(&mut c, 0x88, self.conf_rev);
        ber::booleano(&mut c, 0x89, false);
        ber::entero(&mut c, 0x8A, self.entradas);
        ber::tlv(&mut c, 0xAB, self.datos);
        let mut pdu = Vec::with_capacity(c.len() + 4);
        ber::tlv(&mut pdu, 0x61, &c);
        pdu
    }
}

pub(crate) struct Enlace {
    pub destino: [u8; 6],
    pub origen: [u8; 6],
    /// (prioridad, VID) si lleva etiqueta 802.1Q.
    pub vlan: Option<(u8, u16)>,
    pub appid: u16,
}

pub(crate) fn ethernet(e: &Enlace, pdu: &[u8]) -> Result<Vec<u8>, String> {
    let longitud = pdu.len() + 8;
    if longitud > MTU {
        return Err(format!(
            "El APDU GOOSE ocupa {} octetos y el máximo es {}: el caso es demasiado grande para un solo mensaje",
            pdu.len(),
            MTU - 8
        ));
    }
    let mut t = Vec::with_capacity(longitud + 18);
    t.extend_from_slice(&e.destino);
    t.extend_from_slice(&e.origen);
    if let Some((prioridad, vid)) = e.vlan {
        t.extend_from_slice(&[0x81, 0x00]);
        t.extend_from_slice(&(u16::from(prioridad) << 13 | vid).to_be_bytes());
    }
    t.extend_from_slice(&[0x88, 0xB8]);
    t.extend_from_slice(&e.appid.to_be_bytes());
    t.extend_from_slice(&(longitud as u16).to_be_bytes());
    t.extend_from_slice(&[0; 4]); // Reserved 1 y 2
    t.extend_from_slice(pdu);
    Ok(t)
}

/// Timestamp de IEC 61850: segundos Unix, fracción / 2^24 y calidad.
pub(crate) fn marca_tiempo(hora: SystemTime) -> Result<[u8; 8], String> {
    let d = hora
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "La hora del equipo es anterior a 1970".to_string())?;
    let s = u32::try_from(d.as_secs())
        .map_err(|_| "La hora del equipo no cabe en la marca de tiempo GOOSE".to_string())?
        .to_be_bytes();
    let f = ((u64::from(d.subsec_nanos()) << 24) / 1_000_000_000).to_be_bytes();
    Ok([s[0], s[1], s[2], s[3], f[5], f[6], f[7], RELOJ_NO_SINCRONIZADO])
}
