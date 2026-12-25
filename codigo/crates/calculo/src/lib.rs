//! Flujo de potencia AC por Newton-Raphson.
//!
//! # Límites de Q
//!
//! Con `limites_q`, tras cada solución convergida:
//! 1. Todos los buses PV cuya Q generada excede un límite se fijan a la vez en él y
//!    pasan a PQ.
//! 2. Si no hubo infractores, vuelven a PV los buses fijados en Qmax con V > Vref o en
//!    Qmin con V < Vref.
//! 3. Si hubo cambios se resuelve de nuevo desde la solución anterior.
//!
//! Cada bus puede volver a PV un máximo de `limites::MAX_RETORNOS` veces, lo que impide
//! ciclos infinitos; si se agotan, el bus queda en su límite y se avisa. El slack nunca
//! cambia de tipo: solo se avisa si excede sus límites. Si una de las resoluciones no
//! converge se devuelve el error, no la solución anterior.
//!
//! `max_iteraciones` se aplica a cada resolución; `iteraciones` y el historial las
//! acumulan todas con numeración continua.
mod complejo;
mod hvdc;
mod limites;
mod newton;
mod red;

use complejo::Complejo;
use limites::{conmutar, Control, Limite};
use modelo::{
    Bus, Caso, ErrorFlujo, Generador, Hvdc, Iteracion, Rama, ResBus, ResRama, Solucion, TipoBus,
};
use newton::{inyecciones, no_converge, Estado, Problema};
use red::Red;

pub use hvdc::optimizar_hvdc;

/// Margen mínimo, en p.u., para dar por excedido un límite.
const MARGEN_MIN: f64 = 1e-8;

#[derive(Clone, Copy, Debug)]
pub struct Opciones {
    pub tolerancia_pu: f64,
    /// Máximo de iteraciones de cada resolución de Newton-Raphson.
    pub max_iteraciones: u32,
    pub limites_q: bool,
}
impl Default for Opciones {
    fn default() -> Self {
        Self { tolerancia_pu: 1e-8, max_iteraciones: 20, limites_q: true }
    }
}

/// Sistema de 6 buses de Wood & Wollenberg.
pub fn caso6() -> Caso {
    use TipoBus::{Slack, PQ, PV};
    // id, tipo, carga (MW y MVAr), Vini, Vmax, Vmin
    let buses = [
        (1, Slack, 0.0, 1.05, 1.05, 1.05),
        (2, PV, 0.0, 1.05, 1.05, 1.05),
        (3, PV, 0.0, 1.07, 1.07, 1.07),
        (4, PQ, 70.0, 1.0, 1.05, 0.95),
        (5, PQ, 70.0, 1.0, 1.05, 0.95),
        (6, PQ, 70.0, 1.0, 1.05, 0.95),
    ];
    // bus, Pg, Vg, Pmin, Pmax
    let generadores = [
        (1, 0.0, 1.05, 50.0, 200.0),
        (2, 50.0, 1.05, 37.5, 150.0),
        (3, 60.0, 1.07, 45.0, 180.0),
    ];
    // desde, hasta, r, x, b total, límite
    let ramas = [
        (1, 2, 0.10, 0.20, 0.04, 40.0),
        (1, 4, 0.05, 0.20, 0.04, 60.0),
        (1, 5, 0.08, 0.30, 0.06, 40.0),
        (2, 3, 0.05, 0.25, 0.06, 40.0),
        (2, 4, 0.05, 0.10, 0.02, 60.0),
        (2, 5, 0.10, 0.30, 0.04, 30.0),
        (2, 6, 0.07, 0.20, 0.05, 90.0),
        (3, 5, 0.12, 0.26, 0.05, 70.0),
        (3, 6, 0.02, 0.10, 0.02, 80.0),
        (4, 5, 0.20, 0.40, 0.08, 20.0),
        (5, 6, 0.10, 0.30, 0.06, 40.0),
    ];
    Caso {
        nombre: "Wood & Wollenberg, 6 buses".into(),
        base_mva: 100.0,
        base_kv: 230.0,
        buses: buses
            .map(|(id, tipo, carga, v_ini_pu, vmax_pu, vmin_pu)| Bus {
                id,
                tipo,
                pd_mw: carga,
                qd_mvar: carga,
                gs_mw: 0.0,
                bs_mvar: 0.0,
                v_ini_pu,
                ang_ini_deg: 0.0,
                vmin_pu,
                vmax_pu,
            })
            .into(),
        generadores: generadores
            .map(|(bus, pg_mw, vg_pu, pmin_mw, pmax_mw)| Generador {
                bus,
                pg_mw,
                vg_pu,
                qmin_mvar: -100.0,
                qmax_mvar: 100.0,
                pmin_mw,
                pmax_mw,
            })
            .into(),
        ramas: ramas
            .map(|(desde, hasta, r_pu, x_pu, b_pu, limite_mva)| Rama {
                desde,
                hasta,
                r_pu,
                x_pu,
                b_pu,
                limite_mva,
                tap: 0.0,
                desfase_deg: 0.0,
                en_servicio: true,
            })
            .into(),
        hvdc: None,
    }
}

