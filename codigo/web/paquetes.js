// Vista Paquetes: lista virtualizada, filtro de Wireshark, árbol de detalle y hexadecimal.
import { id, h, poner, hora, habilitar, alPulsar, divisor, siCambia } from './base.js';
import { app, pedir, mensaje, lanzar, suscribir, wiresharkListo, motivoWireshark, ErrorServidor } from './nucleo.js';

const ALTO_FILA = 22;
const MAXIMO = 2000;
const SONDEO_MS = 600;

let sesion = null;
let paquetes = []; // en orden, hasta MAXIMO
let visibles = [];
let elegido = null; // número
let pausado = false;
let seguir = true;
let filtro = '';
let admitidos = null; // Set de números, o null sin filtro
let filtradoHasta = 0;
let filtrando = false;
let finFiltro = 0;
let sondeando = false;
let reloj = 0;

const activa = () => app.vista === 'paquetes' && !document.hidden;
const ultimo = () => (paquetes.length ? paquetes[paquetes.length - 1].n : 0);

// ---------- Sondeo ----------
async function sondear() {
  clearTimeout(reloj);
  if (sondeando || !activa()) return;
  sondeando = true;
  try {
    if (!pausado && app.conectado) await traer();
  } catch { /* la conexión la vigila la consulta de estado */ }
  sondeando = false;
  if (activa()) reloj = setTimeout(sondear, SONDEO_MS);
}

async function traer() {
  let r = await pedir(`/api/paquetes?desde=${ultimo()}`, undefined, 10000);
  if (r.sesion !== sesion) {
    const parcial = ultimo() > 0;
    vaciar(r.sesion);
    if (parcial) r = await pedir('/api/paquetes?desde=0', undefined, 10000);
    if (r.sesion !== sesion) return; // volvió a cambiar: en el siguiente sondeo
  }
  if (pausado) return;
  const nuevos = r.paquetes.filter((p) => p.n > ultimo());
  if (nuevos.length) {
    paquetes = paquetes.concat(nuevos).slice(-MAXIMO);
    // Al caer paquetes por arriba, se mantienen quietas las filas que se están leyendo.
    const caidos = visibles.filter((p) => p.n < paquetes[0].n).length;
    recalcular();
    if (!seguir && caidos) id('lista').scrollTop -= caidos * ALTO_FILA;
  }
  refiltrar();
}

function vaciar(nueva) {
  sesion = nueva;
  paquetes = [];
  admitidos = filtro ? new Set() : null;
  filtradoHasta = 0;
  seleccionar(null);
  recalcular();
}

// ---------- Filtro ----------
async function refiltrar(ya) {
  if (!filtro || filtrando || !wiresharkListo() || !paquetes.length) return;
  if (!ya && (ultimo() <= filtradoHasta || performance.now() - finFiltro < 1500)) return;
  const [f, ses, hasta] = [filtro, sesion, ultimo()];
  filtrando = true;
  pintarBarra();
  let numeros = null;
  let error = null;
  try { ({ numeros } = await pedir('/api/filtrar', { filtro: f })); } catch (e) { error = e; }
  filtrando = false;
  finFiltro = performance.now();
  if (f !== filtro || ses !== sesion) { refiltrar(true); return; }
  if (error) {
    fallar(mensaje(error));
    // Con un filtro mal escrito no se reintenta; con otro fallo, sí.
    if (error instanceof ErrorServidor && error.codigo === 400) { filtro = ''; admitidos = null; }
  } else {
    fallar('');
    admitidos = new Set(numeros);
    filtradoHasta = hasta;
  }
  recalcular();
}
function fallar(texto) {
  poner(id('filtro-error'), texto);
  id('filtro').parentElement.classList.toggle('invalido', !!texto);
  if (texto) id('filtro').setAttribute('aria-invalid', 'true'); else id('filtro').removeAttribute('aria-invalid');
}
function aplicarFiltro() {
  const t = id('filtro').value.trim();
  if (t && !wiresharkListo()) return;
  fallar('');
  if (t === filtro && t) { refiltrar(true); return; }
  filtro = t;
  admitidos = null;
  filtradoHasta = 0;
  recalcular();
  refiltrar(true);
}

