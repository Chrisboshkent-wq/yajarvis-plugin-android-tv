//! Поиск и запуск установленных приложений Android TV по человеческому названию.
//!
//! Список доступных для запуска приложений берётся с приставки
//! (`cmd package query-activities`), а сопоставление названия с пакетом идёт
//! по встроенному каталогу популярных приложений (русские и английские
//! названия, разговорные варианты) и по именам пакетов.

/// Запись каталога популярных приложений.
pub struct KnownApp {
    /// Отображаемое имя.
    pub name: &'static str,
    /// Узнаваемые названия (срабатывают даже без слов «на телевизоре»).
    pub aliases: &'static [&'static str],
    /// Общие слова вроде «браузер» или «настройки» — только при явном контексте ТВ.
    pub generic: &'static [&'static str],
    /// Возможные имена пакетов (по порядку приоритета).
    pub packages: &'static [&'static str],
}

pub const CATALOG: &[KnownApp] = &[
    KnownApp {
        name: "Twitch",
        aliases: &["twitch", "твич", "твитч", "твичь", "твич тв", "twitch tv", "твич тв приложение"],
        generic: &[],
        packages: &["tv.twitch.android.app"],
    },
    KnownApp {
        name: "Lazy Media Deluxe",
        aliases: &[
            "lazy media deluxe",
            "lazy media",
            "lazy media delux",
            "lmd",
            "лмд",
            "лэйзи медиа делюкс",
            "лейзи медиа делюкс",
            "лэйзи медиа",
            "лейзи медиа",
            "лези медиа делюкс",
            "лези медиа",
            "лази медиа делюкс",
            "лази медиа",
            "лэйзи медиа де люкс",
            "лейзи медиа де люкс",
            "ленивое медиа делюкс",
        ],
        generic: &[],
        packages: &["com.lazycatsoftware.lmd"],
    },
    KnownApp {
        name: "Зона",
        aliases: &[
            "зона",
            "зону",
            "зоны",
            "зоне",
            "zona",
            "zona tv",
            "зона тв",
            "зона кино",
            "зона фильмов",
            "зона фильмы",
        ],
        generic: &[],
        packages: &["mobi.zona", "ru.zona.app", "com.zona.android"],
    },
    KnownApp {
        name: "Кинопоиск",
        aliases: &["кинопоиск", "кинопоиск тв", "kinopoisk", "кино поиск"],
        generic: &[],
        packages: &["ru.kinopoisk.tv", "ru.kinopoisk"],
    },
    KnownApp {
        name: "Okko",
        aliases: &[
            "okko",
            "окко",
            "окко тв",
            "okko tv",
            "more.tv",
            "more tv",
            "more play",
            "мор тв",
            "мор плей",
        ],
        generic: &[],
        packages: &["ru.more.play", "ru.okko.tv", "ru.okko.androidtv"],
    },
    KnownApp {
        name: "RUTUBE",
        aliases: &["rutube", "рутуб", "рутубе", "рутуба", "ру тьюб", "рутюб", "рутуб тв"],
        generic: &[],
        packages: &["ru.rutube.app"],
    },
    KnownApp {
        name: "VK Видео",
        aliases: &["vk видео", "вк видео", "vk tv", "вк тв", "vk video", "вк видео тв", "vk", "вк"],
        generic: &[],
        packages: &["com.vk.tv", "com.vk.video", "com.vk.android"],
    },
    KnownApp {
        name: "YouTube",
        aliases: &["youtube", "ютуб", "ютьюб", "youtube tv", "ютуб тв"],
        generic: &[],
        packages: &["com.google.android.youtube.tv"],
    },
    KnownApp {
        name: "YouTube Music",
        aliases: &[
            "youtube music",
            "youtube музыка",
            "youtube музыку",
            "ютуб музыка",
            "ютуб музыку",
            "ютуб мьюзик",
            "ютьюб музыка",
            "youtube music tv",
        ],
        generic: &[],
        packages: &["com.google.android.youtube.tvmusic", "com.google.android.apps.youtube.music"],
    },
    KnownApp {
        name: "Яндекс Браузер",
        aliases: &["яндекс браузер", "yandex browser", "яндекс браузер тв", "yandex browser tv"],
        generic: &["браузер", "browser", "яндекс", "yandex", "интернет браузер"],
        packages: &["com.yandex.browser.tv", "com.yandex.browser"],
    },
    KnownApp {
        name: "TorrServe",
        aliases: &[
            "torrserve",
            "торрсерв",
            "торр серв",
            "торрсерве",
            "торрсервер",
            "torr serve",
            "torr",
            "торр",
        ],
        generic: &[],
        packages: &["ru.yourok.torrserve"],
    },
    KnownApp {
        name: "Lime IPTV",
        aliases: &[
            "lime iptv",
            "лайм иптв",
            "лайм",
            "lime",
            "infolink",
            "инфолинк",
        ],
        generic: &["иптв", "iptv", "iptv плеер"],
        packages: &["com.infolink.limeiptv"],
    },
    KnownApp {
        name: "Projectivy Launcher",
        aliases: &[
            "projectivy",
            "projectivy launcher",
            "проективи",
            "проективи лаунчер",
            "прожективи",
        ],
        generic: &["лаунчер", "launcher"],
        packages: &["com.spocky.projengmenu"],
    },
    KnownApp {
        name: "ES Проводник",
        aliases: &[
            "es проводник",
            "es file explorer",
            "es explorer",
            "es файлы",
            "es файловый менеджер",
            "ес проводник",
        ],
        generic: &["проводник", "файловый менеджер", "файлы"],
        packages: &["com.estrongs.android.pop"],
    },
    KnownApp {
        name: "v2rayNG",
        aliases: &["v2rayng", "v2ray", "v2rayn", "v2ray ng", "в2рей", "в2рей нг", "ви ту рей"],
        generic: &["впн", "vpn"],
        packages: &["com.v2ray.ang", "io.nekohasekai.sagernet"],
    },
    KnownApp {
        name: "Karing",
        aliases: &["karing", "каринг", "каринг впн", "karing vpn"],
        generic: &[],
        packages: &["com.nebula.karing"],
    },
    KnownApp {
        name: "Настройки",
        aliases: &[
            "настройки телевизора",
            "настройки тв",
            "android tv settings",
            "системные настройки",
        ],
        generic: &["настройки", "settings"],
        packages: &["com.android.tv.settings"],
    },
    KnownApp {
        name: "Google TV",
        aliases: &["google tv", "гугл тв", "play фильмы", "google play фильмы", "google movies"],
        generic: &["кино", "фильмы"],
        packages: &["com.google.android.videos"],
    },
    KnownApp {
        name: "Google Play",
        aliases: &[
            "google play",
            "гугл плей",
            "play market",
            "плей маркет",
            "play store",
            "магазин приложений",
            "маркет",
        ],
        generic: &[],
        packages: &["com.android.vending"],
    },
    KnownApp {
        name: "Mi TV+",
        aliases: &["mi tv", "ми тв", "mi tv plus", "ми тв плюс", "mitv", "ми тв плеер"],
        generic: &["тв плюс"],
        packages: &["com.mitv.tvhome.mitvplus", "com.mitv.tvhome.atv"],
    },
    KnownApp {
        name: "Медиаплеер",
        aliases: &[
            "mi media explorer",
            "mi медиаплеер",
            "медиа эксплорер",
            "медиаплеер mi",
            "mi видео",
        ],
        generic: &["медиаплеер", "плеер", "видеоплеер"],
        packages: &["com.xiaomi.mitv.mediaexplorer"],
    },
    KnownApp {
        name: "Трансляция",
        aliases: &["mi share", "mi каст", "smart share", "трансляция экрана", "трансляция"],
        generic: &["каст", "cast"],
        packages: &["com.xiaomi.mitv.smartshare"],
    },
    KnownApp {
        name: "Prime Video",
        aliases: &["prime video", "прайм видео", "prime", "прайм", "amazon prime"],
        generic: &[],
        packages: &["com.amazon.amazonvideo.livingroom"],
    },
    KnownApp {
        name: "Netflix",
        aliases: &["netflix", "нетфликс", "нетфлекс"],
        generic: &[],
        packages: &["com.netflix.ninja"],
    },
    KnownApp {
        name: "Disney+",
        aliases: &["disney+", "disney plus", "дисней", "дисней плюс", "disney"],
        generic: &[],
        packages: &["com.disney.disneyplus"],
    },
    KnownApp {
        name: "Apple TV",
        aliases: &["apple tv", "эппл тв", "apple tv+"],
        generic: &[],
        packages: &["com.apple.atve.androidtv.appletv"],
    },
    KnownApp {
        name: "SmartTube",
        aliases: &[
            "smarttube",
            "smart tube",
            "смарт тьюб",
            "смарт туб",
            "smarttube next",
            "smart tube next",
        ],
        generic: &[],
        packages: &[
            "com.teamsmart.videomanager.tv",
            "com.liskovsoft.smarttubetv.beta",
            "com.liskovsoft.smarttubetv",
            "com.liskovsoft.smarttube.stable",
        ],
    },
    KnownApp {
        name: "Kodi",
        aliases: &["kodi", "коди"],
        generic: &[],
        packages: &["org.xbmc.kodi"],
    },
    KnownApp {
        name: "VLC",
        aliases: &["vlc", "влц", "ви эл си"],
        generic: &[],
        packages: &["org.videolan.vlc"],
    },
    KnownApp {
        name: "MX Player",
        aliases: &["mx player", "мх плеер", "mx плеер"],
        generic: &[],
        packages: &["com.mxtech.videoplayer.ad", "com.mxtech.videoplayer.pro"],
    },
    KnownApp {
        name: "Plex",
        aliases: &["plex", "плекс"],
        generic: &[],
        packages: &["com.plexapp.android"],
    },
    KnownApp {
        name: "TiviMate",
        aliases: &["tivimate", "тивимейт", "тиви мейт", "tivi mate"],
        generic: &[],
        packages: &["ar.tvplayer.tv"],
    },
    KnownApp {
        name: "Иви",
        aliases: &["ivi", "иви", "иви тв"],
        generic: &[],
        packages: &["ru.ivi.client"],
    },
    KnownApp {
        name: "Wink",
        aliases: &["wink", "винк", "винк тв", "wink tv"],
        generic: &[],
        packages: &["ru.rt.video.app", "ru.wink.tv", "ru.rt.video"],
    },
    KnownApp {
        name: "Kion",
        aliases: &["kion", "кион", "кион тв", "kion tv"],
        generic: &[],
        packages: &["ru.mts.kion", "ru.kion", "com.kion"],
    },
    KnownApp {
        name: "Premier",
        aliases: &["premier", "премьер", "премьер тв", "premier tv"],
        generic: &[],
        packages: &["ru.premier", "ru.premier.androidtv", "com.premier"],
    },
    KnownApp {
        name: "Start",
        aliases: &["старт", "старт тв", "start tv", "start"],
        generic: &[],
        packages: &["ru.start.androidtv", "ru.start.app", "com.start.androidtv"],
    },
    KnownApp {
        name: "Telegram",
        aliases: &["telegram", "телеграм", "телега", "telegram tv", "телеграм тв"],
        generic: &[],
        packages: &["org.telegram.messenger", "org.telegram.messenger.web"],
    },
    KnownApp {
        name: "Chrome",
        aliases: &["chrome", "хром", "гугл хром", "google chrome"],
        generic: &[],
        packages: &["com.android.chrome"],
    },
    KnownApp {
        name: "HDrezka",
        aliases: &["hdrezka", "хдрезка", "резка", "hd rezka"],
        generic: &[],
        packages: &["com.hdrezka", "ru.hdrezka", "com.hdrezka.tv"],
    },
    KnownApp {
        name: "Zoom",
        aliases: &["zoom", "зум"],
        generic: &[],
        packages: &["us.zoom.videomeetings"],
    },
];

