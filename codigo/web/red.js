// Vista Red: unifilar, inspector con los cambios pendientes, tablas y curva de convergencia.
import {
  id, h, s, poner, num, plano, redondeo, leerNumero, cientifico, potencia10, esNum, RAYA, habilitar, alPulsar,
  pestanas, divisor, llenar, recorrer, siCambia, leer, recordar,
} from './base.js';
import { app, ordenar, anunciar, suscribir, pintar } from './nucleo.js';
import {
  crearUnifilar, estadoBus, estadoLinea, estadoHvdc, resLinea, resHvdc, nombreLinea, textoCarga,
} from './unifilar.js';

// ---------- Cambios sin calcular ----------
// Clave 'grupo:elemento:campo' -> texto o booleano. Viven aquí, no en los campos: sobreviven al cambio de selección.
const cambios = new Map();
const revisados = new Set(); // campos cuyo error ya se puede mostrar
const DEF = {
  pd_mw: { rotulo: 'P', unidad: 'MW', min: -1e5, max: 1e5 },
  qd_mvar: { rotulo: 'Q', unidad: 'MVAr', min: -1e5, max: 1e5 },
  pg_mw: { rotulo: 'P', unidad: 'MW', min: -1e5, max: 1e5 },
  vg_pu: { rotulo: 'V', unidad: 'p.u.', min: 0.5, max: 1.5 },
  p_mw: { rotulo: 'P', unidad: 'MW' },
  q_desde_mvar: { rotulo: 'Q', unidad: 'MVAr' },
  q_hasta_mvar: { rotulo: 'Q', unidad: 'MVAr' },
};
const CLAVES_Q = ['q_desde_mvar', 'q_hasta_mvar'];

/** Objeto del caso al que pertenece un campo. */
function origen(clave) {
  const [grupo, x] = clave.split(':');
  const { caso } = app.estado;
  if (grupo === 'carga') return caso.buses.find((b) => b.id === Number(x));
  if (grupo === 'gen') return caso.generadores.find((g) => g.bus === Number(x));
  return grupo === 'linea' ? caso.ramas[x] : caso.hvdc;
}
const campoDe = (clave) => clave.split(':')[2];
function vigente(clave) {
  const v = origen(clave)[campoDe(clave)];
  return typeof v === 'number' ? redondeo(v) : v;
}
const valor = (clave) => {
  if (!cambios.has(clave)) return vigente(clave);
  const v = cambios.get(clave);
  return typeof v === 'string' ? leerNumero(v) : v;
};
export const hayCambios = () => cambios.size > 0;

function anotar(clave, crudo) {
  const v = typeof crudo === 'string' ? leerNumero(crudo) : crudo;
  if (v === vigente(clave)) cambios.delete(clave); else cambios.set(clave, crudo);
}
/** Lo que ya coincide con el caso deja de ser un cambio (otra respuesta pudo aplicarlo). */
function depurar() {
  for (const [clave, crudo] of [...cambios]) {
    if (!origen(clave)) cambios.delete(clave); else anotar(clave, crudo);
  }
}
/** Clave del elemento del diagrama al que pertenece un campo. */
function elementoDe(clave) {
  const [grupo, x] = clave.split(':');
  if (grupo === 'hvdc') return 'h';
  if (grupo === 'linea') return 'l' + x;
  return 'b' + app.estado.caso.buses.findIndex((b) => b.id === Number(x));
}

function fallo(clave) {
  const v = valor(clave);
  if (typeof v === 'boolean') return '';
  if (cambios.has(clave) && !String(cambios.get(clave)).trim()) return 'Falta el valor';
  if (Number.isNaN(v)) return 'Número no válido';
  const campo = campoDe(clave);
  const nominal = clave.startsWith('hvdc:') ? origen(clave).nominal_mva : null;
  const { min, max } = nominal === null ? DEF[campo] : { min: -nominal, max: nominal };
  if (v < min || v > max) return `Entre ${plano(min)} y ${plano(max)}`;
  if (CLAVES_Q.includes(campo)) {
    const p = valor('hvdc::p_mw');
    if (Math.abs(p) <= nominal && Math.hypot(p, v) > nominal * (1 + 1e-9)) {
      return `Máximo ±${plano(Math.floor(Math.sqrt(nominal ** 2 - p ** 2) * 10) / 10)} con P = ${plano(p)}`;
    }
  }
  return '';
}
function advertencia(clave) {
  if (campoDe(clave) !== 'pg_mw') return '';
  const g = origen(clave);
  const v = valor(clave);
  return g.pmax_mw > g.pmin_mw && (v < g.pmin_mw || v > g.pmax_mw) ? `Rango ${plano(g.pmin_mw)} a ${plano(g.pmax_mw)}` : '';
}

