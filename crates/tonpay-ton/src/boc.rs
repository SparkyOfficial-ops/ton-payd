use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

use crate::cell::Cell;
use crate::TonError;

/// Standard TON Bag of Cells magic prefix (`reached_boc_magic_prefix`).
pub const BOC_MAGIC: [u8; 4] = [0xb5, 0xee, 0x9c, 0x72];

/// Serializes a root TVM `Cell` into a canonical Bag of Cells (BoC) with CRC32C checksum.
pub fn serialize_boc(root: &Arc<Cell>, include_crc32c: bool) -> Vec<u8> {
    // Post-order DFS then reverse yields valid topological order (parents before children, root at 0).
    let mut post_order: Vec<Arc<Cell>> = Vec::new();
    let mut visited: HashSet<[u8; 32]> = HashSet::new();
    collect_post_order(root, &mut visited, &mut post_order);
    post_order.reverse();

    let cells = post_order;
    let mut index_by_hash: HashMap<[u8; 32], usize> = HashMap::with_capacity(cells.len());
    for (idx, cell) in cells.iter().enumerate() {
        index_by_hash.insert(cell.hash(), idx);
    }

    let size_bytes = min_bytes_for(cells.len());
    let mut cells_payload = Vec::new();
    for cell in &cells {
        cells_payload.push(cell.d1());
        cells_payload.push(cell.d2());
        cells_payload.extend_from_slice(&cell.augmented_data());
        for child in cell.refs() {
            let child_idx = index_by_hash[&child.hash()];
            push_be_uint(&mut cells_payload, child_idx as u64, size_bytes);
        }
    }

    let off_bytes = min_bytes_for(cells_payload.len());
    let flags: u8 = ((if include_crc32c { 1 } else { 0 }) << 6) | (size_bytes as u8);

    let mut out = Vec::with_capacity(16 + cells_payload.len() + 4);
    out.extend_from_slice(&BOC_MAGIC);
    out.push(flags);
    out.push(off_bytes as u8);
    push_be_uint(&mut out, cells.len() as u64, size_bytes); // cells count
    push_be_uint(&mut out, 1, size_bytes); // roots count
    push_be_uint(&mut out, 0, size_bytes); // absent count
    push_be_uint(&mut out, cells_payload.len() as u64, off_bytes); // tot_cells_size
    push_be_uint(&mut out, 0, size_bytes); // root index = 0
    out.extend_from_slice(&cells_payload);

    if include_crc32c {
        let crc = crc32c(&out);
        out.extend_from_slice(&crc.to_le_bytes());
    }
    out
}

pub fn serialize_boc_base64(root: &Arc<Cell>) -> String {
    STANDARD.encode(serialize_boc(root, true))
}

pub fn deserialize_boc_base64(b64: &str) -> Result<Arc<Cell>, TonError> {
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|e| TonError::InvalidBoc(format!("base64 decode failed: {e}")))?;
    deserialize_boc(&bytes)
}

