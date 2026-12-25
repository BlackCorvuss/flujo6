// Vista Verificación: decodifica lo publicable y lo compara con el cálculo.
import { id, h, poner, num, hora, RAYA, esNum, habilitar, alPulsar, llenar } from './base.js';
import { app, pedir, mensaje, suscribir, wiresharkListo, motivoWireshark } from './nucleo.js';

let resultado = null; // {clave, caso_n, r} o {clave, caso_n, error}
let intentada = null;
let enCurso = false;

const claveActual = () => `${app.estado.caso_n}/${app.estado.captura ? app.estado.captura.sesion : ''}`;
const posible = () => wiresharkListo() && !!app.estado.solucion && !app.ocupado;

async function verificar() {
  if (enCurso || !app.estado || !posible()) return;
  const clave = claveActual();
  const { caso_n } = app.estado;
  enCurso = true;
  intentada = clave;
  pintar();
  try { resultado = { clave, caso_n, r: await pedir('/api/verificar', {}, 60000) }; } catch (e) { resultado = { clave, caso_n, error: mensaje(e) }; }
  enCurso = false;
  pintar();
}

/** Una vez por cálculo: un error no provoca reintentos en bucle. */
export function alEntrarVerificacion() {
  if (app.estado && app.vista === 'verificacion' && posible() && intentada !== claveActual()) verificar();
}

let pintado = null;
function pintar() {
  if (!app.estado) return;
  habilitar(id('b-verificar'), !enCurso && posible(), motivoWireshark() || (app.estado.solucion ? '' : 'Sin solución'));
  poner(id('b-verificar'), enCurso ? 'Verificando' : 'Verificar');
  const caja = id('dictamen');
  const { r, error } = resultado || {};
  const viejo = resultado && resultado.clave !== claveActual();
  caja.className = 'dictamen' + (!resultado || enCurso ? '' : viejo ? ' viejo' : error || !r.ok ? ' mal' : ' bien');
  const fallos = r ? [...r.pruebas, ...r.valores].filter((x) => !x.ok).length : 0;
  poner(caja, enCurso || !resultado ? '' : error || `${r.ok ? 'Correcto' : `${fallos} ${fallos === 1 ? 'fallo' : 'fallos'}`} · Caso ${resultado.caso_n} · ${hora(r.hora_ms)}${viejo ? ' · Anterior al cálculo actual' : ''}`);
  if (pintado === resultado) return;
  pintado = resultado;
  const primeroFallos = (lista) => [...lista].sort((a, b) => a.ok - b.ok);
  id('pruebas').replaceChildren(...(r ? primeroFallos(r.pruebas) : []).map((p) => {
    const li = h('li', p.ok ? 'bien' : 'mal', h('span', 'signo', p.ok ? '✓' : '✕'), h('span', 'prueba', p.nombre), h('span', 'suave', p.detalle || ''));
    li.firstChild.setAttribute('role', 'img');
    li.firstChild.setAttribute('aria-label', p.ok ? 'Correcto' : 'Fallo');
    return li;
  }));
  const celda = (x) => ({ t: num(x, 4), titulo: esNum(x) ? String(x).replace('.', ',') : '' });
  const tabla = id('tabla-valores');
  llenar(tabla, (r ? primeroFallos(r.valores) : []).map((v) => [v.senal, v.unidad || RAYA, celda(v.calculado), celda(v.goose), celda(v.ngvl),
    v.ok ? { t: 'Correcto' } : { t: 'Fallo', c: 'malo' }]), (j) => j > 1 && j < 5);
  [...tabla.tBodies[0].rows].forEach((tr, i) => tr.classList.toggle('falla', !!r && i < r.valores.filter((v) => !v.ok).length));
  id('v-verificacion').querySelector('.ver-cuerpo').hidden = !r;
}

export function iniciarVerificacion() {
  alPulsar(id('b-verificar'), verificar);
  suscribir(() => { pintar(); alEntrarVerificacion(); });
}
