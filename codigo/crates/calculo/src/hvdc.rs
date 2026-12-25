//! Enlace HVDC punto a punto: acoplamiento con la red de alterna y ajuste de consignas.
use modelo::{Caso, ErrorFlujo, Hvdc, Iteracion, ResHvdc, Solucion, TipoBus};

use crate::{newton::no_converge, resolver_ca, Opciones};

/// Rondas entre la red de alterna y el enlace. Con pérdidas razonables bastan 3 o 4.
const MAX_RONDAS: usize = 20;

fn validar(h: &Hvdc, caso: &Caso) -> Result<(usize, usize), ErrorFlujo> {
    let mal = |m: String| ErrorFlujo::CasoInvalido { mensaje: format!("HVDC: {m}") };
    let pos = |id: u32| {
        caso.buses.iter().position(|b| b.id == id).ok_or_else(|| mal(format!("no existe el bus {id}")))
    };
    let (i, j) = (pos(h.desde)?, pos(h.hasta)?);
    if i == j {
        return Err(mal("los dos extremos están en el mismo bus".into()));
    }
    if !(h.nominal_mva.is_finite() && h.nominal_mva > 0.0) {
        return Err(mal("la potencia nominal debe ser positiva".into()));
    }
    if ![h.p_mw, h.q_desde_mvar, h.q_hasta_mvar].iter().all(|x| x.is_finite()) {
        return Err(mal("las consignas deben ser finitas".into()));
    }
    if ![h.perd_a, h.perd_b, h.perd_c, h.r_pu].iter().all(|x| x.is_finite() && *x >= 0.0) {
        return Err(mal("los coeficientes de pérdidas no pueden ser negativos".into()));
    }
    // Con más de un 25 % de caída en la línea, el modelo (tensión de continua ~1 p.u.) no vale.
    if h.r_pu * h.p_mw.abs() / caso.base_mva > 0.25 {
        return Err(mal(format!("la línea de continua no puede transportar {:.0} MW", h.p_mw)));
    }
    Ok((i, j))
}

/// Estado del enlace con las tensiones dadas en sus extremos.
fn enlace(h: &Hvdc, base: f64, vi: f64, vj: f64) -> ResHvdc {
    let convertidor = |p: f64, q: f64, v: f64| {
        let i = p.hypot(q) / v / h.nominal_mva;
        (i, h.nominal_mva * (h.perd_a + h.perd_b * i + h.perd_c * i * i))
    };
    let (i1, l1) = convertidor(h.p_mw, h.q_desde_mvar, vi);
    // Potencia en continua en "desde", con la tensión de continua a 1 p.u. en ese extremo.
    let pcc = h.p_mw - l1;
    let linea = h.r_pu * pcc * pcc / base;
    // El convertidor "hasta" entrega lo que queda tras sus pérdidas, que dependen de lo que
    // entrega. Contracción: la derivada de las pérdidas es mucho menor que 1.
    let mut entrega = pcc - linea;
    let (mut i2, mut l2) = (0.0, 0.0);
    for _ in 0..50 {
        (i2, l2) = convertidor(entrega, h.q_hasta_mvar, vj);
        let nueva = pcc - linea - l2;
        let fin = (nueva - entrega).abs() < 1e-12;
        entrega = nueva;
        if fin {
            break;
        }
    }
    ResHvdc {
        desde: h.desde,
        hasta: h.hasta,
        en_servicio: true,
        p_desde_mw: h.p_mw,
        q_desde_mvar: 0.0 - h.q_desde_mvar,
        p_hasta_mw: -entrega,
        q_hasta_mvar: 0.0 - h.q_hasta_mvar,
        perdidas_desde_mw: l1,
        perdidas_linea_mw: linea,
        perdidas_hasta_mw: l2,
        perdidas_mw: l1 + linea + l2,
        carga_pct: 100.0 * i1.max(i2),
    }
}

