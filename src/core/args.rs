//! yt-dlp command-line construction: browsers, impersonation targets, and
//! `buildArguments` from the Electron build, ported one branch at a time.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::cookies;
use super::model::Options;

const CHROME_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
(KHTML, like Gecko) Version/17.6 Safari/605.1.15";
const FIREFOX_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:128.0) \
Gecko/20100101 Firefox/128.0";
const EDGE_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";

#[derive(Debug, Clone, Copy)]
pub struct Browser {
    pub id: &'static str,
    pub label: &'static str,
    pub ytdlp: Option<&'static str>,
    pub ua: Option<&'static str>,
}

pub const BROWSERS: &[Browser] = &[
    Browser { id: "none", label: "None", ytdlp: None, ua: None },
    Browser { id: "safari", label: "Safari", ytdlp: Some("safari"), ua: Some(SAFARI_UA) },
    Browser { id: "chrome", label: "Chrome", ytdlp: Some("chrome"), ua: Some(CHROME_UA) },
    Browser { id: "chromeCanary", label: "Chrome Canary", ytdlp: Some("chrome"), ua: Some(CHROME_UA) },
    Browser { id: "arc", label: "Arc", ytdlp: Some("chrome"), ua: Some(CHROME_UA) },
    Browser { id: "dia", label: "Dia", ytdlp: Some("chrome"), ua: Some(CHROME_UA) },
    Browser { id: "firefox", label: "Firefox", ytdlp: Some("firefox"), ua: Some(FIREFOX_UA) },
    Browser { id: "edge", label: "Edge", ytdlp: Some("edge"), ua: Some(EDGE_UA) },
    Browser { id: "brave", label: "Brave", ytdlp: Some("brave"), ua: Some(CHROME_UA) },
    Browser { id: "chromium", label: "Chromium", ytdlp: Some("chromium"), ua: Some(CHROME_UA) },
    Browser { id: "opera", label: "Opera", ytdlp: Some("opera"), ua: Some(CHROME_UA) },
    Browser { id: "vivaldi", label: "Vivaldi", ytdlp: Some("vivaldi"), ua: Some(CHROME_UA) },
];

pub fn browser(id: &str) -> Option<&'static Browser> {
    BROWSERS.iter().find(|b| b.id == id)
}

pub fn browser_label(id: &str) -> &str {
    browser(id).map(|b| b.label).unwrap_or(id)
}

fn user_agent_for(browser_id: &str) -> Option<&'static str> {
    browser(browser_id).and_then(|b| b.ua)
}

fn custom_user_agent(opts: &Options) -> Option<&'static str> {
    use super::model::BrowserEngine;
    let cb = opts.custom_browser.as_ref().filter(|_| opts.cookies_from_browser.starts_with("custom:"))?;
    Some(match cb.engine {
        BrowserEngine::Chromium => CHROME_UA,
        BrowserEngine::Firefox => FIREFOX_UA,
    })
}

/// curl_cffi only ships Chrome/Edge/Safari fingerprints, so every Chromium
/// browser (and Firefox) maps to "chrome" and only Safari gets "safari".
fn impersonate_target_for(browser_id: &str) -> &'static str {
    if browser_id == "safari" { "safari" } else { "chrome" }
}

static IMPERSONATE_FLAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|\s)--impersonate(\s|=|$)").expect("static regex"));

/// The `--impersonate` target for these options, or `None` when the user set
/// their own in custom args or the binary lacks the target.
pub fn choose_impersonate(opts: &Options, supported: &BTreeSet<String>) -> Option<String> {
    if IMPERSONATE_FLAG.is_match(&opts.custom_args) {
        return None;
    }
    let target = impersonate_target_for(&opts.cookies_from_browser);
    supported.contains(target).then(|| target.to_string())
}

static UNAVAILABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\(unavailable\)").expect("static regex"));
static FAMILY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([A-Za-z]+)[-\s]").expect("static regex"));

/// Parse `yt-dlp --list-impersonate-targets` into lowercased families.
pub fn parse_impersonate_targets(out: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for line in out.split('\n') {
        if UNAVAILABLE.is_match(line) {
            continue;
        }
        if let Some(m) = FAMILY.captures(line) {
            set.insert(m[1].to_lowercase());
        }
    }
    set.remove("client");
    set
}

