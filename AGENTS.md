# Flujo 6

Aplicación de escritorio para Windows (Rust + WebView2): flujo de potencia de 6 buses con HVDC, publicado por GOOSE y
NGVL hacia un SEL RTAC y verificado con Wireshark. `Flujo6.exe` es el entregable; el código está en `codigo/`.

## Órdenes (PowerShell, desde `codigo`)

```powershell
.\cargo-local.cmd test --offline --workspace       # todas las pruebas
.\cargo-local.cmd test --offline -p calculo        # un solo crate
.\empaquetar.cmd                                   # genera ..\Flujo6.exe (ciérralo antes)
..\Flujo6.exe verificar --datos $env:TEMP\flujo6-prueba   # comprueba el ejecutable con tshark
```

Usa `cargo-local.cmd`, no `cargo`: Rust y el enlazador son los de `codigo/.rust`. Si faltan `codigo/.rust` o
`codigo/.wireshark` (clon nuevo), sigue «Preparar un clon nuevo» en `codigo/docs/desarrollo.md`.

## Al terminar un cambio

1. Pasa las pruebas, ejecuta `empaquetar.cmd` y `verificar`.
2. Si tocaste la interfaz, ábrela en la ventana real y mira una captura (`codigo/docs/desarrollo.md`).
3. Si cambió un formato o la API, actualiza `codigo/docs/contratos.md`; si cambió el uso, `README.md`.

## Reglas

- Interfaz, mensajes y documentación en español. En la interfaz, solo el texto que un ingeniero necesita.
- Todo se prepara solo: nada de instalaciones ni pasos manuales para el usuario. Excepción: Npcap.
- Calcular nunca publica; publicar es siempre una acción del usuario.
- El orden y los tipos de las señales son un contrato con el RTAC: no los cambies sin avisar.
- Un archivo nuevo en `codigo/web` hay que añadirlo también a `codigo/app/src/servidor.rs`, o la ventana saldrá vacía.
- Prueba siempre con `--datos <carpeta temporal>`: sin eso se usan los ajustes reales del usuario.
- No instales Npcap ni emitas GOOSE por una tarjeta de red sin permiso expreso del usuario.

## Sin comprobar

No lo des por hecho: que el RTAC acepte el NGVL y el `.cid`, y la instalación y el envío con Npcap. Los parámetros del
HVDC son supuestos.

## Más información

- `codigo/docs/desarrollo.md`: estructura, herramientas, pruebas en la ventana y formato del ejecutable.
- `codigo/docs/contratos.md`: señales GOOSE y NGVL, y API entre interfaz y programa.
- `README.md`: uso, modelo HVDC y qué está validado.