pub fn resolver(caso: &Caso, op: &Opciones) -> Result<Solucion, ErrorFlujo> {
    let Some(h) = &caso.hvdc else { return resolver_ca(caso, op) };
    let (i, j) = validar(h, caso)?;
    if !h.en_servicio {
        let mut s = resolver_ca(caso, op)?;
        s.hvdc = Some(ResHvdc {
            desde: h.desde,
            hasta: h.hasta,
            en_servicio: false,
            p_desde_mw: 0.0,
            q_desde_mvar: 0.0,
            p_hasta_mw: 0.0,
            q_hasta_mvar: 0.0,
            perdidas_desde_mw: 0.0,
            perdidas_linea_mw: 0.0,
            perdidas_hasta_mw: 0.0,
            perdidas_mw: 0.0,
            carga_pct: 0.0,
        });
        return Ok(s);
    }
    // Para la red de alterna, el enlace es una carga adicional en cada extremo.
    let mut red = caso.clone();
    red.hvdc = None;
    let mut historial: Vec<Iteracion> = Vec::new();
    let mut e = enlace(h, caso.base_mva, red.buses[i].v_ini_pu, red.buses[j].v_ini_pu);
    let mut cambio = f64::INFINITY;
    for _ in 0..MAX_RONDAS {
        if ![e.p_hasta_mw, e.perdidas_mw].iter().all(|x| x.is_finite()) {
            break;
        }
        for (k, p, q) in [(i, e.p_desde_mw, e.q_desde_mvar), (j, e.p_hasta_mw, e.q_hasta_mvar)] {
            red.buses[k].pd_mw = caso.buses[k].pd_mw + p;
            red.buses[k].qd_mvar = caso.buses[k].qd_mvar + q;
        }
        let mut s = match resolver_ca(&red, op) {
            Ok(s) => s,
            Err(err) => return Err(acumular(err, historial)),
        };
        numerar(&mut historial, std::mem::take(&mut s.historial));
        let nuevo = enlace(h, caso.base_mva, s.buses[i].v_pu, s.buses[j].v_pu);
        cambio = (nuevo.p_hasta_mw - e.p_hasta_mw).abs() / caso.base_mva;
        if cambio < op.tolerancia_pu {
            return Ok(completar(s, caso, h, e, (i, j), historial));
        }
        for (b, r) in red.buses.iter_mut().zip(&s.buses) {
            (b.v_ini_pu, b.ang_ini_deg) = (r.v_pu, r.ang_deg);
        }
        e = nuevo;
    }
    Err(no_converge(historial.last().map_or(0, |x| x.n), (cambio, h.hasta), historial))
}

/// Añade iteraciones con numeración continua. La primera de cada ronda posterior evalúa el
/// punto de partida, así que cuenta como una iteración más.
fn numerar(total: &mut Vec<Iteracion>, ronda: Vec<Iteracion>) {
    let desfase = total.last().map_or(0, |x| x.n + 1);
    total.extend(ronda.into_iter().map(|x| Iteracion { n: x.n + desfase, ..x }));
}

fn acumular(e: ErrorFlujo, mut previo: Vec<Iteracion>) -> ErrorFlujo {
    match e {
        ErrorFlujo::NoConverge { desajuste_pu, bus, historial, .. } => {
            numerar(&mut previo, historial);
            let iteraciones = previo.last().map_or(0, |x| x.n);
            ErrorFlujo::NoConverge { iteraciones, desajuste_pu, bus, historial: previo }
        }
        ErrorFlujo::JacobianoSingular { historial, .. } => {
            numerar(&mut previo, historial);
            ErrorFlujo::JacobianoSingular { iteraciones: previo.last().map_or(0, |x| x.n), historial: previo }
        }
        e => e,
    }
}

fn completar(
    mut s: Solucion,
    caso: &Caso,
    h: &Hvdc,
    e: ResHvdc,
    (i, j): (usize, usize),
    historial: Vec<Iteracion>,
) -> Solucion {
    for k in [i, j] {
        s.buses[k].pd_mw = caso.buses[k].pd_mw;
        s.buses[k].qd_mvar = caso.buses[k].qd_mvar;
    }
    s.iteraciones = historial.last().map_or(0, |x| x.n);
    s.historial = historial;
    s.perdidas_mw += e.perdidas_mw;
    if e.carga_pct > 100.0 + 1e-6 {
        s.avisos.push(format!(
            "HVDC {}-{}: convertidor al {:.1} % de {:.1} MVA",
            h.desde, h.hasta, e.carga_pct, h.nominal_mva
        ));
    }
    s.hvdc = Some(e);
    s
}

