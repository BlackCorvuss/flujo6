//! Pruebas del flujo de potencia a través de la API pública.
use calculo::{caso6_hvdc, optimizar_hvdc, caso6, resolver, Opciones};
use modelo::{Hvdc, Bus, Caso, ErrorFlujo, Generador, Rama, Solucion, TipoBus};

fn cerca(a: f64, b: f64, tol: f64, que: &str) {
    assert!((a - b).abs() <= tol, "{que}: {a} frente a {b} (tolerancia {tol:e})");
}

fn bus(id: u32, tipo: TipoBus, pd: f64, qd: f64) -> Bus {
    Bus {
        id,
        tipo,
        pd_mw: pd,
        qd_mvar: qd,
        gs_mw: 0.0,
        bs_mvar: 0.0,
        v_ini_pu: 1.0,
        ang_ini_deg: 0.0,
        vmin_pu: 0.94,
        vmax_pu: 1.06,
    }
}

fn generador(bus: u32, pg: f64, vg: f64, qmin: f64, qmax: f64) -> Generador {
    Generador {
        bus,
        pg_mw: pg,
        vg_pu: vg,
        qmin_mvar: qmin,
        qmax_mvar: qmax,
        pmin_mw: -1000.0,
        pmax_mw: 1000.0,
    }
}

fn rama(desde: u32, hasta: u32, r: f64, x: f64, b: f64, tap: f64) -> Rama {
    Rama {
        desde,
        hasta,
        r_pu: r,
        x_pu: x,
        b_pu: b,
        limite_mva: 0.0,
        tap,
        desfase_deg: 0.0,
        en_servicio: true,
    }
}

fn caso(buses: Vec<Bus>, generadores: Vec<Generador>, ramas: Vec<Rama>) -> Caso {
    Caso { nombre: "prueba".into(), base_mva: 100.0, base_kv: 230.0, buses, generadores, ramas, hvdc: None }
}

/// Producto complejo a·conj(b).
fn por_conj(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 + a.1 * b.1, a.1 * b.0 - a.0 * b.1)
}

/// Recalcula cada rama como circuito (transformador ideal + pi) a partir de V y ángulo,
/// sin matrices de admitancia, y comprueba flujos, balance por bus y pérdidas.
fn verificar_balance(c: &Caso, s: &Solucion, tol: f64) {
    let fasor = |id: u32| {
        let b = s.buses.iter().find(|b| b.id == id).unwrap();
        let (sen, cos) = b.ang_deg.to_radians().sin_cos();
        (b.v_pu * cos, b.v_pu * sen)
    };
    let mut salida = vec![(0.0, 0.0); c.buses.len()];
    let mut ri2 = 0.0;
    for (r, res) in c.ramas.iter().zip(&s.ramas) {
        assert_eq!((r.desde, r.hasta), (res.desde, res.hasta));
        if !r.en_servicio {
            assert_eq!((res.p_desde_mw, res.q_hasta_mvar, res.perdidas_mw), (0.0, 0.0, 0.0));
            continue;
        }
        // Tensión tras el transformador ideal: Vf / (tap·e^{jθ}).
        let tap = if r.tap == 0.0 { 1.0 } else { r.tap };
        let (sen, cos) = r.desfase_deg.to_radians().sin_cos();
        let vf = fasor(r.desde);
        let vi = ((vf.0 * cos + vf.1 * sen) / tap, (vf.1 * cos - vf.0 * sen) / tap);
        let vt = fasor(r.hasta);
        let (dr, di) = (vi.0 - vt.0, vi.1 - vt.1);
        let z2 = r.r_pu * r.r_pu + r.x_pu * r.x_pu;
        let i = ((dr * r.r_pu + di * r.x_pu) / z2, (di * r.r_pu - dr * r.x_pu) / z2);
        ri2 += r.r_pu * (i.0 * i.0 + i.1 * i.1) * c.base_mva;
        let b2 = r.b_pu / 2.0;
        let sf = por_conj(vi, (i.0 - b2 * vi.1, i.1 + b2 * vi.0));
        let st = por_conj(vt, (-i.0 - b2 * vt.1, -i.1 + b2 * vt.0));
        for (id, calculado, dado) in [
            (r.desde, sf, (res.p_desde_mw, res.q_desde_mvar)),
            (r.hasta, st, (res.p_hasta_mw, res.q_hasta_mvar)),
        ] {
            let flujo = (calculado.0 * c.base_mva, calculado.1 * c.base_mva);
            cerca(flujo.0, dado.0, 1e-9, "P de rama");
            cerca(flujo.1, dado.1, 1e-9, "Q de rama");
            let k = c.buses.iter().position(|b| b.id == id).unwrap();
            salida[k].0 += flujo.0;
            salida[k].1 += flujo.1;
        }
    }
    let (mut neta, mut shunt) = (0.0, 0.0);
    for ((b, r), f) in c.buses.iter().zip(&s.buses).zip(&salida) {
        let v2 = r.v_pu * r.v_pu;
        cerca(r.p_mw, f.0 + b.gs_mw * v2, tol, &format!("balance P del bus {}", b.id));
        cerca(r.q_mvar, f.1 - b.bs_mvar * v2, tol, &format!("balance Q del bus {}", b.id));
        let (mut ph, mut qh) = (0.0, 0.0);
        if let Some(h) = &s.hvdc {
            if b.id == h.desde {
                (ph, qh) = (h.p_desde_mw, h.q_desde_mvar);
            } else if b.id == h.hasta {
                (ph, qh) = (h.p_hasta_mw, h.q_hasta_mvar);
            }
        }
        cerca(r.p_mw, r.pg_mw - r.pd_mw - ph, 1e-9, "P neta");
        cerca(r.q_mvar, r.qg_mvar - r.qd_mvar - qh, 1e-9, "Q neta");
        assert_eq!((r.pd_mw, r.qd_mvar), (b.pd_mw, b.qd_mvar));
        neta += r.pg_mw - r.pd_mw;
        shunt += b.gs_mw * v2;
    }
    let n = c.buses.len() as f64;
    cerca(neta - shunt, s.perdidas_mw, n * tol, "generación - carga");
    let enlace = s.hvdc.as_ref().map_or(0.0, |h| h.perdidas_mw);
    cerca(ri2 + enlace, s.perdidas_mw, 1e-9, "suma de r|I|² más HVDC");
}

