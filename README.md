# Пульт Likdom

Лёгкий десктопный лаунчер программ для Windows на чистом Rust. Все твои программы собраны по разделам, у каждой есть карточка с иконкой, описанием, пометкой «Требуется интернет» / «Без подключения к интернету», живым статусом «Запущена», своей шпаргалкой и кнопками «Запустить» и «Завершить полностью».

> **English:** Likdom Hub is a tiny native Windows app launcher written in pure Rust (`tao` + `wry` on the system WebView2). Apps are grouped into categories with icons, descriptions, internet-requirement badges, a live «running» status, personal notes, one-click launch and a safe «Quit completely» button. The release `.exe` is about 0.67 MB, opens no network ports and keeps all data in a local `apps.json`.

## Возможности

- Разделы в боковой панели: «Нейронки и ИИ», «Фото и PDF», «Браузеры и сеть», «Разработка и заметки», «Утилиты», «Папки и файлы» (быстрый вход в Документы, Загрузки и другие папки), с счётчиками.
- Поиск по названию, описанию и тегам задач (`апскейл`, `pdf`, `голос`…), горячая клавиша **Ctrl+K**, Enter запускает единственный результат.
- Метка у каждой программы: **«Требуется интернет»** или **«Без подключения к интернету»** (поле `offline` в `apps.json`) и фильтр «Без интернета».
- **Живой статус «Запущена»**: зелёная метка на карточке и в панели справа, обновляется каждые ~2,75 с (только пока окно видно) и сразу после запуска/закрытия; фильтр «Запущены» показывает только работающие программы.
- **«Завершить полностью»**: если программа запущена, рядом с «Запустить» появляется красная кнопка. После подтверждения Пульт сначала вежливо закрывает окна (`WM_CLOSE`), через ~0,4 с принудительно завершает все оставшиеся процессы этой программы (трей, фоновые и вспомогательные процессы Electron). Если какие-то процессы требуют прав администратора, Пульт скажет об этом.
- Сетка карточек с настоящими иконками программ; двойной клик или кнопка ▶ — запуск.
- Панель справа: описание, теги, заметки и шпаргалка с сохранением, путь с копированием, «Запустить», «Открыть папку», «Удалить».
- Добавление программ прямо из интерфейса («+ Добавить»).
- Тёмная тема в стиле Windows 11, никаких фоновых процессов и автозапуска.

## Технологии

- **Rust**, окно — [`tao`](https://crates.io/crates/tao), интерфейс — [`wry`](https://crates.io/crates/wry) поверх системного **Microsoft Edge WebView2** (встроен в Windows 10/11).
- HTML/CSS/JS интерфейса вшиты в `.exe` (`include_str!`), без Node.js, npm и Electron.
- `serde` / `serde_json` для `apps.json`, `winresource` для иконки приложения.
- Release-сборка: ~0.67 MB (`opt-level = "z"`, LTO, strip).

## Сборка

Нужны [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`) и Visual Studio Build Tools (C++).

```powershell
git clone https://github.com/<you>/likdom-hub.git
cd likdom-hub
cargo build --release
```

Готовый файл: `target\release\likdom-hub.exe`.

## Быстрый старт

```powershell
copy apps.example.json target\release\apps.json
.\target\release\likdom-hub.exe
```

Приложение читает `apps.json` и папку `icons\` **рядом с `likdom-hub.exe`**. Формат записи:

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

`offline: true` — программа работает без интернета («Без подключения к интернету»), `false` — «Требуется интернет».

`icon` — имя PNG-файла в `icons\` (только латиница, цифры, `.`, `_`, `-`). Если поле пустое, рисуется цветная буква-монограмма.

## Как определяется «Запущена»

Только WinAPI через FFI (`CreateToolhelp32Snapshot`, `Process32FirstW/NextW`, `QueryFullProcessImageNameW`) — без `tasklist`/PowerShell, консольные окна не мигают. Для каждой записи `apps.json` берётся процесс:

- `.exe` — имя файла и полный путь;
- `.lnk` — цель ярлыка через COM `IShellLinkW`; для ярлыков Microsoft Store/MSIX (у них нет пути к .exe) читается AUMID, и процесс ищется по пакету в `WindowsApps\<Имя>_…__<издатель>`;
- необязательное поле `"process"` — явное имя (`"WINWORD.EXE"`) или полный путь .exe. Нужно там, где ярлык указывает не на сам процесс (ярлыки Office, `wt.exe`, `git-bash.exe`). В `apps.example.json` поле не нужно.

Папки и документы никогда не «запущены». Общие хосты (`explorer.exe`, `cmd.exe`, `powershell.exe`, `pwsh.exe`, `python.exe`, `pythonw.exe`, `conhost.exe`, `wscript.exe`, `cscript.exe`, `mshta.exe`, `rundll32.exe`, `svchost.exe`, `msiexec.exe`, сам `likdom-hub.exe`) не отслеживаются, чтобы не подсвечивать чужие программы. Статус отдаётся как JSON по `http://likdom.localhost/status.json`: `{"<path>": {"running": true, "count": 3, "killable": true}}`.

## Безопасность

- Запуск программ — через WinAPI `ShellExecuteW` напрямую, без `cmd.exe` и без разбора строки оболочкой; путь проверяется на управляющие символы и существование файла.
- «Открыть папку» передаёт аргумент в `explorer.exe` через безопасное экранирование `Command::arg`.
- «Завершить полностью» принимает из интерфейса только `path`, который есть в `apps.json`; имя процесса из IPC не принимается. Защищены от принудительного закрытия `avp.exe`, `avpui.exe`, `kpm.exe` и всё из `%SystemRoot%`; свой процесс Пульт не трогает. Перед закрытием показывается подтверждение.
- Нет сетевых портов и сервера: интерфейс отдаётся через внутренний протокол WebView2.
- Навигация WebView ограничена адресом `http://likdom.localhost/` — внешние страницы не могут загрузиться и получить доступ к IPC; плюс строгая Content-Security-Policy.
- Иконки отдаются только из папки `icons\` с проверкой имени и пути (защита от path traversal).
- Все пользовательские поля экранируются перед выводом в HTML (защита от XSS).
- `apps.json` сохраняется атомарно (через временный файл).

## Лицензия

[MIT](LICENSE)
