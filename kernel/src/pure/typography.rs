// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Text layout, localization, BiDi/RTL run reordering, locale formatting, text scaling,
//! and bitmap fallback rasterization independent of the primary fontdue rasterizer.
use alloc::{format, string::String, vec, vec::Vec};
use font8x8::legacy::BASIC_LEGACY;

/// Paragraph or run visual direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Ltr,
    Rtl,
}

/// Supported HKOS UI locales (EN, RO, ES, plus Arabic RTL).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    En,
    Ro,
    Es,
    ArRtl,
}

impl Locale {
    pub const ALL: [Locale; 4] = [Locale::En, Locale::Ro, Locale::Es, Locale::ArRtl];

    pub const fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Ro => "ro",
            Locale::Es => "es",
            Locale::ArRtl => "ar",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::Ro => "Rom\u{00E2}n\u{0103}",
            Locale::Es => "Espa\u{00F1}ol",
            Locale::ArRtl => "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629}",
        }
    }

    pub const fn is_rtl(self) -> bool {
        matches!(self, Locale::ArRtl)
    }

    pub const fn dir(self) -> Direction {
        if self.is_rtl() { Direction::Rtl } else { Direction::Ltr }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let lower: String = s.trim().chars().map(|c| c.to_ascii_lowercase()).collect();
        let primary = lower.split(|c| c == '-' || c == '_').next().unwrap_or("");
        match primary {
            "en" => Some(Locale::En),
            "ro" => Some(Locale::Ro),
            "es" => Some(Locale::Es),
            "ar" => Some(Locale::ArRtl),
            _ => None,
        }
    }
}

/// Text scale bounds and standard accessibility presets (percent).
pub const SCALE_MIN_PCT: u32 = 75;
pub const SCALE_MAX_PCT: u32 = 300;
pub const SCALE_PRESETS: [u32; 5] = [100, 125, 150, 175, 200];

pub const fn clamp_scale(pct: u32) -> u32 {
    if pct < SCALE_MIN_PCT {
        SCALE_MIN_PCT
    } else if pct > SCALE_MAX_PCT {
        SCALE_MAX_PCT
    } else {
        pct
    }
}

/// Convert logical pixels to device pixels using rounded integer scaling.
pub const fn scale_px(logical: i32, scale_pct: u32) -> i32 {
    let pct = clamp_scale(scale_pct) as i64;
    let scaled = (logical as i64 * pct + if logical >= 0 { 50 } else { -50 }) / 100;
    if logical > 0 && scaled < 1 { 1 } else { scaled as i32 }
}

/// Recommended line height in device pixels for a logical font size and scale.
pub const fn line_height_px(logical_size: i32, scale_pct: u32) -> i32 {
    let dev = scale_px(logical_size, scale_pct);
    dev * 13 / 10 + 1
}

/// Step to the next/previous text scale preset (or clamp at ends).
pub fn next_scale_step(current_pct: u32, delta: i32) -> u32 {
    let cur = clamp_scale(current_pct);
    let idx = SCALE_PRESETS
        .iter()
        .enumerate()
        .min_by_key(|(_, &p)| cur.abs_diff(p))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let next = (idx as i32 + delta).clamp(0, (SCALE_PRESETS.len() - 1) as i32) as usize;
    SCALE_PRESETS[next]
}

/// Resource keys for core shell, settings, explorer, and common feedback labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrKey {
    Start, Search, Desktop, Taskbar, Notifications, NoNotifications, QuickSettings,
    Power, Restart, Shutdown, SignOut, Lock, Workspaces, Widgets,
    Terminal, Files, MyComputer, Settings, TaskManager, Programs, RecycleBin, SoftwareHome,
    Back, Forward, Up, Refresh, NewFolder, Rename, Delete, Copy, Paste, Properties,
    EmptyFolder, Transfers, Drives, Name, Size, Modified, Type, SearchFiles,
    Appearance, Theme, Language, TextScale, ReducedMotion, HighContrast, Display,
    Sound, Network, Accessibility, Apply, Revert, Cancel, Ok, Retry, Close, Save, Loading, Error,
}

