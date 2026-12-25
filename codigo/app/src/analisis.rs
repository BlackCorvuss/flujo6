//! Análisis con tshark de lo publicado, y verificación de extremo a extremo.
use crate::config::Config;
use crate::herramientas::Herramientas;
use crate::motor::{unix_ms, Paquete};
use modelo::{Caso, Solucion};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Carpeta temporal con una captura y el decodificador; se borra al terminar.
struct Temporal(PathBuf);

impl Temporal {
    fn nueva<'a>(base: &Path, lua: &str, tramas: impl Iterator<Item = (SystemTime, &'a [u8])>) -> Result<Self, String> {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let t = Self(base.join("temporal").join(format!("{}-{n}", std::process::id())));
        let e = |e: std::io::Error| format!("No se pudo escribir en {}: {e}", t.0.display());
        std::fs::create_dir_all(&t.0).map_err(e)?;
        std::fs::write(t.lua(), lua).map_err(e)?;
        let mut b = Vec::new();
        goose::pcap::cabecera(&mut b).map_err(e)?;
        for (h, x) in tramas {
            goose::pcap::registro(&mut b, h, x).map_err(e)?;
        }
        std::fs::write(t.pcap(), b).map_err(e)?;
        Ok(t)
    }
    fn lua(&self) -> PathBuf {
        self.0.join("ngvl.lua")
    }
    fn pcap(&self) -> PathBuf {
        self.0.join("captura.pcap")
    }
}

