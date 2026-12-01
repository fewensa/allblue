use allblue::{ALLBlue, ALLBlueDeviceExt, Transport, WriteMode};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let id = std::env::args()
        .nth(1)
        .ok_or("Pass a USB printer device ID")?;
    let matches = ALLBlue::devices(Transport::Usb, Some(&|d| d.id == id))?;
    let device = matches.first().ok_or("Printer unavailable")?;
    let ch = ALLBlue::open(device.to_endpoint()?)?;
    ch.write(b"Hello\n", WriteMode::Default)?;
    let mut status = [0; 1];
    ch.read_exact(&mut status, Duration::from_secs(2))?;
    println!("Status byte {}", status[0]);
    ch.close()?;
    Ok(())
}