/// El caso de 6 buses con un enlace HVDC entre los buses 1 y 5.
///
/// El enlace no pertenece al caso publicado. De los 15 pares de buses, el 1-5 es el que más
/// reduce las pérdidas totales; las consignas son las de `optimizar_hvdc`. Los coeficientes de
/// pérdidas (1 % por convertidor a plena carga) y la resistencia son supuestos, no datos de un equipo.
pub fn caso6_hvdc() -> Caso {
    Caso {
        nombre: "Wood & Wollenberg, 6 buses, con HVDC 1-5".into(),
        hvdc: Some(Hvdc {
            desde: 1,
            hasta: 5,
            en_servicio: true,
            nominal_mva: 100.0,
            p_mw: 46.5,
            q_desde_mvar: 0.0,
            q_hasta_mvar: 61.0,
            perd_a: 0.003,
            perd_b: 0.003,
            perd_c: 0.004,
            r_pu: 0.02,
        }),
        ..caso6()
    }
}

/// Resuelve el flujo de potencia. Solo devuelve soluciones convergidas y finitas.
///
/// Los generadores de un mismo bus se suman (deben compartir consigna de tensión).
/// `perdidas_mvar` es la Q neta absorbida por las ramas, incluida su capacitancia, y
/// puede ser negativa. Los shunts de bus no cuentan como pérdidas.
///
/// Si hay HVDC en servicio, sus pérdidas dependen de la tensión: se alterna entre la red de
/// alterna y el enlace hasta que las inyecciones no cambian más que la tolerancia.
pub fn resolver(caso: &Caso, op: &Opciones) -> Result<Solucion, ErrorFlujo> {
    hvdc::resolver(caso, op)
}

