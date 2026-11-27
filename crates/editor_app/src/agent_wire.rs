use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub const MAX_MESSAGE: usize = 512 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Serialize, Deserialize)]
pub struct Connection {
    pub port: u16,
    pub token: Uuid,
}

impl Connection {
    pub fn address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub token: Uuid,
    pub tool: String,
    pub arguments: Value,
}

pub type Reply = Result<Value, String>;

#[allow(dead_code)] // Used by the MCP binary and the editor's connection test.
pub fn call_editor(path: &Path, tool: &str, arguments: Value) -> Reply {
    let bytes = fs::read(path)
        .map_err(|_| "Abre Archivo → Revisar con agente (MCP) y pulsa Compartir pista.")?;
    let connection: Connection = serde_json::from_slice(&bytes)
        .map_err(|_| "La conexión está cambiando. Repite la llamada.")?;
    let mut stream =
        TcpStream::connect_timeout(&connection.address().into(), TIMEOUT).map_err(|_| {
            "El editor no está compartiendo una pista. Activa la conexión MCP en el editor."
        })?;
    stream
        .set_read_timeout(Some(TIMEOUT * 2))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    let request = Request {
        token: connection.token,
        tool: tool.into(),
        arguments,
    };
    write_line(&mut stream, &request).map_err(|e| e.to_string())?;
    let result = read_line(BufReader::new(&stream))
        .map_err(|e| e.to_string())?
        .ok_or("El editor cerró la conexión.")?;
    serde_json::from_str(&result).map_err(|e| e.to_string())?
}

pub fn descriptor_path() -> PathBuf {
    let root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    root.join("MusicGame2Ds").join("chart-agent.json")
}

pub fn read_line(input: impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let count = input.take((MAX_MESSAGE + 1) as u64).read_line(&mut line)?;
    if count == 0 {
        return Ok(None);
    }
    if count > MAX_MESSAGE || !line.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Mensaje incompleto o demasiado grande.",
        ));
    }
    Ok(Some(line))
}

pub fn write_line(mut output: impl Write, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() >= MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Mensaje demasiado grande.",
        ));
    }
    output.write_all(&bytes)?;
    output.write_all(b"\n")?;
    output.flush()
}
