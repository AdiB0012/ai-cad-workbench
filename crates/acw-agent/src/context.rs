//! The context builder's arithmetic (F-307, architecture "Context
//! builder"): how many tokens a request takes, and how much room a model's
//! context window leaves for it.
//!
//! Nothing here counts tokens the way a provider does: each model has its
//! own tokenizer, and the app has none of them. The estimate is on the
//! safe side instead. Text counts a token for every 3 bytes, where English
//! takes about 4 and JSON about 3. An image counts what Claude counts for
//! it, one token for each 28 by 28 pixels, and at most what Claude reads
//! of one, which is also more than the local vision models take. Each
//! message, tool and request adds a little for the provider's own
//! wrapping. A reply's reported input tokens scale the next estimates up
//! when the estimate was short ([`scale`]).

use acw_gateway::{ChatRequest, Message, Part, ToolDef};

/// Bytes of text per token: fewer than any tokenizer the app talks to
/// takes for English, and about what they take for JSON.
const BYTES_PER_TOKEN: u64 = 3;

/// What a provider wraps a request in, beside its parts: the role
/// markers, and the instructions it adds for tool calling.
const REQUEST_TOKENS: u64 = 400;

/// What a provider wraps each message in.
const MESSAGE_TOKENS: u64 = 8;

/// What a provider wraps each part, tool call or tool result in.
const PART_TOKENS: u64 = 4;

/// What a provider wraps each tool it offers in.
const TOOL_TOKENS: u64 = 16;

/// The most tokens an image takes: what Claude reads of one at most
/// (4784, at 2576 pixels on the long side). Claude scales a larger image
/// down to it, and the local vision models take fewer.
pub const IMAGE_MAX_TOKENS: u64 = 4784;

/// The pixels on each side of the square one image token covers, for
/// Claude and the Qwen vision models alike.
const IMAGE_PATCH: u64 = 28;

/// The most an estimate is scaled up after a reply reported more input
/// than it said: more would mean the report says something else, such as
/// a program that adds its own instructions.
const MAX_SCALE: f64 = 4.0;

/// The tokens `text` takes, on the safe side.
pub fn text_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(BYTES_PER_TOKEN)
}

/// The tokens an image with these bytes takes, from its width and height.
/// An image whose size cannot be read counts as the largest.
pub fn image_tokens(bytes: &[u8]) -> u64 {
    match image_size(bytes) {
        Some((width, height)) => (u64::from(width).div_ceil(IMAGE_PATCH)
            * u64::from(height).div_ceil(IMAGE_PATCH))
        .clamp(1, IMAGE_MAX_TOKENS),
        None => IMAGE_MAX_TOKENS,
    }
}

/// The tokens one part takes.
pub fn part_tokens(part: &Part) -> u64 {
    PART_TOKENS
        + match part {
            Part::Text(text) => text_tokens(text),
            Part::Image(image) => image_tokens(&image.bytes),
            Part::ToolCall(call) => {
                text_tokens(&call.id)
                    + text_tokens(&call.name)
                    + text_tokens(&call.input.to_string())
            }
            Part::ToolResult(result) => text_tokens(&result.call_id) + text_tokens(&result.content),
            Part::Opaque(opaque) => text_tokens(&opaque.data.to_string()),
        }
}

/// The tokens a text part takes: [`part_tokens`] without the part.
pub fn text_part_tokens(text: &str) -> u64 {
    PART_TOKENS + text_tokens(text)
}

/// The tokens a message of `parts` takes.
pub fn parts_tokens(parts: &[Part]) -> u64 {
    if parts.is_empty() {
        return 0;
    }
    MESSAGE_TOKENS + parts.iter().map(part_tokens).sum::<u64>()
}

/// The tokens the instructions and the offered tools take: the part of a
/// request that stays the same for every request of a phase.
pub fn fixed_tokens(system: &str, tools: &[ToolDef]) -> u64 {
    REQUEST_TOKENS
        + text_tokens(system)
        + tools
            .iter()
            .map(|tool| {
                TOOL_TOKENS
                    + text_tokens(&tool.name)
                    + text_tokens(&tool.description)
                    + text_tokens(&tool.input_schema.to_string())
            })
            .sum::<u64>()
}

