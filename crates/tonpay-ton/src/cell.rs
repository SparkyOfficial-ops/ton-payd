use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::bits::{BitReader, BitWriter, MAX_CELL_BITS, MAX_CELL_REFS};
use crate::TonError;

/// Immutable TVM ordinary Cell containing up to 1023 data bits and up to 4 child references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    data: Vec<u8>,
    bit_len: usize,
    refs: Vec<Arc<Cell>>,
    depth: u16,
    hash: [u8; 32],
}

impl Cell {
    pub fn empty() -> Arc<Self> {
        CellBuilder::new().build()
    }

    pub fn from_parts(
        data: Vec<u8>,
        bit_len: usize,
        refs: Vec<Arc<Cell>>,
    ) -> Result<Arc<Self>, TonError> {
        if bit_len > MAX_CELL_BITS {
            return Err(TonError::CellOverflow(format!(
                "bit_len {bit_len} exceeds {MAX_CELL_BITS}"
            )));
        }
        if refs.len() > MAX_CELL_REFS {
            return Err(TonError::CellOverflow(format!(
                "refs len {} exceeds {MAX_CELL_REFS}",
                refs.len()
            )));
        }
        let depth = refs
            .iter()
            .map(|r| r.depth.saturating_add(1))
            .max()
            .unwrap_or(0);
        let hash = compute_representation_hash(&data, bit_len, &refs);
        Ok(Arc::new(Self {
            data,
            bit_len,
            refs,
            depth,
            hash,
        }))
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    pub fn refs(&self) -> &[Arc<Cell>] {
        &self.refs
    }

    pub fn depth(&self) -> u16 {
        self.depth
    }

    pub fn hash(&self) -> [u8; 32] {
        self.hash
    }

    pub fn hash_hex(&self) -> String {
        hex::encode(self.hash)
    }

    /// TVM descriptor byte d1 = refs_count (ordinary cell, level 0).
    pub fn d1(&self) -> u8 {
        self.refs.len() as u8
    }

    /// TVM descriptor byte d2 = floor(bits / 8) + ceil(bits / 8).
    pub fn d2(&self) -> u8 {
        ((self.bit_len / 8) + self.bit_len.div_ceil(8)) as u8
    }

    pub fn augmented_data(&self) -> Vec<u8> {
        augment_bytes(&self.data, self.bit_len)
    }

    pub fn reader(&self) -> BitReader<'_> {
        BitReader::new(&self.data, self.bit_len)
    }

    /// Counts total cells in this subtree (without deduplication; useful for complexity estimates).
    pub fn total_tree_nodes(&self) -> usize {
        1 + self
            .refs
            .iter()
            .map(|r| r.total_tree_nodes())
            .sum::<usize>()
    }
}

/// Fluent builder for constructing TVM Cells safely.
#[derive(Debug, Default, Clone)]
pub struct CellBuilder {
    writer: BitWriter,
    refs: Vec<Arc<Cell>>,
}

impl CellBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bit_len(&self) -> usize {
        self.writer.bit_len()
    }

    pub fn remaining_bits(&self) -> usize {
        self.writer.remaining_bits()
    }

    pub fn remaining_refs(&self) -> usize {
        MAX_CELL_REFS.saturating_sub(self.refs.len())
    }

    pub fn store_bit(&mut self, bit: bool) -> Result<&mut Self, TonError> {
        self.writer.store_bit(bit)?;
        Ok(self)
    }

    pub fn store_uint(&mut self, value: u128, bits: usize) -> Result<&mut Self, TonError> {
        self.writer.store_uint(value, bits)?;
        Ok(self)
    }

    pub fn store_int(&mut self, value: i128, bits: usize) -> Result<&mut Self, TonError> {
        self.writer.store_int(value, bits)?;
        Ok(self)
    }

    pub fn store_bytes(&mut self, data: &[u8]) -> Result<&mut Self, TonError> {
        self.writer.store_bytes(data)?;
        Ok(self)
    }

    pub fn store_coins(&mut self, amount: u128) -> Result<&mut Self, TonError> {
        self.writer.store_coins(amount)?;
        Ok(self)
    }

    pub fn store_address(
        &mut self,
        addr: Option<&tonpay_domain::TonAddress>,
    ) -> Result<&mut Self, TonError> {
        self.writer.store_address(addr)?;
        Ok(self)
    }

    pub fn store_ref(&mut self, cell: Arc<Cell>) -> Result<&mut Self, TonError> {
        if self.refs.len() >= MAX_CELL_REFS {
            return Err(TonError::CellOverflow(
                "cannot add more than 4 cell references".into(),
            ));
        }
        self.refs.push(cell);
        Ok(self)
    }

    pub fn build(self) -> Arc<Cell> {
        let (data, bit_len) = self.writer.into_parts();
        Cell::from_parts(data, bit_len, self.refs).expect("CellBuilder enforces cell limits")
    }
}

fn augment_bytes(data: &[u8], bit_len: usize) -> Vec<u8> {
    let byte_len = bit_len.div_ceil(8);
    let mut out = Vec::with_capacity(byte_len);
    out.extend_from_slice(&data[..data.len().min(byte_len)]);
    out.resize(byte_len, 0);
    let rem = bit_len % 8;
    if rem != 0 {
        let last = out.last_mut().expect("byte_len > 0 when rem != 0");
        let mask = 0xffu8 << (8 - rem);
        *last = (*last & mask) | (1 << (7 - rem));
    }
    out
}

fn compute_representation_hash(data: &[u8], bit_len: usize, refs: &[Arc<Cell>]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    let d1 = refs.len() as u8;
    let d2 = ((bit_len / 8) + bit_len.div_ceil(8)) as u8;
    hasher.update([d1, d2]);
    hasher.update(augment_bytes(data, bit_len));
    for r in refs {
        hasher.update(r.depth().to_be_bytes());
    }
    for r in refs {
        hasher.update(r.hash());
    }
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}