/// Lookup a localized resource string by key. Always returns a non-empty string.
pub fn tr(locale: Locale, key: StrKey) -> &'static str {
    use Locale::*;
    use StrKey::*;
    match (locale, key) {
        (En, Start) => "Start", (Ro, Start) => "Start", (Es, Start) => "Inicio", (ArRtl, Start) => "\u{0627}\u{0628}\u{062F}\u{0623}",
        (En, Search) => "Search", (Ro, Search) => "C\u{0103}utare", (Es, Search) => "Buscar", (ArRtl, Search) => "\u{0628}\u{062D}\u{062B}",
        (En, Desktop) => "Desktop", (Ro, Desktop) => "Birou", (Es, Desktop) => "Escritorio", (ArRtl, Desktop) => "\u{0633}\u{0637}\u{062D} \u{0627}\u{0644}\u{0645}\u{0643}\u{062A}\u{0628}",
        (En, Taskbar) => "Taskbar", (Ro, Taskbar) => "Bar\u{0103} de activit\u{0103}\u{021B}i", (Es, Taskbar) => "Barra de tareas", (ArRtl, Taskbar) => "\u{0634}\u{0631}\u{064A}\u{0637} \u{0627}\u{0644}\u{0645}\u{0647}\u{0627}\u{0645}",
        (En, Notifications) => "Notifications", (Ro, Notifications) => "Notific\u{0103}ri", (Es, Notifications) => "Notificaciones", (ArRtl, Notifications) => "\u{0627}\u{0644}\u{0625}\u{0634}\u{0639}\u{0627}\u{0631}\u{0627}\u{062A}",
        (En, NoNotifications) => "No notifications", (Ro, NoNotifications) => "Nicio notificare", (Es, NoNotifications) => "Sin notificaciones", (ArRtl, NoNotifications) => "\u{0644}\u{0627} \u{062A}\u{0648}\u{062C}\u{062F} \u{0625}\u{0634}\u{0639}\u{0627}\u{0631}\u{0627}\u{062A}",
        (En, QuickSettings) => "Quick Settings", (Ro, QuickSettings) => "Set\u{0103}ri rapide", (Es, QuickSettings) => "Ajustes r\u{00E1}pidos", (ArRtl, QuickSettings) => "\u{0625}\u{0639}\u{062F}\u{0627}\u{062F}\u{0627}\u{062A} \u{0633}\u{0631}\u{064A}\u{0639}\u{0629}",
        (En, Power) => "Power", (Ro, Power) => "Alimentare", (Es, Power) => "Energ\u{00ED}a", (ArRtl, Power) => "\u{0627}\u{0644}\u{0637}\u{0627}\u{0642}\u{0629}",
        (En, Restart) => "Restart", (Ro, Restart) => "Repornire", (Es, Restart) => "Reiniciar", (ArRtl, Restart) => "\u{0625}\u{0639}\u{0627}\u{062F}\u{0629} \u{0627}\u{0644}\u{062A}\u{0634}\u{063A}\u{064A}\u{0644}",
        (En, Shutdown) => "Shut down", (Ro, Shutdown) => "Oprire", (Es, Shutdown) => "Apagar", (ArRtl, Shutdown) => "\u{0625}\u{064A}\u{0642}\u{0627}\u{0641} \u{0627}\u{0644}\u{062A}\u{0634}\u{063A}\u{064A}\u{0644}",
        (En, SignOut) => "Sign out", (Ro, SignOut) => "Deconectare", (Es, SignOut) => "Cerrar sesi\u{00F3}n", (ArRtl, SignOut) => "\u{062A}\u{0633}\u{062C}\u{064A}\u{0644} \u{0627}\u{0644}\u{062E}\u{0631}\u{0648}\u{062C}",
        (En, Lock) => "Lock", (Ro, Lock) => "Blocare", (Es, Lock) => "Bloquear", (ArRtl, Lock) => "\u{0642}\u{0641}\u{0644}",
        (En, Workspaces) => "Workspaces", (Ro, Workspaces) => "Spa\u{021B}ii de lucru", (Es, Workspaces) => "Espacios de trabajo", (ArRtl, Workspaces) => "\u{0645}\u{0633}\u{0627}\u{062D}\u{0627}\u{062A} \u{0627}\u{0644}\u{0639}\u{0645}\u{0644}",
        (En, Widgets) => "Widgets", (Ro, Widgets) => "Widgeturi", (Es, Widgets) => "Widgets", (ArRtl, Widgets) => "\u{0627}\u{0644}\u{0623}\u{062F}\u{0648}\u{0627}\u{062A}",
        (En, Terminal) => "Terminal", (Ro, Terminal) => "Terminal", (Es, Terminal) => "Terminal", (ArRtl, Terminal) => "\u{0627}\u{0644}\u{0637}\u{0631}\u{0641}\u{064A}\u{0629}",
        (En, Files) => "Files", (Ro, Files) => "Fi\u{0219}iere", (Es, Files) => "Archivos", (ArRtl, Files) => "\u{0627}\u{0644}\u{0645}\u{0644}\u{0641}\u{0627}\u{062A}",
        (En, MyComputer) => "My Computer", (Ro, MyComputer) => "Computerul meu", (Es, MyComputer) => "Mi equipo", (ArRtl, MyComputer) => "\u{062C}\u{0647}\u{0627}\u{0632} \u{0627}\u{0644}\u{0643}\u{0645}\u{0628}\u{064A}\u{0648}\u{062A}\u{0631}",
        (En, Settings) => "Settings", (Ro, Settings) => "Set\u{0103}ri", (Es, Settings) => "Configuraci\u{00F3}n", (ArRtl, Settings) => "\u{0627}\u{0644}\u{0625}\u{0639}\u{062F}\u{0627}\u{062F}\u{0627}\u{062A}",
        (En, TaskManager) => "Task Manager", (Ro, TaskManager) => "Manager activit\u{0103}\u{021B}i", (Es, TaskManager) => "Administrador de tareas", (ArRtl, TaskManager) => "\u{0645}\u{062F}\u{064A}\u{0631} \u{0627}\u{0644}\u{0645}\u{0647}\u{0627}\u{0645}",
        (En, Programs) => "Programs", (Ro, Programs) => "Programe", (Es, Programs) => "Programas", (ArRtl, Programs) => "\u{0627}\u{0644}\u{0628}\u{0631}\u{0627}\u{0645}\u{062C}",
        (En, RecycleBin) => "Recycle Bin", (Ro, RecycleBin) => "Co\u{0219} de reciclare", (Es, RecycleBin) => "Papelera", (ArRtl, RecycleBin) => "\u{0633}\u{0644}\u{0629} \u{0627}\u{0644}\u{0645}\u{062D}\u{0630}\u{0648}\u{0641}\u{0627}\u{062A}",
        (En, SoftwareHome) => "Software Home", (Ro, SoftwareHome) => "Centru Software", (Es, SoftwareHome) => "Centro de Software", (ArRtl, SoftwareHome) => "\u{0645}\u{0631}\u{0643}\u{0632} \u{0627}\u{0644}\u{0628}\u{0631}\u{0627}\u{0645}\u{062C}",
        (En, Back) => "Back", (Ro, Back) => "\u{00CE}napoi", (Es, Back) => "Atr\u{00E1}s", (ArRtl, Back) => "\u{0631}\u{062C}\u{0648}\u{0639}",
        (En, Forward) => "Forward", (Ro, Forward) => "\u{00CE}nainte", (Es, Forward) => "Adelante", (ArRtl, Forward) => "\u{062A}\u{0642}\u{062F}\u{0645}",
        (En, Up) => "Up", (Ro, Up) => "Sus", (Es, Up) => "Subir", (ArRtl, Up) => "\u{0623}\u{0639}\u{0644}\u{0649}",
        (En, Refresh) => "Refresh", (Ro, Refresh) => "Re\u{00EE}mprosp\u{0103}tare", (Es, Refresh) => "Actualizar", (ArRtl, Refresh) => "\u{062A}\u{062D}\u{062F}\u{064A}\u{062B}",
        (En, NewFolder) => "New Folder", (Ro, NewFolder) => "Dosar nou", (Es, NewFolder) => "Nueva carpeta", (ArRtl, NewFolder) => "\u{0645}\u{062C}\u{0644}\u{062F} \u{062C}\u{062F}\u{064A}\u{062F}",
        (En, Rename) => "Rename", (Ro, Rename) => "Redenumire", (Es, Rename) => "Renombrar", (ArRtl, Rename) => "\u{0625}\u{0639}\u{0627}\u{062F}\u{0629} \u{062A}\u{0633}\u{0645}\u{064A}\u{0629}",
        (En, Delete) => "Delete", (Ro, Delete) => "\u{0218}tergere", (Es, Delete) => "Eliminar", (ArRtl, Delete) => "\u{062D}\u{0630}\u{0641}",
        (En, Copy) => "Copy", (Ro, Copy) => "Copiere", (Es, Copy) => "Copiar", (ArRtl, Copy) => "\u{0646}\u{0633}\u{062E}",
        (En, Paste) => "Paste", (Ro, Paste) => "Lipire", (Es, Paste) => "Pegar", (ArRtl, Paste) => "\u{0644}\u{0635}\u{0642}",
        (En, Properties) => "Properties", (Ro, Properties) => "Propriet\u{0103}\u{021B}i", (Es, Properties) => "Propiedades", (ArRtl, Properties) => "\u{0627}\u{0644}\u{062E}\u{0635}\u{0627}\u{0626}\u{0635}",
        (En, EmptyFolder) => "This folder is empty", (Ro, EmptyFolder) => "Acest dosar este gol", (Es, EmptyFolder) => "Esta carpeta est\u{00E1} vac\u{00ED}a", (ArRtl, EmptyFolder) => "\u{0647}\u{0630}\u{0627} \u{0627}\u{0644}\u{0645}\u{062C}\u{0644}\u{062F} \u{0641}\u{0627}\u{0631}\u{063A}",
        (En, Transfers) => "Transfers", (Ro, Transfers) => "Transferuri", (Es, Transfers) => "Transferencias", (ArRtl, Transfers) => "\u{0627}\u{0644}\u{062A}\u{062D}\u{0648}\u{064A}\u{0644}\u{0627}\u{062A}",
        (En, Drives) => "Drives", (Ro, Drives) => "Unit\u{0103}\u{021B}i", (Es, Drives) => "Unidades", (ArRtl, Drives) => "\u{0627}\u{0644}\u{0623}\u{0642}\u{0631}\u{0627}\u{0635}",
        (En, Name) => "Name", (Ro, Name) => "Nume", (Es, Name) => "Nombre", (ArRtl, Name) => "\u{0627}\u{0644}\u{0627}\u{0633}\u{0645}",
        (En, Size) => "Size", (Ro, Size) => "Dimensiune", (Es, Size) => "Tama\u{00F1}o", (ArRtl, Size) => "\u{0627}\u{0644}\u{062D}\u{062C}\u{0645}",
        (En, Modified) => "Modified", (Ro, Modified) => "Modificat", (Es, Modified) => "Modificado", (ArRtl, Modified) => "\u{062A}\u{0627}\u{0631}\u{064A}\u{062E} \u{0627}\u{0644}\u{062A}\u{0639}\u{062F}\u{064A}\u{0644}",
        (En, Type) => "Type", (Ro, Type) => "Tip", (Es, Type) => "Tipo", (ArRtl, Type) => "\u{0627}\u{0644}\u{0646}\u{0648}\u{0639}",
        (En, SearchFiles) => "Search files", (Ro, SearchFiles) => "C\u{0103}utare fi\u{0219}iere", (Es, SearchFiles) => "Buscar archivos", (ArRtl, SearchFiles) => "\u{0627}\u{0644}\u{0628}\u{062D}\u{062B} \u{0641}\u{064A} \u{0627}\u{0644}\u{0645}\u{0644}\u{0641}\u{0627}\u{062A}",
        (En, Appearance) => "Appearance", (Ro, Appearance) => "Aspect", (Es, Appearance) => "Apariencia", (ArRtl, Appearance) => "\u{0627}\u{0644}\u{0645}\u{0638}\u{0647}\u{0631}",
        (En, Theme) => "Theme", (Ro, Theme) => "Tem\u{0103}", (Es, Theme) => "Tema", (ArRtl, Theme) => "\u{0627}\u{0644}\u{0633}\u{0645}\u{0629}",
        (En, Language) => "Language", (Ro, Language) => "Limb\u{0103}", (Es, Language) => "Idioma", (ArRtl, Language) => "\u{0627}\u{0644}\u{0644}\u{063A}\u{0629}",
        (En, TextScale) => "Text scale", (Ro, TextScale) => "Scal\u{0103} text", (Es, TextScale) => "Escala de texto", (ArRtl, TextScale) => "\u{062D}\u{062C}\u{0645} \u{0627}\u{0644}\u{0646}\u{0635}",
        (En, ReducedMotion) => "Reduced motion", (Ro, ReducedMotion) => "Mi\u{0219}care redus\u{0103}", (Es, ReducedMotion) => "Movimiento reducido", (ArRtl, ReducedMotion) => "\u{062A}\u{0642}\u{0644}\u{064A}\u{0644} \u{0627}\u{0644}\u{062D}\u{0631}\u{0643}\u{0629}",
        (En, HighContrast) => "High contrast", (Ro, HighContrast) => "Contrast ridicat", (Es, HighContrast) => "Alto contraste", (ArRtl, HighContrast) => "\u{062A}\u{0628}\u{0627}\u{064A}\u{0646} \u{0639}\u{0627}\u{0644}\u{064D}",
        (En, Display) => "Display", (Ro, Display) => "Afi\u{0219}aj", (Es, Display) => "Pantalla", (ArRtl, Display) => "\u{0627}\u{0644}\u{0634}\u{0627}\u{0634}\u{0629}",
        (En, Sound) => "Sound", (Ro, Sound) => "Sunet", (Es, Sound) => "Sonido", (ArRtl, Sound) => "\u{0627}\u{0644}\u{0635}\u{0648}\u{062A}",
        (En, Network) => "Network", (Ro, Network) => "Re\u{021B}ea", (Es, Network) => "Red", (ArRtl, Network) => "\u{0627}\u{0644}\u{0634}\u{0628}\u{0643}\u{0629}",
        (En, Accessibility) => "Accessibility", (Ro, Accessibility) => "Accesibilitate", (Es, Accessibility) => "Accesibilidad", (ArRtl, Accessibility) => "\u{0625}\u{0645}\u{0643}\u{0627}\u{0646}\u{064A}\u{0629} \u{0627}\u{0644}\u{0648}\u{0635}\u{0648}\u{0644}",
        (En, Apply) => "Apply", (Ro, Apply) => "Aplicare", (Es, Apply) => "Aplicar", (ArRtl, Apply) => "\u{062A}\u{0637}\u{0628}\u{064A}\u{0642}",
        (En, Revert) => "Revert", (Ro, Revert) => "Revenire", (Es, Revert) => "Revertir", (ArRtl, Revert) => "\u{062A}\u{0631}\u{0627}\u{062C}\u{0639}",
        (En, Cancel) => "Cancel", (Ro, Cancel) => "Anulare", (Es, Cancel) => "Cancelar", (ArRtl, Cancel) => "\u{0625}\u{0644}\u{063A}\u{0627}\u{0621}",
        (En, Ok) => "OK", (Ro, Ok) => "OK", (Es, Ok) => "Aceptar", (ArRtl, Ok) => "\u{0645}\u{0648}\u{0627}\u{0641}\u{0642}",
        (En, Retry) => "Retry", (Ro, Retry) => "Re\u{00EE}ncercare", (Es, Retry) => "Reintentar", (ArRtl, Retry) => "\u{0625}\u{0639}\u{0627}\u{062F}\u{0629} \u{0627}\u{0644}\u{0645}\u{062D}\u{0627}\u{0648}\u{0644}\u{0629}",
        (En, Close) => "Close", (Ro, Close) => "\u{00CE}nchidere", (Es, Close) => "Cerrar", (ArRtl, Close) => "\u{0625}\u{063A}\u{0644}\u{0627}\u{0642}",
        (En, Save) => "Save", (Ro, Save) => "Salvare", (Es, Save) => "Guardar", (ArRtl, Save) => "\u{062D}\u{0641}\u{0638}",
        (En, Loading) => "Loading...", (Ro, Loading) => "Se \u{00EE}ncarc\u{0103}...", (Es, Loading) => "Cargando...", (ArRtl, Loading) => "\u{062C}\u{0627}\u{0631}\u{064A} \u{0627}\u{0644}\u{062A}\u{062D}\u{0645}\u{064A}\u{0644}...",
        (En, Error) => "Error", (Ro, Error) => "Eroare", (Es, Error) => "Error", (ArRtl, Error) => "\u{062E}\u{0637}\u{0623}",
    }
}

