//! Pure-Rust port of the portable CyIME trigram sentence scorer
//! (`sentence_score.{h,cc}`): CYT9NGR2 / CYT9NGR3 word n-gram models.

use std::path::Path;

const K_MAGIC: &[u8; 8] = b"CYT9NGR2";
const K_MAGIC3: &[u8; 8] = b"CYT9NGR3";
const K_VERSION: u32 = 2;
const K_VERSION3: u32 = 3;
const K_LOG_SCALE: f64 = 1024.0;
const K_KEY_MASK: u64 = 0xFFFF_FFFF_FF00_0000;
const K_MAX_COMPACT_WORDS: u32 = 0xFFFF_FE;
const HEADER_V2_BYTES: usize = 128;
const HEADER_V3_BYTES: usize = 144;
const MAX_MODEL_BYTES: u64 = 256 * 1024 * 1024;

pub const K_UNSEEN: i32 = -1;

fn fits(offset: u64, count: u64, width: u64, size: u64) -> bool {
    offset <= size && width > 0 && count <= (size - offset) / width
}

fn aligned(offset: u64, alignment: u64) -> bool {
    offset % alignment == 0
}

fn get_u16(bytes: &[u8], offset: usize) -> u16 {
    bytes
        .get(offset..offset + 2)
        .map(|slice| u16::from_le_bytes([slice[0], slice[1]]))
        .unwrap_or(0)
}

fn get_u32(bytes: &[u8], offset: usize) -> u32 {
    bytes
        .get(offset..offset + 4)
        .map(|slice| u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
        .unwrap_or(0)
}

fn get_i16(bytes: &[u8], offset: usize) -> i16 {
    get_u16(bytes, offset) as i16
}

fn get_u64(bytes: &[u8], offset: usize) -> u64 {
    let mut buffer = [0u8; 8];
    if let Some(slice) = bytes.get(offset..offset + 8) {
        buffer.copy_from_slice(slice);
    }
    u64::from_le_bytes(buffer)
}

fn get_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_bits(get_u32(bytes, offset))
}

fn get_id24(bytes: &[u8], offset: usize) -> u32 {
    match bytes.get(offset..offset + 3) {
        Some(slice) => {
            u32::from(slice[0]) | (u32::from(slice[1]) << 8) | (u32::from(slice[2]) << 16)
        }
        None => 0,
    }
}

