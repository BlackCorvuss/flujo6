# Desarrollo

Las órdenes se ejecutan desde `codigo`.

## Estructura

| Carpeta | Contenido |
|---|---|
| `crates/modelo` | Tipos compartidos |
| `crates/calculo` | Caso de 6 buses, Newton-Raphson con límites de Q y enlace HVDC |
| `crates/goose` | Tramas GOOSE, `.pcap`, CID y Npcap |
| `crates/ngvl` | Telegramas NGVL, archivos `.gvl` y disector `ngvl.lua` |
| `app` | Ventana, API, publicación, análisis con tshark y línea de comandos |
| `web` | Interfaz sin dependencias ni compilación, incrustada en el ejecutable |
| `scripts` | Ayudas para probar la ventana real |
| `.rust`, `.wireshark`, `target` | Herramientas y resultados de compilación; no son código |

## Probar la ventana real

```powershell
.\scripts\lanzar.ps1 ..\Flujo6.exe $env:TEMP\flujo6-prueba      # abre con depuración en el puerto 9333; imprime el PID
node scripts\cdp.js 9333 captura.png "return document.title"    # ejecuta JS y captura la interfaz
.\scripts\ventana.ps1 -id <PID> -png ventana.png                # captura con barra de título
```

Los diálogos de abrir, guardar y exportar son nativos: `cdp.js` los abre, pero no puede manejarlos.
Para trabajar solo en la interfaz: `.\cargo-local.cmd run -- servir` y abrir la dirección que imprime.

## Herramientas incluidas

- **Rust 1.101.0** `x86_64-pc-windows-gnu`, en `.rust`, perfil mínimo con `llvm-tools-preview`. No usa el del sistema.
- **Enlazador:** `rust-lld` (`.cargo/config.toml`). Con el `ld` de GNU el programa compila, pero la ventana falla al
  arrancar con una violación de acceso: se pierde una importación del crate `windows`.
- **`dlltool`:** `.rust/dlltool/dlltool.exe` es una copia de `llvm-ar.exe`; `cargo-local.cmd` la pone en el PATH.
- **Wireshark Portable 5.0.1**, en `.wireshark/WiresharkPortable`. `target/wireshark.tar.zst` es su copia comprimida:
  bórrala si cambias la versión, o se empaquetará la anterior.
- Las dependencias están descargadas en `.rust/cargo`. Para añadir una, quita `--offline` una vez.

## El ejecutable

`Flujo6.exe` = programa + `wireshark.tar.zst` + pie con longitud, huella y marca. Al abrirlo por primera vez extrae
Wireshark en `<datos>\wireshark-<huella>`. `target\release\flujo6.exe` es el mismo programa sin Wireshark dentro.