/// String-id lookup for dotted resource keys (e.g. `"shell.start"`, `"explorer.new_folder"`).
pub fn tr_key(locale: Locale, id: &str) -> Option<&'static str> {
    use StrKey::*;
    let key = match id {
        "shell.start" => Start, "shell.search" => Search, "shell.desktop" => Desktop,
        "shell.taskbar" => Taskbar, "shell.notifications" => Notifications,
        "shell.no_notifications" => NoNotifications, "shell.quick_settings" => QuickSettings,
        "shell.power" => Power, "shell.restart" => Restart, "shell.shutdown" => Shutdown,
        "shell.sign_out" => SignOut, "shell.lock" => Lock, "shell.workspaces" => Workspaces,
        "shell.widgets" => Widgets, "app.terminal" => Terminal, "app.files" => Files,
        "app.my_computer" => MyComputer, "app.settings" => Settings,
        "app.task_manager" => TaskManager, "app.programs" => Programs,
        "app.recycle_bin" => RecycleBin, "app.software_home" => SoftwareHome,
        "explorer.back" => Back, "explorer.forward" => Forward, "explorer.up" => Up,
        "explorer.refresh" => Refresh, "explorer.new_folder" => NewFolder,
        "explorer.rename" => Rename, "explorer.delete" => Delete, "explorer.copy" => Copy,
        "explorer.paste" => Paste, "explorer.properties" => Properties,
        "explorer.empty_folder" => EmptyFolder, "explorer.transfers" => Transfers,
        "explorer.drives" => Drives, "explorer.search_files" => SearchFiles,
        "settings.appearance" => Appearance, "settings.theme" => Theme,
        "settings.language" => Language, "settings.text_scale" => TextScale,
        "settings.reduced_motion" => ReducedMotion, "settings.high_contrast" => HighContrast,
        "settings.display" => Display, "settings.sound" => Sound,
        "settings.network" => Network, "settings.accessibility" => Accessibility,
        "common.apply" => Apply, "common.revert" => Revert, "common.cancel" => Cancel,
        "common.ok" => Ok, "common.retry" => Retry, "common.close" => Close,
        "common.save" => Save, "common.loading" => Loading, "common.error" => Error,
        _ => return None,
    };
    Some(tr(locale, key))
}

