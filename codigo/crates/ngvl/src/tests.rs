use super::*;
use modelo::{Bus, Hvdc, Rama, ResBus, ResHvdc, ResRama, TipoBus};
use std::net::UdpSocket;
use std::time::Duration;

const RAMAS: [(u32, u32); 11] =
    [(1, 2), (1, 4), (1, 5), (2, 3), (2, 4), (2, 5), (2, 6), (3, 5), (3, 6), (4, 5), (5, 6)];

fn caso(buses: u32, ramas: &[(u32, u32)]) -> Caso {
    Caso {
        nombre: "prueba".into(),
        base_mva: 100.0,
        base_kv: 230.0,
        buses: (1..=buses)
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
        ramas: ramas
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

/// Cada valor publicado es distinto: buses 1000 + 4i + j, ramas 2000 + 4k + j.
/// Los campos que no se publican llevan -1.
fn solucion(c: &Caso) -> Solucion {
    Solucion {
        iteraciones: 1,
        desajuste_pu: 0.0,
        historial: vec![],
        buses: (0u32..)
            .zip(&c.buses)
            .map(|(i, b)| {
                let v = f64::from(1000 + 4 * i);
                ResBus {
                    id: b.id,
                    tipo: b.tipo,
                    tipo_efectivo: b.tipo,
                    v_pu: v,
                    ang_deg: v + 1.0,
                    pg_mw: -1.0,
                    qg_mvar: -1.0,
                    pd_mw: -1.0,
                    qd_mvar: -1.0,
                    p_mw: v + 2.0,
                    q_mvar: v + 3.0,
                }
            })
            .collect(),
        ramas: (0u32..)
            .zip(&c.ramas)
            .map(|(k, r)| {
                let v = f64::from(2000 + 4 * k);
                ResRama {
                    desde: r.desde,
                    hasta: r.hasta,
                    p_desde_mw: v,
                    q_desde_mvar: v + 1.0,
                    p_hasta_mw: v + 2.0,
                    q_hasta_mvar: v + 3.0,
                    perdidas_mw: -1.0,
                    carga_pct: -1.0,
                }
            })
            .collect(),
        perdidas_mw: 0.0,
        perdidas_mvar: 0.0,
        avisos: vec![],
        hvdc: None,
    }
}

fn caso_hvdc() -> Caso {
    let hvdc = Hvdc {
        desde: 1,
        hasta: 6,
        en_servicio: true,
        nominal_mva: 100.0,
        p_mw: -1.0,
        q_desde_mvar: -1.0,
        q_hasta_mvar: -1.0,
        perd_a: 0.0,
        perd_b: 0.0,
        perd_c: 0.0,
        r_pu: 0.0,
    };
    Caso { hvdc: Some(hvdc), ..caso(6, &RAMAS) }
}

/// Los valores publicados del enlace son 3000 a 3004.
fn solucion_hvdc() -> Solucion {
    let hvdc = ResHvdc {
        desde: 1,
        hasta: 6,
        en_servicio: true,
        p_desde_mw: 3000.0,
        q_desde_mvar: 3001.0,
        p_hasta_mw: 3002.0,
        q_hasta_mvar: 3003.0,
        perdidas_desde_mw: -1.0,
        perdidas_linea_mw: -1.0,
        perdidas_hasta_mw: -1.0,
        perdidas_mw: 3004.0,
        carga_pct: -1.0,
    };
    Solucion { hvdc: Some(hvdc), ..solucion(&caso(6, &RAMAS)) }
}

fn listas_con_hvdc() -> (Caso, Listas) {
    let c = caso_hvdc();
    let mut l = Listas::nuevas(ConfigNgvl::default(), &c).unwrap();
    l.nueva_solucion(&solucion_hvdc()).unwrap();
    (c, l)
}

fn listas_con_solucion() -> (Caso, Listas) {
    let c = caso(6, &RAMAS);
    let mut l = Listas::nuevas(ConfigNgvl::default(), &c).unwrap();
    l.nueva_solucion(&solucion(&c)).unwrap();
    (c, l)
}

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn f32_en(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn u32_en(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

/// (nombre, tipo) de las declaraciones de un .gvl.
fn declaradas(gvl: &str) -> Vec<(String, String)> {
    let cuerpo = gvl.split("VAR_GLOBAL\n").nth(1).unwrap().split("END_VAR").next().unwrap();
    cuerpo
        .lines()
        .map(|l| {
            let (decl, comentario) = l.split_once(';').unwrap();
            assert!(comentario.trim().starts_with("(* ") && comentario.ends_with(" *)"), "{l}");
            let (n, t) = decl.split_once(':').unwrap();
            (n.trim().to_string(), t.trim().to_string())
        })
        .collect()
}

#[test]
fn vector_derivado() {
    let t = codificar(1, 0, &[Valor::Real(1.0)]);
    assert_eq!(t, [hex("002D5333 00000000 0100 0000 0100 1800 0000 00 00 0000803F")]);
}

/// Un PLC rechazó este telegrama: solo sirve para comprobar el decodificador.
#[test]
fn vector_publicado_solo_decodificador() {
    let t = decodificar(&hex("002d5333 00000000 0100 5f00 0400 1800 3000 00 00 01646464")).unwrap();
    let esperado = Telegrama {
        id_lista: 1,
        subindice: 0x5f,
        variables: 4,
        contador: 0x30,
        flags: 0,
        checksum: 0,
        datos: vec![1, 0x64, 0x64, 0x64],
    };
    assert_eq!(t, esperado);
}

#[test]
fn tamanos_y_desplazamientos() {
    let (_, mut l) = listas_con_solucion();
    let t = l.ciclo();
    assert_eq!(t.iter().map(Vec::len).collect::<Vec<_>>(), [122, 202]);
    for (b, id, reales, base) in [(&t[0], 1u16, 24usize, 1000.0f32), (&t[1], 2, 44, 2000.0)] {
        assert_eq!(b[..8], [0x00, 0x2D, 0x53, 0x33, 0, 0, 0, 0]);
        assert_eq!(b[8..10], id.to_le_bytes());
        assert_eq!(b[10..12], [0, 0]);
        assert_eq!(b[12..14], (reales as u16 + 3).to_le_bytes());
        assert_eq!(b[14..16], (b.len() as u16).to_le_bytes());
        assert_eq!(b[18..20], [0, 0]);
        assert_eq!(u32_en(b, 20), 1, "SEC");
        for i in 0..reales {
            assert_eq!(f32_en(b, 24 + 4 * i), base + i as f32, "lista {id}, valor {i}");
        }
        assert_eq!(b[24 + 4 * reales..], [1, 1], "LATIDO y VALIDO");
    }
    let e = l.estado();
    let resumen: Vec<_> = e.iter().map(|e| (e.nombre.as_str(), e.id, e.contador, e.bytes, e.variables)).collect();
    assert_eq!(resumen, [("BUSES", 1, 1, 122, 27), ("RAMAS", 2, 1, 202, 47)]);
}

#[test]
fn sin_solucion_no_hay_telegramas() {
    let mut l = Listas::nuevas(ConfigNgvl::default(), &caso(6, &RAMAS)).unwrap();
    assert!(l.ciclo().is_empty());
    let e = l.estado();
    assert_eq!((e[0].contador, e[0].bytes, e[1].contador, e[1].bytes), (0, 122, 0, 202));
}

#[test]
fn latido_contador_y_secuencia() {
    let (c, mut l) = listas_con_solucion();
    for n in 1..=5u16 {
        for t in l.ciclo() {
            let t = decodificar(&t).unwrap();
            let k = t.datos.len();
            assert_eq!(t.contador, n);
            assert_eq!(t.datos[k - 2..], [(n % 2) as u8, 1]);
            assert_eq!(u32_en(&t.datos, 0), 1);
        }
    }
    l.nueva_solucion(&solucion(&c)).unwrap();
    for t in l.ciclo() {
        let t = decodificar(&t).unwrap();
        assert_eq!((t.contador, u32_en(&t.datos, 0)), (6, 2));
    }
}

#[test]
fn desbordamiento() {
    let (c, mut l) = listas_con_solucion();
    l.listas[0].contador = u16::MAX - 1;
    l.listas[1].contador = 7;
    let mut contadores = || -> Vec<u16> { l.ciclo().iter().map(|t| decodificar(t).unwrap().contador).collect() };
    assert_eq!(contadores(), [u16::MAX, 8]);
    assert_eq!(contadores(), [0, 9]);
    assert_eq!(contadores(), [1, 10]);

    l.sec = u32::MAX;
    l.nueva_solucion(&solucion(&c)).unwrap();
    let t = l.ciclo();
    assert_eq!(u32_en(&t[0], 20), 0);
    assert_eq!(t[0].last(), Some(&1), "VALIDO no depende de SEC");
}

#[test]
fn fragmentacion() {
    let ramas: Vec<_> = (1..40).map(|i| (i, i + 1)).collect();
    let c = caso(40, &ramas);
    let mut l = Listas::nuevas(ConfigNgvl::default(), &c).unwrap();
    l.nueva_solucion(&solucion(&c)).unwrap();
    let t: Vec<_> = l.ciclo().iter().map(|t| decodificar(t).unwrap()).collect();
    // 4 + 160 * 4 + 2 = 646 bytes y 4 + 156 * 4 + 2 = 630 bytes.
    let forma: Vec<_> = t.iter().map(|t| (t.id_lista, t.subindice, t.variables, t.contador, t.datos.len())).collect();
    assert_eq!(
        forma,
        [
            (1, 0, 64, 1, 256),
            (1, 1, 64, 1, 256),
            (1, 2, 35, 1, 134),
            (2, 0, 64, 1, 256),
            (2, 1, 64, 1, 256),
            (2, 2, 31, 1, 118),
        ]
    );
    let buses: Vec<u8> = t[..3].iter().flat_map(|t| t.datos.clone()).collect();
    for i in 0..160 {
        assert_eq!(f32_en(&buses, 4 + 4 * i), 1000.0 + i as f32);
    }
    assert_eq!(l.estado()[0].bytes, 646 + 3 * 20);
}

#[test]
fn fragmentacion_no_parte_variables() {
    let mut v = vec![Valor::Bool(true); 254];
    v.push(Valor::Real(1.0));
    let t: Vec<_> = codificar(1, 9, &v).iter().map(|t| decodificar(t).unwrap()).collect();
    assert_eq!((t.len(), t[0].datos.len(), t[0].variables), (2, 254, 254));
    assert_eq!((t[1].subindice, t[1].contador, t[1].variables), (1, 9, 1));
    assert_eq!(t[1].datos, 1.0f32.to_le_bytes());
}

#[test]
fn gvl_igual_que_telegrama() {
    let (c, mut l) = listas_con_solucion();
    let archivos = generar_gvl(&ConfigNgvl::default(), &c).unwrap();
    assert_eq!([archivos[0].0.as_str(), &archivos[1].0], ["ngvl_buses.gvl", "ngvl_ramas.gvl"]);

    let mut buses = vec!["BUSES_SEC".to_string()];
    buses.extend((1..=6).flat_map(|b| ["V", "ANG", "P", "Q"].map(|s| format!("B{b}_{s}"))));
    buses.extend(["BUSES_LATIDO", "BUSES_VALIDO"].map(String::from));
    let mut ramas = vec!["RAMAS_SEC".to_string()];
    ramas.extend(RAMAS.iter().flat_map(|(d, h)| ["PD", "QD", "PH", "QH"].map(|s| format!("L{d}_{h}_{s}"))));
    ramas.extend(["RAMAS_LATIDO", "RAMAS_VALIDO"].map(String::from));

    // Se recorre el telegrama con los tipos leídos del .gvl.
    for (((_, gvl), nombres), t) in archivos.iter().zip([buses, ramas]).zip(l.ciclo()) {
        let decl = declaradas(gvl);
        assert_eq!(decl.iter().map(|d| d.0.clone()).collect::<Vec<_>>(), nombres);
        let t = decodificar(&t).unwrap();
        assert_eq!(usize::from(t.variables), decl.len());
        let valor = |nombre: &str| {
            let mut i = 0;
            for (n, tipo) in &decl {
                if n == nombre {
                    assert_eq!(tipo, "REAL");
                    return f32_en(&t.datos, i);
                }
                i += if tipo == "BOOL" { 1 } else { 4 };
            }
            panic!("falta {nombre}")
        };
        if t.id_lista == 1 {
            assert_eq!([valor("B1_V"), valor("B1_ANG"), valor("B6_P"), valor("B6_Q")], [1000.0, 1001.0, 1022.0, 1023.0]);
        } else {
            assert_eq!([valor("L1_2_PD"), valor("L1_4_QD"), valor("L5_6_PH"), valor("L5_6_QH")], [2000.0, 2005.0, 2042.0, 2043.0]);
        }
        let bytes: usize = decl.iter().map(|d| if d.1 == "BOOL" { 1 } else { 4 }).sum();
        assert_eq!(bytes, t.datos.len());
    }
}

#[test]
fn lineas_paralelas_con_nombres_unicos() {
    let c = caso(3, &[(1, 2), (1, 2), (2, 1), (1, 2), (2, 3)]);
    let gvl = &generar_gvl(&ConfigNgvl::default(), &c).unwrap()[1].1;
    let nombres: Vec<_> = declaradas(gvl).into_iter().map(|d| d.0).collect();
    let pd: Vec<_> = nombres.iter().filter(|n| n.ends_with("_PD")).collect();
    assert_eq!(pd, ["L1_2_PD", "L1_2_C2_PD", "L2_1_PD", "L1_2_C3_PD", "L2_3_PD"]);
    assert_eq!(nombres.iter().collect::<HashSet<_>>().len(), nombres.len());
}

/// Comprobador mínimo: etiquetas equilibradas, una sola raíz y atributos entre comillas.
/// Devuelve los textos de los elementos por nombre.
fn comprobar_xml(mut s: &str) -> HashMap<String, String> {
    let (mut pila, mut textos, mut raices) = (Vec::<String>::new(), HashMap::new(), 0);
    let mut texto = String::new();
    while let Some(i) = s.find('<') {
        assert!(!s[..i].contains(['>', '&']), "texto sin escapar");
        texto += &s[..i];
        s = &s[i..];
        if let Some(r) = s.strip_prefix("<![CDATA[") {
            assert!(!pila.is_empty());
            let fin = r.find("]]>").unwrap();
            texto += &r[..fin];
            s = &r[fin + 3..];
            continue;
        }
        let fin = s.find('>').unwrap();
        let etiqueta = &s[1..fin];
        s = &s[fin + 1..];
        if let Some(n) = etiqueta.strip_prefix('/') {
            assert_eq!(pila.pop().as_deref(), Some(n));
            textos.insert(n.to_string(), texto.trim().to_string());
        } else {
            assert!(!etiqueta.contains(['<', '&']));
            let (cuerpo, vacia) = etiqueta.strip_suffix('/').map_or((etiqueta, false), |c| (c, true));
            let (nombre, atributos) = cuerpo.split_once(' ').unwrap_or((cuerpo, ""));
            assert!(nombre.chars().all(|c| c.is_ascii_alphanumeric()), "{nombre}");
            let partes: Vec<_> = atributos.trim().split('"').collect();
            assert_eq!(partes.len() % 2, 1, "comillas sin cerrar");
            assert!(partes.iter().step_by(2).all(|p| p.is_empty() || p.ends_with('=')));
            if pila.is_empty() {
                raices += 1;
            }
            if !vacia {
                pila.push(nombre.to_string());
            }
        }
        texto.clear();
    }
    assert!(pila.is_empty() && raices == 1 && s.trim().is_empty());
    textos
}

#[test]
fn gvl_bien_formado_y_configurado() {
    let cfg = ConfigNgvl { destino: "192.168.1.255".into(), puerto: 1300, id_buses: 7, id_ramas: 8, id_hvdc: 9, intervalo_ms: 500 };
    let archivos = generar_gvl(&cfg, &caso_hvdc()).unwrap();
    assert_eq!(archivos.len(), 3);
    for ((_, gvl), id) in archivos.iter().zip(["7", "8", "9"]) {
        let x = comprobar_xml(gvl);
        assert!(x["Declarations"].starts_with("VAR_GLOBAL") && x["Declarations"].ends_with("END_VAR"));
        for (campo, valor) in [
            ("ListIdentifier", id),
            ("Pack", "True"),
            ("Checksum", "False"),
            ("Acknowledge", "False"),
            ("CyclicTransmission", "True"),
            ("TransmissionOnChange", "False"),
            ("TransmissionOnEvent", "False"),
            ("Interval", "T#500ms"),
            ("MinGap", "T#20ms"),
            ("EventVariable", ""),
        ] {
            assert_eq!(x[campo], valor, "{campo}");
        }
        assert!(gvl.contains(r#"<NetvarSettings Protocol="UDP">"#));
        assert!(gvl.contains(r#"<ProtocolSetting Name="Broadcast Adr." Value="192.168.1.255" />"#));
        assert!(gvl.contains(r#"<ProtocolSetting Name="Port" Value="1300" />"#));
        assert!(gvl.is_ascii());
    }
}

#[test]
fn min_gap_no_supera_el_intervalo() {
    for (intervalo_ms, esperado) in [(10, "T#10ms"), (20, "T#20ms"), (21, "T#20ms")] {
        let cfg = ConfigNgvl { intervalo_ms, ..Default::default() };
        assert_eq!(comprobar_xml(&generar_gvl(&cfg, &caso(6, &RAMAS)).unwrap()[0].1)["MinGap"], esperado);
    }
}

#[test]
fn ida_y_vuelta_udp() {
    let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    rx.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (_, mut l) = listas_con_solucion();
    let mut buf = [0u8; 2048];
    for enviado in l.ciclo() {
        assert_eq!(tx.send_to(&enviado, rx.local_addr().unwrap()).unwrap(), enviado.len());
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(buf[..n], enviado[..]);
        let t = decodificar(&buf[..n]).unwrap();
        assert_eq!(t.datos, enviado[20..]);
    }
}

#[test]
fn entradas_corruptas() {
    let (_, mut l) = listas_con_solucion();
    let bueno = l.ciclo().remove(0);
    for n in 0..bueno.len() {
        assert!(decodificar(&bueno[..n]).is_err(), "truncado a {n}");
    }
    let mut largo = bueno.clone();
    largo.push(0);
    assert!(decodificar(&largo).is_err());
    for i in 0..4 {
        let mut m = bueno.clone();
        m[i] ^= 0xFF;
        assert!(decodificar(&m).is_err(), "identidad, byte {i}");
    }
    // Ruido determinista, con y sin identidad correcta: no debe haber pánico.
    let mut x = 0x2545_F491u32;
    let mut azar = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    for k in 0..20_000 {
        let n = azar() as usize % 300;
        let mut b: Vec<u8> = (0..n).map(|_| azar() as u8).collect();
        if k % 2 == 0 && n >= 4 {
            b[..4].copy_from_slice(&IDENTIDAD);
        }
        if let Ok(t) = decodificar(&b) {
            assert_eq!(t.datos.len() + CABECERA, b.len());
        }
    }
}

#[test]
fn configuracion_no_valida() {
    let c = caso(6, &RAMAS);
    let base = ConfigNgvl::default;
    let malas = [
        ConfigNgvl { destino: "".into(), ..base() },
        ConfigNgvl { destino: "rtac.local".into(), ..base() },
        ConfigNgvl { destino: "256.1.1.1".into(), ..base() },
        ConfigNgvl { destino: "::1".into(), ..base() },
        ConfigNgvl { destino: "0.0.0.0".into(), ..base() },
        ConfigNgvl { puerto: 0, ..base() },
        ConfigNgvl { id_buses: 0, ..base() },
        ConfigNgvl { id_ramas: 0, ..base() },
        ConfigNgvl { id_ramas: 1, ..base() },
        ConfigNgvl { id_hvdc: 0, ..base() },
        ConfigNgvl { id_hvdc: 1, ..base() },
        ConfigNgvl { id_hvdc: 2, ..base() },
        ConfigNgvl { intervalo_ms: 9, ..base() },
        ConfigNgvl { intervalo_ms: u64::MAX, ..base() },
    ];
    for m in malas {
        assert!(generar_gvl(&m, &c).is_err(), "{m:?}");
        assert!(Listas::nuevas(m.clone(), &c).is_err(), "{m:?}");
    }
    let mut repetido = c;
    repetido.buses[1].id = 1;
    assert!(Listas::nuevas(base(), &repetido).is_err());
}

#[test]
fn soluciones_rechazadas_conservan_la_anterior() {
    let (c, mut l) = listas_con_solucion();
    let cambios: [fn(&mut Solucion); 9] = [
        |s| s.buses[0].v_pu = f64::NAN,
        |s| s.buses[5].q_mvar = f64::INFINITY,
        |s| s.ramas[10].q_hasta_mvar = f64::NEG_INFINITY,
        |s| s.ramas[0].p_desde_mw = 1e300, // finito en f64, no en REAL
        |s| s.buses.truncate(5),
        |s| s.ramas.truncate(10),
        |s| s.buses.swap(0, 1),
        |s| s.ramas.swap(0, 1),
        |s| s.ramas[3].hasta = 9,
    ];
    for cambio in cambios {
        let mut s = solucion(&c);
        s.buses[0].ang_deg = 77.0;
        cambio(&mut s);
        assert!(l.nueva_solucion(&s).is_err());
    }
    let t = l.ciclo();
    assert_eq!((u32_en(&t[0], 20), f32_en(&t[0], 28)), (1, 1001.0));
    assert_eq!(u32_en(&t[1], 20), 1);
}

#[test]
fn lua_contiene_las_variables_en_el_orden_del_gvl() {
    let c = caso(100, &[(1, 2), (1, 2)]);
    comprobar_lua(&c);
    comprobar_lua(&Caso { hvdc: caso_hvdc().hvdc, ..c });
}

fn comprobar_lua(caso: &Caso) {
    let cfg = ConfigNgvl { puerto: 1300, ..Default::default() };
    let lua = generar_lua(&cfg, caso).unwrap();
    assert!(lua.contains("local PUERTO = 1300") && !lua.contains("@PUERTO@") && !lua.contains("@LISTAS@"));
    assert!(lua.is_ascii());
    // 64 variables de 4 bytes por paquete.
    assert!(lua.contains("inicio = { 1, 65, 129, 193, 257, 321, 385 }"));
    let del_lua: Vec<(String, String)> = lua
        .lines()
        .filter_map(|l| l.strip_prefix("    { \""))
        .map(|l| {
            let mut p = l.split("\", \"");
            (p.next().unwrap().to_string(), p.next().unwrap().to_string())
        })
        .collect();
    let mut del_gvl = Vec::new();
    for (_, g) in generar_gvl(&cfg, caso).unwrap() {
        for l in g.lines().filter_map(|l| l.strip_prefix('\t')) {
            let (n, r) = l.split_once(": ").unwrap();
            del_gvl.push((n.to_string(), r.split_once(';').unwrap().0.to_string()));
        }
    }
    assert!(!del_gvl.is_empty());
    assert_eq!(del_lua, del_gvl);
    assert_eq!(lua.contains("  [3] = { nombre = \"HVDC\", inicio = { 1 }, variables = {\n"), caso.hvdc.is_some());
    assert_eq!(del_lua.iter().any(|(n, _)| n == "HVDC_PERD"), caso.hvdc.is_some());
}

/// FNV-1a de 64 bits: huella estable de la salida.
fn huella<'a>(trozos: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    trozos
        .into_iter()
        .flatten()
        .fold(0xCBF2_9CE4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3))
}

/// Huellas tomadas con la versión anterior al HVDC. Si cambian a propósito, hay que rehacerlas.
#[test]
fn sin_hvdc_nada_cambia() {
    let (c, mut l) = listas_con_solucion();
    let cfg = ConfigNgvl::default();
    let telegramas = [l.ciclo(), l.ciclo()].concat();
    assert_eq!(telegramas.len(), 4);
    let gvl = generar_gvl(&cfg, &c).unwrap();
    assert_eq!((gvl.len(), l.estado().len()), (2, 2));
    let huellas = [
        huella(telegramas.iter().map(Vec::as_slice)),
        huella(gvl.iter().flat_map(|(n, g)| [n.as_bytes(), g.as_bytes()])),
        huella([generar_lua(&cfg, &c).unwrap().as_bytes()]),
    ];
    assert_eq!(huellas, [11303621838062501737, 10359410141315996464, 9657357332684045862]);
}

#[test]
fn hvdc_tercera_lista() {
    let (c, mut l) = listas_con_hvdc();
    let telegramas = l.ciclo();
    assert_eq!(telegramas.iter().map(Vec::len).collect::<Vec<_>>(), [122, 202, 46]);
    // Buses y ramas no dependen del enlace.
    assert_eq!(telegramas[..2], listas_con_solucion().1.ciclo());
    let t = decodificar(&telegramas[2]).unwrap();
    assert_eq!((t.id_lista, t.subindice, t.variables, t.contador), (3, 0, 8, 1));

    // Se recorre el telegrama con los tipos leídos del .gvl.
    let archivos = generar_gvl(&ConfigNgvl::default(), &c).unwrap();
    assert_eq!((archivos.len(), archivos[2].0.as_str()), (3, "ngvl_hvdc.gvl"));
    let mut i = 0;
    let leidas: Vec<(String, f32)> = declaradas(&archivos[2].1)
        .into_iter()
        .map(|(nombre, tipo)| {
            let (v, tam) = match tipo.as_str() {
                "UDINT" => (u32_en(&t.datos, i) as f32, 4),
                "REAL" => (f32_en(&t.datos, i), 4),
                _ => (f32::from(t.datos[i]), 1),
            };
            i += tam;
            (nombre, v)
        })
        .collect();
    assert_eq!(i, t.datos.len());
    let esperadas = [
        ("SEC", 1.0),
        ("PD", 3000.0),
        ("QD", 3001.0),
        ("PH", 3002.0),
        ("QH", 3003.0),
        ("PERD", 3004.0),
        ("LATIDO", 1.0),
        ("VALIDO", 1.0),
    ];
    assert_eq!(leidas, esperadas.map(|(n, v)| (format!("HVDC_{n}"), v)));

    let e = &l.estado()[2];
    assert_eq!((e.nombre.as_str(), e.id, e.contador, e.bytes, e.variables), ("HVDC", 3, 1, 46, 8));
    let t = decodificar(&l.ciclo()[2]).unwrap();
    assert_eq!((t.contador, &t.datos[24..]), (2, &[0, 1][..]));

    // Para comprobarlo con tshark: .pcap y .lua.
    if let Some(ruta) = std::env::var_os("FLUJO6_NGVL_PRUEBA") {
        let ruta = std::path::PathBuf::from(ruta);
        let extremo = |n, puerto| captura::Extremo { mac: [2, 0, 0, 0, 0, n], ip: Ipv4Addr::new(192, 0, 2, n), puerto };
        // Cabecera de .pcap: little-endian, microsegundos, Ethernet.
        let mut f = hex("D4C3B2A1 0200 0400 00000000 00000000 FFFF0000 01000000");
        for d in &telegramas {
            let t = captura::trama_udp(&extremo(6, 50000), &extremo(1, 1202), 1, d).unwrap();
            for campo in [1000, 0, t.len() as u32, t.len() as u32] {
                f.extend(campo.to_le_bytes());
            }
            f.extend(t);
        }
        std::fs::write(ruta.with_extension("pcap"), f).unwrap();
        std::fs::write(ruta.with_extension("lua"), generar_lua(&ConfigNgvl::default(), &c).unwrap()).unwrap();
    }
}

#[test]
fn hvdc_rechazado_conserva_la_solucion_anterior() {
    let (_, mut l) = listas_con_hvdc();
    let cambios: [fn(&mut ResHvdc); 8] = [
        |h| h.p_desde_mw = f64::NAN,
        |h| h.q_desde_mvar = f64::INFINITY,
        |h| h.p_hasta_mw = f64::NEG_INFINITY,
        |h| h.q_hasta_mvar = 1e300,
        |h| h.perdidas_mw = f64::NAN,
        |h| h.desde = 2,
        |h| h.hasta = 5,
        |h| std::mem::swap(&mut h.desde, &mut h.hasta),
    ];
    for cambio in cambios {
        let mut s = solucion_hvdc();
        s.buses[0].ang_deg = 77.0;
        cambio(s.hvdc.as_mut().unwrap());
        assert!(l.nueva_solucion(&s).unwrap_err().contains("HVDC"));
    }
    assert!(l.nueva_solucion(&solucion(&caso(6, &RAMAS))).unwrap_err().contains("HVDC"));
    let t = l.ciclo();
    assert_eq!((u32_en(&t[0], 20), f32_en(&t[0], 28)), (1, 1001.0));
    assert_eq!((u32_en(&t[2], 20), f32_en(&t[2], 24), f32_en(&t[2], 40)), (1, 3000.0, 3004.0));

    // Un enlace que el caso no tiene también se rechaza.
    let mut l = Listas::nuevas(ConfigNgvl::default(), &caso(6, &RAMAS)).unwrap();
    assert!(l.nueva_solucion(&solucion_hvdc()).unwrap_err().contains("HVDC"));
    assert!(l.ciclo().is_empty());
}