/// Установленное и запускаемое приложение на приставке.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub package: String,
    /// Компонент для `am start -n`, например `pkg/activity` или `pkg/.Activity`.
    pub component: String,
}

impl InstalledApp {
    pub fn new(package: &str, component: &str) -> Self {
        Self {
            package: package.to_owned(),
            component: component.to_owned(),
        }
    }
}

/// Найденное приложение для запуска.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedApp {
    pub display: String,
    pub package: String,
    pub component: String,
}

/// Нормализация названия: нижний регистр, ё→е, знаки препинания → пробелы,
/// одиночные пробелы.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.to_lowercase().replace('ё', "е").chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            space = false;
        } else if !space && !out.is_empty() {
            out.push(' ');
            space = true;
        }
    }
    out.trim_end().to_owned()
}

fn is_device_word(word: &str) -> bool {
    matches!(
        word,
        "телевизор"
            | "телевизоре"
            | "телевизора"
            | "телевизору"
            | "телевизором"
            | "телевизоры"
            | "телек"
            | "телеке"
            | "телека"
            | "телеку"
            | "телеком"
            | "телик"
            | "телике"
            | "телика"
            | "телику"
            | "теликом"
            | "телики"
            | "тв"
            | "приставка"
            | "приставке"
            | "приставку"
            | "приставки"
            | "приставкой"
            | "приставок"
            | "мибокс"
            | "мибоксе"
            | "мибокса"
            | "мибоксу"
            | "мибоксом"
            | "ми"
            | "бокс"
            | "боксе"
            | "бокса"
            | "боксу"
            | "боксом"
            | "box"
            | "boxe"
            | "ютуб"
            | "ютубе"
            | "ютуба"
            | "ютубу"
            | "ютубом"
            | "ютьюб"
            | "ютьюбе"
            | "ютьюба"
            | "youtube"
            | "youtube tv"
            | "приложение"
            | "приложения"
            | "приложении"
            | "программу"
            | "программа"
            | "программе"
            | "прогу"
            | "прога"
            | "апп"
            | "app"
            | "пожалуйста"
            | "мне"
            | "нам"
            | "моем"
            | "нашем"
            | "мой"
            | "наш"
            | "на"
            | "в"
            | "во"
            | "с"
            | "из"
            | "по"
            | "через"
            | "для"
            | "и"
    )
}

