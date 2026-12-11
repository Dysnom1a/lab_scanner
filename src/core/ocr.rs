use std::path::Path;
use std::time::Duration;

use regex::Regex;
use serde::Deserialize;

use super::models::{OcrBlock, OcrResponse};

pub const DEFAULT_DEEPSEEK_OCR_URL: &str = "https://api.deepseek.com/v1/tools/ocr";
pub const DEFAULT_PURPOSE: &str = "rich_layout_recognition";

#[derive(Debug, Deserialize)]
struct DeepSeekOcrResponse {
    #[serde(default)]
    pages: Vec<DeepSeekOcrPage>,
    error: Option<DeepSeekOcrError>,
}

#[derive(Debug, Deserialize)]
struct DeepSeekOcrPage {
    #[allow(dead_code)]
    index: usize,
    #[serde(default)]
    text: String,
    #[serde(default)]
    finish_reason: String,
}

#[derive(Debug, Deserialize)]
struct DeepSeekOcrError {
    #[serde(default)]
    message: String,
}

pub struct OcrCallResult {
    pub ocr: OcrResponse,
    pub notice: String,
    pub truncated: bool,
}

/// Calls DeepSeek OCR API (`multipart/form-data`) on [image_path].
/// Reads `DEEPSEEK_API_KEY` from [api_key_override] or environment variable.
pub fn recognize_with_deepseek(
    image_path: &Path,
    api_key_override: Option<&str>,
    endpoint_override: Option<&str>,
) -> Result<OcrCallResult, String> {
    if !image_path.exists() {
        return Err(format!("文件不存在: {}", image_path.display()));
    }

    let file_bytes =
        std::fs::read(image_path).map_err(|e| format!("读取文件失败: {e}"))?;
    let filename = image_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("report.jpg");

    recognize_with_deepseek_bytes(filename, &file_bytes, api_key_override, endpoint_override)
}

/// Calls DeepSeek OCR API (`multipart/form-data`) on in-memory [file_bytes].
/// Reads `DEEPSEEK_API_KEY` from [api_key_override] or environment variable.
pub fn recognize_with_deepseek_bytes(
    filename: &str,
    file_bytes: &[u8],
    api_key_override: Option<&str>,
    endpoint_override: Option<&str>,
) -> Result<OcrCallResult, String> {
    if file_bytes.is_empty() {
        return Err("文件内容为空，无法识别".to_owned());
    }

    let api_key = api_key_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            std::env::var("DEEPSEEK_API_KEY")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .ok_or_else(|| {
            "未配置 DEEPSEEK_API_KEY（请在环境变量设置或在界面填入服务端代理/API Key）"
                .to_owned()
        })?;

    let endpoint = endpoint_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_DEEPSEEK_OCR_URL);

    let boundary = format!("----nsh-deepseek-ocr-{}", uuid::Uuid::new_v4().simple());
    let body = build_multipart_body(&boundary, DEFAULT_PURPOSE, filename, file_bytes);
    let content_type = format!("multipart/form-data; boundary={boundary}");

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(180)))
        .http_status_as_error(false)
        .build()
        .new_agent();

    let mut response = agent
        .post(endpoint)
        .header("Authorization", &format!("Bearer {api_key}"))
        .header("Content-Type", &content_type)
        .send(&body[..])
        .map_err(|e| format!("网络请求失败（请检查网络连接）: {e}"))?;

    let status = response.status().as_u16();
    let raw_body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取 OCR 响应失败: {e}"))?;

    if status != 200 {
        return Err(map_http_error(status, &raw_body));
    }

    let parsed: DeepSeekOcrResponse =
        serde_json::from_str(&raw_body).map_err(|e| format!("解析 OCR 响应 JSON 失败: {e}"))?;

    if let Some(err) = parsed.error {
        return Err(map_api_error(&err.message));
    }

    let mut all_blocks = Vec::new();
    let mut truncated_pages = Vec::new();

    for (idx, page) in parsed.pages.iter().enumerate() {
        if page.finish_reason == "length" {
            truncated_pages.push(idx + 1);
        }
        let page_blocks = parse_deepseek_page_text(&page.text, idx);
        all_blocks.extend(page_blocks);
    }

    let truncated = !truncated_pages.is_empty();
    let notice = if truncated {
        format!(
            "DeepSeek OCR 完成，提取 {} 个文本块（警告: 第 {:?} 页被截断，请重拍或人工核对；结果仅供参考，请以医院原始报告为准）",
            all_blocks.len(),
            truncated_pages
        )
    } else {
        format!(
            "DeepSeek OCR 完成，提取 {} 个文本块（结果仅供参考，请以医院原始报告为准）",
            all_blocks.len()
        )
    };

    Ok(OcrCallResult {
        ocr: OcrResponse {
            image_width: 1000,
            image_height: 1000,
            blocks: all_blocks,
        },
        notice,
        truncated,
    })
}

