use std::fmt;

pub const MAX_SSE_EVENT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseError {
    EventTooLarge,
    InvalidUtf8,
}

impl fmt::Display for SseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventTooLarge => f.write_str("SSE event exceeded the configured limit"),
            Self::InvalidUtf8 => f.write_str("SSE event data was not valid UTF-8"),
        }
    }
}

impl std::error::Error for SseError {}

#[derive(Debug, Default)]
pub struct SseDecoder {
    pending: Vec<u8>,
    data_lines: Vec<Vec<u8>>,
    event: Option<String>,
    event_bytes: usize,
}

impl SseDecoder {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<SseFrame>, SseError> {
        let mut frames = Vec::new();
        for byte in chunk {
            self.pending.push(*byte);
            if self.pending.len().saturating_add(self.event_bytes) > MAX_SSE_EVENT_BYTES {
                return Err(SseError::EventTooLarge);
            }
            if *byte == b'\n' {
                self.pending.pop();
                if self.pending.last() == Some(&b'\r') {
                    self.pending.pop();
                }
                let line = std::mem::take(&mut self.pending);
                self.process_line(&line, &mut frames)?;
            }
        }
        Ok(frames)
    }

    /// True when the peer ended between event delimiters. Callers must not
    /// turn this into a successful terminal event.
    pub fn has_incomplete_event(&self) -> bool {
        !self.pending.is_empty() || !self.data_lines.is_empty() || self.event.is_some()
    }

    fn process_line(&mut self, line: &[u8], frames: &mut Vec<SseFrame>) -> Result<(), SseError> {
        if line.is_empty() {
            if !self.data_lines.is_empty() {
                let size = self.data_lines.iter().map(Vec::len).sum::<usize>()
                    + self.data_lines.len().saturating_sub(1);
                let mut data = Vec::with_capacity(size);
                for (index, part) in self.data_lines.drain(..).enumerate() {
                    if index > 0 {
                        data.push(b'\n');
                    }
                    data.extend_from_slice(&part);
                }
                frames.push(SseFrame {
                    event: self.event.take(),
                    data: String::from_utf8(data).map_err(|_| SseError::InvalidUtf8)?,
                });
            } else {
                self.event = None;
            }
            self.event_bytes = 0;
            return Ok(());
        }
        if line.first() == Some(&b':') {
            return Ok(());
        }
        let separator = line
            .iter()
            .position(|byte| *byte == b':')
            .unwrap_or(line.len());
        let field = &line[..separator];
        let mut value = line.get(separator.saturating_add(1)..).unwrap_or_default();
        if value.first() == Some(&b' ') {
            value = &value[1..];
        }
        self.event_bytes = self.event_bytes.saturating_add(line.len() + 1);
        if self.event_bytes > MAX_SSE_EVENT_BYTES {
            return Err(SseError::EventTooLarge);
        }
        match field {
            b"data" => self.data_lines.push(value.to_vec()),
            b"event" => {
                self.event = Some(
                    std::str::from_utf8(value)
                        .map_err(|_| SseError::InvalidUtf8)?
                        .to_owned(),
                );
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_arbitrary_chunk_splits_multiline_crlf_and_utf8() {
        let wire = "event: message\r\ndata: café\r\ndata: second\r\n\r\n";
        let mut decoder = SseDecoder::default();
        let mut frames = Vec::new();
        for byte in wire.as_bytes() {
            frames.extend(decoder.push(&[*byte]).unwrap());
        }
        assert_eq!(
            frames,
            vec![SseFrame {
                event: Some("message".into()),
                data: "café\nsecond".into(),
            }]
        );
        assert!(!decoder.has_incomplete_event());
    }

    #[test]
    fn incomplete_eof_is_not_a_frame_and_events_are_bounded() {
        let mut decoder = SseDecoder::default();
        assert!(decoder.push(b"data: [DONE]\n").unwrap().is_empty());
        assert!(decoder.has_incomplete_event());
        assert_eq!(
            decoder.push(&vec![b'x'; MAX_SSE_EVENT_BYTES + 1]),
            Err(SseError::EventTooLarge)
        );
    }
}