fn is_open_verb(word: &str) -> bool {
    matches!(
        word,
        "открой" | "открыть" | "открывай" | "запусти" | "запустить" | "запускай" | "загрузи"
            | "загрузить" | "стартуй" | "стартовать" | "включи" | "включить" | "включим"
    )
}

fn has_music_word(words: &[&str]) -> bool {
    words
        .iter()
        .any(|w| matches!(*w, "music" | "музыка" | "музыку" | "музыки" | "мьюзик" | "мюзик"))
}

/// Очистка запроса для поиска приложения: убираем глаголы, «приложение»,
/// «на телевизоре» и т.п. «YouTube Music» сохраняем как отдельное имя.
pub fn clean_query(query: &str) -> String {
    let norm = normalize(query);
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }
    let has_yt = tokens
        .iter()
        .any(|t| t.starts_with("ютуб") || t.starts_with("ютьюб") || *t == "youtube");
    if has_yt && has_music_word(&tokens) {
        return "youtube music".to_owned();
    }
    let mut out: Vec<&str> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let next_is_device = i + 1 < tokens.len() && is_device_word(tokens[i + 1]);
        if is_open_verb(token) {
            continue;
        }
        if is_device_word(token) {
            // «ютуб»/«youtube» без слова «музыка» — тоже контекст; но если
            // кроме него ничего не осталось, вернём его как название.
            if matches!(*token, "ютуб" | "ютубе" | "ютуба" | "ютьюб" | "ютьюбе" | "youtube")
                && next_is_device
                && !matches!(
                    tokens.get(i + 1).copied().unwrap_or(""),
                    "телевизор" | "телевизоре" | "телевизора" | "телек" | "телеке" | "телик"
                        | "телике" | "тв" | "приставка" | "приставке" | "приставку" | "ми"
                        | "бокс" | "боксе" | "box" | "boxe" | "приложение" | "программа"
                )
            {
                out.push("youtube");
            }
            continue;
        }
        if matches!(*token, "на" | "в" | "во" | "с" | "из" | "по" | "через" | "для" | "и")
            && next_is_device
        {
            continue;
        }
        out.push(token);
    }
    if out.is_empty() && has_yt {
        return "youtube".to_owned();
    }
    out.join(" ")
}

