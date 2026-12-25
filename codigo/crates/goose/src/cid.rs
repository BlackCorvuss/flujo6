//! Archivo CID (SCL 2007 B) a partir del mismo plan que usan las tramas.
use crate::plan::{mac_texto, Mensaje, Plan};
use crate::ConfigGoose;
use modelo::Caso;
use std::fmt::Write;

/// IP de documentación (RFC 5737): el programa no tiene servidor MMS, pero SCL pide una dirección.
const IP_EJEMPLO: &str = "192.0.2.6";
const PUNTO_ACCESO: &str = "S1";

pub(crate) fn generar(cfg: &ConfigGoose, caso: &Caso, plan: &Plan) -> String {
    let ied = escapar(&cfg.ied);
    let ld = escapar(&cfg.ld);
    let nombre = escapar(&caso.nombre);
    let mensajes = &plan.mensajes;
    let n_mensajes = mensajes.len();
    let max_datos = mensajes.iter().map(|m| m.entradas.len()).max().unwrap_or(0);
    let gse: String = mensajes.iter().map(|m| gse(cfg, m)).collect();
    let datasets: String = mensajes.iter().map(|m| dataset(cfg, m)).collect();
    let bloques: String = mensajes.iter().map(|m| bloque(cfg, m)).collect();
    let mut medidas = String::new();
    let mut inst = 0;
    let mut mmxu = |tipo: &str, desc: String| {
        inst += 1;
        let _ = writeln!(
            medidas,
            r#"          <LN prefix="" lnClass="MMXU" inst="{inst}" lnType="{tipo}" desc="{desc}"/>"#
        );
    };
    for b in &caso.buses {
        mmxu("MMXU_BUS", format!("Bus {}", b.id));
    }
    for r in &caso.ramas {
        for extremo in [r.desde, r.hasta] {
            mmxu("MMXU_RAMA", format!("Rama {}-{}, extremo {extremo}", r.desde, r.hasta));
        }
    }
    if let Some(h) = &caso.hvdc {
        // Mismas medidas que un extremo de rama: TotW y TotVAr.
        for extremo in [h.desde, h.hasta] {
            mmxu("MMXU_RAMA", format!("HVDC {}-{}, extremo {extremo}", h.desde, h.hasta));
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<SCL xmlns="http://www.iec.ch/61850/2003/SCL" version="2007" revision="B">
  <Header id="{ied}" version="1" revision="0" toolID="flujo6" nameStructure="IEDName"/>
  <Communication>
    <SubNetwork name="RedLab" type="8-MMS">
      <ConnectedAP iedName="{ied}" apName="{PUNTO_ACCESO}">
        <Address>
          <P type="IP">{IP_EJEMPLO}</P>
          <P type="IP-SUBNET">255.255.255.0</P>
          <P type="IP-GATEWAY">192.0.2.1</P>
        </Address>
{gse}      </ConnectedAP>
    </SubNetwork>
  </Communication>
  <IED name="{ied}" type="flujo6" manufacturer="Laboratorio" configVersion="1" desc="{nombre}">
    <Services nameLength="64">
      <ConfDataSet max="{n_mensajes}" maxAttributes="{max_datos}" modify="false"/>
      <GOOSE max="{n_mensajes}"/>
    </Services>
    <AccessPoint name="{PUNTO_ACCESO}">
      <Server>
        <Authentication none="true"/>
        <LDevice inst="{ld}">
          <LN0 lnClass="LLN0" inst="" lnType="LLN0_LAB">
{datasets}{bloques}          </LN0>
          <LN prefix="" lnClass="LPHD" inst="1" lnType="LPHD_LAB"/>
{medidas}        </LDevice>
      </Server>
    </AccessPoint>
  </IED>
{PLANTILLAS}</SCL>
"#
    )
}

fn gse(cfg: &ConfigGoose, m: &Mensaje) -> String {
    // Sin etiqueta 802.1Q equivale a VID 0.
    let vid = if cfg.usar_vlan { cfg.vlan_id } else { 0 };
    format!(
        r#"        <GSE ldInst="{ld}" cbName="{cb}">
          <Address>
            <P type="MAC-Address">{mac}</P>
            <P type="APPID">{appid:04X}</P>
            <P type="VLAN-ID">{vid:03X}</P>
            <P type="VLAN-PRIORITY">{prioridad}</P>
          </Address>
          <MinTime unit="s" multiplier="m">{min}</MinTime>
          <MaxTime unit="s" multiplier="m">{max}</MaxTime>
        </GSE>
"#,
        ld = escapar(&cfg.ld),
        cb = m.bloque,
        mac = mac_texto(&m.enlace.destino),
        appid = m.enlace.appid,
        prioridad = cfg.vlan_prioridad,
        min = cfg.t_min_ms,
        max = cfg.t_max_ms,
    )
}

fn dataset(cfg: &ConfigGoose, m: &Mensaje) -> String {
    let ld = escapar(&cfg.ld);
    let mut s = format!("            <DataSet name=\"{}\">\n", m.dataset);
    for e in &m.entradas {
        let _ = writeln!(
            s,
            r#"              <FCDA ldInst="{ld}" prefix="" lnClass="MMXU" lnInst="{}" doName="{}" daName="{}" fc="MX"/>"#,
            e.ln, e.objeto, e.atributo
        );
    }
    s.push_str("            </DataSet>\n");
    s
}

fn bloque(cfg: &ConfigGoose, m: &Mensaje) -> String {
    format!(
        "            <GSEControl name=\"{}\" type=\"GOOSE\" appID=\"{}\" datSet=\"{}\" confRev=\"{}\"/>\n",
        m.bloque,
        escapar(&m.go_id),
        m.dataset,
        cfg.conf_rev
    )
}

/// Escapa para texto o atributo; los caracteres que XML 1.0 no admite pasan a U+FFFD.
pub(crate) fn escapar(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => r.push_str("&amp;"),
            '<' => r.push_str("&lt;"),
            '>' => r.push_str("&gt;"),
            '"' => r.push_str("&quot;"),
            '\'' => r.push_str("&apos;"),
            '\t' | '\n' | '\r' => r.push(' '),
            '\0'..='\x1F' | '\u{FFFE}' | '\u{FFFF}' => r.push('\u{FFFD}'),
            _ => r.push(c),
        }
    }
    r
}

