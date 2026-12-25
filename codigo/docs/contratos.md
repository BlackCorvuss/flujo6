# Contratos entre módulos

Los tipos están en `crates/modelo/src/lib.rs`; las firmas públicas, en cada crate.

## Contenido publicado (orden fijo)

**Buses** (en el orden del caso, 6 × 4 = 24 valores FLOAT32). Para cada bus:

| # | Dato | GOOSE | NGVL |
|---|---|---|---|
| 1 | Tensión | `PhV.phsA` `cVal.mag.f`, kV fase-neutro = v_pu · base_kv / √3 | `B<id>_V` REAL, p.u. |
| 2 | Ángulo | `PhV.phsA` `cVal.ang.f`, grados | `B<id>_ANG` REAL, grados |
| 3 | P neta | `TotW` `mag.f`, MW | `B<id>_P` REAL, MW |
| 4 | Q neta | `TotVAr` `mag.f`, MVAr | `B<id>_Q` REAL, MVAr |

**Ramas** (en el orden del caso, 11 × 4 = 44 valores FLOAT32): P desde, Q desde, P hasta, Q hasta.
En NGVL: `L<desde>_<hasta>_PD`, `_QD`, `_PH`, `_QH`.

Cada lista NGVL empieza con `<LISTA>_SEC : UDINT` (número de solución) y termina con
`<LISTA>_LATIDO : BOOL` y `<LISTA>_VALIDO : BOOL`. Prefijos: `BUSES` y `RAMAS`.
GOOSE: un LN `MMXU` por bus (instancias 1-6) y uno por extremo de rama (instancias 7 en adelante:
rama k desde 0 -> desde = 7+2k, hasta = 8+2k). Datasets `dsBuses` y `dsRamas`; bloques `gcbBuses` y `gcbRamas`.

**HVDC** (solo si `caso.hvdc` existe; tercer mensaje y tercera lista). Potencias entrando al enlace en
cada extremo, como en las ramas (campos de `ResHvdc`); a cero si está fuera de servicio:
- GOOSE: `gcbHvdc`, dataset `dsHvdc`, 4 FLOAT32: P desde, Q desde, P hasta, Q hasta. Un `MMXU` por extremo, con
  las dos instancias siguientes a las de las ramas (29 y 30). MAC `01-0C-CD-01-00-03`, APPID 3, goID `<IED>_HVDC`.
- NGVL: lista `HVDC`, id 3: `HVDC_SEC` UDINT; `HVDC_PD`, `HVDC_QD`, `HVDC_PH`, `HVDC_QH`, `HVDC_PERD` REAL (la última,
  pérdidas totales del enlace en MW); `HVDC_LATIDO` y `HVDC_VALIDO` BOOL. 8 variables, 46 bytes.

`p_mw` y `q_mvar` de cada bus son la inyección neta a las líneas e incluyen el HVDC.

## API HTTP (solo 127.0.0.1)

Los POST llevan `Content-Type: application/json`. Toda respuesta de `/api/*` es el objeto **Estado**, salvo
error 4xx/5xx: `{"error":"mensaje en español"}`.

- `GET /api/estado`
- `POST /api/calcular` `{"cargas":[{"bus":4,"pd_mw":70,"qd_mvar":70}],"generacion":[{"bus":2,"pg_mw":50,"vg_pu":1.05}]}`
  Las listas pueden ser parciales. Admite además
  `"hvdc":{"en_servicio":true,"p_mw":46.5,"q_desde_mvar":0,"q_hasta_mvar":61}` (completo o ausente). No convergencia: 200 con `error_calculo` relleno y `solucion` null.
- `POST /api/optimizar` con el mismo cuerpo: aplica los cambios, busca las consignas HVDC de mínimas pérdidas,
  pone el enlace en servicio y calcula. No convergencia: igual que en `calcular`.