/** Cuerpo con los elementos tocados. Con el enlace, siempre completo. */
function cuerpoCambios() {
  const c = { cargas: [], generacion: [], lineas: [] };
  const hechos = new Set();
  for (const clave of cambios.keys()) {
    const [grupo, x] = clave.split(':');
    if (hechos.has(grupo + x)) continue;
    hechos.add(grupo + x);
    const de = (...campos) => Object.fromEntries(campos.map((k) => [k, valor(`${grupo}:${x}:${k}`)]));
    if (grupo === 'carga') c.cargas.push({ bus: Number(x), ...de('pd_mw', 'qd_mvar') });
    if (grupo === 'gen') c.generacion.push({ bus: Number(x), ...de('pg_mw', 'vg_pu') });
    if (grupo === 'linea') { const r = origen(clave); c.lineas.push({ desde: r.desde, hasta: r.hasta, ...de('en_servicio') }); }
    if (grupo === 'hvdc') c.hvdc = de('en_servicio', 'p_mw', ...CLAVES_Q);
  }
  return c;
}

/** Valida y envía. Devuelve true si el caso quedó aplicado (aunque no converja). */
export async function calcular(accion = 'calcular') {
  if (app.ocupado || !app.conectado) return false;
  // Una P nueva puede dejar fuera de límite una Q que no se ha tocado.
  const revisar = new Set(cambios.keys());
  if (cambios.has('hvdc::p_mw')) for (const k of CLAVES_Q) revisar.add('hvdc::' + k);
  for (const clave of revisar) {
    if (!fallo(clave)) continue;
    revisados.add(clave);
    irA('red');
    elegir(elementoDe(clave));
    const c = campos.get(clave);
    c.refrescar();
    c.input.focus();
    return false;
  }
  const enviados = new Map(cambios);
  const r = await ordenar(accion, cuerpoCambios(), {
    // Se conserva lo escrito mientras se esperaba la respuesta.
    antes: () => { for (const [k, v] of enviados) if (cambios.get(k) === v) { cambios.delete(k); revisados.delete(k); } },
  });
  if (!r) return false;
  const { solucion: sol } = r;
  anunciar(sol ? `Caso ${r.caso_n}: ${sol.iteraciones} iteraciones, pérdidas ${num(sol.perdidas_mw, 2)} MW` : (nombreError(r.error_calculo)));
  return true;
}
export function descartar() {
  cambios.clear();
  revisados.clear();
  refrescarCampos();
  pintar();
}
let irA = () => {};

// ---------- Selección ----------
let elegida = null;
let diagrama = null;
const filas = new Map(); // clave -> filas de las tablas

export function elegir(clave, conTeclado) {
  if (clave !== elegida) {
    elegida = clave;
    montarInspector();
    pintarInspector();
    marcar();
    for (const tr of filas.get(clave) || []) if (tr.offsetParent) tr.scrollIntoView({ block: 'nearest' });
  }
  if (conTeclado) {
    const primero = id('inspector-cuerpo').querySelector('input');
    if (primero) primero.focus();
  }
}
function deseleccionar() {
  const previa = elegida;
  const dentro = id('inspector').contains(document.activeElement);
  elegir(null);
  if (dentro && previa && diagrama) diagrama.enfocar(previa);
}

function marcar() {
  const pendientes = new Set([...cambios.keys()].map(elementoDe));
  if (diagrama) diagrama.marcar(elegida, pendientes);
  for (const [clave, trs] of filas) {
    for (const tr of trs) {
      tr.classList.toggle('elegido', clave === elegida);
      tr.setAttribute('aria-selected', String(clave === elegida));
      tr.classList.toggle('pendiente', pendientes.has(clave));
    }
  }
}

// ---------- Inspector ----------
const campos = new Map(); // campos montados: clave -> {input, refrescar}
const datos = new Map(); // nombre -> dd

