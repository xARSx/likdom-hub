<!-- Эта страница для GitVerse. README.md показывает GitHub (кнопка EXE), .gitverse/README.md показывает GitVerse (кнопка ZIP). Текст менять в обоих. -->
<div align="center">

<img src="../docs/logo.png" width="104" alt="Значок программы">

# Панель управления · Control Panel

**Все ваши программы в одном окне**

Видно, что сейчас работает, а лишнее закрывается целиком одной кнопкой.<br>Рядом живой монитор компьютера: нагрузка, память, батарея в ваттах.

<a href="https://gitverse.ru/Galadriel/likdom-hub/releases/latest/download/likdom-hub.zip"><img src="../docs/download-zip-ru.png" width="400" alt="Скачать для Windows: архив ZIP, 0,5 МБ, бесплатно"></a>

Windows 10 и 11 · без установки · без рекламы · 9 языков

[Download in English](#english) · [Что нового](../CHANGELOG.md) · [Все версии](https://gitverse.ru/Galadriel/likdom-hub/releases)

<img src="../docs/screenshot.png" alt="Окно программы: карточки с настоящими иконками, зелёные метки у запущенных программ и монитор компьютера справа">

</div>

## Как начать

1. **Скачайте.** Нажмите синюю кнопку выше. Придёт небольшой архив ZIP.
2. **Распакуйте его в отдельную папку.** Нажмите на архив правой кнопкой, выберите «Извлечь все» и укажите, например, папку «Панель управления» в «Документах». Там программа будет хранить список и настройки карточек.
3. **Откройте `likdom-hub.exe` двойным щелчком.** Второй файл, `.sig`, это подпись разработчика, открывать его не нужно. Программа сама найдёт всё, что у вас установлено, и разложит по разделам.

> **Windows показала предупреждение безопасности?** Сверьте SHA-256 файла с опубликованной суммой официального выпуска и убедитесь в его происхождении. Если происхождение или сумма не подтверждаются, не запускайте файл. Не отключайте защитные функции Windows и антивирус.

## Чем она удобна

| Закрывает программу целиком | Показывает, куда ушло время |
|:---:|:---:|
| <img src="../docs/program.png" width="420" alt="Карточка запущенной программы: сколько работает, сколько занимает памяти, кнопка «Завершить полностью»"> | <img src="../docs/stats.png" width="420" alt="Статистика за 24 часа: доля времени по программам"> |

- **Сама собирает список.** Искать и добавлять программы вручную не нужно. Новый ярлык на рабочем столе тоже сам становится карточкой.
- **Закрывает до конца.** Вместе с фоновыми процессами и значком у часов. Сначала просит закрыться вежливо, потом закрывает принудительно.
- **Находит с любой раскладки.** Наберите «обсидиан» или `j,cblbfy`, и найдётся Obsidian.
- **Рассказывает о компьютере.** Процессор, память, видеокарта, диск, сеть, температура, износ батареи и точный список железа. Если Windows чего-то не сообщает, так и написано.
- **Проверяет на майнеры.** Ищет признаки скрытой добычи криптовалюты. Это помощь антивирусу, а не замена.
- **Подстраивается под вас.** Светлая, тёмная и контрастные темы, крупный текст, режимы цветовосприятия.
- **Не мешает.** Весит около 1 МБ, сама в автозапуск не встаёт, а свёрнутое окно перестаёт рисовать и опрашивать программы.

[Все возможности подробно](../docs/FEATURES.md)

## Частые вопросы

**Это правда бесплатно?** Да. Рекламы и платных функций нет, исходный код открыт.

**Как понять, что файл настоящий?** Скачивайте его только отсюда. На [странице выпусков](https://gitverse.ru/Galadriel/likdom-hub/releases) указана контрольная сумма SHA-256, по ней архив можно сверить.

**Нужны ли права администратора?** Нет. Windows спросит разрешение, только если вы закрываете программу, которая сама запущена от имени администратора.

**Как обновить?** Когда выйдет новая версия, в окне появится кнопка «Обновить». Список и заметки сохранятся. Файл ставится, только если совпали контрольная сумма и подпись разработчика.

**Как удалить?** Закройте программу и удалите её папку. Настройки вида лежат отдельно, в `%LOCALAPPDATA%\LikdomHub`, эту папку тоже можно удалить.

**Не открывается?** Нужны 64-битная Windows 10 или 11 и Microsoft Edge WebView2. В современных Windows он уже есть, а если нет, его можно взять [на сайте Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/).

## Приватность и сеть

**Что программа хранит на компьютере**
- Список программ и ваши заметки — в `apps.json`, иконки — в `icons\`, копии ярлыков — в `shortcuts\`. Всё это лежит в её папке.
- Язык, тему и настройки зрения — в профиле WebView2 (`%LOCALAPPDATA%\LikdomHub`).
- Статистику за 24 часа — только в оперативной памяти. После закрытия она исчезает.

**Когда программа выходит в интернет**
- Проверка обновлений: через 15 секунд после запуска, потом раз в 6 часов (после ошибки — через 2 минуты) и по кнопке «Проверить обновления». Она запрашивает у `api.github.com` сведения о последнем выпуске. Сама проверка ничего не скачивает и не устанавливает.
- Кнопка «Обновить»: скачивает с GitHub новый файл и подпись, сверяет SHA-256 и подпись и только потом заменяет файл.

Список программ, заметки и статистика никуда не отправляются. GitHub, как любой сайт, видит обычные данные соединения, например IP-адрес. Windows и WebView2 — отдельные компоненты Microsoft, за их собственные запросы программа не отвечает.

## English

<div align="center">

**All your apps in one window**

See what is running and close it completely with one click.<br>With a live PC monitor: load, memory, battery power in watts.

<a href="https://gitverse.ru/Galadriel/likdom-hub/releases/latest/download/likdom-hub.zip"><img src="../docs/download-zip-en.png" width="400" alt="Download for Windows: ZIP archive, 0.5 MB, free"></a>

Windows 10 and 11 · no installation · no ads · 9 languages

<img src="../docs/screenshot-en.png" alt="The app window: cards with real icons, green marks on running programs and a PC monitor on the right">

</div>

### Getting started

1. **Download.** Press the blue button above. You get a small ZIP archive.
2. **Extract it into a folder of its own.** Right-click the archive, choose “Extract All” and pick, for example, a “Control Panel” folder in Documents. The app keeps its list there.
3. **Double-click `likdom-hub.exe`.** The `.sig` file is the developer’s signature, you do not need to open it. The app finds your installed programs and sorts them into sections. The language is under “Настройки” (the gear button).

> **Windows shows a security warning?** Verify the file against the official release SHA-256 and its source. If provenance or the checksum cannot be verified, do not run it. Do not disable Windows protection or antivirus.

### Why you may like it

- **Builds the list itself.** No need to add programs by hand. A new desktop shortcut becomes a card too.
- **Really closes programs.** Background processes and tray icons included: politely first, then by force.
- **Finds things in the wrong keyboard layout.** Transliteration and native names in 9 languages work as well.
- **Tells you about your PC.** CPU, memory, graphics, disk, network, temperature, battery wear and a full hardware list. If Windows does not report a value, the app says so.
- **Checks for crypto miners.** It complements your antivirus and does not replace it.
- **Adapts to you.** Light, dark and high-contrast themes, larger text, colour-vision modes.
- **Stays out of the way.** About 1 MB, never adds itself to autostart, and a minimised window stops drawing and polling.

[All features](../docs/FEATURES.md#features) · **To remove it,** close the app and delete its folder.

**Privacy.** The app stores its list, icons, shortcut copies and settings locally. It contacts GitHub only to check the latest release (15 seconds after start, every 6 hours, or when you press “Check for updates”) and to download an update after you press “Update”. GitHub sees ordinary connection data such as your IP address. Windows and WebView2 may make requests of their own.

## Поддержать проект · Support

Программа бесплатная и с открытым кодом. Если она вам пригодилась и хочется поддержать развитие — любая сумма по ссылке: <https://pay.cloudtips.ru/p/c30a0410> (CloudTips, карта или СБП).

The app is free and open source. If it helps you, you can support further development (any amount): <https://pay.cloudtips.ru/p/c30a0410>

## Лицензия

[MIT](../LICENSE)

## Участие в проекте · Community

- [Для разработчиков: сборка, устройство, безопасность · For developers](../docs/DEVELOPERS.md)
- [Правила участия · Contributing](../CONTRIBUTING.md)
- [Политика безопасности · Security Policy](../SECURITY.md) — как приватно сообщить об уязвимости
- [Кодекс поведения · Code of Conduct](../CODE_OF_CONDUCT.md)
- [Лицензия · License (MIT)](../LICENSE)
- [AGENTS.md](../AGENTS.md) — безопасная работа через интерфейс для ИИ-ассистентов (RU/EN) · AI assistant onboarding and manual alternatives
- [llms.txt](../llms.txt) — краткая карточка проекта для ИИ-ассистентов и ИИ-поисковиков · short project card for AI assistants

Прежнее название программы: «Пульт Likdom». Она есть [на GitHub](https://github.com/xARSx/likdom-hub) и [на GitVerse](https://gitverse.ru/Galadriel/likdom-hub).

---

<sub>Powered by likdom</sub>
