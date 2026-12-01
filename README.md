# Хаб

Одне вікно за гарячою клавішею для Windows 10/11:

- **лаунчер** (Ctrl+Space): програми з меню «Пуск», калькулятор, `?питання` до локальної моделі;
- **стан ПК**: CPU, RAM, відеокарта, модель у LM Studio, AI-агент, голосовий ввід;
- **швидкий доступ**: іконки трею Windows, Wi-Fi, Bluetooth, гама дисплея, ігровий режим, заряд мишки AJ159;
- **мої програми**: керування іншими програмами (запуск, закриття, власні дії);
- **дії з текстом** (Ctrl+Shift+Space): виправити, перекласти, скоротити виділений текст у будь-якій програмі;
- **меню Провідника «Хаб»**: правий клік по файлу, папці чи робочому столу: запитати ШІ, підсумувати,
  доручити AI-агенту, скопіювати для чату ШІ, додати до програм хабу.

Усе працює локально, без телеметрії ([PRIVACY.md](PRIVACY.md)).

## Встановлення

Запусти `dist\hub-setup-<версія>.exe`. Права адміністратора не потрібні; програма ставиться в
`%LOCALAPPDATA%\Programs\Hub`, налаштування лежать у `%APPDATA%\Hub\hub.json`.

> У Windows 11 класичні пункти контекстного меню показуються в «Показати більше параметрів» (або Shift+F10).

## Розробка

Потрібно: [Rust](https://rustup.rs) (stable, MSVC), Python 3, для установщика — Inno Setup 6
(`winget install JRSoftware.InnoSetup`).

```powershell
cargo run --release              # запустити з вихідного коду
cargo test --release             # тести
powershell -ExecutionPolicy Bypass -File installer\build.ps1   # зібрати dist\hub-setup-<версія>.exe
```

Корисні ключі запуску: `--show [запит]`, `--settings [сторінка]`, `--text "текст"`,
`--ctx <ask|summary|agent|copy|module> <шлях>`, `--register-shell`, `--unregister-shell`,
`--export-icon <файл.ico>`.

Щоб перевірити зміни, не чіпаючи свої налаштування, поклади поруч із `hub.exe` файл `hub.json`: тоді
програма бере налаштування з цієї теки, а не з `%APPDATA%\Hub` (портативний режим).

### Як випустити нову версію

1. Зміни `version` у `Cargo.toml` (лише там: звідти вона йде в exe, установщик і назву файлу).
2. Додай розділ у `CHANGELOG.md`.
3. `installer\build.ps1` → `dist\hub-setup-<версія>.exe` (перелік сторонніх ліцензій оновлюється сам).
4. `git commit`, `git tag v<версія>`.

### Структура

| Файл | Що всередині |
|---|---|
| `src/main.rs` | вікно, лаунчер, головний екран, дії з текстом, трей, гарячі клавіші |
| `src/settings.rs` | вікно налаштувань (сторінки) |
| `src/config.rs` | налаштування (`hub.json`), автозапуск |
| `src/theme.rs`, `src/widgets.rs`, `src/effects.rs` | вигляд: кольори, елементи керування, акрил |
| `src/shell.rs` | іконки трею, Wi-Fi/Bluetooth, заряд мишки |
| `src/ctxmenu.rs` | меню Провідника, черга запитів, підготовка файлів для ШІ, запуск агента |
| `src/modules.rs` | «Мої програми» |
| `src/llm.rs` | запити до OpenAI-сумісного сервера (LM Studio) |
| `src/sysmon.rs` | стан ПК (фоновий потік) |
| `src/gamma.rs` | гама/контраст дисплея |
| `src/apps.rs`, `src/calc.rs`, `src/clip.rs`, `src/icon.rs` | індекс програм, калькулятор, буфер обміну, піктограма |
| `build.rs` | піктограма й відомості про версію в exe |
| `installer/` | установщик (`hub.iss`, `build.ps1`, умови `LICENSE-SETUP.txt`) |
| `tools/third_party.py` | генератор `THIRD-PARTY-NOTICES.txt` |

## Ліцензія

На твій вибір [MIT](LICENSE-MIT) або [Apache-2.0](LICENSE-APACHE). Сторонні компоненти:
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
