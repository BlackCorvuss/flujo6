//! Programas auxiliares: Wireshark (incluido en el ejecutable) y Npcap (instalador oficial).
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MARCA: &[u8; 8] = b"FLUJO6WS";
/// longitud (8) + huella (8) + marca (8)
const PIE: u64 = 24;
const LIMITE_TSHARK: Duration = Duration::from_secs(30);

const NPCAP_URL: &str = "https://npcap.com/dist/npcap-1.90.exe";
const NPCAP_FIRMANTE: &str = "O=Nmap Software LLC,";

enum Wireshark {
    Preparando(u8),
    Listo(PathBuf),
    Error(String),
}

pub struct Herramientas {
    datos: PathBuf,
    wireshark: Mutex<Wireshark>,
    instalando: AtomicBool,
    error_npcap: Mutex<Option<String>>,
}

fn fnv(mut h: u64, b: &[u8]) -> u64 {
    for x in b {
        h = (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3);
    }
    h
}
const FNV: u64 = 0xcbf2_9ce4_8422_2325;

struct Paquete {
    inicio: u64,
    largo: u64,
    huella: u64,
}

/// El paquete va añadido al final del ejecutable, tras el que se escribe el pie.
fn paquete(f: &mut File) -> std::io::Result<Option<Paquete>> {
    let total = f.metadata()?.len();
    if total < PIE {
        return Ok(None);
    }
    let mut pie = [0; PIE as usize];
    f.seek(SeekFrom::Start(total - PIE))?;
    f.read_exact(&mut pie)?;
    let largo = u64::from_le_bytes(pie[..8].try_into().unwrap());
    if pie[16..] != MARCA[..] || largo > total - PIE {
        return Ok(None);
    }
    let huella = u64::from_le_bytes(pie[8..16].try_into().unwrap());
    Ok(Some(Paquete { inicio: total - PIE - largo, largo, huella }))
}

/// Orden interna de empaquetado: copia este ejecutable con el paquete añadido.
pub fn empaquetar(tar_zst: &Path, salida: &Path) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let exe = std::env::current_exe().map_err(e)?;
    if paquete(&mut File::open(&exe).map_err(e)?).map_err(e)?.is_some() {
        return Err("Este ejecutable ya lleva el paquete".into());
    }
    let datos = std::fs::read(tar_zst).map_err(e)?;
    let mut f = File::create(salida).map_err(e)?;
    std::io::copy(&mut File::open(&exe).map_err(e)?, &mut f).map_err(e)?;
    f.write_all(&datos).map_err(e)?;
    f.write_all(&(datos.len() as u64).to_le_bytes()).map_err(e)?;
    f.write_all(&fnv(FNV, &datos).to_le_bytes()).map_err(e)?;
    f.write_all(MARCA).map_err(e)
}

/// Lector que avisa del porcentaje leído y calcula la huella.
struct Contado<'a, R> {
    r: R,
    leido: u64,
    total: u64,
    huella: u64,
    pct: u8,
    avisar: &'a dyn Fn(u8),
}

impl<R: Read> Read for Contado<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = self.r.read(b)?;
        self.leido += n as u64;
        self.huella = fnv(self.huella, &b[..n]);
        let pct = (self.leido * 100 / self.total.max(1)) as u8;
        if pct != self.pct {
            self.pct = pct;
            (self.avisar)(pct);
        }
        Ok(n)
    }
}

fn extraer(f: File, p: &Paquete, destino: &Path, avisar: &dyn Fn(u8)) -> Result<(), String> {
    let e = |e: std::io::Error| format!("No se pudo preparar Wireshark: {e}");
    let mut f = f;
    f.seek(SeekFrom::Start(p.inicio)).map_err(e)?;
    let temporal = destino.with_extension("parcial");
    if temporal.exists() {
        std::fs::remove_dir_all(&temporal).map_err(e)?;
    }
    std::fs::create_dir_all(&temporal).map_err(e)?;
    let r = std::io::BufReader::with_capacity(1 << 20, f.take(p.largo));
    let mut c = Contado { r, leido: 0, total: p.largo, huella: FNV, pct: 0, avisar };
    {
        let z = ruzstd::decoding::StreamingDecoder::new(&mut c).map_err(|x| format!("No se pudo preparar Wireshark: {x}"))?;
        let mut t = tar::Archive::new(z);
        t.set_preserve_mtime(false);
        t.unpack(&temporal).map_err(e)?;
    }
    std::io::copy(&mut c, &mut std::io::sink()).map_err(e)?;
    if (c.leido, c.huella) != (p.largo, p.huella) {
        let _ = std::fs::remove_dir_all(&temporal);
        return Err("El ejecutable está dañado: vuelve a copiarlo".into());
    }
    std::fs::rename(&temporal, destino).map_err(e)
}

