// Ejecuta JavaScript en la ventana abierta con lanzar.ps1 y, si se pide, guarda una captura.
// Uso: node cdp.js <puerto> <captura.png|-> "<cuerpo de función async; usa return>"
const [, , puerto, png, codigo] = process.argv;
const espera = (ms) => new Promise((r) => setTimeout(r, ms));

async function pagina() {
  for (let i = 0; i < 40; i++) {
    try {
      const lista = await (await fetch(`http://127.0.0.1:${puerto}/json`)).json();
      const p = lista.find((x) => x.type === 'page');
      if (p) return p;
    } catch { /* la ventana aún no está lista */ }
    await espera(250);
  }
  throw new Error('No hay ventana en ese puerto');
}

async function main() {
  const ws = new WebSocket((await pagina()).webSocketDebuggerUrl);
  await new Promise((r, e) => { ws.onopen = r; ws.onerror = e; });
  const pendientes = new Map(), consola = [];
  let n = 0;
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) pendientes.get(m.id)(m);
    else if (m.method === 'Log.entryAdded') consola.push(m.params.entry.text);
    else if (m.method === 'Runtime.exceptionThrown') consola.push(m.params.exceptionDetails.text);
  };
  const pedir = (method, params = {}) => new Promise((r) => {
    pendientes.set(++n, r);
    ws.send(JSON.stringify({ id: n, method, params }));
  });
  await pedir('Log.enable');
  await pedir('Runtime.enable');
  // La ventana empieza en about:blank: espera a que cargue la interfaz.
  for (let i = 0; i < 40; i++) {
    const r = await pedir('Runtime.evaluate', { expression: "location.protocol !== 'about:' && document.readyState === 'complete'" });
    if (r.result?.result?.value === true) break;
    await espera(250);
  }
  if (codigo) {
    const r = await pedir('Runtime.evaluate', { expression: `(async()=>{${codigo}})()`, awaitPromise: true, returnByValue: true });
    const fallo = r.error || r.result.exceptionDetails;
    console.log(JSON.stringify(fallo ?? r.result.result.value ?? null, null, 1));
    if (fallo) process.exitCode = 1;
  }
  if (png && png !== '-') {
    const r = await pedir('Page.captureScreenshot', { format: 'png' });
    require('fs').writeFileSync(png, Buffer.from(r.result.data, 'base64'));
  }
  if (consola.length) console.log('CONSOLA', consola);
  ws.close();
}
main().catch((e) => { console.error(e.message ?? e); process.exitCode = 1; });
