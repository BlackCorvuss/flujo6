//! Envío opcional por capa 2, cargando wpcap.dll en tiempo de ejecución.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Interfaz {
    pub nombre: String,
    pub descripcion: String,
}

/// Err con mensaje claro si Npcap no está instalado.
pub fn interfaces() -> Result<Vec<Interfaz>, String> {
    sistema::interfaces()
}

/// Interfaz abierta para enviar; se cierra al descartarla.
pub struct Emisor(sistema::Emisor);

impl Emisor {
    pub fn abrir(interfaz: &str) -> Result<Self, String> {
        sistema::Emisor::abrir(interfaz).map(Self)
    }
    pub fn enviar(&mut self, trama: &[u8]) -> Result<(), String> {
        self.0.enviar(trama)
    }
}

#[cfg(windows)]
mod sistema {
    use super::Interfaz;
    use std::ffi::{c_char, c_int, c_void, CStr, CString, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use std::ptr::{null_mut, NonNull};

    const PCAP_ERRBUF_SIZE: usize = 256;
    const DLT_EN10MB: c_int = 1;
    // Busca las dependencias (Packet.dll) solo junto a la DLL y en System32.
    const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0100;
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0800;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(destino: *mut u16, tamano: u32) -> u32;
        fn LoadLibraryExW(ruta: *const u16, reservado: *mut c_void, opciones: u32) -> *mut c_void;
        fn GetProcAddress(modulo: *mut c_void, nombre: *const c_char) -> *mut c_void;
        fn FreeLibrary(modulo: *mut c_void) -> c_int;
    }

    /// pcap_if_t de libpcap.
    #[repr(C)]
    struct PcapIf {
        siguiente: *mut PcapIf,
        nombre: *const c_char,
        descripcion: *const c_char,
        direcciones: *mut c_void,
        indicadores: u32,
    }

