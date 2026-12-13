use crate::command::Command;
use crate::resp::RespValue;
use crate::store::Store;
use anyhow::Result;
use bytes::{Buf, BytesMut};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const REDIS_PORT: u16 = 6379;

/// TCP server accepting Redis client connections and running active key expiration.
pub struct Server {
    listener: TcpListener,
    store: Store,
}

impl Server {
    /// Binds a TCP listener on `127.0.0.1:6379` and initializes an empty store.
    pub async fn new() -> Result<Self> {
        let addr = format!("127.0.0.1:{}", REDIS_PORT);
        let listener = TcpListener::bind(&addr).await?;
        println!("Rudis server listening on {}", addr);
        Ok(Self {
            listener,
            store: Store::new(),
        })
    }

    /// Starts active key expiration and handles each accepted client connection in its own task.
    pub async fn run(&self) -> Result<()> {
        // Keep the JoinHandle alive so the background expiration task stays running.
        let _expiration_handle = Store::start_active_expiration(self.store.clone());

        loop {
            let (socket, addr) = self.listener.accept().await?;
            println!("Accepted connection from {}", addr);

            let store = self.store.clone();
            tokio::spawn(async move {
                if let Err(e) = handle_connection(socket, store).await {
                    eprintln!("Error handling connection: {}", e);
                }
            });
        }
    }
}

/// Reads pipelined RESP frames from `socket`, executes commands, and writes responses.
async fn handle_connection(mut socket: TcpStream, store: Store) -> Result<()> {
    let mut buffer = BytesMut::with_capacity(4096);

    loop {
        let n = socket.read_buf(&mut buffer).await?;
        if n == 0 {
            return Ok(());
        }

        // Parse as many complete frames as are buffered before reading again.
        while !buffer.is_empty() {
            match RespValue::parse(&buffer)? {
                Some((value, consumed)) => {
                    let response = match Command::from_resp(value) {
                        Ok(cmd) => cmd.execute(&store).await,
                        Err(e) => RespValue::Error(e.to_string()),
                    };

                    socket.write_all(&response.serialize()).await?;
                    buffer.advance(consumed);
                }
                None => break,
            }
        }
    }
}
