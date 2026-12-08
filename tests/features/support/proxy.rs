use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub async fn forward_proxy_connection(
    mut connection: tokio::net::TcpStream,
    server_address: std::net::SocketAddr,
    connections: tokio::sync::mpsc::UnboundedSender<()>,
) {
    let mut greeting = [0; 2];
    connection
        .read_exact(&mut greeting)
        .await
        .expect("the proxy receives a greeting");
    let mut methods = vec![0; usize::from(greeting[1])];
    connection
        .read_exact(&mut methods)
        .await
        .expect("the proxy receives authentication methods");
    connection
        .write_all(&[5, 0])
        .await
        .expect("the proxy accepts unauthenticated connections");
    let mut request = [0; 10];
    connection
        .read_exact(&mut request)
        .await
        .expect("the proxy receives the destination");
    assert_eq!(&request[..4], &[5, 1, 0, 1]);
    assert_eq!(&request[4..8], &[127, 0, 0, 1]);
    assert_eq!(
        u16::from_be_bytes([request[8], request[9]]),
        server_address.port()
    );
    let mut server = tokio::net::TcpStream::connect(server_address)
        .await
        .expect("the proxy connects to the provider");
    connection
        .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
        .await
        .expect("the proxy accepts the request");
    connections
        .send(())
        .expect("the test receives the proxy connection");
    let _ = tokio::io::copy_bidirectional(&mut connection, &mut server).await;
}
