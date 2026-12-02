//! Розширення Провідника Windows 11: підменю «Хаб» у новому контекстному меню.
//!
//! Windows 11 показує в короткому меню лише команди з пакетів MSIX (IExplorerCommand). Ця DLL реєструється
//! пакетом `hub-shell.msix` (installer/msix) і на кожен пункт запускає `hub.exe --ctx <дія> "<шлях>"` із тієї ж теки:
//! далі все робить хаб (див. src/ctxmenu.rs). Пункти тут мають збігатися з `ctxmenu::VERBS`.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::core::{implement, GUID, HRESULT, HSTRING, PWSTR};
use windows_core::BOOL;
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_NOTIMPL, HMODULE, S_FALSE, S_OK};
use windows::Win32::System::Com::{IBindCtx, IClassFactory, IClassFactory_Impl, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray, SHStrDupW,
    ECF_DEFAULT, ECF_HASSUBCOMMANDS, ECF_SEPARATORBEFORE, ECS_ENABLED, SIGDN_FILESYSPATH,
};
use windows_core::{Interface, Ref, IUnknown};

/// CLSID команди «Хаб» — той самий у installer/msix/AppxManifest.xml.
pub const CLSID_HUB: GUID = GUID::from_u128(0x5c2a9e41_7d3b_4f8a_b6e1_0a9c3d7e2f15);

static MODULE: AtomicIsize = AtomicIsize::new(0);
static LOCKS: AtomicU32 = AtomicU32::new(0);

/// (дія, назва, лінія перед пунктом)
const VERBS: &[(&str, &str, bool)] = &[
    ("ask", "Запитати ШІ…", false),
    ("summary", "Підсумувати", false),
    ("agent", "Доручити AI-агенту…", false),
    ("copy", "Копіювати для чату ШІ", false),
    ("module", "Додати до програм хабу", true),
];

fn hub_exe() -> std::path::PathBuf {
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(MODULE.load(Ordering::Relaxed) as *mut c_void)), &mut buf) } as usize;
    let dll = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    dll.with_file_name("hub.exe")
}

fn dup(s: &str) -> windows::core::Result<PWSTR> {
    unsafe { SHStrDupW(&HSTRING::from(s)) }
}

fn paths(items: Ref<IShellItemArray>) -> Vec<String> {
    let mut out = vec![];
    let Some(arr) = items.as_ref() else { return out };
    unsafe {
        let n = arr.GetCount().unwrap_or(0);
        for i in 0..n {
            if let Ok(it) = arr.GetItemAt(i) {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                    out.push(p.to_string().unwrap_or_default());
                    CoTaskMemFree(Some(p.0 as *const c_void));
                }
            }
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

/// Корінь «Хаб» (verb = None) або один із пунктів.
#[implement(IExplorerCommand)]
struct Command {
    verb: Option<usize>,
}

impl IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
        dup(match self.verb {
            None => "Хаб",
            Some(i) => VERBS[i].1,
        })
    }
    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
        dup(&format!("{},0", hub_exe().display()))
    }
    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
        Ok(match self.verb {
            None => CLSID_HUB,
            Some(i) => GUID::from_u128(CLSID_HUB.to_u128() + 1 + i as u128),
        })
    }
    fn GetState(&self, _items: Ref<IShellItemArray>, _slow: BOOL) -> windows::core::Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }
    fn Invoke(&self, items: Ref<IShellItemArray>, _ctx: Ref<IBindCtx>) -> windows::core::Result<()> {
        let Some(i) = self.verb else { return Ok(()) };
        let exe = hub_exe();
        // хаб сам збирає кілька файлів в один запит (черга inbox), тож запускаємо його для кожного шляху
        for p in paths(items) {
            let _ = std::process::Command::new(&exe).args(["--ctx", VERBS[i].0, &p]).spawn();
        }
        Ok(())
    }
    fn GetFlags(&self) -> windows::core::Result<u32> {
        Ok(match self.verb {
            None => ECF_HASSUBCOMMANDS.0 as u32,
            Some(i) if VERBS[i].2 => ECF_SEPARATORBEFORE.0 as u32,
            Some(_) => ECF_DEFAULT.0 as u32,
        })
    }
    fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
        if self.verb.is_some() {
            return Err(E_NOTIMPL.into());
        }
        Ok(SubCommands { pos: AtomicU32::new(0) }.into())
    }
}

#[implement(IEnumExplorerCommand)]
struct SubCommands {
    pos: AtomicU32,
}

impl IEnumExplorerCommand_Impl for SubCommands_Impl {
    fn Next(&self, celt: u32, out: *mut Option<IExplorerCommand>, fetched: *mut u32) -> HRESULT {
        let mut n = 0u32;
        while n < celt {
            let i = self.pos.load(Ordering::Relaxed) as usize;
            if i >= VERBS.len() {
                break;
            }
            let c: IExplorerCommand = Command { verb: Some(i) }.into();
            unsafe { out.add(n as usize).write(Some(c)) };
            self.pos.store(i as u32 + 1, Ordering::Relaxed);
            n += 1;
        }
        if !fetched.is_null() {
            unsafe { *fetched = n };
        }
        if n == celt { S_OK } else { S_FALSE }
    }
    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        self.pos.fetch_add(celt, Ordering::Relaxed);
        Ok(())
    }
    fn Reset(&self) -> windows::core::Result<()> {
        self.pos.store(0, Ordering::Relaxed);
        Ok(())
    }
    fn Clone(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Ok(SubCommands { pos: AtomicU32::new(self.pos.load(Ordering::Relaxed)) }.into())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> windows::core::Result<()> {
        if outer.is_some() {
            return Err(windows::Win32::Foundation::CLASS_E_NOAGGREGATION.into());
        }
        let c: IExplorerCommand = Command { verb: None }.into();
        unsafe { c.query(riid, ppv).ok() }
    }
    fn LockServer(&self, lock: BOOL) -> windows::core::Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::Relaxed);
        } else {
            LOCKS.fetch_sub(1, Ordering::Relaxed);
        }
        Ok(())
    }
}

#[no_mangle]
extern "system" fn DllMain(module: HMODULE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as isize, Ordering::Relaxed);
    }
    true.into()
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if clsid.is_null() || *clsid != CLSID_HUB {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let f: IClassFactory = Factory.into();
    f.query(riid, ppv)
}

#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LOCKS.load(Ordering::Relaxed) == 0 { S_OK } else { S_FALSE }
}