// ---------- Lista virtualizada ----------
const filas = [];
let cuadro = 0;
const COLUMNAS = ['num', '', '', '', '', 'num', ''];

function recalcular() {
  visibles = admitidos ? paquetes.filter((p) => admitidos.has(p.n)) : paquetes;
  id('lista-cuerpo').style.height = `${visibles.length * ALTO_FILA}px`;
  id('lista').setAttribute('aria-rowcount', String(visibles.length + 1));
  id('lista-vacia').hidden = visibles.length > 0;
  if (seguir) alFinal();
  pintarLista();
  pintarBarra();
}
function alFinal() {
  const caja = id('lista');
  caja.scrollTop = caja.scrollHeight;
}
const indice = (n) => visibles.findIndex((p) => p.n === n);

function pintarLista() {
  cancelAnimationFrame(cuadro);
  cuadro = 0;
  const caja = id('lista');
  const cuerpo = id('lista-cuerpo');
  const primera = Math.max(0, Math.floor(caja.scrollTop / ALTO_FILA) - 4);
  const cuantas = Math.min(visibles.length - primera, Math.ceil(caja.clientHeight / ALTO_FILA) + 8);
  for (let k = 0; k < Math.max(cuantas, filas.length); k += 1) {
    let f = filas[k];
    if (k >= cuantas) { f.hidden = true; continue; }
    if (!f) {
      f = h('div', 'fila', ...COLUMNAS.map((c) => { const x = h('span', c); x.setAttribute('role', 'gridcell'); return x; }));
      f.setAttribute('role', 'row');
      f.id = 'fila-' + k;
      f.addEventListener('mousedown', (ev) => { if (!ev.button) elegir(Number(f.dataset.n)); });
      filas.push(f);
      cuerpo.append(f);
    }
    const p = visibles[primera + k];
    f.hidden = false;
    f.style.transform = `translateY(${(primera + k) * ALTO_FILA}px)`;
    if (f.dataset.n !== String(p.n) || f.sesion !== sesion) {
      f.dataset.n = p.n;
      f.sesion = sesion;
      [String(p.n), hora(p.ms, true), p.origen, p.destino, p.canal, String(p.bytes), `${p.nombre}  ${p.info}`].forEach((t, j) => poner(f.children[j], t));
      f.classList.toggle('ngvl', p.canal === 'NGVL');
    }
    f.setAttribute('aria-rowindex', String(primera + k + 2));
    f.classList.toggle('elegido', p.n === elegido);
    f.setAttribute('aria-selected', String(p.n === elegido));
  }
  const activaFila = filas.find((f) => !f.hidden && Number(f.dataset.n) === elegido);
  if (activaFila) caja.setAttribute('aria-activedescendant', activaFila.id); else caja.removeAttribute('aria-activedescendant');
}
function mostrar(i) {
  const caja = id('lista');
  const alto = caja.clientHeight - ALTO_FILA; // menos la cabecera fija
  const y = i * ALTO_FILA;
  if (y < caja.scrollTop) caja.scrollTop = y;
  else if (y + ALTO_FILA > caja.scrollTop + alto) caja.scrollTop = y + ALTO_FILA - alto;
  pintarLista();
}
function elegir(n) {
  ponerSeguir(false);
  seleccionar(n);
  pintarLista();
}
function ponerSeguir(si) {
  seguir = si;
  id('b-seguir').setAttribute('aria-pressed', String(si));
  if (si) { alFinal(); pintarLista(); }
}

// ---------- Detalle ----------
let detalle = null; // {n, bytes, raiz, planos}
let nodo = null;
let rutaElegida = ''; // el mismo campo sigue elegido al cambiar de paquete
let pedidoDetalle = 0;
const abiertos = new Map(); // ruta -> abierto, común a todos los paquetes
const CERRADOS = new Set(['frame', 'eth', 'vlan', 'ip', 'udp']);

