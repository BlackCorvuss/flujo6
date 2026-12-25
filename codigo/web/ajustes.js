// Vista Ajustes: campos de la configuración, con validación junto a cada uno.
import { id, h, poner, plano, redondeo, leerNumero, habilitar, alPulsar, siCambia } from './base.js';
import { app, pedir, ordenar, lanzar, avisarError, suscribir } from './nucleo.js';

let config = null;
let interfaces = [];
let cargando = false;
const campos = new Map(); // 'ngvl.puerto' -> {input, leer, escribir, error, nota, caja}

const MAC = /^([0-9a-f]{2}([-:]))([0-9a-f]{2}\2){4}[0-9a-f]{2}$/i;
const mac = (t) => t.trim().replace(/:/g, '-').toUpperCase();
const TIPOS = {
  entero: (min, max) => ({ clase: 'mono', leer: (t) => (/^\d+$/.test(t.trim()) ? Number(t) : NaN), texto: String, fallo: (v) => (v >= min && v <= max ? '' : `Entero de ${min} a ${max}`) }),
  real: (min, abierto) => ({ clase: 'mono', leer: leerNumero, texto: (v) => plano(redondeo(v)), fallo: (v) => (Number.isFinite(v) && (abierto ? v > min : v >= min) ? '' : `Número ${abierto ? 'mayor que' : 'desde'} ${min}`) }),
  hex: () => ({
    clase: 'mono', leer: (t) => (/^(0x)?[0-9a-f]{1,4}$/i.test(t.trim()) ? parseInt(t.trim().replace(/^0x/i, ''), 16) : NaN),
    texto: (v) => '0x' + v.toString(16).toUpperCase().padStart(4, '0'),
    fallo: (v) => ((v >= 1 && v <= 0x3FFF) || (v >= 0x8000 && v <= 0xBFFF) ? '' : '0x0001-0x3FFF o 0x8000-0xBFFF'),
  }),
  ip: () => ({
    clase: 'mono', leer: (t) => t.trim(), texto: String,
    fallo: (v) => (/^(\d{1,3}\.){3}\d{1,3}$/.test(v) && v.split('.').every((x) => Number(x) < 256 && String(Number(x)) === x) && v !== '0.0.0.0' ? '' : 'IPv4 no válida'),
  }),
  mac: () => ({ clase: 'mono', leer: mac, texto: String, fallo: (v) => (MAC.test(v) && !(parseInt(v, 16) & 1) && v !== '00-00-00-00-00-00' ? '' : 'MAC unicast no válida') }),
  macGoose: () => ({ clase: 'mono', leer: mac, texto: String, fallo: (v) => (/^01-0C-CD-01-0[01]-[0-9A-F]{2}$/.test(v) ? '' : '01-0C-CD-01-00-00 a 01-FF') }),
  nombre: (re) => ({ clase: 'mono', leer: (t) => t.trim(), texto: String, fallo: (v) => (re.test(v) && v !== 'None' ? '' : 'Letras, cifras o _') }),
};

const en = (o, ruta) => ruta.split('.').reduce((x, k) => x[k], o);
function asignar(o, ruta, v) {
  const partes = ruta.split('.');
  const k = partes.pop();
  partes.reduce((x, p) => x[p], o)[k] = v;
}

function campo(ruta, rotulo, tipo, unidad, etiquetaCompleta) {
  const input = h('input', tipo.clase);
  Object.assign(input, { type: 'text', id: 'a-' + ruta.replace('.', '-'), autocomplete: 'off', spellcheck: false });
  const nota = h('p', 'fallo');
  nota.id = input.id + '-n';
  input.setAttribute('aria-describedby', nota.id);
  const etiqueta = rotulo ? h('label', '', rotulo) : null;
  if (etiqueta) etiqueta.htmlFor = input.id; else input.setAttribute('aria-label', etiquetaCompleta);
  const caja = h('div', rotulo ? 'campo' : 'campo suelto', etiqueta, h('div', 'entrada', input, unidad ? h('span', 'unidad', unidad) : null), nota);
  const c = {
    input, caja, nota, tocado: false,
    leer: () => tipo.leer(input.value),
    escribir: (v) => { input.value = tipo.texto(v); },
    fallo: () => tipo.fallo(tipo.leer(input.value)),
  };
  input.addEventListener('input', pintar);
  input.addEventListener('blur', () => {
    c.tocado = true;
    if (!c.fallo()) c.escribir(c.leer());
    pintar();
  });
  campos.set(ruta, c);
  return caja;
}
function casilla(ruta, rotulo) {
  const input = h('input');
  input.type = 'checkbox';
  const caja = h('label', 'casilla', input, rotulo);
  campos.set(ruta, { input, caja, nota: null, leer: () => input.checked, escribir: (v) => { input.checked = v; }, fallo: () => '' });
  input.addEventListener('change', pintar);
  return caja;
}
function grupo(titulo, aclaracion, ...hijos) {
  const f = h('fieldset', 'grupo', h('legend', '', titulo), ...hijos);
  if (aclaracion) f.title = aclaracion;
  return f;
}

