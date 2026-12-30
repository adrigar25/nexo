//! Apps oficiales de cada marca.

use hub_core::OfficialApp;

pub static G_HUB: OfficialApp = OfficialApp {
    name: "Logitech G HUB",
    process_names: &["lghub.exe", "lghub_agent.exe", "lghub_system_tray.exe"],
    launch: r"C:\Program Files\LGHUB\system_tray\lghub_system_tray.exe",
};

pub static MSI_CENTER: OfficialApp = OfficialApp {
    name: "MSI Center",
    process_names: &["MSI Center.exe", "MSI.CentralServer.exe", "LEDKeeper2.exe"],
    launch: "",
};

pub static GIGABYTE_CC: OfficialApp = OfficialApp {
    name: "Gigabyte Control Center",
    process_names: &["GCC.exe"],
    launch: "",
};

pub static NVIDIA_APP: OfficialApp = OfficialApp {
    name: "NVIDIA App",
    process_names: &["NVIDIA app.exe"],
    launch: r"C:\Program Files\NVIDIA Corporation\NVIDIA app\CEF\NVIDIA app.exe",
};

pub static L_CONNECT: OfficialApp = OfficialApp {
    name: "L-Connect 3",
    // El servicio sigue hablando con el aparato aunque se cierre la ventana.
    process_names: &["L-Connect 3.exe", "L-Connect-Service.exe"],
    launch: r"C:\Program Files\Lian-Li\L-Connect 3\L-Connect 3.exe",
};

pub static OZONE: OfficialApp = OfficialApp {
    name: "Ozone",
    process_names: &["Ozone_BattleRoyale.exe"],
    launch: r"C:\Program Files\Ozone\BattleRoyale\Ozone_BattleRoyale.exe",
};

/// Abre la app oficial. Error si no hay ruta o no existe.
pub fn launch_official(app: &OfficialApp) -> std::io::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if app.launch.is_empty() || !std::path::Path::new(app.launch).exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} no encontrada", app.name)));
    }
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(app.launch), None, None, SW_SHOWNORMAL) };
    // ShellExecuteW devuelve un valor > 32 si va bien.
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("no se pudo abrir {}", app.name)))
    }
}
