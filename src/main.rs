//! YaJarvis plugin: управление приставкой Mi Box (Android TV) по ADB
//! и включение видео с YouTube по голосовой команде или инструменту.

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use android_tv::{
    adb::{self, AdbError, KeyManager, Target},
    apps,
    youtube,
};
use jarvis_plugin_sdk::{
    json,
    process::{self, Init},
    Map, Plugin, Response, Value,
};
use tokio::{
    sync::{oneshot, Mutex as AsyncMutex},
    time::Instant,
};

const DEFAULT_HOST: &str = "192.168.0.3";
const DEFAULT_PORT: u16 = 5555;
const DEFAULT_PROXY: &str = "http://127.0.0.1:10809";

const AUTH_HELP: &str = "На телевизоре появилось окно подтверждения ADB. Поставьте галочку «Всегда разрешать…» и нажмите «Разрешить» — действие выполнится автоматически.";

/// Список приложений с кнопкой запуска на телевизоре: сначала LEANBACK-приложения,
/// затем обычные LAUNCHER (на случай нестандартных приложений).
const LIST_APPS_CMD: &str = "cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LEANBACK_LAUNCHER 2>/dev/null; echo ---JARVIS-APPS---; cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER 2>/dev/null";

#[derive(Clone, Debug)]
struct Config {
    host: String,
    port: u16,
    proxy: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            proxy: DEFAULT_PROXY.to_owned(),
        }
    }
}

impl Config {
    fn from_settings(settings: &Map<String, Value>) -> Self {
        let host = settings
            .get("host")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_HOST)
            .to_owned();
        let port = settings
            .get("port")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
            })
            .and_then(|n| u16::try_from(n).ok())
            .filter(|p| *p > 0)
            .unwrap_or(DEFAULT_PORT);
        let proxy = settings
            .get("proxy")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or(DEFAULT_PROXY)
            .to_owned();
        Self { host, port, proxy }
    }

    fn target(&self) -> Target {
        Target {
            host: self.host.clone(),
            port: self.port,
        }
    }
}

struct Inner {
    config: RwLock<Config>,
    keys: Arc<KeyManager>,
    http: AsyncMutex<Option<(String, reqwest::Client)>>,
    /// Операции с телевизором идут по очереди, чтобы пауза не обогнала запуск видео.
    op_lock: AsyncMutex<()>,
    /// Кэш установленных приложений: (адрес приставки, время, список).
    apps_cache: AsyncMutex<Option<(String, Instant, Vec<apps::InstalledApp>)>>,
}

#[derive(Clone)]
struct AndroidTv {
    inner: Arc<Inner>,
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

/// Команда `am start`/`input`/`monkey` напечатала ошибку в объединённый stdout+stderr?
fn shell_reports_error(output: &str) -> bool {
    let text = output.trim();
    if text.is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    lower.starts_with("error")
        || lower.contains("error:")
        || lower.contains("exception")
        || lower.contains("permission denial")
        || lower.contains("monkey aborted")
        || lower.contains("no activities found")
        || lower.contains("does not exist")
}

fn format_video_reply(video: &youtube::Video) -> String {
    match (&video.title, &video.author) {
        (Some(title), Some(author)) => format!(
            "Включаю на телевизоре: «{}» — {}.",
            clip(title, 90),
            clip(author, 50)
        ),
        (Some(title), None) => format!("Включаю на телевизоре: «{}».", clip(title, 90)),
        (None, _) => "Включаю видео на телевизоре.".to_owned(),
    }
}

fn format_status(output: &str) -> String {
    let mut wake: Option<String> = None;
    let mut app: Option<String> = None;
    let mut playback: Option<&'static str> = None;
    for line in output.lines() {
        let line = line.trim();
        if wake.is_none()
            && let Some(pos) = line.find("mWakefulness=")
        {
            let value = line[pos + "mWakefulness=".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("");
            wake = Some(match value {
                "Awake" => "экран включён".to_owned(),
                "Asleep" => "в режиме сна".to_owned(),
                "Dozing" => "в спящем режиме".to_owned(),
                "Dreaming" => "на заставке".to_owned(),
                other if !other.is_empty() => format!("состояние {other}"),
                _ => "состояние неизвестно".to_owned(),
            });
        }
        if app.is_none()
            && (line.contains("topResumedActivity=") || line.contains("mResumedActivity="))
        {
            if line.contains("com.google.android.youtube.tv") {
                app = Some("открыт YouTube".to_owned());
            } else if line.contains("com.spocky.projengmenu")
                || line.contains("com.google.android.tungsten.setupwraith")
                || line.contains("com.google.android.tvlauncher")
            {
                app = Some("главный экран".to_owned());
            } else if line.contains("com.google.android.apps.tv.dreamx") {
                app = Some("заставка".to_owned());
            } else if let Some(pos) = line.find("u0 ") {
                let rest = &line[pos + 3..];
                let pkg = rest.split('/').next().unwrap_or(rest).trim();
                if !pkg.is_empty() {
                    app = Some(format!(
                        "открыто {}",
                        clip(&apps::display_for_package(pkg), 50)
                    ));
                }
            }
        }
        if playback.is_none() && line.contains("state=PlaybackState") {
            if line.contains("state=PLAYING") {
                playback = Some("воспроизведение идёт");
            } else if line.contains("state=PAUSED") {
                playback = Some("пауза");
            } else if line.contains("state=BUFFERING") {
                playback = Some("загрузка");
            }
        }
    }
    let mut parts = vec!["Телевизор".to_owned()];
    match wake {
        Some(w) => parts.push(w),
        None => parts.push("состояние неизвестно".to_owned()),
    }
    if let Some(a) = app {
        parts.push(a);
    }
    if let Some(p) = playback {
        parts.push(p.to_owned());
    }
    format!("{}.", parts.join(", "))
}

fn action_reply(action: &str, steps: u32) -> String {
    match action {
        "pause" => "Пауза на телевизоре.".to_owned(),
        "resume" => "Продолжаю на телевизоре.".to_owned(),
        "toggle" => "Переключил воспроизведение на телевизоре.".to_owned(),
        "home" => "Вернул телевизор на главный экран.".to_owned(),
        "back" => "Нажал «Назад» на телевизоре.".to_owned(),
        "volume_up" => format!("Сделал громче на телевизоре (шагов: {steps})."),
        "volume_down" => format!("Сделал тише на телевизоре (шагов: {steps})."),
        "mute" => "Переключил звук на телевизоре.".to_owned(),
        "next" => "Переключаю на следующий ролик.".to_owned(),
        "previous" => "Переключаю на предыдущий ролик.".to_owned(),
        "youtube" => "Открываю YouTube на телевизоре.".to_owned(),
        "wake" => "Разбудил приставку.".to_owned(),
        _ => "Готово.".to_owned(),
    }
}

fn optimistic_reply(action: &str) -> &'static str {
    match action {
        "pause" => "Ставлю паузу на телевизоре.",
        "resume" => "Продолжаю на телевизоре.",
        "toggle" => "Переключаю воспроизведение на телевизоре.",
        "home" => "Возвращаю телевизор на главный экран.",
        "back" => "Нажимаю «Назад» на телевизоре.",
        "volume_up" => "Делаю громче на телевизоре.",
        "volume_down" => "Делаю тише на телевизоре.",
        "mute" => "Переключаю звук на телевизоре.",
        "next" => "Переключаю ролик на телевизоре.",
        "previous" => "Включаю предыдущий ролик на телевизоре.",
        "youtube" => "Открываю YouTube на телевизоре.",
        "wake" => "Бужу приставку.",
        _ => "Выполняю на телевизоре.",
    }
}

impl AndroidTv {
    fn new(init: Init) -> Self {
        let config = Config::from_settings(&init.settings);
        let keys = Arc::new(KeyManager::new());
        keys.warmup();
        Self {
            inner: Arc::new(Inner {
                config: RwLock::new(config),
                keys,
                http: AsyncMutex::new(None),
                op_lock: AsyncMutex::new(()),
                apps_cache: AsyncMutex::new(None),
            }),
        }
    }