/// Tolerancia de balance en MW para la tolerancia por defecto (1e-8 p.u. x 100 MVA).
const TOL_MW: f64 = 1.01e-6;

fn ok(c: &Caso) -> Solucion {
    let s = resolver(c, &Opciones::default()).unwrap();
    assert!(s.desajuste_pu < 1e-8);
    assert_eq!(s.historial.len() as u32, s.iteraciones + 1);
    assert!(s.historial.iter().enumerate().all(|(i, h)| h.n == i as u32));
    verificar_balance(c, &s, TOL_MW);
    s
}

/// Comprueba que cada bus PV cumple una de las tres condiciones de regulación.
fn verificar_regulacion(c: &Caso, s: &Solucion) {
    for g in &c.generadores {
        let r = s.buses.iter().find(|b| b.id == g.bus).unwrap();
        match (r.tipo, r.tipo_efectivo) {
            (TipoBus::Slack, e) => assert_eq!(e, TipoBus::Slack),
            (_, TipoBus::PV) => {
                assert_eq!(r.v_pu, g.vg_pu);
                assert!(r.qg_mvar >= g.qmin_mvar - 1e-5 && r.qg_mvar <= g.qmax_mvar + 1e-5);
            }
            _ if (r.qg_mvar - g.qmax_mvar).abs() < 1e-9 => assert!(r.v_pu <= g.vg_pu + 1e-7),
            _ => {
                cerca(r.qg_mvar, g.qmin_mvar, 1e-9, "Q en el límite");
                assert!(r.v_pu >= g.vg_pu - 1e-7);
            }
        }
    }
}

// --- IEEE 14 buses ---------------------------------------------------------

/// Tensión y ángulo publicados (columnas Vm y Va de case14.m de MATPOWER, que proceden
/// del archivo IEEE CDF de la Universidad de Washington).
const PUBLICADO_14: [(f64, f64); 14] = [
    (1.06, 0.0),
    (1.045, -4.98),
    (1.01, -12.72),
    (1.019, -10.33),
    (1.02, -8.78),
    (1.07, -14.22),
    (1.062, -13.37),
    (1.09, -13.36),
    (1.056, -14.94),
    (1.051, -15.1),
    (1.057, -14.79),
    (1.055, -15.07),
    (1.05, -15.16),
    (1.036, -16.04),
];

