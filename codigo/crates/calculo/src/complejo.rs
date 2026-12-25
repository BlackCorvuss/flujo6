//! Aritmética compleja mínima.
use std::ops::{Add, AddAssign, Div, Mul, Neg};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complejo {
    pub re: f64,
    pub im: f64,
}

impl Complejo {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn polar(modulo: f64, angulo: f64) -> Self {
        Self::new(modulo * angulo.cos(), modulo * angulo.sin())
    }
    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }
    pub fn modulo(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn escala(self, k: f64) -> Self {
        Self::new(self.re * k, self.im * k)
    }
    pub fn es_finito(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }
}

impl Add for Complejo {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
}
impl AddAssign for Complejo {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}
impl Mul for Complejo {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}
impl Div for Complejo {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let d = o.re * o.re + o.im * o.im;
        (self * o.conj()).escala(1.0 / d)
    }
}
impl Neg for Complejo {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.re, -self.im)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn operaciones() {
        let (a, b) = (Complejo::new(1.0, 2.0), Complejo::new(3.0, -4.0));
        assert_eq!(a * b, Complejo::new(11.0, 2.0));
        assert!((a * b / b + -a).modulo() < 1e-15);
        assert!((Complejo::polar(2.0, std::f64::consts::FRAC_PI_2) + Complejo::new(0.0, -2.0)).modulo() < 1e-15);
    }
}
