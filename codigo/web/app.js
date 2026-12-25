// Arranque, barra superior, menús y atajos de teclado.
import { id, poner, habilitar, alPulsar, pestanas, leer, recordar, hora } from './base.js';
import { app, consultar, ordenar, lanzar, suscribir, franja, avisarError, wireshark, pintar } from './nucleo.js';
import { iniciarRed, calcular, hayCambios, descartar } from './red.js';
import { iniciarPaquetes, alEntrarPaquetes, enfocarFiltro } from './paquetes.js';
import { iniciarVerificacion, alEntrarVerificacion } from './verificacion.js';
import { iniciarAjustes, cargarAjustes } from './ajustes.js';

const VISTAS = ['red', 'paquetes', 'verificacion', 'ajustes'];

// ---------- Tema ----------
const raiz = document.documentElement;
const oscuroSistema = matchMedia('(prefers-color-scheme: dark)');
function ponerTema() {
  const tema = leer('tema') || (oscuroSistema.matches ? 'oscuro' : 'claro');
  raiz.dataset.tema = tema;
  const t = `Tema ${tema === 'oscuro' ? 'claro' : 'oscuro'}`;
  id('b-tema').title = t;
  id('b-tema').setAttribute('aria-label', t);
}
ponerTema();
oscuroSistema.addEventListener('change', ponerTema);
id('b-tema').addEventListener('click', () => {
  const nuevo = raiz.dataset.tema === 'oscuro' ? 'claro' : 'oscuro';
  recordar('tema', nuevo);
  ponerTema();
  if (raiz.dataset.tema !== nuevo) raiz.dataset.tema = nuevo; // sin almacenamiento
});

// ---------- Vistas ----------
const elegirVista = pestanas(id('vistas'), (b) => {
  const v = b.id.slice(2);
  if (v === app.vista) return;
  app.vista = v;
  if (v === 'paquetes') alEntrarPaquetes();
  if (v === 'verificacion') alEntrarVerificacion();
  if (v === 'ajustes') cargarAjustes();
});
const irA = (v) => { if (app.vista !== v) elegirVista(id('p-' + v)); };

// ---------- Archivo ----------
function preguntar(texto) {
  const d = id('confirmar');
  poner(id('confirmar-texto'), texto);
  d.returnValue = '';
  d.showModal();
  return new Promise((r) => { d.addEventListener('close', () => r(d.returnValue), { once: true }); });
}
/** Lo escrito sin calcular forma parte de lo que se guarda. */
async function guardar(como) {
  if (app.ocupado || !app.estado) return false;
  if (hayCambios() && !await calcular()) return false;
  const r = await ordenar(como ? 'caso/guardar-como' : 'caso/guardar', {}, { limite: 0 });
  return !!r && !r.modificado;
}
async function conservar() {
  if (!app.estado.modificado && !hayCambios()) return true;
  const r = await preguntar(`¿Guardar los cambios de ${app.estado.archivo || 'Sin título'}?`);
  return r === 'seguir' || (r === 'guardar' && guardar(false));
}
async function sustituir(accion, limite) {
  if (app.ocupado || !app.conectado || id('confirmar').open || !await conservar()) return;
  const { caso_n } = app.estado;
  // Si se cancela el diálogo no hay cálculo nuevo y lo escrito se conserva.
  await ordenar(accion, {}, { limite, antes: (e) => { if (e.caso_n !== caso_n) descartar(); } });
}
async function exportar(que) {
  const r = await ordenar('exportar', { que }, { limite: 0 });
  if (r && r.ruta) franja('exportado', `Exportado: ${r.ruta}`, { clase: 'info', cerrable: true });
}
/** Lo llama la ventana al cerrarla con cambios. */
window.cerrarPrograma = () => {
  if (!app.ocupado && !document.querySelector('dialog[open]')) conservar().then((si) => { if (si) ordenar('cerrar'); });
  return true;
};
const abrir = () => sustituir('caso/abrir', 0);

// ---------- Menú ----------
const menu = id('menu');
const opciones = [...menu.querySelectorAll('[role=menuitem]')];
function mostrarMenu(si, foco) {
  menu.hidden = !si;
  id('b-menu').setAttribute('aria-expanded', String(si));
  if (si && foco) opciones[0].focus();
  if (!si && foco) id('b-menu').focus();
}
id('b-menu').addEventListener('click', (ev) => mostrarMenu(menu.hidden, ev.detail === 0));
id('b-menu').addEventListener('keydown', (ev) => { if (ev.key === 'ArrowDown') { ev.preventDefault(); mostrarMenu(true, true); } });
menu.addEventListener('keydown', (ev) => {
  const i = opciones.indexOf(document.activeElement);
  const j = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: opciones.length - 1 }[ev.key];
  if (ev.key === 'Escape') mostrarMenu(false, true);
  if (ev.key === 'Tab') mostrarMenu(false);
  if (j === undefined) return;
  ev.preventDefault();
  opciones[(j + opciones.length) % opciones.length].focus();
});
document.addEventListener('pointerdown', (ev) => { if (!menu.hidden && !menu.contains(ev.target) && !id('b-menu').contains(ev.target)) mostrarMenu(false); });
for (const [boton, f] of [
  ['m-guardar-como', () => guardar(true)],
  ['m-restablecer', () => sustituir('restablecer')],
  ['m-resultados', () => exportar('resultados')],
  ['m-rtac', () => exportar('rtac')],
  ['m-captura', () => exportar('captura')],
]) alPulsar(id(boton), () => { mostrarMenu(false, true); f(); });
alPulsar(id('b-abrir'), abrir);
alPulsar(id('b-guardar'), () => guardar(false));
alPulsar(id('b-publicar'), () => ordenar('publicar'));
alPulsar(id('b-detener'), () => lanzar('detener'));

