// Funciones de Windows para el lanzador: leer los controles XInput, encontrar los procesos y las ventanas
// de un juego y ponerlas al frente. Hace lo que hacía lib/win.js (koffi) en la versión de Electron.
// Fuera de Windows todo devuelve «nada», para que el resto compile y las pruebas corran.
use std::collections::{HashMap, HashSet};

/// Lo que se lee de un control: botones (máscara XInput) y gatillos (0–255).
#[derive(Clone, Copy, Debug, Default)]
pub struct Control { pub botones: u16, pub lt: u8, pub rt: u8 }

/// Una ventana principal visible de un juego.
#[derive(Clone, Debug)]
pub struct Ventana { pub hwnd: isize, pub pid: u32, pub area: i64, pub titulo: String }

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, OpenProcess, SetPriorityClass, HIGH_PRIORITY_CLASS, PROCESS_SET_INFORMATION};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindow, GetWindowRect, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, GW_OWNER,
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SwitchToThisWindow,
    };

    // ---------- XInput ----------
    #[repr(C)]
    #[derive(Default)]
    struct XPad { botones: u16, lt: u8, rt: u8, lx: i16, ly: i16, rx: i16, ry: i16 }
    #[repr(C)]
    #[derive(Default)]
    struct XEstado { paquete: u32, pad: XPad }
    type XInputGetState = unsafe extern "system" fn(u32, *mut XEstado) -> u32;

    fn ancho(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

    /// Se carga una vez la primera XInput que haya, como en Electron.
    fn xinput() -> &'static Option<(XInputGetState, &'static str)> {
        static X: OnceLock<Option<(XInputGetState, &'static str)>> = OnceLock::new();
        X.get_or_init(|| {
            for n in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
                unsafe {
                    let m = LoadLibraryW(ancho(n).as_ptr());
                    if m.is_null() { continue; }
                    if let Some(f) = GetProcAddress(m, c"XInputGetState".as_ptr().cast()) {
                        return Some((std::mem::transmute::<_, XInputGetState>(f), n));
                    }
                }
            }
            None
        })
    }

    pub fn nombre_xinput() -> &'static str { xinput().map(|(_, n)| n).unwrap_or("") }

    pub fn controles() -> Vec<Control> {
        let Some((f, _)) = xinput() else { return vec![] };
        let mut out = Vec::new();
        for i in 0..4 {
            let mut s = XEstado::default();
            if unsafe { f(i, &mut s) } == 0 { out.push(Control { botones: s.pad.botones, lt: s.pad.lt, rt: s.pad.rt }); }
        }
        out
    }

    // ---------- Procesos ----------
    fn procesos() -> Vec<(u32, u32, String)> {
        let mut lista = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE { return lista; }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let fin = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                lista.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..fin])));
                e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        lista
    }

    /// El proceso y todos sus descendientes (un .bat o un acceso directo abren el juego como hijo). pid → exe.
    pub fn arbol(raiz: u32) -> HashMap<u32, String> {
        let todos = procesos();
        let mut ids: HashMap<u32, String> = HashMap::new();
        ids.insert(raiz, todos.iter().find(|p| p.0 == raiz).map(|p| p.2.clone()).unwrap_or_default());
        let mut crecio = true;
        while crecio {
            crecio = false;
            for (pid, ppid, exe) in &todos {
                if !ids.contains_key(pid) && ids.contains_key(ppid) { ids.insert(*pid, exe.clone()); crecio = true; }
            }
        }
        ids
    }

    pub fn vivo(pid: u32) -> bool { procesos().iter().any(|p| p.0 == pid) }

    pub fn prioridad_alta(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            if h.is_null() { return false; }
            let ok = SetPriorityClass(h, HIGH_PRIORITY_CLASS) != 0;
            CloseHandle(h);
            ok
        }
    }

    pub fn permitir_frente(pid: u32) -> bool { unsafe { AllowSetForegroundWindow(pid) != 0 } }

    // ---------- Ventanas ----------
    fn h(x: isize) -> HWND { x as HWND }
    fn pid_de(hwnd: HWND) -> u32 { let mut p = 0u32; unsafe { GetWindowThreadProcessId(hwnd, &mut p) }; p }
    fn titulo(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), 256) };
        if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() }
    }

    struct Busqueda<'a> { pids: &'a HashSet<u32>, out: Vec<Ventana> }

    unsafe extern "system" fn cada_ventana(hwnd: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        let b = &mut *(lp as *mut Busqueda);
        if IsWindowVisible(hwnd) == 0 { return 1; }
        if !GetWindow(hwnd, GW_OWNER).is_null() { return 1; } // tiene dueño: es un diálogo o una ventana secundaria
        let pid = pid_de(hwnd);
        if !b.pids.contains(&pid) { return 1; }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let (w, alto) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
        if w < 160 || alto < 120 { return 1; }
        b.out.push(Ventana { hwnd: hwnd as isize, pid, area: w * alto, titulo: titulo(hwnd) });
        1
    }

    /// Ventanas principales visibles de un conjunto de procesos, la más grande primero.
    pub fn ventanas_de(pids: &HashSet<u32>) -> Vec<Ventana> {
        let mut b = Busqueda { pids, out: Vec::new() };
        unsafe { EnumWindows(Some(cada_ventana), &mut b as *mut Busqueda as LPARAM) };
        // Orden estable, igual que sort() de JavaScript.
        b.out.sort_by(|a, c| c.area.cmp(&a.area));
        b.out
    }

    /// Ventana al frente y el proceso al que pertenece.
    pub fn al_frente_ahora() -> (isize, u32) {
        let f = unsafe { GetForegroundWindow() };
        (f as isize, if f.is_null() { 0 } else { pid_de(f) })
    }

    /// Pone una ventana al frente aunque Windows se resista (bloqueo de primer plano).
    pub fn poner_al_frente(x: isize) -> &'static str {
        let hwnd = h(x);
        unsafe {
            if IsIconic(hwnd) != 0 { ShowWindow(hwnd, SW_RESTORE); }
            if SetForegroundWindow(hwnd) != 0 && GetForegroundWindow() == hwnd { return "directo"; }
            let fg = GetForegroundWindow();
            let yo = GetCurrentThreadId();
            let hilo_fg = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
            // Una pulsación de Alt hace que Windows considere que Pandora recibió la última entrada.
            keybd_event(0x12, 0, KEYEVENTF_EXTENDEDKEY, 0);
            keybd_event(0x12, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
            let unido = hilo_fg != 0 && hilo_fg != yo && AttachThreadInput(yo, hilo_fg, 1) != 0;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            if unido { AttachThreadInput(yo, hilo_fg, 0); }
            if GetForegroundWindow() == hwnd { "forzado" } else { "falló" }
        }
    }

    /// Si al frente hay un programa abierto como administrador (ThrottleStop, por ejemplo), Windows no deja unirse
    /// a su entrada ni le llega la tecla Alt. Lo que usa Alt+Tab sí funciona. Se llama fuera del hilo de la ventana
    /// (la ventana tiene que estar libre para procesar el cambio) y espera a ver si quedó.
    pub fn como_alt_tab(x: isize) -> bool {
        unsafe { SwitchToThisWindow(h(x), 1) };
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if unsafe { GetForegroundWindow() } == h(x) { return true; }
        }
        false
    }

    /// Cuando el truco de siempre falla: primero como Alt+Tab; si tampoco, con un ayudante. Windows no deja que
    /// Pandora tome el primer plano si al frente quedó un programa abierto como administrador, pero sí a un proceso
    /// recién abierto: Pandora se abre a sí misma con `--al-frente <ventana>` y esa copia, sin ventana propia,
    /// hace el cambio y termina. Se llama fuera del hilo de la ventana.
    pub fn rescatar(x: isize) -> Option<&'static str> {
        if como_alt_tab(x) { return Some("como Alt+Tab"); }
        let exe = std::env::current_exe().ok()?;
        let ok = std::process::Command::new(exe).args(["--al-frente", &x.to_string()]).status().map(|s| s.success()).unwrap_or(false);
        (ok && unsafe { GetForegroundWindow() } == h(x)).then_some("con ayudante")
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn nombre_xinput() -> &'static str { "" }
    pub fn controles() -> Vec<Control> { vec![] }
    pub fn arbol(raiz: u32) -> HashMap<u32, String> { HashMap::from([(raiz, String::new())]) }
    pub fn vivo(_pid: u32) -> bool { false }
    pub fn prioridad_alta(_pid: u32) -> bool { false }
    pub fn permitir_frente(_pid: u32) -> bool { false }
    pub fn ventanas_de(_pids: &HashSet<u32>) -> Vec<Ventana> { vec![] }
    pub fn al_frente_ahora() -> (isize, u32) { (0, 0) }
    pub fn poner_al_frente(_x: isize) -> &'static str { "falló" }
    pub fn como_alt_tab(_x: isize) -> bool { false }
    pub fn rescatar(_x: isize) -> Option<&'static str> { None }
}

pub use imp::*;
