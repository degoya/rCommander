use super::*;

#[test]
fn addresses_of_this_computer_are_read() {
    let socket = Ok(Address::Unix("/run/clamav/clamd.ctl".into()));
    assert_eq!("/run/clamav/clamd.ctl".parse::<Address>(), socket);
    assert_eq!(" unix:/run/clamav/clamd.ctl ".parse::<Address>(), socket);
    for (text, shown) in [
        ("127.0.0.1", "127.0.0.1:3310"),
        ("tcp://127.0.0.1:3311", "127.0.0.1:3311"),
        ("[::1]:3310", "[::1]:3310"),
        ("::1", "[::1]:3310"),
    ] {
        let address: Address = text.parse().expect(text);
        assert_eq!(address.to_string(), shown);
        assert_eq!(shown.parse::<Address>(), Ok(address));
    }
}

#[test]
fn everything_else_is_refused() {
    for text in [
        "",
        "clamd.sock",
        "unix:run/clamd.sock",
        "localhost:3310",
        "scanner.example:3310",
        "192.0.2.1:3310",
        "0.0.0.0:3310",
        "127.0.0.2:3310",
        "127.0.0.1:0",
        "127.0.0.1:99999",
        "127.0.0.1:3310/x",
        "/run/a\nb",
    ] {
        assert_eq!(text.parse::<Address>(), Err(BadAddress), "{text:?}");
    }
}
