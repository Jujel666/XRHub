//! Контекстне меню Провідника: підменю «Хаб» для файлів, папок і фону папки / робочого столу.
//!
//! Реєстрація — класичні дієслова в HKCU\Software\Classes (без прав адміністратора).
//! У Windows 11 вони показуються в «Показати більше параметрів» (Shift+F10); у Windows 10 — одразу.
//! Провідник запускає `hub.exe --ctx <дія> "<шлях>"` окремо для кожного виділеного файлу:
//! кожен запуск кладе запит у теку inbox і будить головний хаб іменованою подією,
//! а той збирає запити за ~0,3 с в один (так обробляється виділення кількох файлів).
use std::path::{Path, PathBuf};

/// (ключ, назва в меню, для чого: f — файли, d — папки, b — фон папки / робочий стіл)
pub const VERBS: &[(&str, &str, &str)] = &[
    ("ask", "Запитати ШІ…", "fdb"),
    ("summary", "Підсумувати", "fd"),
    ("agent", "Доручити AI-агенту…", "fdb"),
    ("copy", "Копіювати для чату ШІ", "fd"),
    ("module", "Додати до програм хабу", "fd"),
];

const EVENT: &str = "Local\\Hub-rs-inbox";
const ROOTS: [(&str, char, &str); 3] = [
    ("Software\\Classes\\*\\shell\\Hub", 'f', "%1"),
    ("Software\\Classes\\Directory\\shell\\Hub", 'd', "%1"),
    ("Software\\Classes\\Directory\\Background\\shell\\Hub", 'b', "%V"),
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_value(key: &str, name: Option<&str>, value: &str) -> bool {
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let (k, v) = (wide(key), wide(value));
    let n = name.map(wide);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), REG_SZ,
                        v.as_ptr().cast(), (v.len() * 2) as u32) == 0
    }
}

fn set_dword(key: &str, name: &str, value: u32) -> bool {
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD};
    let (k, n) = (wide(key), wide(name));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, (&value as *const u32).cast(), 4) == 0 }
}

fn delete_tree(key: &str) {
    use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr());
    }
}

/// Записати меню для цього hub.exe. Повторний виклик оновлює шлях (напр. після переїзду програми).
pub fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
    unregister();
    let mut ok = true;
    for (root, kind, arg) in ROOTS {
        ok &= set_value(root, Some("MUIVerb"), "Хаб");
        ok &= set_value(root, Some("Icon"), &format!("\"{exe}\",0"));
        ok &= set_value(root, Some("SubCommands"), "");
        for (i, (id, title, kinds)) in VERBS.iter().enumerate() {
            if !kinds.contains(kind) {
                continue;
            }
            let k = format!("{root}\\shell\\{:02}{id}", i + 1);
            ok &= set_value(&k, Some("MUIVerb"), title);
            if *id == "module" {
                ok &= set_dword(&k, "CommandFlags", 0x20); // ECF_SEPARATORBEFORE — лінія перед пунктом
            }
            ok &= set_value(&format!("{k}\\command"), None, &format!("\"{exe}\" --ctx {id} \"{arg}\""));
        }
    }
    notify_shell();
    if ok { Ok(()) } else { Err("Не вдалося записати меню в реєстр".into()) }
}

/// Як установщик поставив меню: "win11" (пакет MSIX), "classic", "none" або "" (не через установщик).
pub fn installer_mode() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(r"Software\Hub").as_ptr(), wide("ShellMenu").as_ptr(), RRF_RT_REG_SZ,
                     std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) == 0
    };
    if ok { String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]) } else { String::new() }
}

pub fn unregister() {
    for (root, _, _) in ROOTS {
        delete_tree(root);
    }
    notify_shell();
}

/// Меню зареєстроване саме на цей exe?
pub fn is_registered() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let Ok(exe) = std::env::current_exe() else { return false };
    let key = wide(&format!("{}\\shell\\01ask\\command", ROOTS[0].0));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(),
                     buf.as_mut_ptr().cast(), &mut size) == 0
    };
    ok && String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]).to_lowercase()
        .contains(&exe.display().to_string().to_lowercase())
}

fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

fn inbox() -> PathBuf {
    crate::config::data_dir().join("inbox")
}

/// Запуск із меню: покласти запит у чергу. Повертає true, якщо це був запуск із меню.
pub fn enqueue_from_args() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(i) = args.iter().position(|a| a == "--ctx") else { return false };
    let (Some(verb), Some(path)) = (args.get(i + 1), args.get(i + 2)) else { return true };
    let dir = inbox();
    let _ = std::fs::create_dir_all(&dir);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let _ = std::fs::write(dir.join(format!("{t}-{}.txt", std::process::id())), format!("{verb}\n{path}"));
    true
}

/// Розбудити головний хаб (з іншого процесу).
pub fn signal() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide(EVENT).as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}

/// Потік головного хаба: чекає на подію і віддає зібрані запити (дія, шляхи).
pub fn watch(deliver: impl Fn(String, Vec<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
        let ev = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(EVENT).as_ptr()) };
        let mut first = true; // запит, з яким запустили сам хаб, уже лежить у черзі
        loop {
            if !first {
                if ev.is_null() {
                    return;
                }
                unsafe { WaitForSingleObject(ev, INFINITE) };
            }
            first = false;
            std::thread::sleep(std::time::Duration::from_millis(350)); // решта виділених файлів
            let mut files: Vec<PathBuf> = std::fs::read_dir(inbox()).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
            files.sort();
            let mut verb = String::new();
            let mut paths = vec![];
            for f in files {
                if let Ok(t) = std::fs::read_to_string(&f) {
                    if let Some((v, p)) = t.split_once('\n') {
                        if verb.is_empty() {
                            verb = v.to_string();
                        }
                        let p = PathBuf::from(p.trim());
                        if v == verb && !paths.contains(&p) {
                            paths.push(p);
                        }
                    }
                }
                let _ = std::fs::remove_file(&f);
            }
            if !paths.is_empty() {
                deliver(verb, paths);
            }
        }
    });
}

