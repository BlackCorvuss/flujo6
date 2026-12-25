//! Escritura de archivos .pcap clásicos (microsegundos, LINKTYPE_ETHERNET).
use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};

const LONGITUD_MAXIMA: u32 = 65535;

pub fn cabecera(w: &mut impl Write) -> io::Result<()> {
    let mut c = Vec::with_capacity(24);
    c.extend_from_slice(&0xA1B2_C3D4u32.to_le_bytes());
    c.extend_from_slice(&2u16.to_le_bytes());
    c.extend_from_slice(&4u16.to_le_bytes());
    // Zona horaria, precisión, longitud máxima y tipo de enlace (1 = Ethernet).
    for v in [0, 0, LONGITUD_MAXIMA, 1] {
        c.extend_from_slice(&v.to_le_bytes());
    }
    w.write_all(&c)
}

pub fn registro(w: &mut impl Write, hora: SystemTime, trama: &[u8]) -> io::Result<()> {
    let invalido = |m: &str| io::Error::new(io::ErrorKind::InvalidInput, m.to_string());
    let d = hora
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalido("hora anterior a 1970"))?;
    let segundos =
        u32::try_from(d.as_secs()).map_err(|_| invalido("la hora no cabe en el formato pcap"))?;
    let longitud = u32::try_from(trama.len())
        .ok()
        .filter(|&n| n <= LONGITUD_MAXIMA)
        .ok_or_else(|| invalido("trama demasiado larga"))?;
    let mut r = Vec::with_capacity(16 + trama.len());
    for v in [segundos, d.subsec_micros(), longitud, longitud] {
        r.extend_from_slice(&v.to_le_bytes());
    }
    r.extend_from_slice(trama);
    w.write_all(&r)
}
