//! Newton-Raphson en coordenadas polares con tipos de bus fijos.
use modelo::{ErrorFlujo, Iteracion, TipoBus};

use crate::complejo::Complejo;
use crate::Opciones;

/// Pivote mínimo admisible respecto al mayor elemento de la matriz.
const PIVOTE_MIN: f64 = 1e-13;

/// Tensiones en p.u. y ángulos en radianes.
#[derive(Clone, Debug)]
pub struct Estado {
    pub v: Vec<f64>,
    pub ang: Vec<f64>,
}

impl Estado {
    pub fn tension(&self, i: usize) -> Complejo {
        Complejo::polar(self.v[i], self.ang[i])
    }
}

/// Problema con tipos fijos. P y Q especificadas son inyecciones netas en p.u.
pub struct Problema<'a> {
    pub ybus: &'a [Vec<Complejo>],
    pub ids: &'a [u32],
    pub tipos: &'a [TipoBus],
    pub p_esp: &'a [f64],
    pub q_esp: &'a [f64],
}

/// Inyección S = V·conj(Y·V) en cada bus.
pub fn inyecciones(ybus: &[Vec<Complejo>], e: &Estado) -> Vec<Complejo> {
    let v: Vec<Complejo> = (0..e.v.len()).map(|i| e.tension(i)).collect();
    ybus.iter()
        .zip(&v)
        .map(|(fila, &vi)| {
            let mut corriente = Complejo::default();
            for (&y, &vj) in fila.iter().zip(&v) {
                corriente += y * vj;
            }
            vi * corriente.conj()
        })
        .collect()
}

impl Problema<'_> {
    /// Buses con ángulo incógnita y buses con tensión incógnita.
    pub fn incognitas(&self) -> (Vec<usize>, Vec<usize>) {
        let n = self.tipos.len();
        (
            (0..n).filter(|&i| self.tipos[i] != TipoBus::Slack).collect(),
            (0..n).filter(|&i| self.tipos[i] == TipoBus::PQ).collect(),
        )
    }

    /// Desajustes (calculado - especificado): primero P, después Q.
    pub fn desajustes(&self, e: &Estado) -> Vec<f64> {
        let s = inyecciones(self.ybus, e);
        let (ba, bv) = self.incognitas();
        ba.iter()
            .map(|&i| s[i].re - self.p_esp[i])
            .chain(bv.iter().map(|&i| s[i].im - self.q_esp[i]))
            .collect()
    }

    /// Norma infinito del desajuste y bus donde se produce. Propaga NaN como infinito.
    fn norma(&self, f: &[f64]) -> (f64, u32) {
        let (ba, bv) = self.incognitas();
        let slack = self.tipos.iter().position(|&t| t == TipoBus::Slack).unwrap_or(0);
        let mut peor = (0.0, self.ids[slack]);
        for (&d, &i) in f.iter().zip(ba.iter().chain(&bv)) {
            let d = if d.is_nan() { f64::INFINITY } else { d.abs() };
            if d > peor.0 {
                peor = (d, self.ids[i]);
            }
        }
        peor
    }

    pub fn jacobiano(&self, e: &Estado) -> Vec<Vec<f64>> {
        let s = inyecciones(self.ybus, e);
        let (ba, bv) = self.incognitas();
        // Derivadas de (P, Q) del bus i respecto al ángulo y a la tensión del bus j.
        let d_ang = |i: usize, j: usize| {
            let y = self.ybus[i][j];
            if i == j {
                let v2 = e.v[i] * e.v[i];
                return (-s[i].im - y.im * v2, s[i].re - y.re * v2);
            }
            let (sen, cos) = (e.ang[i] - e.ang[j]).sin_cos();
            let vv = e.v[i] * e.v[j];
            (vv * (y.re * sen - y.im * cos), -vv * (y.re * cos + y.im * sen))
        };
        let d_v = |i: usize, j: usize| {
            let y = self.ybus[i][j];
            if i == j {
                return (s[i].re / e.v[i] + y.re * e.v[i], s[i].im / e.v[i] - y.im * e.v[i]);
            }
            let (sen, cos) = (e.ang[i] - e.ang[j]).sin_cos();
            (e.v[i] * (y.re * cos + y.im * sen), e.v[i] * (y.re * sen - y.im * cos))
        };
        let filas_p = ba.iter().map(|&i| {
            ba.iter().map(|&j| d_ang(i, j).0).chain(bv.iter().map(|&j| d_v(i, j).0)).collect()
        });
        let filas_q = bv.iter().map(|&i| {
            ba.iter().map(|&j| d_ang(i, j).1).chain(bv.iter().map(|&j| d_v(i, j).1)).collect()
        });
        filas_p.chain(filas_q).collect()
    }

    /// Itera desde `e` hasta cumplir la tolerancia y devuelve el desajuste final.
    ///
    /// `historial` se amplía con numeración continua. Si no está vacío, el desajuste
    /// de partida no se anota: es el mismo punto que la última entrada.
    pub fn resolver(
        &self,
        e: &mut Estado,
        op: &Opciones,
        historial: &mut Vec<Iteracion>,
    ) -> Result<f64, ErrorFlujo> {
        let (ba, bv) = self.incognitas();
        let mut f = self.desajustes(e);
        let mut peor = self.norma(&f);
        if historial.is_empty() && peor.0.is_finite() {
            historial.push(Iteracion { n: 0, desajuste_pu: peor.0, bus: peor.1 });
        }
        let mut n = historial.last().map_or(0, |h| h.n);
        for k in 0..=op.max_iteraciones {
            if peor.0 < op.tolerancia_pu {
                return Ok(peor.0);
            }
            if k == op.max_iteraciones || !peor.0.is_finite() {
                break;
            }
            n += 1;
            for d in &mut f {
                *d = -*d;
            }
            let Some(dx) = resolver_lineal(self.jacobiano(e), f) else {
                return Err(ErrorFlujo::JacobianoSingular {
                    iteraciones: n,
                    historial: std::mem::take(historial),
                });
            };
            for (&i, d) in ba.iter().zip(&dx) {
                e.ang[i] += d;
            }
            for (&i, d) in bv.iter().zip(&dx[ba.len()..]) {
                e.v[i] += d;
                // Un módulo negativo equivale a girar el fasor 180°.
                if e.v[i] < 0.0 {
                    e.v[i] = -e.v[i];
                    e.ang[i] += std::f64::consts::PI;
                }
            }
            f = self.desajustes(e);
            peor = self.norma(&f);
            if peor.0.is_finite() {
                historial.push(Iteracion { n, desajuste_pu: peor.0, bus: peor.1 });
            }
        }
        Err(no_converge(n, peor, std::mem::take(historial)))
    }
}

