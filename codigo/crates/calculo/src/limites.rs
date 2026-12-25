//! Límites de potencia reactiva de los buses PV.
use modelo::TipoBus;

use crate::red::GenBus;

/// Veces que un bus fijado puede volver a PV. Al agotarlas queda fijado.
pub const MAX_RETORNOS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limite {
    Min,
    Max,
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub tipo: TipoBus,
    /// Límite en el que está fijado un bus que era PV.
    pub fijado: Option<Limite>,
    pub retornos: u32,
}

impl Control {
    pub fn nuevo(tipo: TipoBus) -> Self {
        Self { tipo, fijado: None, retornos: 0 }
    }

    /// Con el generador en su límite, la tensión permitiría volver a regular.
    pub fn debe_volver(&self, v: f64, vref: f64, margen: f64) -> bool {
        match self.fijado {
            Some(Limite::Max) => v > vref + margen,
            Some(Limite::Min) => v < vref - margen,
            None => false,
        }
    }
}

/// Aplica una ronda de conmutaciones tras una solución convergida; indica si hubo cambios.
///
/// `qg` es la Q generada por bus. Primero se fijan a la vez todos los PV infractores;
/// solo si no hay ninguno se liberan los fijados que deban volver a PV.
/// Termina siempre: cada bus se fija como mucho `MAX_RETORNOS + 1` veces.
pub fn conmutar(
    control: &mut [Control],
    gen: &[Option<GenBus>],
    qg: &[f64],
    v: &[f64],
    margen: f64,
) -> bool {
    let mut cambios = false;
    for (i, c) in control.iter_mut().enumerate() {
        let (TipoBus::PV, Some(g)) = (c.tipo, gen[i]) else { continue };
        c.fijado = if qg[i] > g.qmax + margen {
            Some(Limite::Max)
        } else if qg[i] < g.qmin - margen {
            Some(Limite::Min)
        } else {
            continue;
        };
        c.tipo = TipoBus::PQ;
        cambios = true;
    }
    if cambios {
        return true;
    }
    for (i, c) in control.iter_mut().enumerate() {
        let Some(g) = gen[i] else { continue };
        if c.retornos < MAX_RETORNOS && c.debe_volver(v[i], g.vref, margen) {
            *c = Control { tipo: TipoBus::PV, fijado: None, retornos: c.retornos + 1 };
            cambios = true;
        }
    }
    cambios
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn no_hay_ciclos_infinitos() {
        let gen = [Some(GenBus { vref: 1.0, qmin: -0.1, qmax: 0.1, ..Default::default() })];
        let mut c = [Control::nuevo(TipoBus::PV)];
        // Respuesta adversa: siempre viola al regular y siempre pide volver al fijarse.
        let mut rondas = 0;
        while conmutar(&mut c, &gen, &[0.5], &[1.1], 1e-8) {
            rondas += 1;
            assert!(rondas < 100);
        }
        assert_eq!(rondas, 2 * MAX_RETORNOS + 1);
        assert_eq!((c[0].tipo, c[0].fijado), (TipoBus::PQ, Some(Limite::Max)));
        assert!(c[0].debe_volver(1.1, 1.0, 1e-8));
    }

    #[test]
    fn el_slack_no_conmuta() {
        let gen = [Some(GenBus { vref: 1.0, qmin: -0.1, qmax: 0.1, ..Default::default() })];
        let mut c = [Control::nuevo(TipoBus::Slack)];
        assert!(!conmutar(&mut c, &gen, &[5.0], &[1.0], 1e-8));
        assert_eq!(c[0].tipo, TipoBus::Slack);
    }
}