/// Durante el desarrollo se usa el Wireshark portátil del proyecto.
fn wireshark_del_proyecto() -> Option<PathBuf> {
    let mut bases: Vec<PathBuf> = std::env::current_exe().ok()?.ancestors().map(Path::to_path_buf).collect();
    if cfg!(debug_assertions) {
        bases.push(Path::new(option_env!("CARGO_MANIFEST_DIR").unwrap_or("")).join(".."));
    }
    bases.iter().map(|d| d.join(".wireshark/WiresharkPortable/App/Wireshark")).find(|d| d.join("tshark.exe").is_file())
}

pub fn npcap_instalado() -> bool {
    let sistema = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&sistema).join("System32/Npcap/wpcap.dll").is_file()
}

impl Herramientas {
    pub fn nuevas(datos: PathBuf) -> Self {
        Self {
            datos,
            wireshark: Mutex::new(Wireshark::Preparando(0)),
            instalando: AtomicBool::new(false),
            error_npcap: Mutex::new(None),
        }
    }

    fn fijar(&self, w: Wireshark) {
        *self.wireshark.lock().unwrap_or_else(|e| e.into_inner()) = w;
    }

    /// Deja Wireshark listo; la primera vez lo extrae del ejecutable.
    pub fn preparar(&self) {
        let r = (|| {
            let e = |e: std::io::Error| e.to_string();
            let mut f = File::open(std::env::current_exe().map_err(e)?).map_err(e)?;
            let Some(p) = paquete(&mut f).map_err(e)? else {
                return wireshark_del_proyecto().ok_or_else(|| "Este ejecutable no incluye Wireshark".into());
            };
            let destino = self.datos.join(format!("wireshark-{:016x}", p.huella));
            if !destino.join("Wireshark/tshark.exe").is_file() {
                extraer(f, &p, &destino, &|pct| self.fijar(Wireshark::Preparando(pct)))?;
            }
            Ok(destino.join("Wireshark"))
        })();
        self.fijar(match r {
            Ok(d) => Wireshark::Listo(d),
            Err(e) => Wireshark::Error(e),
        });
    }

    fn programa(&self, nombre: &str) -> Result<PathBuf, String> {
        match &*self.wireshark.lock().unwrap_or_else(|e| e.into_inner()) {
            Wireshark::Listo(d) => Ok(d.join(nombre)),
            Wireshark::Preparando(_) => Err("Wireshark aún se está preparando".into()),
            Wireshark::Error(e) => Err(e.clone()),
        }
    }

    pub fn listo(&self) -> Result<(), String> {
        self.programa("").map(|_| ())
    }

    /// Perfil propio: no toca el del Wireshark que tenga instalado el usuario.
    fn orden(&self, nombre: &str) -> Result<Command, String> {
        let mut c = Command::new(self.programa(nombre)?);
        c.env("WIRESHARK_CONFIG_DIR", self.datos.join("perfil-wireshark")).current_dir(&self.datos);
        Ok(c)
    }

