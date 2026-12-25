//! Estado de la aplicación: caso, cálculo y publicación por GOOSE y NGVL.
use crate::config::Config;
use calculo::Opciones;
use ngvl::captura::{trama_udp, Extremo};
use modelo::{Caso, ErrorFlujo, Solucion, TipoBus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Al llegar aquí se abre otro .pcap; de cada sesión se conservan los últimos.
const MAX_PCAP: u64 = 50 * 1024 * 1024;
const MAX_ARCHIVOS: usize = 10;
/// Paquetes que se conservan en memoria para el analizador.
const MAX_PAQUETES: usize = 2000;

pub fn unix_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carga {
    pub bus: u32,
    pub pd_mw: f64,
    pub qd_mvar: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generacion {
    pub bus: u32,
    pub pg_mw: f64,
    pub vg_pu: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Linea {
    pub desde: u32,
    pub hasta: u32,
    pub en_servicio: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsignaHvdc {
    pub en_servicio: bool,
    pub p_mw: f64,
    pub q_desde_mvar: f64,
    pub q_hasta_mvar: f64,
}

/// Lo editable del caso. Es también el contenido de un archivo de caso.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cambios {
    pub cargas: Vec<Carga>,
    pub generacion: Vec<Generacion>,
    pub hvdc: Option<ConsignaHvdc>,
    pub lineas: Vec<Linea>,
}

/// Paquete emitido, para el analizador.
#[derive(Clone)]
pub struct Paquete {
    pub n: u64,
    pub hora: SystemTime,
    pub canal: &'static str,
    pub nombre: String,
    pub origen: String,
    pub destino: String,
    pub info: String,
    pub trama: Vec<u8>,
}

/// Archivo .pcap de la sesión; se crea con la primera trama.
struct Captura {
    carpeta: PathBuf,
    ruta: PathBuf,
    anteriores: VecDeque<PathBuf>,
    archivo: Option<File>,
    bytes: u64,
    /// Decodificador para Wireshark: se deja junto a la captura.
    lua: String,
}

impl Captura {
    fn nueva(carpeta: PathBuf, lua: String) -> Self {
        Self { ruta: PathBuf::new(), carpeta, anteriores: VecDeque::new(), archivo: None, bytes: 0, lua }
    }

    fn escribir(&mut self, hora: SystemTime, trama: &[u8]) -> Result<(), String> {
        if self.archivo.is_some() && self.bytes + trama.len() as u64 + 16 > MAX_PCAP {
            self.archivo = None;
            self.bytes = 0;
            self.anteriores.push_back(std::mem::take(&mut self.ruta));
            if self.anteriores.len() >= MAX_ARCHIVOS {
                let _ = self.anteriores.pop_front().map(std::fs::remove_file);
            }
        }
        if self.archivo.is_none() {
            self.ruta = self.carpeta.join(format!("flujo6-{}.pcap", unix_ms(SystemTime::now())));
        }
        let err = |e: std::io::Error| format!("No se pudo escribir {}: {e}", self.ruta.display());
        let mut b = Vec::new();
        if self.archivo.is_none() {
            if let Some(d) = self.ruta.parent() {
                std::fs::create_dir_all(d).map_err(err)?;
            }
            self.archivo = Some(File::create_new(&self.ruta).map_err(err)?);
            std::fs::write(self.ruta.with_file_name("ngvl.lua"), &self.lua).map_err(err)?;
            goose::pcap::cabecera(&mut b).map_err(err)?;
        }
        goose::pcap::registro(&mut b, hora, trama).map_err(err)?;
        // Una sola escritura por registro: quien descargue el archivo no lo ve a medias.
        self.archivo.as_mut().unwrap().write_all(&b).map_err(err)?;
        self.bytes += b.len() as u64;
        Ok(())
    }
}

#[derive(Default)]
struct Canal {
    ultimo_ms: Option<u64>,
    enviados: u64,
    error: Option<String>,
}

/// Porcentaje de la generación que llega a las cargas.
pub fn eficiencia_pct(s: &Solucion) -> f64 {
    let (g, d) = s.buses.iter().fold((0.0, 0.0), |(g, d), b| (g + b.pg_mw, d + b.pd_mw));
    100.0 * d / g
}

fn resumen(s: &Option<Solucion>) -> Option<Value> {
    let s = s.as_ref()?;
    // Sin generación neta la eficiencia no está definida.
    let e = Some(eficiencia_pct(s)).filter(|e| e.is_finite());
    Some(json!({ "perdidas_mw": s.perdidas_mw, "eficiencia_pct": e }))
}

/// Direcciones de los paquetes NGVL en el .pcap. El sistema no informa de las MAC reales: la de
/// origen es la configurada para GOOSE y la de destino, salvo broadcast, es ficticia.
fn extremos(cfg: &Config, socket: &UdpSocket) -> Result<(Extremo, Extremo), String> {
    let ip: Ipv4Addr = cfg.ngvl.destino.trim().parse().map_err(|_| "NGVL: destino no válido".to_string())?;
    // connect en UDP no envía nada: solo elige la dirección local de salida.
    let local = UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.set_broadcast(true)?;
        s.connect((ip, cfg.ngvl.puerto))?;
        s.local_addr()
    });
    let origen = match local.map(|a| a.ip()) {
        Ok(IpAddr::V4(i)) => i,
        _ => Ipv4Addr::UNSPECIFIED,
    };
    let puerto = socket.local_addr().map_err(|e| e.to_string())?.port();
    let mac_destino = if ip.is_broadcast() { [0xFF; 6] } else { [2, 0, 0, 0, 0, 1] };
    Ok((
        Extremo { mac: goose::leer_mac(&cfg.goose.mac_origen)?, ip: origen, puerto },
        Extremo { mac: mac_destino, ip, puerto: cfg.ngvl.puerto },
    ))
}

fn cambios(c: &Caso) -> Cambios {
    Cambios {
        cargas: c.buses.iter().map(|b| Carga { bus: b.id, pd_mw: b.pd_mw, qd_mvar: b.qd_mvar }).collect(),
        generacion: c
            .generadores
            .iter()
            .filter(|g| c.buses.iter().any(|b| b.id == g.bus && b.tipo == TipoBus::PV))
            .map(|g| Generacion { bus: g.bus, pg_mw: g.pg_mw, vg_pu: g.vg_pu })
            .collect(),
        hvdc: c.hvdc.as_ref().map(|h| ConsignaHvdc {
            en_servicio: h.en_servicio,
            p_mw: h.p_mw,
            q_desde_mvar: h.q_desde_mvar,
            q_hasta_mvar: h.q_hasta_mvar,
        }),
        lineas: c.ramas.iter().map(|r| Linea { desde: r.desde, hasta: r.hasta, en_servicio: r.en_servicio }).collect(),
    }
}

/// Aplica los cambios todos o ninguno.
fn aplicar(base: &Caso, c: &Cambios) -> Result<Caso, String> {
    let mut caso = base.clone();
    for x in &c.cargas {
        if !(x.pd_mw.abs() <= 1e5 && x.qd_mvar.abs() <= 1e5) {
            return Err(format!("Carga no válida en el bus {}", x.bus));
        }
        let b = caso.buses.iter_mut().find(|b| b.id == x.bus);
        let b = b.ok_or_else(|| format!("No existe el bus {}", x.bus))?;
        (b.pd_mw, b.qd_mvar) = (x.pd_mw, x.qd_mvar);
    }
    for x in &c.generacion {
        if x.pg_mw.abs() > 1e5 || x.pg_mw.is_nan() || !(0.5..=1.5).contains(&x.vg_pu) {
            return Err(format!("Generación no válida en el bus {} (tensión admitida: 0,5 a 1,5 p.u.)", x.bus));
        }
        if !caso.buses.iter().any(|b| b.id == x.bus && b.tipo == TipoBus::PV) {
            return Err(format!("El bus {} no es PV: su generación no se puede editar", x.bus));
        }
        let g = caso.generadores.iter_mut().find(|g| g.bus == x.bus);
        let g = g.ok_or_else(|| format!("El bus {} no tiene generador", x.bus))?;
        (g.pg_mw, g.vg_pu) = (x.pg_mw, x.vg_pu);
    }
    if let Some(x) = &c.hvdc {
        let h = caso.hvdc.as_mut().ok_or("El caso no tiene enlace HVDC")?;
        for (bus, q) in [(h.desde, x.q_desde_mvar), (h.hasta, x.q_hasta_mvar)] {
            let s = x.p_mw.hypot(q);
            // Margen para el redondeo; un valor no finito también se rechaza.
            if !(s <= h.nominal_mva * (1.0 + 1e-9)) {
                return Err(format!(
                    "HVDC: el convertidor del bus {bus} superaría sus {} MVA nominales",
                    h.nominal_mva
                ));
            }
        }
        h.en_servicio = x.en_servicio;
        (h.p_mw, h.q_desde_mvar, h.q_hasta_mvar) = (x.p_mw, x.q_desde_mvar, x.q_hasta_mvar);
    }
    for x in &c.lineas {
        let r = caso.ramas.iter_mut().find(|r| (r.desde, r.hasta) == (x.desde, x.hasta));
        r.ok_or_else(|| format!("No existe la línea {}-{}", x.desde, x.hasta))?.en_servicio = x.en_servicio;
    }
    Ok(caso)
}

pub struct Motor {
    cfg: Config,
    base: Caso,
    archivo: Option<PathBuf>,
    guardado: Cambios,
    caso: Caso,
    op: Opciones,
    caso_n: u32,
    calculado_ms: Option<u64>,
    solucion: Option<Solucion>,
    error: Option<ErrorFlujo>,
    /// La misma red con el enlace HVDC fuera de servicio.
    sin_hvdc: Option<Solucion>,

    activa: bool,
    publicado_n: Option<u32>,
    publicador: goose::Publicador,
    emisor: Option<goose::npcap::Emisor>,
    interfaz: Option<String>,
    captura: Captura,
    sesion: u64,
    ultimo: u64,
    paquetes: VecDeque<Paquete>,
    canal_goose: Canal,
    listas: ngvl::Listas,
    socket: UdpSocket,
    destino: String,
    extremos: (Extremo, Extremo),
    ident_ip: u16,
    intervalo: Duration,
    proximo_ngvl: Instant,
    canal_ngvl: Canal,
}

impl Motor {
    pub fn nuevo(cfg: &Config, base: Caso) -> Result<Self, String> {
        let interfaz = Some(cfg.interfaz_goose.trim().to_string()).filter(|s| !s.is_empty());
        let emisor = interfaz.as_deref().map(goose::npcap::Emisor::abrir).transpose()?;
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("No se pudo abrir el socket UDP: {e}"))?;
        socket.set_broadcast(true).map_err(|e| e.to_string())?;
        let extremos = extremos(cfg, &socket)?;
        let lua = ngvl::generar_lua(&cfg.ngvl, &base)?;
        Ok(Self {
            cfg: cfg.clone(),
            archivo: None,
            guardado: cambios(&base),
            caso: base.clone(),
            op: Opciones::default(),
            caso_n: 0,
            calculado_ms: None,
            solucion: None,
            error: None,
            sin_hvdc: None,
            activa: false,
            publicado_n: None,
            publicador: goose::Publicador::nuevo(cfg.goose.clone(), &base)?,
            emisor,
            interfaz,
            captura: Captura::nueva(cfg.carpeta_salidas.clone(), lua),
            sesion: unix_ms(SystemTime::now()),
            ultimo: 0,
            paquetes: VecDeque::new(),
            canal_goose: Canal::default(),
            listas: ngvl::Listas::nuevas(cfg.ngvl.clone(), &base)?,
            socket,
            extremos,
            ident_ip: 0,
            destino: format!("{}:{}", cfg.ngvl.destino, cfg.ngvl.puerto),
            intervalo: Duration::from_millis(cfg.ngvl.intervalo_ms),
            proximo_ngvl: Instant::now(),
            canal_ngvl: Canal::default(),
            base,
        })
    }

    pub fn ruta_pcap(&self) -> Option<PathBuf> {
        self.captura.archivo.as_ref().map(|_| self.captura.ruta.clone())
    }

    pub fn avisar_goose(&mut self, e: String) {
        self.canal_goose.error = Some(e);
    }

    pub fn lua(&self) -> &str {
        &self.captura.lua
    }

    pub fn cfg(&self) -> &Config {
        &self.cfg
    }

    pub fn caso(&self) -> &Caso {
        &self.caso
    }

    pub fn activa(&self) -> bool {
        self.activa
    }

    /// El mismo caso con otra configuración. Si algo no es válido, no cambia nada.
    pub fn reconfigurar(&mut self, cfg: &Config) -> Result<(), String> {
        let mut m = Self::nuevo(cfg, cfg.caso())?;
        m.caso = m.aplicar(&cambios(&self.caso))?;
        m.sesion = m.sesion.max(self.sesion + 1);
        m.caso_n = self.caso_n;
        m.archivo = self.archivo.clone();
        m.guardado = self.guardado.clone();
        m.resolver();
        if let Some(e @ ErrorFlujo::CasoInvalido { .. }) = &m.error {
            return Err(e.to_string());
        }
        *self = m;
        Ok(())
    }

    pub fn cambios(&self) -> Cambios {
        cambios(&self.caso)
    }

    pub fn modificado(&self) -> bool {
        self.cambios() != self.guardado
    }

    pub fn archivo(&self) -> Option<&Path> {
        self.archivo.as_deref()
    }

    pub fn nombre_archivo(&self) -> Option<String> {
        Some(self.archivo.as_ref()?.file_name()?.to_string_lossy().into_owned())
    }

    pub fn guardado_en(&mut self, ruta: PathBuf, c: Cambios) {
        self.archivo = Some(ruta);
        self.guardado = c;
    }

    /// Sustituye el caso por el de un archivo: lo que no traiga toma el valor del caso base.
    pub fn abrir(&mut self, ruta: PathBuf, c: &Cambios) -> Result<(), String> {
        self.caso = aplicar(&self.base, c)?;
        self.guardado_en(ruta, self.cambios());
        self.resolver();
        Ok(())
    }

    pub fn paquetes(&self) -> Vec<Paquete> {
        self.paquetes.iter().cloned().collect()
    }

    pub fn paquete(&self, n: u64) -> Option<Paquete> {
        self.paquetes.iter().find(|p| p.n == n).cloned()
    }

    pub fn lista_paquetes(&self, desde: u64) -> Value {
        let p: Vec<Value> = self
            .paquetes
            .iter()
            .filter(|p| p.n > desde)
            .map(|p| {
                json!({ "n": p.n, "ms": unix_ms(p.hora), "canal": p.canal, "nombre": p.nombre, "origen": p.origen,
                    "destino": p.destino, "bytes": p.trama.len(), "info": p.info })
            })
            .collect();
        json!({ "sesion": self.sesion, "primero": self.paquetes.front().map_or(0, |p| p.n), "ultimo": self.ultimo, "paquetes": p })
    }

    fn anotar(&mut self, mut p: Paquete) {
        self.ultimo += 1;
        p.n = self.ultimo;
        if self.paquetes.len() == MAX_PAQUETES {
            self.paquetes.pop_front();
        }
        self.paquetes.push_back(p);
    }

    pub fn resultado(&self) -> Result<&Solucion, String> {
        match (&self.solucion, &self.error) {
            (Some(s), _) => Ok(s),
            (_, Some(e)) => Err(e.to_string()),
            _ => Err("Aún no hay resultados".into()),
        }
    }

    /// Aplica los cambios todos o ninguno, y calcula. Nunca publica.
    pub fn calcular(&mut self, c: &Cambios) -> Result<(), String> {
        self.caso = self.aplicar(c)?;
        self.resolver();
        Ok(())
    }

    /// Como `calcular`, pero con las consignas HVDC de mínimas pérdidas.
    pub fn optimizar(&mut self, c: &Cambios) -> Result<(), String> {
        let mut caso = self.aplicar(c)?;
        // Si ningún punto converge se conservan las consignas y `resolver` informa del error.
        match calculo::optimizar_hvdc(&caso, &self.op) {
            Ok(h) => caso.hvdc = Some(h),
            Err(e @ ErrorFlujo::CasoInvalido { .. }) => return Err(e.to_string()),
            Err(_) => {}
        }
        self.caso = caso;
        self.resolver();
        Ok(())
    }

    fn aplicar(&self, c: &Cambios) -> Result<Caso, String> {
        aplicar(&self.caso, c)
    }

    pub fn restablecer(&mut self) {
        self.caso = self.base.clone();
        self.resolver();
    }

    fn resolver(&mut self) {
        self.caso_n += 1;
        self.calculado_ms = Some(unix_ms(SystemTime::now()));
        (self.solucion, self.error) = match calculo::resolver(&self.caso, &self.op) {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e)),
        };
        let sin = Caso { hvdc: None, ..self.caso.clone() };
        self.sin_hvdc = calculo::resolver(&sin, &self.op).ok();
    }

    pub fn publicar(&mut self) -> Result<(), String> {
        let s = self.resultado()?.clone();
        // NGVL valida antes de que GOOSE emita: así no se publica por un solo canal.
        self.listas.nueva_solucion(&s)?;
        let tramas = self.publicador.nueva_solucion(&s, Instant::now(), SystemTime::now())?;
        self.activa = true;
        self.publicado_n = Some(self.caso_n);
        self.enviar_goose(tramas);
        self.enviar_ngvl();
        Ok(())
    }

    pub fn detener(&mut self) {
        self.publicador.detener();
        self.activa = false;
        self.publicado_n = None;
    }

    /// Envía lo que haya vencido y devuelve cuánto se puede esperar.
    pub fn paso(&mut self) -> Duration {
        const REPOSO: Duration = Duration::from_secs(1);
        if !self.activa {
            return REPOSO;
        }
        let tramas = self.publicador.tick(Instant::now());
        self.enviar_goose(tramas);
        if Instant::now() >= self.proximo_ngvl {
            self.enviar_ngvl();
        }
        let ahora = Instant::now();
        let g = self.publicador.espera(ahora).unwrap_or(REPOSO);
        g.min(self.proximo_ngvl.saturating_duration_since(ahora)).min(REPOSO)
    }

    fn enviar_goose(&mut self, tramas: Vec<Vec<u8>>) {
        let mensajes = self.publicador.estado();
        for (t, m) in tramas.into_iter().zip(mensajes) {
            let hora = SystemTime::now();
            let red = self.emisor.as_mut().map_or(Ok(()), |e| e.enviar(&t));
            let archivo = self.captura.escribir(hora, &t);
            // El envío cuenta si llegó a su destino principal: la red o, sin ella, el archivo.
            let principal = if self.emisor.is_some() { &red } else { &archivo };
            if principal.is_ok() {
                self.canal_goose.enviados += 1;
                self.canal_goose.ultimo_ms = Some(unix_ms(hora));
            }
            self.canal_goose.error = red.and(archivo).err();
            self.anotar(Paquete {
                n: 0,
                hora,
                canal: "GOOSE",
                info: format!("stNum {}, sqNum {}", m.st_num, m.sq_num),
                nombre: m.nombre,
                origen: self.cfg.goose.mac_origen.clone(),
                destino: m.mac,
                trama: t,
            });
        }
    }

    fn enviar_ngvl(&mut self) {
        self.proximo_ngvl = Instant::now() + self.intervalo;
        self.canal_ngvl.error = None;
        let telegramas = self.listas.ciclo();
        let listas = self.listas.estado();
        for t in telegramas {
            let hora = SystemTime::now();
            match self.socket.send_to(&t, &self.destino) {
                Ok(_) => {
                    self.canal_ngvl.enviados += 1;
                    self.canal_ngvl.ultimo_ms = Some(unix_ms(hora));
                    self.ident_ip = self.ident_ip.wrapping_add(1);
                    let r = trama_udp(&self.extremos.0, &self.extremos.1, self.ident_ip, &t).and_then(|trama| {
                        let r = self.captura.escribir(hora, &trama);
                        let d = ngvl::decodificar(&t)?;
                        self.anotar(Paquete {
                            n: 0,
                            hora,
                            canal: "NGVL",
                            nombre: listas.iter().find(|l| l.id == d.id_lista).map(|l| l.nombre.clone()).unwrap_or_default(),
                            origen: format!("{}:{}", self.extremos.0.ip, self.extremos.0.puerto),
                            destino: self.destino.clone(),
                            info: format!("Contador {}, {} variables", d.contador, d.variables),
                            trama,
                        });
                        r
                    });
                    if let Err(e) = r {
                        self.canal_ngvl.error = Some(e);
                    }
                }
                Err(e) => self.canal_ngvl.error = Some(format!("No se pudo enviar a {}: {e}", self.destino)),
            }
        }
    }

    pub fn estado(&self) -> Value {
        let error = self.error.as_ref().map(|e| {
            let mut v = json!(e);
            v["mensaje"] = json!(e.to_string());
            v
        });
        json!({
            "archivo": self.nombre_archivo(),
            "modificado": self.modificado(),
            "captura": { "sesion": self.sesion, "ultimo": self.ultimo },
            "caso": self.caso,
            "caso_n": self.caso_n,
            "calculado_en_ms": self.calculado_ms,
            "tolerancia_pu": self.op.tolerancia_pu,
            "solucion": self.solucion,
            "comparacion": { "actual": resumen(&self.solucion), "sin_hvdc": resumen(&self.sin_hvdc) },
            "error_calculo": error,
            "publicacion": {
                "activa": self.activa,
                "caso_n": self.publicado_n,
                "goose": {
                    "modo": if self.emisor.is_some() { "red" } else { "archivo" },
                    "interfaz": self.interfaz,
                    "ultimo_envio_ms": self.canal_goose.ultimo_ms,
                    "enviadas": self.canal_goose.enviados,
                    "error": self.canal_goose.error,
                    "mensajes": self.publicador.estado(),
                },
                "ngvl": {
                    "destino": self.destino,
                    "ultimo_envio_ms": self.canal_ngvl.ultimo_ms,
                    "enviados": self.canal_ngvl.enviados,
                    "error": self.canal_ngvl.error,
                    "listas": self.listas.estado(),
                }
            }
        })
    }
}