/// Datos de case14.m de MATPOWER, con arranque plano para no partir de la solución.
fn caso14() -> Caso {
    use TipoBus::{Slack, PQ, PV};
    let mut buses = vec![
        bus(1, Slack, 0.0, 0.0),
        bus(2, PV, 21.7, 12.7),
        bus(3, PV, 94.2, 19.0),
        bus(4, PQ, 47.8, -3.9),
        bus(5, PQ, 7.6, 1.6),
        bus(6, PV, 11.2, 7.5),
        bus(7, PQ, 0.0, 0.0),
        bus(8, PV, 0.0, 0.0),
        bus(9, PQ, 29.5, 16.6),
        bus(10, PQ, 9.0, 5.8),
        bus(11, PQ, 3.5, 1.8),
        bus(12, PQ, 6.1, 1.6),
        bus(13, PQ, 13.5, 5.8),
        bus(14, PQ, 14.9, 5.0),
    ];
    buses[8].bs_mvar = 19.0;
    caso(
        buses,
        vec![
            generador(1, 232.4, 1.06, 0.0, 10.0),
            generador(2, 40.0, 1.045, -40.0, 50.0),
            generador(3, 0.0, 1.01, 0.0, 40.0),
            generador(6, 0.0, 1.07, -6.0, 24.0),
            generador(8, 0.0, 1.09, -6.0, 24.0),
        ],
        vec![
            rama(1, 2, 0.01938, 0.05917, 0.0528, 0.0),
            rama(1, 5, 0.05403, 0.22304, 0.0492, 0.0),
            rama(2, 3, 0.04699, 0.19797, 0.0438, 0.0),
            rama(2, 4, 0.05811, 0.17632, 0.034, 0.0),
            rama(2, 5, 0.05695, 0.17388, 0.0346, 0.0),
            rama(3, 4, 0.06701, 0.17103, 0.0128, 0.0),
            rama(4, 5, 0.01335, 0.04211, 0.0, 0.0),
            rama(4, 7, 0.0, 0.20912, 0.0, 0.978),
            rama(4, 9, 0.0, 0.55618, 0.0, 0.969),
            rama(5, 6, 0.0, 0.25202, 0.0, 0.932),
            rama(6, 11, 0.09498, 0.1989, 0.0, 0.0),
            rama(6, 12, 0.12291, 0.25581, 0.0, 0.0),
            rama(6, 13, 0.06615, 0.13027, 0.0, 0.0),
            rama(7, 8, 0.0, 0.17615, 0.0, 0.0),
            rama(7, 9, 0.0, 0.11001, 0.0, 0.0),
            rama(9, 10, 0.03181, 0.0845, 0.0, 0.0),
            rama(9, 14, 0.12711, 0.27038, 0.0, 0.0),
            rama(10, 11, 0.08205, 0.19207, 0.0, 0.0),
            rama(12, 13, 0.22092, 0.19988, 0.0, 0.0),
            rama(13, 14, 0.17093, 0.34802, 0.0, 0.0),
        ],
    )
}

#[test]
fn ieee14_tension_y_angulo_publicados() {
    let s = ok(&caso14());
    for (b, (v, ang)) in s.buses.iter().zip(PUBLICADO_14) {
        // El bus 4 da 1.01767 frente al 1.019 publicado. No es error del cálculo: la Qg de
        // los buses 2 y 3, contiguos al 4, coincide con MATPOWER a 1e-6 MVAr (prueba
        // siguiente), y una diferencia de 0.0013 p.u. en V4 la movería décimas de MVAr.
        let tol = if b.id == 4 { 0.0015 } else { 0.001 };
        cerca(b.v_pu, v, tol, &format!("V del bus {}", b.id));
        cerca(b.ang_deg, ang, 0.02, &format!("ángulo del bus {}", b.id));
    }
}

#[test]
fn ieee14_q_generada_segun_matpower() {
    let op = Opciones { limites_q: false, ..Default::default() };
    let s = resolver(&caso14(), &op).unwrap();
    for (id, q) in [
        (1, -16.549300542),
        (2, 43.557100134),
        (3, 25.075348495),
        (6, 12.730944405),
        (8, 17.623451366),
    ] {
        let r = s.buses.iter().find(|b| b.id == id).unwrap();
        cerca(r.qg_mvar, q, 1e-6, &format!("Qg del bus {id}"));
    }
}

// --- Seis buses ------------------------------------------------------------