    fn target(&self) -> Target {
        self.inner.config.read().unwrap().target()
    }

    async fn http_client(&self) -> Result<reqwest::Client, String> {
        let proxy = self.inner.config.read().unwrap().proxy.trim().to_owned();
        let mut guard = self.inner.http.lock().await;
        if let Some((cached_proxy, client)) = guard.as_ref()
            && cached_proxy == &proxy
        {
            return Ok(client.clone());
        }
        let client = youtube::build_client(&proxy)?;
        *guard = Some((proxy, client.clone()));
        Ok(client)
    }

    async fn shell(&self, command: &str, budget_ms: u64) -> Result<String, AdbError> {
        let target = self.target();
        adb::run_shell(
            &target,
            &self.inner.keys,
            command,
            Duration::from_millis(budget_ms),
        )
        .await
    }

    async fn installed_apps(&self, force: bool) -> Result<Vec<apps::InstalledApp>, AdbError> {
        let target = self.target();
        let addr = target.addr();
        let mut cache = self.inner.apps_cache.lock().await;
        if !force
            && let Some((cached_addr, at, list)) = cache.as_ref()
            && cached_addr == &addr
            && at.elapsed() < Duration::from_secs(300)
        {
            return Ok(list.clone());
        }
        let output = self.shell(LIST_APPS_CMD, 6000).await?;
        let list = apps::parse_launchable_apps(&output);
        if list.is_empty() {
            return Err(AdbError::Shell("телевизор не вернул список приложений".into()));
        }
        *cache = Some((addr, Instant::now(), list.clone()));
        Ok(list)
    }

    /// Открыть приложение на приставке по названию (Twitch, Lazy Media Deluxe, Зона, …).
    async fn open_app(&self, query: &str) -> String {
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        let installed = match self.installed_apps(false).await {
            Ok(list) => list,
            Err(AdbError::AuthPending) => return AUTH_HELP.to_owned(),
            Err(e) => {
                return format!(
                    "Не удалось получить список приложений телевизора: {}",
                    clip(&e.describe(&target), 200)
                )
            }
        };
        let resolved = match apps::resolve(query, &installed) {
            Ok(app) => app,
            Err(message) => return clip(&message, 480),
        };
        match self.shell(&apps::launch_command(&resolved.component), 5000).await {
            Ok(output) if !shell_reports_error(&output) => {
                format!("Открываю на телевизоре: {}.", resolved.display)
            }
            Ok(output) => {
                // Список приложений мог устареть (приложение обновили/переустановили) —
                // обновляем его один раз и пробуем ещё раз.
                match self.installed_apps(true).await {
                    Ok(fresh) => match apps::resolve(query, &fresh) {
                        Ok(app) if app.component != resolved.component => {
                            match self.shell(&apps::launch_command(&app.component), 5000).await {
                                Ok(out2) if !shell_reports_error(&out2) => {
                                    format!("Открываю на телевизоре: {}.", app.display)
                                }
                                Ok(out2) => format!(
                                    "Телевизор не смог открыть «{}»: {}",
                                    app.display,
                                    clip(out2.trim(), 140)
                                ),
                                Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
                                Err(e) => format!(
                                    "Не удалось открыть приложение на телевизоре: {}",
                                    clip(&e.describe(&target), 220)
                                ),
                            }
                        }
                        Ok(app) => format!(
                            "Телевизор не смог открыть «{}»: {}",
                            app.display,
                            clip(output.trim(), 140)
                        ),
                        Err(message) => clip(&message, 480),
                    },
                    Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
                    Err(e) => format!(
                        "Не удалось обновить список приложений телевизора: {}",
                        clip(&e.describe(&target), 200)
                    ),
                }
            }
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось открыть приложение на телевизоре: {}",
                clip(&e.describe(&target), 220)
            ),
        }
    }

