use super::*;
use std::time::UNIX_EPOCH;

/// Comprobación en compilación: ambos viajan dentro de un Mutex compartido entre hilos.
const _: () = {
    const fn es_send<T: Send>() {}
    const fn es_sync<T: Sync>() {}
    es_send::<Publicador>();
    es_send::<npcap::Emisor>();
    es_sync::<std::sync::Mutex<(Publicador, npcap::Emisor)>>();
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn publicador() -> Publicador {
    Publicador::nuevo(ConfigGoose::default(), &caso()).unwrap()
}

fn hora(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}

#[test]
fn contenido_y_orden() {
    for usar_vlan in [true, false] {
        let cfg = ConfigGoose { usar_vlan, vlan_id: 5, ..Default::default() };
        let mut p = Publicador::nuevo(cfg, &caso()).unwrap();
        let tramas = p.nueva_solucion(&solucion(), Instant::now(), hora(1000)).unwrap();
        assert_eq!(tramas.len(), 2);
        let [buses, ramas] = [decodificar(&tramas[0]), decodificar(&tramas[1])];
        assert_eq!((buses.valores.len(), ramas.valores.len()), (24, 44));
        assert_eq!([buses.valores.clone(), ramas.valores.clone()], esperados());
        for m in [&buses, &ramas] {
            assert_eq!(m.tci, usar_vlan.then_some(0x8005));
            assert_eq!(m.origen, [2, 0, 0, 0, 0, 6]);
            assert_eq!((m.st, m.sq, m.conf_rev), (1, 0, 1));
            assert_eq!(m.t, [0, 0, 3, 0xE8, 0, 0, 0, 0x20]);
        }
        assert_eq!(buses.gocb_ref, "FLUJO6LAB/LLN0$GO$gcbBuses");
        assert_eq!(buses.dat_set, "FLUJO6LAB/LLN0$dsBuses");
        assert_eq!(ramas.gocb_ref, "FLUJO6LAB/LLN0$GO$gcbRamas");
        assert_eq!(ramas.dat_set, "FLUJO6LAB/LLN0$dsRamas");
        assert_eq!((buses.appid, ramas.appid), (1, 2));
        assert_eq!((buses.destino[5], ramas.destino[5]), (1, 2));
        println!("vlan={usar_vlan}: buses {} y ramas {} octetos", tramas[0].len(), tramas[1].len());
        let e = p.estado();
        assert_eq!((e[0].bytes, e[1].bytes), (tramas[0].len(), tramas[1].len()));
        assert_eq!((e[0].entradas, e[1].entradas), (24, 44));
        assert_eq!(e[0].mac, "01-0C-CD-01-00-01");
    }
}

#[test]
fn secuencia_de_retransmision_y_ttl() {
    let mut p = publicador();
    let t0 = Instant::now();
    assert!(p.tick(t0).is_empty());
    assert_eq!(p.espera(t0), None);
    let primera = p.nueva_solucion(&solucion(), t0, hora(7)).unwrap();
    assert_eq!(decodificar(&primera[0]).ttl, 100);

    let mut t = t0;
    let previstos = [
        (20, 100), (40, 160), (80, 320), (160, 640), (320, 1280), (640, 2000), (1000, 2000), (1000, 2000),
    ];
    for (i, (intervalo, ttl)) in previstos.into_iter().enumerate() {
        assert_eq!(p.espera(t), Some(ms(intervalo)));
        assert!(p.tick(t + ms(intervalo - 1)).is_empty());
        t += ms(intervalo);
        let tramas = p.tick(t);
        assert_eq!(tramas.len(), 2);
        for (trama, inicial) in tramas.iter().zip(&primera) {
            let (d, d0) = (decodificar(trama), decodificar(inicial));
            assert_eq!((d.st, d.sq, d.ttl), (1, i as u64 + 1, ttl));
            assert_eq!((d.t, d.valores), (d0.t, d0.valores));
        }
        assert!(p.tick(t).is_empty());
    }
}

#[test]
fn tick_tardio_sin_rafaga() {
    let mut p = publicador();
    let t0 = Instant::now();
    p.nueva_solucion(&solucion(), t0, hora(7)).unwrap();
    let tarde = t0 + ms(60_000);
    assert_eq!(p.espera(tarde), Some(Duration::ZERO));
    assert_eq!(decodificar(&p.tick(tarde)[0]).sq, 1);
    assert!(p.tick(tarde).is_empty());
    assert_eq!(p.espera(tarde), Some(ms(40)));
}

#[test]
fn detener_y_republicar() {
    let mut p = publicador();
    let t0 = Instant::now();
    p.nueva_solucion(&solucion(), t0, hora(7)).unwrap();
    p.tick(t0 + ms(20));
    p.detener();
    assert_eq!(p.espera(t0 + ms(20)), None);
    assert!(p.tick(t0 + ms(90_000)).is_empty());
    assert_eq!((p.estado()[0].st_num, p.estado()[0].sq_num), (1, 1));
    let d = decodificar(&p.nueva_solucion(&solucion(), t0 + ms(90_000), hora(97)).unwrap()[1]);
    assert_eq!((d.st, d.sq, d.t[3]), (2, 0, 97));
    assert_eq!(p.espera(t0 + ms(90_000)), Some(ms(20)));
}

#[test]
fn desbordamiento_de_contadores() {
    let mut p = publicador();
    let t0 = Instant::now();
    p.st_num = u32::MAX - 1;
    p.nueva_solucion(&solucion(), t0, hora(7)).unwrap();
    p.sq_num = u32::MAX - 1;
    let leer = |tramas: Vec<Vec<u8>>| {
        let d = decodificar(&tramas[1]);
        (d.st, d.sq)
    };
    let max = u64::from(u32::MAX);
    assert_eq!(leer(p.tick(t0 + ms(1000))), (max, max));
    assert_eq!(leer(p.tick(t0 + ms(3000))), (max, 1));
    assert_eq!(leer(p.nueva_solucion(&solucion(), t0, hora(8)).unwrap()), (1, 0));
}

#[test]
fn solucion_invalida_no_altera_el_estado() {
    let mut p = publicador();
    let t0 = Instant::now();
    p.nueva_solucion(&solucion(), t0, hora(7)).unwrap();
    for malo in [f64::NAN, f64::INFINITY, 1e300] {
        let mut s = solucion();
        s.ramas[10].q_hasta_mvar = malo;
        assert!(p.nueva_solucion(&s, t0, hora(8)).unwrap_err().contains("44"));
        let mut s = solucion();
        s.buses[0].v_pu = malo;
        assert!(p.nueva_solucion(&s, t0, hora(8)).is_err());
    }
    let mut s = solucion();
    s.buses.swap(0, 1);
    assert!(p.nueva_solucion(&s, t0, hora(8)).is_err());
    let mut s = solucion();
    s.ramas.pop();
    assert!(p.nueva_solucion(&s, t0, hora(8)).is_err());
    assert_eq!(p.estado()[0].st_num, 1);
    assert_eq!(p.espera(t0), Some(ms(20)));
}

#[test]
fn configuracion_invalida() {
    type Cambio = fn(&mut ConfigGoose);
    let malas: &[(&str, Cambio)] = &[
        ("mac_origen multicast", |c| c.mac_origen = "03-00-00-00-00-06".into()),
        ("mac_origen nula", |c| c.mac_origen = "00-00-00-00-00-00".into()),
        ("mac corta", |c| c.mac_origen = "02-00-00-00-00".into()),
        ("mac con signo", |c| c.mac_origen = "02-00-00-00-00-+6".into()),
        ("mac no GOOSE", |c| c.mac_buses = "01-0C-CD-04-00-01".into()),
        ("mac fuera de rango", |c| c.mac_ramas = "01-0C-CD-01-02-00".into()),
        ("appid 0", |c| c.appid_buses = 0),
        ("appid 0x4000", |c| c.appid_buses = 0x4000),
        ("appid 0xC000", |c| c.appid_ramas = 0xC000),
        ("appid repetido", |c| c.appid_ramas = 1),
        ("mac HVDC no GOOSE", |c| c.mac_hvdc = "01-0C-CD-04-00-03".into()),
        ("mac HVDC corta", |c| c.mac_hvdc = "01-0C-CD-01-00".into()),
        ("appid HVDC 0", |c| c.appid_hvdc = 0),
        ("appid HVDC 0x4000", |c| c.appid_hvdc = 0x4000),
        ("appid HVDC como buses", |c| c.appid_hvdc = 1),
        ("appid HVDC como ramas", |c| c.appid_hvdc = 2),
        ("vlan", |c| c.vlan_id = 4096),
        ("prioridad", |c| c.vlan_prioridad = 8),
        ("confRev", |c| c.conf_rev = 0),
        ("t_min 0", |c| c.t_min_ms = 0),
        ("t_min > t_max", |c| c.t_min_ms = 1001),
        ("t_max enorme", |c| c.t_max_ms = u64::MAX),
        ("ied vacío", |c| c.ied = String::new()),
        ("ied con cifra inicial", |c| c.ied = "6FLUJO".into()),
        ("ied con símbolo", |c| c.ied = "A<B".into()),
        ("ied con ñ", |c| c.ied = "Señal".into()),
        ("ld vacío", |c| c.ld = String::new()),
        ("ld con $", |c| c.ld = "L$".into()),
        ("nombre largo", |c| c.ied = "A".repeat(62)),
    ];
    for (nombre, cambiar) in malas {
        let mut cfg = ConfigGoose::default();
        cambiar(&mut cfg);
        for c in [caso(), caso_hvdc()] {
            assert!(Publicador::nuevo(cfg.clone(), &c).is_err(), "{nombre}");
            assert!(generar_cid(&cfg, &c).is_err(), "{nombre}");
        }
    }
    let limite = ConfigGoose {
        mac_buses: "01:0c:cd:01:00:00".into(),
        mac_ramas: "01-0C-CD-01-01-FF".into(),
        appid_buses: 0x3FFF,
        appid_ramas: 0xBFFF,
        vlan_id: 4095,
        vlan_prioridad: 7,
        t_min_ms: 1000,
        ied: "A".repeat(61),
        ..Default::default()
    };
    assert!(Publicador::nuevo(limite, &caso()).is_ok());

    let mut c = caso();
    c.base_kv = f64::NAN;
    assert!(Publicador::nuevo(ConfigGoose::default(), &c).is_err());
    let mut c = caso();
    while c.ramas.len() < 60 {
        c.ramas.push(c.ramas[0].clone());
    }
    let Err(e) = Publicador::nuevo(ConfigGoose::default(), &c) else { panic!("no cabe en MTU") };
    assert!(e.contains("gcbRamas") && e.contains("1492"), "{e}");
}

/// Solo comprueba la ruta de error; si Npcap estuviera instalado no hay nada que afirmar.
#[test]
fn sin_npcap_el_error_es_claro() {
    if let Err(e) = npcap::interfaces() {
        println!("{e}");
        assert!(e.contains("Npcap"));
        assert!(npcap::Emisor::abrir("x").is_err_and(|e| e.contains("Npcap")));
    }
}

/// FNV-1a de 64 bits: huella estable de la salida.
fn huella(trozos: &[&[u8]]) -> u64 {
    trozos
        .iter()
        .flat_map(|t| t.iter())
        .fold(0xCBF2_9CE4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3))
}