#[test]
fn caso6_balance_y_perdidas() {
    let c = caso6();
    let s = ok(&c);
    verificar_regulacion(&c, &s);
    assert!(s.perdidas_mw > 0.0);
    for b in &s.buses {
        println!(
            "{} {:?} V {:.5} ang {:.4} Pg {:.3} Qg {:.3} P {:.3} Q {:.3}",
            b.id, b.tipo_efectivo, b.v_pu, b.ang_deg, b.pg_mw, b.qg_mvar, b.p_mw, b.q_mvar
        );
    }
    for r in &s.ramas {
        println!(
            "{}-{} {:.3} {:.3} | {:.3} {:.3} | {:.3} MW {:.1} %",
            r.desde, r.hasta, r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar,
            r.perdidas_mw, r.carga_pct
        );
    }
    println!("pérdidas {:.4} MW {:.4} MVAr", s.perdidas_mw, s.perdidas_mvar);
    println!("historial {:?}\navisos {:#?}", s.historial, s.avisos);
}

#[test]
fn sin_carga_ni_generacion() {
    let mut c = caso6();
    for b in &mut c.buses {
        (b.pd_mw, b.qd_mvar) = (0.0, 0.0);
    }
    for g in &mut c.generadores {
        (g.pg_mw, g.vg_pu) = (0.0, 1.0);
    }
    for r in &mut c.ramas {
        r.b_pu = 0.0;
    }
    let s = ok(&c);
    assert_eq!(s.iteraciones, 0);
    assert!(s.buses.iter().all(|b| b.v_pu == 1.0 && b.ang_deg == 0.0));
    cerca(s.perdidas_mw, 0.0, 1e-9, "pérdidas");
}

#[test]
fn renumerar_y_reordenar_no_cambia_nada() {
    let original = ok(&caso6());
    let nuevo_id = |id: u32| 1000 - 7 * id;
    let mut c = caso6();
    c.buses.iter_mut().for_each(|b| b.id = nuevo_id(b.id));
    c.generadores.iter_mut().for_each(|g| g.bus = nuevo_id(g.bus));
    for r in &mut c.ramas {
        (r.desde, r.hasta) = (nuevo_id(r.desde), nuevo_id(r.hasta));
    }
    c.buses.rotate_left(2);
    c.buses.swap(0, 3);
    c.generadores.reverse();
    let s = ok(&c);
    for (b, entrada) in s.buses.iter().zip(&c.buses) {
        assert_eq!(b.id, entrada.id);
        let o = original.buses.iter().find(|o| nuevo_id(o.id) == b.id).unwrap();
        cerca(b.v_pu, o.v_pu, 1e-10, "V");
        cerca(b.ang_deg, o.ang_deg, 1e-9, "ángulo");
        cerca(b.qg_mvar, o.qg_mvar, 1e-7, "Qg");
    }
    for (a, b) in s.ramas.iter().zip(&original.ramas) {
        cerca(a.p_desde_mw, b.p_desde_mw, 1e-7, "flujo");
    }
}

#[test]
fn varios_generadores_en_un_bus() {
    let original = ok(&caso6());
    let mut c = caso6();
    let g = &mut c.generadores[1];
    for x in [&mut g.pg_mw, &mut g.qmin_mvar, &mut g.qmax_mvar, &mut g.pmin_mw, &mut g.pmax_mw] {
        *x /= 2.0;
    }
    let copia = g.clone();
    c.generadores.push(copia);
    assert_eq!(ok(&c), original);
    c.generadores[3].vg_pu = 1.04;
    invalido(&c, "consignas de tensión distintas");
}

// --- Transformadores y ramas -----------------------------------------------

#[test]
fn tap_uno_equivale_a_cero() {
    let mut c = caso6();
    c.ramas.iter_mut().for_each(|r| r.tap = 1.0);
    assert_eq!(ok(&c), ok(&caso6()));
}

