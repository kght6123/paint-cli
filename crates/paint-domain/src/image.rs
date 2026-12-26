#[derive(Debug, Eq, PartialEq)]
pub enum ImageError {
    LengthMismatch,
    TooLarge,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Image {
    height: u32,
    pixels: Vec<u8>,
    width: u32,
}

impl Image {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ImageError> {
        let expected = Self::byte_len(width, height)?;
        if pixels.len() != expected {
            return Err(ImageError::LengthMismatch);
        }
        Ok(Self {
            height,
            pixels,
            width,
        })
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    fn byte_len(width: u32, height: u32) -> Result<usize, ImageError> {
        u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|count| count.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or(ImageError::TooLarge)
    }
}

#[cfg(test)]
mod tests {
    use super::{Image, ImageError};

    #[test]
    fn 長さが幅かける高さかける4なら作れる() {
        let image = Image::new(2, 1, vec![0; 8]).expect("長さは合っている");

        assert_eq!((image.width(), image.height()), (2, 1));
        assert_eq!(image.pixels().len(), 8);
    }

    #[test]
    fn 長さが足りなければ作れない() {
        let result = Image::new(2, 2, vec![0; 15]);

        assert_eq!(result, Err(ImageError::LengthMismatch));
    }

    #[test]
    fn 長さが多すぎても作れない() {
        let result = Image::new(1, 1, vec![0; 5]);

        assert_eq!(result, Err(ImageError::LengthMismatch));
    }

    #[test]
    fn 数えきれない大きさは大きすぎるとして断る() {
        let result = Image::new(u32::MAX, u32::MAX, Vec::new());

        assert_eq!(result, Err(ImageError::TooLarge));
    }
}