function campo(clave, rotulo, titulo) {
  const d = DEF[campoDe(clave)];
  const base = 'c-' + clave.replace(/:/g, '-');
  const input = h('input');
  Object.assign(input, { id: base, type: 'text', inputMode: 'decimal', autocomplete: 'off', spellcheck: false });
  input.setAttribute('aria-describedby', `${base}-u ${base}-n`);
  const etiqueta = h('label', '', rotulo || d.rotulo);
  etiqueta.htmlFor = base;
  if (titulo) etiqueta.title = titulo;
  const unidad = h('span', 'unidad', d.unidad);
  unidad.id = base + '-u';
  const nota = h('p', 'fallo');
  nota.id = base + '-n';
  const caja = h('div', 'campo', etiqueta, h('div', 'entrada', input, unidad), nota);
  const refrescar = () => {
    // Lo que se está escribiendo no se pisa.
    const crudo = cambios.get(clave);
    if (crudo !== undefined) { if (input.value !== crudo) input.value = crudo; } else if (leerNumero(input.value) !== vigente(clave)) input.value = plano(vigente(clave));
    const error = revisados.has(clave) ? fallo(clave) : '';
    const aviso = error || Number.isNaN(valor(clave)) ? '' : advertencia(clave);
    caja.classList.toggle('invalido', !!error);
    caja.classList.toggle('cambiado', crudo !== undefined);
    caja.title = crudo !== undefined ? `Antes: ${plano(vigente(clave))}` : '';
    if (error) input.setAttribute('aria-invalid', 'true'); else input.removeAttribute('aria-invalid');
    poner(nota, error || aviso);
  };
  input.addEventListener('input', () => { anotar(clave, input.value); refrescarCampos(); pintar(); });
  input.addEventListener('blur', () => {
    if (cambios.has(clave)) revisados.add(clave);
    if (clave === 'hvdc::p_mw' && cambios.has(clave)) for (const k of CLAVES_Q) revisados.add('hvdc::' + k);
    refrescarCampos();
  });
  input.addEventListener('focus', () => input.select());
  input.addEventListener('keydown', (ev) => {
    if (ev.key !== 'Escape' || !cambios.has(clave)) return;
    ev.stopPropagation();
    cambios.delete(clave);
    revisados.delete(clave);
    input.value = plano(vigente(clave));
    refrescarCampos();
    pintar();
  });
  campos.set(clave, { input, refrescar });
  return caja;
}

function interruptor(clave, rotulo) {
  const input = h('input');
  input.type = 'checkbox';
  const caja = h('label', 'casilla', input, rotulo);
  input.addEventListener('change', () => { anotar(clave, input.checked); refrescarCampos(); pintar(); });
  campos.set(clave, {
    input,
    refrescar: () => { input.checked = valor(clave); caja.classList.toggle('cambiado', cambios.has(clave)); },
  });
  return caja;
}
function refrescarCampos() { for (const c of campos.values()) c.refrescar(); }

function lista(...nombres) {
  const dl = h('dl', 'datos');
  for (const n of nombres) {
    const dd = h('dd');
    datos.set(n, dd);
    dl.append(h('div', '', h('dt', '', n), dd));
  }
  return dl;
}
const dato = (n, texto, clase) => {
  const dd = datos.get(n);
  if (!dd) return;
  poner(dd, texto);
  dd.className = clase || '';
};
const bloque = (titulo, ...hijos) => h('fieldset', 'bloque', titulo ? h('legend', '', titulo) : null, ...hijos);
function botonOptimizar() {
  const b = h('button', 'boton contorno optimizar', 'Optimizar HVDC');
  b.type = 'button';
  b.title = 'Consignas de mínimas pérdidas';
  alPulsar(b, () => calcular('optimizar'));
  return b;
}
function botonElemento(clave, texto) {
  const b = h('button', 'enlace', texto);
  b.type = 'button';
  b.addEventListener('click', () => elegir(clave));
  return b;
}

