//! NGVL: listas de variables de red en formato CODESYS sobre UDP.
//! Compatibilidad con SEL RTAC y con PLC reales sin comprobar.
//!
//! Cabecera de 20 bytes, little-endian y sin relleno: identidad (4), ID (4), Index (2),
//! SubIndex (2), Items (2), Length (2), Counter (2), Flags (1) y Checksum (1).
//! El checksum de CODESYS no está publicado: se envía 0 y el .gvl lo declara desactivado.
use modelo::{Caso, Solucion};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

#[cfg(test)]
mod tests;

pub mod captura;

const IDENTIDAD: [u8; 4] = [0x00, 0x2D, 0x53, 0x33];
const CABECERA: usize = 20;
const MAX_DATOS: usize = 256;
const INTERVALO_MIN_MS: u64 = 10;
const MIN_GAP_MS: u64 = 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigNgvl {
    /// IP de destino (el RTAC) o broadcast.
    pub destino: String,
    pub puerto: u16,
    pub id_buses: u16,
    pub id_ramas: u16,
    /// Solo se usa si el caso tiene enlace HVDC, pero se valida siempre.
    pub id_hvdc: u16,
    pub intervalo_ms: u64,
}
impl Default for ConfigNgvl {
    fn default() -> Self {
        Self {
            destino: "127.0.0.1".into(),
            puerto: 1202,
            id_buses: 1,
            id_ramas: 2,
            id_hvdc: 3,
            intervalo_ms: 1000,
        }
    }
}