/// Оценка близости запроса к одному из названий приложения.
fn phrase_score(query: &str, phrase: &str) -> u32 {
    let q = normalize(query);
    let p = normalize(phrase);
    if q.is_empty() || p.is_empty() {
        return 0;
    }
    if q == p {
        return 1000 + 2 * p.chars().count() as u32;
    }
    let qt: Vec<&str> = q.split_whitespace().collect();
    let pt: Vec<&str> = p.split_whitespace().collect();
    if pt.is_empty() || qt.is_empty() {
        return 0;
    }
    if pt.iter().all(|t| qt.contains(t)) {
        return 500 + 2 * p.chars().count() as u32 + 10 * pt.len() as u32;
    }
    if qt.iter().all(|t| pt.contains(t)) {
        let longest = qt.iter().map(|t| t.chars().count()).max().unwrap_or(0);
        if qt.len() >= 2 || longest >= 4 {
            return 350 + 2 * q.chars().count() as u32 + 10 * qt.len() as u32;
        }
    }
    0
}

fn alias_score(query: &str, app: &KnownApp, include_generic: bool) -> u32 {
    let mut best = phrase_score(query, app.name);
    for alias in app.aliases {
        best = best.max(phrase_score(query, alias));
    }
    if include_generic {
        for alias in app.generic {
            best = best.max(phrase_score(query, alias));
        }
    }
    best
}