/** Construye los campos de la selección. Solo al cambiar de elemento: así no se pierde el foco. */
function montarInspector() {
  const { caso } = app.estado;
  campos.clear();
  datos.clear();
  const cuerpo = id('inspector-cuerpo');
  const titulo = h('h2');
  const cabeza = h('div', 'inspector-titulo', titulo);
  if (elegida) {
    const b = h('button', 'icono', '×');
    b.type = 'button';
    b.title = 'Resumen (Esc)';
    b.setAttribute('aria-label', 'Resumen');
    b.addEventListener('click', deseleccionar);
    cabeza.append(b);
  }
  const partes = [cabeza];
  const i = elegida && Number(elegida.slice(1));
  if (!elegida) {
    titulo.textContent = 'Resumen';
    const error = h('div', 'error-calculo');
    error.id = 'error-calculo';
    error.setAttribute('role', 'alert');
    const avisos = h('ul', 'avisos');
    avisos.id = 'avisos';
    partes.push(error, lista('Pérdidas', 'Eficiencia', ...(caso.hvdc ? ['Sin HVDC', 'Ahorro HVDC'] : []), 'Convergencia', 'Desajuste', 'Más cargada'), avisos);
    if (caso.hvdc) partes.push(botonOptimizar());
  } else if (elegida === 'h') {
    const v = caso.hvdc;
    titulo.textContent = `HVDC ${nombreLinea(v)}`;
    partes.push(
      bloque('Consignas', interruptor('hvdc::en_servicio', 'En servicio'),
        campo('hvdc::p_mw', `P ${v.desde} → ${v.hasta}`),
        campo('hvdc::q_desde_mvar', `Q bus ${v.desde}`, 'Inyectada en la red'),
        campo('hvdc::q_hasta_mvar', `Q bus ${v.hasta}`, 'Inyectada en la red')),
      botonOptimizar(),
      lista('Estado', 'Carga', 'Pérdidas', `P bus ${v.desde}`, `P bus ${v.hasta}`, 'Ahorro HVDC'),
    );
  } else if (elegida[0] === 'l') {
    const l = caso.ramas[i];
    titulo.textContent = `Línea ${nombreLinea(l)}`;
    partes.push(interruptor(`linea:${i}:en_servicio`, 'En servicio'),
      lista('Estado', 'Carga', 'Límite', 'Pérdidas', `P bus ${l.desde}`, `Q bus ${l.desde}`, `P bus ${l.hasta}`, `Q bus ${l.hasta}`, 'R', 'X', 'B'));
  } else {
    const b = caso.buses[i];
    titulo.textContent = `Bus ${b.id}`;
    titulo.append(h('span', 'tipo', b.tipo));
    const gen = b.tipo === 'PV' && caso.generadores.some((g) => g.bus === b.id);
    if (gen) partes.push(bloque('Generación', campo(`gen:${b.id}:pg_mw`), campo(`gen:${b.id}:vg_pu`)));
    partes.push(bloque('Carga', campo(`carga:${b.id}:pd_mw`), campo(`carga:${b.id}:qd_mvar`)),
      lista('Estado', 'V', 'Tensión', 'Ángulo', ...(b.tipo === 'PQ' ? [] : ['P generada', 'Q generada']), 'P neta', 'Q neta'));
  }
  cuerpo.replaceChildren(...partes);
  cuerpo.scrollTop = 0;
  refrescarCampos();
}

const nombreError = (err) => ({ NoConverge: 'No convergió', JacobianoSingular: 'Jacobiano singular', CasoInvalido: 'Caso no válido' }[err && err.clase] || 'Sin calcular');

function ahorro(e) {
  const { actual: con, sin_hvdc: sin } = e.comparacion || {};
  if (!e.caso.hvdc.en_servicio) return ['Fuera de servicio', 'tenue'];
  if (!con || !sin) return [RAYA, ''];
  const x = sin.perdidas_mw - con.perdidas_mw;
  return [`${num(x, 2)} MW${sin.perdidas_mw > 0 ? ` · ${num(100 * x / sin.perdidas_mw, 1)} %` : ''}`, x < -0.005 ? 'malo' : ''];
}

