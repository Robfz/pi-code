//! URLs that come from tools, extensions, answers and fetched pages: what is shown of one is what is opened
//! or fetched.

use gpui_kit::SharedString;
use url::Url;

use crate::visible::is_invisible;

/// A web page's or a file's, over HTTP or HTTPS. Another scheme can open a file or start an app.
#[derive(Clone, Debug, PartialEq)]
pub struct WebUrl {
    /// As browsers write it: what others could read in another way is encoded.
    pub url: SharedString,
    /// The host, with its port unless that is the scheme's own. One in another script is as it is asked for.
    pub host: SharedString,
}

impl WebUrl {
    /// None as well for what is written to be taken for another: with a name before the host, or with
    /// characters that programs read in different ways or that don't show.
    pub fn parse(url: &str) -> Option<Self> {
        if url.contains(|c: char| c == '\\' || c.is_whitespace() || is_invisible(c)) || !url.contains("://") {
            return None;
        }
        let url = Url::parse(url).ok()?;
        let has_name = !url.username().is_empty() || url.password().is_some();
        if !["http", "https"].contains(&url.scheme()) || has_name {
            return None;
        }
        let host = url.host_str().filter(|host| !host.is_empty())?;
        let host = url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
        Some(Self { host: host.into(), url: String::from(url).into() })
    }

    pub fn is_secure(&self) -> bool {
        self.url.starts_with("https:")
    }
}

#[cfg(test)]
mod tests {
    use super::WebUrl;

    #[test]
    fn the_host_is_the_one_that_is_opened() {
        for (url, opened, host) in [
            (
                "https://Docs.Example/a?b=https://c.example",
                "https://docs.example/a?b=https://c.example",
                "docs.example",
            ),
            ("HTTPS://a.example:443/", "https://a.example/", "a.example"),
            ("http://a.example:8080#b", "http://a.example:8080/#b", "a.example:8080"),
            ("https:///b.example/", "https://b.example/", "b.example"),
            ("https://ex%61mple.example/é", "https://example.example/%C3%A9", "example.example"),
            // A full stop, but not in ASCII, and a letter of another script.
            ("https://bank.example。b.example/", "https://bank.example.b.example/", "bank.example.b.example"),
            ("https://b\u{430}nk.example/", "https://xn--bnk-6cd.example/", "xn--bnk-6cd.example"),
        ] {
            let parsed = WebUrl::parse(url).unwrap();
            assert_eq!((&*parsed.url, &*parsed.host), (opened, host), "{url}");
        }
    }

    #[test]
    fn only_web_pages_that_are_what_they_seem_are_opened() {
        for url in [
            "",
            "http:",
            "https://",
            "https:a.example",
            "file:///etc/hosts",
            "javascript:alert(1)",
            "javascript://a.example/%0aalert(1)",
            "/a",
            "é",
            " https://a.example",
            "https://a.example b",
            "https://bank.example@b.example/",
            "https://:x@b.example/",
            "https://b.example\\@bank.example",
            "https://b.example\\.bank.example",
            "https://bank.example\t.b.example",
            "https://bank.example\u{0}.b.example",
            "https://a.example/\u{202e}gnp.exe",
            "https://a.example:99999/",
        ] {
            assert_eq!(WebUrl::parse(url), None, "{url}");
        }
    }
}
