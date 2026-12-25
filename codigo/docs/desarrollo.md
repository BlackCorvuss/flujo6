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

## Preparar un clon nuevo

`.rust` y `.wireshark` no están en Git. Si faltan, el agente las monta así, desde `codigo`, sin tocar el PATH ni instalar
nada en el sistema (unos 2,4 GB). Comprueba cada huella SHA-256 con `Get-FileHash` antes de abrir el archivo.

| Archivo | SHA-256 |
|---|---|
| [rustup-init.exe 1.29.4](https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-pc-windows-gnu/rustup-init.exe) | `3363f8d4543cb7fc4fccd01acfd3cab48d17d6c2243e4fd8e8cc82db71ad5def` |
| [WiresharkPortable64_5.0.1.paf.exe](https://www.wireshark.org/download/win64/all-versions/WiresharkPortable64_5.0.1.paf.exe) | `d27292221b0135bd4749e7b3ccb0d3527927d14d096154fdf5135f71825e1790` |

1. Rust, con `rustup-init.exe` guardado en `.rust\descarga`:

   ```powershell
   $env:RUSTUP_HOME = "$PWD\.rust\rustup"; $env:CARGO_HOME = "$PWD\.rust\cargo"
   .\.rust\descarga\rustup-init.exe -y --no-modify-path --profile minimal --default-host x86_64-pc-windows-gnu --default-toolchain 1.101.0-x86_64-pc-windows-gnu -c llvm-tools
   ```

2. `dlltool`:

   ```powershell
   mkdir .rust\dlltool
   copy .rust\rustup\toolchains\1.101.0-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\llvm-ar.exe .rust\dlltool\dlltool.exe
   ```

3. Dependencias: `.\cargo-local.cmd fetch --locked`
4. Wireshark, con 7-Zip: `7z x -o.wireshark\WiresharkPortable WiresharkPortable64_5.0.1.paf.exe`. Tiene que quedar
   `.wireshark\WiresharkPortable\App\Wireshark\tshark.exe`. Sin 7-Zip, abre el instalador, elige `.wireshark` como
   destino y cambia el nombre de la carpeta `WiresharkPortable64` a `WiresharkPortable`. Sus opciones silenciosas no funcionan.
5. Pasa las pruebas y ejecuta `empaquetar.cmd`, como indica `AGENTS.md`.

Son los pasos con los que se montó este proyecto, pero no se han repetido enteros en un clon limpio.

## El ejecutable

`Flujo6.exe` = programa + `wireshark.tar.zst` + pie con longitud, huella y marca. Al abrirlo por primera vez extrae
Wireshark en `<datos>\wireshark-<huella>`. `target\release\flujo6.exe` es el mismo programa sin Wireshark dentro.
