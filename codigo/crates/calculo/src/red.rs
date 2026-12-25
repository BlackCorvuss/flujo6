//! Validación del caso y modelo de red en p.u.
use std::collections::HashMap;

use modelo::{Caso, ErrorFlujo, TipoBus};

use crate::complejo::Complejo;

/// Admitancias de una rama (modelo de MATPOWER, transformador en el lado "desde").
pub struct AdmRama {
    pub desde: usize,
    pub hasta: usize,
    pub yff: Complejo,
    pub yft: Complejo,
    pub ytf: Complejo,
    pub ytt: Complejo,
}

/// Suma de los generadores de un bus, en p.u.
#[derive(Clone, Copy, Debug, Default)]
pub struct GenBus {
    pub p: f64,
    pub vref: f64,
    pub qmin: f64,
    pub qmax: f64,
    pub pmin: f64,
    pub pmax: f64,
}

pub struct Red {
    pub ybus: Vec<Vec<Complejo>>,
    /// En el orden del caso; `None` si está fuera de servicio.
    pub ramas: Vec<Option<AdmRama>>,
    /// Un elemento por bus; `None` si no tiene generadores.
    pub gen: Vec<Option<GenBus>>,
    pub ids: Vec<u32>,
}

fn invalido<T>(mensaje: String) -> Result<T, ErrorFlujo> {
    Err(ErrorFlujo::CasoInvalido { mensaje })
}

fn finitos(que: &str, valores: &[(&str, f64)]) -> Result<(), ErrorFlujo> {
    match valores.iter().find(|(_, v)| !v.is_finite()) {
        Some((campo, _)) => invalido(format!("{que}: {campo} no es un número finito")),
        None => Ok(()),
    }
}

fn ordenados(que: &str, magnitud: &str, min: f64, max: f64) -> Result<(), ErrorFlujo> {
    if min > max {
        return invalido(format!("{que}: el mínimo de {magnitud} supera al máximo"));
    }
    Ok(())
}

impl Red {
    /// Valida el caso y construye la red.
    pub fn nueva(caso: &Caso) -> Result<Self, ErrorFlujo> {
        finitos("caso", &[("base_mva", caso.base_mva), ("base_kv", caso.base_kv)])?;
        if caso.base_mva <= 0.0 || caso.base_kv <= 0.0 {
            return invalido("las bases de potencia y tensión deben ser positivas".into());
        }
        let indice = validar_buses(caso)?;
        let gen = agrupar_generadores(caso, &indice)?;

        let n = caso.buses.len();
        let mut ybus = vec![vec![Complejo::default(); n]; n];
        for (i, b) in caso.buses.iter().enumerate() {
            ybus[i][i] = Complejo::new(b.gs_mw, b.bs_mvar).escala(1.0 / caso.base_mva);
        }
        let mut ramas = Vec::with_capacity(caso.ramas.len());
        for r in &caso.ramas {
            let que = format!("rama {}-{}", r.desde, r.hasta);
            finitos(
                &que,
                &[
                    ("r_pu", r.r_pu),
                    ("x_pu", r.x_pu),
                    ("b_pu", r.b_pu),
                    ("limite_mva", r.limite_mva),
                    ("tap", r.tap),
                    ("desfase_deg", r.desfase_deg),
                ],
            )?;
            let (Some(&f), Some(&t)) = (indice.get(&r.desde), indice.get(&r.hasta)) else {
                return invalido(format!("{que}: conecta con un bus inexistente"));
            };
            if f == t {
                return invalido(format!("{que}: ambos extremos son el mismo bus"));
            }
            if r.tap < 0.0 || r.limite_mva < 0.0 {
                return invalido(format!("{que}: la toma y el límite no pueden ser negativos"));
            }
            let ys = Complejo::new(1.0, 0.0) / Complejo::new(r.r_pu, r.x_pu);
            if !ys.es_finito() {
                return invalido(format!("{que}: impedancia serie nula"));
            }
            if !r.en_servicio {
                ramas.push(None);
                continue;
            }
            let tap = if r.tap == 0.0 { 1.0 } else { r.tap };
            let desfase = r.desfase_deg.to_radians();
            let ytt = ys + Complejo::new(0.0, r.b_pu / 2.0);
            let a = AdmRama {
                desde: f,
                hasta: t,
                yff: ytt.escala(1.0 / (tap * tap)),
                yft: -ys / Complejo::polar(tap, -desfase),
                ytf: -ys / Complejo::polar(tap, desfase),
                ytt,
            };
            if ![a.yff, a.yft, a.ytf, a.ytt].iter().all(|y| y.es_finito()) {
                return invalido(format!("{que}: la toma produce admitancias no finitas"));
            }
            ybus[f][f] += a.yff;
            ybus[f][t] += a.yft;
            ybus[t][f] += a.ytf;
            ybus[t][t] += a.ytt;
            ramas.push(Some(a));
        }

        let red = Self { ybus, ramas, gen, ids: caso.buses.iter().map(|b| b.id).collect() };
        red.comprobar_conexion(caso)?;
        Ok(red)
    }