/// Похож ли запрос на узнаваемое приложение (без общих слов вроде «браузер»).
/// Нужно, чтобы понимать «открой Twitch» без слов «на телевизоре».
pub fn is_distinctive_app_query(query: &str) -> bool {
    let clean = clean_query(query);
    if clean.is_empty() {
        return false;
    }
    // Только явные разговорные названия: общие слова («настройки», «браузер»)
    // и совпадение с отображаемым именем здесь не считаются.
    CATALOG
        .iter()
        .any(|app| app.aliases.iter().any(|alias| phrase_score(&clean, alias) >= 500))
}

/// Похож ли запрос на приложение из каталога, включая общие слова
/// («браузер», «настройки», «проводник»). Используется только при явном
/// контексте телевизора.
pub fn is_known_app_query(query: &str) -> bool {
    let clean = clean_query(query);
    if clean.is_empty() {
        return false;
    }
    CATALOG
        .iter()
        .any(|app| alias_score(&clean, app, true) >= 500)
}

/// Точное совпадение запроса с названием или разговорным вариантом из каталога.
/// Нужно, чтобы «вк видео» считалось приложением, а «фильм зона» — поиском видео.
pub fn is_exact_app_query(query: &str) -> bool {
    let clean = clean_query(query);
    if clean.is_empty() {
        return false;
    }
    CATALOG
        .iter()
        .any(|app| alias_score(&clean, app, true) >= 1000)
}

fn catalog_name_for(package: &str) -> Option<&'static str> {
    CATALOG.iter().find_map(|app| {
        app.packages
            .iter()
            .any(|p| p.eq_ignore_ascii_case(package))
            .then_some(app.name)
    })
}

fn prettify_package(package: &str) -> String {
    let tail = package
        .rsplit('.')
        .find(|part| !part.is_empty() && !part.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or(package);
    if tail.chars().count() <= 2 {
        return package.to_owned();
    }
    let mut chars = tail.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => tail.to_owned(),
    }
}

/// Имя приложения для списка/подсказок.
pub fn display_for_package(package: &str) -> String {
    catalog_name_for(package)
        .map(str::to_owned)
        .unwrap_or_else(|| prettify_package(package))
}

fn package_score(query: &str, package: &str) -> u32 {
    let q = normalize(query);
    let q_compact: String = q.chars().filter(|c| !c.is_whitespace()).collect();
    if q_compact.is_empty() {
        return 0;
    }
    let pkg = package.to_lowercase();
    if q_compact == pkg || q == normalize(&pkg) {
        return 950;
    }
    if q_compact.chars().count() >= 3 && pkg.contains(&q_compact) {
        return 420 + 2 * q_compact.chars().count() as u32;
    }
    let pkg_norm = normalize(&pkg);
    let pkg_tokens: Vec<&str> = pkg_norm.split_whitespace().collect();
    let mut matched = 0;
    for token in q.split_whitespace() {
        let len = token.chars().count();
        if len < 3
            || matches!(
                token,
                "тв" | "tv" | "app" | "pro" | "android" | "mobile" | "plus" | "play" | "new"
                    | "the" | "androidtv" | "application"
            )
        {
            continue;
        }
        if pkg_tokens.iter().any(|t| *t == token) || (len >= 4 && pkg.contains(token)) {
            matched += 1;
        }
    }
    if matched > 0 {
        return 120 + 90 * matched as u32;
    }
    0
}

