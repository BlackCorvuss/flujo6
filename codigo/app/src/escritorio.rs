//! Ventana nativa: la interfaz se sirve por un protocolo propio, sin abrir ningún puerto.
use crate::servidor::{despachar, publicar_en_bucle, Compartido, Peticion, SEGURIDAD};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::num::NonZeroIsize;
use std::sync::{Arc, Mutex};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
use wry::http::{Request, Response};
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

const CLASE: PCWSTR = w!("Flujo6Ventana");
const INICIO: &str = "http://flujo6.localhost/";
const WEBVIEW2: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Ventana dueña de los diálogos, para que sean modales.
#[derive(Clone, Copy)]
pub struct Duena(NonZeroIsize);

impl HasWindowHandle for Duena {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: la ventana principal vive hasta que termina el proceso.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0))) })
    }
}
impl HasDisplayHandle for Duena {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

pub fn mostrar_error(m: &str) {
    MessageDialog::new().set_level(MessageLevel::Error).set_title("Flujo 6").set_description(m).show();
}

/// Si ya hay una ventana abierta la trae al frente y devuelve `true`.
pub fn ya_abierta() -> bool {
    // SAFETY: llamadas sin punteros propios; el mutex se conserva abierto a propósito.
    unsafe {
        let m = CreateMutexW(None, false, w!("Local\\Flujo6Escritorio"));
        if m.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if let Ok(v) = FindWindowW(CLASE, None) {
            if IsIconic(v).as_bool() {
                let _ = ShowWindow(v, SW_RESTORE);
            }
            let _ = SetForegroundWindow(v);
        }
        true
    }
}

enum Aviso {
    Titulo(String),
    /// La interfaz recibió la petición de cierre y pregunta ella.
    Atendido,
    Cerrar,
}

fn atender(c: &Compartido, r: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let texto = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    let p = Peticion {
        metodo: r.method().to_string(),
        ruta: r.uri().path_and_query().map_or("/", |x| x.as_str()).to_string(),
        cabeceras: ["content-type"].iter().filter_map(|k| Some((k.to_string(), texto(k)?))).collect(),
        cuerpo: r.body().clone(),
    };
    let x = despachar(&p, c);
    let mut b = Response::builder().status(x.codigo).header("Content-Type", x.tipo).header("Cache-Control", "no-store");
    for (k, v) in SEGURIDAD {
        b = b.header(*k, *v);
    }
    b.body(x.cuerpo).unwrap_or_default()
}

pub fn abrir(c: Arc<Compartido>) -> Result<(), String> {
    crate::webview2::usar_carpeta(c.datos.clone());
    if wry::webview_version().is_err() {
        let r = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("Flujo 6")
            .set_description("Falta Microsoft WebView2. ¿Descargarlo?")
            .set_buttons(MessageButtons::YesNo)
            .show();
        if r == MessageDialogResult::Yes {
            let _ = std::process::Command::new("explorer").arg(WEBVIEW2).spawn();
        }
        return Ok(());
    }

    let bucle = EventLoopBuilder::<Aviso>::with_user_event().build();
    let ventana = WindowBuilder::new()
        .with_title("Flujo 6")
        .with_inner_size(LogicalSize::new(1366.0, 820.0))
        .with_min_inner_size(LogicalSize::new(1024.0, 640.0))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_window_classname("Flujo6Ventana")
        .with_visible(false)
        .build(&bucle)
        .map_err(|e| e.to_string())?;
    let duena = NonZeroIsize::new(ventana.hwnd() as isize).map(Duena);
    if let Some(d) = duena {
        let _ = c.duena.set(d);
    }

    let mut contexto = WebContext::new(Some(c.datos.join("webview2")));
    let cerrar = Mutex::new(bucle.create_proxy());
    let _ = c.cerrar.set(Box::new(move || {
        let _ = cerrar.lock().unwrap_or_else(|e| e.into_inner()).send_event(Aviso::Cerrar);
    }));
    let (c2, avisar) = (c.clone(), bucle.create_proxy());
    let vista = WebViewBuilder::new_with_web_context(&mut contexto)
        .with_asynchronous_custom_protocol("flujo6".into(), move |_, r, responder| {
            // En otro hilo: un cálculo o un diálogo no deben congelar la ventana.
            let c = c2.clone();
            std::thread::spawn(move || responder.respond(atender(&c, r)));
        })
        .with_document_title_changed_handler(move |t| {
            let _ = avisar.send_event(Aviso::Titulo(t));
        })
        .with_navigation_handler(|u| u.starts_with(INICIO) || u == "about:blank")
        .with_new_window_req_handler(|u, _| {
            if u.starts_with(INICIO) { NewWindowResponse::Allow } else { NewWindowResponse::Deny }
        })
        .with_devtools(cfg!(debug_assertions))
        .with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_url(INICIO)
        .build(&ventana)
        .map_err(|e| format!("No se pudo crear la interfaz: {e}"))?;
    ventana.set_visible(true);

    let c2 = c.clone();
    std::thread::spawn(move || publicar_en_bucle(&c2));

    let avisar = bucle.create_proxy();
    let (mut pendiente, mut esperando) = (false, false);
    bucle.run(move |e, _, flujo| {
        *flujo = ControlFlow::Wait;
        match e {
            Event::UserEvent(Aviso::Titulo(t)) => {
                // La interfaz marca así los cambios sin guardar, calculados o no.
                pendiente = t.contains('•');
                ventana.set_title(&t);
            }
            Event::UserEvent(Aviso::Atendido) => esperando = false,
            Event::UserEvent(Aviso::Cerrar) => salir(&c, flujo),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if !pendiente {
                    salir(&c, flujo);
                } else if esperando {
                    // La interfaz no contestó al intento anterior: pregunta la ventana.
                    if puede_cerrar(&c, duena) {
                        salir(&c, flujo);
                    }
                } else {
                    esperando = true;
                    let avisar = avisar.clone();
                    let _ = vista.evaluate_script_with_callback("window.cerrarPrograma()", move |r| {
                        if r == "true" {
                            let _ = avisar.send_event(Aviso::Atendido);
                        }
                    });
                }
            }
            _ => {}
        }
    })
}

fn salir(c: &Compartido, flujo: &mut ControlFlow) {
    c.motor().detener();
    *flujo = ControlFlow::Exit;
}

fn puede_cerrar(c: &Compartido, duena: Option<Duena>) -> bool {
    let (modificado, archivo) = {
        let m = c.motor();
        (m.modificado(), m.nombre_archivo())
    };
    if !modificado {
        return true;
    }
    let mut d = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("Flujo 6")
        .set_description(format!("¿Guardar los cambios de {}?", archivo.unwrap_or_else(|| "este caso".into())))
        .set_buttons(MessageButtons::YesNoCancel);
    if let Some(v) = &duena {
        d = d.set_parent(v);
    }
    match d.show() {
        MessageDialogResult::Yes => match crate::servidor::guardar(c, false) {
            Ok(guardado) => guardado,
            Err(e) => {
                mostrar_error(&e);
                false
            }
        },
        MessageDialogResult::No => true,
        _ => false,
    }
}
