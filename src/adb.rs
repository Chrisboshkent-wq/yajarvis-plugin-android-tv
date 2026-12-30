//! Minimal ADB-over-TCP client (CNXN/AUTH/OPEN/WRTE/OKAY/CLSE) for Android TV.
//! Поддерживает RSA-авторизацию (SHA1 PKCS#1 v1.5) и выполнение shell-команд.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use base64::Engine;
use rsa::{
    pkcs8::{DecodePrivateKey, EncodePrivateKey},
    rand_core::OsRng,
    traits::PublicKeyParts,
    BigUint, Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey,
};
use sha1::Sha1;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::OnceCell,
    time::{timeout, Instant},
};

const AUTH: u32 = u32::from_le_bytes(*b"AUTH");
const CNXN: u32 = u32::from_le_bytes(*b"CNXN");
const OPEN: u32 = u32::from_le_bytes(*b"OPEN");
const OKAY: u32 = u32::from_le_bytes(*b"OKAY");
const WRTE: u32 = u32::from_le_bytes(*b"WRTE");
const CLSE: u32 = u32::from_le_bytes(*b"CLSE");

const VERSION: u32 = 0x0100_0000;
const MAX_PAYLOAD: u32 = 1024 * 1024;
const AUTH_TOKEN: u32 = 1;
const AUTH_SIGNATURE: u32 = 2;
const AUTH_RSAPUBLICKEY: u32 = 3;
const MAX_SHELL_OUTPUT: usize = 128 * 1024;
const MAX_PACKET_DATA: u32 = 4 * 1024 * 1024;

/// Идёт ожидание подтверждения ADB-ключа на телевизоре (окно «Разрешить отладку»).
static AUTH_PENDING: AtomicBool = AtomicBool::new(false);

pub fn auth_pending() -> bool {
    AUTH_PENDING.load(Ordering::SeqCst)
}

#[derive(Clone, Debug)]
pub struct Target {
    pub host: String,
    pub port: u16,
}

impl Target {
    pub fn addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone)]
pub enum AdbError {
    AuthPending,
    Timeout,
    Closed,
    Key(String),
    Connect(String),
    Io(String),
    Crypto(String),
    Protocol(String),
    Shell(String),
}

impl AdbError {
    /// Короткое описание для голосового ответа / инструмента.
    pub fn describe(&self, target: &Target) -> String {
        match self {
            AdbError::AuthPending => {
                "на телевизоре нужно подтвердить доступ ADB (окно «Разрешить отладку»)".into()
            }
            AdbError::Timeout => "телевизор не ответил вовремя".into(),
            AdbError::Closed => "телевизор закрыл соединение".into(),
            AdbError::Key(e) => format!("ошибка ключа ADB: {e}"),
            AdbError::Connect(e) => format!(
                "не удалось подключиться к {} (проверьте, что приставка включена и в той же Wi-Fi сети): {e}",
                target.addr()
            ),
            AdbError::Io(e) => format!("сетевая ошибка ADB: {e}"),
            AdbError::Crypto(e) => format!("ошибка подписи ADB: {e}"),
            AdbError::Protocol(e) => format!("ошибка протокола ADB: {e}"),
            AdbError::Shell(e) => format!("ошибка команды на телевизоре: {e}"),
        }
    }
}

impl std::fmt::Display for AdbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdbError::AuthPending => write!(f, "ожидается подтверждение ADB на телевизоре"),
            AdbError::Timeout => write!(f, "таймаут ADB"),
            AdbError::Closed => write!(f, "соединение ADB закрыто"),
            AdbError::Key(e) => write!(f, "ключ: {e}"),
            AdbError::Connect(e) => write!(f, "подключение: {e}"),
            AdbError::Io(e) => write!(f, "ввод-вывод: {e}"),
            AdbError::Crypto(e) => write!(f, "подпись: {e}"),
            AdbError::Protocol(e) => write!(f, "протокол: {e}"),
            AdbError::Shell(e) => write!(f, "shell: {e}"),
        }
    }
}