#[test]
fn toma_y_desfase() {
    // En vacío, V2 = V1 / (tap·e^{jθ}).
    let mut r = rama(1, 2, 0.01, 0.1, 0.0, 0.95);
    r.desfase_deg = 30.0;
    let c = caso(
        vec![bus(1, TipoBus::Slack, 0.0, 0.0), bus(2, TipoBus::PQ, 0.0, 0.0)],
        vec![generador(1, 0.0, 1.0, -100.0, 100.0)],
        vec![r],
    );
    let s = ok(&c);
    cerca(s.buses[1].v_pu, 1.0 / 0.95, 1e-8, "V en vacío");
    cerca(s.buses[1].ang_deg, -30.0, 1e-6, "ángulo en vacío");

    // En malla el desfase cambia el reparto de flujos y el balance se conserva.
    let mut c = caso6();
    c.ramas[4].tap = 0.97;
    c.ramas[4].desfase_deg = 5.0;
    c.buses[4].gs_mw = 3.0;
    c.buses[4].bs_mvar = 20.0;
    let s = ok(&c);
    assert!((s.ramas[4].p_desde_mw - ok(&caso6()).ramas[4].p_desde_mw).abs() > 5.0);
}

#[test]
fn rama_fuera_de_servicio() {
    let mut c = caso6();
    c.ramas[9].en_servicio = false;
    let con_apagada = ok(&c);
    assert_eq!(con_apagada.ramas.len(), 11);
    c.ramas.remove(9);
    assert_eq!(ok(&c).buses, con_apagada.buses);
}

// --- Límites de Q ----------------------------------------------------------

#[test]
fn limite_qmax_fija_el_bus() {
    let mut c = caso6();
    let libre = ok(&c);
    let q2 = libre.buses[1].qg_mvar;
    c.generadores[1].qmax_mvar = q2 - 20.0;
    let s = ok(&c);
    verificar_regulacion(&c, &s);
    assert_eq!((s.buses[1].tipo, s.buses[1].tipo_efectivo), (TipoBus::PV, TipoBus::PQ));
    cerca(s.buses[1].qg_mvar, q2 - 20.0, 1e-9, "Q fijada");
    assert!(s.buses[1].v_pu < 1.05);
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 2: Q fijada en su límite máximo")));

    // Sin aplicar límites, la solución es la libre y solo se avisa.
    let s = resolver(&c, &Opciones { limites_q: false, ..Default::default() }).unwrap();
    assert_eq!(s.buses, libre.buses);
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 2 (PV): Q generada")));
}

#[test]
fn limite_qmin_fija_el_bus() {
    let mut c = caso6();
    let q3 = ok(&c).buses[2].qg_mvar;
    c.generadores[2].qmin_mvar = q3 + 5.0;
    let s = ok(&c);
    verificar_regulacion(&c, &s);
    assert!(s.buses[2].v_pu > 1.07);
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 3: Q fijada en su límite mínimo")));
}

/// El bus 2 (consigna alta) hace que el 3 absorba Q. Al principio violan los dos; con el
/// 2 fijado en Qmax la tensión del 3 cae por debajo de su consigna y debe volver a PV.
#[test]
fn un_bus_fijado_vuelve_a_pv() {
    let c = caso(
        vec![
            bus(1, TipoBus::Slack, 0.0, 0.0),
            bus(2, TipoBus::PV, 0.0, 0.0),
            bus(3, TipoBus::PV, 50.0, 30.0),
        ],
        vec![
            generador(1, 0.0, 1.0, -300.0, 300.0),
            generador(2, 0.0, 1.1, -10.0, 10.0),
            generador(3, 0.0, 1.0, -10.0, 60.0),
        ],
        vec![rama(1, 2, 0.01, 0.2, 0.0, 0.0), rama(2, 3, 0.01, 0.1, 0.0, 0.0)],
    );
    let libre = resolver(&c, &Opciones { limites_q: false, ..Default::default() }).unwrap();
    assert!(libre.buses[1].qg_mvar > 10.0 && libre.buses[2].qg_mvar < -10.0);
    let s = ok(&c);
    verificar_regulacion(&c, &s);
    assert_eq!(s.buses[1].tipo_efectivo, TipoBus::PQ);
    assert_eq!(s.buses[2].tipo_efectivo, TipoBus::PV);
}

/// Límites del test de MATPOWER. Allí el slack cambia de bus y aquí no, así que las cifras
/// no son comparables: solo se exige una solución coherente con la política propia.
#[test]
fn ieee14_con_limites_q_es_coherente() {
    let mut c = caso14();
    c.generadores[0].qmin_mvar = -10.0;
    for (g, qmax) in c.generadores.iter_mut().zip([10.0, 30.0, 29.0, 15.0, 15.0]) {
        g.qmax_mvar = qmax;
    }
    let s = ok(&c);
    verificar_regulacion(&c, &s);
    assert_eq!(s.buses[0].tipo_efectivo, TipoBus::Slack);
    assert_eq!(s.buses[1].tipo_efectivo, TipoBus::PQ);
}

