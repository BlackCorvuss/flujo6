// Diagrama unifilar con posiciones fijas y criterios de estado de cada elemento.
import { s, poner, num, RAYA, esNum, recorrer } from './base.js';

// ---------- Estado de los elementos ----------
const EPS = 1e-6;
export function estadoBus(b, r) {
  if (!r) return [RAYA, ''];
  const partes = [];
  // Con vmin = vmax el dato es una consigna, no un margen de operación.
  if (b.vmax_pu > b.vmin_pu) {
    if (r.v_pu < b.vmin_pu - EPS) partes.push('Tensión baja');
    if (r.v_pu > b.vmax_pu + EPS) partes.push('Tensión alta');
  }
  if (r.tipo_efectivo !== r.tipo) partes.push('Límite de Q');
  return partes.length ? [partes.join(', '), 'cuidado'] : ['Normal', ''];
}
export function estadoLinea(l, r) {
  if (!l.en_servicio) return ['Abierta', 'tenue'];
  if (!r) return [RAYA, ''];
  if (!(l.limite_mva > 0)) return ['Sin límite', ''];
  if (r.carga_pct > 100) return ['Sobrecarga', 'malo'];
  return r.carga_pct > 80 ? ['Cerca del límite', 'cuidado'] : ['Normal', ''];
}
export function estadoHvdc(v, r) {
  const [t, c] = estadoLinea({ en_servicio: v.en_servicio, limite_mva: v.nominal_mva }, r);
  return [v.en_servicio ? t : 'Fuera de servicio', c];
}
export const resLinea = (caso, sol, i) => (sol && caso.ramas[i].en_servicio ? sol.ramas[i] : null);
export const resHvdc = (caso, sol) => (sol && sol.hvdc && caso.hvdc && caso.hvdc.en_servicio ? sol.hvdc : null);
export const nombreLinea = (r) => `${r.desde}-${r.hasta}`;
// Un decimal junto al umbral: «100 %» con sobrecarga sería contradictorio.
export const textoCarga = (pct) => `${num(pct, Math.abs(pct - 100) < 1 ? 1 : 0)} %`;

// ---------- Geometría (lienzo de 1000 × 560) ----------
// texto: x, y, ancla; en fila si es horizontal. gen y carga: posición y lado de los rótulos.
const BUSES = {
  1: { barra: [150, 124, 150, 400], texto: [150, 76, 'middle'], gen: { c: [84, 200], cable: 'M100 200H150', t: [84, 236, 'middle'] }, carga: { d: 'M150 400V430', p: [150, 428], t: [162, 430, 'start'] } },
  2: { barra: [300, 84, 700, 84], texto: [300, 70, 'start'], fila: true, gen: { c: [560, 30], cable: 'M560 46V84', t: [584, 27, 'start'] }, carga: { d: 'M680 84V52', p: [680, 54], arriba: true, t: [696, 48, 'start'] } },
  3: { barra: [850, 124, 850, 400], texto: [850, 76, 'middle'], gen: { c: [916, 200], cable: 'M900 200H850', t: [916, 236, 'middle'] }, carga: { d: 'M850 400V430', p: [850, 428], t: [866, 430, 'start'] } },
  4: { barra: [300, 290, 430, 290], texto: [288, 294, 'end'], carga: { d: 'M340 290V322', p: [340, 320], t: [340, 353, 'middle'] } },
  5: { barra: [250, 470, 750, 470], texto: [250, 493, 'start'], fila: true, carga: { d: 'M500 470V500', p: [500, 498], t: [516, 495, 'start'] } },
  6: { barra: [570, 290, 700, 290], texto: [712, 294, 'start'], carga: { d: 'M655 290V322', p: [655, 320], t: [655, 353, 'middle'] } },
};
// x, y: punto del rótulo. sentido: ángulo de la flecha ahí cuando P va de «desde» a «hasta».
const LINEAS = {
  '1-2': { d: 'M150 180H320V84', x: 235, y: 180, sentido: 0 },
  '1-4': { d: 'M150 240H320V290', x: 235, y: 240, sentido: 0 },
  '1-5': { d: 'M150 380H270V470', x: 210, y: 380, sentido: 0 },
  '2-3': { d: 'M690 84V180H850', x: 770, y: 180, sentido: 0 },
  '2-4': { d: 'M400 84V290', x: 400, y: 150, sentido: 90 },
  '2-5': { d: 'M500 84V470', x: 500, y: 407, sentido: 90 },
  '2-6': { d: 'M600 84V290', x: 600, y: 150, sentido: 90 },
  '3-5': { d: 'M850 380H730V470', x: 790, y: 380, sentido: 180 },
  '3-6': { d: 'M850 240H680V290', x: 765, y: 240, sentido: 180 },
  '4-5': { d: 'M400 290V470', x: 400, y: 407, sentido: 90 },
  '5-6': { d: 'M600 470V290', x: 600, y: 407, sentido: 270 },
};
const ENLACES = {
  '1-5': {
    ca: 'M150 350H56V439M690 519V470', cc: 'M56 471V535H674', x: 300, y: 535, sentido: 0,
    convertidores: [
      { x: 56, y: 455, giro: 0, t: [80, 452, 'start'] },
      { x: 690, y: 535, giro: 1, t: [714, 532, 'start'] },
    ],
  },
};
const ANCHO = 1000;
const ALTO = 560;
const RENGLON = 17;
const FLECHA = 'M-8 -7L9 0L-8 7Z';