async function seleccionar(n) {
  if (n === elegido && detalle) return;
  elegido = n;
  pedidoDetalle += 1;
  const mio = pedidoDetalle;
  if (n === null) { detalle = null; pintarDetalle(''); return; }
  if (!wiresharkListo()) { detalle = null; pintarDetalle(motivoWireshark()); return; }
  let r;
  try { r = await pedir('/api/paquetes/' + n, undefined, 20000); } catch (e) {
    if (mio === pedidoDetalle) { detalle = null; pintarDetalle(mensaje(e)); }
    return;
  }
  if (mio !== pedidoDetalle) return;
  const planos = [];
  const bytes = (r.hex.match(/../g) || []).map((x) => parseInt(x, 16));
  const raices = leerPdml(r.pdml, planos);
  detalle = { n, bytes, raices, planos };
  nodo = planos.find((x) => x.ruta === rutaElegida) || null;
  pintarDetalle('');
}

function leerPdml(texto, planos) {
  const doc = new DOMParser().parseFromString(texto, 'application/xml');
  if (doc.querySelector('parsererror')) return [];
  const recorrerXml = (padre, sup, ruta, nivel) => {
    const lista = [];
    const veces = new Map();
    for (const x of padre.children) {
      const nombre = x.getAttribute('name') || '';
      if ((x.tagName !== 'proto' && x.tagName !== 'field') || x.getAttribute('hide') === 'yes' || nombre === 'geninfo') continue;
      if (nombre === 'fake-field-wrapper') { lista.push(...recorrerXml(x, sup, ruta, nivel)); continue; }
      const k = veces.get(nombre) || 0;
      veces.set(nombre, k + 1);
      const n = {
        nombre, texto: x.getAttribute('showname') || x.getAttribute('show') || nombre,
        pos: Number(x.getAttribute('pos')) || 0, largo: Number(x.getAttribute('size')) || 0,
        ruta: `${ruta}/${nombre}.${k}`, padre: sup, nivel, hijos: [], e: null,
      };
      planos.push(n);
      n.hijos = recorrerXml(x, n, n.ruta, nivel + 1);
      lista.push(n);
    }
    return lista;
  };
  return recorrerXml(doc.documentElement, null, '', 1);
}
const abierto = (n) => abiertos.get(n.ruta) ?? !(n.nivel === 1 && CERRADOS.has(n.nombre));

function pintarDetalle(texto) {
  const arbol = id('arbol');
  const hex = id('hex');
  if (!detalle) {
    nodo = null;
    arbol.replaceChildren(...(texto ? [h('p', 'vacio', texto)] : []));
    hex.replaceChildren();
    return;
  }
  const y = arbol.scrollTop;
  pintarArbol();
  arbol.scrollTop = y;
  const filasHex = [];
  octetos = [];
  for (let i = 0; i < detalle.bytes.length; i += 16) {
    const trozo = detalle.bytes.slice(i, i + 16);
    const celdas = (c, f) => trozo.map((b, j) => { const e = h('span', c, f(b)); e.dataset.b = i + j; (octetos[i + j] ||= []).push(e); return e; });
    const h1 = celdas('o', (b) => b.toString(16).padStart(2, '0'));
    const a1 = celdas('a', (b) => (b > 31 && b < 127 ? String.fromCharCode(b) : '·'));
    if (h1.length > 8) h1[8].classList.add('medio');
    filasHex.push(h('div', 'fila-hex', h('span', 'desplazamiento', i.toString(16).padStart(4, '0')), h('span', 'octetos', ...h1), h('span', 'ascii', ...a1)));
  }
  hex.replaceChildren(...filasHex);
  resaltar(false);
}
let octetos = [];