    async fn apps_summary(&self) -> String {
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        match self.installed_apps(false).await {
            Ok(list) => clip(&apps::summary(&list), 480),
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось получить список приложений телевизора: {}",
                clip(&e.describe(&target), 200)
            ),
        }
    }

    /// Найти видео на YouTube и запустить его на приставке.
    async fn play_youtube(&self, query: &str) -> String {
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        let client = match self.http_client().await {
            Ok(client) => client,
            Err(e) => return format!("Не удалось подготовить запрос к YouTube: {}", clip(&e, 160)),
        };
        let resolved = match tokio::time::timeout(Duration::from_secs(7), youtube::resolve(&client, query)).await {
            Ok(Ok(video)) => video,
            Ok(Err(e)) => return format!("Не удалось найти видео на YouTube: {}", clip(&e, 160)),
            Err(_) => return "YouTube не ответил вовремя.".to_owned(),
        };
        let command = format!(
            "input keyevent KEYCODE_WAKEUP; am start -a android.intent.action.VIEW -d 'https://www.youtube.com/watch?v={}'",
            resolved.id
        );
        match self.shell(&command, 5000).await {
            Ok(output) => {
                if shell_reports_error(&output) {
                    format!("Телевизор не принял команду запуска: {}", clip(output.trim(), 140))
                } else {
                    format_video_reply(&resolved)
                }
            }
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось включить на телевизоре: {}",
                clip(&e.describe(&target), 220)
            ),
        }
    }

    async fn connect(&self) -> String {
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        match self.shell("echo connected", 5000).await {
            Ok(output) if output.contains("connected") => {
                format!("Телевизор {} на связи.", target.addr())
            }
            Ok(output) if shell_reports_error(&output) => {
                format!("Телевизор ответил ошибкой: {}", clip(output.trim(), 140))
            }
            Ok(_) => format!("Телевизор {} на связи.", target.addr()),
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось подключиться к телевизору: {}",
                clip(&e.describe(&target), 220)
            ),
        }
    }

    async fn status(&self) -> String {
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        let command = "dumpsys power 2>/dev/null | grep -m1 mWakefulness=; dumpsys activity activities 2>/dev/null | grep -m1 -E 'topResumedActivity|mResumedActivity'; dumpsys media_session 2>/dev/null | grep -A12 'Media button session is com.google.android.youtube.tv/starboard' | grep -m1 state=PlaybackState";
        match self.shell(command, 6000).await {
            Ok(output) => format_status(&output),
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось получить статус телевизора: {}",
                clip(&e.describe(&target), 220)
            ),
        }
    }

    async fn control(&self, action: &str, steps: u32) -> String {
        match action {
            "connect" => return self.connect().await,
            "status" => return self.status().await,
            _ => {}
        }
        let steps = steps.clamp(1, 10);
        let mut commands: Vec<String> = Vec::new();
        match action {
            "pause" => commands.push("input keyevent 127".into()),
            "resume" => commands.push("input keyevent 126".into()),
            "toggle" | "play_pause" => commands.push("input keyevent 85".into()),
            "home" => commands.push("input keyevent KEYCODE_HOME".into()),
            "back" => commands.push("input keyevent KEYCODE_BACK".into()),
            "volume_up" => {
                for _ in 0..steps {
                    commands.push("input keyevent 24".into());
                }
            }
            "volume_down" => {
                for _ in 0..steps {
                    commands.push("input keyevent 25".into());
                }
            }
            "mute" => commands.push("input keyevent 164".into()),
            "next" => commands.push("input keyevent 87".into()),
            "previous" => commands.push("input keyevent 88".into()),
            "youtube" => commands.push(
                "monkey -p com.google.android.youtube.tv -c android.intent.category.LEANBACK_LAUNCHER 1"
                    .into(),
            ),
            "wake" => commands.push("input keyevent KEYCODE_WAKEUP".into()),
            _ => return format!("Неизвестное действие «{}».", clip(action, 40)),
        }
        let command = commands.join("; ");
        let _guard = self.inner.op_lock.lock().await;
        let target = self.target();
        match self.shell(&command, 5000).await {
            Ok(output) if shell_reports_error(&output) => {
                format!("Телевизор не принял команду: {}", clip(output.trim(), 140))
            }
            Ok(_) => action_reply(action, steps),
            Err(AdbError::AuthPending) => AUTH_HELP.to_owned(),
            Err(e) => format!(
                "Не удалось выполнить на телевизоре: {}",
                clip(&e.describe(&target), 220)
            ),
        }
    }

    async fn command(&self, params: Value) -> Result<Value, String> {
        let text = params.as_str().unwrap_or("");
        let Some(intent) = parse_voice(text) else {
            return Ok(Value::Null);
        };
        let me = self.clone();
        match intent {
            Intent::Play(query) => {
                let (tx, rx) = oneshot::channel();
                tokio::spawn(async move {
                    let message = me.play_youtube(&query).await;
                    let _ = tx.send(message);
                });
                let message = wait_or(rx, 1500, "Ищу на YouTube и включаю на телевизоре.".to_owned()).await;
                Ok(json!(message))
            }
            Intent::App(name) => {
                let optimistic = format!("Открываю на телевизоре: {}.", clip(&name, 60));
                let (tx, rx) = oneshot::channel();
                tokio::spawn(async move {
                    let message = me.open_app(&name).await;
                    let _ = tx.send(message);
                });
                let message = wait_or(rx, 1500, optimistic).await;
                Ok(json!(message))
            }
            Intent::Control { action, steps } => {
                let optimistic = optimistic_reply(action).to_owned();
                let (tx, rx) = oneshot::channel();
                let action_owned = action.to_owned();
                tokio::spawn(async move {
                    let message = me.control(&action_owned, steps).await;
                    let _ = tx.send(message);
                });
                let message = wait_or(rx, 1500, optimistic).await;
                Ok(json!(message))
            }
            Intent::Connect => {
                let (tx, rx) = oneshot::channel();
                tokio::spawn(async move {
                    let message = me.control("connect", 1).await;
                    let _ = tx.send(message);
                });
                let message = wait_or(rx, 1600, "Подключаюсь к телевизору…".to_owned()).await;
                Ok(json!(message))
            }
            Intent::Status => {
                let (tx, rx) = oneshot::channel();
                tokio::spawn(async move {
                    let message = me.control("status", 1).await;
                    let _ = tx.send(message);
                });
                let message = wait_or(rx, 1500, "Смотрю, что на телевизоре…".to_owned()).await;
                Ok(json!(message))
            }
        }
    }

    async fn tool(&self, params: Value) -> Result<Value, String> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params.get("arguments").cloned().unwrap_or(Value::Null);
        match name {
            "tv_youtube" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if query.is_empty() {
                    return Ok(json!("Не указано, что включить на телевизоре."));
                }
                let me = self.clone();
                let message = tokio::time::timeout(Duration::from_secs(13), async move {
                    me.play_youtube(&query).await
                })
                .await
                .unwrap_or_else(|_| "Телевизор или YouTube не ответили вовремя. Попробуйте ещё раз.".into());
                Ok(json!(message))
            }
            "tv_control" => {
                let action = args
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if action.is_empty() {
                    return Ok(json!("Не указано действие для телевизора."));
                }
                let steps = args
                    .get("steps")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 10) as u32;
                let me = self.clone();
                let message = tokio::time::timeout(Duration::from_secs(12), async move {
                    me.control(&action, steps).await
                })
                .await
                .unwrap_or_else(|_| "Телевизор не ответил вовремя. Попробуйте ещё раз.".into());
                Ok(json!(message))
            }
            "tv_app" => {
                let app = args
                    .get("app")
                    .or_else(|| args.get("query"))
                    .or_else(|| args.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if app.is_empty() {
                    return Ok(json!("Не указано, какое приложение открыть на телевизоре."));
                }
                let me = self.clone();
                let message = tokio::time::timeout(Duration::from_secs(12), async move {
                    me.open_app(&app).await
                })
                .await
                .unwrap_or_else(|_| "Телевизор не ответил вовремя. Попробуйте ещё раз.".into());
                Ok(json!(message))
            }
            _ => Err("Неизвестный инструмент.".into()),
        }
    }

    async fn panel_action(&self, params: Value) -> Result<Value, String> {
        let action = params.get("action").and_then(Value::as_str).unwrap_or("");
        let step = params.get("step").and_then(Value::as_str).unwrap_or("");
        let value = params.get("value").and_then(Value::as_str).unwrap_or("").trim();
        let message = match action {
            "search" => {
                if step != "query" {
                    return Ok(json!({
                        "message": "Введите название видео или ссылку YouTube — включу на телевизоре.",
                        "prompt": {
                            "step": "query",
                            "type": "text",
                            "label": "Что включить на телевизоре?"
                        }
                    }));
                }
                if value.is_empty() {
                    "Пустой запрос. Введите название видео или ссылку.".to_owned()
                } else {
                    let value = value.to_owned();
                    tokio::time::timeout(Duration::from_secs(15), async {
                        self.play_youtube(&value).await
                    })
                    .await
                    .unwrap_or_else(|_| "Телевизор или YouTube не ответили вовремя.".into())
                }
            }
            "pause" => self.control("pause", 1).await,
            "resume" => self.control("resume", 1).await,
            "home" => self.control("home", 1).await,
            "volume-up" => self.control("volume_up", 2).await,
            "volume-down" => self.control("volume_down", 2).await,
            "youtube" => self.control("youtube", 1).await,
            "back" => self.control("back", 1).await,
            "status" => self.control("status", 1).await,
            "connect" => self.control("connect", 1).await,
            "app" => {
                if step != "query" {
                    return Ok(json!({
                        "message": "Введите название приложения — открою его на телевизоре.",
                        "prompt": {
                            "step": "query",
                            "type": "text",
                            "label": "Какое приложение открыть на телевизоре?"
                        }
                    }));
                }
                if value.is_empty() {
                    "Пустой запрос. Введите название приложения или имя пакета.".to_owned()
                } else {
                    let value = value.to_owned();
                    tokio::time::timeout(Duration::from_secs(15), async {
                        self.open_app(&value).await
                    })
                    .await
                    .unwrap_or_else(|_| "Телевизор не ответил вовремя.".into())
                }
            }
            "apps" => self.apps_summary().await,
            _ => "Неизвестное действие.".to_owned(),
        };
        Ok(json!({ "message": clip(&message, 480) }))
    }
}

