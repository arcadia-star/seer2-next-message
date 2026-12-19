pub trait NullTerminatedStr {
    fn null_terminated_string(&self) -> String;
}
impl NullTerminatedStr for [u8] {
    fn null_terminated_string(&self) -> String {
        let end = self
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(self.len());
        String::from_utf8_lossy(&self[..end]).into_owned()
    }
}
