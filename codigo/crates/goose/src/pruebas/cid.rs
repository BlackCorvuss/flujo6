use super::*;

/// Árbol XML mínimo: falla si las etiquetas no casan o hay atributos repetidos.
#[derive(Debug, Default)]
struct Nodo {
    nombre: String,
    atributos: Vec<(String, String)>,
    texto: String,
    hijos: Vec<Nodo>,
}

fn sin_escapar(s: &str) -> String {
    assert!(!s.contains('<'), "carácter sin escapar");
    let r = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'")]
        .iter()
        .fold(s.to_string(), |a, (de, por)| a.replace(de, por));
    assert_eq!(s.matches('&').count(), s.matches(';').count());
    r.replace("&amp;", "&")
}

fn analizar(xml: &str) -> Nodo {
    let mut resto = xml.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>").unwrap();
    let mut pila = vec![Nodo::default()];
    while let Some(i) = resto.find('<') {
        pila.last_mut().unwrap().texto += sin_escapar(&resto[..i]).trim();
        // Los valores escapan '>' así que el primero cierra la etiqueta.
        let f = i + resto[i..].find('>').unwrap();
        let etiqueta = &resto[i + 1..f];
        resto = &resto[f + 1..];
        if let Some(nombre) = etiqueta.strip_prefix('/') {
            let n = pila.pop().unwrap();
            assert_eq!(n.nombre, nombre);
            pila.last_mut().unwrap().hijos.push(n);
            continue;
        }
        let vacia = etiqueta.ends_with('/');
        let cuerpo = etiqueta.trim_end_matches('/');
        let (nombre, mut attrs) = cuerpo.split_once(' ').unwrap_or((cuerpo, ""));
        let mut n = Nodo { nombre: nombre.into(), ..Default::default() };
        while !attrs.trim().is_empty() {
            let (clave, r) = attrs.trim_start().split_once("=\"").unwrap();
            let (valor, r) = r.split_once('"').unwrap();
            assert!(n.atributos.iter().all(|(c, _)| c != clave), "atributo repetido");
            n.atributos.push((clave.into(), sin_escapar(valor)));
            attrs = r;
        }
        if vacia {
            pila.last_mut().unwrap().hijos.push(n);
        } else {
            pila.push(n);
        }
    }
    assert!(resto.trim().is_empty());
    assert_eq!(pila.len(), 1, "etiquetas sin cerrar");
    let mut raiz = pila.pop().unwrap();
    assert_eq!(raiz.hijos.len(), 1);
    raiz.hijos.pop().unwrap()
}

impl Nodo {
    fn a(&self, clave: &str) -> &str {
        let par = self.atributos.iter().find(|(c, _)| c == clave);
        &par.unwrap_or_else(|| panic!("{} sin {clave}", self.nombre)).1
    }
    fn todos<'a>(&'a self, nombre: &str, salida: &mut Vec<&'a Nodo>) {
        for h in &self.hijos {
            if h.nombre == nombre {
                salida.push(h);
            }
            h.todos(nombre, salida);
        }
    }
    fn lista(&self, nombre: &str) -> Vec<&Nodo> {
        let mut v = vec![];
        self.todos(nombre, &mut v);
        v
    }
    /// Único descendiente con ese nombre y ese valor de atributo.
    fn uno(&self, nombre: &str, clave: &str, valor: &str) -> &Nodo {
        let v: Vec<_> = self.lista(nombre).into_iter().filter(|n| n.a(clave) == valor).collect();
        assert_eq!(v.len(), 1, "{nombre} {clave}={valor}");
        v[0]
    }
    fn p(&self, tipo: &str) -> &str {
        &self.uno("P", "type", tipo).texto
    }
}

