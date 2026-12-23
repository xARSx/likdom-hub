# Панель управления · Control Panel — лаунчер программ и монитор ПК для Windows

**Русский** · [English](#english)

**Все программы под рукой — и весь компьютер как на ладони.** «Панель управления» (она же «Пульт Likdom») собирает ваши программы в одно окно, показывает, какие из них сейчас работают, и закрывает их полностью одной кнопкой. А если ничего не выбрано, справа открывается монитор компьютера: нагрузка, паспорт железа, батарея в ваттах, температура и проверка на майнеры.

Один файл около 1 МБ. Без установки, без рекламы, без телеметрии. Бесплатно, с открытым кодом.

**Скачать v0.5.16:** [GitHub](https://github.com/xARSx/likdom-hub/releases/tag/v0.5.16) · [GitVerse](https://gitverse.ru/Galadriel/likdom-hub/releases/tag/v0.5.16) — [что нового](CHANGELOG.md)

![Панель управления · Control Panel — интерфейс](docs/screenshot.png)

## Чем хороша

- **Работает сразу.** При первом запуске сама находит установленные программы и раскладывает их по разделам. Новый ярлык на рабочем столе сам становится карточкой.
- **Видно, что запущено.** Зелёная метка на карточке, сколько памяти и процессора занимает программа, сколько она уже работает.
- **Закрывает до конца.** Вместе с фоновыми процессами и значком у часов — сначала вежливо, потом принудительно.
- **Находит даже с опечаткой в раскладке.** «Обсидиан», `j,cblbfy` и «オブシディアン» приведут к Obsidian.
- **Честный монитор ПК.** Если Windows не отдаёт какое-то значение, так и написано. Ничего не выдумывается, замер и оценка подписаны.
- **Батарея в ваттах.** Сколько уходит прямо сейчас, сколько приходит от зарядки, износ и число циклов.
- **Маленькая и самостоятельная.** Написана на Rust, использует системный WebView2, а не свой браузер в комплекте. Не запускает PowerShell и скрипты: сведения берёт у Windows напрямую.
- **Уважает приватность.** Ваш список, заметки и статистика не покидают компьютер. В интернет выходит только за обновлением.
- **Обновления с подписью.** Файл ставится, только если совпали контрольная сумма и подпись разработчика.
- **Для всех.** 9 языков, светлая, тёмная и контрастные темы, крупный текст, режимы цветовосприятия.

| | Панель управления | Типичный лаунчер на Electron |
|---|---|---|
| Размер программы | **около 1 МБ** | часто 150–250 МБ вместе с Chromium |
| Движок интерфейса | системный WebView2, уже есть в Windows 10/11 | свой Chromium в комплекте |
| Сеть | портов нет, телеметрии нет; только [проверка обновлений на GitHub](#приватность-и-сеть) | зависит от приложения |
| Запуск программ | напрямую через WinAPI `ShellExecuteW` | часто через оболочку |

**Что нужно:** Windows 10 или 11 (64-бит) и Microsoft Edge WebView2 Runtime — в современных Windows он уже есть. Права администратора не нужны.

## Возможности

### Запуск и порядок
- Разделы слева со счётчиками; названия и состав разделов — ваши.
- Поиск по названию, описанию и тегам, **Ctrl+K**. Понимает транслитерацию, другую раскладку, похожее звучание и названия на 9 языках.
- Порядок карточек: А–Я, Я–А, недавно добавленные, самые популярные, недавно запущенные.
- Настоящие иконки программ. Двойной клик или ▶ — запуск.
- У каждой программы — описание, ваши заметки, путь, «Запустить», «Открыть папку», «Удалить».
- Метки **«Требуется интернет»** и **«Без подключения к интернету»**, фильтры «Без интернета» и «Запущены».
- Если программу удалили или перенесли, карточка об этом скажет.

### Живой статус
- Метка **«Запущена»** обновляется каждые ~2,75 с, только пока окно видно.
- Панель **«Сейчас работает»**: время запуска, память, число процессов, загрузка процессора, работа с диском, есть ли окно.
- **Влияние на питание** — уровень, как в Диспетчере задач. Точные ватты на программу Windows не отдаёт, поэтому их нет.
- Подсказка **«Если закрыть»** — что случится с программой.

### Закрыть полностью
- Крестик **×** в правом верхнем углу карточки закрывает запущенную программу сразу. Кнопка ▶ при наведении появляется внизу справа, поэтому они не перекрываются.
- Кнопка **«Завершить полностью»** в правой панели спрашивает подтверждение.
- Сначала окна закрываются вежливо (`WM_CLOSE`), затем оставшиеся процессы программы завершаются принудительно — включая фоновые и трей.
- Если программа запущена от имени администратора, Панель управления один раз показывает окно UAC и после «Да» закрывает её через системный `taskkill.exe` (только числовые PID). «Нет» — «Отменено в окне прав администратора».
- Защищены от закрытия антивирус и менеджер паролей Kaspersky (`avp.exe`, `avpui.exe`, `kpm.exe`), системные программы Windows, общие хосты (`explorer.exe`, `cmd.exe`, `python.exe` и др.) и сама Панель управления.

### Монитор ПК и «паспорт железа»
Клик по пустому месту (или **Esc**) — и справа вместо карточки программы открывается **монитор компьютера в стиле Диспетчера задач**:
- **Нагрузка в реальном времени** (каждые ~2 с и только пока панель на экране): процессор (% и текущая частота), память (занято / всего), видеокарта (как в Диспетчере задач — по движкам GPU), диск (занятость, чтение/запись), сеть (↓/↑ по активному адаптеру), время работы ПК.
- **Паспорт железа**: точная модель процессора, ядра/потоки, базовая частота и кэш; **каждая планка памяти отдельно** (слот, объём, DDR-тип, SO-DIMM/DIMM, паспортная и фактическая частота, производитель, партномер, сколько слотов занято); видеокарта, видеопамять и драйвер; сетевые адаптеры (Wi-Fi/Ethernet/VPN, скорость связи, IP, сигнал Wi-Fi); накопители.
- **Батарея и питание**: заряд и состояние (от сети / заряжается / от батареи), сколько осталось — **с честными пометками «замер» и «оценка»** (оценка Windows, расчёт по текущему разряду, оценка Windows по истории для полного заряда), модель, производитель, химия, паспортная и текущая ёмкость, износ, циклы заряда, схема питания, режим экономии. Мощность блока питания Windows не сообщает — Панель управления так и пишет.
- **Температура и охлаждение**: реальные датчики ACPI и тепловое ограничение частоты. Если Windows/BIOS не отдают обороты вентилятора или температуру ядер без драйвера администратора — Панель управления прямо говорит об этом и **никогда не выдумывает значения**.
- **Проверка на майнеры**: эвристический просмотр **всех** процессов — известные имена майнеров (xmrig, t-rex, lolminer, nbminer и др.), системные имена (svchost, lsass, explorer…) вне папки Windows, признаки майнинга в командной строке (stratum+tcp, --donate-level, randomx, kawpow…), скрытые процессы с высокой нагрузкой из Temp/Downloads/AppData. Подозрительный процесс можно завершить кнопкой (с запросом UAC при необходимости); Kaspersky и системные файлы Windows не трогаются никогда. Это дополнение к антивирусу, а не замена.

### Статистика за 24 часа — без записи на диск
Кнопка **Статистика** в шапке: доля времени по программам и по разделам (полосы и «31% Claude · 25% ChatGPT · 20% Grok…»), общее время, число запусков, сколько программа работала с окном и сколько в фоне. Вкладки **1 ч / 6 ч / 24 ч**.
- Всё хранится **только в оперативной памяти**, пока открыта Панель управления; **никаких файлов истории**.
- Для уже запущенных программ время сразу берётся из времени старта процесса в Windows (в пределах 24 ч), поэтому цифры есть с первой секунды; закрытые за это время программы тоже учитываются.

### Все установленные программы
Кнопка **Все программы** открывает полный список: программы из реестра Windows, приложения Microsoft Store, меню «Пуск» и рабочий стол, веб-приложения Chrome и Edge. Есть поиск, издатель и версия. Видно, что уже добавлено, а кнопка **+ В Панель управления** добавляет программу в один клик.

### Настройки: язык, темы, доступность
Кнопка **⚙ Настройки** в шапке (и внизу слева) открывает одно окно:
- **9 языков**: Русский, English, Español, 中文 (简体), Deutsch, Français, 日本語, Türkçe, فارسی (справа налево). Названия разделов переводятся, а ключи разделов в `apps.json` остаются прежними.
- **Темы**: тёмная, светлая, высокий контраст (тёмная), высокий контраст (светлая).
- **Масштаб текста**: 100%, 115%, 130%, 150%.
- **Цветовосприятие**: обычное, красно-зелёный, сине-жёлтый, монохром.
- **Дополнительно**: усиленные рамки и фокус, облегчённое чтение, убрать анимации.
- Любая тема сочетается с любыми настройками зрения. Всё хранится локально и применяется сразу, без мигания. «Сбросить к стандарту» возвращает исходный вид.

## English

**All your apps at hand — and the whole PC at a glance.** **Control Panel** (`likdom-hub`, also known as Likdom Hub) keeps your programs in one window, shows which of them are running and closes them completely with one click. When nothing is selected, the right side becomes a PC monitor: live load, a full hardware passport, battery power in watts, temperature and a crypto-miner check.

A single file of about 1 MB. No installation, no ads, no telemetry. Free and open source.

**Download v0.5.16:** [GitHub](https://github.com/xARSx/likdom-hub/releases/tag/v0.5.16) · [GitVerse](https://gitverse.ru/Galadriel/likdom-hub/releases/tag/v0.5.16) — [what’s new](CHANGELOG.md)

### Why you may like it

- **Works right away.** On first start it finds your installed programs and sorts them into sections. A new desktop shortcut becomes a card by itself.
- **Shows what is running.** A green mark on the card, plus memory, CPU and how long the program has been running.
- **Really closes programs.** Background processes and tray icons included: politely first, then by force.
- **Finds things despite typos of layout.** Transliteration, phonetics, wrong keyboard layout and native names in 9 languages all work.
- **An honest PC monitor.** If Windows does not report a value, the app says so. Nothing is invented; measured and estimated values are labelled.
- **Battery in watts.** Current drain or charging power, wear and charge cycles.
- **Small and self-contained.** Written in Rust on top of the system WebView2, with no bundled browser. It does not start PowerShell or scripts; it asks Windows directly.
- **Respects your privacy.** Your list, notes and statistics stay on the computer. It goes online only for updates.
- **Signed updates.** A file is installed only if both the checksum and the developer’s signature match.
- **For everyone.** 9 languages (including right-to-left Persian), light, dark and high-contrast themes, larger text, colour-vision modes.

### Features

- **Launcher:** your own sections, real program icons, descriptions and notes, five sort orders, “needs internet” and “works offline” labels, a warning when a program was removed or moved.
- **Live status:** start time, memory, processes, CPU, disk activity and power impact of each running program.
- **End completely:** works for programs running as administrator too, after one UAC prompt. Windows components and Kaspersky are protected from being closed.
- **PC monitor:** CPU, RAM, GPU, disk and network load, uptime.
- **Hardware passport:** CPU, every RAM stick, graphics card, monitors, motherboard, BIOS, drives, network adapters, audio, camera, Bluetooth, keyboard and mouse.
- **Battery and cooling:** power in watts, time left, capacity, wear, cycles, ACPI temperature sensors, thermal throttling, cooling policy.
- **Miner check:** a heuristic look at all processes. It complements antivirus software and does not replace it.
- **24-hour statistics:** which programs you used and for how long, kept only in memory.
- **All programs:** registry, Microsoft Store, Start menu, desktop shortcuts, Chrome and Edge web apps in one searchable list.

**Requirements:** Windows 10 or 11 (64-bit) with the Microsoft Edge WebView2 Runtime, already included in current Windows. No administrator rights needed. No autostart.

**Privacy.** The app stores its list, icons, shortcut copies and settings locally. It contacts GitHub only to check the latest release (15 seconds after start, every 6 hours, or when you press “Check for updates”) and to download an update after you press “Update”. GitHub sees ordinary connection data such as your IP address. Windows and WebView2 may make requests of their own.

**Build:** `cargo build --release` with Rust (`x86_64-pc-windows-msvc`) and Visual Studio Build Tools. For AI assistants: [llms.txt](llms.txt).

## Сборка

Нужны [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`) и Visual Studio Build Tools (C++).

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

## Приватность и сеть

**Что Пульт хранит на компьютере**
- Список программ и ваши заметки — в `apps.json`, иконки — в `icons\`, копии ярлыков — в `shortcuts\`. Всё это лежит рядом с программой.
- Язык, тему и настройки зрения — в профиле WebView2 (`%LOCALAPPDATA%\LikdomHub`).
- Статистику за 24 часа — только в оперативной памяти. После закрытия она исчезает.

**Когда Пульт выходит в интернет**
- Проверка обновлений: через 15 секунд после запуска, потом раз в 6 часов (после ошибки — через 2 минуты) и по кнопке «Проверить обновления». Пульт запрашивает у `api.github.com` сведения о последнем выпуске. Сама проверка ничего не скачивает и не устанавливает.
- Кнопка «Обновить»: скачивает с GitHub программу и подпись, сверяет SHA-256 и подпись и только потом заменяет файл.

Список программ, заметки и статистику Пульт никуда не отправляет. GitHub, как любой сайт, видит обычные данные соединения, например IP-адрес. Windows и WebView2 — отдельные компоненты Microsoft, за их собственные запросы Пульт не отвечает.

## Поддержать проект · Support

Пульт бесплатный и с открытым кодом. Если он вам пригодился и хочется поддержать развитие — любая сумма по ссылке: <https://pay.cloudtips.ru/p/c30a0410> (CloudTips, карта или СБП).

The app is free and open source. If it helps you, you can support further development (any amount): <https://pay.cloudtips.ru/p/c30a0410>

## Лицензия

[MIT](LICENSE)

## Участие в проекте · Community

- [Правила участия · Contributing](CONTRIBUTING.md)
- [Политика безопасности · Security Policy](SECURITY.md) — как приватно сообщить об уязвимости
- [Кодекс поведения · Code of Conduct](CODE_OF_CONDUCT.md)
- [Лицензия · License (MIT)](LICENSE)
- [llms.txt](llms.txt) — краткая карточка проекта для ИИ-ассистентов и ИИ-поисковиков · short project card for AI assistants

Зеркало репозитория на GitVerse: <https://gitverse.ru/Galadriel/likdom-hub>

---

<sub>Powered by likdom</sub>
