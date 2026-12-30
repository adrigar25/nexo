# Luces de la Gigabyte RTX 4070 GAMING OC (PCI 10DE:2786, subsistema 1458:40C6)

Fuente: OpenRGB (commit 04aeccb, 2026-12-27), https://gitlab.com/CalcProgrammer1/OpenRGB
- `Controllers/GigabyteRGBFusion2GPUController/GigabyteRGBFusion2GPUControllerDetect.cpp`:
  `REGISTER_I2C_PCI_DETECTOR("Gigabyte GeForce RTX 4070 GAMING OC", …, NVIDIA_RTX4070_DEV, GIGABYTE_SUB_VEN, GIGABYTE_RTX4070_GAMING_OC_12G, 0x71)`;
  `pci_ids/pci_ids.h`: `NVIDIA_RTX4070_DEV 0x2786`, `GIGABYTE_RTX4070_GAMING_OC_12G 0x40C6`.
- `GigabyteRGBFusion2GPUController.{h,cpp}`, `RGBController_GigabyteRGBFusion2GPU.{h,cpp}` (5 zonas).
- `i2c_smbus/Windows/i2c_smbus_nvapi.cpp`, `dependencies/NVFC/nvapi.{h,cpp}`.

## Bus
NVAPI (`nvapi64.dll`, `nvapi_QueryInterface`): Initialize `0x0150E828`, EnumPhysicalGPUs `0xE5AC921F`,
GPU_GetPCIIdentifiers `0x2DDFB66E`, I2CWriteEx `0x283AC65A`, I2CReadEx `0x4D7B0709`.
`NV_I2C_INFO_V3` (versión `(3 << 16) | sizeof`): `is_ddc_port = 0`, `port_id = 1`, `is_port_id_set = 1`,
`i2c_speed = 0xFFFF`, `i2c_speed_khz = 0` (DEFAULT), `i2c_dev_address = 0x71 << 1`, sin registro (`reg_addr_size = 0`).
Bloques de 8 bytes.

## Detección (antes de escribir colores)
Escribir `AB 00 00 00 00 00 00 00`, leer 4 bytes: válido si `r[0] == 0xAB` y no es `AB AB AB AB` (eco de un bus DDC).

## Comandos por zona z = 0..4 (modo m, velocidad s = 0x02 normal, brillo b = 0x00..0x63)
1. `88 m s b 00 (z+1) 00 00`
2. Color (no en ciclo de color):
   - z 0 y 1: `B0 m R G B R G B`
   - z 2: `B1 m R G B 00 00 00`
   - z 3 y 4: `40 R G B (z+1) 00 00 00`
Modos: fijo `01`, respiración `02` (brillo forzado a `0x63`), ciclo de color `03` (solo el paquete 1).
Apagado en Hub PC: fijo con color negro y brillo 0.
Guardar en la memoria de la tarjeta (`AA 00…`): **nunca** (el agente reaplica el perfil al iniciar sesión).