fn build_multipart_body(
    boundary: &str,
    purpose: &str,
    filename: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(file_bytes.len() + 512);
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(b"Content-Disposition: form-data; name=\"purpose\"\r\n\r\n");
    out.extend_from_slice(purpose.as_bytes());
    out.extend_from_slice(b"\r\n");

    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n",
            filename.replace('"', "_")
        )
        .as_bytes(),
    );
    out.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
    out.extend_from_slice(file_bytes);
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

fn map_http_error(status: u16, raw_body: &str) -> String {
    match status {
        400 => "请求格式不支持或文件无法解析，请重新拍照或更换 PDF".to_owned(),
        402 => "OCR 服务暂不可用（错误码 402），请联系管理员检查服务配额".to_owned(),
        408 => "上传超时，网络状况不佳，请稍后重试".to_owned(),
        413 => "图片或文件过大，请压缩后重新上传".to_owned(),
        429 => "当前识别请求过多，请稍等片刻后重试".to_owned(),
        500 | 503 => "DeepSeek OCR 服务暂时不可用，请稍后重试".to_owned(),
        _ => {
            if let Ok(parsed) = serde_json::from_str::<DeepSeekOcrResponse>(raw_body)
                && let Some(err) = parsed.error
            {
                return map_api_error(&err.message);
            }
            format!("OCR 请求失败 (HTTP {status})")
        }
    }
}

fn map_api_error(message: &str) -> String {
    let lower = message.to_lowercase();
    if lower.contains("temporarily unavailable") {
        "DeepSeek OCR 服务暂时不可用，请稍后重试".to_owned()
    } else if lower.contains("timeout") {
        "识别超时，请尝试降低图片分辨率后重试".to_owned()
    } else if lower.contains("password") {
        "PDF 受密码保护，请先移除密码后重试".to_owned()
    } else {
        format!("DeepSeek OCR 返回错误: {message}")
    }
}