#[test]
fn el_slack_solo_avisa() {
    let mut c = caso6();
    c.generadores[0].qmax_mvar = 0.0;
    c.generadores[0].qmin_mvar = 0.0;
    c.generadores[0].pmax_mw = 60.0;
    let s = ok(&c);
    assert_eq!(s.buses, ok(&caso6()).buses);
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 1 (Slack): Q generada")));
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 1 (Slack): P generada")));
}

/// Regulando, 120 MW caben por x = 0.5; con Q = 0 en el extremo el máximo es 100 MW.
#[test]
fn no_convergencia_causada_por_limites_q() {
    let c = caso(
        vec![bus(1, TipoBus::Slack, 0.0, 0.0), bus(2, TipoBus::PV, 120.0, 0.0)],
        vec![generador(1, 0.0, 1.0, -300.0, 300.0), generador(2, 0.0, 1.0, 0.0, 0.0)],
        vec![rama(1, 2, 0.0, 0.5, 0.0, 0.0)],
    );
    assert!(resolver(&c, &Opciones { limites_q: false, ..Default::default() }).is_ok());
    let e = resolver(&c, &Opciones::default()).unwrap_err();
    assert!(!matches!(e, ErrorFlujo::CasoInvalido { .. }), "{e}");
}

#[test]
fn avisos_de_tension_y_sobrecarga() {
    let mut c = caso6();
    c.buses[4].vmin_pu = 1.04;
    c.ramas[0].limite_mva = 1.0;
    c.ramas[1].limite_mva = 0.0;
    let s = ok(&c);
    assert!(s.avisos.iter().any(|a| a.starts_with("Bus 5: tensión")));
    assert!(s.avisos.iter().any(|a| a.starts_with("Rama 1-2: sobrecarga")));
    assert_eq!(s.ramas[1].carga_pct, 0.0);
}

// --- Errores ---------------------------------------------------------------

#[test]
fn carga_extrema_no_converge() {
    for factor in [10.0, 1e3, 1e200] {
        let mut c = caso6();
        for b in &mut c.buses {
            b.pd_mw *= factor;
            b.qd_mvar *= factor;
        }
        match resolver(&c, &Opciones::default()).unwrap_err() {
            ErrorFlujo::NoConverge { desajuste_pu, historial, .. } => {
                assert!(desajuste_pu.is_finite() && desajuste_pu > 1e-8);
                assert!(historial.iter().all(|h| h.desajuste_pu.is_finite()));
            }
            ErrorFlujo::JacobianoSingular { .. } => {}
            e => panic!("error inesperado: {e}"),
        }
    }
}

#[test]
fn agotar_iteraciones_es_error() {
    let op = Opciones { max_iteraciones: 1, ..Default::default() };
    match resolver(&caso6(), &op).unwrap_err() {
        ErrorFlujo::NoConverge { iteraciones, historial, .. } => {
            assert_eq!((iteraciones, historial.len()), (1, 2));
        }
        e => panic!("error inesperado: {e}"),
    }
}

fn invalido(c: &Caso, texto: &str) {
    match resolver(c, &Opciones::default()) {
        Err(ErrorFlujo::CasoInvalido { mensaje }) => {
            assert!(mensaje.contains(texto), "«{mensaje}» no contiene «{texto}»");
        }
        otro => panic!("se esperaba CasoInvalido ({texto}): {otro:?}"),
    }
}

