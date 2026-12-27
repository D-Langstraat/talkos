//! How a vector lies in the database.
//!
//! One made of words has a few dozen numbers and thousands of zeros. Written
//! out it takes 16 KB for a line of talk, and all of that is read for every
//! question. So the zeros are left out where that is shorter.

/// What such a blob begins with. Then comes how long the vector is, and then
/// each place that isn't zero with its number.
const MARK: &[u8; 4] = b"tsv1";
const HEAD: usize = 8;
const EACH: usize = 6;

pub fn pack(vector: &[f32]) -> Vec<u8> {
    let there = || (0u16..).zip(vector).filter(|(_, number)| **number != 0.0);
    let short = HEAD + EACH * there().count();
    let fits = vector.len() <= usize::from(u16::MAX);
    if !fits || short >= vector.len() * 4 {
        return vector.iter().flat_map(|n| n.to_le_bytes()).collect();
    }
    let mut bytes = Vec::with_capacity(short);
    bytes.extend(MARK);
    bytes.extend((vector.len() as u32).to_le_bytes());
    for (at, number) in there() {
        bytes.extend(at.to_le_bytes());
        bytes.extend(number.to_le_bytes());
    }
    bytes
}

/// A vector as it lies there, read without writing it out.
#[derive(Clone, Copy)]
pub enum Packed<'a> {
    Whole(&'a [[u8; 4]]),
    Short(usize, &'a [[u8; EACH]]),
}

fn place([low, high, ..]: &[u8; EACH]) -> usize {
    usize::from(u16::from_le_bytes([*low, *high]))
}

fn number([_, _, a, b, c, d]: &[u8; EACH]) -> f32 {
    f32::from_le_bytes([*a, *b, *c, *d])
}

impl<'a> Packed<'a> {
    pub fn of(bytes: &'a [u8]) -> Self {
        if let Some((head, rest)) = bytes.split_first_chunk::<HEAD>() {
            let [a, b, c, d, len @ ..] = head;
            let (each, left) = rest.as_chunks::<EACH>();
            if [*a, *b, *c, *d] == *MARK && left.is_empty() {
                return Self::Short(u32::from_le_bytes(*len) as usize, each);
            }
        }
        Self::Whole(bytes.as_chunks::<4>().0)
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Whole(all) => all.len(),
            Self::Short(len, _) => *len,
        }
    }

    pub fn at(&self, wanted: usize) -> f32 {
        match self {
            Self::Whole(all) => all.get(wanted).map_or(0.0, |n| f32::from_le_bytes(*n)),
            // They are in order.
            Self::Short(_, each) => each
                .binary_search_by_key(&wanted, place)
                .map_or(0.0, |found| number(&each[found])),
        }
    }

    pub fn unpack(&self) -> Vec<f32> {
        match self {
            Self::Whole(all) => all.iter().map(|n| f32::from_le_bytes(*n)).collect(),
            Self::Short(len, each) => {
                let mut all = vec![0.0; *len];
                for one in *each {
                    if let Some(there) = all.get_mut(place(one)) {
                        *there = number(one);
                    }
                }
                all
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_the_way_it_was() {
        let mut few = vec![0.0; 4096];
        (few[0], few[77], few[4095]) = (0.5, -0.25, 0.125);
        let full: Vec<f32> = (0..768).map(|n| n as f32 / 768.0 + 0.1).collect();
        for (vector, takes) in [(few, 26), (full, 768 * 4), (vec![0.0, 1.0], 8), (vec![], 0)] {
            let bytes = pack(&vector);
            assert_eq!(bytes.len(), takes);
            let packed = Packed::of(&bytes);
            assert_eq!(
                (packed.len(), packed.unpack()),
                (vector.len(), vector.clone())
            );
            for at in [0, 1, 77, 4095, 9999] {
                let there = vector.get(at).copied().unwrap_or(0.0);
                assert_eq!(packed.at(at), there);
            }
        }
        // Damaged, and still no reason to stop.
        assert_eq!(
            Packed::of(b"tsv1\x02\0\0\0\x09\0\0\0\0\0").unpack(),
            [0.0, 0.0]
        );
    }
}
