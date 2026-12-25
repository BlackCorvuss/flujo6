//! Validación de la configuración y parte fija de los mensajes.
use crate::trama::{ethernet, Enlace, Pdu};
use crate::{ber, ConfigGoose};
use modelo::{Caso, Solucion};

/// Dato del dataset: MMXU, objeto y atributo que lo publican.
pub(crate) struct Entrada {
    pub ln: usize,
    pub objeto: &'static str,
    pub atributo: &'static str,
}

pub(crate) struct Mensaje {
    pub bloque: &'static str,
    pub dataset: &'static str,
    pub gocb_ref: String,
    pub dat_set: String,
    pub go_id: String,
    pub enlace: Enlace,
    pub entradas: Vec<Entrada>,
}

impl Mensaje {
    pub fn trama(
        &self,
        conf_rev: u32,
        ttl_ms: u32,
        t: [u8; 8],
        st_num: u32,
        sq_num: u32,
        datos: &[u8],
    ) -> Result<Vec<u8>, String> {
        let pdu = Pdu {
            gocb_ref: &self.gocb_ref,
            ttl_ms,
            dat_set: &self.dat_set,
            go_id: &self.go_id,
            t,
            st_num,
            sq_num,
            conf_rev,
            entradas: self.entradas.len() as u32,
            datos,
        };
        ethernet(&self.enlace, &pdu.codificar())
    }
}

/// Todo lo que no cambia entre publicaciones.
pub(crate) struct Plan {
    /// Buses, ramas y, si el caso tiene enlace, HVDC.
    pub mensajes: Vec<Mensaje>,
    base_kv: f64,
    ids_buses: Vec<u32>,
    extremos: Vec<(u32, u32)>,
    extremos_hvdc: Option<(u32, u32)>,
}

impl Plan {
    pub fn nuevo(cfg: &ConfigGoose, caso: &Caso) -> Result<Self, String> {
        validar_nombres(cfg)?;
        let origen = mac(&cfg.mac_origen, "mac_origen")?;
        if origen[0] & 1 != 0 || origen == [0; 6] {
            return Err(format!("mac_origen debe ser unicast y no nula: {}", cfg.mac_origen));
        }
        let mac_buses = mac_goose(&cfg.mac_buses, "mac_buses")?;
        let mac_ramas = mac_goose(&cfg.mac_ramas, "mac_ramas")?;
        let mac_hvdc = mac_goose(&cfg.mac_hvdc, "mac_hvdc")?;
        let appids =
            [("appid_buses", cfg.appid_buses), ("appid_ramas", cfg.appid_ramas), ("appid_hvdc", cfg.appid_hvdc)];
        for (i, &(campo, a)) in appids.iter().enumerate() {
            if !matches!(a, 0x0001..=0x3FFF | 0x8000..=0xBFFF) {
                return Err(format!("{campo} = 0x{a:04X} fuera de 0x0001-0x3FFF y 0x8000-0xBFFF"));
            }
            if let Some((otro, _)) = appids[..i].iter().find(|(_, b)| *b == a) {
                return Err(format!("{otro} y {campo} deben ser distintos"));
            }
        }
        if cfg.vlan_id > 4095 {
            return Err(format!("vlan_id = {} supera 4095", cfg.vlan_id));
        }
        if cfg.vlan_prioridad > 7 {
            return Err(format!("vlan_prioridad = {} supera 7", cfg.vlan_prioridad));
        }
        if cfg.conf_rev == 0 {
            return Err("conf_rev debe ser mayor que 0".into());
        }
        if cfg.t_min_ms == 0 || cfg.t_min_ms > cfg.t_max_ms {
            return Err("Debe cumplirse 0 < t_min_ms <= t_max_ms".into());
        }
        // timeAllowedtoLive (2 x intervalo) viaja como entero de 32 bits.
        if cfg.t_max_ms > u64::from(u32::MAX / 2) {
            return Err(format!("t_max_ms = {} es demasiado grande", cfg.t_max_ms));
        }
        if !(caso.base_kv.is_finite() && caso.base_kv > 0.0) {
            return Err("base_kv del caso debe ser finita y mayor que 0".into());
        }
        if caso.buses.is_empty() || caso.ramas.is_empty() {
            return Err("El caso necesita al menos un bus y una rama para publicar".into());
        }

        let n = caso.buses.len();
        let mut ent_buses = Vec::with_capacity(4 * n);
        for ln in 1..=n {
            ent_buses.push(Entrada { ln, objeto: "PhV.phsA", atributo: "cVal.mag.f" });
            ent_buses.push(Entrada { ln, objeto: "PhV.phsA", atributo: "cVal.ang.f" });
            ent_buses.extend(potencias(ln));
        }
        // Un MMXU por extremo, a continuación de los de buses.
        let fin_ramas = n + 2 * caso.ramas.len();
        let ent_ramas = (n + 1..=fin_ramas).flat_map(potencias).collect();

        let vlan = cfg.usar_vlan.then_some((cfg.vlan_prioridad, cfg.vlan_id));
        let mensaje = |bloque, dataset, sufijo, destino, appid, entradas| {
            let dominio = format!("{}{}", cfg.ied, cfg.ld);
            Mensaje {
                bloque,
                dataset,
                gocb_ref: format!("{dominio}/LLN0$GO${bloque}"),
                dat_set: format!("{dominio}/LLN0${dataset}"),
                go_id: format!("{}_{sufijo}", cfg.ied),
                enlace: Enlace { destino, origen, vlan, appid },
                entradas,
            }
        };
        let mut mensajes = vec![
            mensaje("gcbBuses", "dsBuses", "BUSES", mac_buses, cfg.appid_buses, ent_buses),
            mensaje("gcbRamas", "dsRamas", "RAMAS", mac_ramas, cfg.appid_ramas, ent_ramas),
        ];
        if caso.hvdc.is_some() {
            let ent_hvdc = (fin_ramas + 1..=fin_ramas + 2).flat_map(potencias).collect();
            mensajes.push(mensaje("gcbHvdc", "dsHvdc", "HVDC", mac_hvdc, cfg.appid_hvdc, ent_hvdc));
        }
        let plan = Self {
            mensajes,
            base_kv: caso.base_kv,
            ids_buses: caso.buses.iter().map(|b| b.id).collect(),
            extremos: caso.ramas.iter().map(|r| (r.desde, r.hasta)).collect(),
            extremos_hvdc: caso.hvdc.as_ref().map(|h| (h.desde, h.hasta)),
        };
        // Tamaño en el peor caso: todos los contadores con su longitud máxima.
        for m in &plan.mensajes {
            let datos = codificar_datos(&vec![0.0; m.entradas.len()])?;
            m.trama(cfg.conf_rev, u32::MAX, [0; 8], u32::MAX, u32::MAX, &datos)
                .map_err(|e| format!("{}: {e}", m.bloque))?;
        }
        Ok(plan)
    }

