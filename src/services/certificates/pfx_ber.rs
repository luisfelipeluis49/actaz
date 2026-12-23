//! Bounded BER to DER rewriting for PKCS#12 files (#455).
//!
//! PKCS#12 allows BER, and some browsers and Java tools use it: indefinite lengths, and OCTET STRINGs cut
//! into segments. The decoder reads DER only, so each layer of a file passes through here first.
//!
//! Limits: 64 KiB of input, a fixed depth and a fixed number of elements. The output is never longer than
//! the input: an indefinite length costs three bytes (`80` and the closing `00 00`), and the longest DER
//! length for this input size costs the same three. So the buffer never grows, and no unwiped copy of a
//! private key stays behind. Contents of primitive elements, certificates among them, are copied as they are.

use super::error::CertificateError;
use super::pfx::MAX_PFX_BYTES;
use super::secret::SecretBytes;

const MAX_DEPTH: usize = 16;
const MAX_ELEMENTS: usize = 8192;

const TAG_OCTET_STRING: u8 = 0x04;
const CONSTRUCTED: u8 = 0x20;
const HIGH_TAG_NUMBER: u8 = 0x1F;
const END_OF_CONTENTS: [u8; 2] = [0, 0];

/// Rewrites the first element of `input` in DER and returns it with the bytes that follow it.
pub(crate) fn first_element_to_der(input: &[u8]) -> Result<(SecretBytes, &[u8]), CertificateError> {
    if input.len() > MAX_PFX_BYTES {
        return Err(CertificateError::PfxTooLarge {
            max_bytes: MAX_PFX_BYTES,
        });
    }
    let mut rewriter = Rewriter {
        out: SecretBytes::with_capacity(input.len()),
        elements: 0,
    };
    let rest = rewriter.element(input, 0, false)?;
    Ok((rewriter.out, rest))
}

struct Rewriter {
    out: SecretBytes,
    elements: usize,
}

impl Rewriter {
    /// Writes one element. Inside a segmented OCTET STRING only the content is written, so the segments join.
    fn element<'a>(&mut self, input: &'a [u8], depth: usize, joining: bool) -> Result<&'a [u8], CertificateError> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS || depth > MAX_DEPTH {
            return Err(CertificateError::MalformedPfx);
        }
        let header = Header::read(input)?;
        let is_octet_string = header.tag & !CONSTRUCTED == TAG_OCTET_STRING;
        if joining && !is_octet_string {
            return Err(CertificateError::MalformedPfx);
        }
        let start = self.out.len();
        let rest = if header.tag & CONSTRUCTED == 0 {
            let (content, rest) = header.definite_content()?;
            self.out.extend_from_slice(content);
            rest
        } else {
            self.children(&header, depth + 1, is_octet_string)?
        };
        if !joining {
            let tag = if is_octet_string { TAG_OCTET_STRING } else { header.tag };
            self.put_header_before(start, tag);
        }
        Ok(rest)
    }

    fn children<'a>(&mut self, header: &Header<'a>, depth: usize, joining: bool) -> Result<&'a [u8], CertificateError> {
        if header.length.is_some() {
            let (mut content, rest) = header.definite_content()?;
            while !content.is_empty() {
                content = self.element(content, depth, joining)?;
            }
            return Ok(rest);
        }
        let mut content = header.after;
        loop {
            if let Some(rest) = content.strip_prefix(&END_OF_CONTENTS) {
                return Ok(rest);
            }
            content = self.element(content, depth, joining)?;
        }
    }

    /// Appends the DER header of the content written since `start`, then moves it to the front.
    fn put_header_before(&mut self, start: usize, tag: u8) {
        let content_len = self.out.len() - start;
        let [.., high, low] = content_len.to_be_bytes();
        self.out.push(tag);
        match content_len {
            0..=0x7F => self.out.push(low),
            0x80..=0xFF => self.out.extend_from_slice(&[0x81, low]),
            _ => self.out.extend_from_slice(&[0x82, high, low]),
        }
        let header_len = self.out.len() - start - content_len;
        self.out.as_mut_slice()[start..].rotate_right(header_len);
    }
}

struct Header<'a> {
    tag: u8,
    /// `None` is the indefinite form.
    length: Option<usize>,
    after: &'a [u8],
}

impl<'a> Header<'a> {
    fn read(input: &'a [u8]) -> Result<Self, CertificateError> {
        let [tag, first, after @ ..] = input else {
            return Err(CertificateError::MalformedPfx);
        };
        // PKCS#12 has no tag number above 30, and tag 0 only closes an indefinite length.
        if *tag == 0 || tag & HIGH_TAG_NUMBER == HIGH_TAG_NUMBER {
            return Err(CertificateError::MalformedPfx);
        }
        let (length, after) = match first {
            0x00..=0x7F => (Some(usize::from(*first)), after),
            0x80 => (None, after),
            0x81..=0x84 => {
                let (octets, after) = after
                    .split_at_checked(usize::from(first & 0x7F))
                    .ok_or(CertificateError::MalformedPfx)?;
                let length = octets.iter().fold(0, |len, octet| (len << 8) | usize::from(*octet));
                (Some(length), after)
            }
            _ => return Err(CertificateError::MalformedPfx),
        };
        Ok(Self {
            tag: *tag,
            length,
            after,
        })
    }

