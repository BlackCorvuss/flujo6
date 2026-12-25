-- Decodificador NGVL (listas de variables de red en formato CODESYS sobre UDP) para Wireshark.
-- Generado por Flujo 6 a partir de la configuracion vigente: si cambias los identificadores
-- de lista o el puerto, vuelve a descargarlo.
--
-- Uso puntual:  wireshark -X lua_script:ngvl.lua flujo6.pcap
-- Permanente:   Ayuda > Acerca de > Carpetas > "Personal Lua Plugins", y copia alli este archivo.

local PUERTO = @PUERTO@
-- Por lista: nombre, primera variable de cada paquete y variables {nombre, tipo, descripcion}.
local LISTAS = {
@LISTAS@}

local ngvl = Proto("ngvl", "Network Global Variable List (formato CODESYS)")
local f = ngvl.fields
f.identidad = ProtoField.bytes("ngvl.identidad", "Identidad")
f.id = ProtoField.uint32("ngvl.id", "ID de protocolo")
f.lista = ProtoField.uint16("ngvl.lista", "Identificador de lista")
f.subindice = ProtoField.uint16("ngvl.subindice", "Numero de paquete")
f.variables = ProtoField.uint16("ngvl.variables", "Variables")
f.longitud = ProtoField.uint16("ngvl.longitud", "Longitud")
f.contador = ProtoField.uint16("ngvl.contador", "Contador")
f.flags = ProtoField.uint8("ngvl.flags", "Flags", base.HEX)
f.checksum = ProtoField.uint8("ngvl.checksum", "Checksum", base.HEX)
f.datos = ProtoField.bytes("ngvl.datos", "Datos sin interpretar")

local e_longitud = ProtoExpert.new("ngvl.error.longitud", "La longitud declarada no coincide con la recibida",
  expert.group.MALFORMED, expert.severity.ERROR)
local e_formato = ProtoExpert.new("ngvl.error.formato", "Los datos no coinciden con la definicion de la lista",
  expert.group.MALFORMED, expert.severity.WARN)
ngvl.experts = { e_longitud, e_formato }

local TIPOS = {
  UDINT = { 4, ProtoField.uint32 },
  REAL = { 4, ProtoField.float },
  BOOL = { 1, ProtoField.bool },
}
for _, l in pairs(LISTAS) do
  for _, v in ipairs(l.variables) do
    f[v[1]] = TIPOS[v[2]][2]("ngvl." .. v[1], v[1])
  end
end

local function es_ngvl(b)
  return b:len() >= 20 and b(0, 4):uint() == 0x002d5333
end

function ngvl.dissector(b, pinfo, arbol)
  if not es_ngvl(b) then return 0 end
  pinfo.cols.protocol = "NGVL"
  local id, sub, n = b(8, 2):le_uint(), b(10, 2):le_uint(), b(12, 2):le_uint()
  local lista = LISTAS[id]
  local nombre = lista and lista.nombre or "lista desconocida"
  local raiz = arbol:add(ngvl, b(), "NGVL, " .. nombre .. " (" .. id .. ")")
  local cab = raiz:add(ngvl, b(0, 20), "Cabecera")
  cab:add(f.identidad, b(0, 4))
  cab:add_le(f.id, b(4, 4))
  cab:add_le(f.lista, b(8, 2))
  cab:add_le(f.subindice, b(10, 2))
  cab:add_le(f.variables, b(12, 2))
  local campo_longitud = cab:add_le(f.longitud, b(14, 2))
  cab:add_le(f.contador, b(16, 2))
  cab:add(f.flags, b(18, 1))
  cab:add(f.checksum, b(19, 1))
  if b(14, 2):le_uint() ~= b:len() then
    campo_longitud:add_proto_expert_info(e_longitud)
  end
  pinfo.cols.info = nombre .. " id=" .. id .. " contador=" .. b(16, 2):le_uint() .. " variables=" .. n

  local pos, primera = 20, lista and lista.inicio[sub + 1]
  if primera then
    local datos = raiz:add(ngvl, b(20), "Variables")
    for i = primera, primera + n - 1 do
      local v = lista.variables[i]
      local tam = v and TIPOS[v[2]][1]
      if not v or pos + tam > b:len() then
        datos:add_proto_expert_info(e_formato)
        break
      end
      datos:add_le(f[v[1]], b(pos, tam)):append_text("  [" .. v[3] .. "]")
      pos = pos + tam
    end
  end
  if pos < b:len() then
    local resto = raiz:add(f.datos, b(pos))
    if lista then resto:add_proto_expert_info(e_formato) end
  end
  return b:len()
end

DissectorTable.get("udp.port"):add(PUERTO, ngvl)
-- Reconoce tambien NGVL en otros puertos por su identidad.
ngvl:register_heuristic("udp", function(b, pinfo, arbol)
  if not es_ngvl(b) then return false end
  ngvl.dissector(b, pinfo, arbol)
  return true
end)
