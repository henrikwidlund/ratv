//! Check of the password challenge parser, shared by the targets `http` and
//! `challenge`.

use ratv_airplay::http::Message;
use ratv_airplay::{Channel, rtsp};

/// Reads `message` as a password challenge. Only a 401 response is a
/// challenge. A challenge that was taken is answered: the request with the
/// answer must parse, and the realm and the nonce must add no header line
/// and no quote. Returns the request with the answer, `None` when `message`
/// is no challenge.
pub fn check(message: &Message) -> Option<Message> {
    let challenge = rtsp::Challenge::parse(message)?;
    assert_eq!(message.status(), Some(401));
    let mut session = rtsp::Session::new([127, 0, 0, 1].into(), 1, 2, 3);
    session.set_password(&challenge, "password");
    let mut channel = Channel::new();
    session.feedback(&mut channel);
    let request = Message::parse(&mut channel.take_transmit());
    let request = request.expect("valid request").expect("complete request");
    assert_eq!(request.headers().count(), 3);
    let value = request.header("Authorization").expect("answer");
    assert!(value.starts_with("Digest username=\"AirPlay\", realm=\""));
    assert!(value.ends_with('"'));
    assert_eq!(value.matches('"').count(), 10);
    Some(request)
}
