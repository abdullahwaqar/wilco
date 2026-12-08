//! Live aircraft position from X-Plane over its UDP "RREF" interface.
//!
//! This works with X-Plane 11 and 12 out of the box: X-Plane listens on UDP
//! port 49000 and, for each `RREF` request, streams the dataref back to the
//! sender at the asked rate. Values arrive as 32-bit floats, which for
//! latitude/longitude is good to roughly half a metre, plenty for taxi.
//!
//! When X-Plane runs on another machine, point WILCO at that machine's IP in
//! the Charts tab. Nothing needs enabling in X-Plane for local use; for a
//! networked sim the firewall on the X-Plane machine has to let UDP 49000 in.

use std::net::{SocketAddr, ToSocketAddrs, UdpSocket as StdUdpSocket};
use std::time::{Duration, Instant};

use iced::futures::SinkExt;
use iced::Subscription;

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 49000;

/// Updates per second we ask X-Plane for. Smooth enough for a taxi marker
/// without flooding the UI with redraws.
const RATE_HZ: i32 = 10;
const STALE_AFTER: Duration = Duration::from_secs(3);

const DATAREFS: [&str; 5] = [
    "sim/flightmodel/position/latitude",
    "sim/flightmodel/position/longitude",
    "sim/flightmodel/position/true_psi",
    "sim/flightmodel/position/groundspeed",
    "sim/flightmodel/failures/onground_any",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    /// True heading, degrees.
    pub heading: f64,
    /// Knots.
    pub ground_speed: f64,
    pub on_ground: bool,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Socket is up and requests are out, nothing heard back yet.
    Waiting,
    Fix(Fix),
    Error(String),
}

pub fn subscription(host: String, port: u16) -> Subscription<Event> {
    Subscription::run_with((host, port), |(host, port)| {
        let (host, port) = (host.clone(), *port);
        iced::stream::channel(
            64,
            move |mut output: iced::futures::channel::mpsc::Sender<Event>| async move {
                if let Err(error) = run(&host, port, &mut output).await {
                    let _ = output.send(Event::Error(error)).await;
                }
                // Keep the stream open so iced does not restart it in a hot loop;
                // the user toggles the feed off and on to retry.
                std::future::pending::<()>().await;
            },
        )
    })
}

/// Sends `freq = 0` for every dataref when dropped, so X-Plane stops sending
/// to a port nobody reads any more.
struct Unsubscribe {
    socket: StdUdpSocket,
    target: SocketAddr,
}

impl Drop for Unsubscribe {
    fn drop(&mut self) {
        for (index, name) in DATAREFS.iter().enumerate() {
            let _ = self
                .socket
                .send_to(&request(0, index as i32, name), self.target);
        }
    }
}

fn request(freq: i32, index: i32, dataref: &str) -> Vec<u8> {
    let mut packet = Vec::with_capacity(413);
    packet.extend_from_slice(b"RREF\0");
    packet.extend_from_slice(&freq.to_le_bytes());
    packet.extend_from_slice(&index.to_le_bytes());
    let mut name = [0u8; 400];
    let bytes = dataref.as_bytes();
    name[..bytes.len().min(399)].copy_from_slice(&bytes[..bytes.len().min(399)]);
    packet.extend_from_slice(&name);
    packet
}

/// Parses one RREF answer: a 5-byte header, then (i32 index, f32 value) pairs.
fn parse(packet: &[u8], values: &mut [Option<f32>; 5]) -> bool {
    if packet.len() < 5 || &packet[..4] != b"RREF" {
        return false;
    }
    let mut touched = false;
    for pair in packet[5..].chunks_exact(8) {
        let index = i32::from_le_bytes([pair[0], pair[1], pair[2], pair[3]]);
        let value = f32::from_le_bytes([pair[4], pair[5], pair[6], pair[7]]);
        if let Some(slot) = usize::try_from(index).ok().and_then(|i| values.get_mut(i)) {
            *slot = Some(value);
            touched = true;
        }
    }
    touched
}

fn fix_from(values: &[Option<f32>; 5]) -> Option<Fix> {
    let lat = values[0]? as f64;
    let lon = values[1]? as f64;
    // X-Plane reports 0,0 before a flight is loaded.
    if lat == 0.0 && lon == 0.0 {
        return None;
    }
    Some(Fix {
        lat,
        lon,
        heading: values[2].unwrap_or(0.0) as f64,
        ground_speed: values[3].unwrap_or(0.0) as f64 * 1.943_844,
        on_ground: values[4].unwrap_or(0.0) >= 0.5,
    })
}

/// Whether `next` differs enough from the last fix sent to be worth a
/// redraw. X-Plane keeps streaming identical values while the aircraft is
/// parked or the sim is paused, and every event redraws the whole window.
fn moved(last: &Fix, next: &Fix) -> bool {
    let (dlat, dlon) = (
        next.lat - last.lat,
        (next.lon - last.lon) * last.lat.to_radians().cos(),
    );
    let metres = (dlat * dlat + dlon * dlon).sqrt() * 111_320.0;
    let turn = (next.heading - last.heading).rem_euclid(360.0);
    let turn = turn.min(360.0 - turn);
    metres > 0.3
        || turn > 0.5
        || (next.ground_speed - last.ground_speed).abs() > 0.5
        || next.on_ground != last.on_ground
}

