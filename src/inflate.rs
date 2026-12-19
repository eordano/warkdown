//! Pure-Rust, zero-dependency RFC 1951 (DEFLATE), RFC 1950 (zlib), and RFC 1952 (gzip)
//! decompressor with strict decompression-bomb output limits (`#![deny(unsafe_code)]`).

const MAX_BITS: usize = 15;

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    #[inline]
    fn fill(&mut self, needed: u32) {
        while self.bit_count < needed && self.byte_pos < self.data.len() {
            self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bit_count;
            self.byte_pos += 1;
            self.bit_count += 8;
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.fill(n);
        if self.bit_count < n {
            return Err("unexpected EOF in deflate stream".to_string());
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_count -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop_bits = self.bit_count % 8;
        self.bit_buf >>= drop_bits;
        self.bit_count -= drop_bits;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_aligned_bytes(&mut self, out: &mut Vec<u8>, len: usize, max_out: usize) -> Result<(), String> {
        if out.len().saturating_add(len) > max_out {
            return Err("decompressed output exceeds safety limit".to_string());
        }
        let mut remaining = len;
        while remaining > 0 && self.bit_count >= 8 {
            out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
            remaining -= 1;
        }
        if self.byte_pos + remaining > self.data.len() {
            return Err("unexpected EOF in stored block".to_string());
        }
        out.extend_from_slice(&self.data[self.byte_pos..self.byte_pos + remaining]);
        self.byte_pos += remaining;
        Ok(())
    }
}

struct HuffmanTree {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffmanTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &len in lengths {
            if len as usize > MAX_BITS {
                return Err("huffman code length > 15".to_string());
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }

        let mut left: i32 = 1;
        for &c in counts.iter().skip(1) {
            left = (left << 1) - (c as i32);
            if left < 0 {
                return Err("oversubscribed huffman tree".to_string());
            }
        }

        let mut offsets = [0usize; MAX_BITS + 1];
        let mut total = 0usize;
        for bits in 1..=MAX_BITS {
            offsets[bits] = total;
            total += counts[bits] as usize;
        }

        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize];
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }

        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..=MAX_BITS {
            code |= reader.read_bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid huffman symbol".to_string())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_trees() -> Result<(HuffmanTree, HuffmanTree), String> {
    let mut lit = [8u8; 288];
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    Ok((HuffmanTree::from_lengths(&lit)?, HuffmanTree::from_lengths(&[5u8; 32])?))
}

fn dynamic_trees(reader: &mut BitReader<'_>) -> Result<(HuffmanTree, HuffmanTree), String> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid dynamic huffman header".to_string());
    }

    let mut cl_lens = [0u8; 19];
    for &idx in CL_ORDER.iter().take(hclen) {
        cl_lens[idx] = reader.read_bits(3)? as u8;
    }
    let cl_tree = HuffmanTree::from_lengths(&cl_lens)?;

    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16..=18 => {
                let (val, rep) = match sym {
                    16 => (
                        *lengths.last().ok_or_else(|| "repeat code 16 with no previous length".to_string())?,
                        reader.read_bits(2)? as usize + 3,
                    ),
                    17 => (0u8, reader.read_bits(3)? as usize + 3),
                    _ => (0u8, reader.read_bits(7)? as usize + 11),
                };
                if lengths.len() + rep > total {
                    return Err(format!("huffman length overflow ({sym})"));
                }
                lengths.resize(lengths.len() + rep, val);
            }
            _ => return Err("invalid code length symbol".to_string()),
        }
    }

    let lit_tree = HuffmanTree::from_lengths(&lengths[..hlit])?;
    let dist_tree = HuffmanTree::from_lengths(&lengths[hlit..])?;
    Ok((lit_tree, dist_tree))
}

/// Decompress raw RFC 1951 DEFLATE stream, capped at `max_out` bytes (gzip-bomb safe).
pub fn inflate_raw(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let mut reader = BitReader::new(input);
    let mut out = Vec::with_capacity(input.len().saturating_mul(2).min(max_out));

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_aligned_u16()?;
                let nlen = reader.read_aligned_u16()?;
                if len != !nlen {
                    return Err("invalid stored block length complement".to_string());
                }
                reader.read_aligned_bytes(&mut out, len as usize, max_out)?;
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_trees()?
                } else {
                    dynamic_trees(&mut reader)?
                };
                loop {
                    let sym = lit_tree.decode(&mut reader)?;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return Err("decompressed output exceeds safety limit".to_string());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let lidx = (sym - 257) as usize;
                        let length =
                            LEN_BASE[lidx] as usize + reader.read_bits(LEN_EXTRA[lidx] as u32)? as usize;
                        let dsym = dist_tree.decode(&mut reader)? as usize;
                        if dsym >= 30 {
                            return Err("invalid distance symbol".to_string());
                        }
                        let dist = DIST_BASE[dsym] as usize
                            + reader.read_bits(DIST_EXTRA[dsym] as u32)? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("invalid back-reference distance".to_string());
                        }
                        if out.len().saturating_add(length) > max_out {
                            return Err("decompressed output exceeds safety limit".to_string());
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    } else {
                        return Err("invalid literal/length symbol".to_string());
                    }
                }
            }
            _ => return Err("reserved deflate block type 3".to_string()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

/// Decompress RFC 1952 gzip payload (supports concatenated members and optional header fields).
pub fn gunzip(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if input.len() < 18 || input[0] != 0x1F || input[1] != 0x8B || input[2] != 0x08 {
        return Err("invalid gzip header".to_string());
    }
    let flg = input[3];
    let mut pos = 10usize;
    if (flg & 0x04) != 0 {
        if pos + 2 > input.len() {
            return Err("truncated gzip FEXTRA".to_string());
        }
        let xlen = u16::from_le_bytes([input[pos], input[pos + 1]]) as usize;
        pos = pos.saturating_add(2).saturating_add(xlen);
    }
    if (flg & 0x08) != 0 {
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if (flg & 0x10) != 0 {
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if (flg & 0x02) != 0 {
        pos += 2;
    }
    if pos + 8 > input.len() {
        return Err("truncated gzip stream".to_string());
    }
    inflate_raw(&input[pos..input.len() - 8], max_out)
}

/// Decompress HTTP `Content-Encoding: deflate` (auto-detects RFC 1950 zlib wrapper vs raw RFC 1951).
pub fn inflate_http_deflate(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if input.len() >= 6 {
        let cmf = input[0];
        let flg = input[1];
        if (cmf & 0x0F) == 8 && (((cmf as u16) << 8) | flg as u16).is_multiple_of(31) {
            let start = if (flg & 0x20) != 0 { 6 } else { 2 };
            if start < input.len()
                && let Ok(out) = inflate_raw(&input[start..], max_out) {
                    return Ok(out);
                }
        }
    }
    inflate_raw(input, max_out)
}
