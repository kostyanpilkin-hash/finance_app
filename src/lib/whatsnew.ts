/** Local (per-device) setting: the app version whose notes were already shown. */
export const WHATSNEW_SEEN_KEY = "whatsnew_seen";

/** Highlights for the "What's new" dialog after an update, newest first.
 *  Fill in alongside CHANGELOG.md at every release — 3–7 user-facing bullets. */
export interface WhatsNewEntry {
  version: string;
  items: Record<"ru" | "be" | "en", string[]>;
}

export const WHATS_NEW: WhatsNewEntry[] = [
  {
    version: "0.6.0",
    items: {
      ru: [
        "Облако: синхронизация устройств через сервер — изменения видны на всех компьютерах семьи за секунды, даже когда остальные выключены",
        "Бот работает круглосуточно: принимает операции и отвечает, даже когда приложение закрыто везде",
        "Сводки и напоминания приходят по расписанию независимо от открытого приложения",
        "Новое устройство подключается кодом — все данные приезжают на него сами",
        "Конфликты синхронизации всплывают окном сразу и показывают таблицу различающихся полей",
        "Исправлена рассинхронизация записей после конфликтов — строки больше не замирают навсегда",
      ],
      be: [
        "Воблака: сінхранізацыя прылад праз сервер — змены відаць на ўсіх камп'ютарах сям'і за секунды, нават калі астатнія выключаны",
        "Бот працуе кругласутачна: прымае аперацыі і адказвае, нават калі праграма закрыта ўсюды",
        "Зводкі і напаміны прыходзяць па раскладзе незалежна ад адкрытай праграмы",
        "Новая прылада падключаецца кодам — усе даныя прыязджаюць на яе самі",
        "Канфлікты сінхранізацыі усплываюць акном адразу і паказваюць табліцу палёў, якія адрозніваюцца",
        "Выпраўлена рассінхранізацыя запісаў пасля канфліктаў — радкі больш не замираюць назаўжды",
      ],
      en: [
        "Cloud: devices sync through the server — changes show up on every family computer within seconds, even when the rest are off",
        "The bot works around the clock: it accepts entries and replies even when the app is closed everywhere",
        "Summaries and reminders arrive on schedule whether or not the app is open",
        "A new device joins with a code — all data downloads to it by itself",
        "Sync conflicts pop up immediately with a table of the fields that differ",
        "Fixed records falling out of sync after conflicts — rows no longer freeze forever",
      ],
    },
  },
  {
    version: "0.5.2",
    items: {
      ru: [
        "Счета в форме операции снова всегда кнопками в один клик — сколько бы счетов ни было",
        "Установщик Windows — в фирменном стиле приложения: одно окно вместо мастера",
        "Окно обновления и деинсталлятор получили тот же фирменный вид",
        "Установщики MSI и macOS — со своими брендированными диалогами и фоном",
      ],
      be: [
        "Рахункі ў форме аперацыі зноў заўсёды кнопкамі ў адзін клік — колькі б рахункаў ні было",
        "Усталёўнік Windows — у фірменным стылі праграмы: адно акно замест майстра",
        "Акно абнаўлення і дэінсталятар атрымалі той жа фірменны выгляд",
        "Усталёўнікі MSI і macOS — з сваімі брандаванымі дыялогамі і фонам",
      ],
      en: [
        "Accounts in the entry form are one-click chips again — however many you have",
        "The Windows installer wears the app's own style: one window instead of a wizard",
        "The update window and uninstaller got the same branded look",
        "MSI and macOS installers come with their own branded dialogs and background",
      ],
    },
  },
  {
    version: "0.5.1",
    items: {
      ru: [
        "Бот: кнопки теперь внутри самого сообщения, а не клавиатурой под ним",
        "Вид бота выбирается в его настройках («⚙ Настройки» или /settings): новый или прежний — у каждого пользователя свой",
        "Кнопки раскрашены по роли: «Расход» и «Удалить» красные, «Доход» и «Сохранить» зелёные",
        "Листание списков больше не прыгает: крайние стрелки остаются на месте и сереют",
        "В сводке видны пять крупнейших категорий, остальные свёрнуты под «Ещё N категорий» — раньше не показывались вовсе",
        "Комментарий операции оформлен цитатой, метки «Создано» и «Изменено» — в вашем часовом поясе",
      ],
      be: [
        "Бот: кнопкі цяпер унутры самога паведамлення, а не клавіятурай пад ім",
        "Выгляд бота выбіраецца ў яго наладах («⚙ Налады» або /settings): новы або ранейшы — у кожнага карыстальніка свой",
        "Кнопкі афарбаваны па ролі: «Выдатак» і «Выдаліць» чырвоныя, «Даход» і «Захаваць» зялёныя",
        "Гартанне спісаў больш не скача: крайнія стрэлкі застаюцца на месцы і шэрыя",
        "У зводцы відаць пяць найбуйнейшых катэгорый, астатнія згорнуты пад «Яшчэ N катэгорый» — раней не паказваліся наогул",
        "Каментар аперацыі аформлены цытатай, меткі «Створана» і «Зменена» — у вашым часавым поясе",
      ],
      en: [
        "Bot: buttons now live inside the message itself instead of a keyboard below it",
        "Pick the bot's look in its settings (⚙ Settings or /settings): new or classic — per user",
        "Buttons are coloured by role: Expense and Delete are red, Income and Save are green",
        "List paging no longer jumps around: edge arrows stay put and turn grey",
        "The summary shows the top five categories, the rest collapse under “N more categories” — they used to vanish entirely",
        "Entry notes are formatted as quotes, Created/Modified timestamps show in your timezone",
      ],
    },
  },
  {
    version: "0.5.0",
    items: {
      ru: [
        "Вкладка «Цели» перестроена: цели разложены по блокам «В процессе», «Просроченные», «Достигнутые» и «Архив»",
        "Порядок целей задаётся перетаскиванием за ручку — мышью или с клавиатуры",
        "На карточке: «осталось набрать», срок с подсказкой, бейдж привязанного счёта",
        "«В архив» теперь архивирует, а не удаляет — с кнопкой «Отменить» и восстановлением",
        "Создание, правка и пополнение цели открываются в окне",
      ],
      be: [
        "Укладка «Мэты» перабудавана: мэты раскладзены па блоках «У працэсе», «Пратэрмінаваныя», «Дасягнутыя» і «Архіў»",
        "Парадак мэтаў задаецца перацягваннем за ручку — мышкай ці з клавіятуры",
        "На картцы: «засталося назбіраць», тэрмін з падказкай, бейдж прывязанага рахунку",
        "«У архіў» цяпер архівуе, а не выдаляе — з кнопкай «Адмяніць» і аднаўленнем",
        "Стварэнне, праўка і папаўненне мэты адкрываюцца ў акне",
      ],
      en: [
        "Goals rebuilt: sorted into In progress, Overdue, Reached and Archive blocks",
        "Order goals by dragging the handle — mouse or keyboard",
        "Cards show the amount left, the deadline hint and the linked account badge",
        "Archive now archives instead of deleting — with an Undo button and restore",
        "Creating, editing and topping up a goal open in a dialog",
      ],
    },
  },
  {
    version: "0.4.1",
    items: {
      ru: [
        "Форма операции перестроена: сумма и валюта наверху, счёт и категория выбираются одним нажатием",
        "Частые категории — кнопками над списком, вторичные поля свёрнуты под «Время, комментарий, фото»",
        "Шаблоны: кнопка «В шаблоны» сохраняет операцию, дальше она вносится в один клик",
        "Перед сохранением — строка-итог: сколько, откуда, на что и чья операция",
        "Бот: у каждого своя настройка «Спрашивать, чья операция» — экран «⚙ Настройки» или /settings",
      ],
      be: [
        "Форма аперацыі перабудавана: сума і валюта ўверсе, рахунак і катэгорыя выбіраюцца адным націскам",
        "Частыя катэгорыі — кнопкамі над спісам, другасныя палі згорнуты пад «Час, каментар, чэк»",
        "Шаблоны: кнопка «У шаблоны» захоўвае аперацыю, далей яна ўносіцца ў адзін клік",
        "Перад захаваннем — радок-вынік: колькі, адкуль, на што і чыя аперацыя",
        "Бот: у кожнага свая налада «Пытацца, чыя аперацыя» — экран «⚙ Налады» або /settings",
      ],
      en: [
        "Redesigned entry form: amount and currency on top, one-tap account and category picks",
        "Frequent categories as chips above the list, secondary fields collapsed under “Time, note, receipt”",
        "Templates: “Save as template” stores the entry, then it takes a single tap",
        "A summary line before saving: how much, from where, what for and whose",
        "Bot: a per-user “ask whose entry it is” setting — the ⚙ Settings screen or /settings",
      ],
    },
  },
  {
    version: "0.4.0",
    items: {
      ru: [
        "Дашборд настраивается: карандаш в заголовке — карточки перетаскиваются и растягиваются, каждый счёт отдельно",
        "Клик по диаграммам «по людям» открывает операции этого человека",
        "В окне операций с диаграммы — итог, иконки категорий, «Показать ещё»; операцию можно сразу отредактировать",
        "Аналитика: понятные подсказки и оси, доходы по категориям, изменение к прошлому периоду",
        "Клик по дню, месяцу или счёту на графиках открывает нужные операции",
        "Операцию больше нельзя провести будущей датой — ни в приложении, ни в боте",
      ],
      be: [
        "Дашборд наладжваецца: аловак у загалоўку — карткі перацягваюцца і расцягваюцца, кожны рахунак асобна",
        "Клік па дыяграмах «па людзях» адкрывае аперацыі гэтага чалавека",
        "У акне аперацый з дыяграмы — вынік, іконкі катэгорый, «Паказаць яшчэ»; аперацыю можна адразу адрэдагаваць",
        "Аналітыка: зразумелыя падказкі і восі, даходы па катэгорыях, змяненне да мінулага перыяду",
        "Клік па дні, месяцы ці рахунку на графіках адкрывае патрэбныя аперацыі",
        "Аперацыю больш нельга правесці будучай датай — ні ў праграме, ні ў боце",
      ],
      en: [
        "Customisable dashboard: the pencil in the header lets you drag and resize cards, each account on its own",
        "Clicking the \"by people\" charts opens that person's operations",
        "The chart operations popup shows the total, category icons and \"Show more\"; edit an operation right there",
        "Analytics: clearer tooltips and axes, income by category, change vs the previous period",
        "Click a day, month or account on the charts to see its operations",
        "Operations can no longer be dated in the future — in the app or the bot",
      ],
    },
  },
  {
    version: "0.3.2",
    items: {
      ru: [
        "Журнал снова показывает понятные сводки вместо служебных ключей",
        "Записи журнала сворачиваются: клик раскрывает все детали изменения",
        "Курсы валют на дашборде — аккуратной полосой на всю ширину",
        "Карточки диаграмм больше не растягиваются с пустым местом внутри",
      ],
      be: [
        "Журнал зноў паказвае зразумелыя зводкі замест службовых ключоў",
        "Запісы журнала згортваюцца: клік раскрывае ўсе дэталі змены",
        "Курсы валют на дашбордзе — акуратнай паласой на ўсю шырыню",
        "Карткі дыяграм больш не расцягваюцца з пустым месцам унутры",
      ],
      en: [
        "The journal shows readable summaries again instead of raw keys",
        "Journal entries collapse: click to reveal every detail of the change",
        "Dashboard exchange rates now sit in a tidy full-width strip",
        "Chart cards no longer stretch with dead space inside",
      ],
    },
  },
  {
    version: "0.3.1",
    items: {
      ru: [
        "Настройки → «Устройства» теперь показывают, хост это устройство или клиент, и список подключённых",
        "Кнопка «Синхронизировать» и понятные ошибки синхронизации вместо сырого текста сети",
        "Тысячи ложных конфликтов курсов закрыты — настоящие остаются и группируются",
        "Кнопка «Обновить» на всех главных страницах подтягивает данные с хоста",
        "На дашборде — карточка курсов валют (БСБ приложение, карточки, Нацбанк), отключается в настройках",
        "Журнал: понятные сводки, автор и устройство, фильтры и местное время",
        "На Mac больше нет чёрной полосы снизу в полноэкранном режиме",
      ],
      be: [
        "Налады → «Прылады» паказваюць, хост гэтая прылада ці кліент, і спіс падключаных",
        "Кнопка «Сінхранізаваць» і зразумелыя памылкі сінхранізацыі замест сырога тэксту сеткі",
        "Тысячы ілжывых канфліктаў курсаў закрыты — сапраўдныя застаюцца і групуюцца",
        "Кнопка «Абнавіць» на ўсіх галоўных старонках падцягвае даныя з хаста",
        "На дашбордзе — картка курсаў валют (БСБ праграма, карткі, Нацбанк), адключаецца ў наладах",
        "Журнал: зразумелыя зводкі, аўтар і прылада, фільтры і мясцовы час",
        "На Mac больш няма чорнай паласы ўнізе ў поўнаэкранным рэжыме",
      ],
      en: [
        "Settings → Devices now shows whether this device is the host or a client, plus paired devices",
        "A Sync now button and human-readable sync errors instead of raw network text",
        "Thousands of false rate conflicts are closed — real ones remain and are grouped",
        "A Refresh button on every main page pulls changes from the host",
        "Dashboard gets a currency-rates card (BSB app, BSB cards, NBRB), toggleable in settings",
        "Journal: readable summaries, author and device, filters, local time",
        "No more black strip at the bottom of the window on macOS fullscreen",
      ],
    },
  },

  {
    version: "0.3.0",
    items: {
      ru: [
        "Суммы в другой валюте подсказываются по курсу БСБ Банка — как реально проводит банк",
        "Курс можно переключить в операции: БСБ приложение, БСБ карточки или Нацбанк",
        "При ручном вводе видно фактический курс и отклонение от курса банка",
        "Для рублей из России курс БСБ показывается только для справки",
        "В боте — те же подсказки по курсу БСБ и кнопка «По Нацбанку»",
        "Обновите приложение на всех устройствах — иначе синхронизация не пройдёт",
      ],
      be: [
        "Сумы ў іншай валюце падказваюцца па курсе БСБ Банка — як рэальна праводзіць банк",
        "Курс можна пераключыць у аперацыі: БСБ праграма, БСБ карткі або Нацбанк",
        "Пры ручным уводзе відаць фактычны курс і адхіленне ад курса банка",
        "Для рублёў з Расіі курс БСБ паказваецца толькі для даведкі",
        "У боце — тыя ж падказкі па курсе БСБ і кнопка «Па Нацбанку»",
        "Абнавіце праграму на ўсіх прыладах — інакш сінхранізацыя не пройдзе",
      ],
      en: [
        "Foreign-currency amounts are suggested at BSB Bank rates — the way the bank books them",
        "Switch the rate per entry: BSB app, BSB cards or NBRB",
        "Typing an amount by hand shows the actual rate and its gap to the bank rate",
        "For roubles from Russia the BSB rate is shown for reference only",
        "The bot gets the same BSB suggestions plus an “At NBRB” button",
        "Update the app on every device — otherwise sync will stop",
      ],
    },
  },
  {
    version: "0.2.0",
    items: {
      ru: [
        "Фото чеков теперь видно в карточке операции и они синхронизируются между устройствами",
        "Перевод между счетами в разных валютах спрашивает сумму зачисления и подсказывает курс",
        "Новые выпадающие списки везде: цвета счетов, иконки категорий, поиск в один ряд",
        "На Mac приложение больше не донимает паролем от связки ключей",
        "Под капотом — большая работа над надёжностью синхронизации и бэкапов",
      ],
      be: [
        "Фота чэкаў цяпер відаць у картцы аперацыі, і яны сінхранізуюцца паміж прыладамі",
        "Пераклад паміж рахункамі ў розных валютах пытае суму залічэння і падказвае курс",
        "Новыя выпадныя спісы ўсюды: колеры рахункаў, іконкі катэгорый, пошук у адзін рад",
        "На Mac праграма больш не дакучае паролем ад звязкі ключоў",
        "Пад капотам — вялікая праца над надзейнасцю сінхранізацыі і бэкапаў",
      ],
      en: [
        "Receipt photos now show inside the transaction card and sync between devices",
        "Cross-currency transfers ask for the credited amount and suggest the rate",
        "New dropdowns everywhere: account colours, category icons, one-row filters",
        "On macOS the app no longer nags for the keychain password",
        "Under the hood — a big reliability overhaul of sync and backups",
      ],
    },
  },
  {
    version: "0.1.10",
    items: {
      ru: [
        "«Чья операция» теперь у доходов и переводов тоже, а не только у расходов",
        "В списке операций видно время, кто внёс запись и чья это операция",
        "Аналитика «по людям» считает доходы по владельцу операции",
        "В Telegram-боте выбор «чья операция» появился у всех типов",
        "В отчётах колонка «Кто потратил» стала «Чья операция» и заполняется всегда",
        "После обновления приложение показывает это окно с новинками",
      ],
      be: [
        "«Чыя аперацыя» цяпер і ў даходаў, і ў пераводаў, а не толькі ў выдаткаў",
        "У спісе аперацый відаць час, хто ўнёс запіс і чая гэта аперацыя",
        "Аналітыка «па людзях» лічыць даходы па ўладальніку аперацыі",
        "У Telegram-ботаві выбар «чыя аперацыя» з'явіўся ва ўсіх тыпаў",
        "У справаздачах слупок «Хто выдаткаваў» стаў «Чыя аперацыя» і запаўняецца заўсёды",
        "Пасля абнаўлення праграма паказвае гэта акно з навінамі",
      ],
      en: [
        "“Whose entry” now works for income and transfers too, not just expenses",
        "The transaction list shows the time, who entered it and whose entry it is",
        "“By people” analytics groups income by the entry owner",
        "The Telegram bot asks “whose entry” for every kind now",
        "The reports column “Spent by” became “Whose entry” and is always filled",
        "After an update the app shows this window with the highlights",
      ],
    },
  },
];

export function whatsNewFor(version: string): WhatsNewEntry | undefined {
  return WHATS_NEW.find((e) => e.version === version);
}
