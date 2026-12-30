# Ozone Battle Royale (USB 0C45:8006, chip SONiX)

OpenRGB (commit 04aeccb) **no** incluye el PID 8006: sus teclados EVision/SONiX usan otra interfaz (página `0xFF1C`) y
otro protocolo. No sirve para este.

Fuentes:
- **ozone-desktop** (commit 3d397fc, 2026-12-10), https://github.com/Deci8BelioS/ozone-desktop: este mismo modelo.
  `crates/ozone-protocol/src/lighting.rs`, `crates/ozone-keyboard/src/{keyboard,transport}.rs` y
  `READBACK_RESEARCH.md` (capturas USB del programa oficial). Proyecto de diciembre de 2026, sin apenas usuarios y
  hecho con ayuda de IA; por eso se ha contrastado con los siguientes.
- **revenant-rgb** (commit ef0b263, 2026-11-16), https://github.com/lachyn/revenant-rgb: `README.md` (Protocol),
  `revenant.py`, `research/capture_static_b4.txt`. Teclado CZC Revenant, mismo VID:PID y protocolo, probado en uno real.
  Su captura se usa como prueba en `ozone.rs`.
- **svive_triton_control** (commit 996bda2, 2023-01-09), https://github.com/jpn/svive_triton_control: mismas órdenes,
  misma tabla y las dos sumas de comprobación.
- **hexblade** (commit 148533b, 2026-11-18), https://github.com/Matys134/hexblade: `docs/PROTOCOL.md`.

Comprobado en este PC sin tocar el teclado: el `SonixHidDll.dll` del programa oficial instalado tiene el mismo SHA-256
(`c7e129af…ef87`) que el analizado por ozone-desktop. El teclado de aquí es revisión USB `0101`; el de sus capturas, `0102`.

**El PID 8006 lo comparten teclados de varias marcas, y no todos hablan igual** (el Attack Shark X85 usa otra tabla).
Por eso, antes de mandar la tabla, se comprueba la respuesta al bloque de sesión.

## Interfaz
**Interfaz 0**, página `0x0001`, uso `0x0006`. Informe de característica de 64 bytes sin identificador: hidapi pide un
`00` delante (65 bytes). La interfaz 1 tiene otra colección `0001:0006` que no vale. No se leen pulsaciones.

## Secuencia de cada cambio
Órdenes: `04 op 00 00 00 00 00 00 n`, resto a cero. Tras cada una se lee el informe hasta ver `04 op 00 01`
(50 intentos cada 10 ms).

1. `04 AB`; 64 bytes libres (sesión).
2. `04 02`: los bytes 4–7 (little-endian) deben ser
   `((d12+d3) , (d63×8) , (d6−d13) , (d36 & A5)) XOR 54711688`. Si no, se para aquí.
3. `04 13` con n = 18; 18 páginas de 64 bytes, con 5 ms entre ellas.
4. `04 02`: los bytes 4–7 deben ser la suma de los 1152 bytes. Si no, error.
5. `04 F0` (final, sin confirmación), como hace el programa oficial.

No se usan `04 11` (teclas), `04 15` (macros) ni `04 17` (modo juego).

## Tabla de luces (1152 bytes)
| Desde | Contenido |
|---|---|
| `0x000` | 20 registros de 16 bytes: efectos `01`–`13` y `80` (teclas a medida) |
| `0x140` | ceros |
| `0x200` | 144 teclas × `80 R G B` |
| `0x440` | registro del efecto activo, repetido |
| `0x450` | ceros |

Registro: `efecto R G B 00 00 00 00 arcoíris brillo(0–16) velocidad(0–16) dirección 00 00 AA 55`.

| Hub PC | efecto |
|---|---|
| Fijo | `01`, brillo 1–16 |
| Respiración | `07` con el color elegido |
| Ciclo de color | `08` Spectrum |
| Apagado | `01` en negro y brillo 0 (como `revenant off`) |

Los demás registros llevan los valores de fábrica. El teclado no deja leer su configuración, así que cada cambio
**borra los colores por tecla y los ajustes de otros efectos** que hubiera en el teclado. Los perfiles del programa
oficial siguen en su propia base de datos.

## Memoria: posible desgaste
**Puede que cada cambio se guarde en la flash del teclado, y no se conoce un camino que lo evite.** Las fuentes se contradicen:
- revenant-rgb: comprobado que todo queda guardado, incluso sin el `04 F0` final.
- hexblade (otro teclado): las luces solo están en RAM.
- ozone-desktop: sin resolver para el Ozone.

Se trata como si guardara. El primer cambio se manda en el acto; los que lleguen en los 5 s siguientes se juntan y solo
se manda el último, cuando pasan 0,8 s sin cambios (desde `sensors`, que la app llama cada segundo). Arrastrar un color
son dos escrituras en vez de decenas. No hacer animaciones desde el PC. hexblade avisa además de que su teclado se
queda a oscuras 4–5 s tras cada escritura.

## Programa oficial
Bloquea si está abierto `Ozone_BattleRoyale.exe` (`C:\Program Files\Ozone\BattleRoyale\`).

## Modo en seco
Se registran los 24 informes sin leer respuestas (el teclado no ha recibido nada que contestar).

## Sin comprobar en este PC
Todo lo que implica escribir, si la luz se guarda en flash y si se queda a oscuras unos segundos.
Si algo queda raro: Fn+Esc 3 s restaura de fábrica en el CZC Revenant; en el Ozone no está confirmado.
