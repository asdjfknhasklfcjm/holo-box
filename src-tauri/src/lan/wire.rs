//! Independent of the collector. Authenticate before reading or writing profile data.
//! One request per Noise session. Bound both the frame count and complete message.
use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
const CHUNK: usize = 48 * 1024;
const LIMIT: usize = 24 * 1024 * 1024;
const SCHEME: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
pub struct Channel(TcpStream, snow::TransportState);

async fn packet(socket: &mut TcpStream, max: usize) -> Result<Vec<u8>> {
    let n = socket.read_u16().await.map_err(error)? as usize;
    if n == 0 || n > max {
        return Err("frame".into());
    }
    let mut b = vec![0; n];
    socket.read_exact(&mut b).await.map_err(error)?;
    Ok(b)
}
async fn send(socket: &mut TcpStream, frame: &[u8]) -> Result<()> {
    socket.write_u16(frame.len() as u16).await.map_err(error)?;
    socket.write_all(frame).await.map_err(error)
}
impl Channel {
    pub async fn connect(mut socket: TcpStream, secret: &[u8; 32], client: bool) -> Result<Self> {
        socket.set_nodelay(true).map_err(error)?;
        let builder = snow::Builder::new(SCHEME.parse().map_err(error)?)
            .psk(0, secret)
            .map_err(error)?;
        let mut state = if client {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(error)?;
        let mut scratch = [0; 128];
        for _ in 0..2 {
            if state.is_my_turn() {
                let n = state.write_message(&[], &mut scratch).map_err(error)?;
                send(&mut socket, &scratch[..n]).await?;
            } else {
                let msg = packet(&mut socket, 128).await?;
                if state.read_message(&msg, &mut scratch).map_err(error)? != 0 {
                    return Err("handshake".into());
                }
            }
        }
        Ok(Self(socket, state.into_transport_mode().map_err(error)?))
    }

    pub async fn write<T: Serialize>(&mut self, msg: &T) -> Result<()> {
        let data = serde_json::to_vec(msg).map_err(error)?;
        if data.len() > LIMIT {
            return Err("size".into());
        }
        let mut encrypted = vec![0; CHUNK + 16];
        for part in data.chunks(CHUNK).chain(std::iter::once(&[][..])) {
            let n = self.1.write_message(part, &mut encrypted).map_err(error)?;
            send(&mut self.0, &encrypted[..n]).await?;
        }
        Ok(())
    }
    pub async fn read<T: serde::de::DeserializeOwned>(&mut self) -> Result<T> {
        let mut data = Vec::new();
        let mut buffer = vec![0; CHUNK];
        for _ in 0..=LIMIT / CHUNK {
            let part = packet(&mut self.0, CHUNK + 16).await?;
            let n = self.1.read_message(&part, &mut buffer).map_err(error)?;
            if n == 0 {
                return serde_json::from_slice(&data).map_err(error);
            }
            if n + data.len() > LIMIT {
                return Err("size".into());
            }
            data.extend_from_slice(&buffer[..n]);
        }
        Err("size".into())
    }
}