function pintarInspector() {
  const e = app.estado;
  const { caso, solucion: sol, error_calculo: err } = e;
  const mw = (x, d = 2) => (esNum(x) ? `${num(x, d)} MW` : RAYA);
  const mvar = (x, d = 2) => (esNum(x) ? `${num(x, d)} MVAr` : RAYA);
  const i = elegida && Number(elegida.slice(1));
  if (caso.hvdc) dato('Ahorro HVDC', ...ahorro(e));
  if (!elegida) {
    const { actual, sin_hvdc: sin } = e.comparacion || {};
    dato('Pérdidas', mw(sol && sol.perdidas_mw), 'destacado');
    dato('Eficiencia', sol && actual ? `${num(actual.eficiencia_pct, 2)} %` : RAYA, 'destacado');
    dato('Sin HVDC', sin ? `${mw(sin.perdidas_mw)} · ${num(sin.eficiencia_pct, 2)} %` : e.caso_n ? 'No converge' : RAYA);
    const res = sol || err;
    dato('Convergencia', !res ? RAYA : esNum(res.iteraciones) ? `${res.iteraciones} iteraciones` : RAYA);
    dato('Desajuste', res && esNum(res.desajuste_pu) ? `${cientifico(res.desajuste_pu)} p.u.` : RAYA);
    let peor = -1;
    if (sol) sol.ramas.forEach((r, k) => { if (caso.ramas[k].en_servicio && caso.ramas[k].limite_mva > 0 && (peor < 0 || r.carga_pct > sol.ramas[peor].carga_pct)) peor = k; });
    siCambia('peor', [peor, peor < 0 ? 0 : sol.ramas[peor].carga_pct, montajes()], () => {
      const dd = datos.get('Más cargada');
      dd.className = '';
      if (peor < 0) { dd.textContent = RAYA; return; }
      const pct = sol.ramas[peor].carga_pct;
      dd.replaceChildren(botonElemento('l' + peor, nombreLinea(caso.ramas[peor])), h('span', pct > 100 ? 'malo' : '', ` ${textoCarga(pct)}`));
    });
    siCambia('error', [err, montajes()], () => {
      const caja = id('error-calculo');
      caja.replaceChildren();
      if (!err) return;
      caja.append(h('strong', '', nombreError(err)));
      if (esNum(err.bus)) {
        const k = caso.buses.findIndex((b) => b.id === err.bus);
        caja.append(h('span', '', 'Mayor desajuste: '), k < 0 ? `bus ${err.bus}` : botonElemento('b' + k, `bus ${err.bus}`));
      } else if (err.mensaje) caja.append(h('span', '', err.mensaje));
    });
    siCambia('avisos', [sol && sol.avisos, montajes()], () => id('avisos').replaceChildren(...(sol ? sol.avisos : []).map((t) => h('li', '', t))));
  } else if (elegida === 'h') {
    const v = caso.hvdc;
    const r = resHvdc(caso, sol);
    dato('Estado', ...estadoHvdc(v, r));
    dato('Carga', r ? `${num(r.carga_pct, 1)} % de ${plano(v.nominal_mva)} MVA` : RAYA);
    dato('Pérdidas', mw(r && r.perdidas_mw));
    dato(`P bus ${v.desde}`, mw(r && r.p_desde_mw));
    dato(`P bus ${v.hasta}`, mw(r && r.p_hasta_mw));
  } else if (elegida[0] === 'l') {
    const l = caso.ramas[i];
    const r = resLinea(caso, sol, i);
    dato('Estado', ...estadoLinea(l, r));
    dato('Carga', r && l.limite_mva > 0 ? `${num(r.carga_pct, 1)} %` : RAYA);
    dato('Límite', l.limite_mva > 0 ? `${plano(l.limite_mva)} MVA` : RAYA);
    dato('Pérdidas', mw(r && r.perdidas_mw));
    dato(`P bus ${l.desde}`, mw(r && r.p_desde_mw));
    dato(`Q bus ${l.desde}`, mvar(r && r.q_desde_mvar));
    dato(`P bus ${l.hasta}`, mw(r && r.p_hasta_mw));
    dato(`Q bus ${l.hasta}`, mvar(r && r.q_hasta_mvar));
    for (const [n, k] of [['R', 'r_pu'], ['X', 'x_pu'], ['B', 'b_pu']]) dato(n, `${plano(l[k])} p.u.`);
  } else {
    const b = caso.buses[i];
    const r = sol ? sol.buses[i] : null;
    dato('Estado', ...estadoBus(b, r));
    dato('V', r ? `${num(r.v_pu, 4)} p.u.` : RAYA);
    dato('Tensión', r ? `${num(r.v_pu * caso.base_kv, 2)} kV` : RAYA);
    dato('Ángulo', r ? `${num(r.ang_deg, 3)}°` : RAYA);
    dato('P generada', mw(r && r.pg_mw));
    dato('Q generada', mvar(r && r.qg_mvar));
    dato('P neta', mw(r && r.p_mw));
    dato('Q neta', mvar(r && r.q_mvar));
  }
  refrescarCampos();
}
/** Distingue un inspector recién montado, cuyo contenido hay que rellenar aunque los datos no cambien. */
let montado = null;
let vez = 0;
function montajes() {
  const e = id('inspector-cuerpo').firstElementChild;
  if (e !== montado) { montado = e; vez += 1; }
  return vez;
}

