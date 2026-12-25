use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const ARCHIVO: &str = "flujo6.toml";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Puerto de la interfaz web; siempre escucha solo en 127.0.0.1.
    pub puerto_web: u16,
    /// Interfaz Npcap para emitir GOOSE. Vacío: solo se escribe el .pcap.
    pub interfaz_goose: String,
    pub carpeta_salidas: PathBuf,
    pub hvdc: ConfigHvdc,
    pub goose: goose::ConfigGoose,
    pub ngvl: ngvl::ConfigNgvl,
}

/// Parámetros del enlace HVDC 1-5. Las consignas se cambian en la interfaz.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigHvdc {
    pub nominal_mva: f64,
    /// Pérdidas de cada convertidor en p.u. de su nominal: a + b·I + c·I².
    pub perd_a: f64,
    pub perd_b: f64,
    pub perd_c: f64,
    /// Resistencia de la línea de continua, en p.u. de 100 MVA.
    pub r_pu: f64,
}

impl Default for ConfigHvdc {
    fn default() -> Self {
        let h = calculo::caso6_hvdc().hvdc.expect("caso6_hvdc tiene enlace");
        Self { nominal_mva: h.nominal_mva, perd_a: h.perd_a, perd_b: h.perd_b, perd_c: h.perd_c, r_pu: h.r_pu }
    }
}

impl Config {
    /// El sistema de 6 buses con el enlace HVDC configurado.
    pub fn caso(&self) -> modelo::Caso {
        let mut c = calculo::caso6_hvdc();
        if let Some(h) = &mut c.hvdc {
            let p = &self.hvdc;
            (h.nominal_mva, h.r_pu) = (p.nominal_mva, p.r_pu);
            (h.perd_a, h.perd_b, h.perd_c) = (p.perd_a, p.perd_b, p.perd_c);
        }
        c
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            puerto_web: 8060,
            interfaz_goose: String::new(),
            carpeta_salidas: "capturas".into(),
            hvdc: Default::default(),
            goose: Default::default(),
            ngvl: Default::default(),
        }
    }
}

/// Si el archivo falta se usan los valores por defecto. Las rutas relativas parten de `datos`.
pub fn cargar(ruta: &Path, datos: &Path) -> Result<Config, String> {
    let mut c: Config = match std::fs::read_to_string(ruta) {
        Ok(t) => toml::from_str(&t).map_err(|e| format!("{}: {e}", ruta.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(format!("No se pudo leer {}: {e}", ruta.display())),
    };
    c.carpeta_salidas = datos.join(&c.carpeta_salidas);
    Ok(c)
}

pub fn guardar(c: &Config, ruta: &Path) -> Result<(), String> {
    let t = toml::to_string(c).map_err(|e| e.to_string())?;
    std::fs::write(ruta, t).map_err(|e| format!("No se pudo guardar {}: {e}", ruta.display()))
}