fn is_system_package(package: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "com.android.",
        "com.google.android.",
        "com.xiaomi.",
        "com.mitv.",
        "com.miui.",
        "com.droidlogic.",
        "mitv.",
        "android.",
    ];
    let pkg = package.to_lowercase();
    PREFIXES.iter().any(|p| pkg.starts_with(p))
}

fn suggestions(installed: &[InstalledApp]) -> String {
    // Сначала пользовательские приложения, потом системные — так подсказка
    // показывает Twitch, Lazy Media Deluxe, Зону и т.п., а не настройки.
    let mut ordered: Vec<&InstalledApp> = installed.iter().collect();
    ordered.sort_by_key(|app| u8::from(is_system_package(&app.package)));
    let mut names: Vec<String> = Vec::new();
    for app in ordered {
        let name = display_for_package(&app.package);
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    let mut out = String::new();
    for name in names {
        let extra = if out.is_empty() { 0 } else { 2 };
        if out.chars().count() + extra + name.chars().count() > 240 || out.matches(',').count() >= 12 {
            out.push_str(", …");
            break;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(&name);
    }
    out
}

/// Найти приложение среди установленных по названию, разговорному варианту
/// или имени пакета.
pub fn resolve(query: &str, installed: &[InstalledApp]) -> Result<ResolvedApp, String> {
    let clean = clean_query(query);
    if clean.is_empty() {
        return Err("Не указано, какое приложение открыть на телевизоре.".to_owned());
    }
    let mut best: Option<(u32, ResolvedApp)> = None;
    let mut missing_catalog: Option<(u32, &'static KnownApp)> = None;

    for app in CATALOG {
        let score = alias_score(&clean, app, true);
        if score == 0 {
            continue;
        }
        let found = app.packages.iter().find_map(|package| {
            installed
                .iter()
                .find(|inst| inst.package.eq_ignore_ascii_case(package))
        });
        if let Some(inst) = found {
            let candidate = ResolvedApp {
                display: app.name.to_owned(),
                package: inst.package.clone(),
                component: inst.component.clone(),
            };
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, candidate));
            }
        } else if missing_catalog.as_ref().is_none_or(|(s, _)| score > *s) {
            missing_catalog = Some((score, app));
        }
    }

    for inst in installed {
        let score = package_score(&clean, &inst.package);
        if score == 0 {
            continue;
        }
        let candidate = ResolvedApp {
            display: display_for_package(&inst.package),
            package: inst.package.clone(),
            component: inst.component.clone(),
        };
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, candidate));
        }
    }

    if let Some((_, app)) = best {
        return Ok(app);
    }
    let list = suggestions(installed);
    if let Some((_, app)) = missing_catalog {
        return Err(if list.is_empty() {
            format!("На телевизоре не установлено приложение «{}».", app.name)
        } else {
            format!(
                "На телевизоре не установлено приложение «{}». Доступно: {}.",
                app.name, list
            )
        });
    }
    Err(if list.is_empty() {
        format!("Не нашёл приложение «{}» на телевизоре.", clean)
    } else {
        format!(
            "Не нашёл приложение «{}» на телевизоре. Доступно: {}.",
            clean, list
        )
    })
}

/// Команда ADB shell для запуска приложения по компоненту.
pub fn launch_command(component: &str) -> String {
    format!("input keyevent KEYCODE_WAKEUP; am start -n '{}'", component)
}

/// Проверка, что строка похожа на `package/activity`.
fn parse_component(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.len() > 300 {
        return None;
    }
    let (package, activity) = line.split_once('/')?;
    if package.len() < 3 || activity.is_empty() {
        return None;
    }
    if !package.contains('.') || package.starts_with('.') || package.ends_with('.') {
        return None;
    }
    let ok_pkg = package
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'));
    let ok_act = activity
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'));
    if ok_pkg && ok_act {
        Some((package.to_owned(), line.to_owned()))
    } else {
        None
    }
}

/// Разобрать вывод двух команд `cmd package query-activities --brief ...`,
/// разделённых маркером. Первый блок (LEANBACK) имеет приоритет.
pub fn parse_launchable_apps(output: &str) -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in output.lines() {
        let Some((package, component)) = parse_component(line) else {
            continue;
        };
        if seen.insert(package.to_lowercase()) {
            apps.push(InstalledApp::new(&package, &component));
        }
    }
    apps
}

