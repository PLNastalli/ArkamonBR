use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use anyhow::{Result, anyhow};
use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct ServerStatus {
    pub online: bool,
    pub online_players: u32,
    pub max_players: u32,
    pub version: String,
}

fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn read_varint<R: Read>(r: &mut R) -> Result<i32> {
    let mut result: u32 = 0;
    let mut shift = 0;
    loop {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        result |= ((b[0] & 0x7f) as u32) << shift;
        if b[0] & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 35 {
            return Err(anyhow!("VarInt too big"));
        }
    }
    Ok(result as i32)
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    write_varint(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}

/// Modern (1.7+) Server List Ping, mirrors helios-core getServerStatus.
pub fn get_server_status(protocol: i32, hostname: &str, port: u16) -> Result<ServerStatus> {
    let addr = format!("{}:{}", hostname, port)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolve failed: {}", e))?
        .next()
        .ok_or_else(|| anyhow!("no address"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.set_nodelay(true).ok();

    let mut frame = Vec::new();
    write_varint(&mut frame, 0x00);
    write_varint(&mut frame, protocol);
    write_string(&mut frame, hostname);
    frame.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut frame, 1);
    let mut packet = Vec::new();
    write_varint(&mut packet, frame.len() as i32);
    packet.extend_from_slice(&frame);
    packet.extend_from_slice(&[0x01, 0x00]);
    stream.write_all(&packet)?;
    stream.flush()?;

    let _len = read_varint(&mut stream)?;
    let _id = read_varint(&mut stream)?;
    let json_len = read_varint(&mut stream)?;
    if json_len <= 0 || json_len > 4 * 1024 * 1024 {
        return Err(anyhow!("bad status length"));
    }
    let mut buf = vec![0u8; json_len as usize];
    stream.read_exact(&mut buf)?;
    let val: Value = serde_json::from_slice(&buf)?;
    let players = val.get("players");
    let online = players
        .and_then(|p| p.get("online"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let max = players
        .and_then(|p| p.get("max"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let version = val
        .get("version")
        .and_then(|v| v.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok(ServerStatus {
        online: true,
        online_players: online,
        max_players: max,
        version,
    })
}