fn height_limit(q: &str) -> Option<u32> {
    match q {
        "q2160" => Some(2160),
        "q1440" => Some(1440),
        "q1080" => Some(1080),
        "q720" => Some(720),
        "q480" => Some(480),
        "q360" => Some(360),
        _ => None,
    }
}

/// Mirrors `buildArguments(opts, urls)`.
pub fn build_arguments(opts: &Options, urls: &[String]) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let push = |a: &mut Vec<String>, items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));

    push(&mut args, &["--newline", "--no-simulate", "--progress"]);
    // ASCII Unit Separator (U+001F) as the field delimiter: titles contain "|".
    push(
        &mut args,
        &[
            "--progress-template",
            "download:[AFPROG]%(progress.status)s\x1f%(progress._percent_str)s\x1f%(progress._eta_str)s\x1f%(progress._speed_str)s\x1f%(progress._downloaded_bytes_str)s\x1f%(progress._total_bytes_str)s\x1f%(info.id)s\x1f%(info.title)s",
        ],
    );
    push(
        &mut args,
        &[
            "--print",
            "video:[AFMETA]%(id)s\x1f%(title)s\x1f%(duration)s\x1f%(uploader)s\x1f%(thumbnail)s\x1f%(webpage_url)s\x1f%(playlist_index)s\x1f%(playlist_count)s",
        ],
    );
    push(&mut args, &["--print", "after_move:[AFFILE]%(id)s\x1f%(filepath)s"]);

    if let Some(dir) = opts.output_directory.as_deref().filter(|d| !d.is_empty()) {
        push(&mut args, &["-P", dir]);
    }
    let template = if opts.output_template.is_empty() { "%(title)s [%(id)s].%(ext)s" } else { &opts.output_template };
    push(&mut args, &["-o", template]);
    if opts.restrict_filenames {
        push(&mut args, &["--restrict-filenames"]);
    }

    if let Some(ua) = user_agent_for(&opts.cookies_from_browser).or_else(|| custom_user_agent(opts)) {
        push(&mut args, &["--user-agent", ua]);
    }
    if let Some(imp) = opts.impersonate.as_deref().filter(|s| !s.is_empty()) {
        push(&mut args, &["--impersonate", imp]);
    }

    let custom_f = opts.custom_format.trim();
    if opts.mode == "video" {
        if !custom_f.is_empty() {
            push(&mut args, &["-f", custom_f, "--merge-output-format", &opts.video_container]);
        } else {
            let cap = height_limit(&opts.video_quality).map(|h| format!("[height<={h}]")).unwrap_or_default();
            if opts.video_container == "mp4" {
                let f = format!(
                    "bestvideo{cap}[ext=mp4][vcodec^=avc1]+bestaudio[ext=m4a][acodec^=mp4a]/\
                     bestvideo{cap}[ext=mp4][vcodec^=avc1]+bestaudio[ext=m4a]/\
                     bestvideo{cap}[vcodec^=avc1]+bestaudio[acodec^=mp4a]/\
                     best{cap}[ext=mp4][vcodec^=avc1]/best{cap}[ext=mp4]/best{cap}"
                );
                push(&mut args, &["-f", &f, "--merge-output-format", "mp4"]);
            } else if opts.video_quality == "worst" {
                push(&mut args, &["-f", "worst", "--merge-output-format", &opts.video_container]);
            } else {
                let f = format!("bestvideo{cap}+bestaudio/best{cap}");
                push(&mut args, &["-f", &f, "--merge-output-format", &opts.video_container]);
            }
        }
        if !opts.recode_format.is_empty() && opts.recode_format != "none" {
            push(&mut args, &["--recode-video", &opts.recode_format]);
        }
    } else {
        push(&mut args, &["-x", "--audio-format", &opts.audio_format]);
        push(&mut args, &["--audio-quality", &opts.audio_quality.to_string()]);
        if !custom_f.is_empty() {
            push(&mut args, &["-f", custom_f]);
        } else {
            push(&mut args, &["-f", "bestaudio[ext=m4a]/bestaudio/best"]);
        }
    }

    if opts.write_subtitles {
        push(&mut args, &["--write-subs"]);
    }
    if opts.auto_subtitles {
        push(&mut args, &["--write-auto-subs"]);
    }
    if (opts.write_subtitles || opts.auto_subtitles) && !opts.subtitle_languages.is_empty() {
        push(&mut args, &["--sub-langs", &opts.subtitle_languages]);
    }
    if opts.embed_subtitles {
        push(&mut args, &["--embed-subs"]);
    }

    if opts.embed_thumbnail {
        // webp/avif thumbnails can't be muxed into mp4/m4a reliably; convert first.
        push(&mut args, &["--embed-thumbnail", "--convert-thumbnails", "jpg"]);
    }
    if opts.embed_metadata {
        push(&mut args, &["--embed-metadata"]);
    }
    if opts.embed_chapters {
        push(&mut args, &["--embed-chapters"]);
    }
    if opts.sponsor_block_remove {
        push(&mut args, &["--sponsorblock-remove", "sponsor,selfpromo,interaction"]);
    }
    if opts.split_by_chapters {
        push(&mut args, &["--split-chapters"]);
    }
    if opts.write_thumbnail {
        push(&mut args, &["--write-thumbnail"]);
    }
    if opts.write_description {
        push(&mut args, &["--write-description"]);
    }
    if opts.write_info_json {
        push(&mut args, &["--write-info-json"]);
    }

    let id = opts.cookies_from_browser.as_str();
    let arc_file = opts.arc_cookies_file.as_deref().filter(|s| !s.is_empty());
    let dia_file = opts.dia_cookies_file.as_deref().filter(|s| !s.is_empty());
    if let (Some(f), "arc") = (arc_file, id) {
        push(&mut args, &["--cookies", f]);
    } else if let (Some(f), true) = (dia_file, id == "dia" || id.starts_with("custom:")) {
        // Dia and user-added Chromium browsers on macOS: pre-decrypted jar.
        push(&mut args, &["--cookies", f]);
    } else if let Some(cb) = opts.custom_browser.as_ref().filter(|_| id.starts_with("custom:") && !opts.skip_browser_cookies) {
        // yt-dlp reads any Chromium/Firefox profile when given its folder.
        let family = match cb.engine {
            super::model::BrowserEngine::Chromium => "chrome",
            super::model::BrowserEngine::Firefox => "firefox",
        };
        let profile = opts.cookies_browser_profile.trim();
        let dir = if profile.is_empty() { cb.data_dir.clone() } else { profile.to_string() };
        if !dir.is_empty() {
            push(&mut args, &["--cookies-from-browser", &format!("{family}:{dir}")]);
        }
    } else if let Some(spec) = browser(id).and_then(|b| b.ytdlp).filter(|_| !opts.skip_browser_cookies) {
        let mut spec = spec.to_string();
        let mut skip = false;
        let profile = opts.cookies_browser_profile.trim();
        if id == "arc" || id == "dia" {
            // Non-standard user-data dirs: join the profile hint to that
            // browser's root rather than handing it to yt-dlp verbatim.
            let (user_data, picked) = if id == "arc" {
                (cookies::arc_user_data(), cookies::pick_arc_profile_dir(profile))
            } else {
                (cookies::dia_user_data(), cookies::pick_dia_profile_dir(profile))
            };
            match picked.or_else(|| user_data.map(|u| u.join("Default"))) {
                Some(dir) => {
                    spec.push(':');
                    spec.push_str(&dir.to_string_lossy());
                }
                None => skip = true,
            }
        } else if !profile.is_empty() {
            spec.push(':');
            spec.push_str(profile);
        } else if id == "chromeCanary" {
            let p = super::home_dir().join("Library/Application Support/Google/Chrome Canary/Default");
            spec.push(':');
            spec.push_str(&p.to_string_lossy());
        }
        if !skip {
            push(&mut args, &["--cookies-from-browser", &spec]);
        }
    }
    if let Some(f) = opts.cookies_file.as_deref().filter(|s| !s.is_empty()) {
        push(&mut args, &["--cookies", f]);
    }

    if !opts.download_playlist {
        push(&mut args, &["--no-playlist"]);
    } else {
        push(&mut args, &["--yes-playlist"]);
        let items = opts.playlist_items.trim();
        if !items.is_empty() {
            push(&mut args, &["-I", items]);
        }
    }

    if opts.concurrent_fragments > 1 {
        push(&mut args, &["-N", &opts.concurrent_fragments.to_string()]);
    }
    let rl = opts.rate_limit.trim();
    if !rl.is_empty() {
        push(&mut args, &["-r", rl]);
    }
    if opts.retries != 10 {
        push(&mut args, &["-R", &opts.retries.to_string()]);
    }
    let px = opts.proxy.trim();
    if !px.is_empty() {
        push(&mut args, &["--proxy", px]);
    }

    let s = opts.limit_start.trim();
    let e = opts.limit_end.trim();
    if !s.is_empty() || !e.is_empty() {
        let sec = format!("*{}-{}", if s.is_empty() { "0" } else { s }, if e.is_empty() { "inf" } else { e });
        push(&mut args, &["--download-sections", &sec]);
    }

    for (flag, v) in [
        ("--min-filesize", &opts.min_filesize),
        ("--max-filesize", &opts.max_filesize),
        ("--datebefore", &opts.date_before),
        ("--dateafter", &opts.date_after),
        ("--age-limit", &opts.age_limit),
    ] {
        if !v.is_empty() {
            push(&mut args, &[flag, v]);
        }
    }

    let custom = opts.custom_args.trim();
    if !custom.is_empty() {
        args.extend(tokenise(custom));
    }

    args.extend(urls.iter().cloned());
    args
}