function pintarArbol() {
  const caja = id('arbol');
  const crear = (n) => {
    const conHijos = n.hijos.length > 0;
    const linea = h('div', 'nodo', h('span', conHijos ? 'giro' : 'giro hoja'), h('span', 'nodo-texto', n.texto));
    linea.setAttribute('role', 'treeitem');
    linea.setAttribute('aria-level', String(n.nivel));
    if (conHijos) linea.setAttribute('aria-expanded', String(abierto(n)));
    linea.style.paddingLeft = `${(n.nivel - 1) * 14 + 4}px`;
    linea.tabIndex = -1;
    linea.addEventListener('click', (ev) => {
      if (conHijos && ev.target.classList.contains('giro')) alternar(n, !abierto(n));
      elegirNodo(n, true);
    });
    linea.addEventListener('dblclick', () => { if (conHijos) alternar(n, !abierto(n)); });
    n.e = linea;
    return [linea, ...(conHijos && abierto(n) ? n.hijos.flatMap(crear) : [])];
  };
  for (const n of detalle.planos) n.e = null;
  caja.replaceChildren(...detalle.raices.flatMap(crear));
  marcarNodo();
}
function marcarNodo() {
  for (const n of detalle.planos) {
    if (!n.e) continue;
    n.e.classList.toggle('elegido', n === nodo);
    n.e.setAttribute('aria-selected', String(n === nodo));
    n.e.tabIndex = -1;
  }
  const parada = (nodo && nodo.e) || (detalle.raices[0] && detalle.raices[0].e);
  if (parada) parada.tabIndex = 0;
}
function alternar(n, si) {
  const conFoco = id('arbol').contains(document.activeElement);
  abiertos.set(n.ruta, si);
  pintarArbol();
  if (conFoco && n.e) n.e.focus({ preventScroll: true });
}
function elegirNodo(n, enfocar) {
  nodo = n;
  rutaElegida = n.ruta;
  let cambio = false;
  for (let p = n.padre; p; p = p.padre) if (!abierto(p)) { abiertos.set(p.ruta, true); cambio = true; }
  if (cambio) pintarArbol(); else marcarNodo();
  if (enfocar) n.e.focus({ preventScroll: true });
  n.e.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  resaltar(enfocar);
}
function resaltar(desplazar) {
  for (const pareja of octetos) for (const e of pareja) e.classList.remove('elegido');
  if (!nodo || !nodo.largo) return;
  for (let i = nodo.pos; i < nodo.pos + nodo.largo && i < octetos.length; i += 1) for (const e of octetos[i]) e.classList.add('elegido');
  if (desplazar && octetos[nodo.pos]) octetos[nodo.pos][0].scrollIntoView({ block: 'nearest', inline: 'nearest' });
}
/** El campo más concreto que contiene el byte. */
function elegirByte(b) {
  let mejor = null;
  for (const n of detalle.planos) if (n.largo && b >= n.pos && b < n.pos + n.largo && (!mejor || n.largo <= mejor.largo)) mejor = n;
  if (mejor) elegirNodo(mejor, false);
}

// ---------- Mandos ----------
function pintarBarra() {
  const listo = wiresharkListo();
  const motivo = motivoWireshark();
  const total = paquetes.length;
  poner(id('cuenta'), filtrando && !admitidos ? 'Filtrando' : admitidos ? `${visibles.length} de ${total}` : String(total));
  id('filtro').disabled = !listo;
  id('filtro').title = motivo || 'Sintaxis de Wireshark (Ctrl+F)';
  const captura = app.estado && app.estado.captura;
  habilitar(id('b-wireshark'), listo && !!captura && captura.ultimo > 0, motivo);
}

export function enfocarFiltro() {
  id('filtro').focus();
  id('filtro').select();
}
export function alEntrarPaquetes() {
  if (seguir) alFinal();
  pintarLista();
  sondear();
}

