use std::{
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use android_tv::{
    adb::{self, KeyManager, Target},
    youtube,
};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "shell".into());
    let arg = args.collect::<Vec<_>>().join(" ");
    match cmd.as_str() {
        "youtube" => {
            let client = youtube::build_client("http://127.0.0.1:10809").expect("client");
            match youtube::resolve(&client, &arg).await {
                Ok(v) => println!("id={} title={:?} author={:?}", v.id, v.title, v.author),
                Err(e) => println!("error: {e}"),
            }
        }
        "shell" | "play" | "status" => {
            let key_dir = std::env::var("ATV_KEY_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
            let _ = std::env::set_current_dir(&key_dir);
            let keys = Arc::new(KeyManager::new());
            let target = Target {
                host: std::env::var("ATV_HOST").unwrap_or_else(|_| "192.168.0.3".into()),
                port: std::env::var("ATV_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(5555),
            };
            let command = match cmd.as_str() {
                "shell" => arg,
                "play" => {
                    let client = youtube::build_client("http://127.0.0.1:10809").expect("client");
                    match youtube::resolve(&client, &arg).await {
                        Ok(v) => {
                            println!("resolved id={} title={:?}", v.id, v.title);
                            format!(
                                "input keyevent KEYCODE_WAKEUP; am start -a android.intent.action.VIEW -d 'https://www.youtube.com/watch?v={}'",
                                v.id
                            )
                        }
                        Err(e) => {
                            println!("youtube error: {e}");
                            return;
                        }
                    }
                }
                "status" => "dumpsys power 2>/dev/null | grep -m1 mWakefulness=; dumpsys activity activities 2>/dev/null | grep -m1 -E 'topResumedActivity|mResumedActivity'; dumpsys media_session 2>/dev/null | grep -m1 -A12 'starboard (userId=0)' | grep -m1 state=PlaybackState".into(),
                _ => unreachable!(),
            };
            let t0 = std::time::Instant::now();
            match adb::run_shell(&target, &keys, &command, Duration::from_secs(10)).await {
                Ok(out) => println!("--- ok in {:?} ---\n{}", t0.elapsed(), out.trim()),
                Err(e) => println!("--- error in {:?}: {} ({e:?}) ---", t0.elapsed(), e.describe(&target)),
            }
            let pub_path = key_dir.join("adbkey.pub");
            if let Ok(s) = std::fs::read_to_string(&pub_path) {
                if let Ok(b64) = s.split_whitespace().next().ok_or(()) {
                    println!("pub_b64_len={} sha256={:?}", b64.len(), b64.len());
                }
            }
        }
        other => println!("unknown command {other}"),
    }
}