/// Localized weekday name (`dow_sun0`: 0 = Sunday .. 6 = Saturday).
pub fn weekday_name(locale: Locale, dow_sun0: u8) -> &'static str {
    let idx = (dow_sun0 % 7) as usize;
    match locale {
        Locale::En => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][idx],
        Locale::Ro => ["Duminic\u{0103}", "Luni", "Mar\u{021B}i", "Miercuri", "Joi", "Vineri", "S\u{00E2}mb\u{0103}t\u{0103}"][idx],
        Locale::Es => ["Domingo", "Lunes", "Martes", "Mi\u{00E9}rcoles", "Jueves", "Viernes", "S\u{00E1}bado"][idx],
        Locale::ArRtl => [
            "\u{0627}\u{0644}\u{0623}\u{062D}\u{062F}", "\u{0627}\u{0644}\u{0625}\u{062B}\u{0646}\u{064A}\u{0646}",
            "\u{0627}\u{0644}\u{062B}\u{0644}\u{0627}\u{062B}\u{0627}\u{0621}", "\u{0627}\u{0644}\u{0623}\u{0631}\u{0628}\u{0639}\u{0627}\u{0621}",
            "\u{0627}\u{0644}\u{062E}\u{0645}\u{064A}\u{0633}", "\u{0627}\u{0644}\u{062C}\u{0645}\u{0639}\u{0629}",
            "\u{0627}\u{0644}\u{0633}\u{0628}\u{062A}",
        ][idx],
    }
}