const PLANTILLAS: &str = r#"  <DataTypeTemplates>
    <LNodeType id="LLN0_LAB" lnClass="LLN0">
      <DO name="Mod" type="ENC_Mod"/>
      <DO name="Beh" type="ENS_Beh"/>
      <DO name="Health" type="ENS_Health"/>
      <DO name="NamPlt" type="LPL_LLN0"/>
    </LNodeType>
    <LNodeType id="LPHD_LAB" lnClass="LPHD">
      <DO name="PhyNam" type="DPL_PhyNam"/>
      <DO name="PhyHealth" type="ENS_Health"/>
      <DO name="Proxy" type="SPS_Proxy"/>
    </LNodeType>
    <LNodeType id="MMXU_BUS" lnClass="MMXU">
      <DO name="Mod" type="ENC_Mod"/>
      <DO name="Beh" type="ENS_Beh"/>
      <DO name="Health" type="ENS_Health"/>
      <DO name="NamPlt" type="LPL_LN"/>
      <DO name="TotW" type="MV_MW"/>
      <DO name="TotVAr" type="MV_MVAr"/>
      <DO name="PhV" type="WYE_kV"/>
    </LNodeType>
    <LNodeType id="MMXU_RAMA" lnClass="MMXU">
      <DO name="Mod" type="ENC_Mod"/>
      <DO name="Beh" type="ENS_Beh"/>
      <DO name="Health" type="ENS_Health"/>
      <DO name="NamPlt" type="LPL_LN"/>
      <DO name="TotW" type="MV_MW"/>
      <DO name="TotVAr" type="MV_MVAr"/>
    </LNodeType>
    <DOType id="ENC_Mod" cdc="ENC">
      <DA name="stVal" bType="Enum" type="BehaviourModeKind" fc="ST" dchg="true"/>
      <DA name="q" bType="Quality" fc="ST" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="ST"/>
      <DA name="ctlModel" bType="Enum" type="CtlModelKind" fc="CF" dchg="true">
        <Val>status-only</Val>
      </DA>
    </DOType>
    <DOType id="ENS_Beh" cdc="ENS">
      <DA name="stVal" bType="Enum" type="BehaviourModeKind" fc="ST" dchg="true"/>
      <DA name="q" bType="Quality" fc="ST" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="ST"/>
    </DOType>
    <DOType id="ENS_Health" cdc="ENS">
      <DA name="stVal" bType="Enum" type="HealthKind" fc="ST" dchg="true"/>
      <DA name="q" bType="Quality" fc="ST" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="ST"/>
    </DOType>
    <DOType id="SPS_Proxy" cdc="SPS">
      <DA name="stVal" bType="BOOLEAN" fc="ST" dchg="true"/>
      <DA name="q" bType="Quality" fc="ST" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="ST"/>
    </DOType>
    <DOType id="DPL_PhyNam" cdc="DPL">
      <DA name="vendor" bType="VisString255" fc="DC">
        <Val>Laboratorio</Val>
      </DA>
    </DOType>
    <DOType id="LPL_LLN0" cdc="LPL">
      <DA name="vendor" bType="VisString255" fc="DC">
        <Val>Laboratorio</Val>
      </DA>
      <DA name="swRev" bType="VisString255" fc="DC"/>
      <DA name="configRev" bType="VisString255" fc="DC"/>
      <DA name="ldNs" bType="VisString255" fc="EX">
        <Val>IEC 61850-7-4:2007B</Val>
      </DA>
    </DOType>
    <DOType id="LPL_LN" cdc="LPL">
      <DA name="vendor" bType="VisString255" fc="DC">
        <Val>Laboratorio</Val>
      </DA>
      <DA name="swRev" bType="VisString255" fc="DC"/>
    </DOType>
    <DOType id="WYE_kV" cdc="WYE">
      <SDO name="phsA" type="CMV_kV"/>
    </DOType>
    <DOType id="CMV_kV" cdc="CMV">
      <DA name="cVal" bType="Struct" type="Vector" fc="MX" dchg="true"/>
      <DA name="q" bType="Quality" fc="MX" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="MX"/>
      <DA name="units" bType="Struct" type="Unit_kV" fc="CF" dchg="true"/>
    </DOType>
    <DOType id="MV_MW" cdc="MV">
      <DA name="mag" bType="Struct" type="AnalogueValue" fc="MX" dchg="true"/>
      <DA name="q" bType="Quality" fc="MX" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="MX"/>
      <DA name="units" bType="Struct" type="Unit_MW" fc="CF" dchg="true"/>
    </DOType>
    <DOType id="MV_MVAr" cdc="MV">
      <DA name="mag" bType="Struct" type="AnalogueValue" fc="MX" dchg="true"/>
      <DA name="q" bType="Quality" fc="MX" qchg="true"/>
      <DA name="t" bType="Timestamp" fc="MX"/>
      <DA name="units" bType="Struct" type="Unit_MVAr" fc="CF" dchg="true"/>
    </DOType>
    <DAType id="Vector">
      <BDA name="mag" bType="Struct" type="AnalogueValue"/>
      <BDA name="ang" bType="Struct" type="AnalogueValue"/>
    </DAType>
    <DAType id="AnalogueValue">
      <BDA name="f" bType="FLOAT32"/>
    </DAType>
    <DAType id="Unit_kV">
      <BDA name="SIUnit" bType="Enum" type="SIUnitKind">
        <Val>V</Val>
      </BDA>
      <BDA name="multiplier" bType="Enum" type="MultiplierKind">
        <Val>k</Val>
      </BDA>
    </DAType>
    <DAType id="Unit_MW">
      <BDA name="SIUnit" bType="Enum" type="SIUnitKind">
        <Val>W</Val>
      </BDA>
      <BDA name="multiplier" bType="Enum" type="MultiplierKind">
        <Val>M</Val>
      </BDA>
    </DAType>
    <DAType id="Unit_MVAr">
      <BDA name="SIUnit" bType="Enum" type="SIUnitKind">
        <Val>VAr</Val>
      </BDA>
      <BDA name="multiplier" bType="Enum" type="MultiplierKind">
        <Val>M</Val>
      </BDA>
    </DAType>
    <EnumType id="BehaviourModeKind">
      <EnumVal ord="1">on</EnumVal>
      <EnumVal ord="2">blocked</EnumVal>
      <EnumVal ord="3">test</EnumVal>
      <EnumVal ord="4">test/blocked</EnumVal>
      <EnumVal ord="5">off</EnumVal>
    </EnumType>
    <EnumType id="HealthKind">
      <EnumVal ord="1">Ok</EnumVal>
      <EnumVal ord="2">Warning</EnumVal>
      <EnumVal ord="3">Alarm</EnumVal>
    </EnumType>
    <EnumType id="CtlModelKind">
      <EnumVal ord="0">status-only</EnumVal>
      <EnumVal ord="1">direct-with-normal-security</EnumVal>
      <EnumVal ord="2">sbo-with-normal-security</EnumVal>
      <EnumVal ord="3">direct-with-enhanced-security</EnumVal>
      <EnumVal ord="4">sbo-with-enhanced-security</EnumVal>
    </EnumType>
    <EnumType id="SIUnitKind">
      <EnumVal ord="29">V</EnumVal>
      <EnumVal ord="38">W</EnumVal>
      <EnumVal ord="63">VAr</EnumVal>
    </EnumType>
    <EnumType id="MultiplierKind">
      <EnumVal ord="3">k</EnumVal>
      <EnumVal ord="6">M</EnumVal>
    </EnumType>
  </DataTypeTemplates>
"#;