/// RSA-ключ ADB и строка публичного ключа в формате Android.
pub struct AdbKey {
    private: RsaPrivateKey,
    /// base64(android_pubkey) + " jarvis@midi" — как в adbkey.pub.
    pubkey_auth: Vec<u8>,
    pubkey_line: String,
}

impl AdbKey {
    fn from_private(private: RsaPrivateKey) -> Result<Self, String> {
        let pubkey_line = android_pubkey_string(&private)?;
        Ok(Self {
            pubkey_auth: pubkey_line.as_bytes().to_vec(),
            pubkey_line,
            private,
        })
    }

    fn sign(&self, token: &[u8]) -> Result<Vec<u8>, AdbError> {
        // ADB передаёт 20-байтовый токен, который подписывается как уже
        // готовый SHA-1 дайджест (PKCS#1 v1.5 + DigestInfo SHA-1), без
        // повторного хеширования.
        if token.len() != 20 {
            return Err(AdbError::Crypto(format!(
                "неожиданная длина токена ADB: {} байт",
                token.len()
            )));
        }
        self.private
            .sign(Pkcs1v15Sign::new::<Sha1>(), token)
            .map_err(|e| AdbError::Crypto(e.to_string()))
    }
}

fn mod_inverse_2_32(a: u32) -> u32 {
    // a нечётное; Ньютон: x = x * (2 - a*x) mod 2^32.
    let mut x = 1u32;
    for _ in 0..5 {
        x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x)));
    }
    x
}

fn fixed_le(value: &BigUint, size: usize) -> Result<Vec<u8>, String> {
    let mut bytes = value.to_bytes_le();
    if bytes.len() > size {
        return Err(format!("число длиннее {size} байт"));
    }
    bytes.resize(size, 0);
    Ok(bytes)
}

/// Публичный ключ в бинарном формате Android (524 байта) → base64 + " jarvis@midi".
fn android_pubkey_string(private: &RsaPrivateKey) -> Result<String, String> {
    let public = RsaPublicKey::from(private);
    let n = public.n();
    let e = public.e();
    let modulus = fixed_le(n, 256)?;
    let n0 = u32::from_le_bytes([modulus[0], modulus[1], modulus[2], modulus[3]]);
    let inv = mod_inverse_2_32(n0);
    let n0inv = inv.wrapping_neg();
    // rr = (2^2048)^2 mod n = 2^4096 mod n
    let rr_num = (BigUint::from(1u8) << 4096usize) % n;
    let rr = fixed_le(&rr_num, 256)?;
    let exp = fixed_le(e, 4)?;
    let mut raw = Vec::with_capacity(524);
    raw.extend_from_slice(&64u32.to_le_bytes()); // 2048 / 32 слов
    raw.extend_from_slice(&n0inv.to_le_bytes());
    raw.extend_from_slice(&modulus);
    raw.extend_from_slice(&rr);
    raw.extend_from_slice(&exp);
    if raw.len() != 524 {
        return Err("неверный размер публичного ключа Android".into());
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    Ok(format!("{b64} jarvis@midi"))
}

fn default_key_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    let base = std::env::current_dir().unwrap_or_else(|_| ".".into());
    (base.join("adbkey.pk8"), base.join("adbkey.pub"))
}

fn load_or_create_key() -> Result<AdbKey, String> {
    let (key_path, pub_path) = default_key_paths();
    if key_path.exists() {
        let bytes = std::fs::read(&key_path).map_err(|e| format!("чтение {}: {e}", key_path.display()))?;
        let private = RsaPrivateKey::from_pkcs8_der(&bytes)
            .map_err(|e| format!("разбор {}: {e}", key_path.display()))?;
        let key = AdbKey::from_private(private)?;
        // Обновим .pub, если он отсутствует (не перезаписываем существующий без нужды).
        if !pub_path.exists() {
            let _ = write_private_file(&pub_path, format!("{}\n", key.pubkey_line).as_bytes(), false);
        }
        return Ok(key);
    }
    eprintln!("android-tv: генерирую новый RSA-ключ ADB (2048 бит)");
    let mut rng = OsRng;
    let private = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| format!("генерация RSA-ключа: {e}"))?;
    let der = private
        .to_pkcs8_der()
        .map_err(|e| format!("сериализация RSA-ключа: {e}"))?;
    let key = AdbKey::from_private(private)?;
    write_private_file(&key_path, der.as_bytes(), true)
        .map_err(|e| format!("запись {}: {e}", key_path.display()))?;
    write_private_file(&pub_path, format!("{}\n", key.pubkey_line).as_bytes(), false)
        .map_err(|e| format!("запись {}: {e}", pub_path.display()))?;
    eprintln!("android-tv: ключ ADB сохранён в {}", key_path.display());
    Ok(key)
}