- `POST /api/restablecer` `{}` vuelve al caso base y calcula.
- `POST /api/publicar` `{}` publica la solución vigente (409 si no hay).
- `POST /api/detener` `{}`
- `GET /descargas/flujo6.pcap`, `/descargas/ngvl.lua`, `/descargas/flujo6.cid`, `/descargas/ngvl_buses.gvl`, `/descargas/ngvl_ramas.gvl`, `/descargas/ngvl_hvdc.gvl`

```json
{
  "caso": { "...": "Caso de crates/modelo" },
  "caso_n": 3,
  "calculado_en_ms": 1766650000000,
  "tolerancia_pu": 1e-8,
  "solucion": { "...": "Solucion, o null" },
  "comparacion": {
    "actual": { "perdidas_mw": 5.67, "eficiencia_pct": 97.37 },
    "sin_hvdc": { "perdidas_mw": 7.88, "eficiencia_pct": 96.39 }
  },
  "error_calculo": { "clase": "NoConverge", "mensaje": "texto", "iteraciones": 20, "desajuste_pu": 0.5, "bus": 5, "historial": [] },
  "publicacion": {
    "activa": true,
    "caso_n": 2,
    "goose": {
      "modo": "archivo",
      "interfaz": null,
      "ultimo_envio_ms": 1766650000000,
      "enviadas": 12,
      "error": null,
      "mensajes": [ { "nombre": "gcbBuses", "referencia": "...", "mac": "01-0C-CD-01-00-01", "appid": 1, "st_num": 1, "sq_num": 5, "bytes": 300, "entradas": 24 } ]
    },
    "ngvl": {
      "destino": "127.0.0.1:1202",
      "ultimo_envio_ms": 1766650000000,
      "enviados": 8,
      "error": null,
      "listas": [ { "nombre": "BUSES", "id": 1, "contador": 4, "bytes": 122, "variables": 27 } ]
    }
  }
}
```

`comparacion` usa las cargas y la generación del caso actual, con el enlace como está y sin él; cada parte es null
si ese cálculo no converge. Eficiencia = 100 · carga / generación.
`caso.hvdc` trae las consignas (Q inyectada: positiva eleva la tensión); `solucion.hvdc`, el resultado
(`ResHvdc`: potencias entrando al enlace, pérdidas por tramo y `carga_pct`). Límites del servidor: |P| y |Q|
hasta `nominal_mva` y √(P²+Q²) ≤ `nominal_mva` en cada extremo, con la P de consigna.
`error_calculo` es null si convergió. `goose.modo` es `"archivo"` (solo .pcap) o `"red"` (Npcap + .pcap).
`publicacion.caso_n` es el caso que se está publicando (o null); puede ser anterior a `caso_n`:
recalcular nunca publica por sí solo. Las marcas `_ms` son milisegundos Unix o null.

## Notas

- Líneas paralelas en NGVL: la primera usa `L1_2_PD`; las siguientes, `L1_2_C2_PD`, `L1_2_C3_PD`...
- `perdidas_mvar` es la Q neta de las ramas, incluida su capacitancia: puede ser negativa.
- `error_calculo.clase` puede ser `NoConverge`, `JacobianoSingular` (sin `desajuste_pu` ni `bus`) o `CasoInvalido` (solo `mensaje`).
- Al detener, los envíos cesan sin un último mensaje de invalidez: el receptor debe vigilar `LATIDO` (NGVL) y `timeAllowedtoLive` (GOOSE).

## Aplicación de escritorio

La misma interfaz se sirve en la ventana (protocolo propio `http://flujo6.localhost/`, sin puerto) y en `servir`.
Los diálogos de abrir y guardar son nativos: los abre el servidor y la respuesta llega al cerrarlos.

**Estado** añade:

```json
{
  "archivo": "caso-punta.f6caso", "modificado": true,
  "herramientas": {
    "wireshark": { "estado": "preparando", "progreso_pct": 40, "error": null },
    "npcap": { "estado": "falta", "error": null }
  },
  "captura": { "sesion": 1766650000000, "ultimo": 812 }
}
```

`archivo` es null si el caso no se ha guardado; `modificado`, si difiere de lo guardado (o del caso base).
`wireshark.estado`: `preparando`, `listo` o `error`. `npcap.estado`: `falta`, `instalando`, `listo` o `error`.
`captura.ultimo` es el número del último paquete emitido (0 si ninguno).

