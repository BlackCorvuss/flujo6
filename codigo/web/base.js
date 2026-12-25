// Utilidades sin estado: DOM, números, almacenamiento, pestañas y divisores.
export const id = (x) => document.getElementById(x);
export const RAYA = '—';

// ---------- DOM (siempre con textContent) ----------
export function h(etiqueta, clase, ...hijos) {
  const e = document.createElement(etiqueta);
  if (clase) e.className = clase;
  e.append(...hijos.filter((x) => x !== null && x !== undefined));
  return e;
}
export function s(etiqueta, atributos, padre) {
  const e = document.createElementNS('http://www.w3.org/2000/svg', etiqueta);
  for (const [k, v] of Object.entries(atributos)) e.setAttribute(k, v);
  if (padre) padre.append(e);
  return e;
}
export function poner(e, texto) {
  if (e.textContent !== texto) e.textContent = texto;
}
/** aria-disabled conserva el foco; `alPulsar` impide la acción. */
export function habilitar(boton, si, titulo) {
  boton.setAttribute('aria-disabled', String(!si));
  if (titulo !== undefined && boton.title !== titulo) boton.title = titulo;
}
export const alPulsar = (e, f) => e.addEventListener('click', (ev) => { if (e.getAttribute('aria-disabled') !== 'true') f(ev); });

// ---------- Números ----------
export const esNum = (x) => typeof x === 'number' && Number.isFinite(x);
export function num(x, d) {
  if (!esNum(x)) return RAYA;
  const t = x.toFixed(d);
  return (Number(t) === 0 ? t.replace('-', '') : t).replace('.', ',').replace('-', '−');
}
export const redondeo = (x) => Number(x.toPrecision(12)); // quita el ruido binario
export const plano = (x) => String(redondeo(x)).replace('.', ',').replace('-', '−');
export const potencia10 = (n) => '10' + String(n).replace(/./g, (c) => (c === '-' ? '⁻' : '⁰¹²³⁴⁵⁶⁷⁸⁹'[c]));
export function cientifico(x) {
  if (!esNum(x)) return 'no finito';
  if (x === 0) return '0';
  const [m, e] = x.toExponential(2).split('e');
  return `${m.replace('.', ',').replace('-', '−')} × ${potencia10(Number(e))}`;
}
const dos = (n) => String(n).padStart(2, '0');
export function hora(ms, conMilis) {
  if (!esNum(ms)) return RAYA;
  const d = new Date(ms);
  return `${dos(d.getHours())}:${dos(d.getMinutes())}:${dos(d.getSeconds())}`
    + (conMilis ? `,${String(d.getMilliseconds()).padStart(3, '0')}` : '');
}
/** Admite coma o punto decimal y exponente, nunca separador de millares. */
export function leerNumero(t) {
  const x = t.trim().replace(/[−–]/g, '-');
  return /^[+-]?(\d+([.,]\d*)?|[.,]\d+)(e[+-]?\d+)?$/i.test(x) ? Number(x.replace(',', '.')) : NaN;
}

// ---------- Almacenamiento: puede no existir ----------
export function leer(clave) {
  try { return localStorage.getItem('flujo6-' + clave); } catch { return null; }
}
export function recordar(clave, valor) {
  try { localStorage.setItem('flujo6-' + clave, String(valor)); } catch { /* sin almacenamiento */ }
}

const recordado = new Map();
/** Ejecuta `f` solo si `datos` cambió desde la última vez. */
export function siCambia(clave, datos, f) {
  const t = JSON.stringify(datos);
  if (recordado.get(clave) === t) return;
  recordado.set(clave, t);
  f();
}

// ---------- Pestañas ----------
/** Devuelve la función que elige una pestaña por su botón. Las flechas se mueven entre las visibles. */
export function pestanas(caja, alElegir) {
  const botones = [...caja.querySelectorAll('[role=tab]')];
  const elegir = (b) => {
    for (const x of botones) {
      const si = x === b;
      x.setAttribute('aria-selected', String(si));
      x.tabIndex = si ? 0 : -1;
      id(x.getAttribute('aria-controls')).hidden = !si;
    }
    alElegir(b);
  };
  for (const b of botones) b.addEventListener('click', () => elegir(b));
  caja.addEventListener('keydown', (ev) => {
    const visibles = botones.filter((b) => !b.hidden);
    const i = visibles.indexOf(document.activeElement);
    const j = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: visibles.length - 1 }[ev.key];
    if (i < 0 || j === undefined || ev.ctrlKey || ev.altKey) return;
    ev.preventDefault();
    const b = visibles[(j + visibles.length) % visibles.length];
    b.focus();
    elegir(b);
  });
  return elegir;
}