const rotulo = (padre, x, y, ancla, clase) => s('text', { x, y, 'text-anchor': ancla || 'start', class: clase || '' }, padre);

/** Dibuja la red en `marco`. `alElegir(clave, conTeclado)` recibe 'b0', 'l3' o 'h'. */
export function crearUnifilar(marco, caso, alElegir) {
  const svg = s('svg', { viewBox: `0 0 ${ANCHO} ${ALTO}`, class: 'unifilar', role: 'group', 'aria-label': 'Unifilar' });
  const grupos = new Map();
  const lineas = [];
  const buses = [];
  const omitidas = [];
  let enlace = null;

  const grupo = (clave, clase) => {
    const g = s('g', { class: 'elemento ' + clase, role: 'button' }, svg);
    s('title', {}, g);
    grupos.set(clave, g);
    g.addEventListener('click', () => alElegir(clave, false));
    g.addEventListener('keydown', (ev) => {
      if (ev.ctrlKey || (ev.key !== 'Enter' && ev.key !== ' ')) return;
      ev.preventDefault();
      alElegir(clave, true);
    });
    return g;
  };

  const usadas = new Set();
  caso.ramas.forEach((r, i) => {
    let clave = nombreLinea(r);
    let giro = 0;
    if (!LINEAS[clave]) { clave = `${r.hasta}-${r.desde}`; giro = 180; }
    const p = LINEAS[clave];
    if (!p || usadas.has(clave)) { omitidas.push(nombreLinea(r)); return; }
    usadas.add(clave);
    const g = grupo('l' + i, 'linea');
    for (const clase of ['halo', 'trazo', 'toque']) s('path', { d: p.d, class: clase }, g);
    const horizontal = p.sentido % 180 === 0;
    const flecha = s('path', { d: FLECHA, class: 'flecha' }, g);
    // Seccionador abierto: hueco en la línea, dos contactos y la cuchilla levantada.
    const corte = s('g', { class: 'corte', transform: `translate(${p.x} ${p.y}) rotate(${horizontal ? 0 : 90})` }, g);
    s('path', { d: 'M-15 0H15', class: 'hueco' }, corte);
    s('path', { d: 'M-15 0L11 -13', class: 'cuchilla' }, corte);
    for (const cx of [-15, 15]) s('circle', { cx, cy: 0, r: 3, class: 'relleno' }, corte);
    const [x, ys, ancla] = horizontal ? [p.x, [-10, 20], 'middle'] : [p.x + 14, [-3, 14], 'start'];
    lineas.push({
      i, g, flecha, x: p.x, y: p.y, sentido: p.sentido + giro,
      p: rotulo(g, x, p.y + ys[0], ancla), carga: rotulo(g, x, p.y + ys[1], ancla, 'suave'),
    });
  });

  if (caso.hvdc) {
    const v = caso.hvdc;
    const directo = ENLACES[nombreLinea(v)];
    const p = directo || ENLACES[`${v.hasta}-${v.desde}`];
    if (!p) omitidas.push(`HVDC ${nombreLinea(v)}`);
    else {
      const g = grupo('h', 'hvdc');
      s('path', { d: p.ca + p.cc, class: 'halo' }, g);
      s('path', { d: p.ca, class: 'trazo' }, g);
      s('path', { d: p.cc, class: 'trazo cc' }, g);
      s('path', { d: p.cc, class: 'interior' }, g);
      s('path', { d: p.ca + p.cc, class: 'toque' }, g);
      const extremos = p.convertidores.map((c) => {
        const t = s('g', { transform: `translate(${c.x} ${c.y})` }, g);
        s('rect', { x: -16, y: -16, width: 32, height: 32, class: 'simbolo caja' }, t);
        s('path', { d: c.giro ? 'M-16 -16L16 16M1 -7q3 -6 6 0t6 0M-13 7h10m0 4h-10' : 'M-16 16L16 -16M-13 -7q3 -6 6 0t6 0M3 7h10m0 4h-10', class: 'simbolo' }, t);
        return { p: rotulo(g, ...c.t), q: rotulo(g, c.t[0], c.t[1] + RENGLON, c.t[2], 'suave') };
      });
      const flecha = s('path', { d: FLECHA, class: 'flecha' }, g);
      enlace = {
        g, flecha, x: p.x, y: p.y, sentido: p.sentido + (directo ? 0 : 180),
        extremos: directo ? extremos : extremos.reverse(),
        p: rotulo(g, p.x - 24, p.y - 11, 'end', 'fuerte'), carga: rotulo(g, p.x + 24, p.y - 11, 'start', 'suave'),
      };
      enlace.p.textContent = 'HVDC';
    }
  }

  caso.buses.forEach((b, i) => {
    const p = BUSES[b.id];
    if (!p) { omitidas.push(`Bus ${b.id}`); return; }
    const g = grupo('b' + i, 'bus');
    const [x1, y1, x2, y2] = p.barra;
    s('line', { x1, y1, x2, y2, class: 'halo' }, g);
    s('line', { x1, y1, x2, y2, class: 'toque' }, g);
    const n = { i, g };
    if (p.gen && caso.generadores.some((x) => x.bus === b.id)) {
      const [x, y] = p.gen.c;
      s('path', { d: p.gen.cable, class: 'simbolo' }, g);
      s('circle', { cx: x, cy: y, r: 16, class: 'simbolo caja' }, g);
      s('path', { d: `M${x - 9} ${y}q4.5 -9 9 0t9 0`, class: 'simbolo' }, g);
      n.gen = [rotulo(g, ...p.gen.t), rotulo(g, p.gen.t[0], p.gen.t[1] + RENGLON, p.gen.t[2], 'suave')];
    }
    if (p.carga) {
      const c = s('g', {}, g);
      s('path', { d: p.carga.d, class: 'simbolo' }, c);
      s('path', { d: 'M-7 0H7L0 13Z', class: 'relleno', transform: `translate(${p.carga.p.join(' ')})${p.carga.arriba ? ' rotate(180)' : ''}` }, c);
      n.cargaG = c;
      n.carga = [rotulo(c, ...p.carga.t), rotulo(c, p.carga.t[0], p.carga.t[1] + RENGLON, p.carga.t[2], 'suave')];
    }
    s('line', { x1, y1, x2, y2, class: 'barra' }, g);
    const [tx, ty, ancla] = p.texto;
    if (p.fila) {
      const t = rotulo(g, tx, ty, ancla);
      [n.nombre, n.v, n.ang] = ['fuerte', '', 'suave'].map((clase, k) => s('tspan', { class: clase, dx: k ? 12 : 0 }, t));
    } else {
      n.nombre = rotulo(g, tx, ty, ancla, 'fuerte');
      n.v = rotulo(g, tx, ty + RENGLON, ancla);
      n.ang = rotulo(g, tx, ty + 2 * RENGLON, ancla, 'suave');
    }
    buses.push(n);
  });

  // Los escuchas van en el marco: Chromium hace tabulable un <svg> que tenga escuchas de foco.
  recorrer(marco, [...buses, ...lineas, ...(enlace ? [enlace] : [])].map((x) => x.g));
  marco.replaceChildren(svg);

  /** Rótulos legibles en ventanas pequeñas y contenidos en las grandes. */
  function ajustar() {
    const escala = Math.min(marco.clientWidth / ANCHO, marco.clientHeight / ALTO);
    if (escala > 0) svg.style.fontSize = `${Math.max(11, Math.min(15.5, 13 / escala)).toFixed(2)}px`;
  }

  /** Grosor según la carga; el mismo para las líneas y el enlace. */
  function nivel(g, pct, enServicio) {
    g.classList.remove('g1', 'g2', 'g3', 'g4');
    g.classList.add(pct > 100 ? 'g4' : pct > 80 ? 'g3' : pct > 50 ? 'g2' : 'g1');
    g.classList.toggle('fuera', !enServicio);
  }
  function orientar(n, visible, invertida) {
    n.flecha.setAttribute('visibility', visible ? 'visible' : 'hidden');
    n.flecha.setAttribute('transform', `translate(${n.x} ${n.y}) rotate(${n.sentido + (invertida ? 180 : 0)})`);
  }
  function describir(g, texto) {
    poner(g.firstElementChild, texto);
    g.setAttribute('aria-label', texto);
  }

  function pintar(c, sol) {
    for (const n of lineas) {
      const l = c.ramas[n.i];
      const r = resLinea(c, sol, n.i);
      const [est, clase] = estadoLinea(l, r);
      const pct = r && l.limite_mva > 0 ? r.carga_pct : null;
      nivel(n.g, pct, l.en_servicio);
      const p = r ? r.p_desde_mw : 0;
      orientar(n, Math.abs(p) >= 0.05, p < 0);
      poner(n.p, r ? `${num(Math.abs(p), 1)} MW` : l.en_servicio ? RAYA : '');
      poner(n.carga, pct === null ? '' : (clase === 'malo' ? '▲' : '') + textoCarga(pct));
      const [de, a] = p < 0 ? [l.hasta, l.desde] : [l.desde, l.hasta];
      describir(n.g, `Línea ${nombreLinea(l)}` + (r ? ` · ${num(Math.abs(p), 1)} MW de ${de} a ${a}${pct === null ? '' : ` · ${textoCarga(pct)}`}` : '') + (est === RAYA ? '' : ` · ${est}`));
    }
    for (const n of buses) {
      const b = c.buses[n.i];
      const r = sol ? sol.buses[n.i] : null;
      const [est, clase] = estadoBus(b, r);
      n.g.classList.toggle('anomalo', !!clase);
      poner(n.nombre, `Bus ${b.id}`);
      poner(n.v, r ? `${clase ? '▲ ' : ''}${num(r.v_pu, 3)} p.u.` : RAYA);
      poner(n.ang, r ? `${num(r.ang_deg, 2)}°` : '');
      if (n.gen) { poner(n.gen[0], r ? `${num(r.pg_mw, 1)} MW` : RAYA); poner(n.gen[1], r ? `${num(r.qg_mvar, 1)} MVAr` : ''); }
      if (n.carga) {
        n.cargaG.setAttribute('visibility', b.pd_mw || b.qd_mvar ? 'visible' : 'hidden');
        poner(n.carga[0], `${num(b.pd_mw, 1)} MW`);
        poner(n.carga[1], `${num(b.qd_mvar, 1)} MVAr`);
      }
      describir(n.g, `Bus ${b.id} · ${b.tipo}` + (r ? ` · ${num(r.v_pu, 3)} p.u. · ${num(r.ang_deg, 2)}° · ${est}` : ''));
    }
    if (enlace && c.hvdc) {
      const v = c.hvdc;
      const r = resHvdc(c, sol);
      const [est, clase] = estadoHvdc(v, r);
      const pct = r && esNum(r.carga_pct) ? r.carga_pct : null;
      nivel(enlace.g, pct, v.en_servicio);
      // Con muy poca potencia, las pérdidas entran por los dos extremos y no hay un sentido que indicar.
      orientar(enlace, !!r && Math.abs(r.p_desde_mw) >= 0.05 && r.p_desde_mw * r.p_hasta_mw < 0, r && r.p_desde_mw < 0);
      const lados = r ? [[r.p_desde_mw, r.q_desde_mvar], [r.p_hasta_mw, r.q_hasta_mvar]] : [];
      enlace.extremos.forEach((x, i) => {
        poner(x.p, r ? `${num(Math.abs(lados[i][0]), 1)} MW` : '');
        // El resultado mide la Q que entra al enlace; se rotula la inyectada en la red.
        poner(x.q, r ? `${num(-lados[i][1], 1)} MVAr` : '');
      });
      poner(enlace.carga, r ? `${clase === 'malo' ? '▲ ' : ''}${textoCarga(pct)}` : v.en_servicio ? RAYA : est);
      describir(enlace.g, `HVDC ${nombreLinea(v)} · ${est}` + (r ? ` · ${textoCarga(pct)} · pérdidas ${num(r.perdidas_mw, 2)} MW` : ''));
    }
  }

  function marcar(elegida, pendientes) {
    for (const [clave, g] of grupos) {
      g.classList.toggle('elegido', clave === elegida);
      g.setAttribute('aria-pressed', String(clave === elegida));
      g.classList.toggle('pendiente', pendientes.has(clave));
    }
  }

  return { pintar, marcar, ajustar, omitidas, enfocar: (clave) => { const g = grupos.get(clave); if (g) g.focus(); } };
}
