//! A web server for tests: one answer, once, on this computer.
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Gives `response` to the first request that comes, whatever it asks; the address to ask, without a path.
pub(crate) async fn serve_once(response: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (mut request, mut buf) = (Vec::new(), [0u8; 1024]);
        while !request.windows(4).any(|end| end == b"\r\n\r\n") {
            match socket.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => request.extend_from_slice(&buf[..n]),
            }
        }
        let _ = socket.write_all(&response).await;
        let _ = socket.shutdown().await;
    });
    format!("http://{at}")
}

/// An HTTP answer; without a length, the end of the body is the server hanging up.
pub(crate) fn answer(status: &str, length: Option<usize>, body: &[u8]) -> Vec<u8> {
    let length = length
        .map(|n| format!("Content-Length: {n}\r\n"))
        .unwrap_or_default();
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\n{length}\r\n").into_bytes();
    out.extend_from_slice(body);
    out
}