/// Localized short month name (`month_1_12`: 1..=12).
pub fn month_short(locale: Locale, month_1_12: u8) -> &'static str {
    let idx = month_1_12.clamp(1, 12) as usize - 1;
    match locale {
        Locale::En => ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][idx],
        Locale::Ro => ["ian.", "feb.", "mar.", "apr.", "mai", "iun.", "iul.", "aug.", "sept.", "oct.", "nov.", "dec."][idx],
        Locale::Es => ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"][idx],
        Locale::ArRtl => [
            "\u{064A}\u{0646}\u{0627}\u{064A}\u{0631}", "\u{0641}\u{0628}\u{0631}\u{0627}\u{064A}\u{0631}",
            "\u{0645}\u{0627}\u{0631}\u{0633}", "\u{0623}\u{0628}\u{0631}\u{064A}\u{0644}",
            "\u{0645}\u{0627}\u{064A}\u{0648}", "\u{064A}\u{0648}\u{0646}\u{064A}\u{0648}",
            "\u{064A}\u{0648}\u{0644}\u{064A}\u{0648}", "\u{0623}\u{063A}\u{0633}\u{0637}\u{0633}",
            "\u{0633}\u{0628}\u{062A}\u{0645}\u{0628}\u{0631}", "\u{0623}\u{0643}\u{062A}\u{0648}\u{0628}\u{0631}",
            "\u{0646}\u{0648}\u{0641}\u{0645}\u{0628}\u{0631}", "\u{062F}\u{064A}\u{0633}\u{0645}\u{0628}\u{0631}",
        ][idx],
    }
}

/// Locale-aware human date (e.g. `"Dec 19, 2026"`, `"19 dec. 2026"`, `"19 dic 2026"`).
pub fn format_date(locale: Locale, year: u16, month: u8, day: u8) -> String {
    let m = month_short(locale, month);
    let d = day.clamp(1, 31);
    match locale {
        Locale::En => format!("{m} {d}, {year}"),
        Locale::Ro | Locale::Es | Locale::ArRtl => format!("{d} {m} {year}"),
    }
}

/// Locale-aware numeric date.
pub fn format_date_numeric(locale: Locale, year: u16, month: u8, day: u8) -> String {
    let m = month.clamp(1, 12);
    let d = day.clamp(1, 31);
    match locale {
        Locale::En => format!("{m:02}/{d:02}/{year:04}"),
        Locale::Ro => format!("{d:02}.{m:02}.{year:04}"),
        Locale::Es => format!("{d:02}/{m:02}/{year:04}"),
        Locale::ArRtl => format!("{year:04}/{m:02}/{d:02}"),
    }
}

/// Locale-aware wall clock time (24h or 12h).
pub fn format_time(locale: Locale, hour: u8, minute: u8, use_24h: bool) -> String {
    let h = hour % 24;
    let mi = minute % 60;
    if use_24h {
        return format!("{h:02}:{mi:02}");
    }
    let pm = h >= 12;
    let h12 = match h % 12 { 0 => 12, v => v };
    let suffix = match (locale, pm) {
        (Locale::ArRtl, false) => "\u{0635}",
        (Locale::ArRtl, true) => "\u{0645}",
        (_, false) => "AM",
        (_, true) => "PM",
    };
    format!("{h12}:{mi:02} {suffix}")
}

fn grouping_seps(locale: Locale) -> (char, char) {
    match locale {
        Locale::En | Locale::ArRtl => (',', '.'),
        Locale::Ro | Locale::Es => ('.', ','),
    }
}

/// Locale-aware integer formatting with thousands grouping.
pub fn format_int(locale: Locale, value: i64) -> String {
    let (thousands, _) = grouping_seps(locale);
    let neg = value < 0;
    let abs = value.unsigned_abs();
    let digits = format!("{abs}");
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg { out.push('-'); }
    for (i, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - i;
        if i > 0 && rem % 3 == 0 { out.push(thousands); }
        out.push(b as char);
    }
    out
}

/// Locale-aware fixed-point decimal formatting (`frac` is scaled to `10^decimals`).
pub fn format_decimal(locale: Locale, whole: i64, frac: u32, decimals: u8) -> String {
    let (_, dec) = grouping_seps(locale);
    let mut out = format_int(locale, whole);
    if decimals == 0 { return out; }
    let d = decimals.min(6) as usize;
    let mut pow = 1u32;
    for _ in 0..d { pow *= 10; }
    let f = frac % pow;
    out.push(dec);
    let s = format!("{f:0width$}", width = d);
    out.push_str(&s);
    out
}

/// Locale-aware human byte-size formatting.
pub fn format_bytes(locale: Locale, bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    if bytes < 1024 {
        return format!("{} {}", format_int(locale, bytes as i64), UNITS[0]);
    }
    let mut unit = 0usize;
    let mut scaled = bytes * 10;
    while scaled >= 1024 * 10 && unit + 1 < UNITS.len() {
        scaled /= 1024;
        unit += 1;
    }
    let whole = (scaled / 10) as i64;
    let frac = (scaled % 10) as u32;
    format!("{} {}", format_decimal(locale, whole, frac, 1), UNITS[unit])
}

/// Simplified Unicode BiDi character classes for UBA visual reordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BidiClass { L, R, En, Ws, On }

/// Visual run after BiDi level resolution and reordering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisualRun {
    pub text: String,
    pub dir: Direction,
    pub level: u8,
}