/// Suma de excesos sobre los límites de tensión, líneas, slack y convertidores, en p.u.
fn excesos(caso: &Caso, s: &Solucion) -> f64 {
    let fuera = |x: f64, min: f64, max: f64| (min - x).max(x - max).max(0.0);
    let mut t = 0.0;
    for (b, r) in caso.buses.iter().zip(&s.buses) {
        if b.tipo == TipoBus::PQ {
            t += fuera(r.v_pu, b.vmin_pu, b.vmax_pu);
        }
        if b.tipo == TipoBus::Slack {
            let g = caso.generadores.iter().filter(|g| g.bus == b.id);
            let (mut p, mut q) = ((0.0, 0.0), (0.0, 0.0));
            for g in g {
                p = (p.0 + g.pmin_mw, p.1 + g.pmax_mw);
                q = (q.0 + g.qmin_mvar, q.1 + g.qmax_mvar);
            }
            t += (fuera(r.pg_mw, p.0, p.1) + fuera(r.qg_mvar, q.0, q.1)) / caso.base_mva;
        }
    }
    t += s.ramas.iter().map(|r| (r.carga_pct - 100.0).max(0.0) / 100.0).sum::<f64>();
    t + s.hvdc.as_ref().map_or(0.0, |h| (h.carga_pct - 100.0).max(0.0) / 100.0)
}

/// Busca las consignas P y Q que minimizan las pérdidas totales sin incumplir límites; si no se
/// pueden cumplir todos, reduce primero el incumplimiento. Devuelve el enlace en servicio.
///
/// Búsqueda por patrones con paso decreciente sobre una rejilla de 0,1 MW: encuentra un mínimo
/// local desde varios puntos de partida, no demuestra que sea el global.
pub fn optimizar_hvdc(caso: &Caso, op: &Opciones) -> Result<Hvdc, ErrorFlujo> {
    let Some(h) = &caso.hvdc else {
        return Err(ErrorFlujo::CasoInvalido { mensaje: "el caso no tiene enlace HVDC".into() });
    };
    validar(h, caso)?;
    let mut c = caso.clone();
    let con = |x: [i64; 3]| Hvdc {
        en_servicio: true,
        p_mw: x[0] as f64 / 10.0,
        q_desde_mvar: x[1] as f64 / 10.0,
        q_hasta_mvar: x[2] as f64 / 10.0,
        ..h.clone()
    };
    let mut coste = |x: [i64; 3]| -> f64 {
        c.hvdc = Some(con(x));
        // 1e4 MW por p.u. de exceso: cumplir los límites va antes que ahorrar.
        // La potencia de consigna tampoco debe pasar de la nominal, aunque la tensión lo permita.
        let s_max = [x[1], x[2]].map(|q| (x[0] as f64).hypot(q as f64) / 10.0 / h.nominal_mva);
        let exceso: f64 = s_max.iter().map(|s| (s - 1.0).max(0.0)).sum();
        resolver(&c, op).map_or(f64::INFINITY, |s| s.perdidas_mw + 1e4 * (excesos(caso, &s) + exceso))
    };
    let decimas = |x: f64| (x * 10.0).round() as i64;
    let sn = decimas(h.nominal_mva);
    let mut mejor = (f64::INFINITY, [0; 3]);
    for inicio in [
        [decimas(h.p_mw), decimas(h.q_desde_mvar), decimas(h.q_hasta_mvar)],
        [0, 0, 0],
        [sn / 2, 0, 0],
        [-sn / 2, 0, 0],
    ] {
        let mut x = inicio;
        let mut f = coste(x);
        let mut paso = (sn / 4).max(1);
        loop {
            let mut candidato = (f, x);
            for d in 0..27 {
                let y = [x[0] + (d % 3 - 1) * paso, x[1] + (d / 3 % 3 - 1) * paso, x[2] + (d / 9 - 1) * paso];
                let g = if y == x { f } else { coste(y) };
                if g < candidato.0 - 1e-9 {
                    candidato = (g, y);
                }
            }
            if candidato.1 != x {
                (f, x) = candidato;
            } else if paso > 1 {
                paso = (paso / 2).max(1);
            } else {
                break;
            }
        }
        if f < mejor.0 {
            mejor = (f, x);
        }
    }
    if mejor.0.is_finite() {
        Ok(con(mejor.1))
    } else {
        // Ningún punto converge: devuelve la causa con las consignas actuales.
        resolver(caso, op).map(|_| h.clone())
    }
}