async fn wait_or(mut rx: oneshot::Receiver<String>, millis: u64, fallback: String) -> String {
    match tokio::time::timeout(Duration::from_millis(millis), &mut rx).await {
        Ok(Ok(message)) => message,
        _ => fallback,
    }
}

impl Plugin for AndroidTv {
    fn request(&self, method: &str, params: Value) -> Response<'_> {
        let method = method.to_owned();
        Box::pin(async move {
            match method.as_str() {
                "command" => self.command(params).await,
                "tool" => self.tool(params).await,
                "panel.action" => self.panel_action(params).await,
                _ => Ok(Value::Null),
            }
        })
    }

    fn tools(&self) -> Vec<Value> {
        vec![tool_youtube_def(), tool_app_def(), tool_control_def()]
    }

    fn configure(&self, settings: Map<String, Value>) {
        let config = Config::from_settings(&settings);
        eprintln!(
            "android-tv: настройки — {}:{}, прокси: {}",
            config.host,
            config.port,
            if config.proxy.is_empty() { "нет" } else { &config.proxy }
        );
        if let Ok(mut guard) = self.inner.config.write() {
            *guard = config;
        }
    }
}

fn tool_youtube_def() -> Value {
    json!({
        "type": "function",
        "name": "tv_youtube",
        "description": "Включает видео на телевизоре (приставка Mi Box) по названию или ссылке YouTube: сам ищет подходящий ролик и запускает его. ОБЯЗАТЕЛЬНО используй этот инструмент для просьб включить, поставить, показать или найти видео, ролик, клип, фильм, трейлер, передачу или трансляцию НА ТЕЛЕВИЗОРЕ, НА ПРИСТАВКЕ, НА МИ БОКСЕ или НА ЮТУБЕ (даже если просто сказано «включи … на ютубе»). Для музыки и песен на колонке используй музыкальный инструмент, не этот. Параметр query — название видео, поисковый запрос или ссылка YouTube.",
        "parameters": {
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Название видео, поисковый запрос или ссылка YouTube"
                }
            },
            "required": ["query"]
        }
    })
}