function construir() {
  const { entero, real, hex, ip, mac: macOrigen, macGoose, nombre } = TIPOS;
  const select = h('select');
  select.id = 'a-interfaz_goose';
  const etiqueta = h('label', '', 'Interfaz GOOSE');
  etiqueta.htmlFor = select.id;
  campos.set('interfaz_goose', { input: select, caja: null, nota: null, leer: () => select.value, escribir: ponerInterfaz, fallo: () => '' });
  select.addEventListener('change', () => {
    const i = interfaces.find((x) => x.nombre === select.value);
    if (i && i.mac) { const c = campos.get('goose.mac_origen'); c.escribir(mac(i.mac)); c.tocado = true; }
    pintar();
  });
  const npcap = h('button', 'boton contorno', 'Instalar Npcap');
  npcap.type = 'button';
  npcap.id = 'b-npcap';
  alPulsar(npcap, () => lanzar('npcap', 600000));

  const filaMensaje = (t, k) => [h('span', 'fila-rotulo', t),
    campo(`goose.mac_${k}`, '', macGoose(), '', `MAC ${t}`), campo(`goose.appid_${k}`, '', hex(), '', `APPID ${t}`)];
  const mensajes = h('div', 'mensajes', h('span'), h('span', 'columna', 'MAC destino'), h('span', 'columna', 'APPID'),
    ...filaMensaje('Buses', 'buses'), ...filaMensaje('Líneas', 'ramas'), ...filaMensaje('HVDC', 'hvdc'));

  id('ajustes-cuerpo').replaceChildren(
    h('div', 'columna-ajustes',
      grupo('Red', '', h('div', 'campo', etiqueta, h('div', 'interfaz', h('div', 'entrada', select), npcap)), campo('goose.mac_origen', 'MAC origen', macOrigen())),
      grupo('NGVL / RTAC', 'Compatibilidad con SEL RTAC sin comprobar',
        campo('ngvl.destino', 'IP', ip()), campo('ngvl.puerto', 'Puerto UDP', entero(1, 65535)), campo('ngvl.intervalo_ms', 'Intervalo', entero(10, 4294967295), 'ms'),
        campo('ngvl.id_buses', 'Id buses', entero(1, 65535)), campo('ngvl.id_ramas', 'Id líneas', entero(1, 65535)), campo('ngvl.id_hvdc', 'Id HVDC', entero(1, 65535)))),
    h('div', 'columna-ajustes',
      grupo('GOOSE', '', campo('goose.ied', 'IED', nombre(/^[A-Za-z]\w*$/)), campo('goose.ld', 'LD', nombre(/^[A-Za-z0-9]\w*$/)), mensajes,
        casilla('goose.usar_vlan', 'VLAN'), campo('goose.vlan_id', 'VLAN ID', entero(0, 4095)), campo('goose.vlan_prioridad', 'Prioridad', entero(0, 7))),
      grupo('HVDC', 'Parámetros supuestos', campo('hvdc.nominal_mva', 'Nominal', real(0, true), 'MVA'),
        campo('hvdc.perd_a', 'Pérdidas a', real(0), 'p.u.'), campo('hvdc.perd_b', 'Pérdidas b', real(0), 'p.u.'), campo('hvdc.perd_c', 'Pérdidas c', real(0), 'p.u.'),
        campo('hvdc.r_pu', 'R línea CC', real(0), 'p.u.'))),
  );
  for (const [ruta, t] of [['hvdc.perd_a', 'Pérdidas del convertidor: a + b·I + c·I²'], ['hvdc.perd_b', 'Pérdidas del convertidor: a + b·I + c·I²'], ['hvdc.perd_c', 'Pérdidas del convertidor: a + b·I + c·I²'], ['hvdc.r_pu', 'Resistencia de la línea de continua, base 100 MVA']]) campos.get(ruta).caja.title = t;
}

function ponerInterfaz(v) {
  const select = campos.get('interfaz_goose').input;
  const opcion = (valor, texto) => { const o = h('option', '', texto); o.value = valor; return o; };
  const conocida = !v || interfaces.some((i) => i.nombre === v);
  select.replaceChildren(opcion('', 'Solo archivo'),
    ...interfaces.map((i) => {
      const o = opcion(i.nombre, [i.titulo || i.descripcion || i.nombre, i.ip, i.activa === false ? 'desconectada' : ''].filter(Boolean).join(' · '));
      o.title = i.descripcion || '';
      return o;
    }),
    ...(conocida ? [] : [opcion(v, 'No disponible')]));
  select.value = v;
}

const cambiado = (ruta, c) => { const v = c.leer(); return !Object.is(v, en(config, ruta)) && !(typeof v === 'string' && /mac_/.test(ruta) && v === mac(en(config, ruta))); };