/// Red de alterna, sin tener en cuenta `caso.hvdc`.
fn resolver_ca(caso: &Caso, op: &Opciones) -> Result<Solucion, ErrorFlujo> {
    if !op.tolerancia_pu.is_finite() || op.tolerancia_pu <= 0.0 {
        return Err(ErrorFlujo::CasoInvalido {
            mensaje: "la tolerancia debe ser finita y positiva".into(),
        });
    }
    let red = Red::nueva(caso)?;
    let n = caso.buses.len();
    let base = caso.base_mva;
    let margen = op.tolerancia_pu.max(MARGEN_MIN);

    let mut control: Vec<Control> = caso.buses.iter().map(|b| Control::nuevo(b.tipo)).collect();
    let mut estado = Estado {
        v: caso.buses.iter().zip(&red.gen).map(|(b, g)| g.map_or(b.v_ini_pu, |g| g.vref)).collect(),
        ang: caso.buses.iter().map(|b| b.ang_ini_deg.to_radians()).collect(),
    };
    let qd: Vec<f64> = caso.buses.iter().map(|b| b.qd_mvar / base).collect();
    let p_esp: Vec<f64> =
        caso.buses.iter().zip(&red.gen).map(|(b, g)| g.map_or(0.0, |g| g.p) - b.pd_mw / base).collect();
    let mut historial: Vec<Iteracion> = Vec::new();

    let (desajuste_pu, qg) = loop {
        let tipos: Vec<TipoBus> = control.iter().map(|c| c.tipo).collect();
        let q_esp: Vec<f64> = (0..n)
            .map(|i| match (control[i].fijado, red.gen[i]) {
                (Some(Limite::Max), Some(g)) => g.qmax - qd[i],
                (Some(Limite::Min), Some(g)) => g.qmin - qd[i],
                _ => -qd[i],
            })
            .collect();
        let problema = Problema {
            ybus: &red.ybus,
            ids: &red.ids,
            tipos: &tipos,
            p_esp: &p_esp,
            q_esp: &q_esp,
        };
        let desajuste = problema.resolver(&mut estado, op, &mut historial)?;
        // Donde Q es dato se usa el dato; en slack y PV, la Q calculada.
        let s = inyecciones(&red.ybus, &estado);
        let qg: Vec<f64> = (0..n)
            .map(|i| if tipos[i] == TipoBus::PQ { q_esp[i] } else { s[i].im } + qd[i])
            .collect();
        if !op.limites_q || !conmutar(&mut control, &red.gen, &qg, &estado.v, margen) {
            break (desajuste, qg);
        }
        for (i, c) in control.iter().enumerate() {
            if let (TipoBus::PV, Some(g)) = (c.tipo, red.gen[i]) {
                estado.v[i] = g.vref;
            }
        }
    };

    let s = inyecciones(&red.ybus, &estado);
    let buses: Vec<ResBus> = caso
        .buses
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let pg_mw = match (b.tipo, red.gen[i]) {
                (TipoBus::Slack, _) => s[i].re * base + b.pd_mw,
                (_, Some(g)) => g.p * base,
                _ => 0.0,
            };
            let qg_mvar = if red.gen[i].is_some() { qg[i] * base } else { 0.0 };
            ResBus {
                id: b.id,
                tipo: b.tipo,
                tipo_efectivo: control[i].tipo,
                v_pu: estado.v[i],
                ang_deg: normalizar_grados(estado.ang[i].to_degrees()),
                pg_mw,
                qg_mvar,
                pd_mw: b.pd_mw,
                qd_mvar: b.qd_mvar,
                p_mw: pg_mw - b.pd_mw,
                q_mvar: qg_mvar - b.qd_mvar,
            }
        })
        .collect();
    let ramas = flujos(caso, &red, &estado);

    let mut sol = Solucion {
        iteraciones: historial.last().map_or(0, |h| h.n),
        desajuste_pu,
        historial,
        perdidas_mw: ramas.iter().map(|r| r.perdidas_mw).sum(),
        perdidas_mvar: ramas.iter().map(|r| r.q_desde_mvar + r.q_hasta_mvar).sum(),
        buses,
        ramas,
        hvdc: None,
        avisos: Vec::new(),
    };
    if !es_finita(&sol) {
        return Err(no_converge(sol.iteraciones, (f64::INFINITY, red.ids[0]), sol.historial));
    }
    sol.avisos = avisos(caso, &red, &control, &sol, margen);
    Ok(sol)
}

/// Lleva el ángulo a (-180, 180] sin tocar los que ya están en el intervalo.
fn normalizar_grados(a: f64) -> f64 {
    if a > -180.0 && a <= 180.0 {
        a
    } else {
        180.0 - (180.0 - a).rem_euclid(360.0)
    }
}