fn tool_app_def() -> Value {
    json!({
        "type": "function",
        "name": "tv_app",
        "description": "Открывает приложение на телевизоре (приставка Mi Box): Twitch, Lazy Media Deluxe, Зона, Кинопоиск, Okko, RUTUBE, VK Видео, YouTube, YouTube Music, TorrServe, Lime IPTV, Projectivy, Настройки, v2rayNG, Karing, браузер и любые другие установленные приложения. Сам находит приложение на приставке по русскому или английскому названию (можно передать имя пакета). Используй для просьб открыть, запустить или включить приложение, программу, лаунчер НА ТЕЛЕВИЗОРЕ, НА ПРИСТАВКЕ, НА МИ БОКСЕ, а также для коротких команд «открой Twitch», «открой Зону», «запусти Lazy Media Deluxe». Для включения видео на YouTube используй tv_youtube.",
        "parameters": {
            "type": "object",
            "properties": {
                "app": {
                    "type": "string",
                    "description": "Название приложения (например Twitch, Lazy Media Deluxe, Зона, Кинопоиск, YouTube Music) или имя пакета"
                }
            },
            "required": ["app"]
        }
    })
}

fn tool_control_def() -> Value {
    json!({
        "type": "function",
        "name": "tv_control",
        "description": "Управляет телевизором (приставка Mi Box): пауза, продолжить, переключить воспроизведение, на главный экран, назад, громче, тише, выключить или включить звук, следующий или предыдущий ролик, открыть YouTube, разбудить, статус, подключиться (ADB-авторизация). Для открытия приложений (Twitch, Lazy Media Deluxe, Зона и т.п.) используй tv_app. Используй tv_control, когда действие относится к телевизору, приставке или YouTube.",
        "parameters": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": [
                        "pause",
                        "resume",
                        "toggle",
                        "home",
                        "back",
                        "volume_up",
                        "volume_down",
                        "mute",
                        "next",
                        "previous",
                        "youtube",
                        "wake",
                        "status",
                        "connect"
                    ],
                    "description": "Действие на телевизоре"
                },
                "steps": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 10,
                    "description": "Число шагов громкости для volume_up или volume_down (по умолчанию 1)"
                }
            },
            "required": ["action"]
        }
    })
}

// ------------------------- разбор голосовых фраз -------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Intent {
    Play(String),
    App(String),
    Control {
        action: &'static str,
        steps: u32,
    },
    Connect,
    Status,
}

const PLAY_VERBS: &[&str] = &[
    "давай",
    "давайте",
    "включи",
    "включить",
    "включим",
    "поставь",
    "поставить",
    "поставим",
    "запусти",
    "запустить",
    "запустим",
    "покажи",
    "показать",
    "покажем",
    "найди",
    "найти",
    "воспроизведи",
    "воспроизвести",
    "открой",
    "открыть",
    "открывай",
    "запускай",
    "загрузи",
    "загрузить",
    "вруби",
    "врубить",
    "врубим",
    "посмотрим",
    "глянем",
    "стартуй",
    "стартовать",
];

const OPEN_VERBS: &[&str] = &[
    "открой",
    "открыть",
    "открывай",
    "запусти",
    "запустить",
    "запускай",
    "загрузи",
    "загрузить",
    "стартуй",
    "стартовать",
];

fn is_media_noun(word: &str) -> bool {
    matches!(
        word,
        "видео"
            | "ролик"
            | "ролика"
            | "клип"
            | "клипа"
            | "песню"
            | "песни"
            | "песня"
            | "трек"
            | "музыку"
            | "фильм"
            | "передачу"
    )
}

/// Слова, после которых «открой/запусти» — это поиск видео на YouTube,
/// а не запуск приложения.
fn is_media_word(word: &str) -> bool {
    is_media_noun(word)
        || matches!(
            word,
            "трейлер"
                | "трейлера"
                | "мультфильм"
                | "мультик"
                | "сериал"
                | "сериала"
                | "концерт"
                | "стрим"
                | "кино"
                | "фильма"
                | "ролики"
                | "клипы"
        )
}

fn is_tv_word(word: &str) -> bool {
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
    )
}

fn is_youtube_word(word: &str) -> bool {
    word.starts_with("ютуб")
        || word.starts_with("ютьюб")
        || word == "youtube"
        || word.starts_with("youtube.")
        || word.starts_with("www.youtube.")
        || word.starts_with("youtu.be")
        || word.contains("youtube.com")
}

fn looks_like_url(word: &str) -> bool {
    word.starts_with("http://")
        || word.starts_with("https://")
        || word.contains("youtube.com")
        || word.contains("youtu.be")
}

