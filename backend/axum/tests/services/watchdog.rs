use super::*;
use tokio::net::TcpListener;

async fn server(reply: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0u8; 256];
            let _ = stream.read(&mut request).await;
            let _ = stream.write_all(reply).await;
        }
    });
    address
}

#[tokio::test]
async fn any_http_answer_counts_and_anything_else_does_not() {
    let found = server(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
    assert!(answers(&found, Duration::from_secs(2)).await.is_some());
    let other = server(b"SSH-2.0-OpenSSH\r\n").await;
    assert!(answers(&other, Duration::from_secs(2)).await.is_none());
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
        listener.local_addr().expect("address").to_string()
    };
    assert!(answers(&closed, Duration::from_secs(2)).await.is_none());
}

#[test]
fn says_it_is_alive_three_times_in_the_time_systemd_allows() {
    assert_eq!(interval(Some("120000000")), Some(Duration::from_secs(40)));
    assert_eq!(interval(Some("0")), None);
    assert_eq!(interval(Some("soon")), None);
    assert_eq!(interval(None), None);
}

#[tokio::test]
async fn sends_the_message_to_a_path_and_to_an_abstract_socket() {
    let path = std::env::temp_dir().join(format!("nas-notify-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let receiver = UnixDatagram::bind(&path).expect("socket");
    notify(path.to_str().expect("path"), "WATCHDOG=1")
        .await
        .expect("sent");
    let mut buffer = [0u8; 32];
    let read = receiver.recv(&mut buffer).expect("received");
    assert_eq!(&buffer[..read], b"WATCHDOG=1");
    let _ = std::fs::remove_file(&path);

    let name = format!("nas-notify-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(name.as_bytes()).expect("name");
    let receiver = UnixDatagram::bind_addr(&address).expect("abstract socket");
    notify(&format!("@{name}"), "WATCHDOG=1")
        .await
        .expect("sent");
    let read = receiver.recv(&mut buffer).expect("received");
    assert_eq!(&buffer[..read], b"WATCHDOG=1");
}

#[tokio::test]
async fn does_nothing_when_systemd_does_not_watch() {
    if std::env::var_os("WATCHDOG_USEC").is_none() {
        tokio::time::timeout(Duration::from_secs(1), keep(0))
            .await
            .expect("returned at once");
        assert!(!applied());
    }
}
