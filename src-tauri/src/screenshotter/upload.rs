//! Zero-dependency WinHTTP multipart screenshot uploader (`litterbox`, `tmpfiles`, `custom`)
//! on `windows = "0.58"` (Blueprint §3.1).

use crate::tools_config::{
    normalize_upload_ttl, ScreenshotSettings, SCREENSHOT_UPLOAD_HOST_CUSTOM,
    SCREENSHOT_UPLOAD_HOST_LITTERBOX, SCREENSHOT_UPLOAD_HOST_TMPFILES,
};

#[cfg(any(target_os = "windows", test))]
const BOUNDARY: &str = "----PrismBarShotZ9f2Ku";
#[cfg(target_os = "windows")]
const USER_AGENT: &str = "PrismBar/3.5";
#[cfg(target_os = "windows")]
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// High-level upload destination selected by settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadTarget {
    Litterbox { ttl: String },
    Tmpfiles,
    Custom { url: String, field: String },
}

/// Concrete HTTP multipart endpoint resolved from an [`UploadTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub url: String,
    pub field: String,
    pub extra: Vec<(String, String)>,
    /// True when the host responds with JSON containing a `url` field (e.g. `tmpfiles.org`).
    pub json: bool,
}

impl UploadTarget {
    /// Builds an [`UploadTarget`] from raw settings strings (returning `None` for unknown host or
    /// empty custom URL).
    pub fn from_settings(
        host: &str,
        ttl: &str,
        custom_url: &str,
        custom_field: &str,
    ) -> Option<Self> {
        let host_norm = host.trim().to_ascii_lowercase();
        let ttl_norm = normalize_upload_ttl(ttl).to_string();
        match host_norm.as_str() {
            SCREENSHOT_UPLOAD_HOST_LITTERBOX => Some(Self::Litterbox { ttl: ttl_norm }),
            SCREENSHOT_UPLOAD_HOST_TMPFILES => Some(Self::Tmpfiles),
            SCREENSHOT_UPLOAD_HOST_CUSTOM => {
                let url = custom_url.trim();
                if url.is_empty() {
                    return None;
                }
                let field = custom_field.trim();
                Some(Self::Custom {
                    url: url.to_string(),
                    field: if field.is_empty() {
                        "file".to_string()
                    } else {
                        field.to_string()
                    },
                })
            }
            _ => None,
        }
    }

    /// Builds an [`UploadTarget`] directly from canonical PrismBar [`ScreenshotSettings`].
    pub fn from_screenshot_settings(cfg: &ScreenshotSettings) -> Option<Self> {
        Self::from_settings(
            &cfg.upload_host,
            &cfg.upload_ttl,
            &cfg.custom_upload_url,
            &cfg.custom_upload_field,
        )
    }

    /// Resolves this target into concrete URL, form field name, extra multipart fields, and
    /// response parsing mode.
    pub fn resolve(&self) -> Result<ResolvedTarget, String> {
        match self {
            Self::Litterbox { ttl } => {
                let ttl_norm = normalize_upload_ttl(ttl);
                Ok(ResolvedTarget {
                    url: "https://litterbox.catbox.moe/resources/internals/api.php".to_string(),
                    field: "fileToUpload".to_string(),
                    extra: vec![
                        ("reqtype".to_string(), "fileupload".to_string()),
                        ("time".to_string(), ttl_norm.to_string()),
                    ],
                    json: false,
                })
            }
            Self::Tmpfiles => Ok(ResolvedTarget {
                url: "https://tmpfiles.org/api/v1/upload".to_string(),
                field: "file".to_string(),
                extra: Vec::new(),
                json: true,
            }),
            Self::Custom { url, field } => {
                let trimmed_url = url.trim();
                if trimmed_url.is_empty() {
                    return Err("Не указан адрес своего сервера для выгрузки".to_string());
                }
                let trimmed_field = field.trim();
                Ok(ResolvedTarget {
                    url: trimmed_url.to_string(),
                    field: if trimmed_field.is_empty() {
                        "file".to_string()
                    } else {
                        trimmed_field.to_string()
                    },
                    extra: Vec::new(),
                    json: false,
                })
            }
        }
    }
}