/// The tokens a whole request takes, but its reply.
pub fn request_tokens(request: &ChatRequest) -> u64 {
    fixed_tokens(&request.system, &request.tools)
        + request
            .messages
            .iter()
            .map(|m: &Message| parts_tokens(&m.parts))
            .sum::<u64>()
}

/// How much the estimates are scaled after a reply whose request was
/// estimated at `estimated` tokens and reported `reported` input tokens:
/// up when the estimate was short, never down, since some providers leave
/// out of the report what they read from a cache.
pub fn scale(estimated: u64, reported: u64) -> f64 {
    if estimated == 0 || reported == 0 {
        return 1.0;
    }
    (reported as f64 / estimated as f64).clamp(1.0, MAX_SCALE)
}

/// The room a model's context window leaves (F-307): the window holds the
/// request and its reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// The window's size in tokens, as detection found it or the user set
    /// it (F-302).
    pub tokens: u64,
    /// The room the reply has at least: its limit, but no more than a
    /// quarter of the window, so a small window still holds a request.
    pub reply: u64,
    /// What the estimate may be short by: a twentieth of the window, and
    /// 256 tokens at least.
    pub margin: u64,
}

impl Window {
    /// The window of a model that reads `tokens` at most, for replies of
    /// up to `reply_limit` tokens.
    pub fn new(tokens: u32, reply_limit: u32) -> Self {
        let tokens = u64::from(tokens);
        Self {
            tokens,
            reply: u64::from(reply_limit).min(tokens / 4),
            margin: (tokens / 20).max(256),
        }
    }

    /// The most tokens a request may take.
    pub fn input(&self) -> u64 {
        self.tokens.saturating_sub(self.reply + self.margin)
    }

    /// The smallest window whose [`Window::input`] holds `request` tokens,
    /// for replies of up to `reply_limit` tokens: what a refusal asks for.
    /// The reply's room and the margin grow with the window, so the
    /// request's tokens with today's room are not enough.
    pub fn needed(request: u64, reply_limit: u32) -> u64 {
        let holds = |tokens: u64| {
            u32::try_from(tokens).is_ok_and(|t| Self::new(t, reply_limit).input() >= request)
        };
        // `input` grows with the window, but for a token where both the
        // reply's room and the margin step up; the search asks the end
        // that holds, so its answer always holds.
        let (mut low, mut high) = (0_u64, u64::from(u32::MAX));
        if !holds(high) {
            return high;
        }
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if holds(mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        high
    }

    /// The limit for the reply to a request of `request` tokens: what the
    /// window leaves, up to `reply_limit`.
    pub fn reply_limit(&self, request: u64, reply_limit: u32) -> u32 {
        let left = self
            .tokens
            .saturating_sub(request + self.margin)
            .max(self.reply);
        u32::try_from(left).map_or(reply_limit, |left| left.min(reply_limit))
    }
}

/// The width and height of the image these bytes hold, from its header:
/// PNG, GIF, JPEG or WebP, the formats a message takes.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u32::from(u16::from_be_bytes(get(bytes, at)?)));
    let le16 = |at: usize| Some(u32::from(u16::from_le_bytes(get(bytes, at)?)));
    let le24 = |at: usize| {
        let [a, b, c]: [u8; 3] = get(bytes, at)?;
        Some(u32::from_le_bytes([a, b, c, 0]))
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16)? == b"IHDR" {
        let width = u32::from_be_bytes(get(bytes, 16)?);
        let height = u32::from_be_bytes(get(bytes, 20)?);
        return Some((width, height));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some((le16(6)?, le16(8)?));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP" {
        return match bytes.get(12..16)? {
            // Lossy: the frame header after its start code.
            b"VP8 " if bytes.get(23..26)? == [0x9d, 0x01, 0x2a] => {
                Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff))
            }
            // Lossless: 14 bits each for width and height, less one.
            b"VP8L" if *bytes.get(20)? == 0x2f => {
                let bits = u32::from_le_bytes(get(bytes, 21)?);
                Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            // Extended: 24 bits each for the canvas, less one.
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            _ => None,
        };
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        return jpeg_size(bytes, be16);
    }
    None
}