/// Deserializes a standard TON BoC (`0xb5ee9c72`), validating CRC32C when present.
pub fn deserialize_boc(bytes: &[u8]) -> Result<Arc<Cell>, TonError> {
    if bytes.len() < 10 {
        return Err(TonError::InvalidBoc("BoC buffer too short".into()));
    }
    if bytes[..4] != BOC_MAGIC {
        return Err(TonError::InvalidBoc(format!(
            "unsupported BoC magic {:02x?}",
            &bytes[..4]
        )));
    }
    let flags = bytes[4];
    let has_idx = (flags & 0x80) != 0;
    let has_crc32c = (flags & 0x40) != 0;
    let size_bytes = (flags & 0x07) as usize;
    let off_bytes = bytes[5] as usize;

    if size_bytes == 0 || size_bytes > 4 || off_bytes == 0 || off_bytes > 8 {
        return Err(TonError::InvalidBoc(format!(
            "invalid size_bytes={size_bytes} or off_bytes={off_bytes}"
        )));
    }

    let payload_end = if has_crc32c {
        if bytes.len() < 14 {
            return Err(TonError::InvalidBoc("truncated CRC32C BoC".into()));
        }
        let body = &bytes[..bytes.len() - 4];
        let expected_crc = crc32c(body);
        let actual_crc = u32::from_le_bytes([
            bytes[bytes.len() - 4],
            bytes[bytes.len() - 3],
            bytes[bytes.len() - 2],
            bytes[bytes.len() - 1],
        ]);
        if expected_crc != actual_crc {
            return Err(TonError::InvalidBoc(format!(
                "CRC32C mismatch: expected 0x{expected_crc:08x}, got 0x{actual_crc:08x}"
            )));
        }
        bytes.len() - 4
    } else {
        bytes.len()
    };

    let mut pos = 6usize;
    let cells_count = read_be_uint(bytes, &mut pos, size_bytes)? as usize;
    let roots_count = read_be_uint(bytes, &mut pos, size_bytes)? as usize;
    let absent_count = read_be_uint(bytes, &mut pos, size_bytes)? as usize;
    let tot_cells_size = read_be_uint(bytes, &mut pos, off_bytes)? as usize;

    if roots_count == 0 || absent_count != 0 || cells_count == 0 {
        return Err(TonError::InvalidBoc(format!(
            "invalid BoC header counts: cells={cells_count}, roots={roots_count}, absent={absent_count}"
        )));
    }

    let mut root_indices = Vec::with_capacity(roots_count);
    for _ in 0..roots_count {
        root_indices.push(read_be_uint(bytes, &mut pos, size_bytes)? as usize);
    }

    if has_idx {
        let idx_size = cells_count
            .checked_mul(off_bytes)
            .ok_or_else(|| TonError::InvalidBoc("index table overflow".into()))?;
        pos = pos
            .checked_add(idx_size)
            .ok_or_else(|| TonError::InvalidBoc("index offset overflow".into()))?;
    }

    if pos + tot_cells_size > payload_end {
        return Err(TonError::InvalidBoc(
            "cell payload exceeds BoC buffer".into(),
        ));
    }

    struct RawCell {
        data: Vec<u8>,
        bit_len: usize,
        ref_indices: Vec<usize>,
    }

    let mut raw_cells = Vec::with_capacity(cells_count);
    for _ in 0..cells_count {
        if pos + 2 > payload_end {
            return Err(TonError::InvalidBoc("truncated cell descriptors".into()));
        }
        let d1 = bytes[pos];
        let d2 = bytes[pos + 1];
        pos += 2;

        let refs_count = (d1 & 0x07) as usize;
        let is_exotic = (d1 & 0x08) != 0;
        if is_exotic {
            return Err(TonError::InvalidBoc(
                "exotic cells are not supported in BoC parser".into(),
            ));
        }

        let byte_len = ((d2 as usize) >> 1) + ((d2 as usize) & 1);
        let is_padded = (d2 & 1) != 0;
        if pos + byte_len > payload_end {
            return Err(TonError::InvalidBoc("truncated cell data".into()));
        }
        let mut cell_data = bytes[pos..pos + byte_len].to_vec();
        pos += byte_len;

        let bit_len = if is_padded {
            strip_augmentation_bits(&mut cell_data)?
        } else {
            byte_len * 8
        };

        let mut ref_indices = Vec::with_capacity(refs_count);
        for _ in 0..refs_count {
            let r_idx = read_be_uint(bytes, &mut pos, size_bytes)? as usize;
            if r_idx >= cells_count {
                return Err(TonError::InvalidBoc(format!(
                    "reference index {r_idx} out of bounds ({cells_count})"
                )));
            }
            ref_indices.push(r_idx);
        }

        raw_cells.push(RawCell {
            data: cell_data,
            bit_len,
            ref_indices,
        });
    }

    // Reconstruct cells in reverse topological order (children before parents).
    let mut built: Vec<Option<Arc<Cell>>> = vec![None; cells_count];
    for idx in (0..cells_count).rev() {
        let rc = &raw_cells[idx];
        let mut refs = Vec::with_capacity(rc.ref_indices.len());
        for &r_idx in &rc.ref_indices {
            let child = built[r_idx].clone().ok_or_else(|| {
                TonError::InvalidBoc(format!("non-topological reference {idx} -> {r_idx}"))
            })?;
            refs.push(child);
        }
        built[idx] = Some(Cell::from_parts(rc.data.clone(), rc.bit_len, refs)?);
    }

    let root_idx = root_indices[0];
    built
        .get(root_idx)
        .and_then(|c| c.clone())
        .ok_or_else(|| TonError::InvalidBoc("missing root cell".into()))
}

fn collect_post_order(cell: &Arc<Cell>, visited: &mut HashSet<[u8; 32]>, out: &mut Vec<Arc<Cell>>) {
    if !visited.insert(cell.hash()) {
        return;
    }
    for r in cell.refs() {
        collect_post_order(r, visited, out);
    }
    out.push(Arc::clone(cell));
}

fn min_bytes_for(val: usize) -> usize {
    if val < (1 << 8) {
        1
    } else if val < (1 << 16) {
        2
    } else if val < (1 << 24) {
        3
    } else {
        4
    }
}

fn push_be_uint(buf: &mut Vec<u8>, value: u64, width: usize) {
    let be = value.to_be_bytes();
    buf.extend_from_slice(&be[8 - width..]);
}

fn read_be_uint(buf: &[u8], pos: &mut usize, width: usize) -> Result<u64, TonError> {
    if *pos + width > buf.len() {
        return Err(TonError::InvalidBoc("unexpected EOF in BoC header".into()));
    }
    let mut val = 0u64;
    for &b in &buf[*pos..*pos + width] {
        val = (val << 8) | u64::from(b);
    }
    *pos += width;
    Ok(val)
}

fn strip_augmentation_bits(data: &mut [u8]) -> Result<usize, TonError> {
    let last = *data
        .last()
        .ok_or_else(|| TonError::InvalidBoc("padded cell with empty bytes".into()))?;
    if last == 0 {
        return Err(TonError::InvalidBoc(
            "invalid cell padding: trailing byte is zero".into(),
        ));
    }
    let trailing_zeros = last.trailing_zeros() as usize;
    let valid_bits_in_last = 7 - trailing_zeros;
    // Clear the marker `1` bit and anything below it
    if valid_bits_in_last == 0 {
        *data.last_mut().unwrap() = 0;
    } else {
        let mask = 0xffu8 << (8 - valid_bits_in_last);
        *data.last_mut().unwrap() &= mask;
    }
    Ok((data.len() - 1) * 8 + valid_bits_in_last)
}

/// CRC32C (Castagnoli polynomial 0x82F63B78) used by TON BoC envelopes.
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0x82f6_3b78;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}