const SKIP_DIRS: [&str; 8] = [".git", "target", "node_modules", "__pycache__", ".venv", "venv", "dist", "build"];
const MAX_TOTAL: usize = 60_000;

fn is_text(bytes: &[u8]) -> bool {
    !bytes.iter().take(8000).any(|&b| b == 0) && std::str::from_utf8(&bytes[..bytes.len().min(64_000)]).is_ok_or_cut()
}

trait CutOk {
    fn is_ok_or_cut(&self) -> bool;
}
impl CutOk for Result<&str, std::str::Utf8Error> {
    /// обрізаний посередині символу UTF-8 — теж текст
    fn is_ok_or_cut(&self) -> bool {
        match self {
            Ok(_) => true,
            Err(e) => e.error_len().is_none(),
        }
    }
}

fn human(n: u64) -> String {
    match n {
        0..1024 => format!("{n} Б"),
        1024..1_048_576 => format!("{:.1} КБ", n as f64 / 1024.0),
        _ => format!("{:.1} МБ", n as f64 / 1_048_576.0),
    }
}

fn listing(dir: &Path, depth: usize, prefix: &str, out: &mut String, count: &mut usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().to_lowercase()));
    for e in items {
        if *count >= 300 {
            out.push_str(&format!("{prefix}…\n"));
            return;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        if p.is_dir() {
            *count += 1;
            out.push_str(&format!("{prefix}{name}/\n"));
            if depth > 0 && !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with('.') {
                listing(&p, depth - 1, &format!("{prefix}  "), out, count);
            }
        } else {
            *count += 1;
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            out.push_str(&format!("{prefix}{name} ({})\n", human(size)));
        }
    }
}

/// Текст для моделі: вміст текстових файлів, список файлів у папках, опис інших файлів.
pub fn describe(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for p in paths {
        if out.len() >= MAX_TOTAL {
            out.push_str("\n[решту файлів пропущено — забагато тексту]\n");
            break;
        }
        if p.is_dir() {
            let mut l = String::new();
            let mut n = 0;
            listing(p, 2, "", &mut l, &mut n);
            out.push_str(&format!("Папка: {}\n```\n{l}```\n\n", p.display()));
            continue;
        }
        let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let bytes = std::fs::read(p).unwrap_or_default();
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !bytes.is_empty() && is_text(&bytes) {
            let room = MAX_TOTAL.saturating_sub(out.len()).max(2000);
            let mut text = String::from_utf8_lossy(&bytes).to_string();
            let cut = text.len() > room;
            if cut {
                let mut i = room;
                while !text.is_char_boundary(i) {
                    i -= 1;
                }
                text.truncate(i);
            }
            out.push_str(&format!("Файл: {}\n```{ext}\n{}\n```\n{}\n", p.display(), text.trim_end(),
                                  if cut { "[файл обрізано]\n" } else { "" }));
        } else {
            out.push_str(&format!("Файл: {} — {}, {} (не текстовий, вміст не додано)\n\n", p.display(),
                                  if ext.is_empty() { "без розширення".into() } else { format!(".{ext}") }, human(size)));
        }
    }
    out.trim_end().to_string()
}

/// Короткий підпис для заголовка: «file.txt», «file.txt і ще 2».
pub fn title(paths: &[PathBuf]) -> String {
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
    match paths.len() {
        0 => String::new(),
        1 => name(&paths[0]),
        n => format!("{} і ще {}", name(&paths[0]), n - 1),
    }
}

/// Запустити AI-агента у вікні консолі з завданням про ці файли.
pub fn run_agent(agent_dir: &str, task: &str, paths: &[PathBuf]) -> Result<(), String> {
    if agent_dir.is_empty() || !Path::new(agent_dir).join("agent.py").exists() {
        return Err("Вкажи папку AI-агента в налаштуваннях (Стан ПК)".into());
    }
    let files = paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("; ");
    let full = format!("{} Файли: {files}", task.trim());
    // у .cmd: лапки й % екрануються, переноси рядків — пробіли
    let safe = full.replace(['\r', '\n'], " ").replace('"', "'").replace('%', "%%");
    let script = format!(
        "@echo off\r\nchcp 65001 >nul\r\ntitle AI-агент\r\ncd /d \"{agent_dir}\"\r\nuv run --python 3.12 agent.py --task \"{safe}\"\r\necho.\r\npause\r\n"
    );
    let path = crate::config::data_dir().join("agent-task.cmd");
    // UTF-8 без BOM — cmd після chcp 65001 читає його правильно
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    std::process::Command::new("cmd").args(["/C", "start", "", &path.display().to_string()]).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn describe_text_and_dir() {
        let d = std::env::temp_dir().join("hub-ctx-test");
        let _ = std::fs::create_dir_all(d.join("sub"));
        std::fs::write(d.join("a.txt"), "привіт").unwrap();
        std::fs::write(d.join("b.bin"), [0u8, 1, 2, 3]).unwrap();
        let s = describe(&[d.join("a.txt"), d.join("b.bin"), d.clone()]);
        assert!(s.contains("привіт"));
        assert!(s.contains("не текстовий"));
        assert!(s.contains("sub/"));
        assert_eq!(title(&[d.join("a.txt"), d.join("b.bin")]), "a.txt і ще 1");
    }
}