/// Convenience alias mirroring Screenshotter's `upload::target(...)` builder.
pub fn target(
    host: &str,
    ttl: &str,
    custom_url: &str,
    custom_field: &str,
) -> Option<UploadTarget> {
    UploadTarget::from_settings(host, ttl, custom_url, custom_field)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(any(target_os = "windows", test))]
struct UrlParts {
    host: String,
    path: String,
    port: u16,
    secure: bool,
}

#[cfg(any(target_os = "windows", test))]
fn split_url(url: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = url
        .trim()
        .split_once("://")
        .ok_or_else(|| "Адрес должен начинаться с http:// или https://".to_string())?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err("Поддерживаются только http и https".to_string()),
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let default_port = if secure { 443 } else { 80 };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return Err("Некорректный IPv6-адрес".to_string());
        };
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| "Некорректный порт в адресе".to_string())?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err("Некорректный адрес сервера".to_string());
        };
        (ipv6.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>()
                    .map_err(|_| "Некорректный порт в адресе".to_string())?,
            ),
            None => (authority.to_string(), default_port),
        }
    };
    if host.is_empty() {
        return Err("В адресе отсутствует имя сервера".to_string());
    }
    Ok(UrlParts {
        host,
        path: path.to_string(),
        port,
        secure,
    })
}

#[cfg(any(target_os = "windows", test))]
fn build_multipart_body(png_bytes: &[u8], target: &ResolvedTarget) -> Vec<u8> {
    let mut body = Vec::with_capacity(png_bytes.len() + 512);
    for (name, value) in &target.extra {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{}\"; filename=\"screenshot.png\"\r\n\
             Content-Type: image/png\r\n\r\n",
            target.field
        )
        .as_bytes(),
    );
    body.extend_from_slice(png_bytes);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

/// Extracts the direct image URL from the upload host response body.
///
/// For `tmpfiles.org` JSON responses, rewrites `https://tmpfiles.org/<id>/<file>` to the direct
/// image URL `https://tmpfiles.org/dl/<id>/<file>` (leaving already-rewritten `/dl/` URLs intact).
pub fn parse_upload_response(body: &str, json: bool) -> Result<String, String> {
    let trimmed = body.trim();
    let link = if json {
        let raw = serde_json::from_str::<serde_json::Value>(trimmed)
            .ok()
            .and_then(|v| {
                v.get("data")
                    .and_then(|d| d.get("url"))
                    .and_then(|u| u.as_str())
                    .or_else(|| v.get("url").and_then(|u| u.as_str()))
                    .map(str::to_string)
            })
            .or_else(|| {
                let (_, tail) = body.split_once("\"url\":\"")?;
                let raw = tail.split('"').next().unwrap_or("").replace(r"\/", "/");
                if raw.is_empty() {
                    None
                } else {
                    Some(raw)
                }
            })
            .ok_or_else(|| {
                let short: String = trimmed.chars().take(160).collect();
                if short.is_empty() {
                    "Хостинг вернул пустой ответ".to_string()
                } else {
                    short
                }
            })?;

        match raw.split_once(".org/") {
            Some((host, rest)) if !rest.starts_with("dl/") => format!("{host}.org/dl/{rest}"),
            _ => raw,
        }
    } else {
        trimmed.to_string()
    };

    if !link.starts_with("http://") && !link.starts_with("https://") {
        let short: String = trimmed.chars().take(160).collect();
        return Err(if short.is_empty() {
            "Хостинг вернул пустой ответ".to_string()
        } else {
            short
        });
    }
    Ok(link)
}

#[cfg(target_os = "windows")]
struct WinHttpHandle(*mut core::ffi::c_void);