// ---------- Divisores ----------
/** Ajusta el alto del panel inferior de `caja` mediante la variable --alto. */
export function divisor(barra, { clave, porDefecto, min, resto, alCambiar }) {
  const caja = barra.parentElement;
  let pedido = Number(leer(clave)) || null;
  const total = () => caja.clientHeight;
  const tope = () => Math.max(min, total() - resto);
  const actual = () => Math.round(Math.max(min, Math.min(tope(), pedido ?? porDefecto(total()))));
  const aplicar = () => {
    if (!total()) return;
    caja.style.setProperty('--alto', `${actual()}px`);
    barra.setAttribute('aria-valuenow', String(actual()));
    barra.setAttribute('aria-valuemin', String(min));
    barra.setAttribute('aria-valuemax', String(tope()));
    if (alCambiar) alCambiar();
  };
  const poner = (x, guardar) => {
    pedido = x === null ? null : Math.max(min, Math.min(tope(), x));
    aplicar();
    if (guardar) recordar(clave, pedido ?? '');
  };
  barra.addEventListener('pointerdown', (ev) => {
    if (ev.button) return;
    ev.preventDefault();
    barra.focus({ focusVisible: false });
    barra.setPointerCapture(ev.pointerId);
    const y0 = ev.clientY;
    const a0 = actual();
    const mover = (e) => poner(a0 + y0 - e.clientY, false);
    const fin = () => {
      barra.removeEventListener('pointermove', mover);
      recordar(clave, pedido ?? '');
    };
    barra.addEventListener('pointermove', mover);
    barra.addEventListener('lostpointercapture', fin, { once: true });
  });
  barra.addEventListener('dblclick', () => poner(null, true));
  barra.addEventListener('keydown', (ev) => {
    const x = { ArrowUp: actual() + 24, ArrowDown: actual() - 24, Home: min, End: tope() }[ev.key];
    if (x === undefined) return;
    ev.preventDefault();
    poner(x, true);
  });
  new ResizeObserver(aplicar).observe(caja);
  aplicar();
}

// ---------- Tablas ----------
/** Reutiliza filas y celdas para no perder foco ni desplazamiento. Celda: texto o {t, c, titulo}. */
export function llenar(tabla, filas, esCifra) {
  const cuerpo = tabla.tBodies[0];
  while (cuerpo.rows.length > filas.length) cuerpo.deleteRow(-1);
  filas.forEach((fila, i) => {
    const tr = cuerpo.rows[i] || cuerpo.insertRow();
    fila.forEach((dato, j) => {
      const { t, c, titulo } = typeof dato === 'object' ? dato : { t: dato };
      let celda = tr.cells[j];
      if (!celda) {
        celda = document.createElement(j ? 'td' : 'th');
        if (!j) celda.scope = 'row';
        tr.append(celda);
      }
      celda.className = [esCifra(j) ? 'num' : '', c || ''].join(' ').trim();
      if (titulo) celda.title = titulo; else celda.removeAttribute('title');
      poner(celda, t);
    });
  });
}

/** Una sola parada de tabulación por conjunto; las flechas se mueven dentro. */
export function recorrer(contenedor, lista, enTabla) {
  lista.forEach((e, i) => e.setAttribute('tabindex', i ? '-1' : '0'));
  contenedor.addEventListener('focusin', (ev) => {
    if (lista.includes(ev.target)) for (const e of lista) e.setAttribute('tabindex', e === ev.target ? '0' : '-1');
  });
  contenedor.addEventListener('keydown', (ev) => {
    const i = lista.indexOf(document.activeElement);
    if (i < 0 || ev.ctrlKey || ev.altKey || ev.metaKey) return;
    const j = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: lista.length - 1, ...(enTabla ? {} : { ArrowRight: i + 1, ArrowLeft: i - 1 }) }[ev.key];
    if (j === undefined) return;
    ev.preventDefault();
    lista[Math.max(0, Math.min(lista.length - 1, j))].focus();
  });
}