    /// Ejecuta tshark con el decodificador NGVL y devuelve su salida.
    pub fn tshark(&self, pcap: &Path, lua: &Path, args: &[&str]) -> Result<String, String> {
        let mut c = self.orden("tshark.exe")?;
        c.arg("-n").arg("-r").arg(pcap).arg("-X").arg(format!("lua_script:{}", lua.display())).args(args);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
        let mut h = c.spawn().map_err(|e| format!("No se pudo ejecutar tshark: {e}"))?;
        let leer = |mut r: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                let _ = r.read_to_end(&mut b);
                String::from_utf8_lossy(&b).into_owned()
            })
        };
        let salida = leer(Box::new(h.stdout.take().unwrap()));
        let error = leer(Box::new(h.stderr.take().unwrap()));
        let fin = Instant::now() + LIMITE_TSHARK;
        let estado = loop {
            match h.try_wait().map_err(|e| e.to_string())? {
                Some(s) => break s,
                None if Instant::now() > fin => {
                    let _ = h.kill();
                    let _ = h.wait();
                    return Err("tshark no respondió a tiempo".into());
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let error = error.join().unwrap_or_default();
        if !estado.success() {
            let e = error.trim().trim_start_matches("tshark: ").replace('\r', "");
            return Err(if e.is_empty() { format!("tshark terminó con error ({estado})") } else { e });
        }
        Ok(salida.join().unwrap_or_default())
    }

    pub fn abrir_wireshark(&self, pcap: &Path, lua: &Path) -> Result<(), String> {
        let mut c = self.orden("Wireshark.exe")?;
        c.arg("-X").arg(format!("lua_script:{}", lua.display())).arg("-r").arg(pcap);
        c.spawn().map(|_| ()).map_err(|e| format!("No se pudo abrir Wireshark: {e}"))
    }

    /// Descarga el instalador oficial, comprueba su firma y lo abre: Windows pide permiso al usuario.
    pub fn instalar_npcap(self: &Arc<Self>) {
        if npcap_instalado() || self.instalando.swap(true, Ordering::SeqCst) {
            return;
        }
        *self.error_npcap.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let yo = self.clone();
        std::thread::spawn(move || {
            let r = yo.descargar_npcap();
            *yo.error_npcap.lock().unwrap_or_else(|e| e.into_inner()) = r.err();
            yo.instalando.store(false, Ordering::SeqCst);
        });
    }

    fn descargar_npcap(&self) -> Result<(), String> {
        const GUION: &str = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; \
            [Net.ServicePointManager]::SecurityProtocol='Tls12'; \
            try { Invoke-WebRequest -UseBasicParsing -Uri $env:F6_URL -OutFile $env:F6_EXE } catch { exit 2 }; \
            $f = Get-AuthenticodeSignature -LiteralPath $env:F6_EXE; \
            if ($f.Status -ne 'Valid' -or -not $f.SignerCertificate.Subject.Contains($env:F6_FIRMANTE)) { exit 3 }; \
            try { Start-Process -FilePath $env:F6_EXE -Wait } catch { exit 4 }";
        let exe = self.datos.join("npcap-instalador.exe");
        let r = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", GUION])
            .env("F6_URL", NPCAP_URL)
            .env("F6_EXE", &exe)
            .env("F6_FIRMANTE", NPCAP_FIRMANTE)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let _ = std::fs::remove_file(&exe);
        match r.map_err(|e| e.to_string())?.code() {
            Some(0) if npcap_instalado() => Ok(()),
            Some(0 | 4) => Err("Instalación cancelada".into()),
            Some(2) => Err("No se pudo descargar Npcap".into()),
            Some(3) => Err("La firma del instalador de Npcap no es válida".into()),
            _ => Err("No se pudo instalar Npcap".into()),
        }
    }

    pub fn estado(&self) -> Value {
        let w = match &*self.wireshark.lock().unwrap_or_else(|e| e.into_inner()) {
            Wireshark::Preparando(p) => json!({ "estado": "preparando", "progreso_pct": p, "error": null }),
            Wireshark::Listo(_) => json!({ "estado": "listo", "progreso_pct": 100, "error": null }),
            Wireshark::Error(e) => json!({ "estado": "error", "progreso_pct": 0, "error": e }),
        };
        let error = self.error_npcap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let n = match () {
            _ if npcap_instalado() => "listo",
            _ if self.instalando.load(Ordering::SeqCst) => "instalando",
            _ if error.is_some() => "error",
            _ => "falta",
        };
        json!({ "wireshark": w, "npcap": { "estado": n, "error": error } })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_paquete_se_extrae_y_un_archivo_danado_se_rechaza() {
        // Paquete mínimo hecho con el tar de Windows, que también usa empaquetar.cmd.
        let dir = std::env::temp_dir().join(format!("flujo6-{}-paquete", std::process::id()));
        std::fs::create_dir_all(dir.join("Wireshark")).unwrap();
        let contenido = vec![7u8; 300_000];
        std::fs::write(dir.join("Wireshark/tshark.exe"), &contenido).unwrap();
        let ok = Command::new("C:/Windows/System32/tar.exe")
            .current_dir(&dir)
            .args(["--zstd", "-cf", "p.tar.zst", "Wireshark"])
            .status()
            .unwrap();
        assert!(ok.success());
        let datos = std::fs::read(dir.join("p.tar.zst")).unwrap();
        let mut bueno = b"MZ ejecutable".to_vec();
        bueno.extend(&datos);
        bueno.extend((datos.len() as u64).to_le_bytes());
        bueno.extend(fnv(FNV, &datos).to_le_bytes());
        bueno.extend(MARCA);
        let probar = |b: &[u8], n: &str| {
            let r = dir.join(n);
            std::fs::write(&r, b).unwrap();
            let mut f = File::open(&r).unwrap();
            let p = paquete(&mut f).unwrap().unwrap();
            let d = dir.join(format!("{n}-destino"));
            let pct = std::cell::Cell::new(0);
            (extraer(f, &p, &d, &|x| pct.set(x)), d, pct.get())
        };
        let (r, d, pct) = probar(&bueno, "bueno");
        r.unwrap();
        assert_eq!((std::fs::read(d.join("Wireshark/tshark.exe")).unwrap() == contenido, pct), (true, 100));
        let mut malo = bueno.clone();
        let i = 13 + datos.len() / 2;
        malo[i] ^= 0xFF;
        let (r, d, _) = probar(&malo, "malo");
        assert!(r.is_err() && !d.exists());
        let sin = dir.join("sin");
        std::fs::write(&sin, vec![0; 100]).unwrap();
        assert!(paquete(&mut File::open(&sin).unwrap()).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
