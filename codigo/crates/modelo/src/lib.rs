//! Tipos compartidos: caso de entrada y solución del flujo de potencia.
//! Potencias en MW/MVAr, tensiones en p.u., ángulos en grados.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoBus {
    Slack,
    PV,
    PQ,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bus {
    pub id: u32,
    pub tipo: TipoBus,
    pub pd_mw: f64,
    pub qd_mvar: f64,
    /// Shunt: MW / MVAr a V = 1 p.u.
    pub gs_mw: f64,
    pub bs_mvar: f64,
    pub v_ini_pu: f64,
    pub ang_ini_deg: f64,
    pub vmin_pu: f64,
    pub vmax_pu: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Generador {
    pub bus: u32,
    pub pg_mw: f64,
    pub vg_pu: f64,
    pub qmin_mvar: f64,
    pub qmax_mvar: f64,
    pub pmin_mw: f64,
    pub pmax_mw: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rama {
    pub desde: u32,
    pub hasta: u32,
    pub r_pu: f64,
    pub x_pu: f64,
    /// Susceptancia TOTAL de la línea (b/2 en cada extremo).
    pub b_pu: f64,
    pub limite_mva: f64,
    /// Relación de transformación en el lado "desde"; 0 equivale a 1.
    pub tap: f64,
    pub desfase_deg: f64,
    pub en_servicio: bool,
}

/// Enlace HVDC punto a punto con convertidores VSC: cada extremo fija P (salvo el que absorbe
/// las pérdidas) y Q por separado.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hvdc {
    pub desde: u32,
    pub hasta: u32,
    pub en_servicio: bool,
    /// Potencia aparente nominal de cada convertidor.
    pub nominal_mva: f64,
    /// Consigna: P que el enlace toma de la red en "desde". Negativa invierte el sentido.
    pub p_mw: f64,
    /// Consignas: Q que cada convertidor INYECTA en la red (positiva eleva la tensión).
    pub q_desde_mvar: f64,
    pub q_hasta_mvar: f64,
    /// Pérdidas de cada convertidor, en p.u. de su potencia nominal: a + b·I + c·I².
    pub perd_a: f64,
    pub perd_b: f64,
    pub perd_c: f64,
    /// Resistencia de la línea de continua, en p.u. de la base del sistema.
    pub r_pu: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caso {
    pub nombre: String,
    pub base_mva: f64,
    pub base_kv: f64,
    pub buses: Vec<Bus>,
    pub generadores: Vec<Generador>,
    pub ramas: Vec<Rama>,
    #[serde(default)]
    pub hvdc: Option<Hvdc>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Iteracion {
    pub n: u32,
    /// Norma infinito del desajuste P/Q en p.u.
    pub desajuste_pu: f64,
    /// Bus con el mayor desajuste.
    pub bus: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResBus {
    pub id: u32,
    pub tipo: TipoBus,
    /// Difiere de `tipo` si un PV pasó a PQ por límite de Q.
    pub tipo_efectivo: TipoBus,
    pub v_pu: f64,
    pub ang_deg: f64,
    pub pg_mw: f64,
    pub qg_mvar: f64,
    pub pd_mw: f64,
    pub qd_mvar: f64,
    /// Inyección neta a las líneas: generación - carga ± HVDC.
    pub p_mw: f64,
    pub q_mvar: f64,
}

/// Potencias medidas entrando a la rama en cada extremo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResRama {
    pub desde: u32,
    pub hasta: u32,
    pub p_desde_mw: f64,
    pub q_desde_mvar: f64,
    pub p_hasta_mw: f64,
    pub q_hasta_mvar: f64,
    pub perdidas_mw: f64,
    /// 100 * max(|S desde|, |S hasta|) / límite; 0 si no hay límite.
    pub carga_pct: f64,
}

/// Como en las ramas, potencias medidas entrando al enlace en cada extremo.
/// Todo a cero si está fuera de servicio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResHvdc {
    pub desde: u32,
    pub hasta: u32,
    pub en_servicio: bool,
    pub p_desde_mw: f64,
    pub q_desde_mvar: f64,
    pub p_hasta_mw: f64,
    pub q_hasta_mvar: f64,
    pub perdidas_desde_mw: f64,
    pub perdidas_linea_mw: f64,
    pub perdidas_hasta_mw: f64,
    /// Suma de las tres anteriores.
    pub perdidas_mw: f64,
    /// Corriente del convertidor más cargado respecto a la nominal.
    pub carga_pct: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Solucion {
    pub iteraciones: u32,
    pub desajuste_pu: f64,
    pub historial: Vec<Iteracion>,
    /// En el mismo orden que el caso.
    pub buses: Vec<ResBus>,
    pub ramas: Vec<ResRama>,
    pub hvdc: Option<ResHvdc>,
    /// Totales: líneas más enlace HVDC.
    pub perdidas_mw: f64,
    pub perdidas_mvar: f64,
    pub avisos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "clase")]
pub enum ErrorFlujo {
    CasoInvalido { mensaje: String },
    NoConverge { iteraciones: u32, desajuste_pu: f64, bus: u32, historial: Vec<Iteracion> },
    JacobianoSingular { iteraciones: u32, historial: Vec<Iteracion> },
}

impl std::fmt::Display for ErrorFlujo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CasoInvalido { mensaje } => write!(f, "Caso no válido: {mensaje}"),
            Self::NoConverge { iteraciones, desajuste_pu, bus, .. } => write!(
                f,
                "No convergió tras {iteraciones} iteraciones (desajuste {desajuste_pu:.3e} p.u. en el bus {bus})"
            ),
            Self::JacobianoSingular { iteraciones, .. } => {
                write!(f, "Jacobiano singular en la iteración {iteraciones}")
            }
        }
    }
}
impl std::error::Error for ErrorFlujo {}
