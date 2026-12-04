use core::fmt;

use bytes::{Buf, BytesMut};
use ratv_hap::SharedSecret;
use ratv_hap::cipher::{NonceLayout, SessionCipher, TAG_LEN};

use crate::Error;
use crate::frame::{Frame, FrameType, HEADER_LEN, header};

/// Default limit for a single received frame.
pub const DEFAULT_MAX_FRAME_LEN: usize = 1 << 20;

/// Largest frame payload the 3-byte length field can hold.
const FRAME_LEN_LIMIT: usize = 0xFF_FFFF;

/// Largest message that fits in one encrypted frame.
pub const MAX_MESSAGE_LEN: usize = FRAME_LEN_LIMIT - TAG_LEN;

const WRITE_INFO: &[u8] = b"ClientEncrypt-main";
const READ_INFO: &[u8] = b"ServerEncrypt-main";

/// Companion framing and encryption state for one TCP connection.
///
/// It does no IO. Pass received bytes to [`Connection::receive`], read frames
/// with [`Connection::poll_frame`], queue frames with [`Connection::send`] and
/// write the bytes from [`Connection::take_transmit`] to the socket.
pub struct Connection {
    rx: BytesMut,
    tx: BytesMut,
    cipher: Option<SessionCipher>,
    max_frame_len: usize,
}