pub fn bidi_class(ch: char) -> BidiClass {
    let u = ch as u32;
    if u == 0x200F
        || (0x0590..=0x05FF).contains(&u)
        || (0x0600..=0x065F).contains(&u)
        || (0x066A..=0x06EF).contains(&u)
        || (0x06FA..=0x07FF).contains(&u)
        || (0x08A0..=0x08FF).contains(&u)
        || (0xFB50..=0xFDFF).contains(&u)
        || (0xFE70..=0xFEFF).contains(&u)
    {
        BidiClass::R
    } else if ch.is_ascii_digit() || (0x0660..=0x0669).contains(&u) || (0x06F0..=0x06F9).contains(&u) {
        BidiClass::En
    } else if ch.is_whitespace() {
        BidiClass::Ws
    } else if u == 0x200E || ch.is_alphabetic() {
        BidiClass::L
    } else {
        BidiClass::On
    }
}

pub fn contains_rtl(s: &str) -> bool {
    s.chars().any(|c| bidi_class(c) == BidiClass::R)
}

pub fn detect_base_direction(s: &str) -> Direction {
    for ch in s.chars() {
        match bidi_class(ch) {
            BidiClass::R => return Direction::Rtl,
            BidiClass::L => return Direction::Ltr,
            _ => {}
        }
    }
    Direction::Ltr
}

pub const fn mirror_char(ch: char) -> char {
    match ch {
        '(' => ')', ')' => '(', '[' => ']', ']' => '[',
        '{' => '}', '}' => '{', '<' => '>', '>' => '<',
        '\u{00AB}' => '\u{00BB}', '\u{00BB}' => '\u{00AB}',
        _ => ch,
    }
}

/// Resolve UBA embedding levels and return visually ordered runs for a single line.
pub fn bidi_runs(s: &str, base: Direction) -> Vec<VisualRun> {
    if s.is_empty() { return Vec::new(); }
    if base == Direction::Ltr && !contains_rtl(s) {
        let clean: String = s.chars().filter(|&c| c != '\u{200E}' && c != '\u{200F}').collect();
        return vec![VisualRun { text: clean, dir: Direction::Ltr, level: 0 }];
    }
    let base_level: u8 = if base == Direction::Rtl { 1 } else { 0 };
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
    let mut resolved: Vec<BidiClass> = classes.clone();
    // N1/N2 neutral resolution against surrounding strong classes (L/R; En counts as R-neutral-boundary L).
    for i in 0..n {
        if matches!(resolved[i], BidiClass::Ws | BidiClass::On) {
            let prev = (0..i).rev().find_map(|j| match classes[j] {
                BidiClass::L | BidiClass::R => Some(classes[j]),
                BidiClass::En => Some(BidiClass::L),
                _ => None,
            }).unwrap_or(if base == Direction::Rtl { BidiClass::R } else { BidiClass::L });
            let next = ((i + 1)..n).find_map(|j| match classes[j] {
                BidiClass::L | BidiClass::R => Some(classes[j]),
                BidiClass::En => Some(BidiClass::L),
                _ => None,
            }).unwrap_or(if base == Direction::Rtl { BidiClass::R } else { BidiClass::L });
            resolved[i] = if prev == next { prev } else if base == Direction::Rtl { BidiClass::R } else { BidiClass::L };
        }
    }
    // Assign embedding levels (I1/I2).
    let mut levels: Vec<u8> = Vec::with_capacity(n);
    for &cl in &resolved {
        let lv = match (base_level, cl) {
            (0, BidiClass::R) => 1,
            (0, _) => 0,
            (1, BidiClass::L) | (1, BidiClass::En) => 2,
            _ => 1,
        };
        levels.push(lv);
    }
    // Group into logical runs, stripping explicit LRM/RLM format marks.
    let mut runs: Vec<VisualRun> = Vec::new();
    let mut i = 0;
    while i < n {
        let lv = levels[i];
        let mut text = String::new();
        while i < n && levels[i] == lv {
            let ch = chars[i];
            if ch != '\u{200E}' && ch != '\u{200F}' {
                text.push(if lv % 2 == 1 { mirror_char(ch) } else { ch });
            }
            i += 1;
        }
        if !text.is_empty() {
            let dir = if lv % 2 == 1 { Direction::Rtl } else { Direction::Ltr };
            if dir == Direction::Rtl {
                text = text.chars().rev().collect();
            }
            runs.push(VisualRun { text, dir, level: lv });
        }
    }
    // L2 visual reordering: reverse contiguous subsequences of runs with level >= l.
    let max_lv = runs.iter().map(|r| r.level).max().unwrap_or(0);
    for lv in (1..=max_lv).rev() {
        let mut idx = 0;
        while idx < runs.len() {
            if runs[idx].level >= lv {
                let start = idx;
                while idx < runs.len() && runs[idx].level >= lv { idx += 1; }
                runs[start..idx].reverse();
            } else {
                idx += 1;
            }
        }
    }
    runs
}

/// Convert logical text (possibly multi-line) into visual-order text for LTR glyph rendering.
pub fn visual_order(s: &str, base: Direction) -> String {
    if base == Direction::Ltr && !contains_rtl(s) {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    for (li, line) in s.split('\n').enumerate() {
        if li > 0 { out.push('\n'); }
        for run in bidi_runs(line, base) {
            out.push_str(&run.text);
        }
    }
    out
}

/// `s` unchanged if it fits in `max` pixels, otherwise the longest prefix followed by "…".
pub fn fit(s: &str, max: i32, measure: &dyn Fn(&str) -> i32) -> String {
    if max <= 0 { return String::new(); }
    if measure(s) <= max { return String::from(s); }
    let ell = "\u{2026}";
    if measure(ell) > max { return String::new(); }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let end = chars.get(mid).map(|c| c.0).unwrap_or(s.len());
        let mut t = String::from(s[..end].trim_end()); t.push_str(ell);
        if measure(&t) <= max { lo = mid; } else { hi = mid - 1; }
    }
    let end = chars.get(lo).map(|c| c.0).unwrap_or(s.len());
    let mut t = String::from(s[..end].trim_end()); t.push_str(ell); t
}

