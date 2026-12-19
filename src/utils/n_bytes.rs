pub trait ToNBytes {
    fn n_bytes<const N: usize>(&self) -> [u8; N];
}
impl ToNBytes for [u8] {
    fn n_bytes<const N: usize>(&self) -> [u8; N] {
        let mut bytes = [0u8; N];
        let len = self.len().min(N);
        bytes[..len].copy_from_slice(&self[..len]);
        bytes
    }
}
impl ToNBytes for str {
    fn n_bytes<const N: usize>(&self) -> [u8; N] {
        self.as_bytes().n_bytes()
    }
}