fn write_private_file(path: &Path, data: &[u8], secret: bool) -> std::io::Result<()> {
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp_name);
    std::fs::write(&tmp, data)?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = secret;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path)
}

/// Ленивая загрузка/генерация ключа ADB. Генерация идёт в `spawn_blocking`,
/// чтобы не блокировать рантайм и не задерживать `init` плагина.
pub struct KeyManager {
    cell: OnceCell<Arc<AdbKey>>,
}

impl KeyManager {
    pub fn new() -> Self {
        Self {
            cell: OnceCell::new(),
        }
    }

    pub async fn get(&self) -> Result<Arc<AdbKey>, String> {
        self.cell
            .get_or_try_init(|| async {
                let key = tokio::task::spawn_blocking(load_or_create_key)
                    .await
                    .map_err(|e| format!("задача генерации ключа: {e}"))??;
                Ok::<Arc<AdbKey>, String>(Arc::new(key))
            })
            .await
            .cloned()
    }

    /// Запустить загрузку/генерацию ключа заранее, в фоне.
    pub fn warmup(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            if let Err(e) = me.get().await {
                eprintln!("android-tv: не удалось подготовить ключ ADB: {e}");
            }
        });
    }
}

struct Packet {
    cmd: u32,
    arg0: u32,
    arg1: u32,
    data: Vec<u8>,
}

struct Session {
    stream: TcpStream,
    local_id: u32,
}