#[test]
fn casos_invalidos() {
    type Cambio = fn(&mut Caso);
    let cambios: [(&str, Cambio); 21] = [
        ("exactamente un bus slack", |c| c.buses[0].tipo = TipoBus::PV),
        ("exactamente un bus slack", |c| c.buses[1].tipo = TipoBus::Slack),
        ("exactamente un bus slack", |c| c.buses.clear()),
        ("repetido", |c| c.buses[5].id = 4),
        ("bus inexistente", |c| c.ramas[0].hasta = 99),
        ("no existe", |c| c.generadores[1].bus = 99),
        ("mismo bus", |c| c.ramas[0].hasta = 1),
        ("impedancia serie nula", |c| (c.ramas[0].r_pu, c.ramas[0].x_pu) = (0.0, 0.0)),
        ("pd_mw no es", |c| c.buses[3].pd_mw = f64::NAN),
        ("x_pu no es", |c| c.ramas[3].x_pu = f64::INFINITY),
        ("vg_pu no es", |c| c.generadores[0].vg_pu = f64::NAN),
        ("deben ser positivas", |c| c.base_mva = 0.0),
        ("base_mva no es", |c| c.base_mva = f64::NAN),
        ("no tiene generador", |c| drop(c.generadores.remove(0))),
        ("no tiene generador", |c| drop(c.generadores.remove(2))),
        ("Q programada", |c| c.generadores[2].bus = 4),
        ("mínimo de Q", |c| c.generadores[1].qmin_mvar = 200.0),
        ("consigna de tensión", |c| c.generadores[1].vg_pu = 0.0),
        ("tensión inicial", |c| c.buses[4].v_ini_pu = 0.0),
        ("negativos", |c| c.ramas[2].tap = -1.0),
        ("sin conexión con el slack: 7", |c| {
            let mut b = c.buses[5].clone();
            b.id = 7;
            c.buses.push(b);
        }),
    ];
    for (texto, cambio) in cambios {
        let mut c = caso6();
        cambio(&mut c);
        invalido(&c, texto);
    }
}

#[test]
fn bus_aislado_por_ramas_fuera_de_servicio() {
    let mut c = caso6();
    for r in &mut c.ramas {
        r.en_servicio = r.desde != 6 && r.hasta != 6;
    }
    invalido(&c, "sin conexión con el slack: 6");
}

#[test]
fn tolerancia_invalida() {
    for t in [0.0, -1.0, f64::NAN] {
        let op = Opciones { tolerancia_pu: t, ..Default::default() };
        assert!(matches!(resolver(&caso6(), &op), Err(ErrorFlujo::CasoInvalido { .. })));
    }
}

fn con_hvdc(f: impl FnOnce(&mut Hvdc)) -> Caso {
    let mut c = caso6_hvdc();
    f(c.hvdc.as_mut().unwrap());
    c
}

#[test]
fn hvdc_reduce_las_perdidas_totales() {
    let sin = ok(&caso6());
    let c = caso6_hvdc();
    let con = ok(&c);
    verificar_balance(&c, &con, TOL_MW);
    let h = con.hvdc.as_ref().unwrap();
    println!("sin {:.4}, con {:.4} (enlace {:.4}) {h:?} avisos {:?}", sin.perdidas_mw, con.perdidas_mw, h.perdidas_mw, con.avisos);
    assert!(con.perdidas_mw < 0.75 * sin.perdidas_mw);
    assert!(con.avisos.is_empty(), "{:?}", con.avisos);
    // Las cargas atendidas son las mismas: el ahorro sale de generar menos.
    let pg = |s: &Solucion| s.buses.iter().map(|b| b.pg_mw).sum::<f64>();
    cerca(pg(&sin) - pg(&con), sin.perdidas_mw - con.perdidas_mw, 1e-5, "ahorro");
}

#[test]
fn hvdc_perdidas_segun_su_modelo() {
    // Recalcula el enlace desde la solución, sin usar el código del crate.
    for (p, q1, q2) in [(46.0, 0.0, 60.0), (-30.0, 10.0, -20.0), (0.0, 0.0, 0.0)] {
        let c = con_hvdc(|h| (h.p_mw, h.q_desde_mvar, h.q_hasta_mvar) = (p, q1, q2));
        let s = ok(&c);
        verificar_balance(&c, &s, TOL_MW);
        let (h, r) = (c.hvdc.as_ref().unwrap(), s.hvdc.as_ref().unwrap());
        assert_eq!((r.p_desde_mw, r.q_desde_mvar, r.q_hasta_mvar), (p, -q1, -q2));
        let conv = |p: f64, q: f64, v: f64| {
            let i = (p * p + q * q).sqrt() / (v * h.nominal_mva);
            h.nominal_mva * (h.perd_a + h.perd_b * i + h.perd_c * i * i)
        };
        let l1 = conv(r.p_desde_mw, r.q_desde_mvar, s.buses[0].v_pu);
        let l2 = conv(r.p_hasta_mw, r.q_hasta_mvar, s.buses[4].v_pu);
        let lin = h.r_pu * (p - l1).powi(2) / c.base_mva;
        cerca(r.perdidas_desde_mw, l1, 1e-5, "convertidor desde");
        cerca(r.perdidas_hasta_mw, l2, 1e-5, "convertidor hasta");
        cerca(r.perdidas_linea_mw, lin, 1e-9, "línea de continua");
        cerca(r.p_desde_mw + r.p_hasta_mw, l1 + l2 + lin, 1e-5, "balance del enlace");
        assert!(l1 >= 0.3 && l2 >= 0.3, "hay pérdidas en vacío");
    }
}