impl ConfigNgvl {
    fn validar(&self) -> Result<Ipv4Addr, String> {
        let ip: Ipv4Addr = self
            .destino
            .parse()
            .map_err(|_| format!("NGVL: el destino «{}» no es una dirección IPv4", self.destino))?;
        if ip.is_unspecified() {
            return Err("NGVL: el destino no puede ser 0.0.0.0".into());
        }
        if self.puerto == 0 {
            return Err("NGVL: el puerto debe ser mayor que 0".into());
        }
        let ids = [self.id_buses, self.id_ramas, self.id_hvdc];
        if ids.contains(&0) {
            return Err("NGVL: los identificadores de lista deben ser mayores que 0".into());
        }
        if let Some((_, id)) = (1..).zip(ids).find(|&(i, id)| ids[i..].contains(&id)) {
            return Err(format!("NGVL: dos listas usan el mismo identificador ({id})"));
        }
        // El límite superior es el del tipo TIME de IEC 61131-3 en CODESYS (32 bits en ms).
        if !(INTERVALO_MIN_MS..=u64::from(u32::MAX)).contains(&self.intervalo_ms) {
            return Err(format!(
                "NGVL: el intervalo debe estar entre {INTERVALO_MIN_MS} y {} ms (es {})",
                u32::MAX,
                self.intervalo_ms
            ));
        }
        Ok(ip)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EstadoLista {
    pub nombre: String,
    pub id: u16,
    /// Contador del último telegrama generado; 0 si aún no hay ninguno.
    pub contador: u16,
    /// Tamaño UDP de un ciclo, cabeceras incluidas.
    pub bytes: usize,
    pub variables: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Valor {
    Udint(u32),
    Real(f32),
    Bool(bool),
}

impl Valor {
    fn tipo_iec(self) -> &'static str {
        match self {
            Self::Udint(_) => "UDINT",
            Self::Real(_) => "REAL",
            Self::Bool(_) => "BOOL",
        }
    }

    fn tam(self) -> usize {
        match self {
            Self::Udint(_) | Self::Real(_) => 4,
            Self::Bool(_) => 1,
        }
    }

    fn escribir(self, datos: &mut Vec<u8>) {
        match self {
            Self::Udint(v) => datos.extend(v.to_le_bytes()),
            Self::Real(v) => datos.extend(v.to_le_bytes()),
            Self::Bool(v) => datos.push(u8::from(v)),
        }
    }
}

#[derive(Clone, Debug)]
struct Variable {
    nombre: String,
    comentario: String,
    valor: Valor,
}

/// Una lista: SEC, los valores REAL, LATIDO y VALIDO. El .gvl y los telegramas salen
/// de este mismo vector, así que comparten orden y tipos.
#[derive(Clone, Debug)]
struct Lista {
    nombre: &'static str,
    id: u16,
    contador: u16,
    variables: Vec<Variable>,
}

impl Lista {
    fn nueva(nombre: &'static str, id: u16, reales: Vec<(String, String)>) -> Self {
        let var = |nombre: String, comentario: String, valor| Variable { nombre, comentario, valor };
        let mut variables = vec![var(format!("{nombre}_SEC"), "Numero de solucion, sin unidad".into(), Valor::Udint(0))];
        variables.extend(reales.into_iter().map(|(n, c)| var(n, c, Valor::Real(0.0))));
        variables.push(var(format!("{nombre}_LATIDO"), "Cambia en cada envio, sin unidad".into(), Valor::Bool(false)));
        variables.push(var(format!("{nombre}_VALIDO"), "Hay solucion vigente, sin unidad".into(), Valor::Bool(false)));
        Self { nombre, id, contador: 0, variables }
    }

    fn cargar(&mut self, sec: u32, reales: &[f32]) {
        let n = self.variables.len();
        debug_assert_eq!(reales.len() + 3, n);
        self.variables[0].valor = Valor::Udint(sec);
        for (v, r) in self.variables[1..n - 2].iter_mut().zip(reales) {
            v.valor = Valor::Real(*r);
        }
        self.variables[n - 1].valor = Valor::Bool(true);
    }

    fn valores(&self) -> Vec<Valor> {
        self.variables.iter().map(|v| v.valor).collect()
    }

    fn ciclo(&mut self, latido: bool) -> Vec<Vec<u8>> {
        let n = self.variables.len();
        self.variables[n - 2].valor = Valor::Bool(latido);
        self.contador = self.contador.wrapping_add(1);
        codificar(self.id, self.contador, &self.valores())
    }

    fn estado(&self) -> EstadoLista {
        EstadoLista {
            nombre: self.nombre.into(),
            id: self.id,
            contador: self.contador,
            bytes: codificar(self.id, self.contador, &self.valores()).iter().map(Vec::len).sum(),
            variables: self.variables.len(),
        }
    }

    fn gvl(&self, cfg: &ConfigNgvl, destino: Ipv4Addr) -> String {
        let declaraciones: String = self
            .variables
            .iter()
            .map(|v| format!("\t{}: {}; (* {} *)\n", v.nombre, v.valor.tipo_iec(), v.comentario))
            .collect();
        format!(
            r#"<GVL>
  <Declarations><![CDATA[VAR_GLOBAL
{declaraciones}END_VAR]]></Declarations>
  <NetvarSettings Protocol="UDP">
    <ListIdentifier>{id}</ListIdentifier>
    <Pack>True</Pack>
    <Checksum>False</Checksum>
    <Acknowledge>False</Acknowledge>
    <CyclicTransmission>True</CyclicTransmission>
    <TransmissionOnChange>False</TransmissionOnChange>
    <TransmissionOnEvent>False</TransmissionOnEvent>
    <Interval>T#{intervalo}ms</Interval>
    <MinGap>T#{min_gap}ms</MinGap>
    <EventVariable>
    </EventVariable>
    <ProtocolSettings>
      <ProtocolSetting Name="Broadcast Adr." Value="{destino}" />
      <ProtocolSetting Name="Port" Value="{puerto}" />
    </ProtocolSettings>
  </NetvarSettings>
</GVL>
"#,
            id = self.id,
            intervalo = cfg.intervalo_ms,
            min_gap = MIN_GAP_MS.min(cfg.intervalo_ms),
            puerto = cfg.puerto,
        )
    }
}

/// Reparte las variables en telegramas de hasta 256 bytes de datos, sin partir ninguna.
fn codificar(id: u16, contador: u16, valores: &[Valor]) -> Vec<Vec<u8>> {
    let mut paquetes: Vec<(u16, Vec<u8>)> = vec![(0, Vec::new())];
    for v in valores {
        if paquetes[paquetes.len() - 1].1.len() + v.tam() > MAX_DATOS {
            paquetes.push((0, Vec::new()));
        }
        let ultimo = paquetes.len() - 1;
        let (items, datos) = &mut paquetes[ultimo];
        *items += 1;
        v.escribir(datos);
    }
    paquetes
        .into_iter()
        .zip(0u16..)
        .map(|((items, datos), subindice)| {
            let longitud = (CABECERA + datos.len()) as u16; // como mucho 276
            let mut t = Vec::with_capacity(CABECERA + datos.len());
            t.extend(IDENTIDAD);
            t.extend(0u32.to_le_bytes());
            for campo in [id, subindice, items, longitud, contador] {
                t.extend(campo.to_le_bytes());
            }
            t.extend([0, 0]); // Flags y Checksum
            t.extend(datos);
            t
        })
        .collect()
}

/// Listas de buses, de ramas y, si el caso tiene enlace, de HVDC, con los nombres y el orden de docs/contratos.md.
fn listas_del_caso(cfg: &ConfigNgvl, caso: &Caso) -> Result<Vec<Lista>, String> {
    let mut vistos = HashSet::new();
    if let Some(b) = caso.buses.iter().find(|b| !vistos.insert(b.id)) {
        return Err(format!("NGVL: el bus {} está repetido en el caso", b.id));
    }
    // SubIndex es u16; con 60 000 variables por lista no puede desbordarse.
    if caso.buses.len().max(caso.ramas.len()) > 15_000 {
        return Err("NGVL: el caso es demasiado grande para una lista".into());
    }
    let mut buses = Vec::with_capacity(caso.buses.len() * 4);
    for b in &caso.buses {
        for (sufijo, texto) in [("V", "Tension, p.u."), ("ANG", "Angulo, grados"), ("P", "P neta, MW"), ("Q", "Q neta, MVAr")] {
            buses.push((format!("B{}_{sufijo}", b.id), format!("Bus {}: {texto}", b.id)));
        }
    }
    let mut circuitos: HashMap<(u32, u32), u32> = HashMap::new();
    let mut ramas = Vec::with_capacity(caso.ramas.len() * 4);
    for r in &caso.ramas {
        let n = circuitos.entry((r.desde, r.hasta)).or_insert(0);
        *n += 1;
        // El primer circuito lleva el nombre del contrato; los paralelos añaden _C2, _C3...
        let mut base = format!("L{}_{}", r.desde, r.hasta);
        if *n > 1 {
            base += &format!("_C{n}");
        }
        for (sufijo, texto) in [("PD", "P desde, MW"), ("QD", "Q desde, MVAr"), ("PH", "P hasta, MW"), ("QH", "Q hasta, MVAr")] {
            ramas.push((format!("{base}_{sufijo}"), format!("Rama {}-{} circuito {n}: {texto}", r.desde, r.hasta)));
        }
    }
    let mut listas = vec![Lista::nueva("BUSES", cfg.id_buses, buses), Lista::nueva("RAMAS", cfg.id_ramas, ramas)];
    if let Some(h) = &caso.hvdc {
        let hvdc = [
            ("PD", "P desde, MW"),
            ("QD", "Q desde, MVAr"),
            ("PH", "P hasta, MW"),
            ("QH", "Q hasta, MVAr"),
            ("PERD", "Perdidas totales, MW"),
        ]
        .map(|(sufijo, texto)| (format!("HVDC_{sufijo}"), format!("HVDC {}-{}: {texto}", h.desde, h.hasta)));
        listas.push(Lista::nueva("HVDC", cfg.id_hvdc, hvdc.into()));
    }
    Ok(listas)
}

/// Convierte a REAL y rechaza lo que no sea finito, también tras pasar a 32 bits.
fn real(v: f64, donde: impl Fn() -> String) -> Result<f32, String> {
    let r = v as f32;
    if r.is_finite() {
        Ok(r)
    } else {
        Err(format!("NGVL: valor no representable como REAL ({v}) en {}", donde()))
    }
}

/// No hace E/S: devuelve telegramas UDP listos para enviar.
#[derive(Clone, Debug)]
pub struct Listas {
    listas: Vec<Lista>,
    ids_buses: Vec<u32>,
    extremos: Vec<(u32, u32)>,
    extremos_hvdc: Option<(u32, u32)>,
    /// Número de solución; 0 mientras no haya ninguna.
    sec: u32,
    hay_solucion: bool,
    latido: bool,
}

impl Listas {
    pub fn nuevas(cfg: ConfigNgvl, caso: &Caso) -> Result<Self, String> {
        cfg.validar()?;
        Ok(Self {
            listas: listas_del_caso(&cfg, caso)?,
            ids_buses: caso.buses.iter().map(|b| b.id).collect(),
            extremos: caso.ramas.iter().map(|r| (r.desde, r.hasta)).collect(),
            extremos_hvdc: caso.hvdc.as_ref().map(|h| (h.desde, h.hasta)),
            sec: 0,
            hay_solucion: false,
            latido: false,
        })
    }

    /// Si la solución se rechaza, se conserva íntegra la anterior.
    pub fn nueva_solucion(&mut self, s: &Solucion) -> Result<(), String> {
        if !s.buses.iter().map(|b| b.id).eq(self.ids_buses.iter().copied()) {
            return Err("NGVL: los buses de la solución no coinciden con los del caso".into());
        }
        if !s.ramas.iter().map(|r| (r.desde, r.hasta)).eq(self.extremos.iter().copied()) {
            return Err("NGVL: las ramas de la solución no coinciden con las del caso".into());
        }
        if s.hvdc.as_ref().map(|h| (h.desde, h.hasta)) != self.extremos_hvdc {
            return Err("NGVL: el enlace HVDC de la solución no coincide con el del caso".into());
        }
        let mut buses = Vec::with_capacity(s.buses.len() * 4);
        for b in &s.buses {
            for v in [b.v_pu, b.ang_deg, b.p_mw, b.q_mvar] {
                buses.push(real(v, || format!("el bus {}", b.id))?);
            }
        }
        let mut ramas = Vec::with_capacity(s.ramas.len() * 4);
        for r in &s.ramas {
            for v in [r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar] {
                ramas.push(real(v, || format!("la rama {}-{}", r.desde, r.hasta))?);
            }
        }
        let mut valores = vec![buses, ramas];
        if let Some(h) = &s.hvdc {
            let hvdc: Result<Vec<f32>, String> =
                [h.p_desde_mw, h.q_desde_mvar, h.p_hasta_mw, h.q_hasta_mvar, h.perdidas_mw]
                    .into_iter()
                    .map(|v| real(v, || "el enlace HVDC".into()))
                    .collect();
            valores.push(hvdc?);
        }
        self.sec = self.sec.wrapping_add(1);
        for (lista, reales) in self.listas.iter_mut().zip(&valores) {
            lista.cargar(self.sec, reales);
        }
        self.hay_solucion = true;
        Ok(())
    }

    /// Un ciclo de envío: alterna Latido y avanza el contador. Vacío si aún no hay solución.
    /// El primer ciclo lleva Latido a 1 y contador 1.
    pub fn ciclo(&mut self) -> Vec<Vec<u8>> {
        if !self.hay_solucion {
            return Vec::new();
        }
        self.latido = !self.latido;
        let latido = self.latido;
        self.listas.iter_mut().flat_map(|l| l.ciclo(latido)).collect()
    }

    pub fn estado(&self) -> Vec<EstadoLista> {
        self.listas.iter().map(Lista::estado).collect()
    }
}

/// (nombre de archivo, contenido .gvl) de cada lista.
pub fn generar_gvl(cfg: &ConfigNgvl, caso: &Caso) -> Result<Vec<(String, String)>, String> {
    let destino = cfg.validar()?;
    Ok(listas_del_caso(cfg, caso)?
        .iter()
        .map(|l| (format!("ngvl_{}.gvl", l.nombre.to_ascii_lowercase()), l.gvl(cfg, destino)))
        .collect())
}

/// Decodificador Lua para Wireshark, con las variables de estas listas.
pub fn generar_lua(cfg: &ConfigNgvl, caso: &Caso) -> Result<String, String> {
    cfg.validar()?;
    let mut listas = String::new();
    for l in listas_del_caso(cfg, caso)? {
        // Primera variable (desde 1) de cada paquete, según la fragmentación real.
        let mut siguiente = 1;
        let inicio: Vec<String> = codificar(l.id, 0, &l.valores())
            .iter()
            .map(|t| {
                let actual = siguiente;
                siguiente += u16::from_le_bytes([t[12], t[13]]);
                actual.to_string()
            })
            .collect();
        listas += &format!("  [{}] = {{ nombre = \"{}\", inicio = {{ {} }}, variables = {{\n", l.id, l.nombre, inicio.join(", "));
        for v in &l.variables {
            listas += &format!("    {{ \"{}\", \"{}\", \"{}\" }},\n", v.nombre, v.valor.tipo_iec(), v.comentario);
        }
        listas += "  } },\n";
    }
    Ok(include_str!("ngvl.lua").replace("@PUERTO@", &cfg.puerto.to_string()).replace("@LISTAS@", &listas))
}

/// Telegrama decodificado, para pruebas y diagnóstico.
#[derive(Clone, Debug, PartialEq)]
pub struct Telegrama {
    pub id_lista: u16,
    pub subindice: u16,
    pub variables: u16,
    pub contador: u16,
    pub flags: u8,
    pub checksum: u8,
    pub datos: Vec<u8>,
}

/// Comprueba identidad y longitud. No interpreta el campo ID, Flags ni Checksum.
pub fn decodificar(b: &[u8]) -> Result<Telegrama, String> {
    if b.len() < CABECERA {
        return Err(format!("NGVL: telegrama de {} bytes; la cabecera ocupa {CABECERA}", b.len()));
    }
    if b[..4] != IDENTIDAD {
        return Err("NGVL: identidad de protocolo desconocida".into());
    }
    let u16_en = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let longitud = usize::from(u16_en(14));
    if longitud != b.len() {
        return Err(format!("NGVL: longitud declarada {longitud}, recibida {}", b.len()));
    }
    Ok(Telegrama {
        id_lista: u16_en(8),
        subindice: u16_en(10),
        variables: u16_en(12),
        contador: u16_en(16),
        flags: b[18],
        checksum: b[19],
        datos: b[CABECERA..].to_vec(),
    })
}