/// Huellas tomadas con la versión anterior al HVDC. Si cambian a propósito, hay que rehacerlas.
#[test]
fn sin_hvdc_nada_cambia() {
    let mut p = publicador();
    let t0 = Instant::now();
    let mut tramas = p.nueva_solucion(&solucion(), t0, hora(1000)).unwrap();
    tramas.extend(p.tick(t0 + ms(20)));
    assert_eq!(tramas.len(), 4);
    let tramas = huella(&tramas.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let cid = huella(&[generar_cid(&ConfigGoose::default(), &caso()).unwrap().as_bytes()]);
    assert_eq!((tramas, cid, p.estado().len()), (1480108030246358465, 5111433096463973257, 2));
}

#[test]
fn hvdc_tercer_mensaje() {
    let (mut con, mut sin) = (Publicador::nuevo(ConfigGoose::default(), &caso_hvdc()).unwrap(), publicador());
    assert_eq!(con.estado().len(), 3);
    let t0 = Instant::now();
    let tramas = con.nueva_solucion(&solucion_hvdc(), t0, hora(1000)).unwrap();
    assert_eq!(tramas.len(), 3);
    // Buses y ramas no dependen del enlace.
    assert_eq!(tramas[..2], sin.nueva_solucion(&solucion(), t0, hora(1000)).unwrap());
    let d = decodificar(&tramas[2]);
    assert_eq!(d.valores, HVDC);
    assert_eq!(d.gocb_ref, "FLUJO6LAB/LLN0$GO$gcbHvdc");
    assert_eq!((d.dat_set.as_str(), d.go_id.as_str()), ("FLUJO6LAB/LLN0$dsHvdc", "FLUJO6_HVDC"));
    assert_eq!((d.destino, d.appid), ([1, 0x0C, 0xCD, 1, 0, 3], 3));

    assert_eq!(con.espera(t0), Some(ms(20)));
    let repetidas = con.tick(t0 + ms(20));
    assert_eq!(repetidas.len(), 3);
    for t in &repetidas {
        let r = decodificar(t);
        assert_eq!((r.st, r.sq, r.ttl, r.t), (1, 1, 100, d.t.clone()));
    }
    let e = &con.estado()[2];
    assert_eq!((e.nombre.as_str(), e.mac.as_str(), e.appid), ("gcbHvdc", "01-0C-CD-01-00-03", 3));
    assert_eq!((e.st_num, e.sq_num, e.bytes, e.entradas), (1, 1, repetidas[2].len(), 4));
    println!("HVDC: {} octetos", e.bytes);

    let d = con.nueva_solucion(&solucion_hvdc(), t0, hora(1001)).unwrap();
    assert!(d.iter().map(|t| decodificar(t)).all(|d| (d.st, d.sq) == (2, 0)));

    // Para comprobarlo con tshark.
    if let Some(ruta) = std::env::var_os("FLUJO6_PCAP_PRUEBA") {
        let mut f = vec![];
        pcap::cabecera(&mut f).unwrap();
        for t in tramas.iter().chain(&repetidas) {
            pcap::registro(&mut f, hora(1000), t).unwrap();
        }
        std::fs::write(ruta, f).unwrap();
    }
}

#[test]
fn hvdc_invalido_no_altera_el_estado() {
    let t0 = Instant::now();
    let mut p = Publicador::nuevo(ConfigGoose::default(), &caso_hvdc()).unwrap();
    p.nueva_solucion(&solucion_hvdc(), t0, hora(7)).unwrap();
    let cambios: [fn(&mut ResHvdc); 8] = [
        |h| h.p_desde_mw = f64::NAN,
        |h| h.q_desde_mvar = f64::INFINITY,
        |h| h.p_hasta_mw = f64::NEG_INFINITY,
        |h| h.q_hasta_mvar = 1e300,
        |h| h.desde = 2,
        |h| h.hasta = 5,
        |h| std::mem::swap(&mut h.desde, &mut h.hasta),
        |h| h.p_desde_mw = f64::MAX,
    ];
    let mut malas = vec![solucion()];
    malas.extend(cambios.map(|cambio| {
        let mut s = solucion_hvdc();
        s.buses[0].ang_deg = 77.0;
        cambio(s.hvdc.as_mut().unwrap());
        s
    }));
    for s in &malas {
        assert!(p.nueva_solucion(s, t0, hora(8)).unwrap_err().contains("HVDC"));
    }
    assert_eq!(p.espera(t0), Some(ms(20)));
    let tramas = p.tick(t0 + ms(20));
    assert_eq!(decodificar(&tramas[0]).valores, esperados()[0]);
    let d = decodificar(&tramas[2]);
    assert_eq!((d.st, d.sq, d.t[3], d.valores), (1, 1, 7, HVDC.to_vec()));

    // Un enlace que el caso no tiene también se rechaza.
    let mut p = publicador();
    assert!(p.nueva_solucion(&solucion_hvdc(), t0, hora(7)).unwrap_err().contains("HVDC"));
    assert_eq!((p.estado()[0].st_num, p.espera(t0)), (0, None));
}