// ---------- Tablas ----------
function pintarTablas(caso, sol) {
  llenar(id('tabla-buses'), caso.buses.map((b, i) => {
    const r = sol ? sol.buses[i] : null;
    const [t, c] = estadoBus(b, r);
    const v = r || {};
    return [String(b.id), r && r.tipo_efectivo !== r.tipo ? `${r.tipo} → ${r.tipo_efectivo}` : b.tipo,
      num(v.v_pu, 4), num(v.ang_deg, 2), num(v.pg_mw, 1), num(v.qg_mvar, 1),
      num(b.pd_mw, 1), num(b.qd_mvar, 1), num(v.p_mw, 1), num(v.q_mvar, 1), { t, c }];
  }), (j) => j > 1 && j < 10);
  llenar(id('tabla-lineas'), caso.ramas.map((l, i) => {
    const r = resLinea(caso, sol, i);
    const [t, c] = estadoLinea(l, r);
    const v = r || {};
    const limite = l.limite_mva > 0;
    return [nombreLinea(l), num(v.p_desde_mw, 1), num(v.q_desde_mvar, 1), num(v.p_hasta_mw, 1), num(v.q_hasta_mvar, 1),
      num(v.perdidas_mw, 2), limite ? num(l.limite_mva, 0) : RAYA, { t: limite ? num(v.carga_pct, 1) : RAYA, c }, { t, c }];
  }), (j) => j > 0 && j < 8);
  const v = caso.hvdc;
  const r = resHvdc(caso, sol) || {};
  const [t, c] = v ? estadoHvdc(v, resHvdc(caso, sol)) : [];
  // Se da la Q inyectada, como en las consignas; el resultado la mide entrando al enlace.
  const q = (y) => num(esNum(y) ? -y : y, 1);
  llenar(id('tabla-hvdc'), !v ? [] : [
    [`Convertidor ${v.desde}`, num(r.p_desde_mw, 1), q(r.q_desde_mvar), num(r.perdidas_desde_mw, 2), '', ''],
    ['Línea CC', '', '', num(r.perdidas_linea_mw, 2), '', ''],
    [`Convertidor ${v.hasta}`, num(r.p_hasta_mw, 1), q(r.q_hasta_mvar), num(r.perdidas_hasta_mw, 2), '', ''],
    ['Total', '', '', num(r.perdidas_mw, 2), { t: num(r.carga_pct, 1), c }, { t, c }],
  ], (j) => j > 0 && j < 5);
}

function enlazarTabla(tabla, letra) {
  const cuerpo = tabla.tBodies[0];
  const trs = [...cuerpo.rows];
  trs.forEach((tr, i) => {
    const clave = letra === 'h' ? 'h' : letra + i;
    if (!filas.has(clave)) filas.set(clave, []);
    filas.get(clave).push(tr);
    tr.addEventListener('click', () => elegir(clave));
    tr.addEventListener('keydown', (ev) => {
      if (ev.ctrlKey || (ev.key !== 'Enter' && ev.key !== ' ')) return;
      ev.preventDefault();
      elegir(clave, true);
    });
  });
  recorrer(cuerpo, trs, true);
}