/// Middle-ellipsis truncation for paths/identifiers (e.g. `"/home/…/report.txt"`).
pub fn fit_middle(s: &str, max: i32, measure: &dyn Fn(&str) -> i32) -> String {
    if max <= 0 { return String::new(); }
    if measure(s) <= max { return String::from(s); }
    let ell = "\u{2026}";
    if measure(ell) > max { return String::new(); }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let head = mid.div_ceil(2);
        let tail = mid / 2;
        let mut t: String = chars[..head].iter().collect();
        t.push_str(ell);
        t.extend(&chars[chars.len() - tail..]);
        if measure(&t) <= max { lo = mid; } else { hi = mid - 1; }
    }
    let head = lo.div_ceil(2);
    let tail = lo / 2;
    let mut t: String = chars[..head].iter().collect();
    t.push_str(ell);
    t.extend(&chars[chars.len() - tail..]);
    t
}

/// Wrap to lines no wider than `max`, breaking at spaces; words longer than a line are split.
/// Existing newlines are kept.
pub fn wrap(s: &str, max: i32, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    if max <= 0 { return vec![String::new()]; }
    let mut out = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() { String::from(word) } else { let mut c = line.clone(); c.push(' '); c.push_str(word); c };
            if measure(&cand) <= max { line = cand; continue; }
            if !line.is_empty() { out.push(core::mem::take(&mut line)); }
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if measure(&piece) > max && piece.chars().count() > 1 {
                    let last = piece.pop().unwrap();
                    out.push(core::mem::take(&mut piece));
                    piece.push(last);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}

/// Wrap text and clamp to at most `max_lines`, ellipsizing the final line when truncated.
pub fn wrap_clamped(s: &str, max_width: i32, max_lines: usize, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    if max_lines == 0 || max_width <= 0 { return Vec::new(); }
    let mut lines = wrap(s, max_width, measure);
    if lines.len() <= max_lines { return lines; }
    let overflow = lines[max_lines - 1..].join(" ");
    lines.truncate(max_lines - 1);
    lines.push(fit(&overflow, max_width, measure));
    lines
}

/// Logical slots in the HKOS font fallback chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontSlot {
    Primary,
    Secondary,
    Mono,
    BitmapFallback,
}

/// Ordered font fallback chain; always terminates in `BitmapFallback` so no glyph blanks or crashes.
pub const fn fallback_chain(primary_is_mono: bool) -> [FontSlot; 4] {
    if primary_is_mono {
        [FontSlot::Primary, FontSlot::Secondary, FontSlot::Mono, FontSlot::BitmapFallback]
    } else {
        [FontSlot::Primary, FontSlot::Secondary, FontSlot::Mono, FontSlot::BitmapFallback]
    }
}

/// Select the first font slot in the chain that contains a glyph for `ch`.
pub fn resolve_fallback_slot<F: Fn(FontSlot, char) -> bool>(
    primary_is_mono: bool,
    ch: char,
    has_glyph: F,
) -> FontSlot {
    for slot in fallback_chain(primary_is_mono) {
        if slot == FontSlot::BitmapFallback || has_glyph(slot, ch) {
            return slot;
        }
    }
    FontSlot::BitmapFallback
}

/// Compact 8x8 bitmap fallback glyph (LSB = left column, matching `font8x8::legacy::BASIC_LEGACY`).
/// Never returns an all-zero glyph for printable non-space characters.
pub fn bitmap_fallback_glyph(ch: char) -> [u8; 8] {
    if ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n' {
        return [0u8; 8];
    }
    let cp = ch as u32;
    if (0x21..=0x7E).contains(&cp) {
        return BASIC_LEGACY[cp as usize];
    }
    // Framed deterministic missing-glyph (notdef) pattern with inner codepoint fingerprint
    // so non-ASCII missing glyphs (Arabic, CJK, symbols) remain visibly distinct and never blank.
    let lo = (cp & 0x0F) as u8;
    let hi = ((cp >> 4) & 0x0F) as u8;
    [
        0x7E,
        0x42,
        0x42 | ((hi & 0x03) << 2) | ((lo & 0x03) << 4),
        0x5A,
        0x42 | (((hi >> 2) & 0x03) << 2) | (((lo >> 2) & 0x03) << 4),
        0x5A,
        0x42,
        0x7E,
    ]
}

