# Nexo

Una ventana para las luces, los ajustes, los sensores y las versiones de un PC concreto con Windows 11.

Hecho para estos aparatos: MSI MPG B550 Gaming Plus, Gigabyte RTX 4070 Gaming OC, G.Skill Trident Z RGB,
Lian Li Galahad II Trinity, teclado Ozone Battle Royale, ratón y cascos Logitech, DualShock 4 y tira Govee H6159.
En otro equipo no hará nada útil, y **mandar órdenes a otro hardware puede ser peligroso**: úsalo bajo tu responsabilidad.

- Nunca escribe firmware, voltajes, relojes ni SPD, ni guarda nada en la memoria de los aparatos.
- Las versiones se compilan aquí, en GitHub, y Nexo se actualiza solo (se puede desactivar en Ajustes).
- `nexo --dry-run` abre la ventana sin tocar el hardware.

Compilar: `cargo build --release -p nexo -p nexo-agent`. Instalar: `scripts/install.ps1`.

No tiene relación con las marcas citadas; sus nombres y fotos son de sus dueños. Protocolos sacados de OpenRGB,
lian-li-linux y FanControl.LianLi (ver `docs/protocolos`). Licencia GPL-3.0 o posterior.
