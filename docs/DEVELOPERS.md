# Для разработчиков · For developers

[← На главную](../) · [Правила участия · Contributing](../CONTRIBUTING.md)

**In English:** build with `cargo build --release` (Rust `x86_64-pc-windows-msvc` and Visual Studio Build Tools), test with `cargo test --release`.

| | Панель управления | Типичный лаунчер на Electron |
|---|---|---|
| Размер программы | **около 1 МБ** | часто 150–250 МБ вместе с Chromium |
| Движок интерфейса | системный WebView2, уже есть в Windows 10/11 | свой Chromium в комплекте |
| Сеть | портов нет, телеметрии нет; только [проверка обновлений на GitHub](../README.md#приватность-и-сеть) | зависит от приложения |
| Запуск программ | напрямую через WinAPI `ShellExecuteW` | часто через оболочку |

## Сборка

Нужны [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`) и Visual Studio Build Tools (C++). Библиотека Visual C++ вшивается в `.exe` настройкой в `.cargo/config.toml`; если задаёте свою `RUSTFLAGS`, добавьте в неё `-C target-feature=+crt-static`.

```powershell
# GitHub
git clone https://github.com/xARSx/likdom-hub.git
# или зеркало на GitVerse
git clone https://gitverse.ru/Galadriel/likdom-hub.git
cd likdom-hub
cargo build --release
cargo test --release
copy apps.example.json target\release\apps.json
.\target\release\likdom-hub.exe
```

Приложение читает `apps.json` и папку `icons\` рядом с `likdom-hub.exe`.

## Формат apps.json

```json
{
  "name": "Блокнот",
  "category": "Разработка и заметки",
  "path": "C:\\Windows\\System32\\notepad.exe",
  "summary": "Простой текстовый редактор",
  "description": "Зачем эта программа",
  "keywords": ["текст", "заметки"],
  "offline": true,
  "notes": "",
  "icon": "notepad.png"
}
```

Необязательные поля:
- `process` — имя или полный путь процесса, если ярлык указывает не на сам процесс (например, `"WINWORD.EXE"`).
- `on_close` — что произойдёт, если закрыть программу (показывается в «Сейчас работает»).
- `does` — коротко, что делает программа.

`path` — `.exe`, `.lnk` или папка. `offline: true` — «Без подключения к интернету». `icon` — PNG в `icons\`.

## Как определяется «Запущена»

Только WinAPI (`CreateToolhelp32Snapshot`, `QueryFullProcessImageNameW`, `GetProcessTimes`, `K32GetProcessMemoryInfo`, `GetProcessIoCounters`) — без `tasklist` и PowerShell. Для `.exe` сверяются имя и полный путь; для `.lnk` цель читается через COM `IShellLinkW`; ярлыки Microsoft Store распознаются по идентификатору пакета. Статус отдаётся интерфейсу как JSON по `http://likdom.localhost/status.json`.

## Монитор ПК: откуда данные

Живые метрики — WinAPI и счётчики производительности PDH (`GetSystemTimes`, `GlobalMemoryStatusEx`, `GetSystemPowerStatus`, `CallNtPowerInformation`, `GPU Engine`, `PhysicalDisk`, `Network Interface`, `Thermal Zone Information`). Паспорт железа и проверка на майнеры — запросы WMI, реестр и WinAPI. Список программ — реестр, `PackageManager` для приложений Microsoft Store и ярлыки. Всё это идёт в фоновом потоке, без прав администратора; результат держится только в памяти. Единственная внешняя утилита — системная `powercfg.exe`: только она знает среднее время работы от батареи.

## Безопасность

- Запуск через `ShellExecuteW`, без `cmd.exe`; путь проверяется. «Запустить» и «Открыть папку» принимают только пути из `apps.json`.
- Обновления: адрес только из релизов этого репозитория на GitHub, SHA-256 и подпись ECDSA P-256 ключом разработчика (с v0.5.6).
- Всплывающие окна WebView2 запрещены.
- «Завершить полностью» принимает только путь, который есть в `apps.json`; имя процесса из интерфейса не принимается.
- Навигация WebView ограничена `http://likdom.localhost/`, строгая Content-Security-Policy, экранирование всех пользовательских полей.
- Иконки отдаются только из `icons\` с проверкой имени и пути.
- `apps.json` сохраняется атомарно.
- Завершить процесс из «Проверки на майнеры» можно только по PID из последнего списка подозрительных; Kaspersky (`avp.exe`, `avpui.exe`, `kpm.exe`) и файлы из `System32`/`SysWOW64` защищены.
- Статистика использования не пишется на диск.
- Нет сетевых портов, телеметрии и автозапуска.