#[cfg(target_os = "windows")]
impl WinHttpHandle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Uploads PNG bytes via native Windows WinHTTP multipart POST and returns the resulting URL.
pub fn upload_png(png_bytes: &[u8], target: &UploadTarget) -> Result<String, String> {
    if png_bytes.is_empty() {
        return Err("Нельзя выгрузить пустой PNG".to_string());
    }
    let resolved = target.resolve()?;

    #[cfg(target_os = "windows")]
    {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::Networking::WinHttp::{
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
            WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
        };

        let parts = split_url(&resolved.url)?;
        let body = build_multipart_body(png_bytes, &resolved);
        let body_len = u32::try_from(body.len())
            .map_err(|_| "Размер PNG превышает лимит HTTP-запроса".to_string())?;

        unsafe {
            let session = WinHttpHandle::new(WinHttpOpen(
                &HSTRING::from(USER_AGENT),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))
            .ok_or_else(|| "Не удалось начать сетевой запрос".to_string())?;

            let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 30_000);

            let conn = WinHttpHandle::new(WinHttpConnect(
                session.0,
                &HSTRING::from(parts.host.as_str()),
                parts.port,
                0,
            ))
            .ok_or_else(|| "Не удалось подключиться к хостингу".to_string())?;

            let flags = if parts.secure {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS(0)
            };
            let req = WinHttpHandle::new(WinHttpOpenRequest(
                conn.0,
                &HSTRING::from("POST"),
                &HSTRING::from(parts.path.as_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null_mut(),
                flags,
            ))
            .ok_or_else(|| "Не удалось собрать сетевой запрос".to_string())?;

            let headers: Vec<u16> =
                format!("Content-Type: multipart/form-data; boundary={BOUNDARY}")
                    .encode_utf16()
                    .collect();

            WinHttpSendRequest(
                req.0,
                Some(&headers),
                Some(body.as_ptr() as *const core::ffi::c_void),
                body_len,
                body_len,
                0,
            )
            .map_err(|e| format!("Не удалось отправить скриншот: {e}"))?;

            WinHttpReceiveResponse(req.0, std::ptr::null_mut())
                .map_err(|e| format!("Хостинг не ответил: {e}"))?;

            let mut resp = Vec::new();
            loop {
                let mut avail: u32 = 0;
                WinHttpQueryDataAvailable(req.0, &mut avail)
                    .map_err(|e| format!("Обрыв при чтении ответа: {e}"))?;
                if avail == 0 {
                    break;
                }
                let remaining = MAX_RESPONSE_BYTES.saturating_sub(resp.len());
                if remaining == 0 {
                    break;
                }
                let to_read = (avail as usize).min(remaining) as u32;
                let mut chunk = vec![0u8; to_read as usize];
                let mut read: u32 = 0;
                WinHttpReadData(
                    req.0,
                    chunk.as_mut_ptr() as *mut core::ffi::c_void,
                    to_read,
                    &mut read,
                )
                .map_err(|e| format!("Обрыв при чтении ответа: {e}"))?;
                if read == 0 {
                    break;
                }
                resp.extend_from_slice(&chunk[..read as usize]);
            }

            let text = String::from_utf8_lossy(&resp);
            parse_upload_response(&text, resolved.json)
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = resolved;
        Err("Выгрузка через WinHTTP поддерживается только в Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_splits_https_with_default_port() {
        let p = split_url("https://litterbox.catbox.moe/resources/internals/api.php").unwrap();
        assert_eq!(p.host, "litterbox.catbox.moe");
        assert_eq!(p.path, "/resources/internals/api.php");
        assert_eq!(p.port, 443);
        assert!(p.secure);
    }

    #[test]
    fn url_splits_without_path_and_with_explicit_port() {
        let p = split_url("http://example.org:8080").unwrap();
        assert_eq!(
            (p.host.as_str(), p.path.as_str(), p.port, p.secure),
            ("example.org", "/", 8080, false)
        );
    }

    #[test]
    fn url_rejects_unsupported_schemes_and_empty_host() {
        assert!(split_url("ftp://example.org/x").is_err());
        assert!(split_url("example.org").is_err());
        assert!(split_url("https://").is_err());
        assert!(split_url("http://example.org:notaport/up").is_err());
    }

    #[test]
    fn target_builder_rejects_empty_custom_url_and_unknown_host() {
        assert!(target("custom", "24h", "   ", "file").is_none());
        assert!(target("litterbox", "72h", "", "").is_some());
        assert!(target("tmpfiles", "24h", "", "").is_some());
        assert!(target("unknown", "24h", "", "").is_none());

        let custom = target("custom", "24h", "https://up.example.com/img", "  ")
            .expect("custom with default field");
        let resolved = custom.resolve().unwrap();
        assert_eq!(resolved.url, "https://up.example.com/img");
        assert_eq!(resolved.field, "file");
        assert!(!resolved.json);
    }

    #[test]
    fn litterbox_ttl_is_validated_and_normalized() {
        let t12 = target("litterbox", "12h", "", "").unwrap().resolve().unwrap();
        assert!(t12.extra.contains(&("time".into(), "12h".into())));
        assert!(t12.extra.contains(&("reqtype".into(), "fileupload".into())));

        let t72 = target("litterbox", "72h", "", "").unwrap().resolve().unwrap();
        assert!(t72.extra.contains(&("time".into(), "72h".into())));

        // Invalid TTL is silently normalized to PrismBar's canonical 24h default.
        let t_bad = target("litterbox", "forever", "", "")
            .unwrap()
            .resolve()
            .unwrap();
        assert!(t_bad.extra.contains(&("time".into(), "24h".into())));
    }

    #[test]
    fn multipart_body_includes_extra_fields_and_png_payload() {
        let t = target("litterbox", "72h", "", "")
            .unwrap()
            .resolve()
            .unwrap();
        let body = build_multipart_body(b"png-bytes", &t);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"reqtype\""));
        assert!(text.contains("fileupload"));
        assert!(text.contains("name=\"time\""));
        assert!(text.contains("72h"));
        assert!(text.contains("name=\"fileToUpload\"; filename=\"screenshot.png\""));
        assert!(text.contains("Content-Type: image/png"));
        assert!(text.contains("png-bytes"));
    }

    #[test]
    fn response_parser_extracts_plain_and_rewrites_tmpfiles_dl_links() {
        assert_eq!(
            parse_upload_response("https://litter.catbox.moe/8mkmt0.png\r\n", false).unwrap(),
            "https://litter.catbox.moe/8mkmt0.png"
        );

        // tmpfiles JSON page link -> direct /dl/ link
        let body = r#"{"status":"success","data":{"url":"https://tmpfiles.org/wqwz/px.png"}}"#;
        assert_eq!(
            parse_upload_response(body, true).unwrap(),
            "https://tmpfiles.org/dl/wqwz/px.png"
        );

        // Already-direct /dl/ link is not double-rewritten
        let body_dl = r#"{"data": {"url": "https://tmpfiles.org/dl/wqwz/px.png"}}"#;
        assert_eq!(
            parse_upload_response(body_dl, true).unwrap(),
            "https://tmpfiles.org/dl/wqwz/px.png"
        );

        // Escaped forward slashes in JSON are properly unescaped
        let body_escaped = r#"{"data":{"url":"https:\/\/tmpfiles.org\/abc\/shot.png"}}"#;
        assert_eq!(
            parse_upload_response(body_escaped, true).unwrap(),
            "https://tmpfiles.org/dl/abc/shot.png"
        );
    }

    #[test]
    fn response_parser_surfaces_host_rejection_text() {
        let err = parse_upload_response("Invalid uploader", false).unwrap_err();
        assert_eq!(err, "Invalid uploader");
        assert!(parse_upload_response("", false).is_err());
        assert!(parse_upload_response("{\"status\":\"error\"}", true).is_err());
        assert!(upload_png(&[], &UploadTarget::Tmpfiles).is_err());
    }
}
