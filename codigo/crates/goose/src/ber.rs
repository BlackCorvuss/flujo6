//! Codificación BER mínima (longitud definida) para el PDU GOOSE.

/// Añade etiqueta, longitud mínima y contenido.
pub(crate) fn tlv(salida: &mut Vec<u8>, etiqueta: u8, contenido: &[u8]) {
    salida.push(etiqueta);
    let n = contenido.len();
    if n < 0x80 {
        salida.push(n as u8);
    } else {
        let octetos = n.to_be_bytes();
        let inicio = octetos.iter().position(|&b| b != 0).unwrap_or(0);
        salida.push(0x80 | (octetos.len() - inicio) as u8);
        salida.extend_from_slice(&octetos[inicio..]);
    }
    salida.extend_from_slice(contenido);
}

/// Entero sin signo con el mínimo de octetos; 00 delante si el bit alto es 1.
pub(crate) fn entero(salida: &mut Vec<u8>, etiqueta: u8, valor: u32) {
    let mut octetos = [0u8; 5];
    octetos[1..].copy_from_slice(&valor.to_be_bytes());
    let mut i = 0;
    while i < 4 && octetos[i] == 0 && octetos[i + 1] & 0x80 == 0 {
        i += 1;
    }
    tlv(salida, etiqueta, &octetos[i..]);
}

pub(crate) fn booleano(salida: &mut Vec<u8>, etiqueta: u8, valor: bool) {
    tlv(salida, etiqueta, &[if valor { 0xFF } else { 0 }]);
}

/// FLOAT32 de MMS: ancho de exponente 8 e IEEE 754 big-endian.
pub(crate) fn flotante(salida: &mut Vec<u8>, valor: f32) {
    let b = valor.to_be_bytes();
    tlv(salida, 0x87, &[0x08, b[0], b[1], b[2], b[3]]);
}
