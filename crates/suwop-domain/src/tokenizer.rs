//! `EmbeddingGemma` 2 tokenizer with parity to Hugging Face `tokenizers` BPE.
//!
//! Data comes from `data/embeddinggemma2-tokenizer.bin` (see `data/README.md`). Pipeline:
//! replace `' '` with `'▁'`, treat the whole string as one word (no spaces remain after
//! normalization), start from Unicode chars (byte fallback for chars outside the vocab),
//! merge the lowest-rank adjacent pair (leftmost on ties) until none remains, and wrap
//! the ids in `<bos>` (2) and `<eos>` (1).
//!
//! Intentional difference: special-token text such as `<bos>` or `<pad>` inside the input
//! is NOT recognised as a special token; it is tokenized as ordinary text.

const DATA: &[u8] = include_bytes!("../data/embeddinggemma2-tokenizer.bin");
const MAGIC: &[u8] = b"SWGT";
const VERSION: u32 = 2;
const SOURCE_SHA_LEN: usize = 32;
const BOS: u32 = 2;
const EOS: u32 = 1;

/// Sorted tables, searched where they lie: loading the vocabulary would take 34 MB.
struct Tokenizer {
    byte_tokens: &'static [[u8; 4]],
    chars: &'static [[u8; 8]],
    starts: &'static [[u8; 4]],
    merges: &'static [[u8; 8]],
}

#[derive(Clone, Copy)]
struct Merge {
    rank: u32,
    result: u32,
}

fn table<const N: usize>(data: &mut &'static [u8], count: u32) -> Option<&'static [[u8; N]]> {
    let len = usize::try_from(count).ok()?.checked_mul(N)?;
    let (rows, rest) = data.split_at_checked(len)?;
    *data = rest;
    Some(rows.as_chunks().0)
}

fn number(data: &mut &'static [u8]) -> Option<u32> {
    table(data, 1)?.first().copied().map(u32::from_le_bytes)
}

/// The rest of the row whose bits from `shift` on are the key.
fn find(rows: &[[u8; 8]], key: u32, shift: u32) -> Option<u64> {
    let place = rows
        .binary_search_by_key(&u64::from(key), |row| u64::from_le_bytes(*row) >> shift)
        .ok()?;
    let row = u64::from_le_bytes(*rows.get(place)?);
    Some(row & ((1 << shift) - 1))
}

impl Tokenizer {
    fn open(mut data: &'static [u8]) -> Option<Self> {
        data = data.strip_prefix(MAGIC)?;
        if number(&mut data)? != VERSION {
            return None;
        }
        data = data.get(SOURCE_SHA_LEN..)?;
        let chars = number(&mut data)?;
        let vocab = number(&mut data)?;
        let merges = number(&mut data)?;
        let tokenizer = Self {
            byte_tokens: table(&mut data, 256)?,
            chars: table(&mut data, chars)?,
            starts: table(&mut data, vocab.checked_add(1)?)?,
            merges: table(&mut data, merges)?,
        };
        data.is_empty().then_some(tokenizer)
    }

    fn char_token(&self, ch: char) -> Option<u32> {
        u32::try_from(find(self.chars, ch.into(), 32)?).ok()
    }

    fn byte_token(&self, byte: u8) -> Option<u32> {
        let token = self.byte_tokens.get(usize::from(byte))?;
        Some(u32::from_le_bytes(*token))
    }

    fn start(&self, left: usize) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(*self.starts.get(left)?)).ok()
    }

    fn merge(&self, left: u32, right: u32) -> Option<Merge> {
        let left = usize::try_from(left).ok()?;
        let rows = self.merges.get(self.start(left)?..self.start(left + 1)?)?;
        let merge = find(rows, right, 40)?;
        Some(Merge {
            rank: u32::try_from(merge >> 20).ok()?,
            result: u32::try_from(merge & 0xF_FFFF).ok()?,
        })
    }

    fn symbols(&self, text: &str) -> Option<Vec<u32>> {
        let mut symbols = Vec::with_capacity(text.len());
        for ch in text.chars() {
            let ch = if ch == ' ' { '\u{2581}' } else { ch };
            if let Some(id) = self.char_token(ch) {
                symbols.push(id);
            } else {
                for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                    symbols.push(self.byte_token(byte)?);
                }
            }
        }
        Some(symbols)
    }

    fn encode(&self, text: &str) -> Option<Vec<u32>> {
        let mut symbols = self.symbols(text)?;
        let mut merges: Vec<_> = symbols
            .windows(2)
            .map(|pair| self.merge(pair[0], pair[1]))
            .collect();
        while let Some((place, merge)) = merges
            .iter()
            .enumerate()
            .filter_map(|(place, merge)| Some((place, (*merge)?)))
            .min_by_key(|(_, merge)| merge.rank)
        {
            symbols[place] = merge.result;
            symbols.remove(place + 1);
            merges.remove(place);
            for changed in place.saturating_sub(1)..(place + 1).min(merges.len()) {
                merges[changed] = self.merge(symbols[changed], symbols[changed + 1]);
            }
        }
        symbols.insert(0, BOS);
        symbols.push(EOS);
        Some(symbols)
    }
}

/// Encode `text` into `[<bos>, ...tokens..., <eos>]` ids.
pub fn encode(text: &str) -> Result<Vec<u32>, String> {
    Tokenizer::open(DATA)
        .and_then(|tokenizer| tokenizer.encode(text))
        .ok_or_else(|| "tokenizer data is damaged".to_owned())
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[derive(serde::Deserialize)]
    struct Case {
        text: String,
        ids: Vec<u32>,
    }

    #[test]
    fn empty_string_is_bos_eos() -> Result<(), String> {
        assert_eq!(encode("")?, vec![2, 1]);
        Ok(())
    }

    #[test]
    fn matches_hugging_face_tokenizers() -> Result<(), String> {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../tests/fixtures/gemma-tokenizer-parity.json"
        ))
        .map_err(|error| error.to_string())?;
        assert!(cases.len() >= 300);
        for case in cases {
            assert_eq!(encode(&case.text)?, case.ids, "text {:?}", case.text);
        }
        Ok(())
    }
}