impl Session {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            local_id: 0,
        }
    }

    async fn send(
        &mut self,
        cmd: u32,
        arg0: u32,
        arg1: u32,
        data: &[u8],
        deadline: Instant,
    ) -> Result<(), AdbError> {
        let len = u32::try_from(data.len()).map_err(|_| AdbError::Protocol("слишком длинный пакет".into()))?;
        let checksum = data
            .iter()
            .fold(0u32, |acc, b| acc.wrapping_add(u32::from(*b)));
        let magic = cmd ^ 0xFFFF_FFFF;
        let mut buf = Vec::with_capacity(24 + data.len());
        for word in [cmd, arg0, arg1, len, checksum, magic] {
            buf.extend_from_slice(&word.to_le_bytes());
        }
        buf.extend_from_slice(data);
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return Err(AdbError::Timeout);
        }
        timeout(remain, self.stream.write_all(&buf))
            .await
            .map_err(|_| AdbError::Timeout)?
            .map_err(|e| AdbError::Io(e.to_string()))
    }

    async fn read(&mut self, deadline: Instant) -> Result<Packet, AdbError> {
        let mut header = [0u8; 24];
        self.read_exact(&mut header, deadline).await?;
        let cmd = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let arg0 = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let arg1 = u32::from_le_bytes(header[8..12].try_into().unwrap());
        let len = u32::from_le_bytes(header[12..16].try_into().unwrap());
        let _checksum = u32::from_le_bytes(header[16..20].try_into().unwrap());
        let magic = u32::from_le_bytes(header[20..24].try_into().unwrap());
        if magic != (cmd ^ 0xFFFF_FFFF) {
            return Err(AdbError::Protocol("повреждён заголовок пакета".into()));
        }
        if len > MAX_PACKET_DATA {
            return Err(AdbError::Protocol(format!("слишком большой пакет: {len} байт")));
        }
        let mut data = vec![0u8; len as usize];
        if len > 0 {
            self.read_exact(&mut data, deadline).await?;
        }
        Ok(Packet {
            cmd,
            arg0,
            arg1,
            data,
        })
    }

    async fn read_exact(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), AdbError> {
        let mut off = 0;
        while off < buf.len() {
            let remain = deadline.saturating_duration_since(Instant::now());
            if remain.is_zero() {
                return Err(AdbError::Timeout);
            }
            let n = timeout(remain, self.stream.read(&mut buf[off..]))
                .await
                .map_err(|_| AdbError::Timeout)?
                .map_err(|e| AdbError::Io(e.to_string()))?;
            if n == 0 {
                return Err(AdbError::Closed);
            }
            off += n;
        }
        Ok(())
    }

    async fn shell(&mut self, command: &str, deadline: Instant) -> Result<String, AdbError> {
        self.local_id = self.local_id.wrapping_add(1);
        if self.local_id == 0 {
            self.local_id = 1;
        }
        let local_id = self.local_id;
        let mut service = Vec::with_capacity(6 + command.len() + 1);
        service.extend_from_slice(b"shell:");
        service.extend_from_slice(command.as_bytes());
        service.push(0);
        self.send(OPEN, local_id, 0, &service, deadline).await?;
        let remote_id = loop {
            let packet = self.read(deadline).await?;
            if packet.cmd == OKAY && packet.arg1 == local_id {
                break packet.arg0;
            }
            if packet.cmd == CLSE && packet.arg1 == local_id {
                return Err(AdbError::Shell("не удалось открыть shell-канал".into()));
            }
        };
        let mut output = Vec::new();
        loop {
            let packet = self.read(deadline).await?;
            match packet.cmd {
                WRTE if packet.arg1 == local_id => {
                    if output.len() < MAX_SHELL_OUTPUT {
                        let room = MAX_SHELL_OUTPUT - output.len();
                        output.extend_from_slice(&packet.data[..packet.data.len().min(room)]);
                    }
                    self.send(OKAY, local_id, remote_id, &[], deadline).await?;
                }
                CLSE if packet.arg1 == local_id => {
                    let _ = self
                        .send(CLSE, local_id, remote_id, &[], Instant::now() + Duration::from_millis(500))
                        .await;
                    break;
                }
                OKAY => {}
                _ => {}
            }
        }
        Ok(String::from_utf8_lossy(&output).into_owned())
    }
}

enum Handshake {
    Ready,
    NeedPublicKey,
}

async fn tcp_connect(target: &Target, deadline: Instant) -> Result<TcpStream, AdbError> {
    let remain = deadline.saturating_duration_since(Instant::now());
    if remain.is_zero() {
        return Err(AdbError::Timeout);
    }
    let stream = timeout(remain, TcpStream::connect((target.host.as_str(), target.port)))
        .await
        .map_err(|_| AdbError::Timeout)?
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::ConnectionRefused => AdbError::Connect("порт ADB закрыт".into()),
            std::io::ErrorKind::TimedOut => AdbError::Timeout,
            _ => AdbError::Connect(e.to_string()),
        })?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

async fn handshake(session: &mut Session, key: &AdbKey, deadline: Instant) -> Result<Handshake, AdbError> {
    session
        .send(CNXN, VERSION, MAX_PAYLOAD, b"host::jarvis\0", deadline)
        .await?;
    let packet = session.read(deadline).await?;
    match packet.cmd {
        CNXN => Ok(Handshake::Ready),
        AUTH if packet.arg0 == AUTH_TOKEN => {
            let signature = key.sign(&packet.data)?;
            session
                .send(AUTH, AUTH_SIGNATURE, 0, &signature, deadline)
                .await?;
            let reply = session.read(deadline).await?;
            match reply.cmd {
                CNXN => Ok(Handshake::Ready),
                AUTH if reply.arg0 == AUTH_TOKEN => Ok(Handshake::NeedPublicKey),
                AUTH => Err(AdbError::Protocol(format!(
                    "неожиданный ответ AUTH {}",
                    reply.arg0
                ))),
                _ => Err(AdbError::Protocol("неожиданный ответ на подпись ADB".into())),
            }
        }
        AUTH => Err(AdbError::Protocol(format!(
            "неожиданный запрос AUTH {}",
            packet.arg0
        ))),
        _ => Err(AdbError::Protocol("неожиданный ответ на CNXN".into())),
    }
}

