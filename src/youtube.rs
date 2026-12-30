//! Поиск видео на YouTube через HTML-страницу результатов (без API-ключа).

use std::time::Duration;

use reqwest::{header::ACCEPT_LANGUAGE, Client, Url};
use serde::Deserialize;
use serde_json::Value;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub id: String,
    pub title: Option<String>,
    pub author: Option<String>,
}

/// Собрать HTTP-клиент. `proxy` — например `http://127.0.0.1:10809`; пусто — напрямую.
pub fn build_client(proxy: &str) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(7))
        .redirect(reqwest::redirect::Policy::limited(5));
    let proxy = proxy.trim();
    if !proxy.is_empty() {
        let p = reqwest::Proxy::all(proxy)
            .map_err(|e| format!("неверный адрес прокси «{proxy}»: {e}"))?;
        builder = builder.proxy(p);
    }
    builder.build().map_err(|e| e.to_string())
}

fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Прямая ссылка YouTube или 11-символьный videoId.
pub fn direct_video_id(input: &str) -> Option<String> {
    let q = input.trim();
    if q.is_empty() {
        return None;
    }
    if valid_video_id(q) && q.bytes().any(|b| b.is_ascii_digit() || b.is_ascii_uppercase() || b == b'-' || b == b'_') {
        return Some(q.to_owned());
    }
    let lower = q.to_lowercase();
    if !(lower.contains("youtube.com") || lower.contains("youtu.be") || lower.contains("youtube.")) {
        return None;
    }
    let with_scheme = if lower.starts_with("http://") || lower.starts_with("https://") {
        q.to_owned()
    } else {
        format!("https://{q}")
    };
    let url = Url::parse(&with_scheme).ok()?;
    let host = url.host_str().unwrap_or("").to_lowercase();
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let candidate: Option<String> = if host.contains("youtu.be") {
        segments.first().map(|s| (*s).to_owned())
    } else if let Some((_, v)) = url.query_pairs().find(|(k, _)| k == "v") {
        Some(v.into_owned())
    } else {
        match segments.first().copied() {
            Some("shorts") | Some("live") | Some("embed") | Some("v") => {
                segments.get(1).map(|s| (*s).to_owned())
            }
            _ => None,
        }
    };
    candidate.filter(|id| valid_video_id(id))
}

fn text_of(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_owned());
        }
    }
    if let Some(t) = value.get("simpleText").and_then(Value::as_str) {
        let t = t.trim();
        if !t.is_empty() {
            return Some(t.to_owned());
        }
    }
    if let Some(runs) = value.get("runs").and_then(Value::as_array) {
        let joined: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("");
        let t = joined.trim();
        if !t.is_empty() {
            return Some(t.to_owned());
        }
    }
    None
}

fn video_from_renderer(renderer: &Value) -> Option<Video> {
    let id = renderer.get("videoId").and_then(Value::as_str)?.trim();
    if !valid_video_id(id) {
        return None;
    }
    let title = renderer.get("title").and_then(text_of);
    let author = renderer
        .get("ownerText")
        .and_then(text_of)
        .or_else(|| renderer.get("longBylineText").and_then(text_of))
        .or_else(|| renderer.get("shortBylineText").and_then(text_of));
    Some(Video {
        id: id.to_owned(),
        title,
        author,
    })
}

