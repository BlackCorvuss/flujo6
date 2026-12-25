//! Servidor HTTP mínimo, solo para 127.0.0.1.
use crate::analisis;
use crate::config::{self, Config};
use crate::escritorio::Duena;
use crate::herramientas::Herramientas;
use crate::motor::{Cambios, Motor};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const MAX_CABECERAS: u64 = 16 * 1024;
const MAX_CUERPO: usize = 64 * 1024;
const MAX_CONEXIONES: usize = 32;

pub struct Compartido {
    pub motor: Mutex<Motor>,
    pub aviso: Condvar,
    /// Solo cuenta para comprobar Host y Origin; la ventana no usa ningún puerto.
    pub puerto: u16,
    pub datos: PathBuf,
    pub ruta_config: PathBuf,
    pub herramientas: Arc<Herramientas>,
    pub duena: OnceLock<Duena>,
    /// Cierra la ventana; solo existe en la aplicación de escritorio.
    pub cerrar: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

pub const SEGURIDAD: &[(&str, &str)] = &[
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'; base-uri 'none'"),
];

const EXTENSION: &str = "f6caso";

/// Contenido de un archivo de caso.
#[derive(Serialize, Deserialize)]
struct ArchivoCaso {
    formato: String,
    version: u32,
    caso: Cambios,
}
const FORMATO: &str = "flujo6";

impl Compartido {
    pub fn motor(&self) -> MutexGuard<'_, Motor> {
        self.motor.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Bucle de retransmisión GOOSE y envío cíclico NGVL.
pub fn publicar_en_bucle(c: &Compartido) {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    let mut m = c.motor();
    let mut despierto = false;
    loop {
        if m.activa() != despierto {
            despierto = m.activa();
            // Mientras se publica, el equipo no debe suspenderse. La pantalla sí puede apagarse.
            let e = if despierto { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
            // SAFETY: solo cambia el estado de este hilo.
            unsafe { SetThreadExecutionState(e) };
        }
        // Mínimo de 1 ms: evita girar en vacío si el vencimiento cae ahora mismo.
        let espera = m.paso().max(Duration::from_millis(1));
        m = c.aviso.wait_timeout(m, espera).unwrap_or_else(|e| e.into_inner()).0;
    }
}

pub fn escuchar(l: TcpListener, c: Arc<Compartido>) {
    let activas = Arc::new(AtomicUsize::new(0));
    for s in l.incoming().flatten() {
        if activas.fetch_add(1, Ordering::SeqCst) >= MAX_CONEXIONES {
            activas.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (c, activas) = (c.clone(), activas.clone());
        std::thread::spawn(move || {
            let _ = atender(s, &c);
            activas.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

pub struct Peticion {
    pub metodo: String,
    pub ruta: String,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: Vec<u8>,
}

impl Peticion {
    fn cabecera(&self, n: &str) -> Option<&str> {
        self.cabeceras.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_str())
    }
}

pub struct Respuesta {
    pub codigo: u16,
    pub tipo: &'static str,
    pub descarga: Option<String>,
    pub cuerpo: Vec<u8>,
}

impl Respuesta {
    fn ok(tipo: &'static str, cuerpo: impl Into<Vec<u8>>) -> Self {
        Self { codigo: 200, tipo, descarga: None, cuerpo: cuerpo.into() }
    }
    fn error(codigo: u16, m: impl Into<String>) -> Self {
        let cuerpo = json!({ "error": m.into() }).to_string().into_bytes();
        Self { codigo, tipo: "application/json; charset=utf-8", descarga: None, cuerpo }
    }
}

fn leer(s: &TcpStream) -> Result<Peticion, Respuesta> {
    let mal = |m: &str| Respuesta::error(400, m);
    let mut r = BufReader::new(s).take(MAX_CABECERAS);
    let linea = |r: &mut std::io::Take<BufReader<&TcpStream>>| {
        let mut l = String::new();
        r.read_line(&mut l).map_err(|_| mal("Petición ilegible"))?;
        if !l.ends_with('\n') {
            return Err(mal("Cabeceras incompletas o demasiado largas"));
        }
        Ok(l.trim_end().to_string())
    };
    let primera = linea(&mut r)?;
    let mut p = primera.split(' ');
    let (metodo, ruta) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
    let mut cabeceras = Vec::new();
    loop {
        let l = linea(&mut r)?;
        if l.is_empty() {
            break;
        }
        let (k, v) = l.split_once(':').ok_or_else(|| mal("Cabecera no válida"))?;
        cabeceras.push((k.to_string(), v.trim().to_string()));
    }
    let mut p = Peticion { metodo, ruta, cabeceras, cuerpo: vec![] };
    if let Some(n) = p.cabecera("content-length") {
        let n: usize = n.parse().map_err(|_| mal("Content-Length no válido"))?;
        if n > MAX_CUERPO {
            return Err(Respuesta::error(413, "Petición demasiado grande"));
        }
        let mut b = vec![0; n];
        r.set_limit(n as u64);
        r.read_exact(&mut b).map_err(|_| mal("Cuerpo incompleto"))?;
        p.cuerpo = b;
    }
    Ok(p)
}

fn atender(mut s: TcpStream, c: &Compartido) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let r = match leer(&s) {
        Ok(p) => responder(&p, c),
        Err(r) => r,
    };
    let texto = match r.codigo {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        _ => "Internal Server Error",
    };
    let mut b = format!(
        "HTTP/1.1 {} {texto}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        r.codigo,
        r.tipo,
        r.cuerpo.len()
    );
    for (k, v) in SEGURIDAD {
        b += &format!("{k}: {v}\r\n");
    }
    if let Some(n) = r.descarga {
        b += &format!("Content-Disposition: attachment; filename=\"{n}\"\r\n");
    }
    b += "\r\n";
    s.write_all(b.as_bytes())?;
    s.write_all(&r.cuerpo)?;
    s.flush()
}

pub fn responder(p: &Peticion, c: &Compartido) -> Respuesta {
    // Host y Origin: impide que otra página web use la API a través del navegador.
    let hosts = [format!("127.0.0.1:{}", c.puerto), format!("localhost:{}", c.puerto)];
    if !p.cabecera("host").is_some_and(|h| hosts.iter().any(|x| x == h)) {
        return Respuesta::error(403, "Host no permitido");
    }
    if let Some(o) = p.cabecera("origin") {
        if !hosts.iter().any(|x| o == format!("http://{x}")) {
            return Respuesta::error(403, "Origen no permitido");
        }
    }
    despachar(p, c)
}

/// Atiende la petición sin comprobar su origen: eso le toca a quien la recibe.
pub fn despachar(p: &Peticion, c: &Compartido) -> Respuesta {
    match p.metodo.as_str() {
        "GET" => obtener(&p.ruta, c),
        "POST" => {
            if !p.cabecera("content-type").is_some_and(|t| t.starts_with("application/json")) {
                return Respuesta::error(415, "Se esperaba application/json");
            }
            ordenar(p, c)
        }
        _ => Respuesta::error(405, "Método no permitido"),
    }
}

fn json_ok(v: &Value) -> Respuesta {
    Respuesta::ok("application/json; charset=utf-8", v.to_string())
}

fn estado(m: &Motor, c: &Compartido) -> Respuesta {
    let mut v = m.estado();
    v["herramientas"] = c.herramientas.estado();
    json_ok(&v)
}

pub fn archivos(cfg: &Config) -> Result<Vec<(String, String)>, String> {
    let caso = cfg.caso();
    let mut v = vec![("flujo6.cid".to_string(), goose::generar_cid(&cfg.goose, &caso)?)];
    v.extend(ngvl::generar_gvl(&cfg.ngvl, &caso)?);
    v.push(("ngvl.lua".to_string(), ngvl::generar_lua(&cfg.ngvl, &caso)?));
    Ok(v)
}

fn dialogo(c: &Compartido) -> rfd::FileDialog {
    let d = rfd::FileDialog::new();
    match c.duena.get() {
        Some(v) => d.set_parent(v),
        None => d,
    }
}

fn escribir(r: &Path, b: &[u8]) -> Result<(), String> {
    std::fs::write(r, b).map_err(|e| format!("No se pudo guardar {}: {e}", r.display()))
}

/// Guarda el caso; `false` si se cancela el diálogo.
pub fn guardar(c: &Compartido, como: bool) -> Result<bool, String> {
    let (actual, cambios) = {
        let m = c.motor();
        (m.archivo().map(Path::to_path_buf), m.cambios())
    };
    let ruta = match actual {
        Some(r) if !como => r,
        a => {
            let n = a.as_ref().and_then(|a| a.file_name()).map_or("caso.f6caso".into(), |n| n.to_string_lossy().into_owned());
            let d = dialogo(c).add_filter("Caso de Flujo 6", &[EXTENSION]).set_file_name(n);
            let Some(r) = d.save_file() else { return Ok(false) };
            r
        }
    };
    guardar_en(c, ruta, cambios)?;
    Ok(true)
}

pub fn guardar_en(c: &Compartido, ruta: PathBuf, caso: Cambios) -> Result<(), String> {
    let a = ArchivoCaso { formato: FORMATO.into(), version: 1, caso };
    escribir(&ruta, &serde_json::to_vec_pretty(&a).map_err(|e| e.to_string())?)?;
    c.motor().guardado_en(ruta, a.caso);
    Ok(())
}

pub fn abrir_archivo(c: &Compartido, ruta: PathBuf) -> Result<(), String> {
    let mal = |e: String| format!("{}: {e}", ruta.display());
    let t = std::fs::read_to_string(&ruta).map_err(|e| mal(e.to_string()))?;
    let a: ArchivoCaso = serde_json::from_str(&t).map_err(|_| mal("no es un caso de Flujo 6".into()))?;
    if a.formato != FORMATO || a.version != 1 {
        return Err(mal("versión no compatible".into()));
    }
    c.motor().abrir(ruta.clone(), &a.caso).map_err(mal)
}

fn exportar(c: &Compartido, que: &str) -> Result<Option<PathBuf>, Respuesta> {
    let mal = |e: String| Respuesta::error(400, e);
    match que {
        "rtac" => {
            let a = archivos(c.motor().cfg()).map_err(mal)?;
            let Some(d) = dialogo(c).pick_folder() else { return Ok(None) };
            for (n, t) in a.iter().filter(|(n, _)| !n.ends_with(".lua")) {
                escribir(&d.join(n), t.as_bytes()).map_err(mal)?;
            }
            Ok(Some(d))
        }
        "captura" => {
            let r = c.motor().ruta_pcap().ok_or_else(|| Respuesta::error(409, "Aún no se ha publicado nada"))?;
            let Some(d) = dialogo(c).add_filter("Captura", &["pcap"]).set_file_name("flujo6.pcap").save_file() else {
                return Ok(None);
            };
            std::fs::copy(&r, &d).map_err(|e| mal(format!("No se pudo guardar {}: {e}", d.display())))?;
            Ok(Some(d))
        }
        "resultados" => {
            let t = analisis::csv(c.motor().resultado().map_err(|e| Respuesta::error(409, e))?);
            let Some(d) = dialogo(c).add_filter("CSV", &["csv"]).set_file_name("flujo6.csv").save_file() else {
                return Ok(None);
            };
            escribir(&d, t.as_bytes()).map_err(mal)?;
            Ok(Some(d))
        }
        _ => Err(mal("Exportación desconocida".into())),
    }
}

fn ajustes(cfg: &Config) -> Respuesta {
    json_ok(&json!({ "config": cfg, "interfaces": crate::red::interfaces() }))
}

fn cuerpo<T: for<'a> Deserialize<'a>>(p: &Peticion) -> Result<T, Respuesta> {
    serde_json::from_slice(&p.cuerpo).map_err(|e| Respuesta::error(400, format!("Datos no válidos: {e}")))
}

/// Órdenes que esperan a otro programa o a un diálogo: no retienen el motor mientras tanto.
fn ordenar_lento(p: &Peticion, c: &Compartido) -> Option<Result<Respuesta, Respuesta>> {
    #[derive(Deserialize)]
    struct Filtro {
        filtro: String,
    }
    #[derive(Deserialize)]
    struct Que {
        que: String,
    }
    let mal = |e: String| Respuesta::error(400, e);
    let sin = |e: String| Respuesta::error(409, e);
    let fin = |r: Result<bool, String>| r.map_err(mal).map(|_| estado(&c.motor(), c));
    let h = &c.herramientas;
    Some(match p.ruta.as_str() {
        "/api/caso/abrir" => match dialogo(c).add_filter("Caso de Flujo 6", &[EXTENSION]).pick_file() {
            Some(r) => fin(abrir_archivo(c, r).map(|()| true)),
            None => fin(Ok(false)),
        },
        "/api/caso/guardar" => fin(guardar(c, false)),
        "/api/caso/guardar-como" => fin(guardar(c, true)),
        "/api/exportar" => cuerpo::<Que>(p).and_then(|q| exportar(c, &q.que)).map(|r| json_ok(&json!({ "ruta": r }))),
        "/api/filtrar" => cuerpo::<Filtro>(p).and_then(|f| {
            h.listo().map_err(sin)?;
            let (lua, paquetes) = {
                let m = c.motor();
                (m.lua().to_string(), m.paquetes())
            };
            let n = analisis::filtrar(h, &c.datos, &lua, &paquetes, &f.filtro).map_err(mal)?;
            Ok(json_ok(&json!({ "numeros": n })))
        }),
        "/api/verificar" => (|| {
            h.listo().map_err(sin)?;
            let (cfg, caso, s) = {
                let m = c.motor();
                (m.cfg().clone(), m.caso().clone(), m.resultado().map_err(sin)?.clone())
            };
            analisis::verificar(h, &c.datos, &cfg, &caso, &s).map(|v| json_ok(&v)).map_err(|e| Respuesta::error(500, e))
        })(),
        "/api/wireshark" => {
            let r = c.motor().ruta_pcap().ok_or("Aún no se ha publicado nada".to_string());
            r.and_then(|r| h.abrir_wireshark(&r, &r.with_file_name("ngvl.lua"))).map_err(sin).map(|()| estado(&c.motor(), c))
        }
        "/api/cerrar" => match c.cerrar.get() {
            Some(f) => {
                f();
                Ok(estado(&c.motor(), c))
            }
            None => Err(Respuesta::error(404, "No existe")),
        },
        "/api/npcap" => {
            h.instalar_npcap();
            Ok(estado(&c.motor(), c))
        }
        _ => return None,
    })
}

fn ordenar(p: &Peticion, c: &Compartido) -> Respuesta {
    if let Some(r) = ordenar_lento(p, c) {
        return r.unwrap_or_else(|e| e);
    }
    let mut m = c.motor();
    match p.ruta.as_str() {
        "/api/calcular" | "/api/optimizar" => {
            let cambios: Cambios = match cuerpo(p) {
                Ok(x) => x,
                Err(e) => return e,
            };
            let r = if p.ruta == "/api/optimizar" { m.optimizar(&cambios) } else { m.calcular(&cambios) };
            if let Err(e) = r {
                return Respuesta::error(400, e);
            }
        }
        "/api/ajustes" => {
            let mut cfg: Config = match cuerpo(p) {
                Ok(x) => x,
                Err(e) => return e,
            };
            if m.activa() {
                return Respuesta::error(409, "Detén la publicación para cambiar los ajustes");
            }
            // No se editan en la interfaz.
            (cfg.puerto_web, cfg.carpeta_salidas) = (m.cfg().puerto_web, m.cfg().carpeta_salidas.clone());
            if let Err(e) = m.reconfigurar(&cfg).and_then(|()| config::guardar(&cfg, &c.ruta_config)) {
                return Respuesta::error(400, e);
            }
            return ajustes(&cfg);
        }
        "/api/restablecer" => m.restablecer(),
        "/api/publicar" => {
            if let Err(e) = m.publicar() {
                return Respuesta::error(409, format!("No se puede publicar. {e}"));
            }
        }
        "/api/detener" => m.detener(),
        _ => return Respuesta::error(404, "No existe"),
    }
    c.aviso.notify_all();
    estado(&m, c)
}

fn obtener(completa: &str, c: &Compartido) -> Respuesta {
    let (ruta, consulta) = completa.split_once('?').unwrap_or((completa, ""));
    macro_rules! fuente {
        ($n:literal) => {
            Respuesta::ok("font/woff2", include_bytes!(concat!("../../web/fuentes/", $n)).as_slice())
        };
    }
    macro_rules! js {
        ($n:literal) => {
            Respuesta::ok("text/javascript; charset=utf-8", include_str!(concat!("../../web/", $n)))
        };
    }
    match ruta {
        "/" => Respuesta::ok("text/html; charset=utf-8", include_str!("../../web/index.html")),
        "/app.css" => Respuesta::ok("text/css; charset=utf-8", include_str!("../../web/app.css")),
        "/app.js" => js!("app.js"),
        "/base.js" => js!("base.js"),
        "/nucleo.js" => js!("nucleo.js"),
        "/red.js" => js!("red.js"),
        "/unifilar.js" => js!("unifilar.js"),
        "/paquetes.js" => js!("paquetes.js"),
        "/verificacion.js" => js!("verificacion.js"),
        "/ajustes.js" => js!("ajustes.js"),
        "/fuentes/IBMPlexSans-Regular.woff2" => fuente!("IBMPlexSans-Regular.woff2"),
        "/fuentes/IBMPlexSans-SemiBold.woff2" => fuente!("IBMPlexSans-SemiBold.woff2"),
        "/fuentes/IBMPlexMono-Regular.woff2" => fuente!("IBMPlexMono-Regular.woff2"),
        "/fuentes/LICENSE-IBM-Plex.txt" => {
            Respuesta::ok("text/plain; charset=utf-8", include_str!("../../web/fuentes/LICENSE-IBM-Plex.txt"))
        }
        "/favicon.ico" => Respuesta { codigo: 204, ..Respuesta::ok("image/x-icon", "") },
        "/api/estado" => estado(&c.motor(), c),
        "/api/ajustes" => {
            let cfg = c.motor().cfg().clone();
            ajustes(&cfg)
        }
        "/api/paquetes" => {
            let desde = consulta.strip_prefix("desde=").and_then(|x| x.parse().ok()).unwrap_or(0);
            json_ok(&c.motor().lista_paquetes(desde))
        }
        "/descargas/flujo6.pcap" => {
            let Some(r) = c.motor().ruta_pcap() else {
                return Respuesta::error(404, "Aún no se ha publicado nada");
            };
            match std::fs::read(&r) {
                Ok(b) => Respuesta {
                    descarga: Some("flujo6.pcap".into()),
                    ..Respuesta::ok("application/vnd.tcpdump.pcap", b)
                },
                Err(e) => Respuesta::error(500, format!("No se pudo leer la captura: {e}")),
            }
        }
        _ if ruta.starts_with("/api/paquetes/") => {
            let n = ruta["/api/paquetes/".len()..].parse().unwrap_or(0);
            let (p, lua) = {
                let m = c.motor();
                (m.paquete(n), m.lua().to_string())
            };
            let Some(p) = p else { return Respuesta::error(404, "El paquete ya no está en memoria") };
            if let Err(e) = c.herramientas.listo() {
                return Respuesta::error(409, e);
            }
            match analisis::detalle(&c.herramientas, &c.datos, &lua, &p) {
                Ok(v) => json_ok(&v),
                Err(e) => Respuesta::error(500, e),
            }
        }
        _ => {
            let archivos = archivos(c.motor().cfg()).unwrap_or_default();
            let n = ruta.strip_prefix("/descargas/").unwrap_or("");
            match archivos.iter().find(|(k, _)| k == n) {
                Some((k, t)) => {
                    let tipo = if k.ends_with(".lua") { "text/plain; charset=utf-8" } else { "application/xml; charset=utf-8" };
                    Respuesta { descarga: Some(k.clone()), ..Respuesta::ok(tipo, t.clone()) }
                }
                None => Respuesta::error(404, "No existe"),
            }
        }
    }
}