fn flujos(caso: &Caso, red: &Red, e: &Estado) -> Vec<ResRama> {
    caso.ramas
        .iter()
        .zip(&red.ramas)
        .map(|(r, adm)| {
            let (sf, st) = adm.as_ref().map_or_else(Default::default, |a| {
                let (vf, vt) = (e.tension(a.desde), e.tension(a.hasta));
                let sf: Complejo = vf * (a.yff * vf + a.yft * vt).conj();
                let st: Complejo = vt * (a.ytf * vf + a.ytt * vt).conj();
                (sf.escala(caso.base_mva), st.escala(caso.base_mva))
            });
            let carga_pct = if r.limite_mva > 0.0 {
                100.0 * sf.modulo().max(st.modulo()) / r.limite_mva
            } else {
                0.0
            };
            ResRama {
                desde: r.desde,
                hasta: r.hasta,
                p_desde_mw: sf.re,
                q_desde_mvar: sf.im,
                p_hasta_mw: st.re,
                q_hasta_mvar: st.im,
                perdidas_mw: sf.re + st.re,
                carga_pct,
            }
        })
        .collect()
}

fn es_finita(s: &Solucion) -> bool {
    let buses = s.buses.iter().flat_map(|b| [b.v_pu, b.ang_deg, b.pg_mw, b.qg_mvar, b.p_mw, b.q_mvar]);
    let ramas = s.ramas.iter().flat_map(|r| {
        [r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar, r.perdidas_mw, r.carga_pct]
    });
    buses.chain(ramas).chain([s.perdidas_mw, s.perdidas_mvar]).all(f64::is_finite)
}

fn avisos(caso: &Caso, red: &Red, control: &[Control], sol: &Solucion, margen: f64) -> Vec<String> {
    let base = caso.base_mva;
    let mut avisos = Vec::new();
    for (i, (b, r)) in caso.buses.iter().zip(&sol.buses).enumerate() {
        let fuera = |x: f64, min: f64, max: f64| x < min - margen || x > max + margen;
        if let Some(g) = red.gen[i] {
            if let Some(limite) = control[i].fijado {
                let cual = if limite == Limite::Max { "máximo" } else { "mínimo" };
                avisos.push(format!(
                    "Bus {}: Q fijada en su límite {cual} ({:.2} MVAr); V = {:.4} p.u. (consigna {:.4})",
                    b.id, r.qg_mvar, r.v_pu, g.vref
                ));
                if control[i].debe_volver(r.v_pu, g.vref, margen) {
                    avisos.push(format!(
                        "Bus {}: la conmutación PV/PQ oscila; se dejó fijado en el límite",
                        b.id
                    ));
                }
            } else if fuera(r.qg_mvar / base, g.qmin, g.qmax) {
                avisos.push(format!(
                    "Bus {} ({:?}): Q generada {:.2} MVAr fuera de límites [{:.2}, {:.2}]",
                    b.id, b.tipo, r.qg_mvar, g.qmin * base, g.qmax * base
                ));
            }
            if fuera(r.pg_mw / base, g.pmin, g.pmax) {
                avisos.push(format!(
                    "Bus {} ({:?}): P generada {:.2} MW fuera de límites [{:.2}, {:.2}]",
                    b.id, b.tipo, r.pg_mw, g.pmin * base, g.pmax * base
                ));
            }
        }
        if b.tipo == TipoBus::PQ && fuera(r.v_pu, b.vmin_pu, b.vmax_pu) {
            avisos.push(format!(
                "Bus {}: tensión {:.4} p.u. fuera de la banda [{:.3}, {:.3}]",
                b.id, r.v_pu, b.vmin_pu, b.vmax_pu
            ));
        }
    }
    for (r, rama) in sol.ramas.iter().zip(&caso.ramas) {
        if r.carga_pct > 100.0 * (1.0 + margen) {
            avisos.push(format!(
                "Rama {}-{}: sobrecarga, {:.1} % de {:.1} MVA",
                r.desde, r.hasta, r.carga_pct, rama.limite_mva
            ));
        }
    }
    avisos
}
