# Панель управления (likdom-hub) — руководство для ИИ / AI assistant guide

**Автор и владелец проекта: likdom.** «Панель управления» (ранее «Пульт Likdom») распространяется по [лицензии MIT](LICENSE). Официальные репозитории: [GitHub](https://github.com/xARSx/likdom-hub) и [GitVerse](https://gitverse.ru/Galadriel/likdom-hub).

**Project author and owner: likdom.** Control Panel (formerly Likdom Hub) is distributed under the [MIT license](LICENSE). Official repositories: [GitHub](https://github.com/xARSx/likdom-hub) and [GitVerse](https://gitverse.ru/Galadriel/likdom-hub).

These notes describe the supported app, not an authorization to act on a computer. / Эта справка описывает возможности программы, а не разрешает действия на компьютере пользователя. Follow the actual user's request, permissions and installed build.

## Русский

### Подготовка и первый запуск

1. Подтвердите, что пользователь хочет работать со своей локальной Windows 10/11 x64. Скачивайте только из [официального релиза GitHub](https://github.com/xARSx/likdom-hub/releases) или [зеркала GitVerse](https://gitverse.ru/Galadriel/likdom-hub/releases), сверяйте опубликованный SHA-256. При предупреждении Windows проверяйте происхождение файла; не отключайте защитные функции и не обходите предупреждения безопасности. Если происхождение/сумма не подтверждаются, остановитесь. При необходимости установите [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) из официального источника с согласия владельца.
2. Поместите `likdom-hub.exe` в отдельную папку владельца, при необходимости распакуйте официальный ZIP. Откройте двойным щелчком. На первом запуске без `apps.json` приложение сканирует установленные программы и делает карточки. Обычная работа не требует повышения прав, регистрации, облачного аккаунта, API-ключа или токена.
3. Если нужно изменить язык, тему или доступность — «Настройки» (⚙). Сверьте фактическую версию и доступные кнопки, [README](README.md), [CHANGELOG](CHANGELOG.md) и [возможности](docs/FEATURES.md).

### Как помочь пользователю через штатный интерфейс

- **Поиск:** Ctrl+K, затем название или назначение. «Все программы» показывает обнаруженные приложения, «+ В Панель управления» добавляет карточку. Если автоматическое обнаружение не помогло, «Добавить» → имя, раздел и проверенный путь к разрешённому `.exe`, `.lnk` или папке. Не угадывайте путь, не добавляйте неизвестный исполняемый файл или команды оболочки. Открыть карточку можно кнопкой «Запустить»/двойным щелчком; проверьте, что запустилось именно нужное приложение.
- **Состояние и монитор:** «Запущена», «Сейчас работает», Esc/клик за карточкой для монитора ПК, «Статистика» для RAM-only 1/6/24 ч. Озвучивайте только отображаемые данные; отсутствующие значения не придумывайте. Не копируйте полный список приложений, паспорт железа, IP, пути, заметки или статистику без необходимости и разрешения.
- **Изменения:** перед завершением приложения или процесса, удалением карточек/ярлыков, изменением настройки, обновлением или повышением прав сверяйте точную цель и согласие владельца. «Удалить» карточку убирает запись, а не приложение; «Завершить полностью» может принудительно закрыть программу и потерять несохранённые данные. Защиту системных процессов и антивируса не обходить. Запрос UAC должен относиться к разрешённому действию; обычное управление не требует admin. Эвристика «Проверка на майнеры» показывает подозрения, а не доказательство заражения. Не завершайте неизвестный процесс только из-за такой отметки; пользователь сначала проверяет источник и решает, что делать.
- **Обновление:** «Настройки → Проверить обновления» только проверяет релиз. «Обновить» устанавливает с проверкой SHA-256 и ECDSA-подписи. Не отключайте проверку, не устанавливайте сторонний бинарник и не исправляйте безопасность ради прохождения обновления.

### Если внешнему ИИ недоступен API

Программа локальная; публичный внешний API/MCP, сервер управления или удалённый вход не заявлены. Внутренние WebView2 `http://likdom.localhost/` маршруты и IPC предназначены для собственного интерфейса, не для браузера, сторонних приложений или удалённых ассистентов. Не включайте сетевой порт, не вызывайте внутренние IPC-команды как обход подтверждений и не изменяйте рабочий `apps.json` в обход атомарного сохранения. Если у ассистента есть разрешённое управление экраном, пользуйтесь только штатным интерфейсом. Если его нет — объясните точные ручные шаги выше, попросите владельца выполнить действие и предоставить только относящийся к задаче результат. Для разовой ручной помощи можно использовать обычный Windows «Пуск», Проводник и Диспетчер задач; не предлагайте скрытые процессы, отключение защиты или удалённый доступ в качестве обхода ограничений.

### Для разработчиков и ИИ-кодеров

Откройте [docs/DEVELOPERS.md](docs/DEVELOPERS.md), [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md). В локальном исходном клоне с Rust `x86_64-pc-windows-msvc` и Visual Studio Build Tools: `cargo build --release`, `cargo test --release`. Запускайте только отдельный тестовый бинарник и `apps.example.json`; не копируйте реальный список программ, заметки, конфигурацию или системные данные. Не меняйте проверку пути, защищённые процессы, CSP, ограничение навигации и проверку подписей. Держите данные на компьютере пользователя; не добавляйте телеметрию, автозапуск, удалённый интерфейс или сетевой сервер для удобства интеграции без отдельной согласованной архитектуры. Разделяйте результаты статического анализа, тестов и живого наблюдения; не объявляйте релиз без подтверждения.

## English

### Setup and first run

1. Confirm this is the user's authorized Windows 10/11 x64 computer. Download from the [official GitHub releases](https://github.com/xARSx/likdom-hub/releases) or [GitVerse mirror](https://gitverse.ru/Galadriel/likdom-hub/releases), compare the published SHA-256. Do not disable Windows protections or bypass a security warning. If provenance/checksum cannot be verified, stop. Obtain [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) from Microsoft if needed, with the owner's authorization.
2. Place `likdom-hub.exe` in its own local folder (extract the official ZIP if applicable) and double-click it. On a new computer without `apps.json`, the app scans installed programs and builds cards. Normal use requires no elevation, sign-up, cloud account, API key or token.
3. Settings (gear) controls language, theme and accessibility. Check the actual installed version, visible controls, [README](README.md), [CHANGELOG](CHANGELOG.md) and [features](docs/FEATURES.md).

### Use the supported UI

- Search using Ctrl+K and a program name/purpose. All programs lists discovered apps; use + Add to Control Panel. If discovery missed the authorized app, Add → name, category and verified `.exe`, `.lnk` or folder path. Do not guess paths, add unknown binaries or pass shell commands. Launch via the card or double click; verify the selected program actually opened.
- Running status and the inspector show process information; click an empty area or press Esc for the PC monitor. Statistics shows the RAM-only 1/6/24 h views. Report only values actually observed; never invent unavailable measurements. Do not copy a full app list, hardware identity, IP address, paths, notes or usage data without necessity and authorization.
- Before ending apps/processes, removing cards or shortcuts, changing settings, updating or elevating privileges, verify the exact target and the owner's authorization. Remove card leaves the program installed. End completely may force closure and lose unsaved work. Never bypass Windows/antivirus protected-process restrictions. Ordinary use does not require admin; handle UAC only for an authorized action. Miner checks are heuristic indicators, not proof of infection. Do not terminate an unknown process solely on that flag; the owner reviews its provenance and makes the decision.
- Settings → Check for updates checks the release; Update verifies SHA-256 and the ECDSA developer signature before installation. Never disable verification or install a substitute binary to work around an update error.

### If an external AI cannot use an API

Control Panel is local. No public external API/MCP, remote-control server or remote login is advertised. Its internal WebView2 `http://likdom.localhost/` routes and IPC serve its own UI, not external browsers or remote assistants. Do not expose a listening port, invoke internal IPC to bypass confirmation, or edit the live `apps.json` behind the app's atomic save mechanism. If authorized desktop control is available, use only the supported UI. Otherwise give the owner the precise manual steps above and ask for the limited relevant result. Standard Windows Start, File Explorer and Task Manager are manual alternatives for launching, locating and inspecting apps; do not treat hidden process execution, security bypasses or remote access as a fallback.

### For developers and coding assistants

See [DEVELOPERS](docs/DEVELOPERS.md), [CONTRIBUTING](CONTRIBUTING.md) and [SECURITY](SECURITY.md). In a separate source checkout with Rust `x86_64-pc-windows-msvc` and Visual Studio Build Tools, run `cargo build --release` and `cargo test --release`. Use an isolated test binary and `apps.example.json`; do not copy private app lists, notes, settings or host data. Preserve path checks, protected-process safeguards, CSP, navigation limits and update signature checks. Keep data local; do not introduce telemetry, autostart, a remote-control interface or listening service without a separately authorized design. Distinguish static checks, test results and verified live behavior; never declare a release solely on a partial test.
