// Estado compartido con el programa: consultas, órdenes y franjas de aviso.
import { id, h, poner } from './base.js';

export const app = { estado: null, conectado: null, ocupado: null, vista: 'red' };
const oyentes = [];
/** `f` se ejecuta con cada cambio de estado, conexión u orden en curso. */
export const suscribir = (f) => oyentes.push(f);
export const pintar = () => { for (const f of oyentes) f(); };

export class ErrorServidor extends Error {}

/** GET si no hay cuerpo. `limite` 0: sin límite, porque la respuesta espera a un diálogo nativo. */
export async function pedir(ruta, cuerpo, limite = 30000) {
  const control = new AbortController();
  const reloj = limite ? setTimeout(() => control.abort(), limite) : 0;
  try {
    const r = await fetch(ruta, {
      cache: 'no-store', signal: control.signal,
      ...(cuerpo === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cuerpo) }),
    });
    let datos = null;
    try { datos = await r.json(); } catch (e) { if (control.signal.aborted) throw e; }
    if (!r.ok) throw Object.assign(new ErrorServidor((datos && datos.error) || `Error ${r.status}`), { codigo: r.status });
    if (!datos) throw new ErrorServidor('Respuesta no válida');
    return datos;
  } finally {
    clearTimeout(reloj);
  }
}
export const mensaje = (e) => (e instanceof ErrorServidor ? e.message : 'El programa no responde');

// ---------- Franjas ----------
const franjas = new Map();
const cerradas = new Map(); // clave -> texto que el usuario ya cerró
/** Una franja por clave; sin texto, se retira. `cerrable` añade el botón de cierre. */
export function franja(clave, texto, { clase = 'error', cerrable = false } = {}) {
  if (!texto) cerradas.delete(clave); else if (cerradas.get(clave) === texto) return;
  const previa = franjas.get(clave);
  if (previa && previa.texto === texto) return;
  if (previa) { previa.e.remove(); clearTimeout(previa.reloj); franjas.delete(clave); }
  if (!texto) return;
  const e = h('div', 'franja ' + clase, h('span', '', texto));
  e.setAttribute('role', clase === 'error' ? 'alert' : 'status');
  if (cerrable) {
    const b = h('button', 'cerrar', '×');
    b.type = 'button';
    b.setAttribute('aria-label', 'Cerrar');
    b.addEventListener('click', () => { franja(clave, null); cerradas.set(clave, texto); });
    e.append(b);
  }
  id('franjas').append(e);
  franjas.set(clave, { e, texto, reloj: clase === 'error' ? 0 : setTimeout(() => franja(clave, null), 6000) });
}
export function avisarError(e) {
  franja('accion', null);
  franja('accion', mensaje(e), { cerrable: true });
}
export const anunciar = (t) => poner(id('anuncio'), t);

// ---------- Estado ----------
// Sube al terminar cada orden: un estado pedido antes de ese momento puede ser anterior y se descarta.
let turno = 0;
let temporizador = 0;
let consultando = false;
let fallos = 0;

function recibir(e) {
  app.estado = e;
  app.conectado = true;
  fallos = 0;
  pintar();
}

function programar(ms) {
  clearTimeout(temporizador);
  temporizador = setTimeout(consultar, ms);
}

export async function consultar() {
  if (consultando) return;
  consultando = true;
  const inicio = turno;
  try {
    const e = await pedir('/api/estado', undefined, 5000);
    if (inicio === turno && e.caso) recibir(e);
  } catch {
    if (inicio === turno) {
      fallos += 1;
      // Un tropiezo suelto no es una desconexión.
      if (fallos > 1 || !app.estado) { app.conectado = false; pintar(); }
    }
  }
  consultando = false;
  programar(fallos > 1 ? Math.min(500 * 2 ** fallos, 8000) : 1000);
}

/** Orden exclusiva: bloquea las demás hasta la respuesta. Devuelve el Estado (u otro objeto) o null si falla. */
export async function ordenar(accion, cuerpo = {}, { limite = 60000, antes } = {}) {
  if (app.ocupado || !app.conectado) return null;
  app.ocupado = accion;
  franja('accion', null);
  anunciar('');
  pintar();
  let r = null;
  let error = null;
  try { r = await pedir('/api/' + accion, cuerpo, limite); } catch (e) { error = e; }
  turno += 1;
  app.ocupado = null;
  if (error) { avisarError(error); pintar(); } else if (r.caso) {
    if (antes) antes(r); // aún con el estado anterior en `app.estado`
    recibir(r);
  } else pintar();
  programar(150);
  return r;
}

/** Orden que no bloquea (detener, npcap, wireshark). */
export async function lanzar(accion, limite = 60000) {
  const inicio = turno;
  franja('accion', null);
  try {
    const e = await pedir('/api/' + accion, {}, limite);
    if (inicio === turno) { turno += 1; recibir(e); }
  } catch (e) { avisarError(e); }
  programar(150);
}

export const wireshark = () => (app.estado && app.estado.herramientas && app.estado.herramientas.wireshark) || { estado: 'preparando', progreso_pct: 0, error: null };
export const wiresharkListo = () => app.conectado === true && wireshark().estado === 'listo';
/** Texto para el title de lo que depende de Wireshark, o '' si está listo. */
export const motivoWireshark = () => ({ listo: '', error: 'Wireshark no disponible' }[wireshark().estado] ?? 'Preparando Wireshark');
