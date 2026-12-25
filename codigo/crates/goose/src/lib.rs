//! Publicador GOOSE (IEC 61850-8-1): un mensaje de buses, otro de ramas y, si el caso
//! tiene enlace, otro de HVDC.
use modelo::{Caso, Solucion};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};

mod ber;
mod cid;
pub mod npcap;
pub mod pcap;

/// Lee una dirección MAC con separador `-` o `:`.
pub fn leer_mac(texto: &str) -> Result<[u8; 6], String> {
    plan::mac(texto, "MAC")
}
mod plan;
#[cfg(test)]
mod pruebas;
mod trama;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigGoose {
    pub ied: String,
    pub ld: String,
    pub mac_origen: String,
    pub mac_buses: String,
    pub mac_ramas: String,
    /// Solo se usa si el caso tiene enlace HVDC, pero se valida siempre.
    pub mac_hvdc: String,
    pub appid_buses: u16,
    pub appid_ramas: u16,
    pub appid_hvdc: u16,
    /// Sin etiqueta 802.1Q si `usar_vlan` es false.
    pub usar_vlan: bool,
    pub vlan_id: u16,
    pub vlan_prioridad: u8,
    pub conf_rev: u32,
    pub t_min_ms: u64,
    pub t_max_ms: u64,
}
impl Default for ConfigGoose {
    fn default() -> Self {
        Self {
            ied: "FLUJO6".into(),
            ld: "LAB".into(),
            mac_origen: "02-00-00-00-00-06".into(),
            mac_buses: "01-0C-CD-01-00-01".into(),
            mac_ramas: "01-0C-CD-01-00-02".into(),
            mac_hvdc: "01-0C-CD-01-00-03".into(),
            appid_buses: 0x0001,
            appid_ramas: 0x0002,
            appid_hvdc: 0x0003,
            usar_vlan: true,
            vlan_id: 0,
            vlan_prioridad: 4,
            conf_rev: 1,
            t_min_ms: 20,
            t_max_ms: 1000,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EstadoMensaje {
    pub nombre: String,
    pub referencia: String,
    pub mac: String,
    pub appid: u16,
    pub st_num: u32,
    pub sq_num: u32,
    pub bytes: usize,
    pub entradas: usize,
}

/// Mínimo de timeAllowedtoLive: absorbe la imprecisión del planificador del PC.
const TTL_MINIMO_MS: u64 = 100;

/// Última publicación: datos y marca de tiempo que se repiten en cada retransmisión.
struct Vigente {
    /// allData de cada mensaje, en el orden del plan.
    datos: Vec<Vec<u8>>,
    t: [u8; 8],
}

struct Proximo {
    instante: Instant,
    intervalo_ms: u64,
}

/// No hace E/S: devuelve tramas Ethernet completas, sin FCS.
///
/// Todos los bloques cambian y se retransmiten juntos, así que comparten contadores.
pub struct Publicador {
    cfg: ConfigGoose,
    plan: plan::Plan,
    st_num: u32,
    sq_num: u32,
    vigente: Option<Vigente>,
    proximo: Option<Proximo>,
    /// Tamaño de la última trama de cada mensaje.
    bytes: Vec<usize>,
}

/// Al desbordar pasa a 1: el 0 queda reservado.
fn siguiente(n: u32) -> u32 {
    n.checked_add(1).unwrap_or(1)
}

impl Publicador {
    pub fn nuevo(cfg: ConfigGoose, caso: &Caso) -> Result<Self, String> {
        let plan = plan::Plan::nuevo(&cfg, caso)?;
        let bytes = vec![0; plan.mensajes.len()];
        Ok(Self { cfg, plan, st_num: 0, sq_num: 0, vigente: None, proximo: None, bytes })
    }

    /// Datos nuevos: stNum+1, sqNum=0, `t` = hora_utc. Devuelve las tramas inmediatas.
    /// Si falla, la publicación anterior sigue como estaba.
    pub fn nueva_solucion(
        &mut self,
        s: &Solucion,
        ahora: Instant,
        hora_utc: SystemTime,
    ) -> Result<Vec<Vec<u8>>, String> {
        let vigente = Vigente { datos: self.plan.datos(s)?, t: trama::marca_tiempo(hora_utc)? };
        let st_num = siguiente(self.st_num);
        let tramas = self.componer(&vigente, st_num, 0, self.cfg.t_min_ms)?;
        self.vigente = Some(vigente);
        self.st_num = st_num;
        self.sq_num = 0;
        self.programar(ahora, self.cfg.t_min_ms, &tramas);
        Ok(tramas)
    }

    /// Retransmisiones vencidas (vacío si no toca o está detenido).
    /// Si llega tarde envía una sola vez y cuenta el intervalo desde `ahora`.
    pub fn tick(&mut self, ahora: Instant) -> Vec<Vec<u8>> {
        let (Some(p), Some(v)) = (&self.proximo, &self.vigente) else { return Vec::new() };
        if ahora < p.instante {
            return Vec::new();
        }
        let intervalo = (p.intervalo_ms * 2).min(self.cfg.t_max_ms);
        let sq_num = siguiente(self.sq_num);
        // `nuevo` ya comprobó el tamaño máximo de las tramas: aquí no puede fallar.
        let Ok(tramas) = self.componer(v, self.st_num, sq_num, intervalo) else { return Vec::new() };
        self.sq_num = sq_num;
        self.programar(ahora, intervalo, &tramas);
        tramas
    }

    /// Tiempo hasta la próxima retransmisión; None si está detenido.
    pub fn espera(&self, ahora: Instant) -> Option<Duration> {
        self.proximo.as_ref().map(|p| p.instante.saturating_duration_since(ahora))
    }

    /// Deja de retransmitir; conserva stNum.
    pub fn detener(&mut self) {
        self.proximo = None;
    }

    pub fn estado(&self) -> Vec<EstadoMensaje> {
        self.plan
            .mensajes
            .iter()
            .zip(&self.bytes)
            .map(|(m, &bytes)| EstadoMensaje {
                nombre: m.bloque.into(),
                referencia: m.gocb_ref.clone(),
                mac: plan::mac_texto(&m.enlace.destino),
                appid: m.enlace.appid,
                st_num: self.st_num,
                sq_num: self.sq_num,
                bytes,
                entradas: m.entradas.len(),
            })
            .collect()
    }

    /// `intervalo_ms` es el tiempo hasta el envío siguiente.
    fn componer(
        &self,
        v: &Vigente,
        st_num: u32,
        sq_num: u32,
        intervalo_ms: u64,
    ) -> Result<Vec<Vec<u8>>, String> {
        let ttl = (2 * intervalo_ms).max(TTL_MINIMO_MS) as u32;
        self.plan
            .mensajes
            .iter()
            .zip(&v.datos)
            .map(|(m, datos)| m.trama(self.cfg.conf_rev, ttl, v.t, st_num, sq_num, datos))
            .collect()
    }

    fn programar(&mut self, ahora: Instant, intervalo_ms: u64, tramas: &[Vec<u8>]) {
        self.bytes = tramas.iter().map(Vec::len).collect();
        self.proximo =
            Some(Proximo { instante: ahora + Duration::from_millis(intervalo_ms), intervalo_ms });
    }
}

/// Archivo CID coherente con las tramas emitidas.
pub fn generar_cid(cfg: &ConfigGoose, caso: &Caso) -> Result<String, String> {
    Ok(cid::generar(cfg, caso, &plan::Plan::nuevo(cfg, caso)?))
}
