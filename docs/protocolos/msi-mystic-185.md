# MSI Mystic Light 185 (placa MPG B550 GAMING PLUS, USB 1462:7C56)

Fuente: OpenRGB `Controllers/MSIMotherboardController/` (commit 04aeccb, 2026-12-27):
`MSIMotherboardCommon.h` (estructuras y enums) y `MSIMotherboard185Controller/MSIMotherboard185Controller.cpp`
(`board_configs`: `{ 0x7C56, 6, 0, 0, 1, &zones_set2, DIRECT_MODE_PER_LED, 6 }`; `zones_set2` = J_RGB_1, J_RAINBOW_1, J_RAINBOW_2, ON_BOARD_LED_0).
https://gitlab.com/CalcProgrammer1/OpenRGB/-/tree/master/Controllers/MSIMotherboardController

## Informe
Característica (feature report) id `0x52`, **185 bytes** (id incluido). Byte 184 = `save_data` (0 = no guardar en flash; Hub PC siempre 0).

## Zonas (desplazamiento dentro del informe)
| Zona | Offset | Tamaño |
|---|---|---|
| J_RGB_1 | 1 | 10 (ZoneData) |
| J_RAINBOW_1 | 31 | 11 (RainbowZoneData: ZoneData + cycle_or_led_num) |
| J_RAINBOW_2 | 42 | 11 |
| ON_BOARD_LED_0 | 74 | 10 |

ZoneData: `+0 effect, +1 R, +2 G, +3 B, +4 speedAndBrightnessFlags, +5 R2, +6 G2, +7 B2, +8 colorFlags, +9 padding`.

## Valores
- effect: DISABLE 0, STATIC 1, BREATHING 2, MSI_RAINBOW 9 (Hub PC usa 9 para "ColorCycle").
- speedAndBrightnessFlags: bits 0–1 velocidad (LOW 0, MEDIUM 1, HIGH 2), bits 2–6 brillo 0–10 (`nivel << 2`), bit 7 = sync JRGB (solo en ON_BOARD_LED_0).
- colorFlags: bit 7 `USE_CUSTOM_COLOR` (1 = color fijo, 0 = arcoíris); en ON_BOARD_LED_0 bits 4–5 = sync JPIPE1/2.
- padding: 0.
- Regla de OpenRGB `SetMode`: si effect > 5 (LIGHTNING), en ON_BOARD_LED_0 activar bit 7 de speedAndBrightness y bits 4–5 de colorFlags; si no, borrarlos.

## Escritura (como hace la app de Windows y OpenRGB `Update`)
1. Leer el estado actual (`get_feature 0x52, 185`).
2. Enviar ese estado tal cual (save_data = 0).
3. Enviar el estado nuevo (save_data = 0).
Hub PC solo cambia los bytes de las 4 zonas de la tabla; el resto se reenvía igual que se leyó.

## LED a LED (informe 0x53): no en esta placa

- Leído el 29/12/2026: APROM `01 5A 02` = versión 0.2; LDROM `01 5A 14` = 1.4.
- OpenRGB exige 0.6 para 7C56 (commit 2b24d0a) y con menos descarta la placa entera. No se ha enviado nunca 0x53 aquí.
- Descartado por el usuario el 29/12/2026: no hacer LED a LED ni actualizar el firmware del chip.
- `Save to Device` dejó sin luces una 7C56 (OpenRGB #3536): el byte 184 va siempre a 0.
- Pendiente: en JRAINBOW2 los 2 bits bajos de cada color se cuelan en el canal vecino (OpenRGB !3914, #3442); se arregla con `& 0xFC`.

## Segundo color en JRAINBOW1 (probado con el usuario el 30/12/2026)

Barra de 26 LED, color amarillo y segundo color rojo. Los modos 23 (color wave), 36 (stack), 7 (meteor) y 27 (visor) no usan
el segundo color: siempre van sobre negro. El 24 (marquee) enciende la barra entera de golpe. 23, 36 y 7 avanzan de atrás
adelante y no hay forma conocida de darles la vuelta. Pintar un color sobre otro exige LED a LED (0x53), descartado.