// ---------- Licencia ----------
id('b-licencia').addEventListener('click', async () => {
  try {
    const r = await fetch('/fuentes/LICENSE-IBM-Plex.txt');
    if (!r.ok) throw new Error();
    poner(id('licencia-texto'), await r.text());
    id('licencia').showModal();
  } catch (e) { avisarError(e); }
});

// ---------- Atajos ----------
document.addEventListener('keydown', (ev) => {
  const ctrl = (ev.ctrlKey || ev.metaKey) && !ev.altKey;
  const tecla = ev.key.toLowerCase();
  let f = null;
  if (ev.key === 'F5') f = ctrl || ev.shiftKey ? () => {} : () => calcular();
  else if (ctrl && tecla === 'enter') f = () => calcular();
  else if (ctrl && tecla === 'r') f = () => {};
  else if (ctrl && tecla === 'o') f = abrir;
  else if (ctrl && tecla === 's') f = () => guardar(ev.shiftKey);
  else if (ctrl && tecla === 'f') f = () => { irA('paquetes'); enfocarFiltro(); };
  else if (ctrl && /^[1-4]$/.test(tecla)) f = () => { irA(VISTAS[tecla - 1]); id('p-' + VISTAS[tecla - 1]).focus(); };
  if (!f) return;
  ev.preventDefault();
  if (!ev.repeat && !document.querySelector('dialog[open]')) f();
}, true);

// ---------- Barra ----------
function pintarBarra() {
  const e = app.estado;
  franja('conexion', app.conectado === false ? 'Sin conexión con el programa' : null);
  const libre = !!e && app.conectado === true && !app.ocupado;
  const editado = !!e && hayCambios();
  for (const b of ['b-abrir', 'b-guardar', 'm-guardar-como', 'm-restablecer']) habilitar(id(b), libre);
  const conSolucion = libre && !!e.solucion && !editado;
  const falta = !e ? '' : editado ? 'Cambios sin calcular' : !e.solucion ? 'Sin solución' : '';
  habilitar(id('m-resultados'), conSolucion, falta);
  habilitar(id('m-rtac'), conSolucion, falta || '.cid y .gvl');
  habilitar(id('m-captura'), libre && !!e.captura && e.captura.ultimo > 0, '.pcap');
  const publicar = id('b-publicar');
  const detener = id('b-detener');
  if (!e) {
    habilitar(publicar, false);
    poner(id('estado-pub-texto'), app.conectado === false ? 'Sin conexión' : '');
    id('estado-pub').dataset.estado = app.conectado === false ? 'error' : '';
    return;
  }

  const sucio = e.modificado || editado;
  poner(id('archivo'), (e.archivo || 'Sin título') + (sucio ? ' •' : ''));
  id('archivo').title = [e.caso.nombre, sucio ? 'Modificado' : ''].filter(Boolean).join('\n');
  document.title = `${e.archivo || 'Sin título'}${sucio ? ' •' : ''} - Flujo 6`;

  const { activa, caso_n: publicado, goose: g, ngvl: n } = e.publicacion;
  const atrasada = activa && publicado !== e.caso_n;
  const fallo = activa && (g.error || n.error);
  id('estado-pub').dataset.estado = app.conectado === false || fallo ? 'error' : atrasada ? 'atrasada' : activa ? 'activa' : '';
  poner(id('estado-pub-texto'), app.conectado === false ? 'Sin conexión' : !activa ? 'Detenida' : atrasada ? `Caso ${publicado} · desfasado` : `Publicando caso ${publicado}`);
  id('estado-pub').title = [activa ? `Publicando el caso ${publicado}; actual: ${e.caso_n}` : 'Sin publicar',
    `GOOSE: ${g.modo === 'red' ? 'red' : 'solo archivo'} · ${g.enviadas} tramas · ${hora(g.ultimo_envio_ms)}`,
    `NGVL: ${n.destino} · ${n.enviados} datagramas · ${hora(n.ultimo_envio_ms)}`].join('\n');
  franja('goose', activa && g.error ? `GOOSE: ${g.error}` : null);
  franja('ngvl', activa && n.error ? `NGVL: ${n.error}` : null);

  publicar.hidden = activa && !atrasada;
  detener.hidden = !activa;
  habilitar(publicar, libre && !!e.solucion && !editado, falta);
  habilitar(detener, app.conectado === true);
  poner(publicar, app.ocupado === 'publicar' ? 'Publicando' : atrasada ? `Publicar caso ${e.caso_n}` : 'Publicar');

  const w = wireshark();
  const preparando = w.estado === 'preparando';
  id('progreso').hidden = !preparando;
  if (preparando) {
    const pct = Math.max(0, Math.min(100, w.progreso_pct || 0));
    id('progreso').title = `Preparando Wireshark · ${Math.round(pct)} %`;
    id('progreso').setAttribute('aria-valuenow', String(Math.round(pct)));
    id('progreso-barra').style.width = `${Math.max(2, pct)}%`;
  }
  franja('wireshark', w.estado === 'error' ? `Wireshark: ${w.error || 'no disponible'}` : null, { cerrable: true });
  const np = e.herramientas && e.herramientas.npcap;
  franja('npcap', np && np.estado === 'error' ? `Npcap: ${np.error || 'no disponible'}` : null, { cerrable: true });
}

suscribir(pintarBarra);
iniciarRed(irA);
iniciarPaquetes();
iniciarVerificacion();
iniciarAjustes();
elegirVista(id('p-red'));
pintar();
consultar();