    /// allData de cada mensaje, en el orden de docs/contratos.md.
    pub fn datos(&self, s: &Solucion) -> Result<Vec<Vec<u8>>, String> {
        if !s.buses.iter().map(|b| b.id).eq(self.ids_buses.iter().copied()) {
            return Err("Los buses de la solución no coinciden con los del caso".into());
        }
        if !s.ramas.iter().map(|r| (r.desde, r.hasta)).eq(self.extremos.iter().copied()) {
            return Err("Las ramas de la solución no coinciden con las del caso".into());
        }
        if s.hvdc.as_ref().map(|h| (h.desde, h.hasta)) != self.extremos_hvdc {
            return Err("El enlace HVDC de la solución no coincide con el del caso".into());
        }
        let kv_fn = self.base_kv / 3f64.sqrt();
        let buses: Vec<f64> =
            s.buses.iter().flat_map(|b| [b.v_pu * kv_fn, b.ang_deg, b.p_mw, b.q_mvar]).collect();
        let ramas: Vec<f64> = s
            .ramas
            .iter()
            .flat_map(|r| [r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar])
            .collect();
        let mut datos = vec![
            codificar_datos(&buses).map_err(|e| format!("Buses: {e}"))?,
            codificar_datos(&ramas).map_err(|e| format!("Ramas: {e}"))?,
        ];
        if let Some(h) = &s.hvdc {
            let valores = [h.p_desde_mw, h.q_desde_mvar, h.p_hasta_mw, h.q_hasta_mvar];
            datos.push(codificar_datos(&valores).map_err(|e| format!("HVDC: {e}"))?);
        }
        Ok(datos)
    }
}

fn potencias(ln: usize) -> [Entrada; 2] {
    ["TotW", "TotVAr"].map(|objeto| Entrada { ln, objeto, atributo: "mag.f" })
}

fn codificar_datos(valores: &[f64]) -> Result<Vec<u8>, String> {
    let mut salida = Vec::with_capacity(valores.len() * 7);
    for (i, &v) in valores.iter().enumerate() {
        let f = v as f32;
        if !f.is_finite() {
            return Err(format!("el valor {} no es finito o no cabe en FLOAT32 ({v})", i + 1));
        }
        ber::flotante(&mut salida, f);
    }
    Ok(salida)
}

fn validar_nombres(cfg: &ConfigGoose) -> Result<(), String> {
    let cuerpo = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    // SCL reserva "None" como nombre de IED.
    if !cfg.ied.starts_with(|c: char| c.is_ascii_alphabetic()) || !cuerpo(&cfg.ied) || cfg.ied == "None" {
        return Err(format!(
            "ied = \"{}\" no es un nombre SCL válido (letra inicial; después letras, cifras o _)",
            cfg.ied
        ));
    }
    if !cfg.ld.starts_with(|c: char| c.is_ascii_alphanumeric()) || !cuerpo(&cfg.ld) {
        return Err(format!(
            "ld = \"{}\" no es un nombre SCL válido (letra o cifra inicial; después letras, cifras o _)",
            cfg.ld
        ));
    }
    if cfg.ied.len() + cfg.ld.len() > 64 {
        return Err("ied y ld juntos no pueden superar 64 caracteres".into());
    }
    Ok(())
}

/// Admite '-' o ':' como separador.
pub(crate) fn mac(texto: &str, campo: &str) -> Result<[u8; 6], String> {
    let error = || format!("{campo} = \"{texto}\" no es una MAC válida (ejemplo: 01-0C-CD-01-00-01)");
    let separador = if texto.contains(':') { ':' } else { '-' };
    let partes: Vec<&str> = texto.split(separador).collect();
    if partes.len() != 6 {
        return Err(error());
    }
    let mut m = [0; 6];
    for (octeto, parte) in m.iter_mut().zip(partes) {
        if parte.len() != 2 || !parte.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error());
        }
        *octeto = u8::from_str_radix(parte, 16).map_err(|_| error())?;
    }
    Ok(m)
}

fn mac_goose(texto: &str, campo: &str) -> Result<[u8; 6], String> {
    let m = mac(texto, campo)?;
    if m[..4] != [0x01, 0x0C, 0xCD, 0x01] || m[4] > 1 {
        return Err(format!("{campo} = {texto} fuera de 01-0C-CD-01-00-00 a 01-0C-CD-01-01-FF"));
    }
    Ok(m)
}

pub(crate) fn mac_texto(m: &[u8; 6]) -> String {
    m.map(|b| format!("{b:02X}")).join("-")
}
