# Пульт Likdom

Лёгкий десктопный лаунчер программ для Windows на чистом Rust. Все твои программы собраны по разделам, у каждой есть карточка с иконкой, описанием, пометкой «офлайн / онлайн», своей шпаргалкой и кнопкой запуска.

> **English:** Likdom Hub is a tiny native Windows app launcher written in pure Rust (`tao` + `wry` on the system WebView2). Apps are grouped into categories with icons, descriptions, offline/online badges, personal notes and one-click launch. The release `.exe` is about 0.64 MB, opens no network ports and keeps all data in a local `apps.json`.

## Возможности

- Разделы в боковой панели: «Нейронки и ИИ», «Фото и PDF», «Браузеры и сеть», «Разработка и заметки», «Утилиты», «Папки и файлы» (быстрый вход в Документы, Загрузки и другие папки), с счётчиками.
- Поиск по названию, описанию и тегам задач (`апскейл`, `pdf`, `голос`…), горячая клавиша **Ctrl+K**, Enter запускает единственный результат.
- Фильтр «Только офлайн».
- Сетка карточек с настоящими иконками программ; двойной клик или кнопка ▶ — запуск.
- Панель справа: описание, теги, заметки и шпаргалка с сохранением, путь с копированием, «Запустить», «Открыть папку», «Удалить».
- Добавление программ прямо из интерфейса («+ Добавить»).
- Тёмная тема в стиле Windows 11, никаких фоновых процессов и автозапуска.

## Технологии

- **Rust**, окно — [`tao`](https://crates.io/crates/tao), интерфейс — [`wry`](https://crates.io/crates/wry) поверх системного **Microsoft Edge WebView2** (встроен в Windows 10/11).
- HTML/CSS/JS интерфейса вшиты в `.exe` (`include_str!`), без Node.js, npm и Electron.
- `serde` / `serde_json` для `apps.json`, `winresource` для иконки приложения.
- Release-сборка: ~0.64 MB (`opt-level = "z"`, LTO, strip).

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

`icon` — имя PNG-файла в `icons\` (только латиница, цифры, `.`, `_`, `-`). Если поле пустое, рисуется цветная буква-монограмма.

## Безопасность

- Запуск программ — через WinAPI `ShellExecuteW` напрямую, без `cmd.exe` и без разбора строки оболочкой; путь проверяется на управляющие символы и существование файла.
- «Открыть папку» передаёт аргумент в `explorer.exe` через безопасное экранирование `Command::arg`.
- Нет сетевых портов и сервера: интерфейс отдаётся через внутренний протокол WebView2.
- Навигация WebView ограничена адресом `http://likdom.localhost/` — внешние страницы не могут загрузиться и получить доступ к IPC; плюс строгая Content-Security-Policy.
- Иконки отдаются только из папки `icons\` с проверкой имени и пути (защита от path traversal).
- Все пользовательские поля экранируются перед выводом в HTML (защита от XSS).
- `apps.json` сохраняется атомарно (через временный файл).

## Лицензия

[MIT](LICENSE)