- `POST /api/calcular` y `/api/optimizar` admiten además `"lineas":[{"desde":1,"hasta":2,"en_servicio":false}]`.
  `caso.ramas[].en_servicio` da el estado. Si una isla queda sin alimentar llega `error_calculo`.
- `POST /api/caso/abrir`, `/api/caso/guardar`, `/api/caso/guardar-como` `{}` → Estado (sin cambios si se cancela).
  Abrir calcula el caso, pero no publica. 400 si el archivo no es válido.
- `GET /api/ajustes` → `{"config":{…},"interfaces":[{"nombre":"\\Device\\NPF_{GUID}","titulo":"Ethernet","descripcion":"Intel…","mac":"AA-BB-CC-DD-EE-FF","ip":"192.168.1.10","activa":true}]}`.
  `config` son los campos de `flujo6.toml`: `interfaz_goose` ("" = solo archivo), `hvdc{nominal_mva,perd_a,perd_b,perd_c,r_pu}`,
  `ngvl{destino,puerto,id_buses,id_ramas,id_hvdc,intervalo_ms}`,
  `goose{ied,ld,mac_origen,mac_buses,mac_ramas,mac_hvdc,appid_buses,appid_ramas,appid_hvdc,usar_vlan,vlan_id,vlan_prioridad,…}`,
  `puerto_web` y `carpeta_salidas` (no se muestran; se devuelven tal cual).
- `POST /api/ajustes` con el objeto `config` completo → igual que el GET. Guarda, aplica y recalcula con el caso actual.
  400 si algo no vale; 409 si se está publicando.
- `GET /api/paquetes?desde=N` → `{"sesion":…,"primero":1,"ultimo":812,"paquetes":[…]}` con los de número > N, como
  mucho los 2000 últimos. Cada uno: `{"n":812,"ms":…,"canal":"GOOSE"|"NGVL","nombre":"gcbBuses"|"BUSES","origen":"…","destino":"…","bytes":298,"info":"stNum 1, sqNum 4"}`.
  `sesion` cambia al aplicar ajustes: hay que vaciar la lista. Se conservan en memoria los 2000 últimos.
- `POST /api/filtrar` `{"filtro":"goose.stNum > 1"}` → `{"numeros":[…]}` (sintaxis de Wireshark; 400 con el mensaje de tshark).
- `GET /api/paquetes/N` → `{"n":N,"hex":"010ccd…","pdml":"<packet>…</packet>"}`. PDML: `proto` y `field` anidados con
  `showname` (o `show`), `pos`, `size`, `hide="yes"`; se omite `geninfo`. 404 si ya no está en memoria.
- `POST /api/wireshark` `{}` → abre la captura en Wireshark; Estado. 409 si no hay captura o Wireshark no está listo.
- `POST /api/verificar` `{}` → `{"ok":true,"hora_ms":…,"pruebas":[{"nombre":"Flujo de potencia","ok":true,"detalle":"6 iteraciones"}],"valores":[{"senal":"V1","unidad":"p.u.","calculado":1.05,"goose":1.05,"ngvl":1.05,"ok":true}]}`.
  Decodifica con tshark lo que se publicaría ahora y lo compara con el cálculo. No publica. Tarda 1 o 2 s.
  `goose` o `ngvl` es null si esa señal no va por ese canal. 409 si no hay solución o Wireshark no está listo.
- `POST /api/exportar` `{"que":"rtac"|"captura"|"resultados"}` → `{"ruta":"C:\\…"|null}` (null si se cancela).
  `rtac`: carpeta con el `.cid` y los `.gvl`; `captura`: `.pcap`; `resultados`: `.csv`.
- `POST /api/cerrar` `{}` → cierra la ventana (404 en `servir`). Al cerrarla con cambios, la ventana llama a `window.cerrarPrograma()`.
- `POST /api/npcap` `{}` → descarga el instalador oficial y lo abre; Estado con `npcap.estado` = `instalando`.