// ---------- Convergencia ----------
function pintarCurva() {
  const marco = id('curva');
  if (!app.estado || !marco.offsetParent) return;
  const { solucion: sol, error_calculo: err, tolerancia_pu: tol } = app.estado;
  const historial = (sol || err || {}).historial || [];
  // Se sitúa por posición, no por n: el historial encadena varias resoluciones si actúan límites de Q.
  const pts = historial.map((p, i) => ({ i, p })).filter((x) => esNum(x.p.desajuste_pu));
  const [ancho, alto] = [marco.clientWidth, marco.clientHeight];
  if (!pts.length || ancho < 100 || alto < 60) { marco.replaceChildren(); return; }
  const izq = 52, der = 110, arr = 12, aba = 24;
  const rotulo = (x, y, ancla, t, clase) => { s('text', { x, y, 'text-anchor': ancla, class: clase || '' }, svg).textContent = t; };
  for (const x of pts) x.l = Math.log10(Math.max(x.p.desajuste_pu, 1e-17));
  const lt = Math.log10(tol);
  const min = Math.floor(Math.min(lt, ...pts.map((x) => x.l)) - 0.2);
  const max = Math.ceil(Math.max(lt, ...pts.map((x) => x.l)) + 0.2);
  const X = (i) => izq + 12 + (i / Math.max(1, historial.length - 1)) * (ancho - izq - der - 24);
  const Y = (l) => arr + ((max - l) / (max - min)) * (alto - arr - aba);
  const svg = s('svg', { width: ancho, height: alto, role: 'img', 'aria-label': 'Desajuste por iteración, escala logarítmica' });
  const paso = Math.max(1, Math.ceil((max - min) / Math.max(1, (alto - arr - aba) / 22)));
  for (let e = max; e >= min; e -= paso) {
    s('line', { x1: izq, x2: ancho - der, y1: Y(e), y2: Y(e), class: 'eje' }, svg);
    rotulo(izq - 8, Y(e) + 4, 'end', potencia10(e));
  }
  const pasoX = Math.ceil(historial.length / Math.max(2, (ancho - izq - der) / 40));
  for (let i = 0; i < historial.length; i += pasoX) rotulo(X(i), alto - 6, 'middle', String(historial[i].n));
  s('line', { x1: izq, x2: ancho - der, y1: Y(lt), y2: Y(lt), class: 'tolerancia' }, svg);
  rotulo(ancho - der + 8, Y(lt) + 4, 'start', 'Tolerancia', 'rotulo');
  s('polyline', { points: pts.map((x) => `${X(x.i)},${Y(x.l)}`).join(' '), class: 'serie' }, svg);
  for (const x of pts) {
    const g = s('g', {}, svg);
    s('circle', { cx: X(x.i), cy: Y(x.l), r: historial.length > 25 ? 3 : 4, class: 'marca' }, g);
    s('circle', { cx: X(x.i), cy: Y(x.l), r: 12, class: 'diana' }, g);
    s('title', {}, g).textContent = `${x.p.n}: ${cientifico(x.p.desajuste_pu)} p.u., bus ${x.p.bus}`;
  }
  marco.replaceChildren(svg);
}

// ---------- Pintado ----------
function pintarMandos() {
  if (!app.estado) return;
  const e = app.estado;
  const libre = app.conectado === true && !app.ocupado;
  const n = cambios.size;
  habilitar(id('b-calcular'), libre);
  poner(id('b-calcular'), app.ocupado === 'calcular' ? 'Calculando' : 'Calcular');
  habilitar(id('b-descartar'), n > 0 && !app.ocupado);
  for (const b of id('inspector').querySelectorAll('.optimizar')) {
    habilitar(b, libre);
    poner(b, app.ocupado === 'optimizar' ? 'Optimizando' : 'Optimizar HVDC');
  }
  id('p-red').classList.toggle('con-cambios', n > 0);
  marcar();
  const avisos = e.solucion ? e.solucion.avisos.length : 0;
  siCambia('marcas', [e.caso_n, n, avisos, e.error_calculo && e.error_calculo.clase, diagrama && diagrama.omitidas], () => {
    const etiqueta = (clase, texto, titulo) => {
      const b = h('button', 'marca ' + clase, texto);
      b.type = 'button';
      b.title = titulo;
      b.addEventListener('click', () => elegir(null));
      return b;
    };
    id('marcas').replaceChildren(...[
      e.caso_n ? h('span', 'caso', `Caso ${e.caso_n}`) : null,
      e.error_calculo ? etiqueta('error', nombreError(e.error_calculo), 'Resumen') : null,
      n ? h('span', 'marca cambio', `${n} sin calcular`) : null,
      avisos ? etiqueta('aviso', `${avisos} ${avisos === 1 ? 'aviso' : 'avisos'}`, e.solucion.avisos.join('\n')) : null,
      diagrama && diagrama.omitidas.length ? h('span', 'marca aviso', `Sin dibujar: ${diagrama.omitidas.join(', ')}`) : null,
    ].filter(Boolean));
  });
  id('v-red').classList.toggle('desfasada', n > 0);
}