/// A JPEG's size, from its first start-of-frame segment.
fn jpeg_size(bytes: &[u8], be16: impl Fn(usize) -> Option<u32>) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        // A marker is 0xFF and a code; more 0xFF before the code fill.
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let mut code = *bytes.get(at + 1)?;
        while code == 0xff {
            at += 1;
            code = *bytes.get(at + 1)?;
        }
        at += 2;
        match code {
            // Markers without a length.
            0x01 | 0xd0..=0xd8 => continue,
            // The image data starts before any frame header.
            0xd9 | 0xda => return None,
            // Start of frame, but for the Huffman (C4), arithmetic coding
            // (CC) and JPG (C8) codes: length, precision, height, width.
            0xc0..=0xcf if !matches!(code, 0xc4 | 0xc8 | 0xcc) => {
                return Some((be16(at + 5)?, be16(at + 3)?));
            }
            _ => at += usize::try_from(be16(at)?).ok()?,
        }
    }
}

/// `N` bytes of `bytes` from `at`, if it holds them.
fn get<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use acw_gateway::{Image, MediaType, ToolCall, ToolResult};
    use serde_json::json;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    #[test]
    fn text_counts_a_token_for_every_three_bytes() {
        assert_eq!(text_tokens(""), 0);
        assert_eq!(text_tokens("abc"), 1);
        assert_eq!(text_tokens("abcd"), 2);
        // A non-Latin letter takes more bytes, and so more tokens.
        assert_eq!(text_tokens("äöü"), 2);
    }

    #[test]
    fn each_image_format_gives_its_size() {
        assert_eq!(image_size(&png(1920, 1080)), Some((1920, 1080)));

        let mut gif = b"GIF89a".to_vec();
        gif.extend(640u16.to_le_bytes());
        gif.extend(480u16.to_le_bytes());
        assert_eq!(image_size(&gif), Some((640, 480)));

        // A JPEG with an APP0 segment before its baseline frame header.
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0xaa, 0xbb];
        jpeg.extend([0xff, 0xff, 0xc0, 0x00, 0x11, 0x08]);
        jpeg.extend(600u16.to_be_bytes());
        jpeg.extend(800u16.to_be_bytes());
        assert_eq!(image_size(&jpeg), Some((800, 600)));
        // A Huffman table before the frame is skipped.
        let mut huffman = vec![0xff, 0xd8, 0xff, 0xc4, 0x00, 0x03, 0x00];
        huffman.extend([0xff, 0xc2, 0x00, 0x11, 0x08]);
        huffman.extend(10u16.to_be_bytes());
        huffman.extend(20u16.to_be_bytes());
        assert_eq!(image_size(&huffman), Some((20, 10)));
        // Image data before any frame header gives no size.
        assert_eq!(image_size(&[0xff, 0xd8, 0xff, 0xda, 0, 2]), None);

        let webp = |chunk: &[u8], body: &[u8]| {
            let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
            bytes.extend(chunk);
            bytes.extend([0, 0, 0, 0]);
            bytes.extend(body);
            bytes
        };
        let mut lossy = vec![0, 0, 0, 0x9d, 0x01, 0x2a];
        lossy.extend(300u16.to_le_bytes());
        lossy.extend(200u16.to_le_bytes());
        assert_eq!(image_size(&webp(b"VP8 ", &lossy)), Some((300, 200)));
        let bits: u32 = (300 - 1) | ((200 - 1) << 14);
        let mut lossless = vec![0x2f];
        lossless.extend(bits.to_le_bytes());
        assert_eq!(image_size(&webp(b"VP8L", &lossless)), Some((300, 200)));
        let mut extended = vec![0, 0, 0, 0];
        extended.extend(&(4000u32 - 1).to_le_bytes()[..3]);
        extended.extend(&(3000u32 - 1).to_le_bytes()[..3]);
        assert_eq!(image_size(&webp(b"VP8X", &extended)), Some((4000, 3000)));

        // Cut-off and unknown files give no size, and never panic.
        assert_eq!(image_size(&png(1, 1)[..20]), None);
        assert_eq!(image_size(b"GIF89a\x01"), None);
        assert_eq!(image_size(&[0xff, 0xd8, 0xff]), None);
        assert_eq!(image_size(b"not an image"), None);
    }

    #[test]
    fn an_image_counts_its_patches_up_to_what_claude_reads() {
        assert_eq!(image_tokens(&png(28, 28)), 1);
        assert_eq!(image_tokens(&png(29, 28)), 2);
        // 1092 by 1092 pixels: 39 by 39 patches.
        assert_eq!(image_tokens(&png(1092, 1092)), 1521);
        // A large photo counts what Claude reads of it at most.
        assert_eq!(image_tokens(&png(6000, 4000)), IMAGE_MAX_TOKENS);
        // So does an image whose size is unknown.
        assert_eq!(image_tokens(b"RIFF\0\0\0\0WEBPVP8?"), IMAGE_MAX_TOKENS);
    }

    #[test]
    fn a_request_adds_its_parts_and_the_wrapping() {
        let tool = ToolDef {
            name: "measure".into(),
            description: "Measures.".into(),
            input_schema: json!({ "type": "object" }),
        };
        let fixed = fixed_tokens("abcdef", std::slice::from_ref(&tool));
        assert_eq!(fixed, REQUEST_TOKENS + 2 + TOOL_TOKENS + 3 + 3 + 6);

        let image = Image {
            media_type: MediaType::Png,
            bytes: Arc::from(png(56, 28)),
        };
        let request = ChatRequest {
            system: "abcdef".into(),
            messages: vec![
                Message {
                    role: acw_gateway::Role::User,
                    parts: vec![Part::Text("abc".into()), Part::Image(image)],
                },
                Message {
                    role: acw_gateway::Role::Assistant,
                    parts: vec![Part::ToolCall(ToolCall {
                        id: "c1".into(),
                        name: "measure".into(),
                        input: json!({}),
                    })],
                },
                Message {
                    role: acw_gateway::Role::User,
                    parts: vec![Part::ToolResult(ToolResult {
                        call_id: "c1".into(),
                        content: "ok".into(),
                        is_error: false,
                    })],
                },
            ],
            max_tokens: 100,
            tools: vec![tool],
        };
        let messages = (MESSAGE_TOKENS + PART_TOKENS + 1 + PART_TOKENS + 2)
            + (MESSAGE_TOKENS + PART_TOKENS + 1 + 3 + 1)
            + (MESSAGE_TOKENS + PART_TOKENS + 1 + 1);
        assert_eq!(request_tokens(&request), fixed + messages);
    }

    #[test]
    fn a_window_holds_the_request_and_its_reply() {
        let big = Window::new(1_000_000, 16_000);
        assert_eq!(big.reply, 16_000, "a large window keeps the whole reply");
        assert_eq!(big.margin, 50_000);
        assert_eq!(big.input(), 934_000);
        assert_eq!(big.reply_limit(10_000, 16_000), 16_000);

        let small = Window::new(4096, 16_000);
        assert_eq!(small.reply, 1024, "a quarter of a small one");
        assert_eq!(small.margin, 256);
        assert_eq!(small.input(), 2816);
        // A request that leaves more room gets more of it for the reply.
        assert_eq!(small.reply_limit(1000, 16_000), 2840);
        assert_eq!(small.reply_limit(2816, 16_000), 1024);
    }

    #[test]
    fn the_window_a_refusal_asks_for_holds_the_request() {
        for request in [1, 2816, 2817, 5000, 14_462, 100_000, 934_000, 5_000_000] {
            for limit in [16_000, 32_000, 1000] {
                let needed = Window::needed(request, limit);
                let window = Window::new(u32::try_from(needed).unwrap(), limit);
                assert!(window.input() >= request, "{request} in {needed}");
                // A window a twentieth smaller would not do.
                let less = needed - needed / 20 - 1;
                let smaller = Window::new(u32::try_from(less).unwrap(), limit);
                assert!(smaller.input() < request, "{request} in {less}");
            }
        }
        // 4,096 holds 2,816, and so does 4,095, whose quarter rounds down.
        assert_eq!(Window::needed(2816, 16_000), 4095);
    }

    #[test]
    fn a_short_estimate_scales_up_and_never_down() {
        assert_eq!(scale(1000, 1500), 1.5);
        assert_eq!(scale(1000, 500), 1.0, "a cache may hide input");
        assert_eq!(scale(1000, 100_000), MAX_SCALE);
        assert_eq!(scale(0, 10), 1.0);
        assert_eq!(scale(10, 0), 1.0, "a server that reports nothing");
    }
}