/// Error de no convergencia; si el desajuste no es finito informa del último que lo fue.
pub fn no_converge(iteraciones: u32, peor: (f64, u32), historial: Vec<Iteracion>) -> ErrorFlujo {
    let (desajuste_pu, bus) = if peor.0.is_finite() {
        peor
    } else {
        historial.last().map_or((f64::MAX, peor.1), |h| (h.desajuste_pu, h.bus))
    };
    ErrorFlujo::NoConverge { iteraciones, desajuste_pu, bus, historial }
}

/// Eliminación gaussiana con pivoteo parcial. `None` si la matriz es singular.
pub fn resolver_lineal(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    let escala = a.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs()));
    for k in 0..n {
        let p = (k..n).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        let pivote = a[p][k];
        if !pivote.is_finite() || pivote.abs() <= PIVOTE_MIN * escala {
            return None;
        }
        a.swap(k, p);
        b.swap(k, p);
        let (arriba, abajo) = a.split_at_mut(k + 1);
        let fila_k = &arriba[k];
        for (d, fila) in abajo.iter_mut().enumerate() {
            let m = fila[k] / pivote;
            if m != 0.0 {
                for (x, y) in fila[k..].iter_mut().zip(&fila_k[k..]) {
                    *x -= m * y;
                }
                b[k + 1 + d] -= m * b[k];
            }
        }
    }
    for k in (0..n).rev() {
        let suma: f64 = (k + 1..n).map(|j| a[k][j] * b[j]).sum();
        b[k] = (b[k] - suma) / a[k][k];
    }
    b.iter().all(|x| x.is_finite()).then_some(b)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::red::Red;

    #[test]
    fn sistema_lineal() {
        // Exige intercambiar filas: el primer pivote es nulo.
        let a = vec![vec![0.0, 2.0, 1.0], vec![1.0, -1.0, 0.0], vec![3.0, 0.0, 4.0]];
        let x = resolver_lineal(a, vec![7.0, -1.0, 15.0]).unwrap();
        for (x, esperado) in x.iter().zip([1.0, 2.0, 3.0]) {
            assert!((x - esperado).abs() < 1e-14);
        }
        assert!(resolver_lineal(vec![vec![1.0, 2.0], vec![2.0, 4.0]], vec![1.0, 1.0]).is_none());
        assert!(resolver_lineal(vec![vec![f64::NAN]], vec![1.0]).is_none());
    }

    #[test]
    fn jacobiano_frente_a_diferencias_finitas() {
        let mut caso = crate::caso6();
        // Red no simétrica, con toma, desfase y shunt, en un punto cualquiera.
        caso.ramas[4].tap = 0.96;
        caso.ramas[4].desfase_deg = 12.0;
        caso.buses[3].gs_mw = 4.0;
        caso.buses[3].bs_mvar = 15.0;
        let red = Red::nueva(&caso).unwrap();
        let tipos: Vec<_> = caso.buses.iter().map(|b| b.tipo).collect();
        let p = Problema {
            ybus: &red.ybus,
            ids: &red.ids,
            tipos: &tipos,
            p_esp: &[0.0, 0.5, 0.6, -0.7, -0.7, -0.7],
            q_esp: &[0.0, 0.0, 0.0, -0.7, -0.7, -0.7],
        };
        let e = Estado {
            v: vec![1.05, 1.04, 1.07, 0.93, 0.97, 1.02],
            ang: vec![0.0, -0.1, 0.15, -0.3, 0.05, -0.22],
        };
        let j = p.jacobiano(&e);
        let (ba, bv) = p.incognitas();
        assert_eq!((j.len(), ba.len(), bv.len()), (8, 5, 3));
        let h = 1e-6;
        for col in 0..j.len() {
            let mover = |d: f64| {
                let mut x = e.clone();
                match ba.get(col) {
                    Some(&i) => x.ang[i] += d,
                    None => x.v[bv[col - ba.len()]] += d,
                }
                p.desajustes(&x)
            };
            let (mas, menos) = (mover(h), mover(-h));
            for fila in 0..j.len() {
                let numerica = (mas[fila] - menos[fila]) / (2.0 * h);
                assert!(
                    (j[fila][col] - numerica).abs() < 1e-7,
                    "J[{fila}][{col}] = {}, numérica {numerica}",
                    j[fila][col]
                );
            }
        }
    }
}
