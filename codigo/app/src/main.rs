//! Flujo 6: flujo de potencia de 6 buses con publicación GOOSE y NGVL.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analisis;
mod config;
mod escritorio;
mod herramientas;
mod motor;
mod red;
mod servidor;
mod webview2;

use config::Config;
use herramientas::Herramientas;
use modelo::Solucion;
use motor::Motor;
use servidor::{archivos, Compartido};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::SystemTime;

const AYUDA: &str = "\
Flujo 6

Uso: Flujo6 [orden] [opciones]

  ventana      Abre la aplicación (por defecto)
  calcular     Resuelve el caso base y muestra las tablas
  verificar    Comprueba el cálculo, GOOSE y NGVL con Wireshark
  exportar     Guarda resultados y archivos del caso base, y envía NGVL una vez
  servir       Sirve la interfaz en http://127.0.0.1:<puerto_web>/
  interfaces   Lista las tarjetas de red
  config       Muestra la configuración en TOML

  --config <archivo>   Configuración (por defecto, flujo6.toml en la carpeta de datos)
  --datos <carpeta>    Carpeta de datos (por defecto, %LOCALAPPDATA%\\Flujo6)
";

fn main() {
    let con_orden = std::env::args().len() > 1;
    if con_orden {
        use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: sin punteros; falla sin consecuencias si no hay consola.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    if let Err(e) = ejecutar() {
        eprintln!("Error: {e}");
        if !con_orden {
            escritorio::mostrar_error(&e);
        }
        std::process::exit(1);
    }
}

fn ejecutar() -> Result<(), String> {
    let (mut orden, mut ruta, mut datos) = (None, None, None);
    let mut args = std::env::args().skip(1);
    let mut resto = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" | "--ayuda" | "ayuda" => {
                print!("{AYUDA}");
                return Ok(());
            }
            "--config" => ruta = Some(PathBuf::from(args.next().ok_or("Falta el archivo tras --config")?)),
            "--datos" => datos = Some(PathBuf::from(args.next().ok_or("Falta la carpeta tras --datos")?)),
            _ if a.starts_with('-') => return Err(format!("Argumento desconocido: {a}\n\n{AYUDA}")),
            _ if orden.is_none() => orden = Some(a),
            _ => resto.push(PathBuf::from(a)),
        }
    }
    let orden = orden.as_deref().unwrap_or("ventana");
    if let ("empaquetar", [tar, salida]) = (orden, &resto[..]) {
        return herramientas::empaquetar(tar, salida);
    }
    if !resto.is_empty() {
        return Err(format!("Argumento desconocido: {}\n\n{AYUDA}", resto[0].display()));
    }
    let datos = match datos {
        Some(d) => std::path::absolute(d).map_err(|e| e.to_string())?,
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Falta la variable LOCALAPPDATA")?).join("Flujo6"),
    };
    std::fs::create_dir_all(&datos).map_err(|e| format!("No se pudo crear {}: {e}", datos.display()))?;
    let ruta = ruta.unwrap_or_else(|| datos.join(config::ARCHIVO));
    let cfg = config::cargar(&ruta, &datos)?;
    match orden {
        "ventana" => {
            if escritorio::ya_abierta() {
                return Ok(());
            }
            // Lo que dejara a medias un cierre forzado.
            let _ = std::fs::remove_dir_all(datos.join("temporal"));
            escritorio::abrir(compartido(cfg, ruta, datos, 0)?)
        }
        "servir" => servir(cfg, ruta, datos),
        "calcular" => {
            let caso = cfg.caso();
            let s = calculo::resolver(&caso, &Default::default()).map_err(|e| e.to_string())?;
            mostrar(&s);
            let sin = modelo::Caso { hvdc: None, ..caso };
            let sin = calculo::resolver(&sin, &Default::default()).map_err(|e| e.to_string())?;
            println!("\n{:>10} {:>12} {:>11}", "", "Pérdidas MW", "Eficiencia");
            for (n, s) in [("Sin HVDC", &sin), ("Con HVDC", &s)] {
                println!("{n:>10} {:>12.3} {:>9.2} %", s.perdidas_mw, motor::eficiencia_pct(s));
            }
            Ok(())
        }
        "verificar" => verificar(&cfg, &datos),
        "exportar" => exportar(&cfg),
        "interfaces" => {
            for i in red::interfaces() {
                println!("{}  {}  {}\n    {}\n    {}", i.titulo, i.ip, i.mac, i.descripcion, i.nombre);
            }
            Ok(())
        }
        "config" => {
            print!("{}", toml::to_string(&cfg).map_err(|e| e.to_string())?);
            Ok(())
        }
        o => Err(format!("Orden desconocida: {o}\n\n{AYUDA}")),
    }
}

/// Motor listo y Wireshark preparándose en segundo plano.
fn compartido(cfg: Config, ruta_config: PathBuf, datos: PathBuf, puerto: u16) -> Result<Arc<Compartido>, String> {
    let mut motor = match Motor::nuevo(&cfg, cfg.caso()) {
        Ok(m) => m,
        // La tarjeta guardada puede haber desaparecido: se arranca sin ella y se avisa.
        Err(e) if !cfg.interfaz_goose.is_empty() => {
            let sin = Config { interfaz_goose: String::new(), ..cfg };
            let mut m = Motor::nuevo(&sin, sin.caso())?;
            m.avisar_goose(e);
            m
        }
        Err(e) => return Err(e),
    };
    motor.restablecer();
    let herramientas = Arc::new(Herramientas::nuevas(datos.clone()));
    let h = herramientas.clone();
    std::thread::spawn(move || h.preparar());
    Ok(Arc::new(Compartido {
        motor: Mutex::new(motor),
        aviso: Condvar::new(),
        puerto,
        datos,
        ruta_config,
        herramientas,
        duena: OnceLock::new(),
        cerrar: OnceLock::new(),
    }))
}