#[test]
fn hvdc_fuera_de_servicio_equivale_a_no_tenerlo() {
    let sin = ok(&caso6());
    let fuera = ok(&con_hvdc(|h| h.en_servicio = false));
    assert_eq!((&sin.buses, &sin.ramas, sin.perdidas_mw), (&fuera.buses, &fuera.ramas, fuera.perdidas_mw));
    assert!(!fuera.hvdc.unwrap().en_servicio);
}

#[test]
fn hvdc_sobrecargado_o_invalido() {
    let s = ok(&con_hvdc(|h| h.nominal_mva = 50.0));
    assert!(s.avisos.iter().any(|a| a.starts_with("HVDC 1-5: convertidor al")), "{:?}", s.avisos);
    invalido(&con_hvdc(|h| h.hasta = 9), "no existe el bus 9");
    invalido(&con_hvdc(|h| h.hasta = 1), "mismo bus");
    invalido(&con_hvdc(|h| h.nominal_mva = 0.0), "nominal");
    invalido(&con_hvdc(|h| h.p_mw = f64::NAN), "consignas");
    invalido(&con_hvdc(|h| h.perd_b = -1.0), "coeficientes");
    invalido(&con_hvdc(|h| h.p_mw = 5000.0), "no puede transportar 5000 MW");
}

#[test]
fn optimizar_encuentra_las_consignas_del_caso() {
    let op = Opciones::default();
    let c = caso6_hvdc();
    let h = optimizar_hvdc(&con_hvdc(|h| (h.p_mw, h.q_hasta_mvar) = (0.0, 0.0)), &op).unwrap();
    println!("óptimo: P={} Q1={} Q2={}", h.p_mw, h.q_desde_mvar, h.q_hasta_mvar);
    let optimo = ok(&Caso { hvdc: Some(h), ..caso6() });
    // Las consignas por defecto son el óptimo redondeado.
    let defecto = ok(&c);
    assert!(optimo.perdidas_mw <= defecto.perdidas_mw + 1e-6);
    cerca(optimo.perdidas_mw, defecto.perdidas_mw, 0.01, "consignas por defecto");
    // Rejilla independiente: ningún punto admisible mejora el resultado.
    for p in (-60..=90).step_by(10) {
        for q1 in (-40..=40).step_by(20) {
            for q2 in (-40..=90).step_by(10) {
                let x = con_hvdc(|h| (h.p_mw, h.q_desde_mvar, h.q_hasta_mvar) = (p as f64, q1 as f64, q2 as f64));
                if let Ok(s) = resolver(&x, &op) {
                    assert!(s.perdidas_mw > optimo.perdidas_mw || !s.avisos.is_empty(), "{p} {q1} {q2}");
                }
            }
        }
    }
}

#[test]
fn el_enlace_1_5_es_el_mejor_par() {
    let op = Opciones::default();
    let mut v = Vec::new();
    for i in 1..=6 {
        for j in i + 1..=6 {
            let c = con_hvdc(|h| (h.desde, h.hasta) = (i, j));
            let h = optimizar_hvdc(&c, &op).unwrap();
            let s = ok(&Caso { hvdc: Some(h), ..caso6() });
            if s.avisos.is_empty() {
                v.push((s.perdidas_mw, i, j));
            }
        }
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("{v:.3?}");
    assert_eq!((v[0].1, v[0].2), (1, 5));
}

#[test]
fn optimizar_alivia_una_red_sobrecargada() {
    let mut c = con_hvdc(|h| h.en_servicio = false);
    c.buses[4].pd_mw = 100.0;
    let sin = ok(&c);
    assert!(!sin.avisos.is_empty());
    c.hvdc = Some(optimizar_hvdc(&c, &Opciones::default()).unwrap());
    let con = ok(&c);
    assert!(con.avisos.is_empty(), "{:?}", con.avisos);
    assert!(con.perdidas_mw < sin.perdidas_mw);
}