/// JS `/\s/`: Unicode whitespace plus U+FEFF, which `char::is_whitespace` omits.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Shell-ish split on whitespace with single/double quote grouping.
pub fn tokenise(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        if let Some(q) = quote {
            if ch == q { quote = None } else { cur.push(ch) }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if is_js_space(ch) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> Options {
        let mut o = Options::defaults("/dl");
        o.cookies_from_browser = "none".into();
        o
    }

    fn joined(o: &Options) -> String {
        build_arguments(o, &["URL".into()]).join(" ")
    }

    #[test]
    fn default_video_mp4_arguments() {
        let a = build_arguments(&opts(), &["URL".into()]);
        assert_eq!(&a[..3], ["--newline", "--no-simulate", "--progress"]);
        assert!(a.contains(&"-P".to_string()));
        let f = a.iter().position(|x| x == "-f").unwrap();
        assert!(a[f + 1].starts_with("bestvideo[ext=mp4][vcodec^=avc1]+bestaudio[ext=m4a][acodec^=mp4a]/"));
        assert!(a[f + 1].ends_with("/best[ext=mp4]/best"));
        assert_eq!(a[f + 2..f + 4], ["--merge-output-format", "mp4"]);
        assert!(joined(&opts()).contains("--embed-thumbnail --convert-thumbnails jpg --embed-metadata"));
        assert!(joined(&opts()).contains("--no-playlist -N 4 URL"));
        assert_eq!(a.last().unwrap(), "URL");
        assert!(!a.contains(&"-R".to_string()), "retries 10 is yt-dlp's default");
    }

    #[test]
    fn quality_caps_and_containers() {
        let mut o = opts();
        o.video_quality = "q720".into();
        o.video_container = "mkv".into();
        assert!(joined(&o).contains("-f bestvideo[height<=720]+bestaudio/best[height<=720] --merge-output-format mkv"));
        o.video_quality = "worst".into();
        assert!(joined(&o).contains("-f worst --merge-output-format mkv"));
        o.custom_format = " 22 ".into();
        assert!(joined(&o).contains("-f 22 --merge-output-format mkv"));
        o.recode_format = "gif".into();
        assert!(joined(&o).contains("--recode-video gif"));
    }

    #[test]
    fn audio_mode() {
        let mut o = opts();
        o.mode = "audio".into();
        o.audio_quality = 5;
        assert!(joined(&o).contains("-x --audio-format mp3 --audio-quality 5 -f bestaudio[ext=m4a]/bestaudio/best"));
        assert!(!joined(&o).contains("--merge-output-format"));
    }

    #[test]
    fn subtitles_network_filters_and_custom_args() {
        let mut o = opts();
        o.auto_subtitles = true;
        o.subtitle_languages = "en,fr".into();
        o.download_playlist = true;
        o.playlist_items = "1-3".into();
        o.concurrent_fragments = 1;
        o.retries = 3;
        o.rate_limit = " 4M ".into();
        o.limit_end = "90".into();
        o.age_limit = "18".into();
        o.custom_args = r#"--foo "a b" 'c'"#.into();
        let j = joined(&o);
        assert!(j.contains("--write-auto-subs --sub-langs en,fr"));
        assert!(j.contains("--yes-playlist -I 1-3 -r 4M -R 3 --download-sections *0-90 --age-limit 18 --foo"));
        assert!(!j.contains(" -N "));
        let a = build_arguments(&o, &["URL".into()]);
        assert_eq!(a[a.len() - 4..], ["--foo", "a b", "c", "URL"]);
    }

    #[test]
    fn browser_cookies_and_user_agent() {
        let mut o = opts();
        o.cookies_from_browser = "firefox".into();
        o.cookies_browser_profile = " work ".into();
        let j = joined(&o);
        assert!(j.contains(&format!("--user-agent {FIREFOX_UA}")));
        assert!(j.contains("--cookies-from-browser firefox:work"));
        o.skip_browser_cookies = true;
        o.cookies_file = Some("/c.txt".into());
        let j = joined(&o);
        assert!(!j.contains("--cookies-from-browser"));
        assert!(j.contains("--cookies /c.txt"), "public fallback keeps an exported cookie file");
        let mut o = opts();
        o.cookies_from_browser = "arc".into();
        o.arc_cookies_file = Some("/tmp/arc.txt".into());
        assert!(joined(&o).contains("--cookies /tmp/arc.txt"));
        assert!(!joined(&o).contains("--cookies-from-browser"));
    }

    #[test]
    fn custom_browsers_use_their_profile_or_decrypted_jar() {
        use crate::core::model::{BrowserEngine, CustomBrowser};
        let mut o = opts();
        o.cookies_from_browser = "custom:ardia".into();
        o.custom_browser = Some(CustomBrowser {
            id: "custom:ardia".into(),
            name: "Ardia".into(),
            app_path: "/Applications/Ardia.app".into(),
            engine: BrowserEngine::Chromium,
            data_dir: "/data/Ardia".into(),
            keychain_service: None,
        });
        let j = joined(&o);
        assert!(j.contains("--cookies-from-browser chrome:/data/Ardia"));
        assert!(j.contains(&format!("--user-agent {CHROME_UA}")));
        o.dia_cookies_file = Some("/tmp/ardia.txt".into());
        assert!(joined(&o).contains("--cookies /tmp/ardia.txt"));
        assert!(!joined(&o).contains("--cookies-from-browser"));
        o.dia_cookies_file = None;
        o.custom_browser.as_mut().unwrap().engine = BrowserEngine::Firefox;
        o.cookies_browser_profile = "/p/xyz.default".into();
        assert!(joined(&o).contains("--cookies-from-browser firefox:/p/xyz.default"));
    }

    #[test]
    fn impersonation_choice() {
        let mut o = opts();
        let all: BTreeSet<String> = ["chrome", "safari"].iter().map(|s| s.to_string()).collect();
        o.cookies_from_browser = "safari".into();
        assert_eq!(choose_impersonate(&o, &all).as_deref(), Some("safari"));
        o.cookies_from_browser = "firefox".into();
        assert_eq!(choose_impersonate(&o, &all).as_deref(), Some("chrome"));
        assert_eq!(choose_impersonate(&o, &BTreeSet::new()), None);
        o.custom_args = "--impersonate=edge".into();
        assert_eq!(choose_impersonate(&o, &all), None);
        o.custom_args = "--impersonated".into();
        assert!(choose_impersonate(&o, &all).is_some());
    }

    #[test]
    fn parses_impersonate_target_table() {
        let out = "[info] Available impersonate targets\nClient      OS        Source\n---------------------------------------\nChrome-136  Macos-15  curl_cffi\nEdge-101    Windows-10 curl_cffi\nSafari-184  Macos-15  curl_cffi\nFirefox-135 Macos-14  curl_cffi (unavailable)\n";
        let s = parse_impersonate_targets(out);
        assert_eq!(s.into_iter().collect::<Vec<_>>(), ["chrome", "edge", "safari"]);
    }

    #[test]
    fn tokenise_matches_js() {
        assert_eq!(tokenise("  a  'b c'\"d\" e\u{feff}f "), ["a", "b cd", "e", "f"]);
        assert_eq!(tokenise("'unterminated x"), ["unterminated x"]);
        assert!(tokenise("").is_empty());
    }
}