/// Rasterize the 8x8 bitmap fallback glyph to an alpha mask sized for `target_px`.
/// Returns `(width, height, alpha_bytes)` where `alpha_bytes.len() == width * height`.
pub fn rasterize_bitmap_fallback(ch: char, target_px: u16) -> (usize, usize, Vec<u8>) {
    let h = (target_px as usize).clamp(8, 128);
    let w = (h * 5 / 8).max(6);
    let rows = bitmap_fallback_glyph(ch);
    let mut bits = vec![0u8; w * h];
    if rows.iter().all(|&r| r == 0) {
        return (w, h, bits);
    }
    for py in 0..h {
        let src_row = rows[py * 8 / h];
        for px in 0..w {
            let src_col = px * 8 / w;
            if (src_row & (1u8 << src_col)) != 0 {
                bits[py * w + px] = 255;
            }
        }
    }
    (w, h, bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> i32 { s.chars().count() as i32 * 10 }

    #[test]
    fn fit_keeps_short_text_and_ellipsizes_long_text_within_width() {
        assert_eq!(fit("Terminal", 100, &m), "Terminal");
        let f = fit("My Computer - System Information", 100, &m);
        assert!(m(&f) <= 100 && f.ends_with('\u{2026}') && f.starts_with("My Comp"), "{f}");
        assert_eq!(fit("abc", 5, &m), "");
        assert_eq!(fit("abc", 0, &m), "");
    }

    #[test]
    fn fit_middle_and_wrap_clamped_respect_bounds() {
        let p = fit_middle("/home/alice/documents/quarterly-report.txt", 160, &m);
        assert!(m(&p) <= 160 && p.contains('\u{2026}') && p.starts_with("/home") && p.ends_with(".txt"), "{p}");
        let lines = wrap_clamped("one two three four five six seven eight", 90, 2, &m);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| m(l) <= 90), "{lines:?}");
        assert!(lines[1].ends_with('\u{2026}'), "{lines:?}");
    }

    #[test]
    fn wrap_never_exceeds_width_and_keeps_every_word() {
        let s = "No supported network adapter found on this computer averyveryverylongwordthatmustsplit\nnext";
        let lines = wrap(s, 120, &m);
        assert!(lines.iter().all(|l| m(l) <= 120), "{lines:?}");
        let joined: String = lines.concat().chars().filter(|c| *c != ' ').collect();
        assert_eq!(joined, s.chars().filter(|c| *c != ' ' && *c != '\n').collect::<String>());
        assert_eq!(lines.last().unwrap(), "next");
    }

    #[test]
    fn locales_catalogs_and_formatting_cover_en_ro_es_and_rtl() {
        assert_eq!(Locale::parse("en-US"), Some(Locale::En));
        assert_eq!(Locale::parse("ro_RO"), Some(Locale::Ro));
        assert_eq!(Locale::parse("ES"), Some(Locale::Es));
        assert_eq!(Locale::parse("ar-SA"), Some(Locale::ArRtl));
        assert_eq!(Locale::parse("zz"), None);
        assert!(!Locale::En.is_rtl() && Locale::ArRtl.is_rtl());

        for loc in Locale::ALL {
            assert!(!tr(loc, StrKey::Start).is_empty());
            assert!(!tr(loc, StrKey::Settings).is_empty());
            assert!(!tr(loc, StrKey::Files).is_empty());
            assert!(!weekday_name(loc, 6).is_empty());
            assert!(!month_short(loc, 12).is_empty());
        }
        assert_eq!(tr_key(Locale::Ro, "app.files"), Some("Fi\u{0219}iere"));
        assert_eq!(tr_key(Locale::Es, "settings.language"), Some("Idioma"));
        assert_eq!(tr_key(Locale::ArRtl, "shell.start"), Some("\u{0627}\u{0628}\u{062F}\u{0623}"));
        assert_eq!(tr_key(Locale::En, "missing.key"), None);

        assert_eq!(format_date(Locale::En, 2026, 12, 19), "Dec 19, 2026");
        assert_eq!(format_date(Locale::Ro, 2026, 12, 19), "19 dec. 2026");
        assert_eq!(format_date(Locale::Es, 2026, 12, 19), "19 dic 2026");
        assert_eq!(format_date_numeric(Locale::Ro, 2026, 12, 19), "19.12.2026");
        assert_eq!(format_date_numeric(Locale::ArRtl, 2026, 12, 19), "2026/12/19");
        assert_eq!(format_int(Locale::En, 1_234_567), "1,234,567");
        assert_eq!(format_int(Locale::Ro, -1_234_567), "-1.234.567");
        assert_eq!(format_decimal(Locale::Es, 1234, 5, 1), "1.234,5");
        assert_eq!(format_bytes(Locale::En, 1536), "1.5 KiB");
        assert_eq!(format_bytes(Locale::Ro, 1536), "1,5 KiB");
        assert_eq!(format_time(Locale::En, 14, 5, true), "14:05");
        assert_eq!(format_time(Locale::En, 14, 5, false), "2:05 PM");
    }

    #[test]
    fn bidi_reorders_rtl_and_mixed_runs_preserving_numbers_and_mirroring() {
        let ar = "\u{0627}\u{0628}\u{062F}\u{0623}"; // ابدأ
        assert_eq!(detect_base_direction(ar), Direction::Rtl);
        let vis = visual_order(ar, Direction::Rtl);
        assert_eq!(vis, "\u{0623}\u{062F}\u{0628}\u{0627}");

        // Mixed RTL base with embedded LTR token & digits: numbers stay LTR ("42").
        let mixed = "\u{0645}\u{0644}\u{0641} 42 HKOS";
        let runs = bidi_runs(mixed, Direction::Rtl);
        assert!(runs.iter().any(|r| r.dir == Direction::Ltr && r.text.contains("42")));
        assert!(runs.iter().any(|r| r.dir == Direction::Rtl));
        let vis_mixed = visual_order(mixed, Direction::Rtl);
        assert!(vis_mixed.contains("42") && vis_mixed.contains("HKOS"), "{vis_mixed}");

        // Mirroring parentheses in RTL run.
        let parens = "\u{0627}(\u{0628})";
        let vis_p = visual_order(parens, Direction::Rtl);
        assert_eq!(vis_p, "(\u{0628})\u{0627}");
    }

    #[test]
    fn text_scale_and_missing_glyph_fallback_never_blank() {
        assert_eq!(clamp_scale(50), SCALE_MIN_PCT);
        assert_eq!(clamp_scale(500), SCALE_MAX_PCT);
        assert_eq!(scale_px(14, 150), 21);
        assert_eq!(line_height_px(14, 100), 19);
        assert_eq!(next_scale_step(100, 1), 125);
        assert_eq!(next_scale_step(200, 1), 200);

        let slot = resolve_fallback_slot(false, '\u{0627}', |s, _| s == FontSlot::Mono);
        assert_eq!(slot, FontSlot::Mono);
        let slot_miss = resolve_fallback_slot(false, '\u{1F680}', |_, _| false);
        assert_eq!(slot_miss, FontSlot::BitmapFallback);

        // Missing Arabic & emoji glyphs produce non-blank alpha bitmaps without crashing.
        for ch in ['A', '\u{0627}', '\u{4E2D}', '\u{1F680}'] {
            let (w, h, bits) = rasterize_bitmap_fallback(ch, 16);
            assert_eq!(bits.len(), w * h);
            assert!(bits.iter().any(|&a| a == 255), "glyph for {ch:?} must not be blank");
        }
        let (_, _, space_bits) = rasterize_bitmap_fallback(' ', 16);
        assert!(space_bits.iter().all(|&a| a == 0));
    }
}
