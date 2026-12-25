mod cid;
mod codificacion;
mod publicador;

use crate::*;
use modelo::*;

/// 6 buses y 11 ramas, con valores distintos en cada posición.
pub(super) fn caso() -> Caso {
    let pares = [
        (1, 2), (1, 4), (1, 5), (2, 3), (2, 4), (2, 5), (2, 6), (3, 5), (3, 6), (4, 5), (5, 6),
    ];
    Caso {
        nombre: "Prueba <6 & \"buses\">".into(),
        base_mva: 100.0,
        base_kv: 230.0,
        buses: (1..=6)
            .map(|id| Bus {
                id,
                tipo: TipoBus::PQ,
                pd_mw: 0.0,
                qd_mvar: 0.0,
                gs_mw: 0.0,
                bs_mvar: 0.0,
                v_ini_pu: 1.0,
                ang_ini_deg: 0.0,
                vmin_pu: 0.95,
                vmax_pu: 1.05,
            })
            .collect(),
        generadores: vec![],
        ramas: pares
            .iter()
            .map(|&(desde, hasta)| Rama {
                desde,
                hasta,
                r_pu: 0.1,
                x_pu: 0.2,
                b_pu: 0.0,
                limite_mva: 0.0,
                tap: 0.0,
                desfase_deg: 0.0,
                en_servicio: true,
            })
            .collect(),
        hvdc: None,
    }
}

pub(super) fn solucion() -> Solucion {
    let c = caso();
    Solucion {
        iteraciones: 1,
        desajuste_pu: 0.0,
        historial: vec![],
        buses: c
            .buses
            .iter()
            .map(|b| {
                let k = f64::from(b.id);
                ResBus {
                    id: b.id,
                    tipo: b.tipo,
                    tipo_efectivo: b.tipo,
                    v_pu: 1.0 + k / 100.0,
                    ang_deg: -k,
                    pg_mw: 9999.0,
                    qg_mvar: 9999.0,
                    pd_mw: 9999.0,
                    qd_mvar: 9999.0,
                    p_mw: 10.0 * k,
                    q_mvar: -10.0 * k - 0.5,
                }
            })
            .collect(),
        ramas: c
            .ramas
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let k = i as f64 * 4.0;
                ResRama {
                    desde: r.desde,
                    hasta: r.hasta,
                    p_desde_mw: k + 0.25,
                    q_desde_mvar: k + 1.25,
                    p_hasta_mw: k + 2.25,
                    q_hasta_mvar: k + 3.25,
                    perdidas_mw: 9999.0,
                    carga_pct: 9999.0,
                }
            })
            .collect(),
        perdidas_mw: 0.0,
        perdidas_mvar: 0.0,
        avisos: vec![],
        hvdc: None,
    }
}

/// Valores esperados según docs/contratos.md.
pub(super) fn esperados() -> [Vec<f32>; 2] {
    let s = solucion();
    let buses = s
        .buses
        .iter()
        .flat_map(|b| [b.v_pu * 230.0 / 3f64.sqrt(), b.ang_deg, b.p_mw, b.q_mvar])
        .map(|v| v as f32)
        .collect();
    let ramas = (0..44).map(|i| i as f32 + 0.25).collect();
    [buses, ramas]
}

pub(super) fn caso_hvdc() -> Caso {
    let hvdc = Hvdc {
        desde: 1,
        hasta: 6,
        en_servicio: true,
        nominal_mva: 100.0,
        p_mw: 9999.0,
        q_desde_mvar: 9999.0,
        q_hasta_mvar: 9999.0,
        perd_a: 0.0,
        perd_b: 0.0,
        perd_c: 0.0,
        r_pu: 0.0,
    };
    Caso { hvdc: Some(hvdc), ..caso() }
}

/// Lo que se publica del enlace es `HVDC`; el resto de campos lleva 9999.
pub(super) fn solucion_hvdc() -> Solucion {
    let [p_desde_mw, q_desde_mvar, p_hasta_mw, q_hasta_mvar] = HVDC.map(f64::from);
    let hvdc = ResHvdc {
        desde: 1,
        hasta: 6,
        en_servicio: true,
        p_desde_mw,
        q_desde_mvar,
        p_hasta_mw,
        q_hasta_mvar,
        perdidas_desde_mw: 9999.0,
        perdidas_linea_mw: 9999.0,
        perdidas_hasta_mw: 9999.0,
        perdidas_mw: 9999.0,
        carga_pct: 9999.0,
    };
    Solucion { hvdc: Some(hvdc), ..solucion() }
}

