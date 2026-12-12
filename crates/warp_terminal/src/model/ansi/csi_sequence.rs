// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Reads a whole CSI sequence out of a slice of bytes, for the sequences that make up nearly all
//! of what programs send. The rest is left to the parser, which takes one byte at a time.

use std::fmt;

/// The most parameters and subparameters a [`CsiSequence`] holds. A sequence with more is left to
/// the parser.
const MAX_PARAMS: usize = 16;

/// The parameters of a CSI sequence, each with its subparameters.
#[derive(Default)]
pub(super) struct CsiParams {
    values: [u16; MAX_PARAMS],
    len: usize,
    /// Bit `n` is set when `values[n]` is a subparameter of the parameter before it.
    subparams: u16,
}

impl CsiParams {
    #[inline]
    pub fn iter(&self) -> CsiParamsIter<'_> {
        CsiParamsIter {
            params: self,
            index: 0,
        }
    }
}

impl fmt::Debug for CsiParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// Iterates over the parameters, each a slice of its value and its subparameters.
pub(super) struct CsiParamsIter<'a> {
    params: &'a CsiParams,
    index: usize,
}

impl<'a> Iterator for CsiParamsIter<'a> {
    type Item = &'a [u16];

    #[inline]
    fn next(&mut self) -> Option<&'a [u16]> {
        let start = self.index;
        if start >= self.params.len {
            return None;
        }
        let mut end = start + 1;
        while end < self.params.len && self.params.subparams & (1 << end) != 0 {
            end += 1;
        }
        self.index = end;
        self.params.values.get(start..end)
    }
}

/// A complete CSI sequence.
pub(super) struct CsiSequence {
    pub params: CsiParams,
    intermediate: Option<u8>,
    pub action: char,
    /// How many bytes it takes up, from the escape to the final byte.
    pub len: usize,
}

impl CsiSequence {
    /// Reads the sequence at the start of `bytes`. `None` when there is no CSI sequence there, when
    /// it is unfinished, or when it holds anything but one private marker or one intermediate byte,
    /// parameters, and a final byte.
    #[inline]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let [0x1b, b'[', rest @ ..] = bytes else {
            return None;
        };
        let mut params = CsiParams::default();
        let mut value: u16 = 0;
        let mut intermediate = None;
        for (index, &byte) in rest.iter().enumerate() {
            match byte {
                b'0'..=b'9' if intermediate.is_none() || is_marker(intermediate) => {
                    value = value
                        .saturating_mul(10)
                        .saturating_add(u16::from(byte - b'0'));
                }
                b';' | b':' if intermediate.is_none() || is_marker(intermediate) => {
                    // The last value needs a place too.
                    if params.len + 1 >= MAX_PARAMS {
                        return None;
                    }
                    params.values[params.len] = value;
                    params.len += 1;
                    if byte == b':' {
                        params.subparams |= 1 << params.len;
                    }
                    value = 0;
                }
                b'<'..=b'?' if index == 0 => intermediate = Some(byte),
                b' '..=b'/' if intermediate.is_none() => intermediate = Some(byte),
                b'@'..=b'~' => {
                    params.values[params.len] = value;
                    params.len += 1;
                    return Some(Self {
                        params,
                        intermediate,
                        action: char::from(byte),
                        len: index + 3,
                    });
                }
                _ => return None,
            }
        }
        None
    }

    /// The private marker or the intermediate byte, as a slice of at most one byte.
    #[inline]
    pub fn intermediates(&self) -> &[u8] {
        self.intermediate.as_slice()
    }
}

/// Whether the byte is a private marker, which parameters may follow, not an intermediate byte,
/// which comes after them.
#[inline]
fn is_marker(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'<'..=b'?'))
}
