use crate::error::Error;
use paint_domain::image::Image;

pub trait ImageCodec {
    fn decode(&self, bytes: &[u8]) -> Result<Image, Error>;
}
