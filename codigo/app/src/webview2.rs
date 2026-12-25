//! Cargador de WebView2 incluido en el ejecutable.
//!
//! Estas funciones sustituyen a las de WebView2Loader.dll al enlazar: así el programa no
//! depende de una DLL junto al .exe. La primera llamada la escribe en la carpeta de datos y la carga.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::core::{s, HRESULT, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

static DLL: &[u8] = include_bytes!("../recursos/WebView2Loader.dll");
static CARPETA: OnceLock<PathBuf> = OnceLock::new();

pub fn usar_carpeta(d: PathBuf) {
    let _ = CARPETA.set(d);
}

fn funcion(nombre: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    static MODULO: OnceLock<Option<usize>> = OnceLock::new();
    let m = MODULO.get_or_init(|| {
        let r = CARPETA.get()?.join("WebView2Loader.dll");
        if std::fs::read(&r).ok().as_deref() != Some(DLL) {
            std::fs::write(&r, DLL).ok()?;
        }
        let ancha: Vec<u16> = r.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: ruta absoluta terminada en NUL, con el contenido que se acaba de comprobar.
        let m = unsafe { LoadLibraryExW(PCWSTR(ancha.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
        Some(m.0 as usize)
    });
    // SAFETY: el módulo sigue cargado hasta el final del proceso.
    (*m).and_then(|m| unsafe { GetProcAddress(HMODULE(m as *mut c_void), nombre) })
}

#[no_mangle]
unsafe extern "system" fn CreateCoreWebView2EnvironmentWithOptions(
    navegador: PCWSTR, datos: PCWSTR, opciones: *mut c_void, al_crear: *mut c_void,
) -> HRESULT {
    type F = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
    match funcion(s!("CreateCoreWebView2EnvironmentWithOptions")) {
        // SAFETY: es la firma que publica WebView2.h.
        Some(f) => unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, F>(f)(navegador, datos, opciones, al_crear) },
        None => E_FAIL,
    }
}

#[no_mangle]
unsafe extern "system" fn GetAvailableCoreWebView2BrowserVersionString(navegador: PCWSTR, version: *mut PWSTR) -> HRESULT {
    type F = unsafe extern "system" fn(PCWSTR, *mut PWSTR) -> HRESULT;
    match funcion(s!("GetAvailableCoreWebView2BrowserVersionString")) {
        // SAFETY: es la firma que publica WebView2.h.
        Some(f) => unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, F>(f)(navegador, version) },
        None => E_FAIL,
    }
}