    fn definite_content(&self) -> Result<(&'a [u8], &'a [u8]), CertificateError> {
        self.length
            .and_then(|length| self.after.split_at_checked(length))
            .ok_or(CertificateError::MalformedPfx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn der(input: &[u8]) -> Result<Vec<u8>, CertificateError> {
        first_element_to_der(input).map(|(out, _)| {
            assert!(out.len() <= input.len(), "output longer than input");
            assert_eq!(out.capacity(), input.len(), "the buffer grew");
            out.as_slice().to_vec()
        })
    }

    fn definite(tag: u8, content: &[u8]) -> Vec<u8> {
        let [.., high, low] = content.len().to_be_bytes();
        let mut out = match content.len() {
            0..=0x7F => vec![tag, low],
            0x80..=0xFF => vec![tag, 0x81, low],
            _ => vec![tag, 0x82, high, low],
        };
        out.extend_from_slice(content);
        out
    }

    fn indefinite(tag: u8, content: &[u8]) -> Vec<u8> {
        [&[tag, 0x80], content, &[0, 0]].concat()
    }

    #[test]
    fn der_input_is_copied_byte_for_byte_and_the_rest_is_returned() {
        for size in [0, 1, 0x7F, 0x80, 0xFF, 0x100, 60_000] {
            let nested = definite(
                0x30,
                &[definite(0x02, &[3]), definite(0x04, &vec![0xAB; size])].concat(),
            );
            assert_eq!(der(&nested).unwrap(), nested);
        }
        let (out, rest) = first_element_to_der(&[0x05, 0x00, 0xDE, 0xAD]).unwrap();
        assert_eq!((out.as_slice(), rest), (&[0x05, 0x00][..], &[0xDE, 0xAD][..]));
    }

    #[test]
    fn indefinite_lengths_and_segments_become_der_at_every_content_size() {
        for size in [0, 1, 0x7F, 0x80, 0xFF, 0x100, 0x1234, 60_000] {
            let content = vec![0x5A; size];
            let (left, right) = content.split_at(size / 2);
            let inner = indefinite(0x24, &definite(0x04, right));
            let segments = [definite(0x04, left), inner].concat();
            let ber = indefinite(0x30, &indefinite(0xA0, &indefinite(0x24, &segments)));
            let expected = definite(0x30, &definite(0xA0, &definite(0x04, &content)));
            assert_eq!(der(&ber).unwrap(), expected, "content of {size} bytes");
        }
    }

    #[test]
    fn long_form_lengths_are_shortened() {
        assert_eq!(der(&[0x04, 0x84, 0, 0, 0, 1, 7]).unwrap(), [0x04, 1, 7]);
        assert_eq!(der(&[0x04, 0x82, 0, 0]).unwrap(), [0x04, 0]);
    }

    #[test]
    fn malformed_encodings_are_refused() {
        let cases: [&[u8]; 11] = [
            &[],
            &[0x30],
            &[0x00, 0x00],
            &[0x04, 0x80, 0x00, 0x00],
            &[0x30, 0x80],
            &[0x30, 0x80, 0x00],
            &[0x30, 0x02, 0x00, 0x00],
            &[0x24, 0x03, 0x02, 0x01, 0x05],
            &[0x3F, 0x01, 0x00],
            &[0x04, 0x85, 0, 0, 0, 0, 0],
            &[0x04, 0x84, 0xFF, 0xFF, 0xFF, 0xFF],
        ];
        for case in cases {
            assert_eq!(der(case), Err(CertificateError::MalformedPfx), "{case:02X?}");
        }
    }

    #[test]
    fn cut_or_changed_input_never_panics_and_never_grows() {
        let segments = [definite(0x04, &[1; 200]), indefinite(0x24, &definite(0x04, &[2; 3]))].concat();
        let sample = indefinite(0x30, &[definite(0x02, &[3]), indefinite(0x24, &segments)].concat());
        for position in 0..sample.len() {
            assert!(der(&sample[..position]).is_err());
            for change in 1..=0xFF {
                let mut changed = sample.clone();
                changed[position] ^= change;
                let _ = der(&changed);
            }
        }
    }

    #[test]
    fn depth_elements_and_size_are_limited() {
        let nest = |levels: usize| (0..levels).fold(vec![0x05, 0x00], |inner, _| indefinite(0x30, &inner));
        assert!(der(&nest(MAX_DEPTH)).is_ok());
        assert_eq!(der(&nest(MAX_DEPTH + 1)), Err(CertificateError::MalformedPfx));
        assert_eq!(der(&[0x30, 0x80].repeat(30_000)), Err(CertificateError::MalformedPfx));

        let list = |items: usize| indefinite(0x30, &[0x05, 0x00].repeat(items));
        assert!(der(&list(MAX_ELEMENTS - 1)).is_ok());
        assert_eq!(der(&list(MAX_ELEMENTS)), Err(CertificateError::MalformedPfx));

        assert_eq!(
            der(&vec![0x30; MAX_PFX_BYTES + 1]),
            Err(CertificateError::PfxTooLarge {
                max_bytes: MAX_PFX_BYTES
            })
        );
    }
}