pub(super) const HVDC: [f32; 4] = [46.5, -3.25, -44.75, -61.5];

/// Mensaje decodificado sin usar el codificador del crate.
#[derive(Debug)]
pub(super) struct Decodificado {
    pub destino: [u8; 6],
    pub origen: [u8; 6],
    pub tci: Option<u16>,
    pub appid: u16,
    pub gocb_ref: String,
    pub ttl: u64,
    pub dat_set: String,
    pub go_id: String,
    pub t: Vec<u8>,
    pub st: u64,
    pub sq: u64,
    pub conf_rev: u64,
    pub valores: Vec<f32>,
}

fn leer_tlv<'a>(b: &mut &'a [u8]) -> (u8, &'a [u8]) {
    let etiqueta = b[0];
    let (n, inicio) = match b[1] {
        n @ 0..=0x7F => (n as usize, 2),
        0x81 => {
            assert!(b[2] >= 0x80, "longitud no mínima");
            (b[2] as usize, 3)
        }
        0x82 => {
            assert!(b[2] > 0, "longitud no mínima");
            (b[2] as usize * 256 + b[3] as usize, 4)
        }
        x => panic!("forma de longitud inesperada: {x:02X}"),
    };
    let contenido = &b[inicio..inicio + n];
    *b = &b[inicio + n..];
    (etiqueta, contenido)
}

pub(super) fn decodificar(trama: &[u8]) -> Decodificado {
    let u16_en = |i: usize| u16::from_be_bytes([trama[i], trama[i + 1]]);
    let (tci, i) = if u16_en(12) == 0x8100 { (Some(u16_en(14)), 16) } else { (None, 12) };
    assert_eq!(u16_en(i), 0x88B8);
    assert_eq!(u16_en(i + 4) as usize, trama.len() - i - 2, "Length");
    assert_eq!(trama[i + 6..i + 10], [0; 4], "Reserved");
    let mut resto = &trama[i + 10..];
    let (etiqueta, mut p) = leer_tlv(&mut resto);
    assert_eq!(etiqueta, 0x61);
    assert!(resto.is_empty(), "sobran octetos tras el PDU");

    let mut campo = |esperada: u8| {
        let (e, c) = leer_tlv(&mut p);
        assert_eq!(e, esperada);
        c
    };
    let entero = |c: &[u8]| {
        assert!(c[0] < 0x80, "entero negativo");
        assert!(c.len() == 1 || c[0] != 0 || c[1] >= 0x80, "entero no mínimo");
        c.iter().fold(0u64, |a, &b| a << 8 | u64::from(b))
    };
    let cadena = |c: &[u8]| String::from_utf8(c.to_vec()).unwrap();

    let gocb_ref = cadena(campo(0x80));
    let ttl = entero(campo(0x81));
    let dat_set = cadena(campo(0x82));
    let go_id = cadena(campo(0x83));
    let t = campo(0x84).to_vec();
    let st = entero(campo(0x85));
    let sq = entero(campo(0x86));
    assert_eq!(campo(0x87), [0], "simulation");
    let conf_rev = entero(campo(0x88));
    assert_eq!(campo(0x89), [0], "ndsCom");
    let n = entero(campo(0x8A));
    let mut datos = campo(0xAB);
    assert!(p.is_empty(), "sobran campos en el PDU");
    let mut valores = vec![];
    while !datos.is_empty() {
        let (e, c) = leer_tlv(&mut datos);
        assert_eq!((e, c.len(), c[0]), (0x87, 5, 8), "FLOAT32");
        valores.push(f32::from_be_bytes([c[1], c[2], c[3], c[4]]));
    }
    assert_eq!(n as usize, valores.len(), "numDatSetEntries");
    Decodificado {
        destino: trama[..6].try_into().unwrap(),
        origen: trama[6..12].try_into().unwrap(),
        tci,
        appid: u16_en(i + 2),
        gocb_ref,
        ttl,
        dat_set,
        go_id,
        t,
        st,
        sq,
        conf_rev,
        valores,
    }
}
