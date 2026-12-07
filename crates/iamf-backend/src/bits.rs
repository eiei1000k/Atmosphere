//! IAMF のビット列読み取り（MSB 先頭）。

use crate::IamfError;

/// IAMF で文字列に許される最大長（終端の NUL を含む）。
const MAX_STRING_BYTES: usize = 128;

/// バイト列を先頭ビットから順に読む。
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
    context: &'static str,
}

impl<'a> BitReader<'a> {
    /// `context` はエラー表示に使う（例: "Mix Presentation"）。
    pub fn new(data: &'a [u8], context: &'static str) -> Self {
        Self {
            data,
            bit: 0,
            context,
        }
    }

    fn truncated(&self) -> IamfError {
        IamfError::Truncated(self.context)
    }

    /// 読み取り済みのバイト数（切り上げ）。
    pub fn byte_position(&self) -> usize {
        self.bit.div_ceil(8)
    }

    pub fn bytes_remaining(&self) -> usize {
        self.data.len().saturating_sub(self.byte_position())
    }

    /// 最大 32 ビットの符号なし整数。
    pub fn read_bits(&mut self, count: u32) -> Result<u32, IamfError> {
        debug_assert!(count <= 32);
        if self.bit + count as usize > self.data.len() * 8 {
            return Err(self.truncated());
        }
        let mut value: u64 = 0;
        for _ in 0..count {
            let byte = self.data[self.bit / 8];
            let bit = (byte >> (7 - (self.bit % 8))) & 1;
            value = (value << 1) | u64::from(bit);
            self.bit += 1;
        }
        Ok(value as u32)
    }

    pub fn read_bool(&mut self) -> Result<bool, IamfError> {
        Ok(self.read_bits(1)? == 1)
    }

    pub fn read_u8(&mut self) -> Result<u8, IamfError> {
        Ok(self.read_bits(8)? as u8)
    }

    pub fn read_u16(&mut self) -> Result<u16, IamfError> {
        Ok(self.read_bits(16)? as u16)
    }

    pub fn read_i16(&mut self) -> Result<i16, IamfError> {
        Ok(self.read_bits(16)? as u16 as i16)
    }

    pub fn read_u32(&mut self) -> Result<u32, IamfError> {
        self.read_bits(32)
    }

    /// leb128()。IAMF では最大 8 バイトで、値は 32 ビットに収まる。
    pub fn read_leb128(&mut self) -> Result<u32, IamfError> {
        let mut value: u64 = 0;
        for i in 0..8 {
            let byte = self.read_u8()?;
            value |= u64::from(byte & 0x7f) << (i * 7);
            if byte & 0x80 == 0 {
                return u32::try_from(value).map_err(|_| {
                    IamfError::Invalid(format!(
                        "{}: leb128 の値が 32 ビットを超えます",
                        self.context
                    ))
                });
            }
        }
        Err(IamfError::Invalid(format!(
            "{}: leb128 が 8 バイトを超えます",
            self.context
        )))
    }

    /// NUL 終端の UTF-8 文字列（最大 128 バイト）。
    pub fn read_string(&mut self) -> Result<String, IamfError> {
        let mut bytes = Vec::new();
        for _ in 0..MAX_STRING_BYTES {
            let byte = self.read_u8()?;
            if byte == 0 {
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            bytes.push(byte);
        }
        Err(IamfError::Invalid(format!(
            "{}: 文字列の終端が 128 バイト以内にありません",
            self.context
        )))
    }

    /// バイト境界から `count` バイトを読む。
    pub fn read_bytes(&mut self, count: usize) -> Result<&'a [u8], IamfError> {
        if !self.bit.is_multiple_of(8) {
            return Err(IamfError::Invalid(format!(
                "{}: バイト境界ではありません",
                self.context
            )));
        }
        let start = self.bit / 8;
        let end = start.checked_add(count).ok_or_else(|| self.truncated())?;
        let bytes = self.data.get(start..end).ok_or_else(|| self.truncated())?;
        self.bit = end * 8;
        Ok(bytes)
    }

    /// 残りのバイト（バイト境界から）。
    pub fn rest(&mut self) -> Result<&'a [u8], IamfError> {
        let remaining = self.bytes_remaining();
        self.read_bytes(remaining)
    }
}

/// leb128 を書き出す（試験用の書き出しで使う）。
pub fn write_leb128(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bits_msb_first() {
        let data = [0b1010_1100, 0xff, 0x80, 0x01];
        let mut r = BitReader::new(&data, "test");
        assert_eq!(r.read_bits(5).unwrap(), 0b10101);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_bits(2).unwrap(), 0);
        assert_eq!(r.read_i16().unwrap(), -128);
        assert_eq!(r.read_u8().unwrap(), 1);
        assert!(matches!(r.read_bool(), Err(IamfError::Truncated(_))));
    }

    #[test]
    fn leb128_round_trip() {
        for value in [0, 1, 127, 128, 300, 16_383, 16_384, u32::MAX] {
            let mut bytes = Vec::new();
            write_leb128(&mut bytes, value);
            let mut r = BitReader::new(&bytes, "test");
            assert_eq!(r.read_leb128().unwrap(), value);
            assert_eq!(r.bytes_remaining(), 0);
        }
        // 冗長な表現（0x80 0x00）も受け付ける
        let mut r = BitReader::new(&[0x80, 0x00], "test");
        assert_eq!(r.read_leb128().unwrap(), 0);
    }

    #[test]
    fn strings_are_nul_terminated() {
        let data = b"en-us\0x";
        let mut r = BitReader::new(data, "test");
        assert_eq!(r.read_string().unwrap(), "en-us");
        assert_eq!(r.rest().unwrap(), b"x");
    }
}