const forma = (c) => [c.buses.map((b) => [b.id, b.tipo]), c.generadores.map((g) => g.bus), c.ramas.map(nombreLinea), c.hvdc ? nombreLinea(c.hvdc) : null];

export function iniciarRed(alCambiarVista) {
  irA = alCambiarVista;
  const elegirTabla = pestanas(id('tabs-tablas'), (b) => { recordar('tabla', b.id); plegar(false); pintarCurva(); });
  const plegar = (si) => {
    id('v-red').classList.toggle('plegada', si);
    id('b-plegar').setAttribute('aria-expanded', String(!si));
    id('b-plegar').setAttribute('aria-label', si ? 'Mostrar tablas' : 'Plegar tablas');
    id('b-plegar').title = si ? 'Mostrar tablas' : 'Plegar tablas';
    recordar('plegada', si);
  };
  const plegada = leer('plegada') === 'true';
  elegirTabla(id(leer('tabla')) || id('p-t-buses'));
  plegar(plegada);
  id('b-plegar').addEventListener('click', () => plegar(!id('v-red').classList.contains('plegada')));
  divisor(id('div-tablas'), { clave: 'alto-tablas', porDefecto: (t) => Math.min(328, t * 0.31), min: 96, resto: 240, alCambiar: pintarCurva });

  id('inspector').addEventListener('submit', (ev) => { ev.preventDefault(); calcular(); });
  id('b-calcular').addEventListener('click', (ev) => { if (ev.currentTarget.getAttribute('aria-disabled') === 'true') ev.preventDefault(); });
  alPulsar(id('b-descartar'), descartar);
  id('v-red').addEventListener('keydown', (ev) => { if (ev.key === 'Escape' && elegida) deseleccionar(); });
  new ResizeObserver(() => { if (diagrama) diagrama.ajustar(); }).observe(id('unifilar'));
  new ResizeObserver(pintarCurva).observe(id('curva'));

  suscribir(() => {
    const e = app.estado;
    if (!e) return;
    const { publicacion, captura, herramientas, archivo, modificado, ...calculo } = e;
    siCambia('calculo', calculo, () => {
      siCambia('forma', forma(e.caso), () => {
        // Otra red: se rehace todo lo que depende de sus elementos.
        for (const t of ['tabla-buses', 'tabla-lineas', 'tabla-hvdc']) {
          const nuevo = document.createElement('tbody');
          id(t).tBodies[0].replaceWith(nuevo);
        }
        diagrama = crearUnifilar(marcoNuevo(), e.caso, elegir);
        filas.clear();
        cambios.clear();
        revisados.clear();
        elegida = null;
        pintarTablas(e.caso, e.solucion);
        enlazarTabla(id('tabla-buses'), 'b');
        enlazarTabla(id('tabla-lineas'), 'l');
        enlazarTabla(id('tabla-hvdc'), 'h');
        id('p-t-hvdc').hidden = !e.caso.hvdc;
        if (!e.caso.hvdc && id('p-t-hvdc').getAttribute('aria-selected') === 'true') elegirTabla(id('p-t-buses'));
        montarInspector();
        diagrama.ajustar();
      });
      depurar();
      diagrama.pintar(e.caso, e.solucion);
      pintarTablas(e.caso, e.solucion);
      pintarInspector();
      llenar(id('tabla-iteraciones'), ((e.solucion || e.error_calculo || {}).historial || []).map((p) => [String(p.n), cientifico(p.desajuste_pu), String(p.bus)]), () => true);
      pintarCurva();
    });
    pintarMandos();
  });
}
/** Un contenedor nuevo por diagrama: el anterior se va con sus escuchas. */
function marcoNuevo() {
  const viejo = id('unifilar');
  const interior = h('div', 'unifilar-caja');
  viejo.replaceChildren(interior);
  return interior;
}