export function iniciarPaquetes() {
  const lista = id('lista');
  id('form-filtro').addEventListener('submit', (ev) => { ev.preventDefault(); aplicarFiltro(); });
  id('filtro').addEventListener('input', () => { fallar(''); if (!id('filtro').value.trim()) aplicarFiltro(); });
  id('b-pausar').addEventListener('click', () => {
    pausado = !pausado;
    id('b-pausar').setAttribute('aria-pressed', String(pausado));
    if (!pausado) sondear();
  });
  id('b-seguir').addEventListener('click', () => ponerSeguir(!seguir));
  alPulsar(id('b-wireshark'), () => lanzar('wireshark'));

  lista.addEventListener('scroll', () => { if (!cuadro) cuadro = requestAnimationFrame(pintarLista); });
  // Desplazarse a mano deja de seguir el último.
  lista.addEventListener('wheel', (ev) => { if (ev.deltaY < 0 && lista.scrollTop > 0) ponerSeguir(false); }, { passive: true });
  lista.addEventListener('pointerdown', (ev) => { if (ev.target === lista) ponerSeguir(false); });
  lista.addEventListener('keydown', (ev) => {
    if (ev.ctrlKey || ev.altKey || !visibles.length) return;
    const pagina = Math.max(1, Math.floor(lista.clientHeight / ALTO_FILA) - 2);
    const i = indice(elegido);
    const j = {
      ArrowDown: i + 1, ArrowUp: i < 0 ? visibles.length - 1 : i - 1, PageDown: i + pagina, PageUp: i - pagina, Home: 0, End: visibles.length - 1,
    }[ev.key];
    if (j === undefined) return;
    ev.preventDefault();
    const k = Math.max(0, Math.min(visibles.length - 1, j));
    elegir(visibles[k].n);
    mostrar(k);
  });
  new ResizeObserver(() => { if (app.vista === 'paquetes') { if (seguir) alFinal(); pintarLista(); } }).observe(lista);

  id('arbol').addEventListener('keydown', (ev) => {
    if (!detalle || ev.ctrlKey || ev.altKey) return;
    const vistos = detalle.planos.filter((n) => n.e);
    const i = vistos.findIndex((n) => n.e === document.activeElement);
    if (i < 0) return;
    const n = vistos[i];
    const conHijos = n.hijos.length > 0;
    let destino = { ArrowDown: vistos[i + 1], ArrowUp: vistos[i - 1], Home: vistos[0], End: vistos[vistos.length - 1] }[ev.key];
    if (ev.key === 'ArrowRight' && conHijos) { if (abierto(n)) [destino] = n.hijos; else alternar(n, true); } else if (ev.key === 'ArrowLeft') {
      if (conHijos && abierto(n)) alternar(n, false); else destino = n.padre;
    } else if (ev.key === 'Enter' || ev.key === ' ') destino = n;
    else if (!['ArrowDown', 'ArrowUp', 'ArrowRight', 'Home', 'End'].includes(ev.key)) return;
    ev.preventDefault();
    if (destino) elegirNodo(destino, true);
  });
  id('hex').addEventListener('click', (ev) => { if (detalle && ev.target.dataset.b) elegirByte(Number(ev.target.dataset.b)); });
  id('hex').addEventListener('keydown', (ev) => {
    if (!detalle || ev.ctrlKey || ev.altKey) return;
    // Hacia delante, desde el final de lo resaltado; hacia atrás, desde el principio.
    const [a, b] = nodo && nodo.largo ? [nodo.pos, nodo.pos + nodo.largo - 1] : [-1, -1];
    const x = { ArrowRight: b + 1, ArrowLeft: a - 1, ArrowDown: b + 16, ArrowUp: a - 16 }[ev.key];
    if (x === undefined) return;
    ev.preventDefault();
    const y = Math.max(0, Math.min(detalle.bytes.length - 1, x));
    elegirByte(y);
    octetos[y][0].scrollIntoView({ block: 'nearest' });
  });
  divisor(id('div-detalle'), { clave: 'alto-detalle', porDefecto: (t) => t * 0.5, min: 96, resto: 160, alCambiar: () => { if (activa()) pintarLista(); } });
  document.addEventListener('visibilitychange', () => { if (activa()) sondear(); });

  suscribir(() => {
    pintarBarra();
    siCambia('ws-paquetes', wiresharkListo(), () => {
      if (!wiresharkListo()) return;
      if (elegido !== null && !detalle) { const n = elegido; elegido = null; seleccionar(n); }
      if (filtro) refiltrar(true);
    });
  });
}