impl Drop for Temporal {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Números de los paquetes que cumplen un filtro de Wireshark.
pub fn filtrar(h: &Herramientas, dir: &Path, lua: &str, p: &[Paquete], filtro: &str) -> Result<Vec<u64>, String> {
    let Some(primero) = p.first().map(|p| p.n) else { return Ok(vec![]) };
    let t = Temporal::nueva(dir, lua, p.iter().map(|p| (p.hora, &p.trama[..])))?;
    let s = h.tshark(&t.pcap(), &t.lua(), &["-Y", filtro, "-T", "fields", "-e", "frame.number"])?;
    Ok(s.lines().filter_map(|l| l.trim().parse::<u64>().ok()).map(|n| primero + n - 1).collect())
}

pub fn detalle(h: &Herramientas, dir: &Path, lua: &str, p: &Paquete) -> Result<Value, String> {
    let t = Temporal::nueva(dir, lua, std::iter::once((p.hora, &p.trama[..])))?;
    let s = h.tshark(&t.pcap(), &t.lua(), &["-T", "pdml"])?;
    let i = s.find("<packet>").ok_or("tshark no devolvió el paquete")?;
    let f = s.rfind("</packet>").ok_or("tshark no devolvió el paquete")? + "</packet>".len();
    let mut x = s[i..f].to_string();
    if let (Some(a), Some(b)) = (x.find("<proto name=\"geninfo\""), x.find("</proto>")) {
        if a < b {
            x.replace_range(a..b + "</proto>".len(), "");
        }
    }
    // En la captura temporal siempre es el primero.
    x = x.replace("\"Frame 1:", &format!("\"Frame {}:", p.n)).replace("Frame Number: 1\"", &format!("Frame Number: {}\"", p.n));
    let hex: String = p.trama.iter().map(|b| format!("{b:02x}")).collect();
    Ok(json!({ "n": p.n, "hex": hex, "pdml": x }))
}

struct Senal {
    nombre: String,
    unidad: &'static str,
    /// (mensaje, posición) en GOOSE.
    goose: Option<(usize, usize)>,
    /// GOOSE lleva la tensión en kV de fase; se compara en la unidad del cálculo.
    escala: f64,
    ngvl: Option<String>,
    valor: f64,
}

fn senales(caso: &Caso, s: &Solucion) -> Vec<Senal> {
    let kv = caso.base_kv / 3f64.sqrt();
    let mut v = Vec::new();
    let mut nueva = |nombre: String, unidad, goose, escala, ngvl: String, valor| {
        v.push(Senal { nombre, unidad, goose, escala, ngvl: Some(ngvl), valor });
    };
    for (i, b) in s.buses.iter().enumerate() {
        let d = [("V", "p.u.", kv, "V", b.v_pu), ("δ", "°", 1.0, "ANG", b.ang_deg), ("P", "MW", 1.0, "P", b.p_mw), ("Q", "MVAr", 1.0, "Q", b.q_mvar)];
        for (k, (n, u, e, x, val)) in d.into_iter().enumerate() {
            nueva(format!("Bus {} {n}", b.id), u, Some((0, 4 * i + k)), e, format!("ngvl.B{}_{x}", b.id), val);
        }
    }
    for (i, r) in s.ramas.iter().enumerate() {
        let d = [
            (r.desde, "P", "MW", "PD", r.p_desde_mw),
            (r.desde, "Q", "MVAr", "QD", r.q_desde_mvar),
            (r.hasta, "P", "MW", "PH", r.p_hasta_mw),
            (r.hasta, "Q", "MVAr", "QH", r.q_hasta_mvar),
        ];
        for (k, (bus, n, u, x, val)) in d.into_iter().enumerate() {
            let nombre = format!("Línea {}-{} {n} en {bus}", r.desde, r.hasta);
            nueva(nombre, u, Some((1, 4 * i + k)), 1.0, format!("ngvl.L{}_{}_{x}", r.desde, r.hasta), val);
        }
    }
    if let Some(h) = &s.hvdc {
        let d = [
            (format!("P en {}", h.desde), "MW", "PD", h.p_desde_mw),
            (format!("Q en {}", h.desde), "MVAr", "QD", h.q_desde_mvar),
            (format!("P en {}", h.hasta), "MW", "PH", h.p_hasta_mw),
            (format!("Q en {}", h.hasta), "MVAr", "QH", h.q_hasta_mvar),
            ("pérdidas".into(), "MW", "PERD", h.perdidas_mw),
        ];
        for (k, (n, u, x, val)) in d.into_iter().enumerate() {
            nueva(format!("HVDC {n}"), u, (k < 4).then_some((2, k)), 1.0, format!("ngvl.HVDC_{x}"), val);
        }
    }
    v
}

/// tshark muestra unas 6 cifras significativas.
fn iguales(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * b.abs().max(1e-2)
}

/// Codifica la solución como se publicaría ahora, la decodifica con tshark y la compara. No publica.
pub fn verificar(h: &Herramientas, dir: &Path, cfg: &Config, caso: &Caso, s: &Solucion) -> Result<Value, String> {
    h.listo()?;
    let hora = SystemTime::now();
    let mut pruebas = Vec::new();
    let mut prueba = |nombre: &str, r: Result<String, String>| {
        let ok = r.is_ok();
        pruebas.push(json!({ "nombre": nombre, "ok": ok, "detalle": r.unwrap_or_else(|e| e) }));
        ok
    };

    // Balance del cálculo: lo generado es lo consumido más las pérdidas.
    let desbalance = s.buses.iter().map(|b| b.pg_mw - b.pd_mw).sum::<f64>() - s.perdidas_mw;
    let texto = format!("{} iteraciones, desbalance {:.1e} MW", s.iteraciones, desbalance.abs()).replace('.', ",");
    prueba("Flujo de potencia", if desbalance.abs() < 1e-3 { Ok(texto) } else { Err(texto) });

    let mut publicador = goose::Publicador::nuevo(cfg.goose.clone(), caso)?;
    let tramas = publicador.nueva_solucion(s, Instant::now(), hora)?;
    let mut listas = ngvl::Listas::nuevas(cfg.ngvl.clone(), caso)?;
    listas.nueva_solucion(s)?;
    let telegramas = listas.ciclo();

    // Envío y recepción reales por UDP en este equipo, en un puerto libre.
    let udp = (|| {
        let e = |e: std::io::Error| e.to_string();
        let rx = UdpSocket::bind("127.0.0.1:0").map_err(e)?;
        rx.set_read_timeout(Some(Duration::from_secs(2))).map_err(e)?;
        let tx = UdpSocket::bind("127.0.0.1:0").map_err(e)?;
        let mut b = [0; 2048];
        for t in &telegramas {
            tx.send_to(t, rx.local_addr().map_err(e)?).map_err(e)?;
            let n = rx.recv(&mut b).map_err(|_| "No se recibió el telegrama")?;
            if b[..n] != t[..] {
                return Err("El telegrama recibido no coincide".to_string());
            }
        }
        Ok(format!("{} telegramas", telegramas.len()))
    })();
    prueba("NGVL por UDP local", udp);

    let origen = ngvl::captura::Extremo { mac: [2, 0, 0, 0, 0, 6], ip: std::net::Ipv4Addr::LOCALHOST, puerto: 50000 };
    let destino = ngvl::captura::Extremo { mac: [2, 0, 0, 0, 0, 1], ip: std::net::Ipv4Addr::LOCALHOST, puerto: cfg.ngvl.puerto };
    let mut todas = tramas.clone();
    for t in &telegramas {
        todas.push(ngvl::captura::trama_udp(&origen, &destino, 1, t)?);
    }
    let lua = ngvl::generar_lua(&cfg.ngvl, caso)?;
    let t = Temporal::nueva(dir, &lua, todas.iter().map(|t| (hora, &t[..])))?;
    let senales = senales(caso, s);
    // Un campo por columna: así basta con ejecutar tshark una vez.
    let campos: Vec<&str> = ["_ws.malformed", "ngvl.error.formato", "ngvl.error.longitud", "goose.float_value"]
        .into_iter()
        .chain(senales.iter().filter_map(|s| s.ngvl.as_deref()))
        .collect();
    let mut args = vec!["-T", "fields", "-E", "separator=|"];
    for c in &campos {
        args.extend(["-e", c]);
    }
    let salida = h.tshark(&t.pcap(), &t.lua(), &args)?;
    let filas: Vec<Vec<&str>> = salida.lines().map(|l| l.trim_end_matches('\r').split('|').collect()).collect();
    let malas = filas.iter().filter(|f| f.iter().take(3).any(|x| !x.is_empty())).count();
    prueba(
        "Formato de los paquetes",
        if filas.len() != todas.len() {
            Err(format!("Wireshark leyó {} de {} paquetes", filas.len(), todas.len()))
        } else if malas > 0 {
            Err(format!("{malas} paquetes con error"))
        } else {
            Ok(format!("{} paquetes", filas.len()))
        },
    );
    let goose: Vec<Vec<f64>> = filas
        .iter()
        .take(tramas.len())
        .map(|f| f.get(3).unwrap_or(&"").split(',').filter_map(|x| x.parse().ok()).collect())
        .collect();
    let ngvl: HashMap<&str, f64> = filas
        .iter()
        .skip(tramas.len())
        .flat_map(|f| campos.iter().zip(f).skip(4))
        .filter_map(|(c, v)| Some((*c, v.parse().ok()?)))
        .collect();

    let (mut mal_g, mut mal_n, mut n_g, mut n_n) = (0, 0, 0, 0);
    let mut valores = Vec::new();
    for x in &senales {
        let g = x.goose.map(|(m, i)| goose.get(m).and_then(|v| v.get(i)).map(|v| v / x.escala));
        let n = x.ngvl.as_deref().map(|c| ngvl.get(c).copied());
        let bien = |v: Option<Option<f64>>| v.is_none_or(|v| v.is_some_and(|v| iguales(v, x.valor)));
        n_g += usize::from(g.is_some());
        n_n += usize::from(n.is_some());
        mal_g += usize::from(!bien(g));
        mal_n += usize::from(!bien(n));
        valores.push(json!({
            "senal": x.nombre, "unidad": x.unidad, "calculado": x.valor,
            "goose": g.flatten(), "ngvl": n.flatten(), "ok": bien(g) && bien(n),
        }));
    }
    let cuenta = |mal: usize, n: usize| if mal == 0 { Ok(format!("{n} valores")) } else { Err(format!("{mal} de {n} valores distintos")) };
    prueba("Valores GOOSE", cuenta(mal_g, n_g));
    prueba("Valores NGVL", cuenta(mal_n, n_n));

    let ok = pruebas.iter().all(|p| p["ok"] == true);
    Ok(json!({ "ok": ok, "hora_ms": unix_ms(hora), "pruebas": pruebas, "valores": valores }))
}

/// Resultados en CSV para Excel en español: punto y coma, coma decimal y BOM.
pub fn csv(s: &Solucion) -> String {
    let n = |v: f64| format!("{v:.4}").replace('.', ",");
    let mut t = String::from("\u{feff}Bus;Tipo;V (p.u.);Ángulo (°);Pg (MW);Qg (MVAr);Pd (MW);Qd (MVAr);P neta (MW);Q neta (MVAr)\r\n");
    for b in &s.buses {
        let v = [b.v_pu, b.ang_deg, b.pg_mw, b.qg_mvar, b.pd_mw, b.qd_mvar, b.p_mw, b.q_mvar].map(n).join(";");
        t += &format!("{};{:?};{v}\r\n", b.id, b.tipo_efectivo);
    }
    t += "\r\nDesde;Hasta;P desde (MW);Q desde (MVAr);P hasta (MW);Q hasta (MVAr);Pérdidas (MW);Carga (%)\r\n";
    for r in &s.ramas {
        let v = [r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar, r.perdidas_mw, r.carga_pct].map(n).join(";");
        t += &format!("{};{};{v}\r\n", r.desde, r.hasta);
    }
    if let Some(h) = &s.hvdc {
        let v = [h.p_desde_mw, h.q_desde_mvar, h.p_hasta_mw, h.q_hasta_mvar, h.perdidas_mw, h.carga_pct].map(n).join(";");
        t += &format!("\r\nHVDC desde;HVDC hasta;P desde (MW);Q desde (MVAr);P hasta (MW);Q hasta (MVAr);Pérdidas (MW);Carga (%)\r\n{};{};{v}\r\n", h.desde, h.hasta);
    }
    t + &format!("\r\nPérdidas totales (MW);{}\r\n", n(s.perdidas_mw))
}