pub fn hash_text(text: &[u8]) -> u64 {
    let mut hash: u64 = 14695981039346656037;
    for &byte in text {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    if hash == 0 {
        1
    } else {
        hash
    }
}

#[derive(Clone, Debug)]
pub struct NgramModel {
    data: Vec<u8>,
    compact: bool,
    version: u32,
    words_count: u32,
    eos: i32,
    bos: i32,
    bigrams: u64,
    trigrams: u64,
    hash_mask: u64,
    unseen_lower: f32,
    unseen_ml: f32,
    tri_block_shift: u32,
    hash_offset: u64,
    word_offset: u64,
    begin_offset: u64,
    next_offset: u64,
    logp_offset: u64,
    bigram_backoff_offset: u64,
    tri_begin_offset: u64,
    tri_base_offset: u64,
    tri_lo_offset: u64,
    tri_next_offset: u64,
    tri_logp_offset: u64,
}

#[derive(Clone, Copy, Debug)]
struct State {
    value: f64,
    prev2: i32,
    prev1: i32,
}

impl NgramModel {
    /// Load and validate a model file; missing, oversized or malformed files return `None`.
    pub fn open(path: &Path) -> Option<NgramModel> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let metadata = std::fs::metadata(path).ok()?;
        let size = metadata.len();
        if !(HEADER_V2_BYTES as u64..=MAX_MODEL_BYTES).contains(&size) {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Option<NgramModel> {
        if bytes.len() < HEADER_V2_BYTES {
            return None;
        }
        let mut model = NgramModel {
            data: Vec::new(),
            compact: false,
            version: 0,
            words_count: 0,
            eos: K_UNSEEN,
            bos: K_UNSEEN,
            bigrams: 0,
            trigrams: 0,
            hash_mask: 0,
            unseen_lower: 0.0,
            unseen_ml: 0.0,
            tri_block_shift: 0,
            hash_offset: 0,
            word_offset: 0,
            begin_offset: 0,
            next_offset: 0,
            logp_offset: 0,
            bigram_backoff_offset: 0,
            tri_begin_offset: 0,
            tri_base_offset: 0,
            tri_lo_offset: 0,
            tri_next_offset: 0,
            tri_logp_offset: 0,
        };
        let valid = if bytes.starts_with(K_MAGIC) {
            let data = bytes;
            model.data = data;
            model.parse_v2()
        } else if bytes.starts_with(K_MAGIC3) && bytes.len() >= HEADER_V3_BYTES {
            let data = bytes;
            model.data = data;
            model.parse_v3()
        } else {
            false
        };
        if valid {
            Some(model)
        } else {
            None
        }
    }

    fn parse_v2(&mut self) -> bool {
        let bytes = &self.data;
        let size = bytes.len() as u64;
        let version = get_u32(bytes, 8);
        let words = u64::from(get_u32(bytes, 12));
        let eos = get_u32(bytes, 16);
        let bos = get_u32(bytes, 20);
        let bigrams = get_u64(bytes, 24);
        let trigrams = get_u64(bytes, 32);
        let hash_capacity = get_u64(bytes, 40);
        let unseen_lower = get_f32(bytes, 48);
        let unseen_ml = get_f32(bytes, 52);
        let hash_offset = get_u64(bytes, 56);
        let word_offset = get_u64(bytes, 64);
        let begin_offset = get_u64(bytes, 72);
        let next_offset = get_u64(bytes, 80);
        let logp_offset = get_u64(bytes, 88);
        let bigram_backoff_offset = get_u64(bytes, 96);
        let tri_begin_offset = get_u64(bytes, 104);
        let tri_next_offset = get_u64(bytes, 112);
        let tri_logp_offset = get_u64(bytes, 120);

        let valid = version == K_VERSION
            && hash_capacity != 0
            && (hash_capacity & (hash_capacity - 1)) == 0
            && u64::from(eos) < words
            && u64::from(bos) < words
            && words < size
            && bigrams < size
            && trigrams < size
            && fits(hash_offset, hash_capacity, 16, size)
            && fits(word_offset, words, 16, size)
            && fits(begin_offset, words + 1, 4, size)
            && fits(next_offset, bigrams, 4, size)
            && fits(logp_offset, bigrams, 4, size)
            && fits(bigram_backoff_offset, bigrams, 4, size)
            && fits(tri_begin_offset, bigrams + 1, 4, size)
            && fits(tri_next_offset, trigrams, 4, size)
            && fits(tri_logp_offset, trigrams, 4, size)
            && aligned(hash_offset, 8)
            && aligned(word_offset, 4)
            && aligned(begin_offset, 4)
            && aligned(next_offset, 4)
            && aligned(logp_offset, 4)
            && aligned(bigram_backoff_offset, 4)
            && aligned(tri_begin_offset, 4)
            && aligned(tri_next_offset, 4)
            && aligned(tri_logp_offset, 4);
        if !valid {
            return false;
        }
        self.compact = false;
        self.version = version;
        self.words_count = words as u32;
        self.eos = eos as i32;
        self.bos = bos as i32;
        self.bigrams = bigrams;
        self.trigrams = trigrams;
        self.hash_mask = hash_capacity - 1;
        self.unseen_lower = unseen_lower;
        self.unseen_ml = unseen_ml;
        self.hash_offset = hash_offset;
        self.word_offset = word_offset;
        self.begin_offset = begin_offset;
        self.next_offset = next_offset;
        self.logp_offset = logp_offset;
        self.bigram_backoff_offset = bigram_backoff_offset;
        self.tri_begin_offset = tri_begin_offset;
        self.tri_next_offset = tri_next_offset;
        self.tri_logp_offset = tri_logp_offset;
        self.read_u32(self.begin_offset + words * 4) == bigrams as u32
            && self.read_u32(self.tri_begin_offset + bigrams * 4) == trigrams as u32
    }

    fn parse_v3(&mut self) -> bool {
        let bytes = &self.data;
        let size = bytes.len() as u64;
        let version = get_u32(bytes, 8);
        let words = u64::from(get_u32(bytes, 12));
        let eos = get_u32(bytes, 16);
        let bos = get_u32(bytes, 20);
        let bigrams = get_u64(bytes, 24);
        let trigrams = get_u64(bytes, 32);
        let hash_capacity = get_u64(bytes, 40);
        let unseen_lower = get_f32(bytes, 48);
        let unseen_ml = get_f32(bytes, 52);
        let tri_block_shift = get_u32(bytes, 56);
        let hash_offset = get_u64(bytes, 64);
        let word_offset = get_u64(bytes, 72);
        let begin_offset = get_u64(bytes, 80);
        let next_offset = get_u64(bytes, 88);
        let logp_offset = get_u64(bytes, 96);
        let bigram_backoff_offset = get_u64(bytes, 104);
        let tri_base_offset = get_u64(bytes, 112);
        let tri_lo_offset = get_u64(bytes, 120);
        let tri_next_offset = get_u64(bytes, 128);
        let tri_logp_offset = get_u64(bytes, 136);
        let blocks = if tri_block_shift <= 16 {
            (bigrams >> tri_block_shift) + 1
        } else {
            0
        };

        let valid = version == K_VERSION3
            && hash_capacity != 0
            && (hash_capacity & (hash_capacity - 1)) == 0
            && u64::from(eos) < words
            && u64::from(bos) < words
            && words <= u64::from(K_MAX_COMPACT_WORDS)
            && tri_block_shift <= 16
            && words < size
            && bigrams < size
            && trigrams < size
            && fits(hash_offset, hash_capacity, 8, size)
            && fits(word_offset, words, 6, size)
            && fits(begin_offset, words + 1, 4, size)
            && fits(next_offset, bigrams, 3, size)
            && fits(logp_offset, bigrams, 2, size)
            && fits(bigram_backoff_offset, bigrams, 2, size)
            && fits(tri_base_offset, blocks, 4, size)
            && fits(tri_lo_offset, bigrams + 1, 2, size)
            && fits(tri_next_offset, trigrams, 3, size)
            && fits(tri_logp_offset, trigrams, 2, size)
            && aligned(hash_offset, 8)
            && aligned(word_offset, 2)
            && aligned(begin_offset, 4)
            && aligned(logp_offset, 2)
            && aligned(bigram_backoff_offset, 2)
            && aligned(tri_base_offset, 4)
            && aligned(tri_lo_offset, 2)
            && aligned(tri_logp_offset, 2);
        if !valid {
            return false;
        }
        self.compact = true;
        self.version = version;
        self.words_count = words as u32;
        self.eos = eos as i32;
        self.bos = bos as i32;
        self.bigrams = bigrams;
        self.trigrams = trigrams;
        self.hash_mask = hash_capacity - 1;
        self.unseen_lower = unseen_lower;
        self.unseen_ml = unseen_ml;
        self.tri_block_shift = tri_block_shift;
        self.hash_offset = hash_offset;
        self.word_offset = word_offset;
        self.begin_offset = begin_offset;
        self.next_offset = next_offset;
        self.logp_offset = logp_offset;
        self.bigram_backoff_offset = bigram_backoff_offset;
        self.tri_base_offset = tri_base_offset;
        self.tri_lo_offset = tri_lo_offset;
        self.tri_next_offset = tri_next_offset;
        self.tri_logp_offset = tri_logp_offset;
        self.read_u32(self.begin_offset + words * 4) == bigrams as u32
            && self.tri_begin(bigrams) == trigrams
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn words(&self) -> u32 {
        self.words_count
    }

    pub fn bos(&self) -> i32 {
        self.bos
    }

    pub fn eos(&self) -> i32 {
        self.eos
    }

    fn read_u16(&self, offset: u64) -> u16 {
        get_u16(&self.data, offset as usize)
    }

    fn read_u32(&self, offset: u64) -> u32 {
        get_u32(&self.data, offset as usize)
    }

    fn read_i16(&self, offset: u64) -> i16 {
        get_i16(&self.data, offset as usize)
    }

    fn read_u64(&self, offset: u64) -> u64 {
        get_u64(&self.data, offset as usize)
    }

    fn read_f32(&self, offset: u64) -> f32 {
        get_f32(&self.data, offset as usize)
    }

    fn dequantize(q: i16) -> f64 {
        f64::from(q) / K_LOG_SCALE
    }

    fn ln_lower(&self, word: i32) -> f64 {
        let word = word as u64;
        if self.compact {
            Self::dequantize(self.read_i16(self.word_offset + word * 6))
        } else {
            f64::from(self.read_f32(self.word_offset + word * 16))
        }
    }

    fn ln_ml(&self, word: i32) -> f64 {
        let word = word as u64;
        if self.compact {
            Self::dequantize(self.read_i16(self.word_offset + word * 6 + 2))
        } else {
            f64::from(self.read_f32(self.word_offset + word * 16 + 4))
        }
    }

    fn ln_backoff(&self, word: i32) -> f64 {
        let word = word as u64;
        if self.compact {
            Self::dequantize(self.read_i16(self.word_offset + word * 6 + 4))
        } else {
            f64::from(self.read_f32(self.word_offset + word * 16 + 8))
        }
    }

    fn bigram_logp(&self, index: u64) -> f64 {
        if self.compact {
            Self::dequantize(self.read_i16(self.logp_offset + index * 2))
        } else {
            f64::from(self.read_f32(self.logp_offset + index * 4))
        }
    }

    fn bigram_backoff(&self, index: u64) -> f64 {
        if self.compact {
            Self::dequantize(self.read_i16(self.bigram_backoff_offset + index * 2))
        } else {
            f64::from(self.read_f32(self.bigram_backoff_offset + index * 4))
        }
    }

    fn tri_logp(&self, index: u64) -> f64 {
        if self.compact {
            Self::dequantize(self.read_i16(self.tri_logp_offset + index * 2))
        } else {
            f64::from(self.read_f32(self.tri_logp_offset + index * 4))
        }
    }

    fn tri_begin(&self, bigram: u64) -> u64 {
        if self.compact {
            let base = u64::from(
                self.read_u32(self.tri_base_offset + (bigram >> self.tri_block_shift) * 4),
            );
            base + u64::from(self.read_u16(self.tri_lo_offset + bigram * 2))
        } else {
            u64::from(self.read_u32(self.tri_begin_offset + bigram * 4))
        }
    }

    fn begin(&self, word: u32) -> u32 {
        self.read_u32(self.begin_offset + u64::from(word) * 4)
    }

    pub fn id(&self, text: &[u8]) -> i32 {
        let key = hash_text(text);
        let capacity = self.hash_mask.saturating_add(1);
        if self.compact {
            let high = key & K_KEY_MASK;
            let mut i = key & self.hash_mask;
            for _ in 0..capacity {
                let slot = self.read_u64(self.hash_offset + i * 8);
                if slot == 0 {
                    return K_UNSEEN;
                }
                if slot & K_KEY_MASK == high {
                    let id = (slot & 0xFF_FFFF).wrapping_sub(1);
                    return if id < u64::from(self.words_count) {
                        id as i32
                    } else {
                        K_UNSEEN
                    };
                }
                i = (i + 1) & self.hash_mask;
            }
            return K_UNSEEN;
        }
        let mut i = key & self.hash_mask;
        for _ in 0..capacity {
            let offset = self.hash_offset + i * 16;
            let slot_key = self.read_u64(offset);
            if slot_key == key {
                let id = self.read_u32(offset + 8);
                return if id < self.words_count {
                    id as i32
                } else {
                    K_UNSEEN
                };
            }
            if slot_key == 0 {
                return K_UNSEEN;
            }
            i = (i + 1) & self.hash_mask;
        }
        K_UNSEEN
    }

    fn find_bigram(&self, first: u64, last: u64, word: u32) -> i64 {
        let mut first = first;
        let mut last = last;
        if !self.compact {
            let end = last;
            let mut lo = first;
            let mut hi = last;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.read_u32(self.next_offset + mid * 4) < word {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            return if lo < end && self.read_u32(self.next_offset + lo * 4) == word {
                lo as i64
            } else {
                -1
            };
        }
        let end = last;
        while first < last {
            let mid = first + (last - first) / 2;
            if get_id24(&self.data, (self.next_offset + mid * 3) as usize) < word {
                first = mid + 1;
            } else {
                last = mid;
            }
        }
        if first < end && get_id24(&self.data, (self.next_offset + first * 3) as usize) == word {
            first as i64
        } else {
            -1
        }
    }

    fn find_trigram(&self, first: u64, last: u64, word: u32) -> i64 {
        let mut first = first;
        let mut last = last;
        if !self.compact {
            let end = last;
            let mut lo = first;
            let mut hi = last;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.read_u32(self.tri_next_offset + mid * 4) < word {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            return if lo < end && self.read_u32(self.tri_next_offset + lo * 4) == word {
                lo as i64
            } else {
                -1
            };
        }
        let end = last;
        while first < last {
            let mid = first + (last - first) / 2;
            if get_id24(&self.data, (self.tri_next_offset + mid * 3) as usize) < word {
                first = mid + 1;
            } else {
                last = mid;
            }
        }
        if first < end && get_id24(&self.data, (self.tri_next_offset + first * 3) as usize) == word
        {
            first as i64
        } else {
            -1
        }
    }

    pub fn start(&self, word: i32, sentence_start: bool) -> f64 {
        if sentence_start {
            return self.log_prob(self.bos, word);
        }
        if word == K_UNSEEN {
            f64::from(self.unseen_ml)
        } else {
            self.ln_ml(word)
        }
    }

    pub fn log_prob(&self, history: i32, word: i32) -> f64 {
        let lower = if word == K_UNSEEN {
            f64::from(self.unseen_lower)
        } else {
            self.ln_lower(word)
        };
        if history == K_UNSEEN {
            return lower;
        }
        if word != K_UNSEEN {
            let history = history as u32;
            let found = self.find_bigram(
                u64::from(self.begin(history)),
                u64::from(self.begin(history.wrapping_add(1))),
                word as u32,
            );
            if found >= 0 {
                return self.bigram_logp(found as u64);
            }
        }
        self.ln_backoff(history) + lower
    }

    pub fn log_prob3(&self, history2: i32, history: i32, word: i32) -> f64 {
        let bigram = self.log_prob(history, word);
        if history2 == K_UNSEEN || history == K_UNSEEN {
            return bigram;
        }
        let history2 = history2 as u32;
        let pair = self.find_bigram(
            u64::from(self.begin(history2)),
            u64::from(self.begin(history2.wrapping_add(1))),
            history as u32,
        );
        if pair < 0 {
            return bigram;
        }
        let pair = pair as u64;
        if word != K_UNSEEN {
            let found =
                self.find_trigram(self.tri_begin(pair), self.tri_begin(pair + 1), word as u32);
            if found >= 0 {
                return self.tri_logp(found as u64);
            }
        }
        self.bigram_backoff(pair) + bigram
    }

    pub fn decompose(&self, text: &str) -> Vec<i32> {
        const MAX_CHARS: usize = 8;
        let bytes = text.as_bytes();
        let mut starts: Vec<usize> = Vec::new();
        for (i, &byte) in bytes.iter().enumerate() {
            if byte & 0xC0 != 0x80 {
                starts.push(i);
            }
        }
        starts.push(bytes.len());
        let n = starts.len() - 1;
        let mut best = vec![f64::NEG_INFINITY; n + 1];
        let mut back = vec![0usize; n + 1];
        let mut ids = vec![K_UNSEEN; n + 1];
        best[0] = 0.0;
        for i in 0..n {
            for j in i + 1..=n.min(i + MAX_CHARS) {
                let id = self.id(&bytes[starts[i]..starts[j]]);
                if id == K_UNSEEN && j > i + 1 {
                    continue;
                }
                let word_score = if id == K_UNSEEN {
                    f64::from(self.unseen_ml)
                } else {
                    self.ln_ml(id)
                };
                let score = best[i] + word_score;
                if score > best[j] {
                    best[j] = score;
                    back[j] = i;
                    ids[j] = id;
                }
            }
        }
        let mut parts = Vec::new();
        let mut k = n;
        while k > 0 {
            parts.push(ids[k]);
            k = back[k];
        }
        parts.reverse();
        parts
    }

    pub fn text_log_prob(&self, text: &str, sentence_start: bool) -> f64 {
        let bytes = text.as_bytes();
        let mut at: Vec<usize> = vec![0];
        let mut i = 0usize;
        while i < bytes.len() {
            let c = bytes[i];
            i += if c < 0x80 {
                1
            } else if c < 0xE0 {
                2
            } else if c < 0xF0 {
                3
            } else {
                4
            };
            at.push(i.min(bytes.len()));
        }
        let n = at.len() - 1;
        let mut states: Vec<Vec<State>> = vec![Vec::new(); n + 1];
        const K_STATES: usize = 4;
        for end in 1..=n {
            let start_floor = if end > 8 { end - 8 } else { 0 };
            for start in start_floor..end {
                if start > 0 && states[start].is_empty() {
                    continue;
                }
                let id = self.id(&bytes[at[start]..at[end]]);
                if id == K_UNSEEN && end - start > 1 {
                    continue;
                }
                let from: Vec<State> = if start > 0 {
                    states[start].clone()
                } else {
                    vec![State {
                        value: 0.0,
                        prev2: K_UNSEEN,
                        prev1: K_UNSEEN,
                    }]
                };
                for s in &from {
                    let value = s.value
                        + if start > 0 {
                            self.log_prob3(s.prev2, s.prev1, id)
                        } else {
                            self.start(id, sentence_start)
                        };
                    let next = State {
                        value,
                        prev2: s.prev1,
                        prev1: id,
                    };
                    let here = &mut states[end];
                    if let Some(same) = here.iter_mut().find(|o| o.prev1 == id) {
                        if value > same.value {
                            *same = next;
                        }
                        continue;
                    }
                    if here.len() < K_STATES {
                        here.push(next);
                        continue;
                    }
                    let mut worst = 0usize;
                    for index in 1..here.len() {
                        if here[index].value < here[worst].value {
                            worst = index;
                        }
                    }
                    if value > here[worst].value {
                        here[worst] = next;
                    }
                }
            }
        }
        states[n]
            .iter()
            .map(|state| state.value)
            .fold(f64::NEG_INFINITY, f64::max)
    }
}
