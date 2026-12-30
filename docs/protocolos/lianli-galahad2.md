# Lian Li Galahad II Trinity (USB 0416:7373)

Fuentes, todas con este VID:PID exacto:
- **OpenRGB** (commit 04aeccb, 2026-12-27), https://gitlab.com/CalcProgrammer1/OpenRGB:
  `Controllers/LianLiController/LianLiControllerDetect.cpp` (`GAII_USB_PID 0x7373`, interfaz 2) y
  `LianLiGAIITrinityController/LianLiGAIITrinityController.{h,cpp}` (luz de la bomba, modos, brillo y velocidad).
- **lian-li-linux** (commit 9c3a89f, 2026-12-26), https://github.com/sgtaziz/lian-li-linux:
  `crates/lianli-devices/src/galahad2_trinity.rs` (luz de los ventiladores, rpm).
- **FanControl.LianLi** (commit 58b0bef, 2026-12-26), https://github.com/lewisgibson/FanControl.LianLi:
  `docs/protocol.md`, `Protocol/Galahad2Protocol.cs`, `Protocol/Galahad2LightingEncoder.cs`. Sacado de L-Connect 3;
  dice que rpm y velocidad se confirmaron en un 0x7373 real (issue 30) y que las luces esperan confirmación.

Las tres coinciden en la luz de la bomba. La de los ventiladores y las rpm salen de las dos últimas, que coinciden entre sí.
OpenRGB solo rellena dos de los cuatro colores; Hub PC rellena los cuatro con el mismo.

## Interfaz
Página `0xFF1B`, uso `0x0091`: en este PC es la **interfaz 2**. La interfaz 1 (`0xFF1C`/`0x0092`) no se toca.

## Paquete (informe de salida, 64 bytes, resto a cero)
`01 cmd 00 00 00 len datos…`

| cmd | Uso | Hub PC |
|---|---|---|
| `81` | preguntar rpm (sin datos) | sí |
| `83` | luz de la bomba (19 bytes) | sí |
| `85` | luz de los ventiladores (20 bytes) | sí |
| `86` | versión del firmware | no |
| `8A`, `8B` | velocidad de bomba y ventiladores (`sincronizar porcentaje`, 2 bytes) | modos fijos, Automático y curva |

### Velocidad (`8A`, `8B`)
Según FanControl.LianLi, el aparato recuerda la velocidad incluso tras quitarle la corriente y **no tiene protección térmica
propia**. La temperatura del procesador la da `nexo-cpu`; con ella funcionan el Automático (cambia entre los modos fijos) y
el Personalizado (curva del usuario, `cooling.rs`). Se cambia lo menos posible: pasos de 5 %, subidas cada 3 s como mucho y
bajadas tras 30 s tranquilos. Sin temperatura, 75 % y 55 % como mínimo; a 90 °C, todo al 100 %. Con la ventana cerrada lo
lleva `nexo-agent`.

| Modo | Bomba | Ventiladores |
|---|---|---|
| Silencioso | 60 % | 40 % |
| Normal | 75 % | 55 % |
| Máximo | 100 % | 100 % |

- Mínimos en el código: 60 % y 40 % (FanControl.LianLi usa 50 % para la bomba, unas 2600 rpm).
- `sincronizar` siempre 0. Con 1 la bomba seguiría al conector CPU_FAN de la placa; en los ventiladores no hace nada.
- Si tras elegir un modo la bomba pasa 8 s por debajo de 1200 rpm, se manda «Máximo».
- **Sin probar todavía en este PC.**


### Luz de la bomba (`83`)
`ámbito modo brillo velocidad [R G B]×4 dirección apagado fuente`
- ámbito: 0 anillo interior, 1 exterior, **2 los dos**.
- fuente: **0 el propio aparato**, 1 la placa base.

### Luz de los ventiladores (`85`)
`modo brillo velocidad [R G B]×4 dirección apagado fuente copiar_bomba número_de_LED`
- copiar_bomba 0; número de LED 24 (valor por defecto de L-Connect).

### Valores
| Hub PC | modo | brillo |
|---|---|---|
| Fijo | 3 Static | 0–4 |
| Respiración | 4 Breathing | 0–4 |
| Ciclo de color | 2 Rainbow Morph | 0–4 |
| Apagado | 3 con negro | 0 |

El brillo del aparato solo tiene pasos de 25 %; se redondea hacia arriba (1–25 % → 1). Velocidad 2 (media).


### rpm (`81`)
Respuesta `01 81 .. .. .. len` y luego ventiladores (2 bytes, big-endian) y bomba (2 bytes, big-endian).
Se descartan las respuestas atrasadas y las de otras órdenes. Sin respuesta en 200 ms: sin dato.

**No hay temperatura del líquido**: lian-li-linux y lian-li-windows (CihanStudio, commit b0bb899) dicen que este modelo no lleva sensor
(sí los Galahad II con pantalla, 7391/7395).

## Memoria
Ninguna fuente conoce una orden de guardar luces y OpenRGB lo marca como aparato sin guardado. Que las luces
sobrevivan o no a un corte de corriente está **sin comprobar**.

## L-Connect
Bloquea si está abierto `L-Connect 3.exe` **o** su servicio `L-Connect-Service.exe`, que sigue mandando órdenes con la
ventana cerrada. Mientras tanto Hub PC no envía nada, tampoco la pregunta de rpm.

## Sin comprobar en este PC
Todo lo que implica escribir: colores, efectos, los 24 LED de los ventiladores y la lectura de rpm.