fn find_video_recursive(value: &Value) -> Option<Video> {
    match value {
        Value::Object(map) => {
            if let Some(renderer) = map.get("videoRenderer")
                && let Some(video) = video_from_renderer(renderer)
            {
                return Some(video);
            }
            for child in map.values() {
                if let Some(video) = find_video_recursive(child) {
                    return Some(video);
                }
            }
            None
        }
        Value::Array(items) => {
            for item in items {
                if let Some(video) = find_video_recursive(item) {
                    return Some(video);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_initial_data(html: &str) -> Option<Value> {
    for marker in [
        "var ytInitialData = ",
        "ytInitialData = ",
        "window[\"ytInitialData\"] = ",
        "window['ytInitialData'] = ",
    ] {
        if let Some(pos) = html.find(marker) {
            let rest = &html[pos + marker.len()..];
            let mut de = serde_json::Deserializer::from_str(rest);
            if let Ok(value) = Value::deserialize(&mut de) {
                return Some(value);
            }
        }
    }
    None
}

/// Разобрать HTML страницы результатов поиска YouTube.
pub fn parse_search_html(html: &str) -> Option<Video> {
    if let Some(data) = extract_initial_data(html) {
        // Сначала основная колонка результатов поиска.
        let sections = data
            .pointer("/contents/twoColumnSearchResultsRenderer/primaryContents/sectionListRenderer/contents")
            .and_then(Value::as_array);
        if let Some(sections) = sections {
            for section in sections {
                let Some(items) = section
                    .pointer("/itemSectionRenderer/contents")
                    .and_then(Value::as_array)
                else {
                    continue;
                };
                for item in items {
                    if let Some(renderer) = item.get("videoRenderer")
                        && let Some(video) = video_from_renderer(renderer)
                    {
                        return Some(video);
                    }
                }
            }
        }
        if let Some(video) = find_video_recursive(&data) {
            return Some(video);
        }
    }
    // Запасной вариант: ищем videoId в исходном HTML.
    let needle = "\"videoRenderer\":{\"videoId\":\"";
    let pos = html.find(needle)?;
    let rest = &html[pos + needle.len()..];
    let id: String = rest.chars().take(11).collect();
    valid_video_id(&id).then(|| Video {
        id,
        title: None,
        author: None,
    })
}

/// Найти видео: прямая ссылка/ID или поиск по запросу.
pub async fn resolve(client: &Client, query: &str) -> Result<Video, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("пустой запрос".into());
    }
    if let Some(id) = direct_video_id(query) {
        return Ok(Video {
            id,
            title: None,
            author: None,
        });
    }
    // Ссылка может идти с пояснением: «включи видео https://youtu.be/...».
    for token in query.split_whitespace() {
        let token = token.trim_matches(|c: char| {
            !c.is_alphanumeric() && !matches!(c, ':' | '/' | '.' | '_' | '-' | '?' | '=' | '&' | '%')
        });
        let lower = token.to_lowercase();
        if (lower.contains("youtube.") || lower.contains("youtu.be")) && let Some(id) = direct_video_id(token) {
            return Ok(Video {
                id,
                title: None,
                author: None,
            });
        }
    }
    let mut url = Url::parse("https://www.youtube.com/results").map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("search_query", query)
        .append_pair("hl", "ru")
        .append_pair("gl", "RU");
    let response = client
        .get(url)
        .header(ACCEPT_LANGUAGE, "ru-RU,ru;q=0.9,en;q=0.7")
        .send()
        .await
        .map_err(|e| format!("запрос к YouTube не удался: {}", clip(&e.to_string(), 140)))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("YouTube вернул код {}", status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|e| format!("не удалось прочитать ответ YouTube: {}", clip(&e.to_string(), 120)))?;
    parse_search_html(&body).ok_or_else(|| "YouTube не вернул результатов поиска".into())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_ids_and_links() {
        assert_eq!(direct_video_id("dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(
            direct_video_id("https://www.youtube.com/watch?v=kXYiU_JCYtU&t=10s").as_deref(),
            Some("kXYiU_JCYtU")
        );
        assert_eq!(
            direct_video_id("youtu.be/xtxjm7ciwmc").as_deref(),
            Some("xtxjm7ciwmc")
        );
        assert_eq!(
            direct_video_id("https://www.youtube.com/shorts/abcdefghijk").as_deref(),
            Some("abcdefghijk")
        );
        assert_eq!(direct_video_id("programming"), None);
        assert_eq!(direct_video_id("кино группа крови"), None);
    }

    #[test]
    fn parses_video_renderer_from_initial_data() {
        let html = r#"<html><script>var ytInitialData = {"contents":{"twoColumnSearchResultsRenderer":{"primaryContents":{"sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[{"videoRenderer":{"videoId":"kXYiU_JCYtU","title":{"runs":[{"text":"Linkin Park - Numb"}]},"ownerText":{"runs":[{"text":"Linkin Park"}]}}}]}}]}}}}};</script></html>"#;
        let video = parse_search_html(html).unwrap();
        assert_eq!(video.id, "kXYiU_JCYtU");
        assert_eq!(video.title.as_deref(), Some("Linkin Park - Numb"));
        assert_eq!(video.author.as_deref(), Some("Linkin Park"));
    }

    #[test]
    fn falls_back_to_string_search() {
        let html = r#"<html>"videoRenderer":{"videoId":"xtxjm7ciwmc","title":{}}</html>"#;
        let video = parse_search_html(html).unwrap();
        assert_eq!(video.id, "xtxjm7ciwmc");
    }
}