/// Ждём, пока пользователь подтвердит ключ на телевизоре; после CNXN
/// выполняем команду, из-за которой потребовалась авторизация.
async fn confirm_auth_and_run(
    mut session: Session,
    key: &AdbKey,
    command: &str,
    target: &Target,
) -> Result<(), AdbError> {
    let deadline = Instant::now() + Duration::from_secs(180);
    let mut payload = key.pubkey_auth.clone();
    payload.push(0);
    session
        .send(AUTH, AUTH_RSAPUBLICKEY, 0, &payload, deadline)
        .await?;
    loop {
        let packet = session.read(deadline).await?;
        match packet.cmd {
            CNXN => break,
            AUTH if packet.arg0 == AUTH_TOKEN => {
                // adbd мог повторно прислать токен, пока окно ещё не подтверждено.
                continue;
            }
            AUTH if packet.arg0 == AUTH_SIGNATURE => continue,
            _ => {
                return Err(AdbError::Protocol(
                    "телевизор не подтвердил ключ ADB".into(),
                ))
            }
        }
    }
    eprintln!(
        "android-tv: ADB-ключ подтверждён на телевизоре {}",
        target.addr()
    );
    let shell_deadline = Instant::now() + Duration::from_secs(6);
    match session.shell(command, shell_deadline).await {
        Ok(_) => Ok(()),
        Err(e) => {
            eprintln!("android-tv: команда после подтверждения ADB не выполнена: {e}");
            Err(e)
        }
    }
}

/// Выполнить shell-команду на приставке. Открывает новое ADB-соединение.
/// Если ключ ещё не подтверждён на ТВ, запускает фоновое ожидание окна ADB
/// и возвращает `AuthPending`; после подтверждения команда выполнится сама.
pub async fn run_shell(
    target: &Target,
    keys: &Arc<KeyManager>,
    command: &str,
    budget: Duration,
) -> Result<String, AdbError> {
    if AUTH_PENDING.load(Ordering::SeqCst) {
        return Err(AdbError::AuthPending);
    }
    let key = keys.get().await.map_err(AdbError::Key)?;
    let deadline = Instant::now() + budget;
    let stream = tcp_connect(target, deadline.min(Instant::now() + Duration::from_secs(3))).await?;
    let mut session = Session::new(stream);
    let hs_deadline = deadline.min(Instant::now() + Duration::from_secs(4));
    match handshake(&mut session, &key, hs_deadline).await? {
        Handshake::Ready => session.shell(command, deadline).await,
        Handshake::NeedPublicKey => {
            if AUTH_PENDING.swap(true, Ordering::SeqCst) {
                return Err(AdbError::AuthPending);
            }
            let key = key.clone();
            let command = command.to_owned();
            let target = target.clone();
            tokio::spawn(async move {
                let result = confirm_auth_and_run(session, &key, &command, &target).await;
                AUTH_PENDING.store(false, Ordering::SeqCst);
                if let Err(e) = result {
                    eprintln!(
                        "android-tv: ADB-авторизация на {} не завершена: {e}",
                        target.addr()
                    );
                }
            });
            Err(AdbError::AuthPending)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_mod_2_32_works_for_odd_numbers() {
        for a in [1u32, 3, 0x1234_5679, 0xFFFF_FFFF] {
            let inv = mod_inverse_2_32(a);
            assert_eq!(a.wrapping_mul(inv), 1);
        }
    }

    #[test]
    fn android_pubkey_serialization_shape() {
        let mut rng = OsRng;
        let private = RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let line = android_pubkey_string(&private).unwrap();
        let b64 = line.split(' ').next().unwrap();
        let raw = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        assert_eq!(raw.len(), 524);
        assert_eq!(u32::from_le_bytes(raw[0..4].try_into().unwrap()), 64);
        assert_eq!(u32::from_le_bytes(raw[520..524].try_into().unwrap()), 65537);
    }
}