    fn comprobar_conexion(&self, caso: &Caso) -> Result<(), ErrorFlujo> {
        let n = self.ids.len();
        let mut vecinos = vec![Vec::new(); n];
        for r in self.ramas.iter().flatten() {
            vecinos[r.desde].push(r.hasta);
            vecinos[r.hasta].push(r.desde);
        }
        let mut visto = vec![false; n];
        let mut pila: Vec<usize> =
            (0..n).filter(|&i| caso.buses[i].tipo == TipoBus::Slack).collect();
        while let Some(i) = pila.pop() {
            if !std::mem::replace(&mut visto[i], true) {
                pila.extend(&vecinos[i]);
            }
        }
        let aislados: Vec<String> =
            (0..n).filter(|&i| !visto[i]).map(|i| self.ids[i].to_string()).collect();
        if !aislados.is_empty() {
            return invalido(format!("buses sin conexión con el slack: {}", aislados.join(", ")));
        }
        Ok(())
    }
}

fn validar_buses(caso: &Caso) -> Result<HashMap<u32, usize>, ErrorFlujo> {
    let mut indice = HashMap::new();
    for (i, b) in caso.buses.iter().enumerate() {
        let que = format!("bus {}", b.id);
        if indice.insert(b.id, i).is_some() {
            return invalido(format!("{que}: identificador repetido"));
        }
        finitos(
            &que,
            &[
                ("pd_mw", b.pd_mw),
                ("qd_mvar", b.qd_mvar),
                ("gs_mw", b.gs_mw),
                ("bs_mvar", b.bs_mvar),
                ("v_ini_pu", b.v_ini_pu),
                ("ang_ini_deg", b.ang_ini_deg),
                ("vmin_pu", b.vmin_pu),
                ("vmax_pu", b.vmax_pu),
            ],
        )?;
        if b.v_ini_pu <= 0.0 {
            return invalido(format!("{que}: la tensión inicial debe ser positiva"));
        }
        ordenados(&que, "tensión", b.vmin_pu, b.vmax_pu)?;
    }
    let slacks = caso.buses.iter().filter(|b| b.tipo == TipoBus::Slack).count();
    if slacks != 1 {
        return invalido(format!("debe haber exactamente un bus slack (hay {slacks})"));
    }
    Ok(indice)
}

fn agrupar_generadores(
    caso: &Caso,
    indice: &HashMap<u32, usize>,
) -> Result<Vec<Option<GenBus>>, ErrorFlujo> {
    let mut gen: Vec<Option<GenBus>> = vec![None; caso.buses.len()];
    for g in &caso.generadores {
        let que = format!("generador del bus {}", g.bus);
        finitos(
            &que,
            &[
                ("pg_mw", g.pg_mw),
                ("vg_pu", g.vg_pu),
                ("qmin_mvar", g.qmin_mvar),
                ("qmax_mvar", g.qmax_mvar),
                ("pmin_mw", g.pmin_mw),
                ("pmax_mw", g.pmax_mw),
            ],
        )?;
        let Some(&i) = indice.get(&g.bus) else {
            return invalido(format!("{que}: el bus no existe"));
        };
        if caso.buses[i].tipo == TipoBus::PQ {
            return invalido(format!("{que}: el bus es PQ y el generador no tiene Q programada"));
        }
        if g.vg_pu <= 0.0 {
            return invalido(format!("{que}: la consigna de tensión debe ser positiva"));
        }
        ordenados(&que, "Q", g.qmin_mvar, g.qmax_mvar)?;
        ordenados(&que, "P", g.pmin_mw, g.pmax_mw)?;
        let s = gen[i].get_or_insert(GenBus { vref: g.vg_pu, ..Default::default() });
        if s.vref != g.vg_pu {
            return invalido(format!("{que}: hay consignas de tensión distintas en el mismo bus"));
        }
        s.p += g.pg_mw / caso.base_mva;
        s.qmin += g.qmin_mvar / caso.base_mva;
        s.qmax += g.qmax_mvar / caso.base_mva;
        s.pmin += g.pmin_mw / caso.base_mva;
        s.pmax += g.pmax_mw / caso.base_mva;
    }
    for (b, g) in caso.buses.iter().zip(&gen) {
        if b.tipo != TipoBus::PQ && g.is_none() {
            return invalido(format!("bus {}: es {:?} y no tiene generador", b.id, b.tipo));
        }
    }
    Ok(gen)
}