async fn run(
    host: &str,
    port: u16,
    output: &mut iced::futures::channel::mpsc::Sender<Event>,
) -> Result<(), String> {
    let target = (host.trim(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Cannot resolve {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("Cannot resolve {host}"))?;

    let bind: SocketAddr = if target.is_ipv6() {
        "[::]:0".parse().expect("valid")
    } else {
        "0.0.0.0:0".parse().expect("valid")
    };
    let std_socket = StdUdpSocket::bind(bind).map_err(|e| e.to_string())?;
    std_socket
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    let _unsubscribe = Unsubscribe {
        socket: std_socket.try_clone().map_err(|e| e.to_string())?,
        target,
    };
    let socket = tokio::net::UdpSocket::from_std(std_socket).map_err(|e| e.to_string())?;

    let subscribe = |socket: &tokio::net::UdpSocket| {
        for (index, name) in DATAREFS.iter().enumerate() {
            let _ = socket.try_send_to(&request(RATE_HZ, index as i32, name), target);
        }
    };

    subscribe(&socket);
    let _ = output.send(Event::Waiting).await;

    let mut values: [Option<f32>; 5] = [None; 5];
    let mut buf = [0u8; 2048];
    let mut last_heard: Option<Instant> = None;
    let mut last_asked = Instant::now();
    let mut reported_waiting = true;
    // Last fix sent to the UI. Cleared after `Waiting` so the first fix of a
    // new connection always goes out and flips the link back to live.
    let mut sent: Option<Fix> = None;

    loop {
        match tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buf)).await {
            Ok(Ok((n, _from))) => {
                if parse(&buf[..n], &mut values) {
                    last_heard = Some(Instant::now());
                    reported_waiting = false;
                    if let Some(fix) = fix_from(&values) {
                        if sent.is_none_or(|last| moved(&last, &fix)) {
                            sent = Some(fix);
                            if output.send(Event::Fix(fix)).await.is_err() {
                                return Ok(());
                            }
                        }
                    }
                }
            }
            // On Windows a previous send to a closed port surfaces here as
            // a connection reset. It just means X-Plane is not running yet;
            // back off briefly so the error can never turn into a hot loop.
            Ok(Err(_)) => tokio::time::sleep(Duration::from_millis(200)).await,
            Err(_timeout) => {}
        }

        let silent = last_heard.is_none_or(|t| t.elapsed() > STALE_AFTER);
        if silent && last_asked.elapsed() > STALE_AFTER {
            // X-Plane may have been (re)started since we asked.
            subscribe(&socket);
            last_asked = Instant::now();
            if !reported_waiting {
                reported_waiting = true;
                sent = None;
                if output.send(Event::Waiting).await.is_err() {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_layout() {
        let packet = request(10, 3, "sim/flightmodel/position/latitude");
        assert_eq!(packet.len(), 413);
        assert_eq!(&packet[..5], b"RREF\0");
        assert_eq!(i32::from_le_bytes(packet[5..9].try_into().unwrap()), 10);
        assert_eq!(i32::from_le_bytes(packet[9..13].try_into().unwrap()), 3);
        assert!(packet[13..].starts_with(b"sim/flightmodel/position/latitude\0"));
    }

    #[test]
    fn parses_answers() {
        let mut packet = b"RREF,".to_vec();
        for (i, v) in [
            (0i32, 51.4706f32),
            (1, -0.4619),
            (2, 270.0),
            (3, 7.5),
            (4, 1.0),
        ] {
            packet.extend_from_slice(&i.to_le_bytes());
            packet.extend_from_slice(&v.to_le_bytes());
        }
        let mut values = [None; 5];
        assert!(parse(&packet, &mut values));
        let fix = fix_from(&values).unwrap();
        assert!((fix.lat - 51.4706).abs() < 1e-4);
        assert!((fix.ground_speed - 14.58).abs() < 0.01);
        assert!(fix.on_ground);
    }

    #[test]
    fn skips_unchanged_fixes() {
        let parked = Fix {
            lat: 51.4706,
            lon: -0.4619,
            heading: 359.8,
            ground_speed: 0.0,
            on_ground: true,
        };
        assert!(!moved(&parked, &parked));
        // Float noise from the sim must not count as movement.
        assert!(!moved(
            &parked,
            &Fix {
                lat: parked.lat + 1e-7,
                ..parked
            }
        ));
        // About a metre north.
        assert!(moved(
            &parked,
            &Fix {
                lat: parked.lat + 1e-5,
                ..parked
            }
        ));
        // Turning through north is a 0.4 degree turn, not 359.6.
        assert!(!moved(
            &parked,
            &Fix {
                heading: 0.2,
                ..parked
            }
        ));
        assert!(moved(
            &parked,
            &Fix {
                heading: 1.0,
                ..parked
            }
        ));
        assert!(moved(
            &parked,
            &Fix {
                ground_speed: 3.0,
                ..parked
            }
        ));
        assert!(moved(
            &parked,
            &Fix {
                on_ground: false,
                ..parked
            }
        ));
    }

    #[test]
    fn ignores_unloaded_sim() {
        let values = [Some(0.0), Some(0.0), Some(0.0), Some(0.0), Some(0.0)];
        assert!(fix_from(&values).is_none());
    }
}