/// Shows buffer lengths only: the buffers can hold plain text.
impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("rx_len", &self.rx.len())
            .field("tx_len", &self.tx.len())
            .field("encrypted", &self.cipher.is_some())
            .field("max_frame_len", &self.max_frame_len)
            .finish()
    }
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    /// Creates a plain-text connection.
    #[must_use]
    pub fn new() -> Self {
        Self::with_max_frame_len(DEFAULT_MAX_FRAME_LEN)
    }

    /// Creates a connection that rejects frames larger than `max_frame_len`.
    #[must_use]
    pub fn with_max_frame_len(max_frame_len: usize) -> Self {
        Self {
            rx: BytesMut::with_capacity(4096),
            tx: BytesMut::with_capacity(1024),
            cipher: None,
            max_frame_len: max_frame_len.min(FRAME_LEN_LIMIT),
        }
    }

    /// Turns on encryption with keys from the pair-verify secret.
    /// All later frames in both directions are encrypted. A received frame
    /// with no payload is taken as plain text.
    pub fn enable_encryption(&mut self, secret: &SharedSecret) {
        let write = secret.derive(&[], WRITE_INFO);
        let read = secret.derive(&[], READ_INFO);
        self.cipher = Some(SessionCipher::new(&write, &read, NonceLayout::CounterFirst));
    }

    /// Turns on encryption with the keys of the device side.
    /// Use this to implement a fake device, for example in tests.
    /// A received frame with no payload is taken as plain text.
    pub fn enable_device_encryption(&mut self, secret: &SharedSecret) {
        let write = secret.derive(&[], READ_INFO);
        let read = secret.derive(&[], WRITE_INFO);
        self.cipher = Some(SessionCipher::new(&write, &read, NonceLayout::CounterFirst));
    }

    /// Returns true after encryption is enabled.
    #[must_use]
    pub const fn is_encrypted(&self) -> bool {
        self.cipher.is_some()
    }

    /// Adds received bytes.
    pub fn receive(&mut self, data: &[u8]) {
        self.rx.extend_from_slice(data);
    }

    /// Read buffer with at least `min` bytes of spare capacity.
    /// Append received data to it directly (for example with `read_buf`) to avoid a copy.
    pub fn receive_buffer(&mut self, min: usize) -> &mut BytesMut {
        self.rx.reserve(min);
        &mut self.rx
    }

    /// Returns the next complete frame, if any.
    ///
    /// A frame with no payload, for example `NO_OP`, is returned as it is,
    /// also when encryption is on.
    pub fn poll_frame(&mut self) -> Result<Option<Frame>, Error> {
        if self.rx.len() < HEADER_LEN {
            return Ok(None);
        }
        let hdr: [u8; HEADER_LEN] = self.rx[..HEADER_LEN].try_into().expect("header length");
        let len = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]) as usize;
        if len > self.max_frame_len {
            return Err(Error::FrameTooLarge(len));
        }
        if self.rx.len() < HEADER_LEN + len {
            self.rx.reserve(HEADER_LEN + len - self.rx.len());
            return Ok(None);
        }
        self.rx.advance(HEADER_LEN);
        let mut payload = self.rx.split_to(len);
        // A frame with no payload has no tag.
        if len != 0
            && let Some(cipher) = &mut self.cipher
        {
            let ct_len = len.checked_sub(TAG_LEN).ok_or(Error::FrameTooShort)?;
            let tag: [u8; TAG_LEN] = payload[ct_len..].try_into().expect("tag length");
            cipher.open_in_place(&hdr, &mut payload[..ct_len], &tag)?;
            payload.truncate(ct_len);
        }
        Ok(Some(Frame {
            ty: FrameType(hdr[0]),
            payload: payload.freeze(),
        }))
    }

    /// Queues a frame for sending, encrypting it when encryption is on.
    ///
    /// # Panics
    /// Panics if `payload` is longer than [`MAX_MESSAGE_LEN`].
    pub fn send(&mut self, ty: FrameType, payload: &[u8]) {
        assert!(
            payload.len() <= MAX_MESSAGE_LEN,
            "payload longer than MAX_MESSAGE_LEN"
        );
        let tag_len = if self.cipher.is_some() { TAG_LEN } else { 0 };
        let hdr = header(ty, payload.len() + tag_len);
        self.tx.reserve(HEADER_LEN + payload.len() + tag_len);
        self.tx.extend_from_slice(&hdr);
        let start = self.tx.len();
        self.tx.extend_from_slice(payload);
        if let Some(cipher) = &mut self.cipher {
            let tag = cipher.seal_in_place(&hdr, &mut self.tx[start..]);
            self.tx.extend_from_slice(&tag);
        }
    }

    /// Returns true if bytes are waiting to be sent.
    #[must_use]
    pub fn has_transmit(&self) -> bool {
        !self.tx.is_empty()
    }

    /// Takes all queued bytes to send.
    pub fn take_transmit(&mut self) -> BytesMut {
        self.tx.split()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Connection, Connection) {
        (Connection::new(), Connection::new())
    }

    /// Device side: read and write keys are swapped.
    fn server_cipher(secret: &SharedSecret) -> SessionCipher {
        let write = secret.derive(&[], READ_INFO);
        let read = secret.derive(&[], WRITE_INFO);
        SessionCipher::new(&write, &read, NonceLayout::CounterFirst)
    }

    #[test]
    fn plain_frames() {
        let (mut a, mut b) = pair();
        a.send(FrameType::U_OPACK, b"hello");
        a.send(FrameType::NO_OP, b"");
        assert!(a.has_transmit());
        let bytes = a.take_transmit();
        assert!(!a.has_transmit());
        assert_eq!(bytes[..4], [7, 0, 0, 5]);
        b.receive(&bytes);
        let f = b.poll_frame().unwrap().unwrap();
        assert_eq!(f.ty, FrameType::U_OPACK);
        assert_eq!(&f.payload[..], b"hello");
        let f = b.poll_frame().unwrap().unwrap();
        assert_eq!(f.ty, FrameType::NO_OP);
        assert!(f.payload.is_empty());
        assert_eq!(b.poll_frame().unwrap(), None);
    }

    #[test]
    fn partial_input() {
        let (mut a, mut b) = pair();
        a.send(FrameType::E_OPACK, &[9; 300]);
        let bytes = a.take_transmit();
        for (i, chunk) in bytes.chunks(7).enumerate() {
            assert_eq!(b.poll_frame().unwrap(), None, "chunk {i}");
            b.receive_buffer(chunk.len()).extend_from_slice(chunk);
        }
        assert_eq!(b.poll_frame().unwrap().unwrap().payload.len(), 300);
    }

    #[test]
    fn encrypted_frames() {
        let secret = test_secret();
        let mut client = Connection::new();
        client.enable_encryption(&secret);
        assert!(client.is_encrypted());
        client.send(FrameType::E_OPACK, b"secret message");
        client.send(FrameType::E_OPACK, b"second");
        let mut bytes = client.take_transmit();
        assert_eq!(bytes[..4], [8, 0, 0, 14 + 16]);

        // Decrypt as the device would.
        let mut server = server_cipher(&secret);
        for expected in [&b"secret message"[..], b"second"] {
            let hdr: [u8; 4] = bytes[..4].try_into().unwrap();
            let len = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]) as usize;
            let mut body = bytes[4..4 + len].to_vec();
            let tag: [u8; 16] = body[len - 16..].try_into().unwrap();
            server
                .open_in_place(&hdr, &mut body[..len - 16], &tag)
                .unwrap();
            assert_eq!(&body[..len - 16], expected);
            bytes.advance(4 + len);
        }

        // Device reply.
        let mut reply = b"reply".to_vec();
        let hdr = header(FrameType::E_OPACK, reply.len() + 16);
        let tag = server.seal_in_place(&hdr, &mut reply);
        client.receive(&hdr);
        client.receive(&reply);
        client.receive(&tag);
        assert_eq!(&client.poll_frame().unwrap().unwrap().payload[..], b"reply");

        // Device side connection talks to the client.
        let mut device = Connection::new();
        device.enable_device_encryption(&secret);
        let mut client = Connection::new();
        client.enable_encryption(&secret);
        device.send(FrameType::E_OPACK, b"from device");
        client.receive(&device.take_transmit());
        assert_eq!(
            &client.poll_frame().unwrap().unwrap().payload[..],
            b"from device"
        );
    }

    #[test]
    fn tampered_frame_fails() {
        let secret = test_secret();
        let mut client = Connection::new();
        client.enable_encryption(&secret);
        let mut server = server_cipher(&secret);
        let mut reply = b"reply".to_vec();
        let hdr = header(FrameType::E_OPACK, reply.len() + 16);
        let tag = server.seal_in_place(&hdr, &mut reply);
        reply[0] ^= 1;
        client.receive(&hdr);
        client.receive(&reply);
        client.receive(&tag);
        assert!(matches!(
            client.poll_frame(),
            Err(Error::Hap(ratv_hap::Error::Decrypt))
        ));
    }

    #[test]
    fn short_encrypted_frame() {
        let mut client = Connection::new();
        client.enable_encryption(&test_secret());
        client.receive(&[8, 0, 0, 3, 1, 2, 3]);
        assert_eq!(client.poll_frame(), Err(Error::FrameTooShort));
    }

    #[test]
    fn empty_frame_on_encrypted_link() {
        let secret = test_secret();
        let mut client = Connection::new();
        client.enable_encryption(&secret);
        let mut device = Connection::new();
        device.enable_device_encryption(&secret);
        client.receive(&header(FrameType::NO_OP, 0));
        let f = client.poll_frame().unwrap().unwrap();
        assert_eq!(f.ty, FrameType::NO_OP);
        assert!(f.payload.is_empty());
        // The empty frame does not use a nonce.
        device.send(FrameType::E_OPACK, b"after");
        client.receive(&device.take_transmit());
        assert_eq!(&client.poll_frame().unwrap().unwrap().payload[..], b"after");
        assert_eq!(client.poll_frame().unwrap(), None);
    }

    #[test]
    fn frame_limit() {
        let mut c = Connection::with_max_frame_len(10);
        c.receive(&[8, 0, 0, 11]);
        assert_eq!(c.poll_frame(), Err(Error::FrameTooLarge(11)));
        let mut c = Connection::default();
        c.receive(&[8, 0x20, 0, 0]);
        assert_eq!(c.poll_frame(), Err(Error::FrameTooLarge(0x20_0000)));
    }

    #[test]
    #[should_panic(expected = "payload longer than MAX_MESSAGE_LEN")]
    fn send_rejects_too_long_payload() {
        Connection::new().send(FrameType::U_OPACK, &vec![0; MAX_MESSAGE_LEN + 1]);
    }

    #[test]
    fn send_takes_longest_payload() {
        let mut c = Connection::new();
        c.enable_encryption(&test_secret());
        c.send(FrameType::E_OPACK, &vec![0; MAX_MESSAGE_LEN]);
        let bytes = c.take_transmit();
        assert_eq!(bytes[..4], [8, 0xFF, 0xFF, 0xFF]);
        assert_eq!(bytes.len(), HEADER_LEN + FRAME_LEN_LIMIT);
    }

    #[test]
    fn debug_shows_no_buffer_content() {
        let mut c = Connection::new();
        c.send(FrameType::U_OPACK, b"SECRET-OUT");
        c.receive(b"SECRET-IN");
        let text = format!("{c:?}");
        assert!(!text.contains("SECRET"), "{text}");
        assert!(!text.contains("83, 69, 67"), "{text}");
        assert!(text.contains("rx_len: 9"), "{text}");
        assert!(text.contains("tx_len: 14"), "{text}");
        assert!(text.contains("encrypted: false"), "{text}");
    }

    fn test_secret() -> SharedSecret {
        use ratv_hap::accessory::PairVerifyServer;
        use ratv_hap::{Credentials, pair_verify};
        // Build a secret through a real pair-verify with fixed keys.
        let device_seed = [0x22; 32];
        let client_seed = [0x11; 32];
        let creds = Credentials::new(
            ed25519_public(&device_seed),
            client_seed.into(),
            b"dev".to_vec(),
            b"cli".to_vec(),
        );
        let mut server = PairVerifyServer::new(
            b"dev",
            &device_seed,
            b"cli",
            ed25519_public(&client_seed),
            [3; 32],
        );
        let mut rng = ratv_hap::accessory::TestRng(1);
        let (m1, st) = pair_verify::start(&creds, &mut rng);
        let (m3, st) = st.handle_m2(&server.handle(&m1).unwrap()).unwrap();
        st.handle_m4(&server.handle(&m3).unwrap()).unwrap()
    }

    fn ed25519_public(seed: &[u8; 32]) -> [u8; 32] {
        ratv_hap::accessory::PairSetupServer::new(b"", seed, "0", [0; 16], &[1; 32]).ltpk()
    }
}
