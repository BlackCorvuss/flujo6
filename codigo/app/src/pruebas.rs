use crate::config::Config;
use crate::motor::{Cambios, Motor};
use crate::herramientas::Herramientas;
use crate::servidor::{abrir_archivo, escuchar, guardar_en, publicar_en_bucle, Compartido};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

struct Banco {
    puerto: u16,
    udp: UdpSocket,
    dir: std::path::PathBuf,
    c: Arc<Compartido>,
}

fn banco(nombre: &str) -> Banco {
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let dir = std::env::temp_dir().join(format!("flujo6-{}-{nombre}", std::process::id()));
    let mut cfg = Config { carpeta_salidas: dir.clone(), ..Default::default() };
    cfg.ngvl.puerto = udp.local_addr().unwrap().port();
    cfg.ngvl.intervalo_ms = 50;
    let mut motor = Motor::nuevo(&cfg, cfg.caso()).unwrap();
    motor.restablecer();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = l.local_addr().unwrap().port();
    let c = Arc::new(Compartido {
        motor: Mutex::new(motor),
        aviso: Condvar::new(),
        puerto,
        datos: dir.clone(),
        ruta_config: dir.join("flujo6.toml"),
        herramientas: Arc::new(Herramientas::nuevas(dir.clone())),
        duena: OnceLock::new(),
        cerrar: OnceLock::new(),
    });
    std::fs::create_dir_all(&dir).unwrap();
    let (c2, c3) = (c.clone(), c.clone());
    std::thread::spawn(move || publicar_en_bucle(&c2));
    std::thread::spawn(move || escuchar(l, c3));
    Banco { puerto, udp, dir, c }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Banco {
    fn crudo(&self, texto: &str) -> (u16, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", self.puerto)).unwrap();
        s.write_all(texto.as_bytes()).unwrap();
        let mut b = Vec::new();
        s.read_to_end(&mut b).unwrap();
        let i = b.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let codigo = std::str::from_utf8(&b[9..12]).unwrap().parse().unwrap();
        (codigo, b[i + 4..].to_vec())
    }
    fn get(&self, ruta: &str) -> (u16, Vec<u8>) {
        self.crudo(&format!("GET {ruta} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", self.puerto))
    }
    fn post(&self, ruta: &str, cuerpo: &str) -> (u16, Value) {
        let (c, b) = self.crudo(&format!(
            "POST {ruta} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{cuerpo}",
            self.puerto,
            cuerpo.len()
        ));
        (c, serde_json::from_slice(&b).unwrap())
    }
    fn estado(&self) -> Value {
        serde_json::from_slice(&self.get("/api/estado").1).unwrap()
    }
}

#[test]
fn recalcular_no_publica_y_publicar_envia_los_valores() {
    let b = banco("publicar");
    let e = b.estado();
    assert!(e["solucion"].is_object(), "{e}");
    assert_eq!(e["publicacion"]["activa"], false);
    b.udp.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut buf = [0; 600];
    assert!(b.udp.recv(&mut buf).is_err(), "no debe enviarse nada antes de publicar");
    assert_eq!(b.get("/descargas/flujo6.pcap").0, 404);

    b.udp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let (c, e) = b.post("/api/publicar", "{}");
    assert_eq!(c, 200, "{e}");
    let recibido = b.udp.recv(&mut buf).unwrap();
    let t = ngvl::decodificar(&buf[..recibido]).unwrap();
    assert_eq!((t.id_lista, t.variables), (1, 27));
    let v1 = f32::from_le_bytes(t.datos[4..8].try_into().unwrap());
    assert_eq!(v1, e["solucion"]["buses"][0]["v_pu"].as_f64().unwrap() as f32);

    // Lo publicado no cambia al recalcular.
    let (c, e) = b.post("/api/calcular", r#"{"cargas":[{"bus":4,"pd_mw":50,"qd_mvar":40}]}"#);
    assert_eq!((c, &e["caso_n"], &e["publicacion"]["caso_n"]), (200, &2.into(), &1.into()));
    assert_eq!(e["publicacion"]["goose"]["mensajes"][0]["st_num"], 1);

    std::thread::sleep(Duration::from_millis(300));
    let e = b.estado();
    assert!(e["publicacion"]["goose"]["mensajes"][0]["sq_num"].as_u64().unwrap() >= 2, "{e}");
    assert!(e["publicacion"]["ngvl"]["enviados"].as_u64().unwrap() >= 6);
    assert!(e["publicacion"]["goose"]["error"].is_null() && e["publicacion"]["ngvl"]["error"].is_null());

    let (_, e) = b.post("/api/publicar", "{}");
    assert_eq!(e["publicacion"]["goose"]["mensajes"][0]["st_num"], 2);
    let (_, e) = b.post("/api/detener", "{}");
    let enviadas = e["publicacion"]["goose"]["enviadas"].as_u64().unwrap();
    let enviados = e["publicacion"]["ngvl"]["enviados"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(b.estado()["publicacion"]["goose"]["enviadas"], enviadas);

    // El .pcap contiene exactamente las tramas GOOSE y los telegramas NGVL contados.
    let (c, p) = b.get("/descargas/flujo6.pcap");
    assert_eq!((c, &p[..4]), (200, &[0xd4, 0xc3, 0xb2, 0xa1][..]));
    let (mut i, mut n_goose, mut n_ngvl) = (24, 0, 0);
    while i < p.len() {
        let n = u32::from_le_bytes(p[i + 8..i + 12].try_into().unwrap()) as usize;
        let t = &p[i + 16..i + 16 + n];
        match t[12..14] {
            [0x81, 0x00] => n_goose += 1,
            [0x08, 0x00] => {
                assert_eq!(t[26..34], [127, 0, 0, 1, 127, 0, 0, 1]);
                if n_ngvl == 0 {
                    // El primero capturado es, octeto a octeto, el primero recibido.
                    assert_eq!(t[42..], buf[..recibido]);
                }
                n_ngvl += 1;
            }
            _ => panic!("trama inesperada"),
        }
        i += 16 + n;
    }
    assert_eq!((i, n_goose, n_ngvl), (p.len(), enviadas, enviados));
}

#[test]
fn sin_convergencia_no_se_publica() {
    let b = banco("diverge");
    let (c, e) = b.post("/api/calcular", r#"{"cargas":[{"bus":5,"pd_mw":5000,"qd_mvar":5000}]}"#);
    assert_eq!(c, 200);
    assert!(e["solucion"].is_null() && e["error_calculo"]["mensaje"].is_string(), "{e}");
    assert_eq!(b.post("/api/publicar", "{}").0, 409);
    assert_eq!(b.estado()["publicacion"]["activa"], false);
    let (_, e) = b.post("/api/restablecer", "{}");
    assert!(e["solucion"].is_object());
}

#[test]
fn rechaza_peticiones_ajenas_o_invalidas() {
    let b = banco("seguridad");
    let p = b.puerto;
    assert_eq!(b.crudo("GET /api/estado HTTP/1.1\r\nHost: malo.example\r\n\r\n").0, 403);
    let origen = format!("POST /api/publicar HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nOrigin: http://malo.example\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}");
    assert_eq!(b.crudo(&origen).0, 403);
    let texto = format!("POST /api/publicar HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{{}}");
    assert_eq!(b.crudo(&texto).0, 415);
    let grande = format!("POST /api/calcular HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nContent-Type: application/json\r\nContent-Length: 99999999\r\n\r\n");
    assert_eq!(b.crudo(&grande).0, 413);
    for malo in [
        "{",
        r#"{"cargas":[{"bus":9,"pd_mw":1,"qd_mvar":1}]}"#,
        r#"{"cargas":[{"bus":4,"pd_mw":1e300,"qd_mvar":1}]}"#,
        r#"{"generacion":[{"bus":1,"pg_mw":1,"vg_pu":1}]}"#,
        r#"{"generacion":[{"bus":2,"pg_mw":1,"vg_pu":9}]}"#,
        // El primer cambio es válido, pero no debe aplicarse a medias.
        r#"{"cargas":[{"bus":4,"pd_mw":1,"qd_mvar":1},{"bus":9,"pd_mw":1,"qd_mvar":1}]}"#,
    ] {
        assert_eq!(b.post("/api/calcular", malo).0, 400, "{malo}");
    }
    assert_eq!(b.estado()["caso"]["buses"][3]["pd_mw"], 70.0);
    assert_eq!(b.estado()["caso_n"], 1);
    assert_eq!(b.get("/../Cargo.toml").0, 404);
}

#[test]
fn sirve_interfaz_y_descargas() {
    let b = banco("descargas");
    // Todo lo que pide la página se sirve.
    let pagina = String::from_utf8(b.get("/").1).unwrap();
    assert!(pagina.contains(env!("CARGO_PKG_VERSION")));
    for x in pagina.split(['"']).filter(|x| x.starts_with('/') && x.contains('.')) {
        assert_eq!(b.get(x).0, 200, "{x}");
    }
    for r in ["/", "/app.css", "/app.js", "/fuentes/IBMPlexMono-Regular.woff2", "/fuentes/LICENSE-IBM-Plex.txt",
        "/descargas/flujo6.cid", "/descargas/ngvl_buses.gvl", "/descargas/ngvl_ramas.gvl",
        "/descargas/ngvl_hvdc.gvl", "/descargas/ngvl.lua"] {
        let (c, t) = b.get(r);
        assert!(c == 200 && !t.is_empty(), "{r}: {c}");
    }
}

#[test]
fn configuracion_por_defecto_es_reversible() {
    let t = toml::to_string(&Config::default()).unwrap();
    let c: Config = toml::from_str(&t).unwrap();
    assert_eq!(c.ngvl.puerto, 1202);
    assert!(toml::from_str::<Config>("desconocido = 1").is_err());
    let _ = Cambios::default();
}

/// Necesita el tshark portátil de .wireshark; si no está, se omite.
#[test]
fn wireshark_decodifica_lo_publicado() {
    use crate::motor::Carga;
    use ngvl::captura::{trama_udp, Extremo};
    use std::net::Ipv4Addr;

    let tshark = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.wireshark/WiresharkPortable/App/Wireshark/tshark.exe");
    if !tshark.is_file() {
        eprintln!("OMITIDA: falta {}", tshark.display());
        return;
    }
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let dir = std::env::temp_dir().join(format!("flujo6-{}-tshark", std::process::id()));
    let mut cfg = Config { carpeta_salidas: dir.clone(), ..Default::default() };
    cfg.ngvl.puerto = udp.local_addr().unwrap().port();
    let mut m = Motor::nuevo(&cfg, cfg.caso()).unwrap();
    m.restablecer();
    let primera = m.resultado().unwrap().clone();
    m.publicar().unwrap();
    let hasta = std::time::Instant::now() + Duration::from_millis(200);
    while std::time::Instant::now() < hasta {
        std::thread::sleep(m.paso().min(Duration::from_millis(5)));
    }
    m.calcular(&Cambios { cargas: vec![Carga { bus: 4, pd_mw: 95.5, qd_mvar: 90.0 }], ..Default::default() }).unwrap();
    let segunda = m.resultado().unwrap().clone();
    m.publicar().unwrap();

    let lua = format!("lua_script:{}", dir.join("ngvl.lua").display());
    let correr = |pcap: &std::path::Path, filtro: &str, campos: &[&str]| -> Vec<String> {
        let mut c = std::process::Command::new(&tshark);
        c.arg("-n").arg("-r").arg(pcap).args(["-X", &lua, "-Y", filtro, "-T", "fields"]);
        c.args(["-o", "ip.check_checksum:TRUE", "-o", "udp.check_checksum:TRUE"]);
        for x in campos {
            c.args(["-e", x]);
        }
        let s = c.output().unwrap();
        let e = String::from_utf8_lossy(&s.stderr);
        assert!(s.status.success() && e.trim().is_empty(), "{filtro}: {e}");
        String::from_utf8(s.stdout).unwrap().lines().map(|l| l.trim_end_matches('\r').to_string()).collect()
    };
    let pcap = m.ruta_pcap().unwrap();
    // tshark muestra unas 6 cifras significativas.
    let iguales = |leidos: &[f64], esperados: &[f64]| {
        assert_eq!(leidos.len(), esperados.len());
        for (a, b) in leidos.iter().zip(esperados) {
            assert!((a - b).abs() <= 1e-5 * b.abs().max(1e-3), "{a} != {b}");
        }
    };
    let numeros = |l: &str, sep: char| -> Vec<f64> { l.split(sep).map(|x| x.parse().unwrap()).collect() };

    let caso = cfg.caso();
    for (n, s) in [(1, &primera), (2, &segunda)] {
        let kv = caso.base_kv / 3f64.sqrt();
        let ramas: Vec<f64> =
            s.ramas.iter().flat_map(|r| [r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar]).collect();
        let buses = |v: f64| -> Vec<f64> {
            s.buses.iter().flat_map(|b| [b.v_pu * v, b.ang_deg, b.p_mw, b.q_mvar]).collect()
        };
        let h = s.hvdc.as_ref().unwrap();
        let hvdc = vec![h.p_desde_mw, h.q_desde_mvar, h.p_hasta_mw, h.q_hasta_mvar];
        let hvdc_ngvl = [hvdc.clone(), vec![h.perdidas_mw]].concat();
        let nombres_h: Vec<String> = ["PD", "QD", "PH", "QH", "PERD"].map(|x| format!("ngvl.HVDC_{x}")).into();
        for (appid, valores) in [(1, buses(kv)), (2, ramas.clone()), (3, hvdc)] {
            let l = correr(&pcap, &format!("goose.appid == {appid} && goose.stNum == {n}"), &["goose.float_value"]);
            assert!(!l.is_empty());
            for x in &l {
                iguales(&numeros(x, ','), &valores);
            }
        }
        let nombres_b: Vec<String> =
            s.buses.iter().flat_map(|b| ["V", "ANG", "P", "Q"].map(|x| format!("ngvl.B{}_{x}", b.id))).collect();
        let nombres_r: Vec<String> = s
            .ramas
            .iter()
            .flat_map(|r| ["PD", "QD", "PH", "QH"].map(|x| format!("ngvl.L{}_{}_{x}", r.desde, r.hasta)))
            .collect();
        for (lista, nombres, valores) in [("BUSES", nombres_b, buses(1.0)), ("RAMAS", nombres_r, ramas), ("HVDC", nombres_h, hvdc_ngvl)] {
            let campos: Vec<&str> = nombres.iter().map(String::as_str).collect();
            let l = correr(&pcap, &format!("ngvl.{lista}_SEC == {n}"), &campos);
            assert!(!l.is_empty());
            for x in &l {
                iguales(&numeros(x, '\t'), &valores);
            }
        }
    }

    // Secuencia: stNum 1 con sqNum consecutivos y, después, stNum 2 desde 0.
    let sec = correr(&pcap, "goose.appid == 1", &["goose.stNum", "goose.sqNum"]);
    let unos = sec.iter().filter(|l| l.starts_with("1\t")).count();
    assert!(unos >= 3, "{sec:?}");
    let esperada: Vec<String> = (0..unos).map(|i| format!("1\t{i}")).chain(["2\t0".to_string()]).collect();
    assert_eq!(sec, esperada);

    // Filtros del README y ausencia de errores.
    let cuenta = |f: &str| correr(&pcap, f, &["frame.number"]).len();
    let total = cuenta("frame");
    assert_eq!(cuenta("goose") + cuenta("ngvl"), total);
    assert_eq!(cuenta("ngvl.lista == 1") * 3, cuenta("ngvl"));
    assert_eq!(cuenta("ngvl.L2_4_PD > 30"), cuenta("ngvl.lista == 2"));
    let baja = segunda.buses[3].v_pu < 0.95;
    assert_eq!(cuenta("ngvl.B4_V < 0.95") > 0, baja);
    for f in ["_ws.malformed", "ngvl.error.formato", "ngvl.error.longitud", "ip.checksum.status == 0", "udp.checksum.status == 0"] {
        assert_eq!(cuenta(f), 0, "{f}");
    }

    // Paquetes dañados: el decodificador los señala sin fallar.
    let bueno = {
        let b = std::fs::read(&pcap).unwrap();
        let mut i = 24;
        loop {
            let n = u32::from_le_bytes(b[i + 8..i + 12].try_into().unwrap()) as usize;
            let t = &b[i + 16..i + 16 + n];
            if t[12..14] == [8, 0] {
                break t[42..].to_vec();
            }
            i += 16 + n;
        }
    };
    let con = |i: usize, v: u8| {
        let mut x = bueno.clone();
        x[i] = v;
        x
    };
    let casos = [
        (cfg.ngvl.puerto, bueno.clone()),                // correcto
        (5555, bueno.clone()),                           // otro puerto: por identidad
        (cfg.ngvl.puerto, con(14, 99)),                  // longitud falsa
        (cfg.ngvl.puerto, con(12, 200)),                 // más variables que datos
        (cfg.ngvl.puerto, con(12, 3)),                   // sobran datos
        (cfg.ngvl.puerto, con(8, 9)),                    // lista desconocida
        (cfg.ngvl.puerto, bueno[..30].to_vec()),         // truncado
        (cfg.ngvl.puerto, b"no es NGVL".to_vec()),
    ];
    let malo = dir.join("danado.pcap");
    let mut f = std::fs::File::create(&malo).unwrap();
    goose::pcap::cabecera(&mut f).unwrap();
    for (puerto, d) in &casos {
        let e = |puerto| Extremo { mac: [2, 0, 0, 0, 0, 1], ip: Ipv4Addr::LOCALHOST, puerto };
        let t = trama_udp(&e(40000), &e(*puerto), 1, d).unwrap();
        goose::pcap::registro(&mut f, std::time::SystemTime::now(), &t).unwrap();
    }
    drop(f);
    let marcos = |x: &str| correr(&malo, x, &["frame.number"]).join(",");
    assert_eq!(marcos("ngvl"), "1,2,3,4,5,6,7");
    assert_eq!(marcos("ngvl.error.longitud"), "3,7");
    assert_eq!(marcos("ngvl.error.formato"), "4,5,7");
    assert_eq!(marcos("_ws.lua.error"), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hvdc_consignas_optimizacion_y_comparacion() {
    let b = banco("hvdc");
    let e = b.estado();
    let perdidas = |e: &Value, k: &str| e["comparacion"][k]["perdidas_mw"].as_f64().unwrap();
    assert!((perdidas(&e, "sin_hvdc") - 7.8755).abs() < 1e-3);
    assert!(perdidas(&e, "actual") < 5.7);
    assert!(e["comparacion"]["actual"]["eficiencia_pct"].as_f64().unwrap() > 97.0);

    // Fuera de servicio, las dos partes coinciden.
    let fuera = r#"{"hvdc":{"en_servicio":false,"p_mw":46.5,"q_desde_mvar":0,"q_hasta_mvar":61}}"#;
    let (c, e) = b.post("/api/calcular", fuera);
    assert_eq!((c, &e["solucion"]["hvdc"]["en_servicio"]), (200, &false.into()));
    assert_eq!(perdidas(&e, "actual"), perdidas(&e, "sin_hvdc"));

    // Optimizar parte de cualquier consigna, aplica también las cargas y no publica.
    let malas = r#"{"cargas":[{"bus":5,"pd_mw":85,"qd_mvar":70}],"hvdc":{"en_servicio":false,"p_mw":-50,"q_desde_mvar":0,"q_hasta_mvar":0}}"#;
    let (c, e) = b.post("/api/optimizar", malas);
    assert_eq!((c, &e["caso"]["buses"][4]["pd_mw"], &e["caso"]["hvdc"]["en_servicio"]), (200, &85.0.into(), &true.into()));
    assert!(e["caso"]["hvdc"]["p_mw"].as_f64().unwrap() > 40.0);
    assert!(perdidas(&e, "actual") < perdidas(&e, "sin_hvdc"));
    assert_eq!(e["publicacion"]["activa"], false);

    for malo in [
        r#"{"hvdc":{"en_servicio":true,"p_mw":90,"q_desde_mvar":0,"q_hasta_mvar":60}}"#,
        r#"{"hvdc":{"en_servicio":true,"p_mw":46}}"#,
    ] {
        assert_eq!(b.post("/api/calcular", malo).0, 400, "{malo}");
        assert_eq!(b.post("/api/optimizar", malo).0, 400, "{malo}");
    }
    let (_, e) = b.post("/api/calcular", r#"{"cargas":[{"bus":5,"pd_mw":5000,"qd_mvar":5000}]}"#);
    assert!(e["comparacion"]["actual"].is_null() && e["comparacion"]["sin_hvdc"].is_null());
    assert_eq!(b.post("/api/optimizar", "{}").0, 200);
}

#[test]
fn contingencia_abre_y_cierra_una_linea() {
    let b = banco("linea");
    let (c, e) = b.post("/api/calcular", r#"{"lineas":[{"desde":2,"hasta":4,"en_servicio":false}]}"#);
    assert_eq!(c, 200, "{e}");
    let i = e["caso"]["ramas"].as_array().unwrap().iter().position(|r| r["en_servicio"] == false).unwrap();
    let r = &e["solucion"]["ramas"][i];
    assert_eq!((&r["desde"], &r["hasta"], r["p_desde_mw"].as_f64(), r["carga_pct"].as_f64()), (&2.into(), &4.into(), Some(0.0), Some(0.0)));
    assert_eq!(e["solucion"]["ramas"].as_array().unwrap().len(), 11);
    assert_eq!(e["modificado"], true);
    // Con una línea abierta se publica igual: el conjunto de datos no cambia.
    assert_eq!(b.post("/api/publicar", "{}").0, 200);
    let (_, e) = b.post("/api/calcular", r#"{"lineas":[{"desde":2,"hasta":4,"en_servicio":true}]}"#);
    assert_eq!(e["modificado"], false);
    // El bus 4 aislado, con carga, no tiene solución.
    let isla = r#"{"lineas":[{"desde":1,"hasta":4,"en_servicio":false},{"desde":2,"hasta":4,"en_servicio":false},{"desde":4,"hasta":5,"en_servicio":false}]}"#;
    let (c, e) = b.post("/api/calcular", isla);
    assert!(c == 200 && e["solucion"].is_null() && e["error_calculo"]["mensaje"].is_string(), "{c} {e}");
    assert_eq!(b.post("/api/calcular", r#"{"lineas":[{"desde":1,"hasta":3,"en_servicio":true}]}"#).0, 400);
}

#[test]
fn el_caso_se_guarda_y_se_abre() {
    let b = banco("caso");
    let (_, e) = b.post("/api/calcular", r#"{"cargas":[{"bus":4,"pd_mw":81,"qd_mvar":12}],"lineas":[{"desde":2,"hasta":3,"en_servicio":false}]}"#);
    assert_eq!((&e["archivo"], &e["modificado"]), (&Value::Null, &true.into()));
    let r = b.dir.join("punta.f6caso");
    let cambios = b.c.motor().cambios();
    guardar_en(&b.c, r.clone(), cambios).unwrap();
    let e = b.estado();
    assert_eq!((&e["archivo"], &e["modificado"]), (&"punta.f6caso".into(), &false.into()));
    let (_, e) = b.post("/api/restablecer", "{}");
    assert_eq!((&e["caso"]["buses"][3]["pd_mw"], &e["modificado"]), (&70.0.into(), &true.into()));
    abrir_archivo(&b.c, r).unwrap();
    let e = b.estado();
    assert_eq!((&e["caso"]["buses"][3]["pd_mw"], &e["modificado"]), (&81.0.into(), &false.into()));
    assert!(e["caso"]["ramas"].as_array().unwrap().iter().any(|r| r["en_servicio"] == false));
    for (n, t) in [("a", "{}"), ("b", r#"{"formato":"flujo6","version":2,"caso":{}}"#), ("c", r#"{"formato":"flujo6","version":1,"caso":{"cargas":[{"bus":9,"pd_mw":1,"qd_mvar":1}]}}"#)] {
        let r = b.dir.join(n);
        std::fs::write(&r, t).unwrap();
        assert!(abrir_archivo(&b.c, r).is_err(), "{n}");
    }
    assert_eq!(b.estado()["archivo"], "punta.f6caso");
}

#[test]
fn ajustes_se_validan_se_aplican_y_se_guardan() {
    let b = banco("ajustes");
    b.post("/api/calcular", r#"{"cargas":[{"bus":4,"pd_mw":81,"qd_mvar":12}]}"#);
    let mut a: Value = serde_json::from_slice(&b.get("/api/ajustes").1).unwrap();
    assert!(a["interfaces"].is_array());
    let cfg = &mut a["config"];
    cfg["ngvl"]["destino"] = "10.0.0.5".into();
    cfg["hvdc"]["r_pu"] = 0.03.into();
    cfg["carpeta_salidas"] = "C:/otra".into();
    let bueno = cfg.to_string();
    let (c, r) = b.post("/api/ajustes", &bueno);
    assert_eq!((c, &r["config"]["ngvl"]["destino"]), (200, &"10.0.0.5".into()), "{r}");
    assert_ne!(r["config"]["carpeta_salidas"], "C:/otra");
    let e = b.estado();
    assert_eq!((&e["publicacion"]["ngvl"]["destino"].as_str().unwrap()[..9], &e["caso"]["buses"][3]["pd_mw"]), ("10.0.0.5:", &81.0.into()));
    assert_eq!(e["caso"]["hvdc"]["r_pu"], 0.03);
    let guardada = crate::config::cargar(&b.dir.join("flujo6.toml"), &b.dir).unwrap();
    assert_eq!(guardada.ngvl.destino, "10.0.0.5");
    let con = |f: &dyn Fn(&mut Value)| {
        let mut x: Value = serde_json::from_str(&bueno).unwrap();
        f(&mut x);
        b.post("/api/ajustes", &x.to_string()).0
    };
    assert_eq!(con(&|x| x["ngvl"]["destino"] = "malo".into()), 400);
    assert_eq!(con(&|x| x["goose"]["appid_buses"] = 2.into()), 400);
    assert_eq!(con(&|x| x["hvdc"]["nominal_mva"] = 10.into()), 400);
    assert_eq!(con(&|x| x["hvdc"]["r_pu"] = (-1).into()), 400);
    assert_eq!(b.estado()["publicacion"]["ngvl"]["destino"].as_str().unwrap()[..9], *"10.0.0.5:");
    assert_eq!(con(&|x| x["ngvl"]["destino"] = "127.0.0.1".into()), 200);
    b.post("/api/publicar", "{}");
    assert_eq!(b.post("/api/ajustes", &bueno).0, 409);
}

#[test]
fn analizador_y_verificacion_con_tshark() {
    let b = banco("analizador");
    assert_eq!(b.post("/api/verificar", "{}").0, 409);
    b.c.herramientas.preparar();
    if b.c.herramientas.listo().is_err() {
        eprintln!("OMITIDA: falta Wireshark");
        return;
    }
    let (c, v) = b.post("/api/verificar", "{}");
    assert_eq!((c, &v["ok"]), (200, &true.into()), "{v}");
    let valores = v["valores"].as_array().unwrap();
    assert_eq!(valores.len(), 24 + 44 + 5);
    assert!(valores.iter().all(|x| x["ok"] == true && x["ngvl"].is_number()));
    assert_eq!(valores.iter().filter(|x| x["goose"].is_null()).count(), 1);
    assert_eq!(b.estado()["captura"]["ultimo"], 0, "verificar no publica");

    assert_eq!(b.post("/api/wireshark", "{}").0, 409);
    b.post("/api/publicar", "{}");
    std::thread::sleep(Duration::from_millis(200));
    b.post("/api/detener", "{}");
    let l: Value = serde_json::from_slice(&b.get("/api/paquetes?desde=0").1).unwrap();
    let p = l["paquetes"].as_array().unwrap();
    assert!(p.len() >= 12 && p.len() as u64 == l["ultimo"].as_u64().unwrap());
    assert_eq!((&p[0]["canal"], &p[0]["nombre"], &p[0]["info"]), (&"GOOSE".into(), &"gcbBuses".into(), &"stNum 1, sqNum 0".into()));
    let l2: Value = serde_json::from_slice(&b.get("/api/paquetes?desde=5").1).unwrap();
    assert_eq!((l2["paquetes"].as_array().unwrap().len(), &l2["paquetes"][0]["n"]), (p.len() - 5, &6.into()));

    // El filtro de tshark coincide con lo que la aplicación dice de cada paquete.
    let (c, f) = b.post("/api/filtrar", r#"{"filtro":"ngvl.lista == 3"}"#);
    let esperados: Vec<&Value> = p.iter().filter(|x| x["nombre"] == "HVDC").map(|x| &x["n"]).collect();
    assert_eq!((c, f["numeros"].as_array().unwrap().iter().collect::<Vec<_>>()), (200, esperados));
    let (c, f) = b.post("/api/filtrar", r#"{"filtro":"no existe =="}"#);
    assert!(c == 400 && f["error"].as_str().unwrap().len() > 5, "{f}");

    for (n, texto) in [(1, "goose.stNum"), (4, "ngvl.")] {
        let (c, d) = b.get(&format!("/api/paquetes/{n}"));
        let d: Value = serde_json::from_slice(&d).unwrap();
        assert_eq!(c, 200, "{d}");
        assert!(d["pdml"].as_str().unwrap().contains(texto) && !d["pdml"].as_str().unwrap().contains("geninfo"), "{d}");
        assert_eq!(d["hex"].as_str().unwrap().len() as u64, 2 * p[n - 1]["bytes"].as_u64().unwrap());
    }
    assert_eq!(b.get("/api/paquetes/99999").0, 404);
}

#[test]
fn la_ventana_no_exige_host_pero_el_puerto_si() {
    use crate::servidor::{despachar, responder, Peticion};
    let b = banco("origen");
    let p = Peticion { metodo: "GET".into(), ruta: "/api/estado".into(), cabeceras: vec![], cuerpo: vec![] };
    assert_eq!((despachar(&p, &b.c).codigo, responder(&p, &b.c).codigo), (200, 403));
}