/// Короткий список установленных приложений для панели/подсказок.
pub fn summary(installed: &[InstalledApp]) -> String {
    let list = suggestions(installed);
    if list.is_empty() {
        "Список приложений пуст.".to_owned()
    } else {
        format!("На телевизоре: {list}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tv_apps() -> Vec<InstalledApp> {
        vec![
            InstalledApp::new("com.google.android.youtube.tv", "com.google.android.youtube.tv/com.google.android.apps.youtube.tv.activity.ShellActivity"),
            InstalledApp::new("tv.twitch.android.app", "tv.twitch.android.app/tv.twitch.starshot64.app.StarshotActivity"),
            InstalledApp::new("com.lazycatsoftware.lmd", "com.lazycatsoftware.lmd/com.lazycatsoftware.lazymediadeluxe.ActivityStart"),
            InstalledApp::new("mobi.zona", "mobi.zona/ru.zona.app.android.MainActivity"),
            InstalledApp::new("ru.kinopoisk.tv", "ru.kinopoisk.tv/.presentation.splash.SplashActivity"),
            InstalledApp::new("ru.more.play", "ru.more.play/ru.okko.tv.app.presentation.RootActivity"),
            InstalledApp::new("ru.rutube.app", "ru.rutube.app/.SplashActivity"),
            InstalledApp::new("com.vk.tv", "com.vk.tv/.presentation.base.TvMainActivity"),
            InstalledApp::new("com.yandex.browser.tv", "com.yandex.browser.tv/.tvactivity.TvActivity"),
            InstalledApp::new("ru.yourok.torrserve", "ru.yourok.torrserve/.ui.activities.main.MainActivity"),
            InstalledApp::new("com.infolink.limeiptv", "com.infolink.limeiptv/.MainActivity"),
            InstalledApp::new("com.spocky.projengmenu", "com.spocky.projengmenu/.ui.home.MainActivity"),
            InstalledApp::new("com.estrongs.android.pop", "com.estrongs.android.pop/.app.openscreenad.NewSplashActivity"),
            InstalledApp::new("com.v2ray.ang", "com.v2ray.ang/.ui.MainActivity"),
            InstalledApp::new("com.nebula.karing", "com.nebula.karing/.MainActivity"),
            InstalledApp::new("com.android.tv.settings", "com.android.tv.settings/.MainSettings"),
            InstalledApp::new("com.google.android.youtube.tvmusic", "com.google.android.youtube.tvmusic/.MainActivity"),
            InstalledApp::new("tv.cleanyour.curtain", "tv.cleanyour.curtain/.MainActivity"),
        ]
    }

    #[test]
    fn normalizes_and_cleans_queries() {
        assert_eq!(normalize("  Лэйзи-Медиа   Делюкс! "), "лэйзи медиа делюкс");
        assert_eq!(clean_query("открой на телевизоре Twitch"), "twitch");
        assert_eq!(clean_query("запусти приложение Лейзи Медиа Делюкс на приставке"), "лейзи медиа делюкс");
        assert_eq!(clean_query("включи YouTube Music на телевизоре"), "youtube music");
        assert_eq!(clean_query("открой ютуб на телевизоре"), "youtube");
        assert_eq!(clean_query("на телевизоре"), "");
    }

    #[test]
    fn resolves_known_apps_in_russian_and_english() {
        let apps = tv_apps();
        let cases = [
            ("твич", "tv.twitch.android.app", "Twitch"),
            ("открой Twitch на телевизоре", "tv.twitch.android.app", "Twitch"),
            ("лэйзи медиа делюкс", "com.lazycatsoftware.lmd", "Lazy Media Deluxe"),
            ("запусти Lazy Media Deluxe", "com.lazycatsoftware.lmd", "Lazy Media Deluxe"),
            ("лмд", "com.lazycatsoftware.lmd", "Lazy Media Deluxe"),
            ("зону", "mobi.zona", "Зона"),
            ("зона", "mobi.zona", "Зона"),
            ("открой Зону на телике", "mobi.zona", "Зона"),
            ("кинопоиск", "ru.kinopoisk.tv", "Кинопоиск"),
            ("окко", "ru.more.play", "Okko"),
            ("рутуб", "ru.rutube.app", "RUTUBE"),
            ("вк видео", "com.vk.tv", "VK Видео"),
            ("youtube music", "com.google.android.youtube.tvmusic", "YouTube Music"),
            ("ютуб музыка", "com.google.android.youtube.tvmusic", "YouTube Music"),
            ("лайм иптв", "com.infolink.limeiptv", "Lime IPTV"),
            ("торрсерв", "ru.yourok.torrserve", "TorrServe"),
            ("проективи", "com.spocky.projengmenu", "Projectivy Launcher"),
            ("es проводник", "com.estrongs.android.pop", "ES Проводник"),
            ("v2ray", "com.v2ray.ang", "v2rayNG"),
            ("каринг", "com.nebula.karing", "Karing"),
            ("браузер", "com.yandex.browser.tv", "Яндекс Браузер"),
            ("настройки", "com.android.tv.settings", "Настройки"),
        ];
        for (query, package, display) in cases {
            let app = resolve(query, &apps).unwrap_or_else(|e| panic!("{query}: {e}"));
            assert_eq!(app.package, package, "query {query}");
            assert_eq!(app.display, display, "query {query}");
            assert!(app.component.starts_with(&format!("{package}/")));
        }
    }

    #[test]
    fn resolves_unknown_installed_app_by_package_name() {
        let apps = tv_apps();
        let app = resolve("curtain", &apps).unwrap();
        assert_eq!(app.package, "tv.cleanyour.curtain");
        assert_eq!(app.display, "Curtain");
        let app = resolve("com.nebula.karing", &apps).unwrap();
        assert_eq!(app.package, "com.nebula.karing");
    }

    #[test]
    fn reports_missing_and_not_installed_apps() {
        let apps = tv_apps();
        let err = resolve("нетфликс", &apps).unwrap_err();
        assert!(err.contains("не установлено") && err.contains("Netflix"), "{err}");
        assert!(err.contains("Twitch"), "{err}");
        let err = resolve("какой-то бред", &apps).unwrap_err();
        assert!(err.contains("Не нашёл приложение"), "{err}");
        assert!(resolve("", &apps).unwrap_err().contains("Не указано"));
    }

    #[test]
    fn distinctive_check_for_bare_open_phrases() {
        assert!(is_distinctive_app_query("twitch"));
        assert!(is_distinctive_app_query("зону"));
        assert!(is_distinctive_app_query("лейзи медиа делюкс"));
        assert!(is_distinctive_app_query("v2rayng"));
        assert!(!is_distinctive_app_query("браузер"));
        assert!(!is_distinctive_app_query("настройки"));
        assert!(!is_distinctive_app_query("проводник"));
        assert!(!is_distinctive_app_query("какой-то бред"));
        assert!(is_known_app_query("браузер"));
        assert!(is_known_app_query("настройки"));
        assert!(is_known_app_query("проводник"));
        assert!(!is_known_app_query("какой-то бред"));
    }

    #[test]
    fn parses_query_activities_output_with_leanback_priority() {
        let output = "\
20 activities found:
  Activity #0:
    priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true
    com.google.android.youtube.tv/com.google.android.apps.youtube.tv.activity.ShellActivity
  Activity #1:
    priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false
    tv.twitch.android.app/tv.twitch.starshot64.app.StarshotActivity
---JARVIS-APPS---
19 activities found:
  Activity #0:
    com.google.android.youtube.tv/com.google.android.apps.youtube.tv.activity.MainActivity
  Activity #1:
    com.lazycatsoftware.lmd/com.lazycatsoftware.lazymediadeluxe.ActivityStart
    mobi.zona/ru.zona.app.android.MainActivity
";
        let apps = parse_launchable_apps(output);
        let packages: Vec<&str> = apps.iter().map(|a| a.package.as_str()).collect();
        assert_eq!(packages, vec!["com.google.android.youtube.tv", "tv.twitch.android.app", "com.lazycatsoftware.lmd", "mobi.zona"]);
        assert_eq!(
            apps[0].component,
            "com.google.android.youtube.tv/com.google.android.apps.youtube.tv.activity.ShellActivity"
        );
    }

    #[test]
    fn launch_command_is_quoted_and_wakes_tv() {
        let cmd = launch_command("mobi.zona/ru.zona.app.android.MainActivity");
        assert_eq!(
            cmd,
            "input keyevent KEYCODE_WAKEUP; am start -n 'mobi.zona/ru.zona.app.android.MainActivity'"
        );
    }
}
