# Flujo 6

Aplicación de Windows: flujo de potencia de un sistema de 6 buses con un enlace HVDC, publicación por GOOSE
(IEC 61850-8-1) y NGVL, y análisis de los paquetes con Wireshark incluido.

> Para laboratorio o simulación en una red aislada. No lo conectes a una subestación en servicio.

## Uso

Abre `Flujo6.exe`. No necesita instalación ni permisos de administrador; se puede copiar a otro PC con Windows 10 u
11 de 64 bits. Usa Microsoft WebView2, que Windows 11 ya trae; si falta, ofrece descargarlo. La primera vez prepara Wireshark en segundo plano (unos 300 MB en `%LOCALAPPDATA%\Flujo6`).

| Pestaña | Para |
|---|---|
| Red | Editar cargas, generación, líneas y HVDC; calcular (F5); optimizar |
| Paquetes | Ver lo emitido, filtrar con sintaxis de Wireshark y abrirlo en Wireshark |
| Verificación | Comparar lo calculado con lo que decodifica Wireshark en GOOSE y NGVL |
| Ajustes | Tarjeta de red, IP del RTAC, identificadores, VLAN y parámetros del HVDC |

- **Calcular nunca publica.** Mientras no pulses «Publicar», se sigue enviando el último caso publicado.
- Si el cálculo no converge, no hay resultados y no se puede publicar.
- Mientras publica, el PC no se suspende.

Para quitarla, borra `Flujo6.exe` y la carpeta `%LOCALAPPDATA%\Flujo6` (contiene también ajustes y capturas).

Desde la consola: `Flujo6.exe verificar`, `calcular`, `exportar`, `interfaces` o `--help`.

## Enlace HVDC

Une los buses 1 y 5 con dos convertidores VSC de 100 MVA. En el caso base:

| | Pérdidas totales | Eficiencia |
|---|---|---|
| Sin HVDC | 7,88 MW | 96,4 % |
| Con HVDC (46,5 MW, 61 MVAr en el bus 5) | 5,67 MW | 97,4 % |

Las pérdidas incluyen las del enlace (unos 1,7 MW). De los 15 pares de buses, el 1-5 es el que más las reduce con
las consignas optimizadas; hay pares, como el 1-2, en los que el enlace las aumenta. Lo comprueba la prueba
`el_enlace_1_5_es_el_mejor_par`.

- **«Optimizar HVDC»** busca las consignas de mínimas pérdidas para las cargas actuales, respetando tensiones, líneas,
  slack y convertidores. Es una búsqueda local desde varios puntos: no demuestra que el mínimo sea global.
- **Los parámetros son supuestos, no datos de un equipo:** cada convertidor pierde a + b·I + c·I² (1 % a plena carga)
  y la línea de continua tiene 0,02 p.u. Cámbialos en Ajustes: el ahorro depende de ellos.
- No se modelan los transformadores ni filtros del convertidor por separado, el coste, ni la dinámica.

## Paquetes

Al publicar, GOOSE y NGVL se guardan juntos en `%LOCALAPPDATA%\Flujo6\capturas` (archivos de 50 MB, los 10 últimos de
cada sesión). No hace falta Npcap ni otro equipo.

| Filtro | Muestra |
|---|---|
| `goose` / `ngvl` | Cada protocolo |
| `goose.stNum == 1` | Una publicación concreta |
| `ngvl.lista == 1` | La lista de buses |
| `ngvl.B4_V < 0.95` | Tensión baja en el bus 4 (p.u.) |
| `ngvl.HVDC_PERD` | Las pérdidas del enlace HVDC |
| `ngvl.L2_4_PD > 30` | Más de 30 MW en la línea 2-4 |
| `_ws.malformed` / `ngvl.error.formato` | Paquetes incorrectos: no debe salir ninguno |

Para abrir una captura en otro Wireshark: `wireshark -X lua_script:ngvl.lua captura.pcap` (`ngvl.lua` se guarda a su
lado).

En el `.pcap`, los datos NGVL son los enviados, pero sus cabeceras Ethernet, IP y UDP son una reconstrucción: el
sistema no informa de las reales, y la MAC de destino es ficticia. Para ver el tráfico real de la red, captura
con Wireshark y Npcap.