    type FindAllDevs = unsafe extern "C" fn(*mut *mut PcapIf, *mut c_char) -> c_int;
    type FreeAllDevs = unsafe extern "C" fn(*mut PcapIf);
    type OpenLive = unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, *mut c_char) -> *mut c_void;
    type Datalink = unsafe extern "C" fn(*mut c_void) -> c_int;
    type SendPacket = unsafe extern "C" fn(*mut c_void, *const u8, c_int) -> c_int;
    type GetErr = unsafe extern "C" fn(*mut c_void) -> *const c_char;
    type Close = unsafe extern "C" fn(*mut c_void);

    struct Modulo(NonNull<c_void>);
    impl Drop for Modulo {
        fn drop(&mut self) {
            // SAFETY: el módulo lo devolvió LoadLibraryExW y se libera una sola vez.
            unsafe { FreeLibrary(self.0.as_ptr()) };
        }
    }

    impl Modulo {
        fn simbolo(&self, nombre: &CStr) -> Result<NonNull<c_void>, String> {
            // SAFETY: módulo cargado y nombre terminado en NUL.
            NonNull::new(unsafe { GetProcAddress(self.0.as_ptr(), nombre.as_ptr()) })
                .ok_or_else(|| format!("wpcap.dll no exporta {}", nombre.to_string_lossy()))
        }
    }

    struct Wpcap {
        find_all_devs: FindAllDevs,
        free_all_devs: FreeAllDevs,
        open_live: OpenLive,
        datalink: Datalink,
        send_packet: SendPacket,
        get_err: GetErr,
        close: Close,
        // Mantiene la DLL cargada mientras se usen los punteros anteriores.
        _modulo: Modulo,
    }

    fn ruta_dll() -> Result<PathBuf, String> {
        let mut b = [0u16; 260];
        // SAFETY: el búfer es válido para el tamaño indicado.
        let n = unsafe { GetSystemDirectoryW(b.as_mut_ptr(), b.len() as u32) } as usize;
        if n == 0 || n >= b.len() {
            return Err("No se pudo obtener el directorio del sistema".into());
        }
        Ok(PathBuf::from(OsString::from_wide(&b[..n])).join("Npcap").join("wpcap.dll"))
    }

    impl Wpcap {
        fn cargar() -> Result<Self, String> {
            let ruta = ruta_dll()?;
            if !ruta.is_file() {
                return Err(format!(
                    "Npcap no está instalado (falta {}). Sin Npcap solo se genera el archivo .pcap",
                    ruta.display()
                ));
            }
            let ancha: Vec<u16> = ruta.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: ruta absoluta terminada en NUL; los indicadores excluyen PATH y el directorio actual.
            let modulo = unsafe {
                LoadLibraryExW(
                    ancha.as_ptr(),
                    null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            let modulo = Modulo(NonNull::new(modulo).ok_or_else(|| {
                format!("No se pudo cargar {}: {}", ruta.display(), std::io::Error::last_os_error())
            })?);
            // SAFETY: cada símbolo se convierte al tipo que declara la API pública de libpcap,
            // y `_modulo` mantiene la DLL cargada mientras existan los punteros.
            unsafe {
                use std::mem::transmute;
                type P = NonNull<c_void>;
                Ok(Self {
                    find_all_devs: transmute::<P, FindAllDevs>(modulo.simbolo(c"pcap_findalldevs")?),
                    free_all_devs: transmute::<P, FreeAllDevs>(modulo.simbolo(c"pcap_freealldevs")?),
                    open_live: transmute::<P, OpenLive>(modulo.simbolo(c"pcap_open_live")?),
                    datalink: transmute::<P, Datalink>(modulo.simbolo(c"pcap_datalink")?),
                    send_packet: transmute::<P, SendPacket>(modulo.simbolo(c"pcap_sendpacket")?),
                    get_err: transmute::<P, GetErr>(modulo.simbolo(c"pcap_geterr")?),
                    close: transmute::<P, Close>(modulo.simbolo(c"pcap_close")?),
                    _modulo: modulo,
                })
            }
        }
    }

    /// Copia una cadena C; vacía si el puntero es nulo.
    ///
    /// # Safety
    /// `p` debe ser nulo o apuntar a una cadena terminada en NUL.
    unsafe fn texto(p: *const c_char) -> String {
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }

    pub fn interfaces() -> Result<Vec<Interfaz>, String> {
        let w = Wpcap::cargar()?;
        let mut error = [0 as c_char; PCAP_ERRBUF_SIZE];
        let mut lista: *mut PcapIf = null_mut();
        // SAFETY: `lista` y `error` son válidos; el búfer tiene PCAP_ERRBUF_SIZE octetos.
        if unsafe { (w.find_all_devs)(&mut lista, error.as_mut_ptr()) } != 0 {
            // SAFETY: libpcap deja en el búfer una cadena terminada en NUL.
            let detalle = unsafe { texto(error.as_ptr()) };
            return Err(format!("Npcap no pudo enumerar las interfaces: {detalle}"));
        }
        let mut salida = Vec::new();
        let mut p = lista;
        // SAFETY: lista enlazada de libpcap, válida hasta pcap_freealldevs; los textos se copian.
        unsafe {
            while let Some(i) = p.as_ref() {
                salida.push(Interfaz { nombre: texto(i.nombre), descripcion: texto(i.descripcion) });
                p = i.siguiente;
            }
            (w.free_all_devs)(lista);
        }
        Ok(salida)
    }

    pub struct Emisor {
        pcap: NonNull<c_void>,
        w: Wpcap,
    }

    // SAFETY: `pcap` y el módulo no dependen del hilo que los creó: libpcap permite usar un
    // pcap_t desde cualquier hilo mientras no haya llamadas simultáneas, y FreeLibrary vale
    // desde cualquiera. Emisor es su único dueño, no expone los punteros y solo los usa con
    // `&mut self` o en Drop, así que nunca hay dos llamadas a la vez. No se implementa Sync.
    unsafe impl Send for Emisor {}

    impl Emisor {
        pub fn abrir(interfaz: &str) -> Result<Self, String> {
            let w = Wpcap::cargar()?;
            let nombre =
                CString::new(interfaz).map_err(|_| "Nombre de interfaz no válido".to_string())?;
            let mut error = [0 as c_char; PCAP_ERRBUF_SIZE];
            // SAFETY: nombre terminado en NUL y búfer de error de PCAP_ERRBUF_SIZE octetos.
            // Sin modo promiscuo: solo se envía.
            let p = unsafe { (w.open_live)(nombre.as_ptr(), 65535, 0, 100, error.as_mut_ptr()) };
            let Some(pcap) = NonNull::new(p) else {
                // SAFETY: libpcap deja en el búfer una cadena terminada en NUL.
                let detalle = unsafe { texto(error.as_ptr()) };
                return Err(format!("No se pudo abrir la interfaz {interfaz}: {detalle}"));
            };
            let emisor = Self { pcap, w };
            // SAFETY: `pcap` está abierto.
            if unsafe { (emisor.w.datalink)(emisor.pcap.as_ptr()) } != DLT_EN10MB {
                return Err(format!("La interfaz {interfaz} no es Ethernet"));
            }
            Ok(emisor)
        }

        pub fn enviar(&mut self, trama: &[u8]) -> Result<(), String> {
            let n = c_int::try_from(trama.len()).map_err(|_| "Trama demasiado larga".to_string())?;
            // SAFETY: `pcap` está abierto y `trama` es legible durante la llamada.
            if unsafe { (self.w.send_packet)(self.pcap.as_ptr(), trama.as_ptr(), n) } != 0 {
                // SAFETY: pcap_geterr devuelve una cadena propiedad de `pcap`, que se copia.
                let detalle = unsafe { texto((self.w.get_err)(self.pcap.as_ptr())) };
                return Err(format!("Npcap no pudo enviar la trama: {detalle}"));
            }
            Ok(())
        }
    }

    impl Drop for Emisor {
        fn drop(&mut self) {
            // SAFETY: se cierra una sola vez, antes de descargar la DLL (campo `w`).
            unsafe { (self.w.close)(self.pcap.as_ptr()) };
        }
    }
}

#[cfg(not(windows))]
mod sistema {
    use super::Interfaz;

    const NO_DISPONIBLE: &str = "El envío directo por red solo está disponible en Windows con Npcap";

    pub fn interfaces() -> Result<Vec<Interfaz>, String> {
        Err(NO_DISPONIBLE.into())
    }

    pub struct Emisor;
    impl Emisor {
        pub fn abrir(_interfaz: &str) -> Result<Self, String> {
            Err(NO_DISPONIBLE.into())
        }
        pub fn enviar(&mut self, _trama: &[u8]) -> Result<(), String> {
            Err(NO_DISPONIBLE.into())
        }
    }
}
