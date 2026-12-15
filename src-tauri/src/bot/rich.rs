//! Rich Message cards (Bot API 10.3): the text and its buttons live in one
//! bubble (`<tg-button-row>`). Classic text + inline keyboard stays as the
//! fallback when Telegram rejects a rich message.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};

use super::text::escape;
use super::Tg;

/// Set once the Bot API answers "Not Found" for `sendRichMessage` (old server).
static UNSUPPORTED: AtomicBool = AtomicBool::new(false);

fn paragraph(s: &str) -> String {
    let s = s.trim_matches('\n');
    if s.trim().is_empty() {
        String::new()
    } else {
        format!("<p>{}</p>", s.replace('\n', "<br>"))
    }
}

/// Card text (classic HTML with `\n`) as rich HTML: rich messages collapse plain
/// newlines, so lines become `<br>` inside `<p>`; quotes are blocks of their own.
pub(super) fn rich_text(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<blockquote") {
        out.push_str(&paragraph(&rest[..start]));
        const END: &str = "</blockquote>";
        let end = rest[start..]
            .find(END)
            .map_or(rest.len(), |e| start + e + END.len());
        out.push_str(&rest[start..end].replace('\n', "<br>"));
        rest = &rest[end..];
    }
    out.push_str(&paragraph(rest));
    out
}

fn button(b: &Value) -> String {
    let style = b["style"]
        .as_str()
        .map(|s| format!(" style=\"{s}\""))
        .unwrap_or_default();
    let text = escape(b["text"].as_str().unwrap_or(""));
    match b["callback_data"].as_str() {
        Some(data) => format!(
            "<tg-button type=\"callback_data\"{style} data=\"{}\">{text}</tg-button>",
            escape(data).replace('"', "&quot;")
        ),
        None => format!("<tg-button type=\"disabled\"{style}>{text}</tg-button>"),
    }
}

/// Inline-keyboard JSON (from `kb`) as `<tg-button-row>` blocks.
pub(super) fn rich_buttons(keyboard: &Value) -> String {
    let mut out = String::new();
    for row in keyboard["inline_keyboard"].as_array().into_iter().flatten() {
        let buttons: String = row.as_array().into_iter().flatten().map(button).collect();
        if !buttons.is_empty() {
            out.push_str(&format!("<tg-button-row>{buttons}</tg-button-row>"));
        }
    }
    out
}

fn body(text: &str, keyboard: &Value) -> Value {
    json!({"html": format!("{}{}", rich_text(text), rich_buttons(keyboard))})
}

fn note(method: &str, e: &str) {
    crate::applog::append("bot.log", &format!("rich {method} fallback: {e}"));
}

impl Tg {
    /// Sends a card as a rich message, or classically when that fails. Returns the message id.
    pub(super) async fn card_send(
        &self,
        chat: i64,
        text: &str,
        keyboard: &Value,
        rich: bool,
    ) -> Result<i64, String> {
        if rich && !UNSUPPORTED.load(Ordering::Relaxed) {
            let rich = json!({"chat_id": chat, "rich_message": body(text, keyboard)});
            match self.call::<Value>("sendRichMessage", &rich).await {
                Ok(Some(m)) => {
                    if let Some(id) = m["message_id"].as_i64() {
                        return Ok(id);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if e.contains("Not Found") {
                        UNSUPPORTED.store(true, Ordering::Relaxed);
                    }
                    note("send", &e);
                }
            }
        }
        let classic =
            json!({"chat_id": chat, "text": text, "parse_mode": "HTML", "reply_markup": keyboard});
        let m = self
            .call::<Value>("sendMessage", &classic)
            .await?
            .ok_or("missing message")?;
        m["message_id"].as_i64().ok_or("missing message id".into())
    }

    /// Edits a card in place (rich first, classic as the fallback).
    pub(super) async fn card_edit(
        &self,
        chat: i64,
        message_id: i64,
        text: &str,
        keyboard: &Value,
        rich: bool,
    ) -> Result<(), String> {
        let unchanged = |e: &str| e.contains("message is not modified");
        if rich && !UNSUPPORTED.load(Ordering::Relaxed) {
            let rich = json!({"chat_id": chat, "message_id": message_id, "rich_message": body(text, keyboard)});
            match self.call::<Value>("editMessageText", &rich).await {
                Ok(_) => return Ok(()),
                Err(e) if unchanged(&e) => return Ok(()),
                Err(e) => note("edit", &e),
            }
        }
        let classic = json!({"chat_id": chat, "message_id": message_id, "text": text, "parse_mode": "HTML", "reply_markup": keyboard});
        match self.call::<Value>("editMessageText", &classic).await {
            Ok(_) => Ok(()),
            Err(e) if unchanged(&e) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Takes the buttons off an old card: rich buttons are content, so the text is
    /// re-sent without them; a classic keyboard is simply cleared.
    pub(super) async fn card_retire(&self, chat: i64, message_id: i64, text: &str, rich: bool) {
        if rich && !text.is_empty() && !UNSUPPORTED.load(Ordering::Relaxed) {
            let rich = json!({"chat_id": chat, "message_id": message_id, "rich_message": body(text, &json!({}))});
            match self.call::<Value>("editMessageText", &rich).await {
                Ok(_) => return,
                Err(e) if e.contains("message is not modified") => return,
                Err(_) => {}
            }
        }
        let _ = self
            .call::<Value>(
                "editMessageReplyMarkup",
                &json!({"chat_id": chat, "message_id": message_id, "reply_markup": {"inline_keyboard": []}}),
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::{kb, Btn};

    #[test]
    fn newlines_become_breaks_and_quotes_stay_blocks() {
        assert_eq!(
            rich_text("<b>T</b>\nA\n\nB"),
            "<p><b>T</b><br>A<br><br>B</p>"
        );
        assert_eq!(
            rich_text("x: <blockquote expandable>h\n1\n2</blockquote>\nafter"),
            "<p>x: </p><blockquote expandable>h<br>1<br>2</blockquote><p>after</p>"
        );
        assert_eq!(rich_text("\n\n"), "");
        assert_eq!(rich_text("1 &lt; 2 &amp; 3"), "<p>1 &lt; 2 &amp; 3</p>");
    }

    #[test]
    fn buttons_become_rows() {
        let keys = kb(vec![
            vec![
                Btn::new("A <1>".into(), "7:a\"b".into()).danger(),
                Btn::new("B".into(), "7:b".into()),
            ],
            vec![],
            vec![Btn::new("◀️".into(), "7:page:0".into()).disabled()],
        ]);
        let html = rich_buttons(&keys);
        assert_eq!(
            html,
            "<tg-button-row>\
<tg-button type=\"callback_data\" style=\"danger\" data=\"7:a&quot;b\">A &lt;1&gt;</tg-button>\
<tg-button type=\"callback_data\" style=\"primary\" data=\"7:b\">B</tg-button>\
</tg-button-row>\
<tg-button-row><tg-button type=\"disabled\" style=\"primary\">◀️</tg-button></tg-button-row>"
        );
        assert_eq!(rich_buttons(&json!({})), "");
    }
}
