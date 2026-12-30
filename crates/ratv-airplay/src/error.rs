/// AirPlay transport errors.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// HTTP or RTSP message is malformed.
    #[error("invalid HTTP message: {0}")]
    InvalidMessage(&'static str),
    /// Message head is larger than [`http::MAX_HEAD_LEN`](crate::http::MAX_HEAD_LEN).
    #[error("message head too large")]
    HeadTooLarge,
    /// Body or data stream message size is outside the allowed range.
    #[error("invalid message size: {0} bytes")]
    TooLarge(usize),
    /// Decryption failed.
    #[error(transparent)]
    Hap(#[from] ratv_hap::Error),
    /// Binary plist is invalid.
    #[error("invalid plist: {0}")]
    Plist(#[from] ratv_codec::bplist::Error),
    /// The device answered with an error status.
    #[error("device returned status {0}")]
    Status(u16),
    /// A required field is missing in a response.
    #[error("missing field {0}")]
    MissingField(&'static str),
    /// The device asks for the AirPlay password and none is set.
    #[error("the device asks for the AirPlay password")]
    PasswordRequired,
    /// The device did not accept the AirPlay password.
    #[error("the device did not accept the AirPlay password")]
    PasswordRejected,
    /// The device has locked the check of the AirPlay password.
    #[error("the device has locked the check of the AirPlay password")]
    PasswordLocked,
    /// The device allows access only to people who share its home: "Allow
    /// Access" in its AirPlay settings is "Only People Sharing This Home".
    #[error("the device allows access only to people who share its home")]
    AccessDenied,
}