fn is_mi_box_pair(first: &str, second: &str) -> bool {
    matches!(first, "ми" | "mi")
        && matches!(second, "бокс" | "боксе" | "бокса" | "боксу" | "боксом" | "box" | "boxe")
}

/// Название приложения из фразы: без глаголов, «приложение», «на телевизоре» и т.п.
fn extract_app_query(words: &[&str], lower: &[String], ctx: &[bool]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for i in 0..words.len() {
        let raw = words[i];
        let low = lower[i].as_str();
        if looks_like_url(raw) {
            out.push(raw);
            continue;
        }
        if ctx[i] || PLAY_VERBS.contains(&low) || OPEN_VERBS.contains(&low) {
            continue;
        }
        if matches!(
            low,
            "пожалуйста"
                | "мне"
                | "нам"
                | "моем"
                | "нашем"
                | "мой"
                | "наш"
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
                | "установку"
                | "утилиту"
        ) {
            continue;
        }
        if matches!(low, "на" | "в" | "во" | "с" | "из" | "по" | "через" | "для" | "и")
            && i + 1 < words.len()
            && ctx[i + 1]
        {
            continue;
        }
        out.push(raw);
    }
    out.join(" ").trim().to_owned()
}

fn parse_voice(text: &str) -> Option<Intent> {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '/' | '&' | '=' | '?')))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return None;
    }
    let lower: Vec<String> = words
        .iter()
        .map(|w| w.to_lowercase().replace('ё', "е"))
        .collect();
    let n = words.len();

    // Слова, относящиеся к телевизору/приставке/YouTube, чтобы не тащить их в поисковый запрос.
    let mut ctx = vec![false; n];
    for i in 0..n {
        if looks_like_url(words[i]) {
            continue;
        }
        if is_tv_word(&lower[i]) || is_youtube_word(&lower[i]) {
            ctx[i] = true;
        }
    }
    for i in 0..n.saturating_sub(1) {
        if !looks_like_url(words[i])
            && !looks_like_url(words[i + 1])
            && is_mi_box_pair(&lower[i], &lower[i + 1])
        {
            ctx[i] = true;
            ctx[i + 1] = true;
        }
    }
    let has_tv = (0..n).any(|i| is_tv_word(&lower[i]))
        || (0..n.saturating_sub(1)).any(|i| is_mi_box_pair(&lower[i], &lower[i + 1]));
    let has_yt = lower.iter().any(|w| is_youtube_word(w));

    let has = |needle: &str| lower.iter().any(|w| w == needle);
    let joined = format!(" {} ", lower.join(" "));
    let contains_phrase = |phrase: &str| joined.contains(&format!(" {phrase} "));
    let has_play_verb = lower.iter().any(|w| PLAY_VERBS.contains(&w.as_str()));
    let open_verb = lower.iter().any(|w| OPEN_VERBS.contains(&w.as_str()));
    let explicit_app = has("приложение")
        || has("приложения")
        || has("приложении")
        || has("программу")
        || has("программа")
        || has("прогу")
        || has("апп")
        || has("app")
        || has("утилиту");
    let music_word = lower.iter().any(|w| {
        matches!(
            w.as_str(),
            "music" | "музыка" | "музыку" | "музыки" | "мьюзик" | "мюзик"
        )
    });
    let yt_word = lower
        .iter()
        .any(|w| !looks_like_url(w) && is_youtube_word(w));
    let yt_music = yt_word && music_word;

    let app_query = extract_app_query(&words, &lower, &ctx);
    let app_query_norm = app_query.to_lowercase().replace('ё', "е");
    let app_has_media = app_query_norm.split_whitespace().any(is_media_word);
    let app_ok = !app_has_media || apps::is_exact_app_query(&app_query);

    if !has_tv && !has_yt {
        // Без слов про ТВ/YouTube перехватываем только явные «открой <известное приложение>».
        if (open_verb || explicit_app)
            && has_play_verb
            && !app_query.is_empty()
            && !app_has_media
            && apps::is_distinctive_app_query(&app_query)
        {
            return Some(Intent::App(app_query));
        }
        return None;
    }

    if has_tv
        && (has("подключи")
            || has("подключить")
            || has("подключись")
            || has("соединись")
            || has("соединить")
            || has("авторизуй")
            || has("подключение"))
    {
        return Some(Intent::Connect);
    }

    if has_tv
        && (has("статус")
            || has("проверь")
            || has("проверить")
            || contains_phrase("что на телевизоре")
            || contains_phrase("что сейчас на телевизоре")
            || contains_phrase("что играет на телевизоре")
            || contains_phrase("что идет на телевизоре")
            || contains_phrase("что сейчас идет на телевизоре")
            || contains_phrase("что включено на телевизоре")
            || contains_phrase("что показывают на телевизоре")
            || contains_phrase("что показывает телевизор"))
    {
        return Some(Intent::Status);
    }

    if contains_phrase("плей пауза")
        || contains_phrase("пауза плей")
        || contains_phrase("плей или пауза")
        || contains_phrase("переключи воспроизведение")
        || contains_phrase("пауза/плей")
    {
        return Some(Intent::Control {
            action: "toggle",
            steps: 1,
        });
    }
    if has("пауза") || has("паузу") || has("приостанови") || has("приостановить") {
        return Some(Intent::Control {
            action: "pause",
            steps: 1,
        });
    }
    if has("продолжи")
        || has("продолжить")
        || has("возобнови")
        || has("возобновить")
        || (has("плей") && !open_verb && !explicit_app && !has("маркет") && !has("гугл"))
        || contains_phrase("сними с паузы")
        || contains_phrase("с паузы")
        || (has("воспроизведение")
            && (has("запусти")
                || has("включи")
                || has("запустить")
                || has("включить")
                || has("продолжи")
                || has("продолжить")))
    {
        return Some(Intent::Control {
            action: "resume",
            steps: 1,
        });
    }
    let home_phrase = has("домой")
        || contains_phrase("на главный экран")
        || contains_phrase("главный экран")
        || contains_phrase("на домашний экран")
        || contains_phrase("домашний экран")
        || contains_phrase("в меню");
    if (home_phrase && !has_play_verb)
        || contains_phrase("верни на главный экран")
        || contains_phrase("нажми домой")
        || contains_phrase("нажми главный экран")
    {
        return Some(Intent::Control {
            action: "home",
            steps: 1,
        });
    }
    let back_phrase = has("назад")
        || contains_phrase("вернись назад")
        || contains_phrase("кнопку назад")
        || contains_phrase("кнопка назад");
    if (back_phrase && !has_play_verb) || contains_phrase("нажми назад") {
        return Some(Intent::Control {
            action: "back",
            steps: 1,
        });
    }
    if contains_phrase("выключи звук")
        || contains_phrase("отключи звук")
        || contains_phrase("без звука")
        || contains_phrase("заглуши")
        || contains_phrase("выключи громкость")
        || contains_phrase("включи звук")
        || contains_phrase("верни звук")
        || contains_phrase("приглуши")
    {
        return Some(Intent::Control {
            action: "mute",
            steps: 1,
        });
    }
    if has("громче")
        || has("погромче")
        || contains_phrase("прибавь звук")
        || contains_phrase("увеличь звук")
        || contains_phrase("добавь звук")
        || contains_phrase("сделай громче")
        || contains_phrase("прибавь громкость")
        || contains_phrase("увеличь громкость")
        || contains_phrase("добавь громкость")
        || contains_phrase("подними громкость")
        || contains_phrase("громкость побольше")
        || contains_phrase("звук побольше")
    {
        return Some(Intent::Control {
            action: "volume_up",
            steps: 2,
        });
    }
    if has("тише")
        || has("потише")
        || contains_phrase("убавь звук")
        || contains_phrase("уменьши звук")
        || contains_phrase("сделай тише")
        || contains_phrase("убавь громкость")
        || contains_phrase("уменьши громкость")
        || contains_phrase("снизь громкость")
        || contains_phrase("громкость поменьше")
        || contains_phrase("звук поменьше")
    {
        return Some(Intent::Control {
            action: "volume_down",
            steps: 2,
        });
    }
    if has("следующий")
        || has("следующее")
        || has("следующую")
        || has("дальше")
        || has("переключи")
        || has("переключить")
    {
        return Some(Intent::Control {
            action: "next",
            steps: 1,
        });
    }
    if has("предыдущий") || has("предыдущее") || has("предыдущую") || has("предыдущая") {
        return Some(Intent::Control {
            action: "previous",
            steps: 1,
        });
    }

    // --- открытие приложений на телевизоре ---
    if yt_music && (has_tv || open_verb) {
        return Some(Intent::App("youtube music".into()));
    }
    if has_tv && open_verb && !app_query.is_empty() && app_ok {
        return Some(Intent::App(app_query));
    }
    if has_tv && has_play_verb && explicit_app && !app_query.is_empty() && app_ok {
        return Some(Intent::App(app_query));
    }
    if has_tv
        && has_play_verb
        && !open_verb
        && !app_query.is_empty()
        && app_ok
        && apps::is_known_app_query(&app_query)
    {
        return Some(Intent::App(app_query));
    }
    if !has_tv && yt_music {
        // «включи ютуб музыку» без слов про телевизор — это музыка на колонке.
        return None;
    }

    if !has_play_verb {
        return None;
    }

    // Собираем поисковый запрос: убираем глагол, слова про ТВ/YouTube и
    // предлоги, которые к ним относятся («на ютубе», «на телевизоре», «с ютуба»).
    // Предлоги внутри названия («клип с Егором Кридом») сохраняются.
    let is_link_prep = |w: &str| matches!(w, "на" | "в" | "во" | "с" | "из" | "по" | "через" | "для" | "и");
    let mut query_words: Vec<&str> = Vec::new();
    for i in 0..n {
        let raw = words[i];
        let low = lower[i].as_str();
        if looks_like_url(raw) {
            query_words.push(raw);
            continue;
        }
        if ctx[i] || PLAY_VERBS.contains(&low) {
            continue;
        }
        if matches!(
            low,
            "пожалуйста"
                | "мне"
                | "нам"
                | "моем"
                | "нашем"
                | "мой"
                | "наш"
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
                | "установку"
                | "утилиту"
        ) {
            continue;
        }
        if is_link_prep(low) && i + 1 < n && ctx[i + 1] {
            continue;
        }
        query_words.push(raw);
    }
    let has_meaningful = query_words.iter().any(|w| {
        let l = w.to_lowercase().replace('ё', "е");
        let base = l.split('-').next().unwrap_or(&l);
        !matches!(
            base,
            "что" | "какой" | "какую" | "какое" | "какие" | "любой" | "любую" | "любое" | "нибудь" | "то" | "либо"
        ) && !is_media_noun(&l)
    });
    if let Some(url) = query_words.iter().find(|w| looks_like_url(w)) {
        return Some(Intent::Play((*url).to_owned()));
    }
    if has_meaningful {
        return Some(Intent::Play(query_words.join(" ").trim().to_owned()));
    }
    if has_yt {
        return Some(Intent::Control {
            action: "youtube",
            steps: 1,
        });
    }
    if has_tv
        && (has("включи")
            || has("включить")
            || has("включим")
            || has("разбуди")
            || has("буди")
            || has("проснись"))
    {
        return Some(Intent::Control {
            action: "wake",
            steps: 1,
        });
    }
    None
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> std::io::Result<()> {
    process::serve(|init| Ok(Box::new(AndroidTv::new(init)) as Box<dyn Plugin>)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Option<Intent> {
        Some(Intent::App(name.to_owned()))
    }

    #[test]
    fn parses_play_phrases() {
        assert_eq!(
            parse_voice("включи видео кота на ютубе"),
            Some(Intent::Play("видео кота".into()))
        );
        assert_eq!(
            parse_voice("поставь на телевизоре интерстеллар трейлер"),
            Some(Intent::Play("интерстеллар трейлер".into()))
        );
        assert_eq!(
            parse_voice("включи на ютубе linkin park numb"),
            Some(Intent::Play("linkin park numb".into()))
        );
        assert_eq!(
            parse_voice("включи на телевизоре клип с егором кридом"),
            Some(Intent::Play("клип с егором кридом".into()))
        );
        assert_eq!(
            parse_voice("включи трейлер назад в будущее на ютубе"),
            Some(Intent::Play("трейлер назад в будущее".into()))
        );
        assert_eq!(
            parse_voice("поставь на ми боксе видео про котов"),
            Some(Intent::Play("видео про котов".into()))
        );
        assert_eq!(
            parse_voice("включи на ютубе ссылку https://youtu.be/dQw4w9WgXcQ"),
            Some(Intent::Play("https://youtu.be/dQw4w9WgXcQ".into()))
        );
        assert_eq!(
            parse_voice("давай включим на ютубе что-нибудь интересное"),
            Some(Intent::Play("что-нибудь интересное".into()))
        );
    }

    #[test]
    fn parses_controls_only_with_tv_context() {
        assert_eq!(parse_voice("пауза"), None);
        assert_eq!(parse_voice("громче"), None);
        assert_eq!(
            parse_voice("поставь на паузу на телевизоре"),
            Some(Intent::Control {
                action: "pause",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("телевизор на паузу"),
            Some(Intent::Control {
                action: "pause",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("сделай громче на телевизоре"),
            Some(Intent::Control {
                action: "volume_up",
                steps: 2
            })
        );
        assert_eq!(
            parse_voice("убавь громкость на приставке"),
            Some(Intent::Control {
                action: "volume_down",
                steps: 2
            })
        );
        assert_eq!(
            parse_voice("включи звук на телевизоре"),
            Some(Intent::Control {
                action: "mute",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("открой ютуб на телевизоре"),
            Some(Intent::Control {
                action: "youtube",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("включи ютуб на телевизоре"),
            Some(Intent::Control {
                action: "youtube",
                steps: 1
            })
        );
        assert_eq!(parse_voice("подключи телевизор"), Some(Intent::Connect));
        assert_eq!(
            parse_voice("включи телевизор"),
            Some(Intent::Control {
                action: "wake",
                steps: 1
            })
        );
        assert_eq!(parse_voice("статус телевизора"), Some(Intent::Status));
        assert_eq!(
            parse_voice("на телевизоре нажми назад"),
            Some(Intent::Control {
                action: "back",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("верни на главный экран телевизор"),
            Some(Intent::Control {
                action: "home",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("переключи на следующий ролик на телевизоре"),
            Some(Intent::Control {
                action: "next",
                steps: 1
            })
        );
    }

    #[test]
    fn ignores_music_without_tv_context() {
        assert_eq!(parse_voice("включи группу кино"), None);
        assert_eq!(parse_voice("включи песню группа крови"), None);
        assert_eq!(parse_voice("выключи подсветку на столе"), None);
        assert_eq!(parse_voice("включи видео на мониторе"), None);
        assert_eq!(parse_voice("включи ютуб музыку"), None);
    }

    #[test]
    fn generic_youtube_requests_open_app() {
        assert_eq!(
            parse_voice("включи видео на ютубе"),
            Some(Intent::Control {
                action: "youtube",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("включи ютуб"),
            Some(Intent::Control {
                action: "youtube",
                steps: 1
            })
        );
        assert_eq!(
            parse_voice("включи что-нибудь на ютубе"),
            Some(Intent::Control {
                action: "youtube",
                steps: 1
            })
        );
    }

    #[test]
    fn parses_app_phrases() {
        assert_eq!(parse_voice("открой на телевизоре Twitch"), app("Twitch"));
        assert_eq!(
            parse_voice("запусти лейзи медиа делюкс на приставке"),
            app("лейзи медиа делюкс")
        );
        assert_eq!(parse_voice("открой зону на телике"), app("зону"));
        assert_eq!(parse_voice("открой twitch"), app("twitch"));
        assert_eq!(parse_voice("включи зону на телевизоре"), app("зону"));
        assert_eq!(
            parse_voice("включи на телевизоре lazy media deluxe"),
            app("lazy media deluxe")
        );
        assert_eq!(
            parse_voice("включи приложение Twitch на телевизоре"),
            app("Twitch")
        );
        assert_eq!(
            parse_voice("открой кинопоиск на телевизоре"),
            app("кинопоиск")
        );
        assert_eq!(
            parse_voice("открой вк видео на телевизоре"),
            app("вк видео")
        );
        assert_eq!(
            parse_voice("открой плей маркет на телевизоре"),
            app("плей маркет")
        );
        assert_eq!(
            parse_voice("открой youtube music на телевизоре"),
            app("youtube music")
        );
        assert_eq!(
            parse_voice("включи ютуб музыку на телевизоре"),
            app("youtube music")
        );
        assert_eq!(
            parse_voice("открой браузер на телевизоре"),
            app("браузер")
        );
        assert_eq!(parse_voice("открой браузер"), None);
        assert_eq!(parse_voice("включи twitch"), None);
    }

    #[test]
    fn app_phrases_do_not_break_video_play() {
        assert_eq!(
            parse_voice("открой на телевизоре трейлер интерстеллар"),
            Some(Intent::Play("трейлер интерстеллар".into()))
        );
        assert_eq!(
            parse_voice("включи на телевизоре фильм зона"),
            Some(Intent::Play("фильм зона".into()))
        );
        assert_eq!(
            parse_voice("открой на ютубе twitch"),
            Some(Intent::Play("twitch".into()))
        );
    }
}