function fallos() {
  const r = new Map([...campos].map(([ruta, c]) => [ruta, c.fallo()]).filter(([, f]) => f));
  for (const claves of [['ngvl.id_buses', 'ngvl.id_ramas', 'ngvl.id_hvdc'], ['goose.appid_buses', 'goose.appid_ramas', 'goose.appid_hvdc']]) {
    claves.forEach((k, i) => { if (!r.has(k) && claves.some((o, j) => j < i && campos.get(o).leer() === campos.get(k).leer())) r.set(k, 'Repetido'); });
  }
  return r;
}

function pintar() {
  if (!config || !app.estado) return;
  const publicando = app.estado.publicacion.activa;
  const mal = fallos();
  let n = 0;
  for (const [ruta, c] of campos) {
    const si = cambiado(ruta, c);
    n += si;
    if (!c.nota) continue;
    const f = c.tocado || si ? mal.get(ruta) || '' : '';
    // El error se muestra al salir del campo, no mientras se escribe.
    const mostrar = f && (c.tocado || document.activeElement !== c.input) ? f : '';
    poner(c.nota, mostrar);
    c.caja.classList.toggle('invalido', !!mostrar);
    c.caja.classList.toggle('cambiado', si);
    if (mostrar) c.input.setAttribute('aria-invalid', 'true'); else c.input.removeAttribute('aria-invalid');
  }
  const vlan = campos.get('goose.usar_vlan').leer();
  campos.get('goose.vlan_id').input.disabled = !vlan;
  campos.get('goose.vlan_prioridad').input.disabled = !vlan;
  id('ajustes-cuerpo').disabled = publicando;
  const libre = app.conectado === true && !app.ocupado && !publicando;
  habilitar(id('b-aplicar'), libre && n > 0, publicando ? 'Publicación en curso' : '');
  habilitar(id('b-descartar-ajustes'), !app.ocupado && !publicando && n > 0, publicando ? 'Publicación en curso' : '');
  poner(id('b-aplicar'), app.ocupado === 'ajustes' ? 'Aplicando' : 'Aplicar');
  id('p-ajustes').classList.toggle('con-cambios', n > 0);
  const np = (app.estado.herramientas && app.estado.herramientas.npcap) || { estado: 'listo' };
  const b = id('b-npcap');
  b.hidden = np.estado === 'listo';
  habilitar(b, app.conectado === true && np.estado !== 'instalando', np.error || '');
  poner(b, np.estado === 'instalando' ? 'Instalando Npcap' : 'Instalar Npcap');
  // Sin Npcap solo tiene sentido volver a «Solo archivo».
  campos.get('interfaz_goose').input.disabled = np.estado !== 'listo' && !campos.get('interfaz_goose').leer() && !en(config, 'interfaz_goose');
}

function recibir(r, conservar) {
  const antes = conservar && config ? [...campos].filter(([ruta, c]) => cambiado(ruta, c)).map(([ruta, c]) => [ruta, c, c.input.type === 'checkbox' ? c.input.checked : c.input.value]) : [];
  config = r.config;
  interfaces = r.interfaces || [];
  for (const [ruta, c] of campos) { c.escribir(en(config, ruta)); c.tocado = false; }
  for (const [ruta, c, v] of antes) {
    if (ruta === 'interfaz_goose') ponerInterfaz(v); else if (typeof v === 'boolean') c.input.checked = v; else c.input.value = v;
  }
  pintar();
}

/** Recarga la configuración y las interfaces sin perder lo editado. */
export async function cargarAjustes() {
  if (cargando) return;
  cargando = true;
  try { recibir(await pedir('/api/ajustes'), true); } catch (e) { avisarError(e); }
  cargando = false;
}

async function aplicar() {
  if (id('b-aplicar').getAttribute('aria-disabled') === 'true') return;
  for (const c of campos.values()) c.tocado = true;
  pintar();
  const [primero] = fallos().keys();
  if (primero) { campos.get(primero).input.focus(); return; }
  const nueva = structuredClone(config);
  for (const [ruta, c] of campos) if (cambiado(ruta, c)) asignar(nueva, ruta, c.leer());
  const r = await ordenar('ajustes', nueva);
  if (r && r.config) recibir(r, false);
}

export function iniciarAjustes() {
  construir();
  id('form-ajustes').addEventListener('submit', (ev) => { ev.preventDefault(); aplicar(); });
  alPulsar(id('b-descartar-ajustes'), () => recibir({ config, interfaces }, false));
  suscribir(() => {
    pintar();
    const np = app.estado && app.estado.herramientas && app.estado.herramientas.npcap;
    // Recién instalado Npcap, aparecen las interfaces.
    if (np) siCambia('npcap', np.estado, () => { if (np.estado === 'listo' && config) cargarAjustes(); });
  });
}