/// Sigue doName y daName por las plantillas y devuelve el bType final.
fn tipo_de(scl: &Nodo, fcda: &Nodo) -> String {
    let ln = scl
        .lista("LN")
        .into_iter()
        .find(|n| n.a("lnClass") == fcda.a("lnClass") && n.a("inst") == fcda.a("lnInst"))
        .expect("FCDA sin LN");
    let mut dos = fcda.a("doName").split('.');
    let mut tipo = scl
        .uno("LNodeType", "id", ln.a("lnType"))
        .uno("DO", "name", dos.next().unwrap())
        .a("type");
    for sdo in dos {
        tipo = scl.uno("DOType", "id", tipo).uno("SDO", "name", sdo).a("type");
    }
    let mut das = fcda.a("daName").split('.');
    let mut da = scl.uno("DOType", "id", tipo).uno("DA", "name", das.next().unwrap());
    assert_eq!(da.a("fc"), fcda.a("fc"));
    for bda in das {
        da = scl.uno("DAType", "id", da.a("type")).uno("BDA", "name", bda);
    }
    da.a("bType").into()
}

#[test]
fn cid_coherente_con_las_tramas() {
    comprobar_coherencia(&caso(), &solucion(), 2);
}

#[test]
fn cid_coherente_con_las_tramas_y_hvdc() {
    comprobar_coherencia(&caso_hvdc(), &solucion_hvdc(), 3);
}

fn comprobar_coherencia(caso: &Caso, solucion: &Solucion, n_mensajes: usize) {
    let cfg = ConfigGoose {
        appid_ramas: 0xBABA,
        appid_hvdc: 0x3ABC,
        vlan_id: 0x0AB,
        conf_rev: 300,
        mac_buses: "01:0c:cd:01:00:0a".into(),
        ..Default::default()
    };
    let xml = generar_cid(&cfg, caso).unwrap();
    let scl = analizar(&xml);
    let mut p = Publicador::nuevo(cfg, caso).unwrap();
    let tramas = p.nueva_solucion(solucion, Instant::now(), SystemTime::now()).unwrap();
    let ied = scl.uno("IED", "name", "FLUJO6");
    assert_eq!(ied.a("desc"), caso.nombre);
    let ld = scl.lista("LDevice")[0].a("inst");
    let dominio = format!("{}{ld}/LLN0$", ied.a("name"));

    let bloques = scl.lista("GSEControl");
    assert_eq!((bloques.len(), tramas.len()), (n_mensajes, n_mensajes));
    assert_eq!((scl.lista("GSE").len(), scl.lista("DataSet").len()), (n_mensajes, n_mensajes));
    for servicio in ["ConfDataSet", "GOOSE"] {
        assert_eq!(scl.lista(servicio)[0].a("max"), n_mensajes.to_string());
    }
    for (g, trama) in bloques.iter().zip(&tramas) {
        let d = decodificar(trama);
        let gse = scl.uno("GSE", "cbName", g.a("name"));
        assert_eq!(gse.a("ldInst"), ld);
        let mac = d.destino.map(|b| format!("{b:02X}")).join("-");
        assert_eq!(gse.p("MAC-Address"), mac);
        assert_eq!(gse.p("APPID"), format!("{:04X}", d.appid));
        assert_eq!(gse.p("VLAN-ID"), format!("{:03X}", d.tci.unwrap() & 0xFFF));
        assert_eq!(gse.p("VLAN-PRIORITY"), (d.tci.unwrap() >> 13).to_string());
        assert_eq!(gse.lista("MinTime")[0].texto, "20");
        assert_eq!(gse.lista("MaxTime")[0].texto, "1000");
        assert_eq!(d.gocb_ref, format!("{dominio}GO${}", g.a("name")));
        assert_eq!(d.dat_set, format!("{dominio}{}", g.a("datSet")));
        assert_eq!(d.go_id, g.a("appID"));
        assert_eq!(d.conf_rev.to_string(), g.a("confRev"));
        let fcda = scl.uno("DataSet", "name", g.a("datSet")).lista("FCDA");
        assert_eq!(fcda.len(), d.valores.len());
        for f in &fcda {
            assert_eq!(tipo_de(&scl, f), "FLOAT32");
        }
    }

    // Orden e instancias de docs/contratos.md.
    let orden = |ds: &str| -> Vec<String> {
        let fcda = scl.uno("DataSet", "name", ds).lista("FCDA");
        fcda.iter().map(|f| format!("{} {} {}", f.a("lnInst"), f.a("doName"), f.a("daName"))).collect()
    };
    let buses: Vec<String> = (1..=6)
        .flat_map(|i| {
            ["PhV.phsA cVal.mag.f", "PhV.phsA cVal.ang.f", "TotW mag.f", "TotVAr mag.f"]
                .map(|d| format!("{i} {d}"))
        })
        .collect();
    assert_eq!(orden("dsBuses"), buses);
    let ramas: Vec<String> = (0..11)
        .flat_map(|k| [7 + 2 * k, 8 + 2 * k])
        .flat_map(|i| ["TotW mag.f", "TotVAr mag.f"].map(|d| format!("{i} {d}")))
        .collect();
    assert_eq!(orden("dsRamas"), ramas);
    assert_eq!(scl.uno("LN", "inst", "28").a("desc"), "Rama 5-6, extremo 6");
    let mmxu = scl.lista("LN").iter().filter(|n| n.a("lnClass") == "MMXU").count();
    if caso.hvdc.is_some() {
        assert_eq!(orden("dsHvdc"), ["29 TotW mag.f", "29 TotVAr mag.f", "30 TotW mag.f", "30 TotVAr mag.f"]);
        assert_eq!(scl.uno("LN", "inst", "29").a("desc"), "HVDC 1-6, extremo 1");
        assert_eq!(scl.uno("LN", "inst", "30").a("desc"), "HVDC 1-6, extremo 6");
        assert_eq!(mmxu, 30);
    } else {
        assert_eq!(mmxu, 28);
        assert!(!xml.to_lowercase().contains("hvdc"));
    }

    // Para comprobarlo con un analizador XML externo.
    if let Some(ruta) = std::env::var_os("FLUJO6_CID_PRUEBA").filter(|_| caso.hvdc.is_some()) {
        std::fs::write(ruta, &xml).unwrap();
    }
}

