//! Recursos de Windows del ejecutable: icono, versión y manifiesto.
//! El .res se escribe a mano porque el proyecto no depende de rc.exe ni windres.
use std::path::PathBuf;

const MANIFIESTO: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
</windowsSettings></application>
</assembly>"#;

fn alinear(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn recurso(r: &mut Vec<u8>, tipo: u16, id: u16, datos: &[u8]) {
    r.extend((datos.len() as u32).to_le_bytes());
    r.extend(32u32.to_le_bytes());
    for n in [0xFFFF, tipo, 0xFFFF, id] {
        r.extend(n.to_le_bytes());
    }
    r.extend(0u32.to_le_bytes());
    r.extend(0x1030u16.to_le_bytes());
    r.extend(0u16.to_le_bytes());
    r.extend([0; 8]);
    r.extend(datos);
    alinear(r);
}

/// Bloque de VS_VERSIONINFO: longitud, longitud del valor, tipo, clave, valor e hijos.
fn bloque(clave: &str, texto: bool, valor: &[u8], hijos: &[Vec<u8>]) -> Vec<u8> {
    let n = if texto { valor.len() / 2 } else { valor.len() } as u16;
    let mut b = vec![0, 0];
    b.extend(n.to_le_bytes());
    b.extend(u16::from(texto).to_le_bytes());
    b.extend(utf16(clave));
    alinear(&mut b);
    b.extend(valor);
    for h in hijos {
        alinear(&mut b);
        b.extend(h);
    }
    let total = (b.len() as u16).to_le_bytes();
    b[..2].copy_from_slice(&total);
    b
}

fn version() -> Vec<u8> {
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = v.split('.').map(|x| x.parse().unwrap()).collect();
    let (ms, ls) = (n[0] << 16 | n[1], n[2] << 16);
    let fijo: Vec<u8> = [0xFEEF_04BD, 0x1_0000, ms, ls, ms, ls, 0x3F, 0, 0x4_0004, 1, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let texto = |k: &str, v: &str| bloque(k, true, &utf16(v), &[]);
    let tabla = bloque("0C0A04B0", true, &[], &[
        texto("FileDescription", "Flujo 6"),
        texto("ProductName", "Flujo 6"),
        texto("FileVersion", &v),
        texto("ProductVersion", &v),
        texto("OriginalFilename", "Flujo6.exe"),
    ]);
    bloque("VS_VERSION_INFO", false, &fijo, &[
        bloque("StringFileInfo", true, &[], &[tabla]),
        bloque("VarFileInfo", true, &[], &[bloque("Translation", false, &[0x0A, 0x0C, 0xB0, 0x04], &[])]),
    ])
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=recursos/flujo6.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let ico = std::fs::read("recursos/flujo6.ico").unwrap();
    // Recurso vacío inicial que identifica un .res de 32 bits.
    let mut r = vec![0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0];
    r.extend([0; 16]);
    let n = u16::from_le_bytes([ico[4], ico[5]]);
    let mut grupo = ico[..6].to_vec();
    for i in 0..n {
        let e = &ico[6 + 16 * usize::from(i)..][..16];
        let u32_en = |k: usize| u32::from_le_bytes(e[k..k + 4].try_into().unwrap()) as usize;
        recurso(&mut r, 3, i + 1, &ico[u32_en(12)..][..u32_en(8)]);
        grupo.extend(&e[..12]);
        grupo.extend((i + 1).to_le_bytes());
    }
    recurso(&mut r, 14, 1, &grupo);
    recurso(&mut r, 16, 1, &version());
    recurso(&mut r, 24, 1, MANIFIESTO.as_bytes());
    let ruta = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("flujo6.res");
    std::fs::write(&ruta, r).unwrap();
    println!("cargo:rustc-link-arg-bins={}", ruta.display());
}