## NGVL y el SEL RTAC

Formato de las *Network Variable Lists* de CODESYS: cabecera de 20 bytes, little-endian, puerto UDP 1202, sin
checksum ni acuse de recibo. Se envían tres listas: `BUSES` (id 1, 27 variables, 122 bytes), `RAMAS`
(id 2, 47 variables, 202 bytes) y `HVDC` (id 3, 8 variables, 46 bytes).

1. Pon la IP del RTAC en Ajustes.
2. Usa «Exportar para RTAC»: guarda `flujo6.cid` y los tres `.gvl`.
3. Crea en el RTAC las listas receptoras con el mismo identificador, orden y tipos.

**La compatibilidad con el RTAC no está comprobada.** SEL usa el término NGVL, pero su manual requiere cuenta y
no se encontró documentación pública de su puerto ni de su formato. Para confirmarlo: crea una NGVL emisora en
el RTAC con valores conocidos, captura el tráfico UDP con Wireshark y compáralo con el formato anterior.

UDP no confirma la entrega: vigila que `BUSES_LATIDO`, `RAMAS_LATIDO` y `HVDC_LATIDO` sigan cambiando. Al detener la
publicación los envíos simplemente cesan; `VALIDO` no pasa a falso.

## GOOSE

Tres mensajes con valores FLOAT32: `gcbBuses` (24 entradas), `gcbRamas` (44) y `gcbHvdc` (4). Se retransmiten a
intervalos crecientes de 20 ms a 1 s.

- **Solo archivo (por defecto):** las tramas van a la captura.
- **Por la red:** en Ajustes, instala [Npcap](https://npcap.com/) y elige la tarjeta. La aplicación descarga el
  instalador oficial y comprueba su firma; Windows pide permiso. Revisa su licencia.
- **En el RTAC:** necesita la opción GOOSE. Importa `flujo6.cid`; si cambias los ajustes de GOOSE, expórtalo de nuevo.

La tensión se publica en kV fase-neutro; en NGVL, en p.u. El orden exacto está en `codigo/docs/contratos.md`.

## Sistema de 6 buses

Datos de Wood & Wollenberg, *Power Generation, Operation, and Control*, tal como los distribuye MATPOWER en
`case6ww` (R. D. Zimmerman, C. E. Murillo-Sánchez y R. J. Thomas, *IEEE Trans. Power Systems* 26(1), 2011,
DOI 10.1109/TPWRS.2010.2051168). Base de 100 MVA y 230 kV.

## Qué está validado y qué no

| Parte | Comprobación |
|---|---|
| Newton-Raphson | IEEE 14 buses: Q de generadores igual a la prueba de MATPOWER (1e-6 MVAr); V y ángulos publicados a 0.001 p.u. y 0.02°, salvo V del bus 4 (1.0177 frente a 1.019) |
| Caso de 6 buses | Balance por bus y pérdidas por dos vías. No se encontró una solución publicada para comparar |
| HVDC | Balance por bus con el enlace y pérdidas recalculadas aparte; óptimo contrastado con una rejilla. Sin comparar con otro programa |
| GOOSE | Codificación byte a byte y decodificador propio; estructura comparada con una trama real publicada |
| Wireshark | tshark 5.0.1 decodifica ambos protocolos sin errores; todos los valores publicados coinciden con el cálculo |
| CID | XML bien formado y coherente con las tramas; no validado con el esquema oficial ni con Architect |
| NGVL | Envío y recepción UDP en este equipo; no probado con un PLC ni con un RTAC |
| Envío con Npcap | **Sin ejecutar:** ni el envío ni la instalación desde la aplicación; solo se comprobó la firma del instalador |

## Código y licencias

El código está en `codigo`; cómo compilarlo y probarlo, en `codigo/docs/desarrollo.md`.

`Flujo6.exe` contiene Wireshark 5.0.1 sin modificar (GPL v2; licencia en `COPYING.txt`, junto al programa extraído, y
código fuente en <https://www.wireshark.org/download/src/>). Si repartes el ejecutable, se aplica también esa licencia.
Usa IBM Plex (SIL OFL 1.1, licencia en `codigo/web/fuentes`) y tokens de diseño inspirados en Carbon (Apache 2.0).
Sin afiliación con IBM.