#[test]
fn plantillas_completas() {
    for c in [caso(), caso_hvdc()] {
        comprobar_plantillas(&c);
    }
}

fn comprobar_plantillas(caso: &Caso) {
    let scl = analizar(&generar_cid(&ConfigGoose::default(), caso).unwrap());
    let mut usados = vec![];
    let mut referir = |origen: &str, destino: &str, clave: &str| {
        for n in scl.lista(origen) {
            if n.atributos.iter().any(|(c, _)| c == clave) {
                let id = n.a(clave);
                let destino = if destino.is_empty() {
                    if n.a("bType") == "Enum" { "EnumType" } else { "DAType" }
                } else {
                    destino
                };
                let tipo = scl.uno(destino, "id", id);
                for v in n.lista("Val") {
                    if destino == "EnumType" {
                        assert!(tipo.lista("EnumVal").iter().any(|e| e.texto == v.texto));
                    }
                }
                usados.push(id.to_string());
            }
        }
    };
    referir("LN0", "LNodeType", "lnType");
    referir("LN", "LNodeType", "lnType");
    referir("DO", "DOType", "type");
    referir("SDO", "DOType", "type");
    referir("DA", "", "type");
    referir("BDA", "", "type");
    for t in ["LNodeType", "DOType", "DAType", "EnumType"] {
        for n in scl.lista(t) {
            assert!(usados.iter().any(|u| u == n.a("id")), "{} sin usar", n.a("id"));
        }
    }
}

#[test]
fn escapado_xml() {
    assert_eq!(crate::cid::escapar("a<b>&\"'\n\u{1}ñ"), "a&lt;b&gt;&amp;&quot;&apos; \u{FFFD}ñ");
}