/// Parses DeepSeek OCR page text (`rich_layout_recognition` or `text_recognition`)
/// into `OcrBlock`s.
///
/// Handles:
/// 1. `<｜ref｜>label<｜/ref｜><｜box｜>[[x1,y1,x2,y2]]<｜/box｜>` layout tags
/// 2. HTML `<table><tr><td>...</td></tr></table>` blocks produced by `rich_layout_recognition`
/// 3. Markdown tables (`| col1 | col2 |`) and plain text lines
pub fn parse_deepseek_page_text(text: &str, page_index: usize) -> Vec<OcrBlock> {
    let y_offset = (page_index as f64) * 1000.0;
    let mut blocks = Vec::new();

    // 1. Collect inline <｜ref｜>text<｜/ref｜><｜box｜>[[x1,y1,x2,y2]]<｜/box｜> blocks
    //    when <｜ref｜> holds actual content rather than a layout type label.
    let tag_pair_re = Regex::new(
        r"<｜ref｜>(?s)(.*?)<｜/ref｜>\s*(?:<｜box｜>\[\[\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*\]\]<｜/box｜>)?",
    )
    .unwrap();

    let is_layout_label = |s: &str| {
        matches!(
            s,
            "table"
                | "text"
                | "title"
                | "sub_title"
                | "figure"
                | "image"
                | "caption"
                | "header"
                | "footer"
        )
    };

    let stripped = tag_pair_re.replace_all(text, |caps: &regex::Captures| {
        let inner = caps[1].trim();
        if is_layout_label(inner) {
            return "\n".to_owned();
        }
        if let (Some(x1s), Some(y1s), Some(x2s), Some(y2s)) =
            (caps.get(2), caps.get(3), caps.get(4), caps.get(5))
        {
            let x1: f64 = x1s.as_str().parse().unwrap_or(0.0);
            let y1: f64 = y1s.as_str().parse::<f64>().unwrap_or(0.0) + y_offset;
            let x2: f64 = x2s.as_str().parse().unwrap_or(0.0);
            let y2: f64 = y2s.as_str().parse::<f64>().unwrap_or(0.0) + y_offset;
            if !inner.is_empty() {
                blocks.push(OcrBlock {
                    text: inner.to_owned(),
                    score: 0.95,
                    bbox: vec![[x1, y1], [x2, y1], [x2, y2], [x1, y2]],
                });
            }
            "\n".to_owned()
        } else {
            format!("{inner} ")
        }
    });

    let mut row_cursor = 0usize;

    // 2. Extract HTML <tr>...</tr> rows if present
    let tr_re = Regex::new(r"(?is)<tr[^>]*>(.*?)</tr>").unwrap();
    let td_re = Regex::new(r"(?is)<t[dh][^>]*>(.*?)</t[dh]>").unwrap();
    let html_tag_re = Regex::new(r"(?is)<[^>]+>").unwrap();

    for tr_caps in tr_re.captures_iter(&stripped) {
        let tr_body = &tr_caps[1];
        let mut cells = Vec::new();
        for td_caps in td_re.captures_iter(tr_body) {
            let cell_raw = html_tag_re.replace_all(&td_caps[1], " ");
            let cell = cell_raw.split_whitespace().collect::<Vec<_>>().join(" ");
            if !cell.is_empty() {
                cells.push(cell);
            }
        }
        if cells.is_empty() {
            continue;
        }
        let y1 = y_offset + (row_cursor as f64) * 30.0;
        let y2 = y1 + 22.0;
        let step = 900.0 / cells.len() as f64;
        for (i, cell) in cells.into_iter().enumerate() {
            let x1 = 50.0 + step * i as f64;
            let x2 = x1 + step * 0.9;
            blocks.push(OcrBlock {
                text: cell,
                score: 0.95,
                bbox: vec![[x1, y1], [x2, y1], [x2, y2], [x1, y2]],
            });
        }
        row_cursor += 1;
    }

    // 3. Parse remaining non-table lines (e.g., header dates, plain text, or markdown tables)
    let table_block_re = Regex::new(r"(?is)<table[^>]*>.*?</table>").unwrap();
    let non_table = table_block_re.replace_all(&stripped, "\n");
    let non_table_clean = html_tag_re.replace_all(&non_table, " ");

    for line in non_table_clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Skip markdown table separator lines like |---|---|
        if trimmed.starts_with('|')
            && trimmed
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' '))
        {
            continue;
        }

        let tokens: Vec<String> = if trimmed.contains('|') {
            trimmed
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        } else {
            trimmed
                .split_whitespace()
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        };

        if tokens.is_empty() {
            continue;
        }

        let y1 = y_offset + (row_cursor as f64) * 30.0;
        let y2 = y1 + 22.0;
        let step = 900.0 / tokens.len() as f64;
        for (i, tok) in tokens.into_iter().enumerate() {
            let x1 = 50.0 + step * i as f64;
            let x2 = x1 + step * 0.9;
            blocks.push(OcrBlock {
                text: tok,
                score: 0.93,
                bbox: vec![[x1, y1], [x2, y1], [x2, y2], [x1, y2]],
            });
        }
        row_cursor += 1;
    }

    blocks
}