fn servir(cfg: Config, ruta: PathBuf, datos: PathBuf) -> Result<(), String> {
    let l = TcpListener::bind(("127.0.0.1", cfg.puerto_web))
        .map_err(|e| format!("No se pudo usar el puerto {}: {e}. Cámbialo con puerto_web.", cfg.puerto_web))?;
    let puerto = l.local_addr().map_err(|e| e.to_string())?.port();
    let c = compartido(cfg, ruta, datos, puerto)?;
    let c2 = c.clone();
    std::thread::spawn(move || servidor::publicar_en_bucle(&c2));
    println!("Flujo 6 en http://127.0.0.1:{puerto}/  (Ctrl+C para salir)");
    servidor::escuchar(l, c);
    Ok(())
}

fn verificar(cfg: &Config, datos: &Path) -> Result<(), String> {
    let h = Herramientas::nuevas(datos.to_path_buf());
    h.preparar();
    let caso = cfg.caso();
    let s = calculo::resolver(&caso, &Default::default()).map_err(|e| e.to_string())?;
    let v = analisis::verificar(&h, datos, cfg, &caso, &s)?;
    for p in v["pruebas"].as_array().into_iter().flatten() {
        let r = if p["ok"] == true { "Correcto" } else { "FALLO" };
        println!("{r:<9} {:<24} {}", p["nombre"].as_str().unwrap_or(""), p["detalle"].as_str().unwrap_or(""));
    }
    if v["ok"] == true { Ok(()) } else { Err("La verificación ha fallado".into()) }
}

fn exportar(cfg: &Config) -> Result<(), String> {
    let dir = cfg.carpeta_salidas.join(format!("exportacion-{}", motor::unix_ms(SystemTime::now())));
    let mut cfg = cfg.clone();
    cfg.carpeta_salidas = dir.clone();
    let mut m = Motor::nuevo(&cfg, cfg.caso())?;
    m.restablecer();
    m.publicar()?;
    let guardar = |n: &str, t: &str| std::fs::write(dir.join(n), t).map_err(|e| format!("No se pudo guardar {n}: {e}"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let e = m.estado();
    guardar("resultados.json", &serde_json::to_string_pretty(&e).map_err(|e| e.to_string())?)?;
    for (n, t) in archivos(&cfg)? {
        guardar(&n, &t)?;
    }
    println!("Archivos guardados en {}", dir.display());
    for canal in ["goose", "ngvl"] {
        if let Some(err) = e["publicacion"][canal]["error"].as_str() {
            return Err(format!("{canal}: {err}"));
        }
    }
    println!("NGVL enviado a {}", e["publicacion"]["ngvl"]["destino"].as_str().unwrap_or(""));
    Ok(())
}

fn mostrar(s: &Solucion) {
    println!("Convergió en {} iteraciones (desajuste {:.2e} p.u.)\n", s.iteraciones, s.desajuste_pu);
    println!("{:>3} {:>6} {:>8} {:>9} {:>9} {:>9}", "Bus", "Tipo", "V p.u.", "Ángulo °", "P MW", "Q MVAr");
    for b in &s.buses {
        let t = format!("{:?}", b.tipo_efectivo);
        println!("{:>3} {t:>6} {:>8.4} {:>9.3} {:>9.2} {:>9.2}", b.id, b.v_pu, b.ang_deg, b.p_mw, b.q_mvar);
    }
    println!("\n{:>5} {:>9} {:>9} {:>9} {:>9} {:>9} {:>7}", "Línea", "P desde", "Q desde", "P hasta", "Q hasta", "Pérdidas", "Carga");
    for r in &s.ramas {
        println!(
            "{:>5} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>9.3} {:>6.1}%",
            format!("{}-{}", r.desde, r.hasta), r.p_desde_mw, r.q_desde_mvar, r.p_hasta_mw, r.q_hasta_mvar, r.perdidas_mw, r.carga_pct
        );
    }
    if let Some(h) = &s.hvdc {
        println!("\nHVDC {}-{}, al {:.1} % de carga", h.desde, h.hasta, h.carga_pct);
        println!("  Bus {}: toma {:.2} MW, inyecta {:.2} MVAr", h.desde, h.p_desde_mw, 0.0 - h.q_desde_mvar);
        println!("  Bus {}: entrega {:.2} MW, inyecta {:.2} MVAr", h.hasta, 0.0 - h.p_hasta_mw, 0.0 - h.q_hasta_mvar);
        println!(
            "  Pérdidas: {:.3} MW (convertidores {:.3} y {:.3}, línea {:.3})",
            h.perdidas_mw, h.perdidas_desde_mw, h.perdidas_hasta_mw, h.perdidas_linea_mw
        );
    }
    println!("\nPérdidas totales: {:.3} MW; Q neta de las líneas: {:.3} MVAr", s.perdidas_mw, s.perdidas_mvar);
    for a in &s.avisos {
        println!("Aviso: {a}");
    }
}

#[cfg(test)]
mod pruebas;
